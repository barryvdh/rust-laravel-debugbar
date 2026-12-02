use debugbar::collectors::{QueryCollector, TracedStatement};
use debugbar::formatter::Source;
use debugbar::util::now;
use laravel::db::QueryInfo;
use serde_json::Value;

use crate::current::current;

pub(crate) fn collector(slow_query_ms: u32) -> QueryCollector {
    let collector = QueryCollector::default();
    // Laravel hides bound values from listeners, so there is nothing to render into the SQL.
    collector.set_render_sql_with_params(false);
    collector.set_slow_threshold(f64::from(slow_query_ms));
    collector
}

/// Adds a query to the debug bar of the request that ran it.
pub(crate) fn record(query: &QueryInfo) {
    let Some(collector) = current().and_then(|debugbar| debugbar.first::<QueryCollector>()) else {
        return;
    };

    let end = now();
    let params = query
        .bindings
        .iter()
        .map(|binding| {
            Value::String(
                binding
                    .value
                    .clone()
                    .unwrap_or_else(|| format!("<{}>", binding.type_name)),
            )
        })
        .collect();
    let source = Source {
        file: Some(query.location.file().to_owned()),
        line: Some(query.location.line()),
        ..Source::default()
    };

    collector.add_statement(
        TracedStatement::new(query.sql.as_str())
            .with_params(params)
            .on_connection(query.connection.as_str())
            .with_source(Some(source))
            .with_times(end - query.elapsed.as_secs_f64(), end),
    );
}
