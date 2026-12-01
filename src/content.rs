//! The Markdown guides: loading, front matter, slugs and navigation.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

/// One Markdown guide.
#[derive(Debug, Clone)]
pub struct Page {
    /// The URL path below the docs prefix, such as `guide/install`. The home page is the empty string.
    pub slug: String,
    pub title: String,
    pub description: Option<String>,
    /// Sorts pages that share a folder. Lower comes first.
    pub order: i64,
    /// A hidden page is left out of the navigation, `llms.txt` and the Markdown twins.
    pub hidden: bool,
    /// Send visitors to this URL instead of showing the page.
    pub redirect: Option<String>,
    /// The Markdown below the front matter.
    pub body: String,
    pub source: PathBuf,
    /// Whether the file is an `index.md` or `_index.md`.
    pub is_index: bool,
}

/// A navigation entry: a page, a folder, or both.
#[derive(Debug, Clone)]
pub struct NavNode {
    /// The folder name this entry groups, used to find it again while the tree is built.
    pub key: String,
    pub title: String,
    pub slug: Option<String>,
    pub order: i64,
    pub children: Vec<NavNode>,
}

/// Every guide in the content folder.
#[derive(Debug, Default)]
pub struct Catalog {
    pub pages: Vec<Page>,
    /// Problems found while loading, such as a front matter line that isn't `key: value`.
    pub problems: Vec<String>,
}

impl Catalog {
    /// The page at a slug. `index` finds the home page.
    #[must_use]
    pub fn find(&self, slug: &str) -> Option<&Page> {
        let slug = if slug == "index" || slug == "_index" { "" } else { slug };

        self.pages.iter().find(|page| page.slug == slug)
    }

    /// The pages that show up in navigation, `llms.txt` and the Markdown twins, in reading order.
    #[must_use]
    pub fn listed(&self) -> Vec<&Page> {
        let mut order = Vec::new();
        collect(&self.nav(), &mut order);

        order
            .into_iter()
            .filter_map(|slug| self.find(&slug))
            .filter(|page| !page.hidden && page.redirect.is_none())
            .collect()
    }

    /// The navigation tree. The home page, when there is one, comes first.
    #[must_use]
    pub fn nav(&self) -> Vec<NavNode> {
        let mut roots: Vec<NavNode> = Vec::new();

        for page in self.pages.iter().filter(|page| !page.hidden && page.redirect.is_none()) {
            if page.slug.is_empty() {
                roots.push(NavNode {
                    key: String::new(),
                    title: page.title.clone(),
                    slug: Some(String::new()),
                    order: i64::MIN,
                    children: Vec::new(),
                });
                continue;
            }

            let segments: Vec<&str> = page.slug.split('/').collect();
            insert(&mut roots, &segments, page);
        }

        sort(&mut roots);
        roots
    }

    /// The previous and next listed pages around `slug`.
    #[must_use]
    pub fn neighbours(&self, slug: &str) -> (Option<&Page>, Option<&Page>) {
        let listed = self.listed();
        let Some(position) = listed.iter().position(|page| page.slug == slug) else {
            return (None, None);
        };

        let previous = position.checked_sub(1).and_then(|index| listed.get(index)).copied();
        let next = listed.get(position + 1).copied();

        (previous, next)
    }
}

fn collect(nodes: &[NavNode], into: &mut Vec<String>) {
    for node in nodes {
        if let Some(slug) = &node.slug {
            into.push(slug.clone());
        }
        collect(&node.children, into);
    }
}

fn sort(nodes: &mut [NavNode]) {
    nodes.sort_by(|a, b| {
        a.order
            .cmp(&b.order)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    for node in nodes {
        sort(&mut node.children);
    }
}

fn insert(nodes: &mut Vec<NavNode>, segments: &[&str], page: &Page) {
    let Some((first, rest)) = segments.split_first() else {
        return;
    };

    // The last segment of an index page names its folder, so the page becomes the folder's own entry.
    if rest.is_empty() && !page.is_index {
        nodes.push(NavNode {
            key: (*first).to_owned(),
            title: page.title.clone(),
            slug: Some(page.slug.clone()),
            order: page.order,
            children: Vec::new(),
        });
        return;
    }

    let position = match nodes.iter().position(|node| node.key == *first) {
        Some(position) => position,
        None => {
            nodes.push(NavNode {
                key: (*first).to_owned(),
                title: humanize(first),
                slug: None,
                order: 0,
                children: Vec::new(),
            });
            nodes.len() - 1
        }
    };

    if rest.is_empty() {
        let node = &mut nodes[position];
        node.title = page.title.clone();
        node.slug = Some(page.slug.clone());
        node.order = page.order;
    } else {
        insert(&mut nodes[position].children, rest, page);
    }
}

/// `getting-started` to `Getting started`.
#[must_use]
pub fn humanize(segment: &str) -> String {
    let words = segment.replace(['-', '_'], " ");
    let mut chars = words.chars();

    chars
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

type Cache = Mutex<HashMap<PathBuf, (Fingerprint, Arc<Catalog>)>>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Fingerprint {
    files: usize,
    newest: Option<SystemTime>,
    bytes: u64,
}

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();

    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The catalog for a folder. It is rebuilt when a file's path, size or modification time changes, and shared otherwise.
#[must_use]
pub fn catalog(directory: &Path) -> Arc<Catalog> {
    let mut files = Vec::new();
    markdown_files(directory, &mut files);
    files.sort();

    let mut fingerprint = Fingerprint {
        files: files.len(),
        newest: None,
        bytes: 0,
    };
    for file in &files {
        if let Ok(metadata) = fs::metadata(file) {
            fingerprint.bytes += metadata.len();
            fingerprint.newest = fingerprint.newest.max(metadata.modified().ok());
        }
    }

    let mut cache = cache().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((cached, catalog)) = cache.get(directory)
        && *cached == fingerprint
    {
        return Arc::clone(catalog);
    }

    let catalog = Arc::new(load(directory, &files));
    cache.insert(directory.to_path_buf(), (fingerprint, Arc::clone(&catalog)));

    catalog
}

fn markdown_files(directory: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();

        if name.starts_with('.') {
            continue;
        }

        // Symlinks are skipped, so a link can't loop back up the tree or publish files from outside the folder.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }

        if kind.is_dir() {
            markdown_files(&path, into);
        } else if path.extension().is_some_and(|extension| extension == "md") {
            into.push(path);
        }
    }
}

fn load(directory: &Path, files: &[PathBuf]) -> Catalog {
    let mut catalog = Catalog::default();

    for file in files {
        let Ok(source) = fs::read_to_string(file) else {
            catalog
                .problems
                .push(format!("{}: could not be read as UTF-8 text", file.display()));
            continue;
        };

        let relative = file.strip_prefix(directory).unwrap_or(file);
        let stem = relative.with_extension("");
        let mut segments: Vec<String> = stem
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect();

        let is_index = segments.last().is_some_and(|last| last == "index" || last == "_index");
        if is_index {
            segments.pop();
        }
        let slug = segments.join("/");

        let (front, body, mut problems) = split_front_matter(&source);
        for problem in &mut problems {
            *problem = format!("{}: {problem}", relative.display());
        }
        catalog.problems.extend(problems);

        let title = front
            .get("title")
            .cloned()
            .or_else(|| first_heading(&body))
            .unwrap_or_else(|| humanize(segments.last().map_or("Home", String::as_str)));

        let order = match front.get("order") {
            Some(value) => value.parse().unwrap_or_else(|_| {
                catalog.problems.push(format!(
                    "{}: `order` must be a whole number, found `{value}`",
                    relative.display()
                ));
                0
            }),
            None => 0,
        };

        catalog.pages.push(Page {
            slug,
            title,
            description: front.get("description").cloned(),
            order,
            hidden: front.get("hidden").is_some_and(|value| value == "true"),
            redirect: front.get("redirect").cloned(),
            body,
            source: file.clone(),
            is_index,
        });
    }

    // `guide.md` and `guide/_index.md` would share a URL, so the second is reported and dropped.
    let mut seen = std::collections::HashSet::new();
    catalog.pages.retain(|page| {
        let fresh = seen.insert(page.slug.clone());
        if !fresh {
            catalog.problems.push(format!(
                "{}: another file already serves `/{}`",
                page.source.display(),
                page.slug
            ));
        }
        fresh
    });

    catalog
}

fn first_heading(body: &str) -> Option<String> {
    body.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .and_then(|line| line.strip_prefix("# "))
        .map(|title| title.trim().to_owned())
}

/// Splits `---` front matter from a file. Only flat `key: value` lines are read, so the format stays strict and fast.
fn split_front_matter(source: &str) -> (HashMap<String, String>, String, Vec<String>) {
    let mut front = HashMap::new();
    let mut problems = Vec::new();

    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let Some(rest) = source.strip_prefix("---\n").or_else(|| source.strip_prefix("---\r\n")) else {
        return (front, source.to_owned(), problems);
    };

    let mut lines = rest.lines();
    let mut closed = false;
    let mut consumed = 0;

    for line in lines.by_ref() {
        consumed += line.len() + 1;
        if line.trim_end() == "---" {
            closed = true;
            break;
        }

        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        match line.split_once(':') {
            Some((key, value)) if !key.trim().is_empty() => {
                front.insert(key.trim().to_owned(), unquote(value.trim()));
            }
            _ => problems.push(format!("front matter line `{line}` is not `key: value`")),
        }
    }

    if !closed {
        problems.push("front matter starts with `---` but is never closed".to_owned());
        return (HashMap::new(), source.to_owned(), problems);
    }

    let body = rest
        .get(consumed.min(rest.len())..)
        .unwrap_or_default()
        .trim_start_matches(['\r', '\n'])
        .to_owned();

    (front, body, problems)
}

fn unquote(value: &str) -> String {
    let bytes = value.as_bytes();

    if bytes.len() >= 2 && (bytes[0] == b'"' || bytes[0] == b'\'') && bytes[bytes.len() - 1] == bytes[0] {
        value[1..value.len() - 1].to_owned()
    } else {
        value.to_owned()
    }
}

/// Turns a link written in a guide into a URL. `current` is the slug of the page holding the link.
///
/// Absolute URLs, anchors and `mailto:` links pass through. Relative links to `.md` files become page URLs, and a leading
/// `/` is taken from the docs prefix.
#[must_use]
pub fn resolve_href(base: &str, current: &str, destination: &str) -> String {
    let lowered = destination.to_ascii_lowercase();
    if lowered.starts_with("javascript:") || lowered.starts_with("data:") || lowered.starts_with("vbscript:") {
        return "#".to_owned();
    }

    if destination.is_empty()
        || destination.starts_with('#')
        || destination.contains("://")
        || destination.starts_with("mailto:")
        || destination.starts_with("//")
    {
        return destination.to_owned();
    }

    let (path, suffix) = destination
        .find(['#', '?'])
        .map_or((destination, ""), |at| destination.split_at(at));

    if !std::path::Path::new(path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
    {
        return destination.to_owned();
    }

    let path = path.strip_suffix(".md").unwrap_or(path);
    let mut parts: Vec<&str> = if let Some(absolute) = path.strip_prefix('/') {
        absolute.split('/').collect()
    } else {
        // Links are relative to the folder of the page, and a page named `intro` sits in the folder of its slug's parent.
        let mut folder: Vec<&str> = current.split('/').filter(|part| !part.is_empty()).collect();
        folder.pop();
        folder.extend(path.split('/'));
        folder
    };

    let mut resolved: Vec<&str> = Vec::new();
    for part in parts.drain(..) {
        match part {
            "" | "." => {}
            ".." => {
                resolved.pop();
            }
            other => resolved.push(other),
        }
    }

    if resolved
        .last()
        .is_some_and(|last| *last == "index" || *last == "_index")
    {
        resolved.pop();
    }

    let url = format!("{}/{}", base.trim_end_matches('/'), resolved.join("/"));
    let url = if url.len() > 1 {
        url.trim_end_matches('/').to_owned()
    } else {
        url
    };

    format!("{url}{suffix}")
}

/// The slug a link resolves to, for checking that its target exists. External links give `None`.
#[must_use]
pub fn internal_slug(current: &str, destination: &str) -> Option<String> {
    let resolved = resolve_href("", current, destination);
    if resolved == destination || resolved.starts_with('#') {
        return None;
    }

    let path = resolved.split(['#', '?']).next().unwrap_or_default();

    Some(path.trim_matches('/').to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed() {
        let root = std::env::temp_dir().join(format!("laravel-docs-symlinks-{}", std::process::id()));
        let outside = std::env::temp_dir().join(format!("laravel-docs-outside-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir_all(root.join("guide")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(root.join("index.md"), "# Home").unwrap();
        fs::write(root.join("guide/page.md"), "# Page").unwrap();
        fs::write(outside.join("secret.md"), "# Secret").unwrap();
        std::os::unix::fs::symlink(&root, root.join("guide/loop")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("leak")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.md"), root.join("linked.md")).unwrap();

        let mut slugs: Vec<String> = catalog(&root).pages.iter().map(|page| page.slug.clone()).collect();
        slugs.sort();

        assert_eq!(slugs, ["", "guide/page"]);

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn humanizes_slugs() {
        assert_eq!(humanize("getting-started"), "Getting started");
        assert_eq!(humanize("api_reference"), "Api reference");
    }

    #[test]
    fn front_matter_is_split_from_the_body() {
        let (front, body, problems) = split_front_matter("---\ntitle: \"Hello\"\norder: 3\n---\n# Hi\n");

        assert_eq!(front["title"], "Hello");
        assert_eq!(front["order"], "3");
        assert_eq!(body, "# Hi\n");
        assert!(problems.is_empty());
    }

    #[test]
    fn an_unclosed_front_matter_is_reported() {
        let (front, body, problems) = split_front_matter("---\ntitle: Oops\n# Hi\n");

        assert!(front.is_empty());
        assert!(body.starts_with("---"));
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn a_bad_front_matter_line_is_reported() {
        let (_, _, problems) = split_front_matter("---\nnot a pair\n---\nbody");

        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn links_to_markdown_files_become_page_urls() {
        assert_eq!(
            resolve_href("/docs", "guide/install", "config.md"),
            "/docs/guide/config"
        );
        assert_eq!(
            resolve_href("/docs", "guide/install", "../reference/api.md#top"),
            "/docs/reference/api#top"
        );
        assert_eq!(resolve_href("/docs", "guide/install", "/start.md"), "/docs/start");
        assert_eq!(
            resolve_href("/docs", "guide/install", "https://laravel.com/rust"),
            "https://laravel.com/rust"
        );
        assert_eq!(resolve_href("/docs", "guide/install", "#top"), "#top");
        assert_eq!(resolve_href("/docs", "guide", "intro/_index.md"), "/docs/intro");
        assert_eq!(resolve_href("/docs", "x", "javascript:alert(1)"), "#");
    }
}
