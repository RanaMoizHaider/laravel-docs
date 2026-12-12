//! An OpenAPI 3.1 document built from the application's routes.
//!
//! The route table knows each route's methods, URI, handler path and middleware, so that is what the document holds.
//! Request and response schemas need type information the framework doesn't expose yet.

use std::collections::{BTreeMap, HashSet};

use laravel::routing::RouteInfo;
use serde_json::{Map, Value, json};

use crate::content::humanize;

/// What the generator reads from a route. [`From<&RouteInfo>`] fills it from the framework's route table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteSpec {
    pub methods: Vec<String>,
    pub uri: String,
    pub handler: String,
    pub middleware: Vec<String>,
}

impl From<&RouteInfo> for RouteSpec {
    fn from(route: &RouteInfo) -> Self {
        Self {
            methods: route.methods.clone(),
            uri: route.uri.clone(),
            handler: route.handler.clone(),
            middleware: route.middleware.clone(),
        }
    }
}

/// Settings for [`generate`].
#[derive(Debug, Clone)]
pub struct Options {
    pub title: String,
    pub version: String,
    pub servers: Vec<String>,
    /// Only routes whose URI starts with this prefix are documented. `None` documents every route.
    pub include: Option<String>,
    /// Routes under this prefix are the docs themselves and are always left out.
    pub docs_prefix: String,
}

/// Builds the OpenAPI document. The same routes and options always give the same bytes.
#[must_use]
pub fn generate(routes: &[RouteSpec], options: &Options) -> Value {
    let mut paths: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    let mut identifiers: HashSet<String> = HashSet::new();
    let mut tags: BTreeMap<String, ()> = BTreeMap::new();
    let mut needs_security = false;

    let docs_prefix = normalize(&options.docs_prefix);
    let include = options.include.as_deref().map(normalize);

    for route in routes {
        let path = normalize(&route.uri);

        // Framework-internal routes such as the fallback `laravel::routing::table::not_found` are noise in the document.
        if route.handler.starts_with("laravel::")
            || is_under(&path, &docs_prefix)
            || include.as_ref().is_some_and(|prefix| !is_under(&path, prefix))
        {
            continue;
        }

        let openapi_path = openapi_path(&path);
        let parameters = path_parameters(&openapi_path);
        let secured = route.middleware.iter().any(|name| name.to_lowercase().contains("auth"));
        let throttled = route
            .middleware
            .iter()
            .any(|name| name.to_lowercase().contains("throttle"));
        let tag = tag_for(&path);

        for method in methods(&route.methods) {
            let id = unique_identifier(&mut identifiers, &route.handler, &method);
            tags.insert(tag.clone(), ());

            let mut responses = Map::new();
            responses.insert("200".to_owned(), json!({ "description": "Successful response" }));
            if secured {
                responses.insert("401".to_owned(), json!({ "description": "Unauthenticated" }));
                needs_security = true;
            }
            if throttled {
                responses.insert("429".to_owned(), json!({ "description": "Too many requests" }));
            }
            if !parameters.is_empty() {
                responses.insert("404".to_owned(), json!({ "description": "Not found" }));
            }

            let mut operation = Map::new();
            operation.insert("operationId".to_owned(), json!(id));
            operation.insert("summary".to_owned(), json!(summary(&route.handler)));
            operation.insert("tags".to_owned(), json!([tag]));
            operation.insert("x-handler".to_owned(), json!(route.handler));
            if !route.middleware.is_empty() {
                operation.insert("x-middleware".to_owned(), json!(route.middleware));
            }
            if !parameters.is_empty() {
                let list: Vec<Value> = parameters
                    .iter()
                    .map(|name| json!({ "name": name, "in": "path", "required": true, "schema": { "type": "string" } }))
                    .collect();
                operation.insert("parameters".to_owned(), Value::Array(list));
            }
            if secured {
                operation.insert("security".to_owned(), json!([{ "session": [] }, { "bearer": [] }]));
            }
            operation.insert("responses".to_owned(), Value::Object(responses));

            paths
                .entry(openapi_path.clone())
                .or_default()
                .insert(method, Value::Object(operation));
        }
    }

    let mut document = Map::new();
    document.insert("openapi".to_owned(), json!("3.1.0"));
    document.insert(
        "info".to_owned(),
        json!({ "title": options.title, "version": options.version }),
    );
    if !options.servers.is_empty() {
        let servers: Vec<Value> = options.servers.iter().map(|url| json!({ "url": url })).collect();
        document.insert("servers".to_owned(), Value::Array(servers));
    }
    let tag_list: Vec<Value> = tags.keys().map(|name| json!({ "name": name })).collect();
    document.insert("tags".to_owned(), Value::Array(tag_list));
    document.insert("paths".to_owned(), json!(paths));

    if needs_security {
        document.insert(
            "components".to_owned(),
            json!({
                "securitySchemes": {
                    "session": { "type": "apiKey", "in": "cookie", "name": "laravel_session" },
                    "bearer": { "type": "http", "scheme": "bearer" }
                }
            }),
        );
    }

    Value::Object(document)
}

/// Checks a document for the mistakes the generator and hand edits can make. An empty list means it is sound.
#[must_use]
pub fn validate(document: &Value) -> Vec<String> {
    let mut problems = Vec::new();

    if document["openapi"] != "3.1.0" {
        problems.push("`openapi` must be \"3.1.0\"".to_owned());
    }
    if !document["info"]["title"].is_string() || !document["info"]["version"].is_string() {
        problems.push("`info` needs a string `title` and `version`".to_owned());
    }

    let Some(paths) = document["paths"].as_object() else {
        problems.push("`paths` must be an object".to_owned());
        return problems;
    };

    let mut identifiers = HashSet::new();
    for (path, item) in paths {
        if !path.starts_with('/') {
            problems.push(format!("path `{path}` must start with `/`"));
        }

        let Some(item) = item.as_object() else {
            problems.push(format!("path `{path}` must be an object"));
            continue;
        };

        for (method, operation) in item {
            let label = format!("{} {path}", method.to_uppercase());

            match operation["operationId"].as_str() {
                Some(id) if identifiers.insert(id.to_owned()) => {}
                Some(id) => problems.push(format!("{label}: operationId `{id}` is used more than once")),
                None => problems.push(format!("{label}: missing operationId")),
            }

            if operation["responses"].as_object().is_none_or(Map::is_empty) {
                problems.push(format!("{label}: needs at least one response"));
            }

            for name in path_parameters(path) {
                let declared = operation["parameters"].as_array().is_some_and(|list| {
                    list.iter().any(|parameter| {
                        parameter["name"] == name.as_str() && parameter["in"] == "path" && parameter["required"] == true
                    })
                });
                if !declared {
                    problems.push(format!("{label}: path parameter `{name}` is not declared as required"));
                }
            }
        }
    }

    problems
}

fn normalize(uri: &str) -> String {
    let trimmed = uri.trim().trim_end_matches('/');

    if trimmed.starts_with('/') {
        trimmed.to_owned()
    } else {
        format!("/{trimmed}")
    }
}

fn is_under(path: &str, prefix: &str) -> bool {
    prefix != "/" && (path == prefix || path.starts_with(&format!("{prefix}/")))
}

/// `/files/{*path}` and `/users/{id?}` to `/files/{path}` and `/users/{id}`.
fn openapi_path(path: &str) -> String {
    let mut output = String::new();
    let mut rest = path;

    while let Some(start) = rest.find('{') {
        output.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('}') else {
            output.push_str(&rest[start..]);
            return output;
        };

        let name = &rest[start + 1..start + end];
        let name = name.trim_start_matches('*').trim_end_matches('?');
        output.push('{');
        output.push_str(name);
        output.push('}');
        rest = &rest[start + end + 1..];
    }

    output.push_str(rest);
    if output.is_empty() { "/".to_owned() } else { output }
}

fn path_parameters(path: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = path;

    while let Some(start) = rest.find('{') {
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        names.push(rest[start + 1..start + end].to_owned());
        rest = &rest[start + end + 1..];
    }

    names
}

fn methods(listed: &[String]) -> Vec<String> {
    let mut methods: Vec<String> = Vec::new();

    for method in listed {
        let method = method.to_lowercase();
        let expanded: &[&str] = match method.as_str() {
            "any" => &["get", "post", "put", "patch", "delete"],
            "get" | "post" | "put" | "patch" | "delete" => &[],
            _ => continue,
        };

        if expanded.is_empty() {
            methods.push(method);
        } else {
            methods.extend(expanded.iter().map(|name| (*name).to_owned()));
        }
    }

    methods.sort();
    methods.dedup();
    methods
}

/// The tag is the first path segment, skipping an `api` prefix: `/api/users/{id}` is `Users`.
fn tag_for(path: &str) -> String {
    let mut segments = path.split('/').filter(|segment| !segment.is_empty());
    let mut first = segments.next();

    if first == Some("api") {
        first = segments.next();
    }

    match first {
        Some(segment) if !segment.starts_with('{') => humanize(segment),
        _ => "Default".to_owned(),
    }
}

fn summary(handler: &str) -> String {
    let last = handler.rsplit("::").next().unwrap_or(handler);

    humanize(last.trim())
}

fn unique_identifier(used: &mut HashSet<String>, handler: &str, method: &str) -> String {
    let base: String = handler
        .replace("::", ".")
        .chars()
        .map(|character| {
            if character.is_alphanumeric() || character == '.' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect();
    let base = if base.is_empty() { "route".to_owned() } else { base };

    if used.insert(base.clone()) {
        return base;
    }

    let with_method = format!("{base}.{method}");
    if used.insert(with_method.clone()) {
        return with_method;
    }

    let mut counter = 2;
    loop {
        let candidate = format!("{with_method}.{counter}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        counter += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(methods: &[&str], uri: &str, handler: &str, middleware: &[&str]) -> RouteSpec {
        RouteSpec {
            methods: methods.iter().map(|method| (*method).to_owned()).collect(),
            uri: uri.to_owned(),
            handler: handler.to_owned(),
            middleware: middleware.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    fn options() -> Options {
        Options {
            title: "Test".into(),
            version: "1.0.0".into(),
            servers: vec![],
            include: Some("/api".into()),
            docs_prefix: "/docs".into(),
        }
    }

    #[test]
    fn builds_operations_from_routes() {
        let routes = [
            route(&["GET", "HEAD"], "/api/users/{id}", "app::users::show", &[]),
            route(
                &["POST"],
                "/api/users",
                "app::users::store",
                &["app::Authenticate", "Throttle"],
            ),
            route(&["GET"], "/about", "app::pages::about", &[]),
        ];

        let document = generate(&routes, &options());

        assert_eq!(document["openapi"], "3.1.0");
        assert!(document["paths"]["/about"].is_null());
        assert_eq!(
            document["paths"]["/api/users/{id}"]["get"]["operationId"],
            "app.users.show"
        );
        assert_eq!(
            document["paths"]["/api/users/{id}"]["get"]["parameters"][0]["name"],
            "id"
        );
        assert_eq!(document["paths"]["/api/users"]["post"]["tags"][0], "Users");
        assert!(document["paths"]["/api/users"]["post"]["responses"]["401"].is_object());
        assert!(document["paths"]["/api/users"]["post"]["responses"]["429"].is_object());
        assert!(document["components"]["securitySchemes"]["bearer"].is_object());
        assert!(validate(&document).is_empty());
    }

    #[test]
    fn the_docs_routes_are_never_documented() {
        let routes = [route(&["GET"], "/docs/api", "docs::reference", &[])];
        let mut settings = options();
        settings.include = None;

        let document = generate(&routes, &settings);

        assert!(document["paths"].as_object().unwrap().is_empty());
    }

    #[test]
    fn framework_internal_routes_are_never_documented() {
        let routes = [route(
            &["GET"],
            "/api/{fallback}",
            "laravel::routing::table::not_found",
            &[],
        )];

        let document = generate(&routes, &options());

        assert!(document["paths"].as_object().unwrap().is_empty());
    }

    #[test]
    fn wildcard_and_optional_parameters_become_plain_parameters() {
        assert_eq!(openapi_path("/files/{*path}"), "/files/{path}");
        assert_eq!(openapi_path("/users/{id?}"), "/users/{id}");
        assert_eq!(path_parameters("/a/{x}/b/{y}"), vec!["x", "y"]);
    }

    #[test]
    fn any_expands_and_head_is_dropped() {
        assert_eq!(methods(&["ANY".into()]), vec!["delete", "get", "patch", "post", "put"]);
        assert_eq!(methods(&["GET".into(), "HEAD".into()]), vec!["get"]);
    }

    #[test]
    fn identifiers_stay_unique() {
        let routes = [
            route(&["GET"], "/api/a", "app::same", &[]),
            route(&["POST"], "/api/b", "app::same", &[]),
            route(&["PUT"], "/api/c", "app::same", &[]),
        ];

        let document = generate(&routes, &options());

        assert!(validate(&document).is_empty());
    }

    #[test]
    fn output_is_deterministic() {
        let routes = [route(&["GET"], "/api/b", "b", &[]), route(&["GET"], "/api/a", "a", &[])];

        assert_eq!(
            generate(&routes, &options()).to_string(),
            generate(&routes, &options()).to_string()
        );
    }

    #[test]
    fn validation_reports_a_missing_path_parameter() {
        let document = json!({
            "openapi": "3.1.0",
            "info": { "title": "t", "version": "1" },
            "paths": { "/x/{id}": { "get": { "operationId": "x", "responses": { "200": { "description": "ok" } } } } }
        });

        assert_eq!(validate(&document).len(), 1);
    }

    #[test]
    fn tags_skip_the_api_prefix() {
        assert_eq!(tag_for("/api/blog-posts/{id}"), "Blog posts");
        assert_eq!(tag_for("/{slug}"), "Default");
    }
}
