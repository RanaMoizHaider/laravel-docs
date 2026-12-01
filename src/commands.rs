//! The `docs:*` and `make:doc` console commands.

use std::fs;
use std::path::{Component, Path, PathBuf};

use laravel::Application;
use laravel::console::{Console, clap};

use crate::content::{self, internal_slug};
use crate::openapi::{self, Options, RouteSpec};
use crate::{DocsConfig, render};

fn absolute(app: &Application, path: &Path) -> PathBuf {
    if path.is_relative() {
        app.config().app.base_path.join(path)
    } else {
        path.to_path_buf()
    }
}

/// Write the OpenAPI document built from the application's routes.
#[derive(clap::Parser)]
#[command(name = "docs:openapi")]
pub struct OpenApi {
    /// Write to this file instead of the configured one.
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,
    /// Print the document instead of writing a file.
    #[arg(long)]
    stdout: bool,
}

#[laravel::console::command]
impl OpenApi {
    async fn handle(self, app: &Application, console: &mut Console) -> laravel::Result<u8> {
        let config = app.config().section::<DocsConfig>();
        let routes: Vec<RouteSpec> = app.routes().iter().map(RouteSpec::from).collect();

        let options = Options {
            title: config.title.clone().unwrap_or_else(|| app.config().app.name.clone()),
            version: config.api_version.clone(),
            servers: config.api_servers.clone(),
            include: config.api_include.clone(),
            docs_prefix: config.base(),
        };

        let document = openapi::generate(&routes, &options);
        let problems = openapi::validate(&document);
        if !problems.is_empty() {
            for problem in &problems {
                console.error(problem);
            }
            return Ok(1);
        }

        let json = serde_json::to_string_pretty(&document)?;

        if self.stdout {
            console.line(json);
            return Ok(0);
        }

        let target = absolute(app, self.out.as_deref().unwrap_or(&config.openapi_file));
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&target, format!("{json}\n"))?;

        let operations: usize = document["paths"].as_object().map_or(0, |paths| {
            paths
                .values()
                .filter_map(|item| item.as_object())
                .map(|item| item.len())
                .sum()
        });
        console.success(format!("Wrote {operations} operations to {}", target.display()));

        Ok(0)
    }
}

/// Check the guides for broken links and bad front matter, and the OpenAPI document for mistakes.
#[derive(clap::Parser)]
#[command(name = "docs:check")]
pub struct Check;

#[laravel::console::command]
impl Check {
    async fn handle(self, app: &Application, console: &mut Console) -> laravel::Result<u8> {
        let config = app.config().section::<DocsConfig>();
        let catalog = content::catalog(&absolute(app, &config.content_dir));

        let mut problems: Vec<String> = catalog.problems.clone();

        for page in &catalog.pages {
            for destination in render::links(&page.body) {
                if let Some(slug) = internal_slug(&page.slug, &destination)
                    && catalog.find(&slug).is_none()
                {
                    problems.push(format!(
                        "{}: the link `{destination}` points at a page that doesn't exist",
                        page.source.display()
                    ));
                }
            }
        }

        if config.api {
            let file = absolute(app, &config.openapi_file);
            if let Ok(text) = fs::read_to_string(&file) {
                match serde_json::from_str(&text) {
                    Ok(document) => problems.extend(
                        openapi::validate(&document)
                            .into_iter()
                            .map(|problem| format!("{}: {problem}", file.display())),
                    ),
                    Err(error) => problems.push(format!("{}: not valid JSON ({error})", file.display())),
                }
            }
        }

        if problems.is_empty() {
            console.success(format!("Checked {} pages. No problems found.", catalog.pages.len()));
            return Ok(0);
        }

        for problem in &problems {
            console.error(problem);
        }

        Ok(1)
    }
}

/// Create a guide with front matter.
#[derive(clap::Parser)]
#[command(name = "make:doc")]
pub struct MakeDoc {
    /// The page's path below the docs folder, such as `guide/install`.
    path: String,
    /// The page's title. Defaults to the last part of the path.
    #[arg(long)]
    title: Option<String>,
}

#[laravel::console::command]
impl MakeDoc {
    async fn handle(self, app: &Application, console: &mut Console) -> laravel::Result<u8> {
        let config = app.config().section::<DocsConfig>();
        let relative = Path::new(self.path.trim_end_matches(".md"));

        if relative.components().any(|part| !matches!(part, Component::Normal(_))) {
            console.error("The path must stay inside the docs folder, for example `guide/install`.");
            return Ok(1);
        }

        let target = absolute(app, &config.content_dir).join(relative).with_extension("md");
        if target.exists() {
            console.error(format!("{} already exists.", target.display()));
            return Ok(1);
        }

        let title = self.title.unwrap_or_else(|| {
            content::humanize(
                relative
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Untitled"),
            )
        });

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&target, format!("---\ntitle: {title}\norder: 0\n---\n\n# {title}\n\n"))?;

        console.success(format!("Created {}", target.display()));

        Ok(0)
    }
}
