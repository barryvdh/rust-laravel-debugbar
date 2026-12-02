use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::session::Session;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::view::Html;
use laravel_debugbar::{Debugbar, DebugbarServiceProvider, MessagesLayer, debugbar};
use serde_json::Value;
use tracing::subscriber::DefaultGuard;
use tracing_subscriber::layer::SubscriberExt;

async fn page(bar: Debugbar) -> Html {
    bar.messages().unwrap().info("from the extractor");
    debugbar().messages().unwrap().warning("from the helper");
    tracing::info!(order = 42, "from tracing");

    Html::raw("<html><head></head><body><h1>Hi</h1></body></html>")
}

async fn data() -> Json<Value> {
    tracing::info!("building json");

    Json(json!({ "ok": true }))
}

async fn queries() -> laravel::Result<Json<Value>> {
    let id = 7_i64;
    db::query!("SELECT {id} AS id").select().await?;

    Ok(Json(json!({ "ok": true })))
}

/// Writes the lines Laravel itself logs for a view, an outgoing request and a cache read.
async fn framework() -> Json<Value> {
    tracing::debug!(target: "laravel::view", view = "orders.index", duration_ms = 0.25, "View rendered");
    tracing::debug!(target: "laravel::http::client", status = 200, duration_ms = 12.5, "GET https://example.com/orders 200 12.5ms");
    tracing::debug!(target: "laravel::cache", key = "orders", "Cache hit");
    tracing::debug!(target: "hyper_util::client::legacy::pool", "reuse idle connection");

    Json(json!({ "ok": true }))
}

async fn remember(session: Session) -> Json<Value> {
    session.put("cart", 3);

    Json(json!({ "ok": true }))
}

async fn background() -> laravel::Result<Json<Value>> {
    laravel::task::spawn(async {
        tracing::info!("from a spawned task");
    })
    .await?;

    Ok(Json(json!({ "ok": true })))
}

async fn fail() -> laravel::Result<String> {
    Err(laravel::abort_with(500, "the import broke"))
}

async fn leave() -> Redirect {
    tracing::info!("before the redirect");

    Redirect::to("/page")
}

fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_DEBUG", "true"),
            ("DATABASE_URL", "sqlite::memory:"),
            ("DEBUGBAR_ENABLED", "true"),
            ("DEBUGBAR_STORAGE", "memory"),
        ])
        .with_providers(|providers| {
            providers.add(DebugbarServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/page", page);
                route.get("/data", data);
                route.get("/queries", queries);
                route.get("/framework", framework);
                route.get("/remember", remember);
                route.get("/background", background);
                route.get("/fail", fail);
                route.get("/leave", leave);
            });
        })
}

fn create() -> Application {
    configure().create()
}

/// Tests don't start the application's logger, so they install the layer the provider registers.
fn log_to_the_bar() -> DefaultGuard {
    tracing::subscriber::set_default(tracing_subscriber::registry().with(MessagesLayer::default()))
}

/// The dataset a response's `phpdebugbar-id` header points to.
async fn dataset(app: &Application, response: &TestResponse) -> Value {
    let id = response
        .header("phpdebugbar-id")
        .expect("a debug bar id header");

    app.get(format!("/_debugbar/open?op=get&id={id}"))
        .await
        .json()
}

#[laravel::test(app = create)]
async fn pages_get_the_bar_with_their_messages(app: Application) {
    let _logger = log_to_the_bar();
    let response = app.get("/page").await;

    response.assert_ok();
    let html = response.text();
    assert!(html.contains("phpdebugbar"));
    assert!(html.contains("/_debugbar/assets?type=js"));
    assert!(html.contains("from the extractor"));
    assert!(html.contains("from the helper"));
    assert!(html.contains("from tracing"));
    assert!(html.contains(r#""method":"GET""#));
    assert!(html.contains(r#""uri":"/page""#));
    assert!(html.contains(r#""route":"/page""#));
}

#[laravel::test(app = create)]
async fn other_responses_point_to_their_stored_dataset(app: Application) {
    let _logger = log_to_the_bar();
    let response = app.get("/data").await;

    response.assert_ok().assert_json(json!({ "ok": true }));
    let data = dataset(&app, &response).await;
    assert_eq!(data["__meta"]["uri"], "/data");
    assert!(data["messages"].to_string().contains("building json"));
}

#[laravel::test(app = create)]
async fn the_assets_are_served(app: Application) {
    app.get("/_debugbar/assets?type=js")
        .await
        .assert_ok()
        .assert_header("content-type", "text/javascript");
    app.get("/_debugbar/assets?type=css")
        .await
        .assert_ok()
        .assert_header("content-type", "text/css");
}

#[laravel::test(app = create)]
async fn queries_are_collected(app: Application) {
    let response = app.get("/queries").await;

    response.assert_ok();
    let data = dataset(&app, &response).await;
    let statements = data["queries"]["statements"]
        .as_array()
        .expect("statements");
    let statement = statements
        .iter()
        .find(|statement| statement["sql"].to_string().contains("AS id"))
        .expect("the handler's query");
    assert!(statement.to_string().contains("package.rs:"));
    assert!(statement.to_string().contains("<i64>"));
    assert!(data["time"]["measures"].to_string().contains("AS id"));
}

#[laravel::test(app = create)]
async fn framework_lines_go_to_their_own_tabs(app: Application) {
    let _logger = log_to_the_bar();

    let response = app.get("/framework").await;

    let data = dataset(&app, &response).await;
    assert!(data["templates"].to_string().contains("orders.index"));
    assert!(
        data["http"]
            .to_string()
            .contains("https://example.com/orders")
    );
    assert!(data["cache"].to_string().contains("Cache hit"));
    assert!(!data["messages"].to_string().contains("Cache hit"));
    assert!(!data["messages"].to_string().contains("View rendered"));
    assert!(
        !data["messages"]
            .to_string()
            .contains("reuse idle connection")
    );
}

#[laravel::test(app = create)]
async fn reported_errors_are_collected(app: Application) {
    let response = app.get("/fail").await;

    response.assert_status(500);
    assert!(response.text().contains("phpdebugbar"));
    assert!(response.text().contains("the import broke"));
}

#[laravel::test(app = create)]
async fn data_survives_a_redirect(app: Application) {
    let _logger = log_to_the_bar();
    let redirect = app.get("/leave").await;
    redirect.assert_redirect_to("/page");

    let response = app.get("/page").with_cookies_from(&redirect).await;

    response.assert_ok();
    assert!(response.text().contains("before the redirect"));
}

#[laravel::test(app = create)]
async fn the_session_is_shown_with_its_token_masked(app: Application) {
    let response = app.get("/remember").await;

    let data = dataset(&app, &response).await;
    assert_eq!(data["session"]["cart"], 3);
    assert_eq!(data["session"]["_token"], "***");
}

#[laravel::test(app = create)]
async fn spawned_tasks_log_to_the_request_that_started_them(app: Application) {
    let _logger = log_to_the_bar();

    let response = app.get("/background").await;

    let data = dataset(&app, &response).await;
    assert!(data["messages"].to_string().contains("from a spawned task"));
}

#[laravel::test]
async fn the_bar_is_off_without_app_debug() {
    let app = configure()
        .with_envs([("APP_DEBUG", "false"), ("DEBUGBAR_ENABLED", "")])
        .create();

    let response = app.get("/page").await;

    response.assert_ok();
    assert!(!response.text().contains("phpdebugbar"));
    app.get("/data")
        .await
        .assert_header_missing("phpdebugbar-id");
}

#[laravel::test]
async fn the_bar_is_off_in_tests_unless_it_is_turned_on() {
    let app = configure().with_envs([("DEBUGBAR_ENABLED", "")]).create();

    assert!(!app.get("/page").await.text().contains("phpdebugbar"));
}

#[laravel::test]
async fn the_bar_can_be_turned_off_in_debug_mode() {
    let app = configure()
        .with_envs([("DEBUGBAR_ENABLED", "false")])
        .create();

    assert!(!app.get("/page").await.text().contains("phpdebugbar"));
}
