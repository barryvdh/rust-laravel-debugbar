use std::error::Error as StdError;
use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;

use debugbar::DebugBar;
use debugbar::axum::{AxumDebugBar, Debugbar};
use debugbar::collectors::{HttpCollector, TemplateCollector};
use debugbar::storage::{FileStorage, MemoryStorage, Storage};
use laravel::axum::extract::State;
use laravel::axum::middleware::from_fn_with_state;
use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use laravel::http::{Next, Request, Response, StatusCode, layer, middleware};

use crate::config::DebugbarConfig;
use crate::current::{CURRENT, current};
use crate::logging::MessagesLayer;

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
        let slow_query_ms = config.slow_query_ms;
        let settings = AxumDebugBar::new()
            .prefix(&config.prefix)
            .storage(Some(storage))
            .factory(move || new_debugbar(slow_query_ms));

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
        app.logging().layer(MessagesLayer);
        app.errors().report_all(report);
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        #[cfg(feature = "database")]
        if DebugbarConfig::is_enabled(app.config()) {
            laravel::db::listen(crate::queries::record);
        }
        #[cfg(not(feature = "database"))]
        let _ = app;

        Ok(())
    }
}

#[cfg_attr(not(feature = "database"), allow(unused_variables))]
fn new_debugbar(slow_query_ms: u32) -> DebugBar {
    let debugbar = DebugBar::standard();
    #[cfg(feature = "database")]
    let _ = debugbar.add_collector(crate::queries::collector(slow_query_ms));
    let _ = debugbar.add_collector(TemplateCollector::default());
    let _ = debugbar.add_collector(HttpCollector::default());
    debugbar.link_time_collector();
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
        Some(debugbar) => CURRENT.scope(debugbar, next.run(request)).await,
        None => next.run(request).await,
    }
}

fn report(error: &laravel::Error) {
    let Some(exceptions) = current().and_then(|debugbar| debugbar.exceptions()) else {
        return;
    };

    let reported = Reported(error);
    match error.location() {
        Some(location) => exceptions.add_error_at(&reported, location.file(), location.line()),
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
