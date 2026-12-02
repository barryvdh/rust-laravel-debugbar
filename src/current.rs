use std::sync::Arc;

use debugbar::DebugBar;
use tracing::{Span, Subscriber};
use tracing_subscriber::Registry;
use tracing_subscriber::registry::{LookupSpan, SpanRef};

tokio::task_local! {
    pub(crate) static CURRENT: Arc<DebugBar>;
}

/// The debug bar a span records to, kept with the span so tasks that carry the
/// span, such as those from `laravel::task::spawn`, still find it.
pub(crate) struct SpanBar {
    pub(crate) debugbar: Arc<DebugBar>,
    /// Whether the bar was made for this span, a command or a job, and is stored when it closes.
    pub(crate) owned: bool,
}

/// The debug bar of the request, command or job being handled, or `None` when
/// the bar is disabled or nothing is being handled.
pub fn current() -> Option<Arc<DebugBar>> {
    in_task().or_else(in_span)
}

/// The debug bar of the request, command or job being handled. Without one
/// this is a detached bar, so code that records to it works the same in production.
///
/// ```
/// laravel_debugbar::debugbar().messages().unwrap().info("Order imported");
/// ```
pub fn debugbar() -> Arc<DebugBar> {
    current().unwrap_or_else(|| Arc::new(DebugBar::standard()))
}

pub(crate) fn in_task() -> Option<Arc<DebugBar>> {
    CURRENT.try_with(Arc::clone).ok()
}

fn in_span() -> Option<Arc<DebugBar>> {
    let id = Span::current().id()?;

    tracing::dispatcher::get_default(|dispatch| {
        let registry = dispatch.downcast_ref::<Registry>()?;

        of_span(registry.span(&id)?)
    })
}

/// The bar of a span or the nearest span around it.
pub(crate) fn of_span<S: Subscriber + for<'a> LookupSpan<'a>>(
    span: SpanRef<'_, S>,
) -> Option<Arc<DebugBar>> {
    span.scope().find_map(|span| {
        span.extensions()
            .get::<SpanBar>()
            .map(|bar| Arc::clone(&bar.debugbar))
    })
}

/// Keeps a request's bar with the request's span.
pub(crate) fn attach_to_span(debugbar: &Arc<DebugBar>) {
    let Some(id) = Span::current().id() else {
        return;
    };

    tracing::dispatcher::get_default(|dispatch| {
        if let Some(span) = dispatch
            .downcast_ref::<Registry>()
            .and_then(|registry| registry.span(&id))
        {
            span.extensions_mut().replace(SpanBar {
                debugbar: Arc::clone(debugbar),
                owned: false,
            });
        }
    });
}
