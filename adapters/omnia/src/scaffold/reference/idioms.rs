//! Handler idioms and skipped-delivery predicates read from the slice's text.

use std::collections::BTreeSet;

use emery_sdk::target::{Requirement, Slice};

use super::own_words;

// Selected from the slice's requirements and brief alone, never the design,
// since the design's words name what every slice shares.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Idiom {
    Probe,
    CacheAside,
    OptimisticLock,
    Skip,
}

impl Idiom {
    pub const fn heading(self) -> &'static str {
        match self {
            Self::Probe => "A probe",
            Self::CacheAside => "A cache-aside read",
            Self::OptimisticLock => "A compare-and-swap update",
            Self::Skip => "A skipped message",
        }
    }
}

const IDIOM_WORDS: &[(Idiom, &[&str])] = &[
    (
        Idiom::Probe,
        &["deadline", "deadlines", "probe", "probed", "probes", "readiness", "timeout", "timeouts"],
    ),
    (
        Idiom::CacheAside,
        &[
            "cache",
            "cached",
            "caches",
            "caching",
            "invalidate",
            "invalidated",
            "invalidates",
            "invalidating",
            "invalidation",
            "ttl",
        ],
    ),
    (Idiom::OptimisticLock, &["cas", "etag", "optimistic"]),
    (
        Idiom::Skip,
        &["ignored", "ignores", "irrelevant", "relevant", "skip", "skipped", "skipping", "skips"],
    ),
];

// Prefixes (`skips`, `ignoring`, `discarded`) naming a message that produces nothing.
const SKIP_LEADS: &[&str] = &["skip", "ignor", "discard"];

// Words that make a statement a refusal (`Err`) rather than a skip (`Ok(())`).
const REFUSAL_WORDS: &[&str] = &[
    "rejected",
    "rejects",
    "rejection",
    "refused",
    "refuses",
    "refusal",
    "invalid",
    "malformed",
    "fails",
    "failure",
    "failed",
    "error",
];

// How many words past `no` an `event` makes the statement a skip.
const NO_EVENT_REACH: usize = 4;

pub fn skips(requirement: &Requirement) -> bool {
    let words: Vec<String> = requirement
        .statement
        .iter()
        .flat_map(|line| line.split(|ch: char| !ch.is_ascii_alphanumeric()))
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    if words.iter().any(|word| REFUSAL_WORDS.contains(&word.as_str())) {
        return false;
    }
    let leads = words.iter().any(|word| SKIP_LEADS.iter().any(|lead| word.starts_with(lead)));
    let no_event = words.iter().enumerate().any(|(at, word)| {
        word == "no"
            && words[at + 1..]
                .iter()
                .take(NO_EVENT_REACH)
                .any(|next| matches!(next.as_str(), "event" | "events"))
    });
    leads || no_event
}

pub fn idioms(slice: &Slice) -> BTreeSet<Idiom> {
    let spelled = own_words(slice);
    IDIOM_WORDS
        .iter()
        .filter(|(_, words)| words.iter().any(|word| spelled.contains(*word)))
        .map(|(idiom, _)| *idiom)
        .collect()
}
