//! The reference app: a small application with docs and API routes, driven through HTTP and the console.

use std::path::PathBuf;

use laravel::Application;
use laravel::http::Json;
use laravel::routing::Params;
use laravel::testing::{MakesConsoleRequests, MakesHttpRequests};
use laravel_docs::{DocsConfig, DocsExt};
use serde_json::{Value, json};

async fn show_user(Params(id): Params<String>) -> Json<Value> {
    Json(json!({ "id": id }))
}

async fn store_user() -> Json<Value> {
    Json(json!({ "created": true }))
}

async fn about() -> &'static str {
    "about"
}

fn scratch(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("laravel-docs-tests-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();

    path
}

fn app_with(name: &str, configure: impl FnOnce(&mut DocsConfig) + 'static) -> Application {
    let spec = scratch(name).join("openapi.json");

    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_docs_config(move |docs| {
            docs.content_dir = "tests/fixtures/docs".into();
            docs.openapi_file = spec;
            docs.gate = |_, _| true;
            configure(docs);
        })
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.get("/users/{id}", show_user);
                route.post("/users", store_user);
            });
            routing.web(|route| {
                route.get("/about", about);
            });
        })
        .create()
}

fn app(name: &str) -> Application {
    app_with(name, |_| {})
}

#[tokio::test]
async fn the_home_page_renders_with_navigation_and_escapes_raw_html() {
    let app = app("home");

    let response = app.get("/docs").await;

    response
        .assert_successful()
        .assert_see("<h1 id=\"welcome\">Welcome</h1>")
        .assert_see("Skip to content")
        .assert_see("href=\"/docs/guide/install\"")
        .assert_see("aria-current=\"page\"")
        .assert_see("&lt;script&gt;")
        .assert_dont_see_html("<script>alert");
}

#[tokio::test]
async fn a_guide_has_a_table_of_contents_unique_anchors_and_neighbours() {
    let app = app("guide");

    let response = app.get("/docs/guide/install").await;

    response
        .assert_successful()
        .assert_see("<title>Installation · ")
        .assert_see("id=\"requirements\"")
        .assert_see("id=\"requirements-1\"")
        .assert_see("On this page")
        .assert_see("href=\"/docs/guide/config\"")
        .assert_see("rel=\"prev\"")
        .assert_see("rel=\"next\"")
        .assert_see("name=\"description\" content=\"How to install the app.\"");
}

#[tokio::test]
async fn section_pages_and_unknown_pages() {
    let app = app("sections");

    app.get("/docs/guide")
        .await
        .assert_successful()
        .assert_see("Everything about using the app.");
    app.get("/docs/guide/nope").await.assert_status(404);
}

#[tokio::test]
async fn hidden_pages_are_reachable_but_not_listed_and_redirects_redirect() {
    let app = app("hidden");

    app.get("/docs/reference/secret").await.assert_successful();
    app.get("/docs")
        .await
        .assert_dont_see("href=\"/docs/reference/secret\"");
    app.get("/docs/reference/moved")
        .await
        .assert_redirect_to("/docs/guide/install");
}

#[tokio::test]
async fn the_default_gate_only_lets_the_local_environment_in() {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_docs_config(|docs| docs.content_dir = "tests/fixtures/docs".into())
        .create();

    app.get("/docs").await.assert_status(403);
}

#[tokio::test]
async fn disabled_docs_register_no_routes() {
    let app = app_with("disabled", |docs| docs.enabled = false);

    app.get("/docs").await.assert_status(404);
    app.get("/docs/openapi.json").await.assert_status(404);
}

#[tokio::test]
async fn markdown_twins_are_off_by_default() {
    let app = app("twins-off");

    app.get("/docs/guide/install.md").await.assert_status(404);
    app.get("/docs/llms.txt").await.assert_status(404);
    app.get("/docs/guide/install").await.assert_dont_see("text/markdown");
}

#[tokio::test]
async fn markdown_twins_serve_the_source() {
    let app = app_with("twins-on", |docs| docs.markdown = true);

    let response = app.get("/docs/guide/install.md").await;
    response
        .assert_successful()
        .assert_header_contains("content-type", "text/markdown")
        .assert_see("# Installation")
        .assert_see("cargo add laravel-docs")
        .assert_dont_see("<h1");

    // A section's landing page is its folder's `_index.md`, and the home page answers to `index.md`.
    app.get("/docs/guide.md")
        .await
        .assert_successful()
        .assert_see("Everything about using the app.");
    app.get("/docs/index.md")
        .await
        .assert_successful()
        .assert_see("# Welcome");

    // An unversioned `.md` URL is served directly and never redirected to HTML.
    app.get("/docs/guide/config.md").await.assert_status(200);

    app.get("/docs/reference/secret.md").await.assert_status(404);
    app.get("/docs/reference/moved.md").await.assert_status(404);
    app.get("/docs/guide/nope.md").await.assert_status(404);

    app.get("/docs/guide/install")
        .await
        .assert_see("rel=\"alternate\" type=\"text/markdown\" href=\"/docs/guide/install.md\"");
}

#[tokio::test]
async fn llms_files_list_the_guides() {
    let app = app_with("llms", |docs| docs.markdown = true);

    app.get("/docs/llms.txt")
        .await
        .assert_successful()
        .assert_see("- [Installation](")
        .assert_see("/docs/guide/install.md): How to install the app.")
        .assert_see("openapi.json")
        .assert_dont_see("Secret")
        .assert_dont_see("Moved");

    app.get("/docs/llms-full.txt")
        .await
        .assert_successful()
        .assert_see("Source: ")
        .assert_see("Run `cargo add laravel-docs`")
        .assert_see("| `DOCS_PATH` | `/docs` |")
        .assert_dont_see("Hidden from navigation");
}

#[tokio::test]
async fn the_api_reference_asks_for_the_document_until_it_is_generated() {
    let app = app("api-missing");

    app.get("/docs/api")
        .await
        .assert_successful()
        .assert_see("docs:openapi");
    app.get("/docs/openapi.json").await.assert_status(404);
}

#[tokio::test]
async fn docs_openapi_builds_the_document_from_the_routes() {
    let app = app("api-built");

    app.command("docs:openapi")
        .await
        .assert_successful()
        .assert_error_output_contains("operations");

    let document: Value = app.get("/docs/openapi.json").await.assert_successful().json();
    assert_eq!(document["openapi"], "3.1.0");
    assert!(document["paths"]["/api/users/{id}"]["get"].is_object());
    assert!(document["paths"]["/api/users"]["post"].is_object());
    assert!(
        document["paths"]["/about"].is_null(),
        "only /api routes are included by default"
    );
    assert!(document["paths"]["/docs"].is_null() && document["paths"]["/docs/api"].is_null());
    assert_eq!(
        document["paths"]["/api/users/{id}"]["get"]["parameters"][0]["name"],
        "id"
    );

    app.get("/docs/api")
        .await
        .assert_successful()
        .assert_see("<h2 id=\"users\">Users</h2>")
        .assert_see("/api/users/{id}")
        .assert_see("method post");

    // Each tab shows its own sidebar: guides on guide pages, the tags nested under "All operations" on the API page.
    app.get("/docs/guide/install")
        .await
        .assert_see("<a href=\"/docs/api\">API Reference</a>")
        .assert_see("<a href=\"/docs/guide/config\">")
        .assert_dont_see("href=\"/docs/api#users\"");

    app.get("/docs/api")
        .await
        .assert_see("<a href=\"/docs/api\" aria-current=\"page\">API Reference</a>")
        .assert_see("All operations</a><ul><li><a href=\"/docs/api#users\">Users</a>")
        .assert_dont_see("<a href=\"/docs/guide/config\">");
}

#[tokio::test]
async fn docs_openapi_can_print_the_document_and_include_every_route() {
    let app = app_with("api-all", |docs| docs.api_include = None);

    let output = app.command("docs:openapi --stdout").await;
    output
        .assert_successful()
        .assert_output_contains("\"openapi\": \"3.1.0\"")
        .assert_output_contains("/about");
}

#[tokio::test]
async fn the_document_is_the_same_every_time() {
    let app = app("api-stable");

    app.command("docs:openapi --stdout").await.assert_successful();
    let first = app.command("docs:openapi --stdout").await;
    let second = app.command("docs:openapi --stdout").await;

    assert_eq!(first.output(), second.output());
}

#[tokio::test]
async fn docs_check_passes_on_good_guides_and_fails_on_broken_ones() {
    app("check-good")
        .command("docs:check")
        .await
        .assert_successful()
        .assert_error_output_contains("No problems");

    let broken = app_with("check-bad", |docs| docs.content_dir = "tests/fixtures/broken".into());
    broken
        .command("docs:check")
        .await
        .assert_failed()
        .assert_error_output_contains("not a pair")
        .assert_error_output_contains("nowhere.md");
}

#[tokio::test]
async fn make_doc_scaffolds_a_page_and_refuses_to_overwrite_or_escape() {
    let directory = scratch("make-doc");
    let target = directory.clone();
    let app = app_with("make-doc-app", move |docs| docs.content_dir = target);

    app.command("make:doc guide/getting-started").await.assert_successful();
    let file = directory.join("guide/getting-started.md");
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(written.contains("title: Getting started"));
    assert!(written.contains("# Getting started"));

    app.command("make:doc guide/getting-started")
        .await
        .assert_failed()
        .assert_error_output_contains("already exists");
    app.command("make:doc ../escape").await.assert_failed();

    app.get("/docs/guide/getting-started")
        .await
        .assert_successful()
        .assert_see("Getting started");
}

#[tokio::test]
async fn edited_guides_show_up_without_a_restart() {
    let directory = scratch("live");
    std::fs::write(directory.join("index.md"), "# One\n").unwrap();
    let target = directory.clone();
    let app = app_with("live-app", move |docs| docs.content_dir = target);

    app.get("/docs").await.assert_see("<h1 id=\"one\">One</h1>");

    std::fs::write(directory.join("index.md"), "# Two and more\n").unwrap();
    app.get("/docs").await.assert_see("Two and more");
}
