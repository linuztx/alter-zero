//! What an MCP server has to read (`docs/extensions/mcp.md`): the
//! `resources/list` and `resources/templates/list` shapes.

use serde_json::Value;

use super::protocol::{MAX_TOOL_DESCRIPTION_CHARS, next_cursor};

/// The media type of a page made for a host application to render (MCP Apps):
/// no text for a model to read.
const APP_MIME_TYPE: &str = "text/html;profile=mcp-app";

/// One resource a server offers, as `resources/list` described it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpResourceInfo {
    /// What `resources/read` sends back, and its identity on its server.
    pub uri: String,
    /// The server's name for it, or its URI where the server gave none.
    pub name: String,
    /// The name it gives people, where it has one.
    pub title: Option<String>,
    pub description: String,
    pub mime_type: Option<String>,
    /// Its size in bytes, where the server says.
    pub size: Option<u64>,
}

/// A family of resources: a URI with `{places}` to fill in, as
/// `resources/templates/list` described it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpResourceTemplate {
    /// An RFC 6570 template (`github://{owner}/{repo}/issues/{id}`).
    pub uri_template: String,
    pub name: String,
    pub title: Option<String>,
    pub description: String,
    pub mime_type: Option<String>,
}

impl McpResourceInfo {
    /// What people call it: its title, else its name.
    #[must_use]
    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }
}

impl McpResourceTemplate {
    /// What people call it: its title, else its name.
    #[must_use]
    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }
}

/// Is this a `ui://` page or one typed as an MCP App's? Left out of every
/// list: it is markup for a window this app doesn't have.
fn is_app_page(uri: &str, mime_type: Option<&str>) -> bool {
    uri.starts_with("ui://")
        || mime_type.is_some_and(|mime| {
            mime.chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .eq_ignore_ascii_case(APP_MIME_TYPE)
        })
}

/// Parse one `resources/list` page: the resources plus the `nextCursor` when
/// the listing continues. One with no URI can't be asked for, and an MCP
/// App's page is not for reading.
#[must_use]
pub fn parse_resources_page(result: &Value) -> (Vec<McpResourceInfo>, Option<String>) {
    let resources = result
        .get("resources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let uri = text(item, "uri")?;
            Some(McpResourceInfo {
                name: text(item, "name").unwrap_or_else(|| uri.clone()),
                title: text(item, "title"),
                description: description(item),
                mime_type: text(item, "mimeType"),
                size: item.get("size").and_then(Value::as_u64),
                uri,
            })
        })
        .filter(|resource| !is_app_page(&resource.uri, resource.mime_type.as_deref()))
        .collect();
    (resources, next_cursor(result))
}

/// Parse one `resources/templates/list` page, under
/// [`parse_resources_page`]'s rules.
#[must_use]
pub fn parse_templates_page(result: &Value) -> (Vec<McpResourceTemplate>, Option<String>) {
    let templates = result
        .get("resourceTemplates")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let uri_template = text(item, "uriTemplate")?;
            Some(McpResourceTemplate {
                name: text(item, "name").unwrap_or_else(|| uri_template.clone()),
                title: text(item, "title"),
                description: description(item),
                mime_type: text(item, "mimeType"),
                uri_template,
            })
        })
        .filter(|template| !is_app_page(&template.uri_template, template.mime_type.as_deref()))
        .collect();
    (templates, next_cursor(result))
}

/// A string field that says something, with the white space around it gone.
fn text(item: &Value, key: &str) -> Option<String> {
    item.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn description(item: &Value) -> String {
    item.get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .chars()
        .take(MAX_TOOL_DESCRIPTION_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Vercel's `resources/list`, its one resource being its skill's body.
    #[test]
    fn a_resources_page_parses_and_chains() {
        let (resources, cursor) = parse_resources_page(&json!({
            "resources": [
                {"uri": "skill://vercel/optimize-performance/SKILL.md",
                 "name": "optimize-performance", "mimeType": "text/markdown",
                 "description": " Optimize a deployment ", "size": 7917},
                {"uri": "postgres://db/users", "name": "users", "title": "The users table"},
                {"uri": "file:///bare"}
            ],
            "nextCursor": "p2"
        }));
        assert_eq!(resources.len(), 3);
        assert_eq!(resources[0].name, "optimize-performance");
        assert_eq!(resources[0].description, "Optimize a deployment");
        assert_eq!(resources[0].mime_type.as_deref(), Some("text/markdown"));
        assert_eq!(resources[0].size, Some(7917));
        assert_eq!(resources[0].label(), "optimize-performance");
        assert_eq!(resources[1].label(), "The users table");
        // With no name of its own a resource goes by its URI.
        assert_eq!(resources[2].name, "file:///bare");
        assert_eq!(cursor.as_deref(), Some("p2"));
    }

    /// A URI is what a read sends back, so an entry without one can't be
    /// read; and an MCP App's page is markup for a window this app lacks.
    #[test]
    fn what_can_not_be_read_is_left_out() {
        let (resources, cursor) = parse_resources_page(&json!({
            "resources": [
                {"name": "no uri"},
                {"uri": "  ", "name": "blank"},
                {"uri": 7, "name": "not text"},
                {"uri": "ui://widget/chart.html", "name": "chart"},
                {"uri": "https://e.com/w", "name": "w", "mimeType": "text/html; profile=mcp-app"},
                {"uri": "https://e.com/p", "name": "p", "mimeType": "text/html"}
            ]
        }));
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].uri, "https://e.com/p");
        assert_eq!(cursor, None);
        assert!(parse_resources_page(&json!({})).0.is_empty());
        assert!(
            parse_resources_page(&json!({"resources": "none"}))
                .0
                .is_empty()
        );
    }

    #[test]
    fn a_templates_page_parses_and_chains() {
        let (templates, cursor) = parse_templates_page(&json!({
            "resourceTemplates": [
                {"uriTemplate": "skill://vercel/{+path}", "name": "skill-file",
                 "title": "A skill's file", "mimeType": "text/plain"},
                {"name": "no template"},
                {"uriTemplate": "ui://widget/{id}", "name": "widget"}
            ],
            "nextCursor": ""
        }));
        assert_eq!(templates.len(), 1);
        assert_eq!(templates[0].uri_template, "skill://vercel/{+path}");
        assert_eq!(templates[0].label(), "A skill's file");
        // An empty cursor is a cursor.
        assert_eq!(cursor.as_deref(), Some(""));
    }
}
