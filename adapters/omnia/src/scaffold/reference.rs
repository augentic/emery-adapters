//! Reads the slice and the design for the roles, idioms, streams, and rules
//! they spell, and selects the reference passages they need.

use std::collections::BTreeSet;
use std::iter;

use emery_sdk::target::Slice;
use emery_sdk::words;

mod idioms;
mod passages;
mod roles;
mod rules;
mod stream;

pub use self::idioms::{Idiom, idioms, skips};
pub use self::passages::{Laid, Needs, passages};
pub use self::roles::{Role, roles};
pub use self::rules::{Gate, Rules};
pub use self::stream::{Inbound, Wire, inbound, registration, wire};

// The blocks of `text`: the runs of lines between blank lines outside a
// fence, so a signature's blank lines stay within its block.
pub fn blocks(text: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut in_fence = false;
    let mut start: Option<usize> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with("```") {
            in_fence = !in_fence;
        }
        if line.trim().is_empty() && !in_fence {
            if let Some(from) = start.take() {
                blocks.push(text[from..at].trim_end());
            }
        } else if start.is_none() {
            start = Some(at);
        }
        at += line.len();
    }
    if let Some(from) = start {
        blocks.push(text[from..].trim_end());
    }
    blocks
}

// The requirement ids of the part the slice is cut from: its own and those
// the `Requirements:` line of the part's plan entry lists, so a slice reads
// what the design says of the part whole.
fn part_ids(slice: &Slice) -> BTreeSet<String> {
    let listed = slice.plan.lines().find_map(|line| line.strip_prefix("Requirements:"));
    let mut ids: BTreeSet<String> = listed.map_or_default(cited).into_iter().collect();
    ids.extend(slice.requirements.iter().map(|requirement| requirement.id.clone()));
    ids
}

fn spells(text: &str, words: &[&str]) -> bool {
    let mut spelled = BTreeSet::new();
    spell(text, &mut spelled);
    words.iter().any(|word| spelled.contains(*word))
}

// The sentences of `text`: each line cut after a full stop, a semicolon, a
// question mark, or an exclamation mark that a space or the line's end
// follows, so a dot within a path or a version continues its sentence.
fn sentences(text: &str) -> impl Iterator<Item = &str> {
    text.lines().flat_map(|line| {
        let mut sentences = Vec::new();
        let mut start = 0;
        let bytes = line.as_bytes();
        for (at, byte) in bytes.iter().enumerate() {
            if matches!(byte, b'.' | b';' | b'?' | b'!')
                && bytes.get(at + 1).is_none_or(u8::is_ascii_whitespace)
            {
                sentences.push(&line[start..=at]);
                start = at + 1;
            }
        }
        if start < line.len() {
            sentences.push(&line[start..]);
        }
        sentences
    })
}

fn own_words(slice: &Slice) -> BTreeSet<String> {
    let mut spelled = BTreeSet::new();
    for text in own_texts(slice) {
        spell(text, &mut spelled);
    }
    spelled
}

fn own_texts(slice: &Slice) -> impl Iterator<Item = &str> {
    slice
        .requirements
        .iter()
        .flat_map(|requirement| {
            iter::once(requirement.subject.as_str())
                .chain(requirement.statement.iter().map(String::as_str))
                .chain(requirement.scenarios.iter().flat_map(|scenario| {
                    iter::once(scenario.name.as_str())
                        .chain(scenario.given.iter().map(String::as_str))
                        .chain([scenario.when.as_str(), scenario.then.as_str()])
                        .chain(scenario.and.iter().map(String::as_str))
                }))
        })
        .chain(slice.brief.iter().map(String::as_str))
}

// Adds every word `text` spells, lowercased: each run of ASCII
// alphanumerics whole, and each word the lexicon's splitter cuts at a
// camel-case boundary within one, so `PostgreSQL` spells `postgresql` and
// `sql` both.
fn spell(text: &str, into: &mut BTreeSet<String>) {
    into.extend(
        text.split(|ch: char| !ch.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_lowercase),
    );
    into.extend(words(text));
}

// The requirement ids the paragraph cites, a `REQ-a through REQ-b` range
// expanded to every id within it.
fn cited(paragraph: &str) -> Vec<String> {
    const ID: &str = "REQ-";
    const THROUGH: &str = " through REQ-";
    let mut ids = Vec::new();
    let mut rest = paragraph;
    while let Some(at) = rest.find(ID) {
        let (first, after) = digits(&rest[at + ID.len()..]);
        rest = after;
        if first.is_empty() {
            continue;
        }
        ids.push(format!("{ID}{first}"));
        if let Some(after) = after.strip_prefix(THROUGH) {
            let (last, after) = digits(after);
            if let (Ok(from), Ok(to)) = (first.parse::<u32>(), last.parse::<u32>()) {
                ids.extend((from..=to).map(|n| format!("{ID}{n:0width$}", width = first.len())));
                rest = after;
            }
        }
    }
    ids
}

fn digits(text: &str) -> (&str, &str) {
    let rest = text.trim_start_matches(|ch: char| ch.is_ascii_digit());
    text.split_at(text.len() - rest.len())
}

// The section whose `##` heading starts with `heading`: the heading's text
// and the body below it, up to the next heading of the same or a higher
// level outside a fence.
fn section<'t>(text: &'t str, heading: &str) -> Option<(String, &'t str)> {
    let opened = format!("## {heading}");
    let mut in_fence = false;
    let mut start = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with("```") {
            in_fence = !in_fence;
        } else if !in_fence {
            match start {
                None if line.starts_with(&opened) => start = Some((at, line)),
                Some((from, title)) if line.starts_with("## ") || line.starts_with("# ") => {
                    return Some((title_of(title), text[from + title.len()..at].trim()));
                }
                _ => {}
            }
        }
        at += line.len();
    }
    start.map(|(from, title)| (title_of(title), text[from + title.len()..].trim()))
}

fn title_of(line: &str) -> String {
    line.trim_start_matches('#').trim().to_owned()
}
