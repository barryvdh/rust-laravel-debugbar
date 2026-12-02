# Laravel Debugbar for Rust

A debug bar for [Laravel for Rust](https://github.com/laravel/rust) applications. It is a thin
adapter around the framework-agnostic [`debugbar`](https://crates.io/crates/debugbar) crate, the Rust port of
[php-debugbar](https://github.com/php-debugbar/php-debugbar).

While `APP_DEBUG` is on, and the environment isn't `production` or `testing`, every HTML page
gets the bar. It shows:

- **Messages**: everything logged with `tracing` during the request, plus your own messages
- **Request**: method, URI, matched route, query, headers and cookies
- **Timeline**: the request's duration, with each query and outgoing request on it
- **Exceptions**: the failures Laravel reports (errors with a `5xx` status)
- **Database**: every query, with its duration, connection and the line that ran it
- **Views**: the views that were rendered
- **HTTP**: the requests sent with Laravel's HTTP client
- **Cache** and **Redis**: the keys read and written, and the commands sent
- **Session**: the session's data, with tokens masked

Tabs without anything to show are hidden. Console commands and queued jobs are recorded too, and
appear in the bar's list of earlier requests as `CLI` and `JOB`. With `file` storage, that
includes the ones run in another process.

JSON and AJAX responses point to their data with a header, so the bar picks them up as they
happen. Data collected before a redirect is shown on the page the browser lands on.

## Installation

```toml
[dependencies]
laravel-debugbar = { version = "0.1", features = ["database"] }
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
| `DEBUGBAR_ENABLED` | unset | Turns the bar on or off, whatever the environment |
| `DEBUGBAR_PREFIX` | `/_debugbar` | Where the bar serves its assets and stored requests |
| `DEBUGBAR_STORAGE` | `file` | `file` keeps requests across restarts; `memory` keeps the last 100 |
| `DEBUGBAR_STORAGE_PATH` | `storage/debugbar` | The directory for file storage |
| `DEBUGBAR_STORAGE_HOURS` | `24` | Stored requests older than this are deleted |
| `DEBUGBAR_OPEN_STORAGE` | `false` | Lets every address read the stored requests, instead of only local and private ones |
| `DEBUGBAR_COLLECT_SESSION` | `true` | Shows the session's data |
| `DEBUGBAR_EDITOR` | none | The editor that file links open, such as `vscode`, `phpstorm`, `cursor` or `zed` |
| `DEBUGBAR_SLOW_QUERY_MS` | `100` | Queries slower than this are marked as slow |

Or change `DebugbarConfig` in `with_config`:

```rust
.with_config(|config, _| {
    config.section_mut::<laravel_debugbar::DebugbarConfig>().enabled = Some(false);
})
```

Add `storage/debugbar` to your `.gitignore`.

## Security

The bar exposes request data, so never turn it on in production. As with Laravel Debugbar for
PHP, it only shows while `APP_DEBUG` is on, it stays off in `production` and `testing`, and the
stored requests can only be read from local and private addresses.

One thing differs from PHP: there is no `require-dev`. The crate is compiled into your release
binary too, and only the settings above keep it off. To leave it out of release builds
altogether, make it an optional dependency behind a feature of your application:

```toml
[dependencies]
laravel-debugbar = { version = "0.1", features = ["database"], optional = true }

[features]
debugbar = ["dep:laravel-debugbar"]
```

```rust
.with_providers(|providers| {
    #[cfg(feature = "debugbar")]
    providers.add(laravel_debugbar::DebugbarServiceProvider);
})
```

Then develop with `--features debugbar` and build releases without it.

## Good to know

- Laravel hides bound values from query listeners unless a query binds them with `bind_visible`,
  so queries show their placeholders and each binding's type.
- Work started with `laravel::task::spawn` is collected with the request that started it. A
  plain `tokio::spawn` isn't, unless you carry the tracing span into it.
- Long-running commands such as `serve` and `queue:work` aren't recorded; each job a worker
  runs is.
- Views and HTTP requests come from the lines Laravel logs about them, so they show a name and
  a duration, not the view's data or the response. The same goes for Cache and Redis. Mail
  lines appear under Messages.
- Transport crates such as `hyper` and `sqlx`, and everything at the `trace` level, are left out
  of Messages.

## Demo

```shell
cargo run --example demo --features database -- serve
```

Then open the URL it prints.

## Development

```shell
cargo test --features database
cargo clippy --features database --all-targets -- -D warnings
```
