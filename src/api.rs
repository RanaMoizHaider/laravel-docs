//! The API reference page, drawn from an OpenAPI document.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::render::{escape, slugify};
use crate::theme::ApiNav;

const METHODS: [&str; 5] = ["get", "post", "put", "patch", "delete"];

/// The reference page's HTML and the tags it holds, for the sidebar.
pub struct Reference {
    pub html: String,
    pub nav: Vec<ApiNav>,
}

/// Operations grouped by tag, each as a collapsible card with its parameters and responses.
#[must_use]
pub fn render(document: &Value) -> Reference {
    let title = document["info"]["title"].as_str().unwrap_or("API");
    let version = document["info"]["version"].as_str().unwrap_or("");

    let mut groups: BTreeMap<String, Vec<(String, String, &Value)>> = BTreeMap::new();
    if let Some(paths) = document["paths"].as_object() {
        for (path, item) in paths {
            for method in METHODS {
                if let Some(operation) = item.get(method) {
                    let tag = operation["tags"][0].as_str().unwrap_or("Default").to_owned();
                    groups
                        .entry(tag)
                        .or_default()
                        .push((method.to_owned(), path.clone(), operation));
                }
            }
        }
    }

    let mut html = format!("<h1>{} API</h1>", escape(title));
    if !version.is_empty() {
        html.push_str(&format!(
            "<p>Version <code>{}</code>. The raw document is at <a href=\"openapi.json\">openapi.json</a>.</p>",
            escape(version)
        ));
    }

    let mut nav = Vec::new();

    if groups.is_empty() {
        html.push_str("<p class=\"notice\">No routes are documented. By default only routes under <code>/api</code> are included; change <code>DOCS_API_INCLUDE</code> to document others.</p>");
    }

    for (tag, operations) in &groups {
        let anchor = slugify(tag);
        nav.push(ApiNav {
            tag: tag.clone(),
            anchor: anchor.clone(),
        });
        html.push_str(&format!("<h2 id=\"{}\">{}</h2>", escape(&anchor), escape(tag)));

        for (method, path, operation) in operations {
            html.push_str(&card(method, path, operation));
        }
    }

    Reference { html, nav }
}

fn card(method: &str, path: &str, operation: &Value) -> String {
    let id = operation["operationId"].as_str().unwrap_or_default();
    let summary = operation["summary"].as_str().unwrap_or_default();

    let mut html = format!(
        "<details class=\"op\" id=\"{}\"><summary><span class=\"method {method}\">{method}</span><span class=\"path\">{}</span><span class=\"sum\">{}</span></summary><div class=\"body\">",
        escape(id),
        escape(path),
        escape(summary)
    );

    html.push_str(&format!("<p>Operation <code>{}</code>", escape(id)));
    if let Some(handler) = operation["x-handler"].as_str() {
        html.push_str(&format!(", handled by <code>{}</code>", escape(handler)));
    }
    html.push_str(".</p>");

    if operation.get("security").is_some() {
        html.push_str("<p><span class=\"badge\">Requires authentication</span></p>");
    }

    if let Some(parameters) = operation["parameters"].as_array().filter(|list| !list.is_empty()) {
        html.push_str("<h3>Parameters</h3><table><thead><tr><th>Name</th><th>In</th><th>Type</th><th>Required</th></tr></thead><tbody>");
        for parameter in parameters {
            html.push_str(&format!(
                "<tr><td><code>{}</code></td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(parameter["name"].as_str().unwrap_or_default()),
                escape(parameter["in"].as_str().unwrap_or_default()),
                escape(parameter["schema"]["type"].as_str().unwrap_or("any")),
                if parameter["required"] == true { "yes" } else { "no" }
            ));
        }
        html.push_str("</tbody></table>");
    }

    if let Some(middleware) = operation["x-middleware"].as_array().filter(|list| !list.is_empty()) {
        let names: Vec<String> = middleware
            .iter()
            .filter_map(Value::as_str)
            .map(|name| format!("<code>{}</code>", escape(name)))
            .collect();
        html.push_str(&format!("<p>Middleware: {}</p>", names.join(", ")));
    }

    if let Some(responses) = operation["responses"].as_object() {
        html.push_str("<h3>Responses</h3><table><thead><tr><th>Status</th><th>Description</th></tr></thead><tbody>");
        for (status, response) in responses {
            html.push_str(&format!(
                "<tr><td><code>{}</code></td><td>{}</td></tr>",
                escape(status),
                escape(response["description"].as_str().unwrap_or_default())
            ));
        }
        html.push_str("</tbody></table>");
    }

    html.push_str("</div></details>");
    html
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn groups_operations_by_tag() {
        let document = json!({
            "openapi": "3.1.0",
            "info": { "title": "Shop", "version": "1.0.0" },
            "paths": {
                "/api/users": { "get": { "operationId": "users.index", "summary": "Index", "tags": ["Users"], "responses": { "200": { "description": "ok" } } } },
                "/api/orders": { "post": { "operationId": "orders.store", "summary": "Store", "tags": ["Orders"], "security": [{}], "responses": { "200": { "description": "ok" } } } }
            }
        });

        let reference = render(&document);

        assert_eq!(reference.nav.len(), 2);
        assert!(reference.html.contains("id=\"users\""));
        assert!(reference.html.contains("method post"));
        assert!(reference.html.contains("Requires authentication"));
    }

    #[test]
    fn an_empty_document_explains_itself() {
        let reference = render(&json!({ "info": { "title": "x", "version": "1" }, "paths": {} }));

        assert!(reference.html.contains("DOCS_API_INCLUDE"));
    }
}
