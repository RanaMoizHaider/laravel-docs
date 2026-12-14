# Changelog

## Unreleased

## 0.2.0

- `laravel-rust` upgraded to `^0.3`. The framework now registers a fallback route in the route table; framework-internal routes such as `laravel::routing::table::not_found` are no longer documented in the OpenAPI document or the API reference.

## 0.1.1

Security fixes.

- Heading attributes such as `# Title {onclick=...}` could add event handlers and classes to a rendered heading. Only a custom `{#id}` is kept now.
- Symlinks in the content folder are no longer followed, so a link can't loop back up the tree or publish Markdown from outside the folder.

## 0.1.0

First release.

- Markdown guides from a folder: front matter (`title`, `description`, `order`, `hidden`, `redirect`), nested sections with `_index.md`, sidebar, table of contents, previous and next links, anchors, relative `.md` links, and changes picked up without a restart.
- One embedded theme with light and dark modes, a skip link and visible focus styles. No JavaScript, no CDN.
- An API reference built from the route table: `docs:openapi` writes an OpenAPI 3.1 document, `/docs/openapi.json` serves it and `/docs/api` shows it, in the same sidebar as the guides.
- Markdown pages for AI agents, opt in with `DOCS_MARKDOWN`: `{page}.md`, `llms.txt` and `llms-full.txt`.
- `docs:check` and `make:doc` commands.
- Local-only gate by default, replaceable.
