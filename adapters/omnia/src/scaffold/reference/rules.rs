//! Route-wide rules and request gate read from the design.

use std::collections::BTreeSet;

use super::{blocks, sentences, spell, spells};
use crate::layout;
use crate::scaffold::settings::Settings;
use crate::scaffold::{Work, stem_of};

const GATE_WORDS: &[&str] = &[
    "authenticate",
    "authenticated",
    "authenticates",
    "authenticating",
    "authentication",
    "unauthorised",
    "unauthorized",
];

// Fallback words naming the gate's prefix when no gate-word sentence spells a path.
const BEARER_WORDS: &[&str] = &["bearer"];

// Statuses a failure-to-wire-code mapping spells at least two of.
const STATUSES: &[&str] = &["400", "401", "403", "404", "409", "422", "500", "502", "503"];

pub struct Rules {
    pub paragraphs: Vec<String>,
    pub start_named: bool,
}

impl Rules {
    // Headings, `Type:` blocks, and bare fences are excluded.
    pub fn read(work: &Work) -> Self {
        let paragraphs = blocks(&work.design)
            .into_iter()
            .filter(|block| {
                !(block.starts_with('#') || block.starts_with("Type: ") || block.starts_with("```"))
            })
            .filter(|block| is_rule(block))
            .map(str::to_owned)
            .collect();
        let start_named =
            work.touched.iter().any(|requirement| layout::is_start_stem(stem_of(requirement)));
        Self {
            paragraphs,
            start_named,
        }
    }

    pub const fn is_empty(&self) -> bool {
        self.paragraphs.is_empty() && !self.start_named
    }

    // Sentences are read rather than whole paragraphs so a bootstrap paragraph
    // does not pull in store settings and a store paragraph does not name a
    // gate it lacks. Bearer sentences supply the prefix when gate sentences
    // spell none.
    pub fn gate(&self) -> Option<Gate> {
        let mut sentences = self.sentences_spelling(GATE_WORDS);
        let mut prefix = most_spelled_path(&sentences);
        if prefix.is_none() {
            let bearer = self.sentences_spelling(BEARER_WORDS);
            prefix = most_spelled_path(&bearer);
            sentences.extend(bearer);
        }
        let prefix = prefix?;
        let code = sentences
            .iter()
            .find_map(|sentence| quoted_after(sentence, "401"))
            .unwrap_or_else(|| Gate::DEFAULT_CODE.to_owned());
        let settings =
            Settings::spelled(Gate::SETTINGS.to_owned(), sentences.iter().copied(), |_| false);
        Some(Gate {
            prefix,
            code,
            settings,
        })
    }

    // The rule paragraphs' sentences spelling one of `words`, in order.
    fn sentences_spelling(&self, words: &[&str]) -> Vec<&str> {
        self.paragraphs
            .iter()
            .flat_map(|paragraph| sentences(paragraph))
            .filter(|sentence| spells(sentence, words))
            .collect()
    }
}

// The `/`-led path `sentences` spell most often, the first on a tie.
fn most_spelled_path(sentences: &[&str]) -> Option<String> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for token in sentences.iter().flat_map(|sentence| sentence.split_whitespace()) {
        let Some(path) = path_token(token) else { continue };
        match counts.iter_mut().find(|(known, _)| *known == path) {
            Some((_, count)) => *count += 1,
            None => counts.push((path, 1)),
        }
    }
    let mut most: Option<(String, usize)> = None;
    for (path, count) in counts {
        if most.as_ref().is_none_or(|(_, known)| count > *known) {
            most = Some((path, count));
        }
    }
    most.map(|(path, _)| path)
}

// The gate on the requests the design's rules spell: the prefix it mounts
// under, the settings it reads, and the wire code it refuses with.
#[derive(Clone)]
pub struct Gate {
    pub prefix: String,
    pub code: String,
    pub settings: Option<Settings>,
}

impl Gate {
    pub const DEFAULT_CODE: &str = "unauthorized";
    pub const ERROR: &str = "GateError";
    pub const FN: &str = "authenticate";
    pub const SETTINGS: &str = "GateSettings";

    // Whether a route's path falls under the prefix: the prefix itself or a
    // path beneath it, never one that merely begins with its letters.
    pub fn under(&self, path: &str) -> bool {
        path == self.prefix
            || path.strip_prefix(&self.prefix).is_some_and(|rest| rest.starts_with('/'))
    }

    // The marker the laid gate's body holds until the turn fills it.
    pub fn marker(&self) -> String {
        format!("{}: the gate under {}", Self::FN, self.prefix)
    }
}

fn path_token(word: &str) -> Option<String> {
    let path =
        word.trim_matches(['`', '(', ')', '"']).trim_end_matches(['.', ',', ':', ';', '!', '?']);
    let rest = path.strip_prefix('/')?;
    (!rest.is_empty()
        && rest.chars().all(|ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, '/' | '-' | '_' | '{' | '}' | '*' | '.')
        }))
    .then(|| path.to_owned())
}

// The first `"<word>"` after `lead` in the sentence, where the word is one
// a wire code is spelled as.
fn quoted_after(sentence: &str, lead: &str) -> Option<String> {
    let (_, after) = sentence.split_once(lead)?;
    let (_, opened) = after.split_once('"')?;
    let (word, _) = opened.split_once('"')?;
    (!word.is_empty()
        && word.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_')))
    .then(|| word.to_owned())
}

fn is_rule(paragraph: &str) -> bool {
    let mut spelled = BTreeSet::new();
    spell(paragraph, &mut spelled);
    if GATE_WORDS.iter().any(|word| spelled.contains(*word)) {
        return true;
    }
    (spelled.contains("error") || spelled.contains("errors"))
        && STATUSES.iter().filter(|status| spelled.contains(**status)).count() >= 2
}
