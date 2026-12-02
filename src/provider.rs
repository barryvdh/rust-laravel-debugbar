use std::error::Error as StdError;
use std::fmt;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;

use debugbar::DebugBar;
use debugbar::axum::{AxumDebugBar, Debugbar};
use debugbar::collectors::{ConfigCollector, HttpCollector, MessagesCollector, TemplateCollector};
use debugbar::storage::{FileStorage, MemoryStorage, Storage};
use laravel::axum::extract::State;
use laravel::axum::middleware::from_fn_with_state;
use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use laravel::http::{Next, Request, Response, StatusCode, layer, middleware};

use laravel::session::Session;
use serde_json::Map;

use crate::config::DebugbarConfig;
use crate::current::{CURRENT, attach_to_span, current};
use crate::logging::{Factory, MessagesLayer};

/// Adds the debug bar to an application.
pub struct DebugbarServiceProvider;

impl ServiceProvider for DebugbarServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        if !DebugbarConfig::is_enabled(app.config()) {
            return;
        }
        let config = app.config().section::<DebugbarConfig>().clone();

        let storage: Arc<dyn Storage> = if config.storage == "memory" {
            Arc::new(MemoryStorage::default())
        } else {
            let path = config
                .storage_path
                .as_ref()
                .map_or_else(|| app.config().app.storage_path("debugbar"), Into::into);
            let storage = FileStorage::new(path);
            storage.set_auto_prune(Some(u64::from(config.storage_hours)), None);
            Arc::new(storage)
        };
        let factory: Factory = {
            let config = config.clone();
            Arc::new(move || new_debugbar(&config))
        };
        let settings = AxumDebugBar::new()
            .prefix(&config.prefix)
            .storage(Some(storage.clone()))
            .factory({
                let factory = factory.clone();
                move || factory()
            })
            .configure_renderer(|renderer| {
                renderer.set_hide_empty_tabs(Some(true));
            });

        if !config.open_storage {
            let open = format!("/{}/open", config.prefix.trim_matches('/'));
            app.middleware().append(layer(from_fn_with_state(
                Arc::<str>::from(open),
                guard_storage,
            )));
        }
        app.middleware()
            .append(layer(from_fn_with_state(
                settings,
                debugbar::axum::middleware,
            )))
            .append(bind_debugbar);
        if config.collect_session {
            app.middleware().web(|web| {
                web.append(collect_session);
            });
        }
        app.logging()
            .layer(MessagesLayer::recording(Arc::new(move || {
                let debugbar = factory();
                debugbar.set_storage(Some(storage.clone()));
                debugbar
            })));
        let base_path = app.config().app.base_path.clone();
        app.errors()
            .report_all(move |error| report(error, &base_path));
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        #[cfg(feature = "database")]
        if DebugbarConfig::is_enabled(app.config()) {
            let base_path = app.config().app.base_path.clone();
            laravel::db::listen(move |query| crate::queries::record(query, &base_path));
        }
        #[cfg(not(feature = "database"))]
        let _ = app;

        Ok(())
    }
}

fn new_debugbar(config: &DebugbarConfig) -> DebugBar {
    let debugbar = DebugBar::standard();
    #[cfg(feature = "database")]
    let _ = debugbar.add_collector(crate::queries::collector(config.slow_query_ms));
    let _ = debugbar.add_collector(TemplateCollector::default());
    let _ = debugbar.add_collector(HttpCollector::default());
    let _ = debugbar.add_collector(MessagesCollector::new("cache"));
    let _ = debugbar.add_collector(MessagesCollector::new("redis"));
    if config.collect_session {
        let _ = debugbar.add_collector(ConfigCollector::with_name(Map::new(), "session"));
    }
    debugbar.link_time_collector();
    if let Some(editor) = &config.editor {
        debugbar.set_editor(editor);
    }
    debugbar
}

/// Keeps the stored requests, which hold headers and cookies, to the developer's own network.
async fn guard_storage(
    State(open): State<Arc<str>>,
    request: laravel::axum::extract::Request,
    next: laravel::axum::middleware::Next,
) -> laravel::axum::response::Response {
    if request.uri().path() != &*open {
        return next.run(request).await;
    }

    let request = Request::from_http(request);
    if is_local(request.ip()) {
        next.run(request.into_http()).await
    } else {
        laravel::axum::response::IntoResponse::into_response((
            StatusCode::FORBIDDEN,
            "The debug bar's stored requests can only be read from a local address.",
        ))
    }
}

/// Whether an address is on this machine or its private network. A request
/// without a known peer, such as one a test builds, counts as local.
fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
        }
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_unspecified()
        }
    }
}

/// Makes the request's debug bar the [current](crate::current) one while the
/// rest of the application handles the request.
#[middleware]
pub async fn bind_debugbar(request: Request, next: Next) -> Response {
    match request
        .extension::<Debugbar>()
        .map(|debugbar| Arc::clone(&debugbar.0))
    {
        Some(debugbar) => {
            attach_to_span(&debugbar);
            CURRENT.scope(debugbar, next.run(request)).await
        }
        None => next.run(request).await,
    }
}

/// Shows the session as it is once the request has been handled.
#[middleware]
pub async fn collect_session(request: Request, next: Next) -> Response {
    let session = request.extension::<Session>().cloned();

    let response = next.run(request).await;

    if let Some(session) = session
        && let Some(collector) =
            current().and_then(|debugbar| debugbar.get::<ConfigCollector>("session"))
    {
        let mut data = session.all();
        for (key, value) in &mut data {
            if key.contains("token") {
                *value = "***".into();
            }
        }
        collector.set_data(data);
    }

    response
}

fn report(error: &laravel::Error, base_path: &Path) {
    let Some(exceptions) = current().and_then(|debugbar| debugbar.exceptions()) else {
        return;
    };

    let reported = Reported(error);
    match error.location() {
        Some(location) => {
            let file = base_path.join(location.file());
            exceptions.add_error_at(&reported, &file.display().to_string(), location.line());
        }
        None => exceptions.add_error(&reported),
    }
}

/// A `laravel::Error` as a standard error, which it isn't on its own.
struct Reported<'a>(&'a laravel::Error);

impl fmt::Debug for Reported<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.0, f)
    }
}

impl fmt::Display for Reported<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.0, f)
    }
}

impl StdError for Reported<'_> {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        self.0.chain().nth(1)
    }
}

#[cfg(test)]
mod tests {
    use super::is_local;

    #[test]
    fn only_local_and_private_addresses_are_local() {
        for local in [
            "127.0.0.1",
            "192.168.1.20",
            "10.0.0.5",
            "172.16.3.1",
            "::1",
            "fd00::1",
            "0.0.0.0",
        ] {
            assert!(is_local(local.parse().unwrap()), "{local}");
        }
        for remote in ["8.8.8.8", "203.0.113.5", "2001:4860:4860::8888"] {
            assert!(!is_local(remote.parse().unwrap()), "{remote}");
        }
    }
}
