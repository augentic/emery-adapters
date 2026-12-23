//! Templates each path segment holding a value the recordings show as the
//! user's own.
//!
//! The recorder templates ids and keeps every other segment as sent, so a
//! name the user signed in with stays in a path. A segment holds the user's
//! own value where the recordings show that value elsewhere:
//!
//! - typed into a field;
//! - as a control's name the recorder masked;
//! - in a response, where the segment is spelled like an identifier, with a
//!   letter and a digit.
//!
//! The recorder keeps such values as hashes alone, so a segment is hashed
//! the same way to compare. Such a segment reads `{value}`, like an id.

use std::fmt::Write as _;

use sha2::{Digest as _, Sha256};

use super::Read;
use super::recording::Recording;

const VALUE: &str = "{value}";

// The bounds of a value the recorder hashes, in characters.
const SHORTEST: usize = 3;
const LONGEST: usize = 200;

// Rewrites the paths, routes, and response shape keys of every recording
// with each segment holding the user's value templated.
pub fn template(reads: &mut [Read]) {
    let mut values = Values::default();
    for read in reads.iter() {
        values.gather(&read.recording);
    }
    if values.typed.is_empty() && values.named.is_empty() && values.held.is_empty() {
        return;
    }
    for read in reads.iter_mut() {
        values.apply(&mut read.recording);
    }
}

// The hashes of the values the recordings show as the user's own. A typed
// value and a response value are hashed as the recorder compares values,
// a masked name exactly.
#[derive(Default)]
struct Values {
    typed: Vec<String>,
    named: Vec<String>,
    held: Vec<String>,
}

impl Values {
    fn gather(&mut self, recording: &Recording) {
        self.held.extend(recording.held.iter().cloned());
        for step in recording.scenarios.iter().flat_map(|scenario| &scenario.steps) {
            let action = &step.action;
            self.typed.extend(action.value.as_ref().and_then(|value| value.hash.clone()));
            self.named.extend(action.target.as_ref().and_then(|target| target.name_hash.clone()));
            self.named.extend(step.controls.iter().filter_map(|control| control.name_hash.clone()));
        }
    }

    fn apply(&self, recording: &mut Recording) {
        for step in recording.scenarios.iter_mut().flat_map(|scenario| &mut scenario.steps) {
            if let Some(route) = &mut step.route {
                *route = self.path(route);
            }
            if let Some(path) = &mut step.action.path {
                *path = self.path(path);
            }
            for call in &mut step.calls {
                call.path = self.path(&call.path);
                if let Some(key) = &mut call.shape {
                    *key = self.key(key);
                }
            }
        }
        for shape in &mut recording.shapes {
            shape.path = self.path(&shape.path);
            shape.key = self.key(&shape.key);
        }
    }

    fn path(&self, path: &str) -> String {
        let segments = path.split('/');
        let templated = segments.map(|segment| if self.holds(segment) { VALUE } else { segment });
        templated.collect::<Vec<&str>>().join("/")
    }

    // A shape's key, `GET /api/items?page 200`, with its path templated.
    fn key(&self, key: &str) -> String {
        let Some((method, rest)) = key.split_once(' ') else { return key.to_owned() };
        let Some((target, status)) = rest.rsplit_once(' ') else { return key.to_owned() };
        let (path, query) =
            target.split_once('?').map_or((target, None), |(path, query)| (path, Some(query)));
        let mut templated = format!("{method} {}", self.path(path));
        if let Some(query) = query {
            let _ = write!(templated, "?{query}");
        }
        let _ = write!(templated, " {status}");
        templated
    }

    fn holds(&self, segment: &str) -> bool {
        if segment.starts_with('{') || version(segment) {
            return false;
        }
        let decoded = decode(segment);
        let value = decoded.trim();
        if !(SHORTEST..=LONGEST).contains(&value.chars().count()) {
            return false;
        }
        let hash = value_hash(value);
        self.typed.contains(&hash)
            || self.named.contains(&exact_hash(value))
            || (self.held.contains(&hash) && identifier(value))
    }
}

// An API version, `v2`, is never a value.
fn version(segment: &str) -> bool {
    segment.strip_prefix(['v', 'V']).is_some_and(|digits| {
        (1..=2).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn identifier(value: &str) -> bool {
    value.chars().any(char::is_alphabetic) && value.chars().any(|char| char.is_ascii_digit())
}

// The segment with its percent escapes undone, or as sent where they do not
// spell UTF-8.
fn decode(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        if byte != b'%' {
            decoded.push(byte);
            at += 1;
            continue;
        }
        let pair = bytes.get(at + 1..at + 3).filter(|pair| pair.iter().all(u8::is_ascii_hexdigit));
        let Some(byte) = pair
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
        else {
            return segment.to_owned();
        };
        decoded.push(byte);
        at += 3;
    }
    String::from_utf8(decoded).unwrap_or_else(|_| segment.to_owned())
}

// The recorder's hash of a value as compared: trimmed, lowercased, and its
// runs of whitespace one space.
fn value_hash(value: &str) -> String {
    let mut normal = String::from("v1:");
    let mut space = false;
    for char in value.trim().to_lowercase().chars() {
        if char.is_whitespace() {
            space = true;
            continue;
        }
        if space {
            normal.push(' ');
            space = false;
        }
        normal.push(char);
    }
    short(&Sha256::digest(normal.as_bytes()))
}

// The recorder's hash of a value exactly as written.
fn exact_hash(value: &str) -> String {
    short(&Sha256::digest(format!("x1:{value}").as_bytes()))
}

// The first eight bytes of a digest in hexadecimal, as the recorder keeps it.
fn short(digest: &[u8]) -> String {
    digest[..8].iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}
