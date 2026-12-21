//! Holds the lent tree to the change list before a report or verdict is accepted.

use std::fs;
use std::path::Path;

use emery_sdk::target::{Assignment, Operation};
use emery_sdk::workspace::{self, Entry};
use emery_sdk::{Error, server_error};

const TESTS: &str = "test";
// The files `npm test` runs. A title anywhere else under `test/` is no test.
const TEST_FILE: &str = ".test.ts";

// The tree's test files, each read once as text.
pub struct Tree {
    tests: Vec<String>,
}

impl Tree {
    // A file that is not UTF-8 text holds no test title, so it is passed
    // over.
    pub fn read(root: &str) -> Result<Self, Error> {
        let listed = workspace::list(root, |entry| match entry {
            Entry::Dir(path) => entry.name() != "node_modules" && under(path, TESTS),
            Entry::File(path) => under(path, TESTS) && path.ends_with(TEST_FILE),
        })?;

        let mut tests = Vec::new();
        for path in listed {
            let bytes = fs::read(Path::new(root).join(&path))
                .map_err(|err| server_error!("reading `{path}`: {err}"))?;
            if let Ok(text) = String::from_utf8(bytes) {
                tests.push(text);
            }
        }
        Ok(Self { tests })
    }

    // One line per scenario of an added, changed, or kept requirement with
    // no test titled by its id and the scenario's in a file `npm test` runs,
    // for the obligations `held` names: a build holds the ids its report
    // covers, a verification every one.
    pub fn findings(&self, assignment: &Assignment, held: impl Fn(&str) -> bool) -> Vec<String> {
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
            for scenario in &requirement.scenarios {
                let title = format!("{id} {}:", scenario.id);
                if !self.tests.iter().any(|text| titles(text, &title)) {
                    findings.push(format!(
                        "{TESTS}/: `{id}` scenario `{}` has no test titled `{title} <what it \
                         shows>`",
                        scenario.id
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

// Whether `text` holds `title` opening a string literal, as a test's name
// does: a comment naming the scenario, or a longer id ending in it, is none.
fn titles(text: &str, title: &str) -> bool {
    text.match_indices(title).any(|(at, _)| {
        text[..at].chars().next_back().is_some_and(|ch| matches!(ch, '"' | '\'' | '`'))
    })
}
