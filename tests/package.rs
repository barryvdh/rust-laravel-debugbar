use laravel::db;
use laravel::foundation::ApplicationBuilder;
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
        .with_envs([("APP_DEBUG", "true"), ("DATABASE_URL", "sqlite::memory:")])
        .with_providers(|providers| {
            providers.add(DebugbarServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/page", page);
                route.get("/data", data);
                route.get("/queries", queries);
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
    tracing::subscriber::set_default(tracing_subscriber::registry().with(MessagesLayer))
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

#[laravel::test]
async fn the_bar_follows_app_debug() {
    let app = configure().with_envs([("APP_DEBUG", "false")]).create();

    let response = app.get("/page").await;

    response.assert_ok();
    assert!(!response.text().contains("phpdebugbar"));
    app.get("/data")
        .await
        .assert_header_missing("phpdebugbar-id");
}

#[laravel::test]
async fn the_bar_can_be_turned_off_in_debug_mode() {
    let app = configure()
        .with_envs([("DEBUGBAR_ENABLED", "false")])
        .create();

    assert!(!app.get("/page").await.text().contains("phpdebugbar"));
}
