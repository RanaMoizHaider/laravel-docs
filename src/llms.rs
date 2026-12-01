//! Plain-text pages for AI agents: `llms.txt`, `llms-full.txt` and the Markdown twin of a page.

use crate::content::{Catalog, Page};

/// The Markdown an agent reads for one page: a title heading when the body lacks one, then the body.
#[must_use]
pub fn twin(page: &Page) -> String {
    let body = page.body.trim_end();
    let has_heading = body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .is_some_and(|line| line.starts_with("# "));

    if has_heading {
        format!("{body}\n")
    } else {
        format!("# {}\n\n{body}\n", page.title)
    }
}

/// The URL of a page's Markdown twin.
#[must_use]
pub fn twin_url(base: &str, page: &Page) -> String {
    if page.slug.is_empty() {
        format!("{base}/index.md")
    } else {
        format!("{base}/{}.md", page.slug)
    }
}

/// An index of the guides, in the `llms.txt` format.
#[must_use]
pub fn index(catalog: &Catalog, site: &str, base: &str, origin: &str, openapi: bool) -> String {
    let mut text =
        format!("# {site}\n\n> Documentation for {site}. Every page below is available as Markdown.\n\n## Guides\n\n");

    for page in catalog.listed() {
        let url = format!("{origin}{}", twin_url(base, page));
        match &page.description {
            Some(description) => text.push_str(&format!("- [{}]({url}): {description}\n", page.title)),
            None => text.push_str(&format!("- [{}]({url})\n", page.title)),
        }
    }

    if openapi {
        text.push_str(&format!("\n## API\n\n- [OpenAPI document]({origin}{base}/openapi.json): every documented route, as OpenAPI 3.1 JSON\n"));
    }

    text
}

/// Every guide in one text, for agents that read a single file.
#[must_use]
pub fn full(catalog: &Catalog, site: &str, base: &str, origin: &str) -> String {
    let mut text = format!("# {site}\n");

    for page in catalog.listed() {
        text.push_str(&format!(
            "\n---\n\nSource: {origin}{}\n\n{}",
            twin_url(base, page),
            twin(page)
        ));
    }

    text
}
