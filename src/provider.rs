use std::error::Error as StdError;
use std::fmt;
use std::sync::Arc;

use debugbar::DebugBar;
use debugbar::axum::{AxumDebugBar, Debugbar};
use debugbar::storage::{FileStorage, MemoryStorage, Storage};
use laravel::axum::middleware::from_fn_with_state;
use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use laravel::http::{Next, Request, Response, layer, middleware};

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

        let storage: Arc<dyn Storage> = match &config.storage_path {
            Some(path) => Arc::new(FileStorage::new(path)),
            None => Arc::new(MemoryStorage::default()),
        };
        let slow_query_ms = config.slow_query_ms;
        let settings = AxumDebugBar::new()
            .prefix(&config.prefix)
            .storage(Some(storage))
            .factory(move || new_debugbar(slow_query_ms));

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
    debugbar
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
