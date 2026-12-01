//! The default theme: one HTML shell around a page's content.

use crate::content::NavNode;
use crate::render::{Heading, escape};

const LAYOUT: &str = include_str!("../resources/theme.html");
const CSS: &str = include_str!("../resources/theme.css");

/// An entry of the API reference in the sidebar.
pub struct ApiNav {
    pub tag: String,
    pub anchor: String,
}

/// Everything the shell needs to draw a page.
pub struct Shell<'a> {
    pub site: &'a str,
    pub base: &'a str,
    pub title: &'a str,
    pub description: Option<&'a str>,
    /// The URL of the page's Markdown twin, advertised to agents when the twins are enabled.
    pub alternate: Option<String>,
    pub nav: &'a [NavNode],
    pub api_nav: &'a [ApiNav],
    pub current: &'a str,
    pub content: &'a str,
    pub headings: &'a [Heading],
    pub previous: Option<(&'a str, String)>,
    pub next: Option<(&'a str, String)>,
    pub markdown: bool,
    pub openapi: bool,
}

impl Shell<'_> {
    /// The finished HTML document.
    #[must_use]
    pub fn render(&self) -> String {
        let page_title = if self.title.is_empty() || self.title == self.site {
            escape(self.site)
        } else {
            format!("{} · {}", escape(self.title), escape(self.site))
        };

        let description = self
            .description
            .map(|text| format!("<meta name=\"description\" content=\"{}\">\n", escape(text)))
            .unwrap_or_default();

        let alternate = self
            .alternate
            .as_ref()
            .map(|href| {
                format!(
                    "<link rel=\"alternate\" type=\"text/markdown\" href=\"{}\">\n",
                    escape(href)
                )
            })
            .unwrap_or_default();

        let mut machine = String::new();
        if self.markdown {
            machine.push_str(&format!("<a href=\"{}/llms.txt\">llms.txt</a>", escape(self.base)));
        }
        if self.openapi {
            machine.push_str(&format!(
                "<a href=\"{}/openapi.json\">openapi.json</a>",
                escape(self.base)
            ));
        }

        LAYOUT
            .replace("{{page_title}}", &page_title)
            .replace("{{description}}", &description)
            .replace("{{alternate}}", &alternate)
            .replace("{{css}}", CSS)
            .replace("{{home}}", &escape(&home(self.base)))
            .replace("{{site}}", &escape(self.site))
            .replace("{{machine_links}}", &machine)
            .replace("{{tabs}}", &self.tabs_html())
            .replace("{{body_class}}", if self.has_tabs() { "has-tabs" } else { "" })
            .replace("{{nav}}", &self.nav_html())
            .replace("{{toc}}", &self.toc_html())
            .replace("{{pager}}", &self.pager_html())
            .replace("{{content}}", self.content)
    }

    /// Whether the header offers both the guides and the API reference as tabs.
    fn has_tabs(&self) -> bool {
        !self.nav.is_empty() && self.openapi && (!self.api_nav.is_empty() || self.current == "api")
    }

    fn tabs_html(&self) -> String {
        if !self.has_tabs() {
            return String::new();
        }

        let on_api = self.current == "api";
        let tab = |href: String, label: &str, active: bool| {
            let aria = if active { " aria-current=\"page\"" } else { "" };
            format!("<a href=\"{}\"{aria}>{label}</a>", escape(&href))
        };

        format!(
            "<nav class=\"tabs\" aria-label=\"Sections\">{}{}</nav>",
            tab(home(self.base), "Guides", !on_api),
            tab(format!("{}/api", self.base), "API Reference", on_api)
        )
    }

    fn nav_html(&self) -> String {
        // With tabs, each tab shows only its own tree. Without them, whatever exists is shown.
        let on_api = self.current == "api";
        let show_guides = !self.nav.is_empty() && !(self.has_tabs() && on_api);
        let show_api = !self.api_nav.is_empty() && (!self.has_tabs() || on_api);

        let mut html = String::new();

        if show_guides {
            html.push_str(&list(self.nav, self.base, self.current));
        }

        if show_api {
            let current = if on_api { " aria-current=\"page\"" } else { "" };
            html.push_str(&format!(
                "<ul><li><a href=\"{}/api\"{current}>All operations</a><ul>",
                escape(self.base)
            ));
            for entry in self.api_nav {
                html.push_str(&format!(
                    "<li><a href=\"{}/api#{}\">{}</a></li>",
                    escape(self.base),
                    escape(&entry.anchor),
                    escape(&entry.tag)
                ));
            }
            html.push_str("</ul></li></ul>");
        }

        html
    }

    fn toc_html(&self) -> String {
        let entries: Vec<&Heading> = self
            .headings
            .iter()
            .filter(|heading| heading.level == 2 || heading.level == 3)
            .collect();
        if entries.is_empty() {
            return String::new();
        }

        let mut html = String::from("<div class=\"group\">On this page</div><ul>");
        for heading in entries {
            let class = if heading.level == 3 { " class=\"l3\"" } else { "" };
            html.push_str(&format!(
                "<li><a{class} href=\"#{}\">{}</a></li>",
                escape(&heading.id),
                escape(&heading.text)
            ));
        }
        html.push_str("</ul>");

        html
    }

    fn pager_html(&self) -> String {
        if self.previous.is_none() && self.next.is_none() {
            return String::new();
        }

        let mut html = String::from("<nav class=\"pager\" aria-label=\"Pagination\">");
        match &self.previous {
            Some((title, href)) => html.push_str(&format!(
                "<a rel=\"prev\" href=\"{}\"><small>Previous</small>{}</a>",
                escape(href),
                escape(title)
            )),
            None => html.push_str("<span></span>"),
        }
        if let Some((title, href)) = &self.next {
            html.push_str(&format!(
                "<a rel=\"next\" style=\"text-align:right\" href=\"{}\"><small>Next</small>{}</a>",
                escape(href),
                escape(title)
            ));
        }
        html.push_str("</nav>");

        html
    }
}

fn home(base: &str) -> String {
    if base.is_empty() {
        "/".to_owned()
    } else {
        base.to_owned()
    }
}

fn list(nodes: &[NavNode], base: &str, current: &str) -> String {
    let mut html = String::from("<ul>");

    for node in nodes {
        html.push_str("<li>");
        match &node.slug {
            Some(slug) => {
                let href = if slug.is_empty() {
                    home(base)
                } else {
                    format!("{base}/{slug}")
                };
                let aria = if slug == current { " aria-current=\"page\"" } else { "" };
                html.push_str(&format!(
                    "<a href=\"{}\"{aria}>{}</a>",
                    escape(&href),
                    escape(&node.title)
                ));
            }
            None => html.push_str(&format!("<span class=\"group\">{}</span>", escape(&node.title))),
        }
        if !node.children.is_empty() {
            html.push_str(&list(&node.children, base, current));
        }
        html.push_str("</li>");
    }

    html.push_str("</ul>");
    html
}
