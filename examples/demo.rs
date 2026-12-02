//! A small application with the debug bar.
//!
//! ```shell
//! cargo run --example demo --features database -- serve
//! ```

use std::process::ExitCode;

use laravel::Application;
use laravel::db;
use laravel::prelude::*;
use laravel::view::Html;
use laravel_debugbar::{Debugbar, DebugbarServiceProvider};
use serde_json::{Value, json};

const PAGE: &str = r#"<!doctype html>
<html>
<head><title>Laravel Debugbar demo</title></head>
<body>
    <h1>Laravel Debugbar demo</h1>
    <p><a href="/leave">Redirect back here</a> · <a href="/fail">A failing page</a></p>
    <button onclick="fetch('/data', {headers: {'X-Requested-With': 'XMLHttpRequest'}})">Run an AJAX request</button>
</body>
</html>"#;

async fn home(debugbar: Debugbar) -> laravel::Result<Html> {
    debugbar.messages().unwrap().info("Hello from the handler");
    tracing::warn!(user = "barry", "A log line written with tracing");

    let name = "Rust";
    db::query!("SELECT {name} AS name, 1 + 1 AS two")
        .select()
        .await?;

    Ok(Html::raw(PAGE))
}

async fn data() -> laravel::Result<Json<Value>> {
    db::query!("SELECT 42 AS answer").select().await?;

    Ok(Json(json!({ "answer": 42 })))
}

async fn leave() -> Redirect {
    tracing::info!("Logged before the redirect");

    Redirect::to("/")
}

async fn fail() -> laravel::Result<String> {
    Err(laravel::abort_with(500, "The import broke"))
}

fn main() -> ExitCode {
    Application::configure()
        .with_envs([
            ("APP_ENV", "local"),
            ("APP_DEBUG", "true"),
            (
                "APP_KEY",
                "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            ),
            ("DATABASE_URL", "sqlite::memory:"),
            ("SESSION_DRIVER", "memory"),
            ("CACHE_STORE", "memory"),
            ("DEBUGBAR_STORAGE", "memory"),
        ])
        .with_providers(|providers| {
            providers.add(DebugbarServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/", home);
                route.get("/data", data);
                route.get("/leave", leave);
                route.get("/fail", fail);
            });
        })
        .run()
}
