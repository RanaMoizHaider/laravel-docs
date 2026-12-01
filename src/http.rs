//! The docs' pages and endpoints.

use std::fs;
use std::path::{Path, PathBuf};

use laravel::config::Section;
use laravel::config::app::App;
use laravel::http::{HeaderValue, Json, Next, Redirect, Request, Response, header, middleware};
use laravel::routing::{Params, Router};
use laravel::view::Html;
use serde_json::Value;

use crate::DocsConfig;
use crate::api;
use crate::content::{self, Catalog};
use crate::llms;
use crate::render;
use crate::theme::{ApiNav, Shell};

pub fn routes(route: &mut Router, base: &str, api: bool, markdown: bool) {
    route.prefix(base).middleware(authorize).group(|route| {
        route.get("/", home);
        if api {
            route.get("/openapi.json", spec);
            route.get("/api", reference);
        }
        if markdown {
            route.get("/llms.txt", llms_index);
            route.get("/llms-full.txt", llms_full);
        }
        route.get("/{*page}", page);
    });
}

#[middleware]
async fn authorize(
    config: Section<DocsConfig>,
    app: Section<App>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    laravel::abort_unless((config.gate)(&request, &app), 403)?;

    Ok(next.run(request).await)
}

fn not_found() -> laravel::Error {
    laravel::abort_with(404, "Page not found")
}

fn absolute(app: &App, path: &Path) -> PathBuf {
    if path.is_relative() {
        app.base_path.join(path)
    } else {
        path.to_path_buf()
    }
}

fn catalog(config: &DocsConfig, app: &App) -> std::sync::Arc<Catalog> {
    content::catalog(&absolute(app, &config.content_dir))
}

fn site(config: &DocsConfig, app: &App) -> String {
    config.title.clone().unwrap_or_else(|| app.name.clone())
}

fn load_spec(config: &DocsConfig, app: &App) -> Option<Value> {
    if !config.api {
        return None;
    }

    let text = fs::read_to_string(absolute(app, &config.openapi_file)).ok()?;

    serde_json::from_str(&text).ok()
}

fn text(content_type: &'static str, body: String) -> Response {
    Response::new(([(header::CONTENT_TYPE, HeaderValue::from_static(content_type))], body))
}

async fn home(config: Section<DocsConfig>, app: Section<App>) -> laravel::Result<Response> {
    serve(&config, &app, "")
}

async fn page(
    Params(path): Params<String>,
    config: Section<DocsConfig>,
    app: Section<App>,
) -> laravel::Result<Response> {
    serve(&config, &app, &path)
}

fn serve(config: &DocsConfig, app: &App, path: &str) -> laravel::Result<Response> {
    let path = path.trim_matches('/');
    let catalog = catalog(config, app);

    if let Some(slug) = path.strip_suffix(".md") {
        if !config.markdown {
            return Err(not_found());
        }

        let page = catalog
            .find(slug)
            .filter(|page| !page.hidden && page.redirect.is_none())
            .ok_or_else(not_found)?;

        return Ok(text("text/markdown; charset=UTF-8", llms::twin(page)));
    }

    let page = catalog.find(path).ok_or_else(not_found)?;

    if let Some(target) = &page.redirect {
        return Ok(Response::new(Redirect::to(target.clone())));
    }

    let base = config.base();
    let body = if page.body.trim_start().starts_with("# ") {
        page.body.clone()
    } else {
        format!("# {}\n\n{}", page.title, page.body)
    };
    let rendered = render::render(&body, &base, &page.slug);

    let nav = catalog.nav();
    let api_nav = api_nav(config, app);
    let (previous, next) = catalog.neighbours(&page.slug);
    let link = |page: &content::Page| (page.title.clone(), url(&base, &page.slug));
    let previous = previous.map(link);
    let next = next.map(link);

    let shell = Shell {
        site: &site(config, app),
        base: &base,
        title: &page.title,
        description: page.description.as_deref(),
        alternate: (config.markdown && !page.hidden).then(|| llms::twin_url(&base, page)),
        nav: &nav,
        api_nav: &api_nav,
        current: &page.slug,
        content: &rendered.html,
        headings: &rendered.headings,
        previous: previous.as_ref().map(|(title, href)| (title.as_str(), href.clone())),
        next: next.as_ref().map(|(title, href)| (title.as_str(), href.clone())),
        markdown: config.markdown,
        openapi: config.api,
    };

    Ok(Response::new(Html::raw(shell.render())))
}

fn url(base: &str, slug: &str) -> String {
    if slug.is_empty() {
        base.to_owned()
    } else {
        format!("{base}/{slug}")
    }
}

fn api_nav(config: &DocsConfig, app: &App) -> Vec<ApiNav> {
    load_spec(config, app)
        .map(|spec| api::render(&spec).nav)
        .unwrap_or_default()
}

async fn reference(config: Section<DocsConfig>, app: Section<App>) -> laravel::Result<Response> {
    let base = config.base();
    let catalog = catalog(&config, &app);
    let nav = catalog.nav();

    let (content, api_nav) = match load_spec(&config, &app) {
        Some(spec) => {
            let reference = api::render(&spec);
            (reference.html, reference.nav)
        }
        None => (
            "<h1>API Reference</h1><p class=\"notice\">The OpenAPI document hasn't been generated yet. Run <code>cargo run -- docs:openapi</code> to build it from your routes.</p>".to_owned(),
            Vec::new(),
        ),
    };

    let shell = Shell {
        site: &site(&config, &app),
        base: &base,
        title: "API Reference",
        description: None,
        alternate: None,
        nav: &nav,
        api_nav: &api_nav,
        current: "api",
        content: &content,
        headings: &[],
        previous: None,
        next: None,
        markdown: config.markdown,
        openapi: config.api,
    };

    Ok(Response::new(Html::raw(shell.render())))
}

async fn spec(config: Section<DocsConfig>, app: Section<App>) -> laravel::Result<Json<Value>> {
    load_spec(&config, &app)
        .map(Json)
        .ok_or_else(|| laravel::abort_with(404, "The OpenAPI document hasn't been generated. Run `docs:openapi`."))
}

fn origin() -> String {
    laravel::url::to("/").trim_end_matches('/').to_owned()
}

async fn llms_index(config: Section<DocsConfig>, app: Section<App>) -> Response {
    let catalog = catalog(&config, &app);
    let body = llms::index(&catalog, &site(&config, &app), &config.base(), &origin(), config.api);

    text("text/plain; charset=UTF-8", body)
}

async fn llms_full(config: Section<DocsConfig>, app: Section<App>) -> Response {
    let catalog = catalog(&config, &app);
    let body = llms::full(&catalog, &site(&config, &app), &config.base(), &origin());

    text("text/plain; charset=UTF-8", body)
}
