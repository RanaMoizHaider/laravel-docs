//! Markdown to HTML, with heading anchors, a table of contents and safe links.

use std::collections::HashMap;

use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};

use crate::content::resolve_href;

/// A heading on a page, for the table of contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub id: String,
    pub text: String,
}

/// A rendered page.
#[derive(Debug, Clone)]
pub struct Rendered {
    pub html: String,
    pub headings: Vec<Heading>,
}

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_HEADING_ATTRIBUTES
}

/// Renders Markdown. Raw HTML in the source is shown as text, never run, and `javascript:` links are removed.
///
/// `base` is the docs prefix and `current` the slug of the page, which relative `.md` links resolve against.
#[must_use]
pub fn render(markdown: &str, base: &str, current: &str) -> Rendered {
    let events: Vec<Event> = Parser::new_ext(markdown, options()).collect();

    let mut headings = Vec::new();
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut output: Vec<Event> = Vec::with_capacity(events.len());
    let mut index = 0;

    while index < events.len() {
        match &events[index] {
            Event::Start(Tag::Heading { level, id, .. }) => {
                let mut text = String::new();
                let mut inner = index + 1;
                while inner < events.len() && !matches!(events[inner], Event::End(TagEnd::Heading(_))) {
                    if let Event::Text(value) | Event::Code(value) = &events[inner] {
                        text.push_str(value);
                    }
                    inner += 1;
                }

                let wanted = id.as_ref().map_or_else(|| slugify(&text), ToString::to_string);
                let anchor = unique(
                    &mut used,
                    if wanted.is_empty() {
                        "section".to_owned()
                    } else {
                        wanted
                    },
                );

                headings.push(Heading {
                    level: number(*level),
                    id: anchor.clone(),
                    text,
                });
                output.push(Event::Start(Tag::Heading {
                    level: *level,
                    id: Some(CowStr::from(anchor)),
                    // Only the id survives. Classes and attributes such as `onclick` would let a guide run script.
                    classes: Vec::new(),
                    attrs: Vec::new(),
                }));
            }
            Event::Html(value) | Event::InlineHtml(value) => output.push(Event::Text(value.clone())),
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => output.push(Event::Start(Tag::Link {
                link_type: *link_type,
                dest_url: CowStr::from(resolve_href(base, current, dest_url)),
                title: title.clone(),
                id: id.clone(),
            })),
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                title,
                id,
            }) => output.push(Event::Start(Tag::Image {
                link_type: *link_type,
                dest_url: CowStr::from(resolve_href(base, current, dest_url)),
                title: title.clone(),
                id: id.clone(),
            })),
            other => output.push(other.clone()),
        }

        index += 1;
    }

    let mut html_output = String::new();
    html::push_html(&mut html_output, output.into_iter());

    Rendered {
        html: html_output,
        headings,
    }
}

const fn number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// `Getting Started!` to `getting-started`.
#[must_use]
pub fn slugify(text: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;

    for character in text.chars() {
        if character.is_alphanumeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            slug.extend(character.to_lowercase());
        } else {
            pending_dash = true;
        }
    }

    slug
}

fn unique(used: &mut HashMap<String, usize>, wanted: String) -> String {
    let count = used.entry(wanted.clone()).or_insert(0);
    *count += 1;

    if *count == 1 {
        wanted
    } else {
        format!("{wanted}-{}", *count - 1)
    }
}

/// Every link destination in a Markdown source, for checking.
#[must_use]
pub fn links(markdown: &str) -> Vec<String> {
    Parser::new_ext(markdown, options())
        .filter_map(|event| match event {
            Event::Start(Tag::Link { dest_url, .. }) => Some(dest_url.to_string()),
            _ => None,
        })
        .collect()
}

/// Escapes text for HTML.
#[must_use]
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }

    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_get_unique_anchors_and_a_table_of_contents() {
        let rendered = render("# Intro\n\n## Setup\n\n## Setup\n", "/docs", "");

        assert!(rendered.html.contains("id=\"setup\""));
        assert!(rendered.html.contains("id=\"setup-1\""));
        assert_eq!(rendered.headings.len(), 3);
        assert_eq!(rendered.headings[1].text, "Setup");
    }

    #[test]
    fn heading_attributes_cannot_add_handlers_or_classes() {
        let rendered = render("# Hi {onclick=alert(1) .x #custom}", "/docs", "");

        assert!(rendered.html.contains("<h1 id=\"custom\">"), "{}", rendered.html);
        assert!(!rendered.html.contains("onclick"));
        assert!(!rendered.html.contains("class="));
        assert_eq!(rendered.headings[0].id, "custom");
    }

    #[test]
    fn raw_html_is_shown_as_text() {
        let rendered = render("<script>alert(1)</script>\n\nhello <b>x</b>", "/docs", "");

        assert!(!rendered.html.contains("<script>"));
        assert!(!rendered.html.contains("<b>"));
        assert!(rendered.html.contains("&lt;script&gt;"));
    }

    #[test]
    fn script_links_are_removed() {
        let rendered = render("[click](javascript:alert(1))", "/docs", "");

        assert!(!rendered.html.contains("javascript:"));
        assert!(rendered.html.contains("href=\"#\""));
    }

    #[test]
    fn markdown_links_point_at_pages() {
        let rendered = render("[next](two.md)", "/docs", "guide/one");

        assert!(rendered.html.contains("href=\"/docs/guide/two\""));
    }

    #[test]
    fn tables_and_task_lists_render() {
        let rendered = render("| a | b |\n|---|---|\n| 1 | 2 |\n\n- [x] done\n", "/docs", "");

        assert!(rendered.html.contains("<table>"));
        assert!(rendered.html.contains("checkbox"));
    }

    #[test]
    fn slugs_are_lowercase_words() {
        assert_eq!(slugify("Getting Started!"), "getting-started");
        assert_eq!(slugify("  --  "), "");
    }
}
