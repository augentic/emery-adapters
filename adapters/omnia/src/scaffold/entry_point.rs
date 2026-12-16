//! Reads the entry point a contract fixes for each requirement it applies to:
//! the route the SDK serves, the message it consumes, and the stem a route's
//! resource names.

use std::collections::BTreeMap;

use emery_sdk::Route;
use emery_sdk::spec::{Contract, Requirement};
use emery_sdk::survey::route::Spelling;

// The methods `axum::routing` has a method router for, each with that
// function.
const METHODS: [(&str, &str); 5] =
    [("DELETE", "delete"), ("GET", "get"), ("PATCH", "patch"), ("POST", "post"), ("PUT", "put")];

// A typed route spells every parameter `{name}`, so a segment holding a
// brace is the one pattern.
const TYPED: Spelling = Spelling {
    pattern: &['{'],
    param_name: |segment| segment.trim_start_matches('{').trim_end_matches('}'),
};

// The line of a contract's definition that fixes a route, `Route: POST
// /orders`, and the one that fixes a message, `Message: orders.placed`. A
// placeholder until contracts settle how they spell an interface.
const ROUTE_LINE: &str = "Route:";
const MESSAGE_LINE: &str = "Message:";

// The entry point each contract fixes, by the id of each requirement it
// applies to. A requirement no contract fixes one for is the turn's to
// reach, so it scaffolds a function.
#[derive(Default)]
pub struct EntryPoints {
    routes: BTreeMap<String, Route>,
    messages: BTreeMap<String, String>,
}

impl EntryPoints {
    // The one route line and the one message line of each contract, the
    // first contract fixing a requirement winning. A contract spelling two
    // routes or two messages fixes neither, since a line names no
    // requirement of the several it may apply to. A route fixes one only
    // where the SDK has a route function for its method, so a `HEAD` or
    // `OPTIONS` route is none; a message only where it is a topic token. A
    // system-wide contract names no requirement, so it fixes nothing.
    pub fn of(contracts: &[Contract]) -> Self {
        let mut points = Self::default();
        for contract in contracts {
            let route = sole_line(&contract.content, ROUTE_LINE)
                .and_then(|text| Route::parse(text).ok())
                .filter(|route| METHODS.iter().any(|(name, _)| *name == route.method));
            let message = sole_line(&contract.content, MESSAGE_LINE).filter(|name| is_topic(name));
            for id in &contract.requirements {
                if let Some(route) = &route {
                    points.routes.entry(id.clone()).or_insert_with(|| route.clone());
                }
                if let Some(message) = message {
                    points.messages.entry(id.clone()).or_insert_with(|| message.to_owned());
                }
            }
        }
        points
    }

    pub fn route(&self, requirement: &Requirement) -> Option<&Route> {
        self.routes.get(&requirement.id)
    }

    pub fn message(&self, requirement: &Requirement) -> Option<&str> {
        self.messages.get(&requirement.id).map(String::as_str)
    }
}

// The text after `label` on the one line of `content` it leads, a list
// marker before it and a code span's backticks around the text aside; none
// where no line or several lines lead with it.
fn sole_line<'c>(content: &'c str, label: &str) -> Option<&'c str> {
    let mut texts = content.lines().filter_map(|line| {
        let line = line.trim();
        let line = line.strip_prefix(['-', '*']).map_or(line, str::trim_start);
        let text = line.strip_prefix(label)?.trim().trim_matches('`').trim();
        (!text.is_empty()).then_some(text)
    });
    let text = texts.next()?;
    texts.next().is_none().then_some(text)
}

fn is_topic(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | ':' | '~' | '%' | '@')
        })
}

// The method router function for `method`, `get` for one it has none for.
pub fn method_fn(method: &str) -> &'static str {
    METHODS.iter().find(|(name, _)| *name == method).map_or("get", |(_, function)| function)
}

// Whether the method carries a request body the handler reads as JSON.
pub fn carries_body(method: &str) -> bool {
    matches!(method, "POST" | "PUT" | "PATCH")
}

// The stem the route's first resource segment names, `health` for `GET
// /api/health/live`; none for a route of parameters and noise alone.
pub fn resource(route: &Route) -> Option<String> {
    TYPED.stem(&route.path)
}
