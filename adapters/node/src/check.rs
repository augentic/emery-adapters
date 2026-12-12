//! Holds the lent tree to the change list before a report or verdict is accepted.

use std::fs;
use std::path::Path;

use emery_sdk::target::{Assignment, Item, Operation};
use emery_sdk::workspace::{self, Entry};
use emery_sdk::{Error, Route, Trigger, server_error};

const SOURCES: &str = "src";
const TESTS: &str = "test";
// The files `npm test` runs. A title anywhere else under `test/` is no test.
const TEST_FILE: &str = ".test.ts";

// The tree's sources and test files, each read once as text.
pub struct Tree {
    sources: Vec<File>,
    tests: Vec<File>,
}

struct File {
    path: String,
    text: String,
}

impl Tree {
    // A file that is not UTF-8 text holds no route and no test title, so it
    // is passed over.
    pub fn read(root: &str) -> Result<Self, Error> {
        let listed = workspace::list(root, |entry| match entry {
            Entry::Dir(path) => {
                entry.name() != "node_modules" && (under(path, SOURCES) || under(path, TESTS))
            }
            Entry::File(path) => {
                under(path, SOURCES) || under(path, TESTS) && path.ends_with(TEST_FILE)
            }
        })?;

        let mut tree = Self {
            sources: Vec::new(),
            tests: Vec::new(),
        };
        for path in listed {
            let bytes = fs::read(Path::new(root).join(&path))
                .map_err(|err| server_error!("reading `{path}`: {err}"))?;
            let Ok(text) = String::from_utf8(bytes) else {
                continue;
            };
            let file = File { path, text };
            if under(&file.path, SOURCES) {
                tree.sources.push(file);
            } else {
                tree.tests.push(file);
            }
        }
        Ok(tree)
    }

    // One line per rule the tree breaks for the obligations `held` names: a
    // build holds the ids its report covers, a verification every one.
    pub fn findings(&self, assignment: &Assignment, held: impl Fn(&str) -> bool) -> Vec<String> {
        let mut findings = self.retired_routes(assignment, &held);
        findings.extend(self.untested(assignment, &held));
        findings
    }

    // A retired requirement's route still spelled in a source file, unless a
    // requirement of the proposal serves that path or one beneath it. Text
    // cannot tell a retired handler from the mount or base path of a kept
    // route, so the rule stands aside where both could be spelled. The rule
    // reads text, so a comment naming the path is refused as a handler is.
    fn retired_routes(&self, assignment: &Assignment, held: &impl Fn(&str) -> bool) -> Vec<String> {
        let mut findings = Vec::new();
        for operation in &assignment.operations {
            let Operation::Retire {
                old: Item::Requirement(old),
            } = operation
            else {
                continue;
            };
            let Some(Trigger::Http(route)) = &old.trigger else {
                continue;
            };
            let standing = assignment.requirements.iter().any(|requirement| {
                matches!(&requirement.trigger, Some(Trigger::Http(other)) if under(&other.path, &route.path))
            });
            if !held(&old.id) || standing || route.path == "/" {
                continue;
            }

            let spellings = spellings(route);
            for file in &self.sources {
                for (index, line) in file.text.lines().enumerate() {
                    if spellings.iter().any(|spelling| names_path(line, spelling)) {
                        findings.push(format!(
                            "{}:{}: `{}` is retired, but this line still spells its route `{} {}`",
                            file.path,
                            index + 1,
                            old.id,
                            route.method,
                            route.path
                        ));
                    }
                }
            }
        }
        findings
    }

    // A scenario of an added, changed, or kept requirement with no test
    // titled by its id and number in a file `npm test` runs.
    fn untested(&self, assignment: &Assignment, held: &impl Fn(&str) -> bool) -> Vec<String> {
        let standing = assignment
            .operations
            .iter()
            .filter(|operation| !matches!(operation, Operation::Retire { .. }))
            .map(Operation::id)
            .chain(assignment.keep.iter().map(String::as_str));

        let mut findings = Vec::new();
        for id in standing.filter(|id| held(id)) {
            let Some(requirement) = assignment.requirement(id) else {
                continue;
            };
            for number in 1..=requirement.scenarios.len() {
                let title = format!("{id} scenario {number}:");
                if !self.tests.iter().any(|file| titles(&file.text, &title)) {
                    findings.push(format!(
                        "{TESTS}/: `{id}` scenario {number} has no test titled `{title} <what it shows>`"
                    ));
                }
            }
        }
        findings
    }
}

fn under(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

// The path as the template spells it and as Express spells its parameters,
// `/orders/{id}` and `/orders/:id`.
fn spellings(route: &Route) -> Vec<String> {
    let express: Vec<String> = route
        .path
        .split('/')
        .map(|segment| {
            segment
                .strip_prefix('{')
                .and_then(|name| name.strip_suffix('}'))
                .map_or_else(|| segment.to_owned(), |name| format!(":{name}"))
        })
        .collect();
    let express = express.join("/");
    if express == route.path { vec![express] } else { vec![route.path.clone(), express] }
}

// Whether `line` names `path` whole: not as the tail of a longer path, and
// not as the head of a deeper one.
fn names_path(line: &str, path: &str) -> bool {
    line.match_indices(path).any(|(at, _)| {
        let before = line[..at].chars().next_back();
        let after = line[at + path.len()..].chars().next();
        !before.is_some_and(continues_path)
            && !after.is_some_and(|ch| ch == '/' || continues_path(ch))
    })
}

const fn continues_path(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':' | '{')
}

// Whether `text` holds `title` opening a string literal, as a test's name
// does: a comment naming the scenario, or a longer id ending in it, is none.
fn titles(text: &str, title: &str) -> bool {
    text.match_indices(title).any(|(at, _)| {
        text[..at].chars().next_back().is_some_and(|ch| matches!(ch, '"' | '\'' | '`'))
    })
}
