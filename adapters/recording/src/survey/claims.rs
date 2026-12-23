//! States the claims a recording holds by itself: an `endpoint` for each
//! route the screen requested and a `type` for each response body shape.
//! The `contract` of each request waits for the operations the model
//! claims, in `requests`.
//!
//! The recorder keeps field names and types, never values, so a signature
//! spells the shape alone, of a body received or sent.

use std::fmt::Write as _;

use emery_sdk::{Claim, Trigger};

use super::recording::{Field, Shape};

// `None` where the route is outside the route grammar.
pub fn endpoint(route: &str, statuses: &[u16], anchor: Option<String>) -> Option<Claim> {
    let trigger = Trigger::http(route)
        .inspect_err(|bad| emery_sdk::tracing::debug!(route, %bad, "a request no route spells"))
        .ok()?;
    let statuses: Vec<String> = statuses.iter().map(u16::to_string).collect();
    let claim = Claim::endpoint(&trigger)
        .with_synopsis(format!("requested by the screen, answered {}", statuses.join(", ")));
    Some(anchored(claim, anchor))
}

// `None` for a body the recording names no field of.
pub fn body(shape: &Shape, anchor: Option<String>) -> Option<Claim> {
    let signature = signature(shape)?;
    let plural = if shape.samples == 1 { "" } else { "s" };
    let synopsis = format!(
        "the response body of {} {} answering {}, as recorded over {} sample{plural}",
        shape.method, shape.path, shape.status, shape.samples
    );
    Some(anchored(Claim::type_decl(&shape.key, &signature).with_synopsis(synopsis), anchor))
}

// The body's shape spelled from its recorded fields, `None` where the
// recording names no field of it.
pub fn signature(shape: &Shape) -> Option<String> {
    spell(&shape.root, &shape.fields)
}

// A body of `root` spelled from `fields`, `None` for one with no field: a
// response received or a request sent alike.
pub fn spell(root: &str, fields: &[Field]) -> Option<String> {
    if fields.is_empty() || !matches!(root, "array" | "object") {
        return None;
    }
    let mut node = Node::default();
    for field in fields {
        node.insert(field);
    }
    Some(spelled(root, &node.children, 0))
}

pub fn anchored(claim: Claim, anchor: Option<String>) -> Claim {
    match anchor {
        Some(anchor) => claim.at(anchor),
        None => claim,
    }
}

// A field of a response body under its name, `*` for an array's items.
#[derive(Default)]
struct Node<'s> {
    name: &'s str,
    kind: &'s str,
    required: bool,
    children: Vec<Self>,
}

impl<'s> Node<'s> {
    // A parent the field's path names but the recording does not list
    // is added, required and of no type.
    fn insert(&mut self, field: &'s Field) {
        let mut node = self;
        for name in field.path.split('/').skip(1) {
            let index =
                node.children.iter().position(|child| child.name == name).unwrap_or_else(|| {
                    node.children.push(Node {
                        name,
                        required: true,
                        ..Node::default()
                    });
                    node.children.len() - 1
                });
            node = &mut node.children[index];
        }
        node.kind = &field.kind;
        node.required = field.required;
    }
}

// A value of `kind`, its types joined by `|`, holding `children`, indented
// by `depth` levels.
fn spelled(kind: &str, children: &[Node<'_>], depth: usize) -> String {
    let item = children.iter().find(|child| child.name == "*");
    let fields: Vec<&Node<'_>> = children.iter().filter(|child| child.name != "*").collect();
    let mut members: Vec<String> = Vec::new();
    for member in kind.split('|').filter(|member| !member.is_empty()) {
        members.push(match (member, item) {
            ("array", Some(item)) => list(item, depth),
            ("object", _) if !fields.is_empty() => record(&fields, depth),
            _ => member.to_owned(),
        });
    }
    if members.is_empty() {
        members.extend(item.map(|item| list(item, depth)));
        if !fields.is_empty() {
            members.push(record(&fields, depth));
        }
    }
    members.join(" | ")
}

fn list(item: &Node<'_>, depth: usize) -> String {
    let (pad, close) = ("  ".repeat(depth + 1), "  ".repeat(depth));
    format!("[\n{pad}{}\n{close}]", spelled(item.kind, &item.children, depth + 1))
}

fn record(fields: &[&Node<'_>], depth: usize) -> String {
    let (pad, close) = ("  ".repeat(depth + 1), "  ".repeat(depth));
    let mut out = String::from("{");
    for field in fields {
        let optional = if field.required { "" } else { "?" };
        let value = spelled(field.kind, &field.children, depth + 1);
        let _ = write!(out, "\n{pad}{}{optional}: {value}", field.name);
    }
    let _ = write!(out, "\n{close}}}");
    out
}
