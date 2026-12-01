A documentation site and API reference for Laravel Rust applications.

Write guides in Markdown, get an OpenAPI document built from your routes, and give AI agents plain-text pages. This page is the reference. The [README](https://github.com/RanaMoizHaider/laravel-docs#readme) has the short version.

# Setup

Add the crate, then register it with [`DocsExt::with_docs`]:

```rust,ignore
use std::process::ExitCode;

use laravel::Application;
use laravel_docs::DocsExt;

fn main() -> ExitCode {
    Application::configure().with_docs().run()
}
```

Put guides in `docs/` and open `/docs`. The docs' routes use the framework's `web` middleware group, so the application needs an `APP_KEY`.

To change settings in code, call [`DocsExt::with_docs_config`] *instead of* `with_docs`. Use one or the other, not both.

```rust,ignore
Application::configure()
    .with_docs_config(|docs| {
        docs.path = "/handbook".into();
        docs.title = Some("Acme Handbook".into());
    })
    .run()
```

# Settings

[`DocsConfig`] holds every setting. Each field has an environment variable that sets its default, listed in the struct's documentation.

# Guides

Every `.md` file under [`DocsConfig::content_dir`] is a [`content::Page`]. The URL follows the path below the folder, so `guide/install.md` is `/docs/guide/install`. `index.md` and `_index.md` take the folder's own URL, and an `_index.md` makes the folder a named group in the sidebar.

Front matter is flat `key: value` lines between `---` fences. Unknown keys are ignored, and a line that isn't `key: value` is reported by `docs:check`.

| Key | Meaning |
| --- | --- |
| `title` | Sidebar and tab title. Defaults to the first `# ` heading, then the file name |
| `description` | Meta description and the page's line in `llms.txt` |
| `order` | Sorts pages in a folder, lower first, then by title. Must be a whole number |
| `hidden` | `true` leaves the page out of the sidebar, `llms.txt` and the Markdown twins |
| `redirect` | Visitors are sent to this URL |

Links written as relative `.md` files, such as `[config](config.md)` or `[home](../index.md)`, become page URLs. The folder of a page is the folder of its slug, so links resolve the same way they do in an editor or on GitHub.

The content folder is scanned on each request and rebuilt when a file's path, size or modification time changes, so edits need no restart.

## Safety of rendered content

[`render::render`] turns Markdown into HTML with a table of contents and unique heading anchors. Raw HTML in the source is shown as text, and `javascript:`, `data:` and `vbscript:` link targets are replaced with `#`. Treat guides as trusted input all the same, since they are written by people with access to your repository.

# API reference

`docs:openapi` reads the route table and writes an OpenAPI 3.1 document with [`openapi::generate`]. The result is deterministic, so it diffs cleanly in version control. `/docs/openapi.json` serves the file and `/docs/api` draws it.

For each route the document holds:

- the HTTP methods (`HEAD` is dropped, and `ANY` expands to the usual verbs)
- the path, with `{id}`-style parameters and wildcard or optional segments written as plain parameters
- a tag from the first path segment after the `/api` prefix
- an `operationId` from the handler's path, kept unique
- the middleware names, and a security requirement plus `401` response when the middleware mentions auth

Only routes under [`DocsConfig::api_include`] are included, and the docs' own routes never are. [`openapi::validate`] checks a document for mistakes such as a path parameter missing from its path, and `docs:check` runs it.

The document describes routes, not request and response bodies. The framework does not expose handler types to packages, so schemas wait for a later release. The document is a file because console commands can read the route table and HTTP handlers cannot. Run `docs:openapi` when routes change, for example in your build.

# For AI agents

With [`DocsConfig::markdown`] on, each listed guide is also served as `text/markdown` at `{page}.md`, and the site serves `llms.txt` (an index with descriptions) and `llms-full.txt` (every guide in one text). The builders live in the [`llms`] module. Hidden pages and redirects are never listed or served as Markdown. Guide pages carry `<link rel="alternate" type="text/markdown">` while the flag is on.

# Who can see the docs

Every docs route runs through [`DocsConfig::gate`], a [`Gate`] function of the request and the application. The default allows the `local` environment only.

```rust,ignore
Application::configure()
    .with_docs_config(|docs| {
        docs.gate = |request, _app| request.header("x-staff-token") == Some("s3cret");
    })
    .run()
```

A denied request gets `403`. The gate is a plain function pointer, so it cannot capture state. Read what it needs from the request or the environment.

# Commands

| Command | Does |
| --- | --- |
| `docs:openapi [--out FILE] [--stdout]` | Build the OpenAPI document. Exits `1` if it fails validation |
| `docs:check` | Check front matter, guide links and the OpenAPI file. Exits `1` on a problem |
| `make:doc <path> [--title T]` | Create a guide. Refuses to overwrite a file or leave the content folder |

# Testing

Boot the application with the framework's test helpers and open the gate:

```rust,ignore
use laravel::testing::MakesHttpRequests;

#[tokio::test]
async fn the_docs_open() {
    let app = laravel::Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_docs_config(|docs| docs.gate = |_, _| true)
        .create();

    app.get("/docs").await.assert_successful();
}
```

# Modules

- [`content`]: loading guides, front matter, slugs and the navigation tree
- [`render`]: Markdown to HTML, heading anchors and link resolution
- [`openapi`]: building and validating the OpenAPI document from routes
- [`llms`]: the `llms.txt` and Markdown-twin builders
