use std::sync::Arc;

use debugbar::DebugBar;

tokio::task_local! {
    pub(crate) static CURRENT: Arc<DebugBar>;
}

/// The debug bar of the request being handled, or `None` when the bar is
/// disabled or no request is being handled, such as in a command or a spawned task.
pub fn current() -> Option<Arc<DebugBar>> {
    CURRENT.try_with(Arc::clone).ok()
}

/// The debug bar of the request being handled. Without one this is a detached
/// bar, so code that records to it works the same in production.
///
/// ```
/// laravel_debugbar::debugbar().messages().unwrap().info("Order imported");
/// ```
pub fn debugbar() -> Arc<DebugBar> {
    current().unwrap_or_else(|| Arc::new(DebugBar::standard()))
}
