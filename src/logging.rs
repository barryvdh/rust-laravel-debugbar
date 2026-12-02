use std::fmt::Debug;
use std::sync::Arc;

use debugbar::DebugBar;
use debugbar::collectors::{
    HttpCollector, MessagesCollector, RequestDataCollector, TemplateCollector,
};
use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

use crate::current::{SpanBar, in_task, of_span};

/// Crates that log how bytes move, which says little about the request.
const TRANSPORT_TARGETS: [&str; 9] = [
    "sqlx",
    "hyper",
    "hyper_util",
    "reqwest",
    "h2",
    "rustls",
    "tower",
    "mio",
    "tokio",
];

/// Makes the debug bar that records a command or a job.
pub(crate) type Factory = Arc<dyn Fn() -> DebugBar + Send + Sync>;

/// A `tracing` layer that sends what is logged while handling a request to its
/// debug bar. The provider registers it with the application's logger.
///
/// Laravel's own lines about rendered views, outgoing HTTP requests, the cache
/// and Redis go to their tabs, and everything else to Messages.
#[derive(Clone, Default)]
pub struct MessagesLayer {
    /// With a factory, console commands and queued jobs are recorded too.
    factory: Option<Factory>,
}

impl MessagesLayer {
    pub(crate) fn recording(factory: Factory) -> Self {
        Self {
            factory: Some(factory),
        }
    }
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for MessagesLayer {
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let (Some(factory), Some(span)) = (&self.factory, context.span(id)) else {
            return;
        };
        let metadata = attributes.metadata();
        let (method, name_field) = match (metadata.target(), metadata.name()) {
            ("laravel::console", "command") => ("CLI", "command"),
            ("laravel::queue", "job") => ("JOB", "job"),
            _ => return,
        };
        // A command or job run by a request, such as a job on the sync queue, belongs to the request.
        if in_task().is_some() || span.parent().and_then(of_span).is_some() {
            return;
        }

        let mut fields = Fields::default();
        attributes.record(&mut fields);
        let name = fields
            .text(name_field)
            .or_else(|| fields.text("otel.name"))
            .unwrap_or(name_field)
            .to_owned();

        let debugbar = factory();
        debugbar.set_request(method, &name, None);
        span.extensions_mut().replace(SpanBar {
            debugbar: Arc::new(debugbar),
            owned: true,
        });
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, context: Context<'_, S>) {
        let mut fields = Fields::default();
        values.record(&mut fields);

        // Laravel records the matched route on the request's span.
        if let Some(route) = fields.context.remove("route")
            && let Some(debugbar) = in_task().or_else(|| context.span(id).and_then(of_span))
            && let Some(request) = debugbar.first::<RequestDataCollector>()
        {
            request.set("route", route);
        }
    }

    fn on_close(&self, id: Id, context: Context<'_, S>) {
        let Some(span) = context.span(&id) else {
            return;
        };
        let bar = span.extensions_mut().remove::<SpanBar>();

        if let Some(bar) = bar.filter(|bar| bar.owned) {
            bar.debugbar.collect();
        }
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        let metadata = event.metadata();
        if *metadata.level() == Level::TRACE || is_transport(metadata.target()) {
            return;
        }
        let Some(debugbar) = in_task().or_else(|| context.event_span(event).and_then(of_span))
        else {
            return;
        };

        let mut fields = Fields::default();
        event.record(&mut fields);

        let tab = match metadata.target() {
            "laravel::view" if view(&debugbar, &fields) => return,
            "laravel::http::client" if http_request(&debugbar, &fields) => return,
            "laravel::cache" => "cache",
            "laravel::redis" => "redis",
            _ => "messages",
        };
        let Some(messages) = debugbar
            .get::<MessagesCollector>(tab)
            .or_else(|| debugbar.messages())
        else {
            return;
        };

        let level = match *metadata.level() {
            Level::ERROR => "error",
            Level::WARN => "warning",
            Level::INFO => "info",
            Level::DEBUG | Level::TRACE => "debug",
        };
        let message = fields
            .message
            .unwrap_or_else(|| metadata.target().to_owned());

        messages.log(level, message, fields.context);
    }
}

fn is_transport(target: &str) -> bool {
    let root = target.split("::").next().unwrap_or(target);

    TRANSPORT_TARGETS.contains(&root)
}

fn view(debugbar: &DebugBar, fields: &Fields) -> bool {
    let (Some(views), Some(name)) = (debugbar.first::<TemplateCollector>(), fields.text("view"))
    else {
        return false;
    };

    let mut data = Map::new();
    if let Some(duration) = fields.context.get("duration_ms") {
        data.insert("duration_ms".to_owned(), duration.clone());
    }
    views.add_template(name, &data, None, None);

    true
}

/// Laravel logs a finished request as `GET https://example.com 200 12.3ms`.
fn http_request(debugbar: &DebugBar, fields: &Fields) -> bool {
    let (Some(http), Some(message)) =
        (debugbar.first::<HttpCollector>(), fields.message.as_deref())
    else {
        return false;
    };
    let mut words = message.split_whitespace();
    let (Some(method), Some(url)) = (words.next(), words.next()) else {
        return false;
    };

    let status = fields
        .context
        .get("status")
        .and_then(Value::as_u64)
        .and_then(|status| u16::try_from(status).ok());
    let duration = fields
        .context
        .get("duration_ms")
        .and_then(Value::as_f64)
        .map(|milliseconds| milliseconds / 1000.0);
    let mut details = Map::new();
    if let Some(error) = fields.context.get("error") {
        details.insert("error".to_owned(), error.clone());
    }
    http.add_request(method, url, status, duration, details);

    true
}

#[derive(Default)]
struct Fields {
    message: Option<String>,
    context: Map<String, Value>,
}

impl Fields {
    fn text(&self, name: &str) -> Option<&str> {
        self.context.get(name).and_then(Value::as_str)
    }

    fn set(&mut self, field: &Field, value: Value) {
        if field.name() == "message" {
            self.message = Some(match value {
                Value::String(message) => message,
                other => other.to_string(),
            });
        } else {
            self.context.insert(field.name().to_owned(), value);
        }
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.set(field, format!("{value:?}").into());
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.set(field, value.into());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.set(field, value.into());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.set(field, value.into());
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.set(field, value.into());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.set(field, value.into());
    }
}

#[cfg(test)]
mod tests {
    use super::is_transport;

    #[test]
    fn transport_crates_are_noise_and_the_application_is_not() {
        assert!(is_transport("sqlx::query"));
        assert!(is_transport("hyper_util::client::legacy::pool"));
        assert!(is_transport("h2"));
        assert!(!is_transport("laravel::http::client"));
        assert!(!is_transport("app::tokio_jobs"));
    }
}
