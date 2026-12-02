use std::path::Path;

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
pub(crate) fn record(query: &QueryInfo, base_path: &Path) {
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
                    .unwrap_or_else(|| format!("<{}>", short_type_name(binding.type_name))),
            )
        })
        .collect();
    let source = Source {
        file: Some(base_path.join(query.location.file()).display().to_string()),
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

/// `core::option::Option<alloc::string::String>` as `Option<String>`.
fn short_type_name(name: &str) -> String {
    let mut short = String::new();
    let mut path = String::new();
    for character in name.chars() {
        if character.is_alphanumeric() || character == '_' || character == ':' {
            path.push(character);
        } else {
            short.push_str(path.rsplit("::").next().unwrap_or_default());
            path.clear();
            short.push(character);
        }
    }
    short.push_str(path.rsplit("::").next().unwrap_or_default());

    short
}

#[cfg(test)]
mod tests {
    use super::short_type_name;

    #[test]
    fn a_type_name_loses_its_module_paths() {
        assert_eq!(short_type_name("i64"), "i64");
        assert_eq!(
            short_type_name("core::option::Option<&str>"),
            "Option<&str>"
        );
        assert_eq!(
            short_type_name("std::collections::HashMap<alloc::string::String, i64>"),
            "HashMap<String, i64>"
        );
    }
}
