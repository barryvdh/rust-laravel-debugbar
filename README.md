# Laravel Debugbar for Rust

A debug bar for [Laravel for Rust](https://github.com/laravel/rust) applications. It is a thin
adapter around the framework-agnostic [`debugbar`](../rust-debugbar) crate, the Rust port of
[php-debugbar](https://github.com/php-debugbar/php-debugbar).

While `APP_DEBUG` is on, every HTML page gets the bar. It shows:

- **Messages**: everything logged with `tracing` during the request, plus your own messages
- **Request**: method, URI, query, headers and cookies
- **Timeline**: the request's duration, with each query on it
- **Exceptions**: the failures Laravel reports (errors with a `5xx` status)
- **Database**: every query, with its duration, connection and the line that ran it

JSON and AJAX responses point to their data with a header, so the bar picks them up as they
happen. Data collected before a redirect is shown on the page the browser lands on.

## Installation

```toml
[dependencies]
laravel-debugbar = { path = "../rust-laravel-debugbar", features = ["database"] }
```

Leave out the `database` feature in an application without a database.

Register the provider in `src/app.rs`:

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(laravel_debugbar::DebugbarServiceProvider);
    })
```

## Usage

Log lines written with `tracing` show up on their own. To write to the bar directly, ask for it
in a handler, or use the helper anywhere else:

```rust
use laravel_debugbar::{Debugbar, debugbar};

pub async fn show(bar: Debugbar) -> View {
    bar.messages().unwrap().info("Rendering the dashboard");
    bar.time().unwrap().measure("Building the report", build_report);

    view("dashboard", data! {})
}

fn build_report() {
    debugbar().messages().unwrap().debug("Called from anywhere in the request");
}
```

Outside a request, or with the bar turned off, both give a detached bar, so the same code runs
in production and what it records is dropped.

## Configuration

| Variable | Default | |
| --- | --- | --- |
| `DEBUGBAR_ENABLED` | follows `APP_DEBUG` | Turns the bar on or off |
| `DEBUGBAR_PREFIX` | `/_debugbar` | Where the bar serves its assets and stored requests |
| `DEBUGBAR_STORAGE_PATH` | none | A directory to keep requests in; otherwise the last 100 are kept in memory |
| `DEBUGBAR_SLOW_QUERY_MS` | `100` | Queries slower than this are marked as slow |

Or change `DebugbarConfig` in `with_config`:

```rust
.with_config(|config, _| {
    config.section_mut::<laravel_debugbar::DebugbarConfig>().enabled = Some(false);
})
```

The bar exposes request data, so never turn it on in production.

## Good to know

- Laravel hides bound values from query listeners unless a query binds them with `bind_visible`,
  so queries show their placeholders and each binding's type.
- The bar belongs to the task that handles the request. Work started with `task::spawn` isn't
  collected.
- Views, events, cache and the HTTP client don't have their own tabs yet. Their `laravel::*`
  debug log lines appear under Messages when `LOG_LEVEL` lets them through.

## Demo

```shell
cargo run --example demo --features database -- serve
```

Then open <http://localhost:8000>.

## Development

```shell
cargo test --features database
cargo clippy --features database --all-targets -- -D warnings
```
