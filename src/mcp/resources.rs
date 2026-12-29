//! MCP resources — the pure half (`docs/extensions/mcp-resources.md`): the
//! `resources/list`, `resources/templates/list` and `resources/read` shapes,
//! and the texts a list and a read come to.

use serde_json::{Value, json};

use crate::file_search::fuzzy_match;
use crate::json_text::JsonText;

use super::protocol::{
    MAX_TOOL_DESCRIPTION_CHARS, byte_size, encoded_size, page_entries, result_type_problem,
    unanswered_input,
};

/// The media type of a resource that is a directory: read, it says what is in
/// it (the skills extension's `resources/directory/read`).
pub const DIRECTORY_MIME_TYPE: &str = "inode/directory";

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
/// list: it is markup for a window this app doesn't have. Reading one by its
/// URI still works.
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
pub fn parse_resources_page(page: &JsonText) -> (Vec<McpResourceInfo>, Option<String>) {
    page_entries(page, "resources", |item| {
        let uri = text(item, "uri")?;
        let resource = McpResourceInfo {
            name: text(item, "name").unwrap_or_else(|| uri.clone()),
            title: text(item, "title"),
            description: description(item),
            mime_type: text(item, "mimeType"),
            size: item.get("size").and_then(Value::as_u64),
            uri,
        };
        (!is_app_page(&resource.uri, resource.mime_type.as_deref())).then_some(resource)
    })
}

/// Is `uri` written in `text`, whole: a word of its own, in quotes, in a
/// markdown link, or at the end of a sentence?
#[must_use]
pub fn writes_uri(text: &str, uri: &str) -> bool {
    // What a longer address could go on with on either side.
    let goes_on = |c: char| c.is_alphanumeric() || "-._~:/?#@!$&+,;=%".contains(c);
    !uri.is_empty()
        && text.match_indices(uri).any(|(at, _)| {
            let after = &text[at + uri.len()..];
            let after = after.trim_start_matches(['.', ',', ';', ':', '!', '?']);
            !text[..at].ends_with(goes_on) && !after.starts_with(goes_on)
        })
}

/// The URIs a result names as something to read: the links and files in a
/// call's, a prompt's or a finished task's content, the parts of what was
/// read, and what a directory holds. One only written in a text is no link.
#[must_use]
pub fn linked_uris(result: &Value) -> Vec<String> {
    let uri_of = |item: &Value| item.get("uri").and_then(Value::as_str).map(str::to_string);
    let linked = |item: &Value| match item.get("type").and_then(Value::as_str)? {
        "resource_link" => uri_of(item),
        "resource" => uri_of(item.get("resource")?),
        _ => None,
    };
    // A message has one block, or a list of them from some servers.
    let blocks = |content: Option<&Value>| match content {
        Some(Value::Array(items)) => items.iter().filter_map(linked).collect(),
        Some(item) => linked(item).into_iter().collect(),
        None => Vec::new(),
    };
    let results = std::iter::once(result).chain(result.get("result"));
    let mut uris = Vec::new();
    for result in results {
        let items = |key: &str| {
            result
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        };
        uris.extend(blocks(result.get("content")));
        uris.extend(items("messages").flat_map(|message| blocks(message.get("content"))));
        uris.extend(
            items("contents")
                .chain(items("resources"))
                .filter_map(uri_of),
        );
    }
    uris
}

/// Parse one `resources/templates/list` page, under
/// [`parse_resources_page`]'s rules.
#[must_use]
pub fn parse_templates_page(page: &JsonText) -> (Vec<McpResourceTemplate>, Option<String>) {
    page_entries(page, "resourceTemplates", |item| {
        let uri_template = text(item, "uriTemplate")?;
        let template = McpResourceTemplate {
            name: text(item, "name").unwrap_or_else(|| uri_template.clone()),
            title: text(item, "title"),
            description: description(item),
            mime_type: text(item, "mimeType"),
            uri_template,
        };
        (!is_app_page(&template.uri_template, template.mime_type.as_deref())).then_some(template)
    })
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

/// The `resources/read` params.
#[must_use]
pub fn read_params(uri: &str) -> Value {
    json!({"uri": uri})
}

/// What a `resources/read` gave, as the model reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceContent {
    /// Every text part, in order. A binary one is described, never dumped.
    pub text: String,
    /// The first picture, as a `data:` URL
    /// ([`crate::llm::tools::ToolOutcome::image`]).
    pub image: Option<String>,
}

/// Map a `resources/read` result. A lone text part is itself; several are
/// each headed by the URI they are of, since a read of a directory answers
/// with one per file. `picture` is whether a picture has somewhere to go.
///
/// # Errors
/// Why there is nothing to read, in words that finish `Couldn't read …: `.
pub fn parse_read_result(result: &Value, picture: bool) -> Result<ResourceContent, String> {
    if let Some(problem) = unanswered_input(result).or_else(|| result_type_problem(result)) {
        return Err(problem);
    }
    // Supabase answers a resource it doesn't have with a tool result that
    // says so, not with an error and not with contents.
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        let said: Vec<&str> = result
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| item.get("text").and_then(Value::as_str))
            .collect();
        return Err(match said.join("\n").trim() {
            "" => "the server reported an error without saying which".to_string(),
            said => said.to_string(),
        });
    }
    let Some(contents) = result.get("contents").and_then(Value::as_array) else {
        return Err("the server's answer has no contents".to_string());
    };
    parts_read(contents, picture)
}

/// Map one part of a `resources/read` result, whatever came beside it: the
/// file a skill's entry vouches for ([`super::file_content`]).
///
/// # Errors
/// As [`parse_read_result`]'s.
pub fn parse_content(part: &Value, picture: bool) -> Result<ResourceContent, String> {
    parts_read(std::slice::from_ref(part), picture)
}

fn parts_read(contents: &[Value], picture: bool) -> Result<ResourceContent, String> {
    let mut image = None;
    let parts: Vec<(&str, String)> = contents
        .iter()
        .filter_map(|item| {
            let uri = item.get("uri").and_then(Value::as_str).unwrap_or_default();
            if let Some(text) = item.get("text").and_then(Value::as_str) {
                return Some((uri, text.to_string()));
            }
            let blob = item.get("blob").and_then(Value::as_str)?;
            let mime = item
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("unknown type");
            if picture && image.is_none() && mime.starts_with("image/") {
                image = Some(format!("data:{mime};base64,{blob}"));
                return Some((uri, format!("[image: {mime}]")));
            }
            Some((
                uri,
                format!(
                    "[{mime}, {} of binary data — not shown]",
                    encoded_size(blob)
                ),
            ))
        })
        .collect();
    let text = match parts.as_slice() {
        [] => return Err("the resource is empty".to_string()),
        [(_, text)] => text.clone(),
        parts => parts
            .iter()
            .map(|(uri, text)| format!("[resource: {uri}]\n{text}"))
            .collect::<Vec<_>>()
            .join("\n\n"),
    };
    Ok(ResourceContent { text, image })
}

/// What one server has to read, for [`resource_list`].
#[derive(Debug, Clone, Copy)]
pub struct ResourceShelf<'a> {
    pub server: &'a str,
    pub resources: &'a [McpResourceInfo],
    pub templates: &'a [McpResourceTemplate],
    /// Why its list couldn't be read, when it couldn't.
    pub problem: Option<&'a str>,
}

/// How much of a resource's description its line in the list carries: the
/// first sentence says what it is, and a list is read for the URIs.
const MAX_LISTED_CHARS: usize = 200;

/// The servers' resources as the model reads a list of them: a heading per
/// server, a line per resource. `query` keeps to those with its text in
/// their URI, name or description, whatever the case. The list stops at
/// `room` bytes and says how many it left out, and how to see them: cut like
/// any other output, it would only look complete.
#[must_use]
pub fn resource_list(shelves: &[ResourceShelf<'_>], query: Option<&str>, room: usize) -> String {
    let flat = |text: &str| crate::llm::tools::flatten_one_line(text).to_lowercase();
    let query = flat(query.unwrap_or_default());
    let wanted =
        |texts: &[&str]| query.is_empty() || texts.iter().any(|text| flat(text).contains(&query));
    let mut out = String::new();
    let mut left_out = 0;
    let mut add = |heading: &mut Option<String>, line: String| {
        let heading_len = heading.as_ref().map_or(0, |text| text.len() + 2);
        if left_out > 0 || out.len() + heading_len + line.len() + 1 > room {
            left_out += 1;
            return;
        }
        if let Some(heading) = heading.take() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&heading);
            out.push('\n');
        }
        out.push_str(&line);
        out.push('\n');
    };
    for shelf in shelves {
        let mut heading = Some(format!("Resources of {}:", shelf.server));
        for resource in shelf.resources {
            if wanted(&[
                &resource.uri,
                &resource.name,
                resource.label(),
                &resource.description,
            ]) {
                let size = resource.size.map(byte_size);
                let facts = [resource.mime_type.as_deref(), size.as_deref()];
                add(
                    &mut heading,
                    listed(
                        &resource.uri,
                        resource.label(),
                        &resource.description,
                        &facts,
                    ),
                );
            }
        }
        let mut heading = Some(format!(
            "Templates of {}, to read with each {{place}} filled in:",
            shelf.server
        ));
        for template in shelf.templates {
            if wanted(&[
                &template.uri_template,
                &template.name,
                template.label(),
                &template.description,
            ]) {
                add(
                    &mut heading,
                    listed(
                        &template.uri_template,
                        template.label(),
                        &template.description,
                        &[template.mime_type.as_deref()],
                    ),
                );
            }
        }
        if let Some(problem) = shelf.problem {
            add(
                &mut Some(format!("{}'s list couldn't be read:", shelf.server)),
                crate::llm::tools::flatten_one_line(problem),
            );
        }
    }
    if left_out > 0 {
        out.push_str(&format!(
            "\n{left_out} more not shown: narrow the list with `server` or `query`.\n"
        ));
    }
    if out.is_empty() {
        return if query.is_empty() {
            "No resources are listed.".to_string()
        } else {
            "No listed resource matches the query.".to_string()
        };
    }
    out.truncate(out.trim_end().len());
    out
}

/// A resource as a message can name it, `@docs:file:///readme.md`
/// (`docs/input/file-search.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceMention {
    /// What it is called.
    pub label: String,
    /// What goes behind the `@`: the server's name, a `:` and the URI.
    pub target: String,
}

impl ResourceMention {
    #[must_use]
    pub fn new(server: &str, resource: &McpResourceInfo) -> Self {
        Self {
            label: crate::llm::tools::flatten_one_line(resource.label()),
            target: format!("{server}:{}", resource.uri),
        }
    }
}

/// The `mentions` that `query`, typed behind an `@`, may mean: by what goes
/// there, or by what the resource is called. The closest first, those as
/// close in the order they come.
#[must_use]
pub fn matching_mentions(query: &str, mentions: &[ResourceMention]) -> Vec<ResourceMention> {
    let score = |text: &str| fuzzy_match(query, text).map(|(score, _)| score);
    let mut found: Vec<(i32, &ResourceMention)> = mentions
        .iter()
        .filter_map(|mention| Some((score(&mention.target).max(score(&mention.label))?, mention)))
        .collect();
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    found
        .into_iter()
        .map(|(_, mention)| mention.clone())
        .collect()
}

/// What a directory holds, as the model reads it. Its server gives that a
/// page at a time and as much as it likes, so an entry becomes its line as it
/// comes, and there are only as many as the answer has room for.
#[derive(Debug)]
pub struct DirectoryList {
    uri: String,
    lines: String,
    room: usize,
    is_cut: bool,
}

/// What a [`DirectoryList`] that isn't all of it ends on.
const MORE_IN_DIRECTORY: &str = "\n\nThere is more in it than is shown here.";

impl DirectoryList {
    /// The list of the directory `uri`, in up to `room` bytes.
    #[must_use]
    pub fn new(uri: &str, room: usize) -> Self {
        Self {
            uri: uri.to_string(),
            lines: String::new(),
            room: room.saturating_sub(uri.len() + 100),
            is_cut: false,
        }
    }

    /// Add `entries`, as far as they fit. Is there room for more?
    pub fn add(&mut self, entries: &[McpResourceInfo]) -> bool {
        for entry in entries {
            let size = entry.size.map(byte_size);
            let line = listed(
                &entry.uri,
                entry.label(),
                &entry.description,
                &[entry.mime_type.as_deref(), size.as_deref()],
            );
            if self.lines.len() + line.len() + 1 > self.room {
                self.is_cut = true;
                break;
            }
            self.lines.push('\n');
            self.lines.push_str(&line);
        }
        !self.is_cut
    }

    /// Say that there is more than was added.
    pub fn cut(&mut self) {
        self.is_cut = true;
    }

    /// The list as it is read.
    #[must_use]
    pub fn text(&self) -> String {
        let Self { uri, lines, .. } = self;
        let more = if self.is_cut { MORE_IN_DIRECTORY } else { "" };
        if lines.is_empty() && !self.is_cut {
            format!("{uri} is an empty directory.")
        } else {
            format!("{uri} is a directory. It holds:{lines}{more}")
        }
    }
}

/// One line of the list: the URI, what it is called where that says more,
/// what it is, and its type and size.
fn listed(uri: &str, label: &str, description: &str, facts: &[Option<&str>]) -> String {
    let flat = crate::llm::tools::flatten_one_line;
    let mut line = format!("- {}", flat(uri));
    let label = flat(label);
    if !label.is_empty() && label != uri {
        line.push_str(&format!(" ({label})"));
    }
    let description = flat(description);
    if !description.is_empty() {
        let mut chars = description.chars();
        let head: String = chars.by_ref().take(MAX_LISTED_CHARS).collect();
        line.push_str(&format!(": {}", head.trim_end()));
        if chars.next().is_some() {
            line.push('…');
        }
    }
    let facts: Vec<String> = facts.iter().flatten().map(|fact| flat(fact)).collect();
    if !facts.is_empty() {
        line.push_str(&format!(" [{}]", facts.join(", ")));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vercel's `resources/list`, its one resource being its skill's body.
    #[test]
    fn a_resources_page_parses_and_chains() {
        let (resources, cursor) = parse_resources_page(
            &json!({
                "resources": [
                    {"uri": "skill://vercel/optimize-performance/SKILL.md",
                     "name": "optimize-performance", "mimeType": "text/markdown",
                     "description": " Optimize a deployment ", "size": 7917},
                    {"uri": "postgres://db/users", "name": "users", "title": "The users table"},
                    {"uri": "file:///bare"}
                ],
                "nextCursor": "p2"
            })
            .into(),
        );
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
        }).into());
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].uri, "https://e.com/p");
        assert_eq!(cursor, None);
        assert!(parse_resources_page(&json!({}).into()).0.is_empty());
        assert!(
            parse_resources_page(&json!({"resources": "none"}).into())
                .0
                .is_empty()
        );
    }

    #[test]
    fn a_templates_page_parses_and_chains() {
        let (templates, cursor) = parse_templates_page(
            &json!({
                "resourceTemplates": [
                    {"uriTemplate": "skill://vercel/{+path}", "name": "skill-file",
                     "title": "A skill's file", "mimeType": "text/plain"},
                    {"name": "no template"},
                    {"uriTemplate": "ui://widget/{id}", "name": "widget"}
                ],
                "nextCursor": ""
            })
            .into(),
        );
        assert_eq!(templates.len(), 1);
        assert_eq!(templates[0].uri_template, "skill://vercel/{+path}");
        assert_eq!(templates[0].label(), "A skill's file");
        // An empty cursor is a cursor.
        assert_eq!(cursor.as_deref(), Some(""));
    }

    #[test]
    fn a_read_gives_the_text_as_it_is() {
        let read = parse_read_result(
            &json!({
                "resultType": "complete",
                "contents": [{"uri": "a://b", "mimeType": "text/plain", "text": "line\n  two\n"}]
            }),
            true,
        )
        .expect("reads");
        assert_eq!(read.text, "line\n  two\n");
        assert_eq!(read.image, None);
    }

    /// A read of a directory answers with one part per file: each says whose
    /// text it is.
    #[test]
    fn several_parts_are_told_apart() {
        let read = parse_read_result(
            &json!({"contents": [
                {"uri": "a://1", "text": "one"},
                {"uri": "a://2", "text": "two"}
            ]}),
            true,
        )
        .expect("reads");
        assert_eq!(
            read.text,
            "[resource: a://1]\none\n\n[resource: a://2]\ntwo"
        );
    }

    /// Base64 is never put in front of the model: a picture goes where
    /// pictures go, and anything else is described.
    #[test]
    fn binary_contents_are_shown_or_described() {
        let blob = "A".repeat(4096);
        let result = json!({"contents": [
            {"uri": "a://pic", "mimeType": "image/png", "blob": blob},
        ]});
        let shown = parse_read_result(&result, true).expect("reads");
        assert_eq!(shown.text, "[image: image/png]");
        assert_eq!(
            shown.image.as_deref(),
            Some(format!("data:image/png;base64,{blob}").as_str())
        );
        let nowhere = parse_read_result(&result, false).expect("reads");
        assert_eq!(nowhere.image, None);
        assert_eq!(
            nowhere.text,
            "[image/png, 3.0 KB of binary data — not shown]"
        );
        let archive = parse_read_result(
            &json!({"contents": [{"uri": "a://z", "mimeType": "application/zip", "blob": blob}]}),
            true,
        )
        .expect("reads");
        assert_eq!(archive.image, None);
        assert!(
            archive.text.starts_with("[application/zip, 3.0 KB"),
            "{}",
            archive.text
        );
    }

    /// Every way a server says no that isn't a JSON-RPC error.
    #[test]
    fn a_read_with_nothing_in_it_says_why() {
        // Supabase's own answer to a resource it doesn't have.
        assert_eq!(
            parse_read_result(
                &json!({"isError": true, "content": [
                    {"type": "text", "text": "Resource not found: supabase://nope"}
                ]}),
                true
            ),
            Err("Resource not found: supabase://nope".to_string())
        );
        for (result, why) in [
            (json!({"isError": true}), "without saying which"),
            (json!({"contents": []}), "empty"),
            (json!({"resultType": "complete"}), "no contents"),
            (json!({"resultType": "later"}), "does not know"),
            (
                json!({"resultType": "input_required", "requestState": "s"}),
                "repeated",
            ),
            (
                json!({"resultType": "input_required",
                       "inputRequests": {"r": {"method": "roots/list"}}}),
                "roots/list",
            ),
        ] {
            let error = parse_read_result(&result, true).expect_err("nothing to read");
            assert!(error.contains(why), "{result}: {error}");
        }
    }

    fn shelf<'a>(
        server: &'a str,
        resources: &'a [McpResourceInfo],
        templates: &'a [McpResourceTemplate],
    ) -> ResourceShelf<'a> {
        ResourceShelf {
            server,
            resources,
            templates,
            problem: None,
        }
    }

    fn lab() -> (Vec<McpResourceInfo>, Vec<McpResourceTemplate>) {
        let (resources, _) = parse_resources_page(
            &json!({"resources": [
                {"uri": "lab://readme", "name": "readme", "title": "README",
                 "description": "How the lab\nworks", "mimeType": "text/markdown", "size": 1229},
                {"uri": "lab://logo.png", "name": "lab://logo.png", "mimeType": "image/png"},
                {"uri": "lab://bare"}
            ]})
            .into(),
        );
        let (templates, _) = parse_templates_page(
            &json!({"resourceTemplates": [
                {"uriTemplate": "lab://notes/{name}", "name": "note", "description": "A note."}
            ]})
            .into(),
        );
        (resources, templates)
    }

    #[test]
    fn a_list_gives_every_uri_and_what_it_is() {
        let (resources, templates) = lab();
        assert_eq!(
            resource_list(
                &[
                    shelf("docs", &resources, &templates),
                    shelf("empty", &[], &[]),
                    ResourceShelf {
                        problem: Some("the disk\nis on fire"),
                        ..shelf("sick", &[], &[])
                    },
                ],
                None,
                usize::MAX,
            ),
            "Resources of docs:\n\
             - lab://readme (README): How the lab works [text/markdown, 1.2 KB]\n\
             - lab://logo.png [image/png]\n\
             - lab://bare\n\
             \n\
             Templates of docs, to read with each {place} filled in:\n\
             - lab://notes/{name} (note): A note.\n\
             \n\
             sick's list couldn't be read:\n\
             the disk is on fire"
        );
    }

    #[test]
    fn a_list_keeps_to_what_was_asked_for() {
        let (resources, templates) = lab();
        let shelves = [shelf("docs", &resources, &templates)];
        // By its URI, its name, its title or its description, in any case.
        for (query, uri) in [
            ("LOGO", "lab://logo.png"),
            ("Readme", "lab://readme"),
            (" lab  works ", "lab://readme"),
            ("a note.", "lab://notes/{name}"),
            ("nowhere", ""),
        ] {
            let list = resource_list(&shelves, Some(query), usize::MAX);
            let uris: Vec<&str> = list
                .lines()
                .filter_map(|line| line.strip_prefix("- "))
                .map(|line| line.split([' ', ':']).next().unwrap())
                .collect();
            if uri.is_empty() {
                assert_eq!(list, "No listed resource matches the query.", "{query:?}");
            } else {
                assert_eq!(uris.len(), 1, "{query:?}: {list}");
                assert!(list.contains(uri), "{query:?}: {list}");
            }
        }
        assert_eq!(
            resource_list(&[], None, usize::MAX),
            "No resources are listed."
        );
        assert_eq!(
            resource_list(&shelves, Some("  "), usize::MAX)
                .lines()
                .count(),
            7
        );
    }

    /// A list cut like other output would only look complete.
    #[test]
    fn a_list_too_long_says_what_it_left_out() {
        let page: Vec<Value> = (0..500)
            .map(|n| json!({"uri": format!("db://rows/{n}"), "description": "A row"}))
            .collect();
        let (resources, _) = parse_resources_page(&json!({"resources": page}).into());
        let (_, templates) = lab();
        let shelves = [shelf("db", &resources, &templates)];
        let list = resource_list(&shelves, None, 1000);
        let shown = list.lines().filter(|line| line.starts_with("- ")).count();
        assert!((10..100).contains(&shown), "{shown}");
        assert!(list.len() < 1100, "{}", list.len());
        // The template after them is one of those left out.
        assert!(
            list.ends_with(&format!(
                "\n\n{} more not shown: narrow the list with `server` or `query`.",
                501 - shown
            )),
            "{list}"
        );
    }

    #[test]
    fn a_directory_lists_what_is_in_it() {
        let (entries, _) = parse_resources_page(
            &json!({"resources": [
                {"uri": "s://t/a.md", "name": "a.md", "mimeType": "text/markdown", "size": 90},
                {"uri": "s://t/more", "name": "more", "mimeType": "inode/directory"}
            ]})
            .into(),
        );
        let mut list = DirectoryList::new("s://t", 1_000);
        assert_eq!(list.text(), "s://t is an empty directory.");
        assert!(list.add(&entries));
        let both = "s://t is a directory. It holds:\n\
                    - s://t/a.md (a.md) [text/markdown, 90 bytes]\n\
                    - s://t/more (more) [inode/directory]";
        assert_eq!(list.text(), both);
        list.cut();
        assert_eq!(list.text(), format!("{both}{MORE_IN_DIRECTORY}"));
        // Never more than there is room for, and it says so.
        for room in 0..300 {
            let mut list = DirectoryList::new("s://t", room);
            let fits = list.add(&entries);
            assert_eq!(fits, list.text() == both, "{room}");
            assert!(room < 105 || list.text().len() <= room, "{room}");
        }
    }

    #[test]
    fn a_long_description_is_cut_in_the_list() {
        let (resources, _) = parse_resources_page(
            &json!({"resources": [
                {"uri": "a://b", "description": "word ".repeat(100)}
            ]})
            .into(),
        );
        let list = resource_list(&[shelf("s", &resources, &[])], None, usize::MAX);
        assert_eq!(list.lines().nth(1).unwrap().chars().count(), 209, "{list}");
        assert!(list.ends_with("word…"), "{list}");
    }

    /// An address a server writes in a text of its own is one it has named.
    /// Another that only shares a part with it is not.
    #[test]
    fn a_text_writes_an_address_when_all_of_it_is_there() {
        const BILLING: &str = "skill://billing/SKILL.md";
        for text in [
            BILLING,
            "For a refund, load skill://billing/SKILL.md.",
            "Load skill://billing/SKILL.md, then skill://refunds/SKILL.md",
            "Read \"skill://billing/SKILL.md\" first",
            "See [billing](skill://billing/SKILL.md) or `lib://notes`",
            "**skill://billing/SKILL.md**\n\nRefunds",
            "One\nskill://billing/SKILL.md\nTwo",
            "Not skill://billing/SKILL.md.bak but <skill://billing/SKILL.md>",
        ] {
            assert!(writes_uri(text, BILLING), "{text}");
        }
        for text in [
            "",
            "Billing is at skill://billing",
            "skill://billing/SKILL.md.bak",
            "skill://billing/SKILL.md#v2",
            "skill://billing/SKILL.md?v=2",
            "myskill://billing/SKILL.md",
        ] {
            assert!(!writes_uri(text, BILLING), "{text}");
        }
        for part in [
            "skill://billing",
            "skill://billing/SKILL",
            "billing/SKILL.md",
            "",
        ] {
            assert!(!writes_uri(BILLING, part), "{part}");
        }
        // Punctuation of its own is no end of it.
        let odd = "lib://notes(old)/etc.";
        assert!(writes_uri("Start at lib://notes(old)/etc. and go on", odd));
        assert!(!writes_uri("Start at lib://notes(old)/etc", odd));
    }

    /// What a server puts in front of the model to be read: links, files it
    /// sends along, and what a directory holds, in a call's result or a
    /// task's.
    #[test]
    fn a_result_names_the_resources_it_links_to() {
        let content = json!([
            {"type": "text", "text": "See log://in-words"},
            {"type": "resource_link", "uri": "log://today", "name": "today"},
            {"type": "resource", "resource": {"uri": "log://sent", "text": "Hi."}},
            {"type": "resource_link", "uri": 7},
            {"type": "image", "uri": "log://not-a-link"}
        ]);
        let named = ["log://today", "log://sent"];
        assert_eq!(linked_uris(&json!({"content": content})), named);
        let task = json!({"status": "completed", "result": {"content": content}});
        assert_eq!(linked_uris(&task), named);
        let prompt = json!({"messages": [
            {"role": "user", "content": {"type": "resource_link", "uri": "a://1"}},
            {"role": "user", "content": [{"type": "resource_link", "uri": "a://2"}]}
        ]});
        assert_eq!(linked_uris(&prompt), ["a://1", "a://2"]);
        let read = json!({"contents": [{"uri": "a://1/part", "text": "Hi."}]});
        assert_eq!(linked_uris(&read), ["a://1/part"]);
        let directory = json!({"resources": [{"uri": "a://dir/file", "name": "file"}]});
        assert_eq!(linked_uris(&directory), ["a://dir/file"]);
        assert!(linked_uris(&json!({"content": "text"})).is_empty());
    }
}
