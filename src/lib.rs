#![doc = include_str!("../RUSTDOC.md")]

mod api;
mod commands;
mod http;
mod theme;

pub mod content;
pub mod llms;
pub mod openapi;
pub mod render;

use std::path::PathBuf;

use laravel::config::app::App;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::http::Request;

/// Decides who may open the docs. It runs on every request to a docs route.
pub type Gate = fn(&Request, &App) -> bool;

/// The docs' settings. Environment variables set the defaults, and a config file can replace the section.
///
/// | Field | Variable | Default |
/// | --- | --- | --- |
/// | `enabled` | `DOCS_ENABLED` | `true` |
/// | `path` | `DOCS_PATH` | `/docs` |
/// | `content_dir` | `DOCS_CONTENT_DIR` | `docs` |
/// | `title` | `DOCS_TITLE` | the application's name |
/// | `markdown` | `DOCS_MARKDOWN` | `false` |
/// | `api` | `DOCS_API` | `true` |
/// | `api_include` | `DOCS_API_INCLUDE` | `/api` |
/// | `api_version` | `DOCS_API_VERSION` | `1.0.0` |
/// | `api_servers` | `DOCS_API_SERVERS` | none |
/// | `openapi_file` | `DOCS_OPENAPI_FILE` | `storage/docs/openapi.json` |
#[derive(Clone)]
pub struct DocsConfig {
    pub enabled: bool,
    /// The URL prefix of every docs page.
    pub path: String,
    /// The folder of Markdown guides, relative to the application's base path.
    pub content_dir: PathBuf,
    /// The site title. `None` uses the application's name.
    pub title: Option<String>,
    /// Serve each guide's Markdown at `{page}.md`, and `llms.txt` and `llms-full.txt`. Off by default.
    pub markdown: bool,
    /// Serve the API reference and `openapi.json`.
    pub api: bool,
    /// Only routes whose URI starts with this prefix are documented. `None` documents every route.
    pub api_include: Option<String>,
    /// The `info.version` of the OpenAPI document.
    pub api_version: String,
    /// The `servers` of the OpenAPI document.
    pub api_servers: Vec<String>,
    /// Where `docs:openapi` writes the document and the docs read it from.
    pub openapi_file: PathBuf,
    /// Who may use the docs. The default allows the `local` environment only.
    pub gate: Gate,
}

impl DocsConfig {
    /// Allow only the `local` environment.
    #[must_use]
    pub fn local_only(_: &Request, app: &App) -> bool {
        app.env.is_local()
    }

    /// The URL prefix with a leading slash and no trailing one.
    #[must_use]
    pub fn base(&self) -> String {
        let trimmed = self.path.trim_matches('/');

        if trimmed.is_empty() {
            "/docs".to_owned()
        } else {
            format!("/{trimmed}")
        }
    }
}

impl Default for DocsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            path: "/docs".to_owned(),
            content_dir: PathBuf::from("docs"),
            title: None,
            markdown: false,
            api: true,
            api_include: Some("/api".to_owned()),
            api_version: "1.0.0".to_owned(),
            api_servers: Vec::new(),
            openapi_file: PathBuf::from("storage/docs/openapi.json"),
            gate: Self::local_only,
        }
    }
}

/// Registers the docs' routes and commands.
pub struct DocsServiceProvider;

impl ServiceProvider for DocsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        let defaults = DocsConfig::default();

        let include = match env.get::<String>("DOCS_API_INCLUDE") {
            Some(prefix) if prefix.trim().is_empty() || prefix.trim() == "*" => None,
            Some(prefix) => Some(prefix),
            None => defaults.api_include,
        };

        config.set(DocsConfig {
            enabled: env.get("DOCS_ENABLED").unwrap_or(defaults.enabled),
            path: env.get("DOCS_PATH").unwrap_or(defaults.path),
            content_dir: env
                .get::<String>("DOCS_CONTENT_DIR")
                .map_or(defaults.content_dir, PathBuf::from),
            title: env.get::<String>("DOCS_TITLE"),
            markdown: env.get("DOCS_MARKDOWN").unwrap_or(defaults.markdown),
            api: env.get("DOCS_API").unwrap_or(defaults.api),
            api_include: include,
            api_version: env.get("DOCS_API_VERSION").unwrap_or(defaults.api_version),
            api_servers: env
                .get::<String>("DOCS_API_SERVERS")
                .map(|list| {
                    list.split(',')
                        .map(|url| url.trim().to_owned())
                        .filter(|url| !url.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            openapi_file: env
                .get::<String>("DOCS_OPENAPI_FILE")
                .map_or(defaults.openapi_file, PathBuf::from),
            gate: defaults.gate,
        });
    }

    fn register(&self, app: &mut Registrar) {
        app.commands()
            .add::<commands::OpenApi>()
            .add::<commands::Check>()
            .add::<commands::MakeDoc>();

        let config = app.config().section::<DocsConfig>();
        if !config.enabled {
            return;
        }

        let base = config.base();
        let (api, markdown) = (config.api, config.markdown);
        app.routing()
            .web(move |route| http::routes(route, &base, api, markdown));
    }
}

/// Adds the docs to an application in one call.
///
/// ```ignore
/// use laravel_docs::DocsExt;
///
/// laravel::Application::configure().with_docs().run()
/// ```
pub trait DocsExt: Sized {
    /// Register the docs with their default settings, which the `DOCS_*` variables can change.
    #[must_use]
    fn with_docs(self) -> Self;

    /// Register the docs and adjust their settings. The `DOCS_*` variables still apply to every field you don't change.
    ///
    /// Use this *instead of* [`with_docs`](DocsExt::with_docs), not as well.
    ///
    /// ```ignore
    /// use laravel_docs::DocsExt;
    ///
    /// laravel::Application::configure()
    ///     .with_docs_config(|docs| {
    ///         docs.path = "/handbook".into();
    ///         docs.gate = |request, _app| request.header("x-staff") == Some("1");
    ///     })
    ///     .run()
    /// ```
    #[must_use]
    fn with_docs_config(self, configure: impl FnOnce(&mut DocsConfig) + 'static) -> Self;
}

impl DocsExt for ApplicationBuilder {
    fn with_docs(self) -> Self {
        self.with_docs_config(|_| {})
    }

    fn with_docs_config(self, configure: impl FnOnce(&mut DocsConfig) + 'static) -> Self {
        self.with_providers(|providers| {
            providers.add(DocsServiceProvider);
        })
        .with_config(move |config, _| configure(config.section_mut::<DocsConfig>()))
    }
}
