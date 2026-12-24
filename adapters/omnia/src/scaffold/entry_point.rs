//! Reads the entry point a contract fixes for each requirement it applies to:
//! the route the SDK serves, the message it consumes, and the stem a route's
//! resource names.

use std::collections::BTreeMap;

use emery_sdk::Route;
use emery_sdk::spec::{Contract, Requirement};
use emery_sdk::survey::route::Spelling;

use super::stem_of;
use crate::layout;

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

// The entry point each contract fixes, by the id of each requirement of its
// owning stem. A requirement no contract fixes one for is the turn's to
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
    // system-wide contract names no requirement, so it fixes nothing, and a
    // recorded example is no definition, so it fixes nothing either.
    //
    // One entry point is laid once per build, so it is fixed only for the
    // requirements of one stem: the stem the route's resource names where one
    // of the contract's requirements is laid there, else the stem of its first
    // requirement outside `start`. Its requirements in other stems get a
    // function, and a contract whose requirements are all `start`'s fixes
    // nothing.
    pub fn of(contracts: &[Contract], requirements: &[Requirement]) -> Self {
        let mut points = Self::default();
        for contract in contracts.iter().filter(|contract| !contract.is_example()) {
            let applies: Vec<&Requirement> = contract
                .requirements
                .iter()
                .filter_map(|id| requirements.iter().find(|requirement| requirement.id == *id))
                .collect();
            let route = sole_line(&contract.content, ROUTE_LINE)
                .and_then(|text| Route::parse(text).ok())
                .filter(|route| METHODS.iter().any(|(name, _)| *name == route.method));
            if let Some(route) = route {
                let homes: Vec<String> =
                    applies.iter().map(|requirement| home(requirement, Some(&route))).collect();
                let named = resource(&route).filter(|stem| homes.contains(stem) && is_laid(stem));
                if let Some(owner) =
                    named.or_else(|| homes.iter().find(|stem| is_laid(stem)).cloned())
                {
                    for (requirement, home) in applies.iter().zip(&homes) {
                        if *home == owner {
                            points
                                .routes
                                .entry(requirement.id.clone())
                                .or_insert_with(|| route.clone());
                        }
                    }
                }
            }
            let message = sole_line(&contract.content, MESSAGE_LINE).filter(|name| is_topic(name));
            if let Some(message) = message {
                let homes: Vec<String> =
                    applies.iter().map(|requirement| home(requirement, None)).collect();
                if let Some(owner) = homes.iter().find(|stem| is_laid(stem)) {
                    for (requirement, home) in applies.iter().zip(&homes) {
                        if home == owner {
                            points
                                .messages
                                .entry(requirement.id.clone())
                                .or_insert_with(|| message.to_owned());
                        }
                    }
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

// Whether the scaffold lays a stem's crate: every stem but `start`, whose
// requirements no crate serves.
fn is_laid(stem: &str) -> bool {
    !layout::is_start_stem(stem)
}

// The stem a requirement is laid under: its own, or for a `start`
// requirement the stem its route's resource names.
fn home(requirement: &Requirement, route: Option<&Route>) -> String {
    let own = stem_of(requirement);
    if layout::is_start_stem(own)
        && let Some(stem) = route.and_then(resource).filter(|stem| !layout::is_start_stem(stem))
    {
        return stem;
    }
    own.to_owned()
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
