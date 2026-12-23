//! Holds the lent tree to the change list before a report or verdict is accepted.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use emery_sdk::target::{Assignment, Operation};
use emery_sdk::workspace::{self, Entry};
use emery_sdk::{Error, server_error};

const TESTS: &str = "test";
// Where the screens live, and the files a screen is written in.
const SOURCES: &str = "src";
const SOURCE_FILES: [&str; 2] = [".tsx", ".ts"];
// The seeded shell, which holds none of the app's words.
const SHELL: &str = "src/shell";
// The files `npm test` runs. A title anywhere else under `test/` is no test.
const TEST_FILES: [&str; 2] = [".test.tsx", ".test.ts"];

// What a person starts the app through: each file, and the text it must
// hold for `npm run dev` to open every screen.
const ENTRY: [(&str, &str); 4] = [
    ("package.json", "\"dev\": \"vite\""),
    ("index.html", "src=\"/src/main.tsx\""),
    ("src/main.tsx", "createRoot("),
    ("README.md", "npm run dev"),
];

// The tree's test files, each read once as text, its sources as one text
// in the shape `shown` compares, and what its entry lacks.
pub struct Tree {
    tests: Vec<String>,
    sources: String,
    entry: Vec<String>,
}

impl Tree {
    // A file that is not UTF-8 text holds no test title, so it is passed
    // over.
    pub fn read(root: &str) -> Result<Self, Error> {
        let listed = workspace::list(root, |entry| match entry {
            Entry::Dir(path) => entry.name() != "node_modules" && under(path, TESTS),
            Entry::File(path) => {
                under(path, TESTS) && TEST_FILES.iter().any(|suffix| path.ends_with(suffix))
            }
        })?;

        let tests = texts(root, listed)?;

        let listed = workspace::list(root, |entry| match entry {
            Entry::Dir(path) => {
                entry.name() != "node_modules" && under(path, SOURCES) && !under(path, SHELL)
            }
            Entry::File(path) => {
                under(path, SOURCES) && SOURCE_FILES.iter().any(|suffix| path.ends_with(suffix))
            }
        })?;
        let sources = texts(root, listed)?.iter().map(|text| plain(text)).collect::<Vec<_>>();
        let sources = sources.join("\n");

        let mut entry = Vec::new();
        for (path, holds) in ENTRY {
            let text =
                fs::read(Path::new(root).join(path)).ok().and_then(|b| String::from_utf8(b).ok());
            match text {
                None => {
                    entry.push(format!("{path}: missing; the app cannot be started without it"));
                }
                Some(text) if !text.contains(holds) => entry.push(format!(
                    "{path}: does not hold `{holds}`, so `npm run dev` does not start the app as \
                     the layout spells it"
                )),
                Some(_) => {}
            }
        }
        Ok(Self {
            tests,
            sources,
            entry,
        })
    }

    // One line per missing piece of the entry, then, for each scenario of an
    // added, changed, or kept requirement, one if no test titled by its id
    // and the scenario's is in a file `npm test` runs, and one per text the
    // scenario quotes that no file under `src/` holds, for the obligations
    // `held` names: a build holds the ids its report covers, a verification
    // every one.
    pub fn findings(&self, assignment: &Assignment, held: impl Fn(&str) -> bool) -> Vec<String> {
        let standing = assignment
            .operations
            .iter()
            .filter(|operation| !matches!(operation, Operation::Retire { .. }))
            .map(Operation::id)
            .chain(assignment.keep.iter().map(String::as_str));

        let mut findings = self.entry.clone();
        for id in standing.filter(|id| held(id)) {
            let Some(requirement) = assignment.requirement(id) else {
                continue;
            };
            for scenario in &requirement.scenarios {
                let title = format!("{id} {}:", scenario.id);
                if !self.tests.iter().any(|text| titles(text, &title)) {
                    findings.push(format!(
                        "{TESTS}/: `{id}` scenario `{}` has no test titled `{title} <what it \
                         shows>`",
                        scenario.id
                    ));
                }
                let steps = scenario.given.iter().chain([&scenario.when]).chain(&scenario.then);
                let quoted: BTreeSet<&str> = steps.flat_map(|step| quotes(step)).collect();
                for text in quoted {
                    if !spells(&self.sources, &plain(text)) {
                        findings.push(format!(
                            "{SOURCES}/: `{id}` scenario `{}` shows \"{text}\", which no screen \
                             under `{SOURCES}/` shows; render every control, heading, text, and \
                             navigation a scenario names, even one no step acts on",
                            scenario.id
                        ));
                    }
                }
            }
        }
        findings
    }
}

// Each listed file read as text; a file that is not UTF-8 holds none.
fn texts(root: &str, listed: Vec<String>) -> Result<Vec<String>, Error> {
    let mut texts = Vec::new();
    for path in listed {
        let bytes = fs::read(Path::new(root).join(&path))
            .map_err(|err| server_error!("reading `{path}`: {err}"))?;
        if let Ok(text) = String::from_utf8(bytes) {
            texts.push(text);
        }
    }
    Ok(texts)
}

// The texts a step quotes between double quotes, as a person sees them: an
// empty one, and one holding a value the recording masked (`{value}`), name
// nothing the screen spells.
fn quotes(step: &str) -> Vec<&str> {
    step.split(['"', '\u{201c}', '\u{201d}'])
        .skip(1)
        .step_by(2)
        .filter(|text| !text.trim().is_empty() && !text.contains('{'))
        .collect()
}

// A text as a source spells it, with the escapes a string literal or JSX
// text puts in it undone and each run of white space one space, so a text
// the source wraps over lines or escapes still matches the scenario's.
fn plain(text: &str) -> String {
    let unescaped = text
        .replace("\\'", "'")
        .replace("\\\"", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&amp;", "&");
    unescaped.split_whitespace().collect::<Vec<_>>().join(" ")
}

// Whether `sources` holds `text` as a whole: a word of it is not a part of
// a longer word, as `Search` is of `URLSearchParams`.
fn spells(sources: &str, text: &str) -> bool {
    let word = |ch: Option<char>| ch.is_some_and(char::is_alphanumeric);
    sources.match_indices(text).any(|(at, _)| {
        let before = sources[..at].chars().next_back();
        let after = sources[at + text.len()..].chars().next();
        let joins_before = word(before) && word(text.chars().next());
        let joins_after = word(after) && word(text.chars().next_back());
        !joins_before && !joins_after
    })
}

fn under(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

// Whether `text` holds `title` opening a string literal, as a test's name
// does: a comment naming the scenario, or a longer id ending in it, is none.
fn titles(text: &str, title: &str) -> bool {
    text.match_indices(title).any(|(at, _)| {
        text[..at].chars().next_back().is_some_and(|ch| matches!(ch, '"' | '\'' | '`'))
    })
}
