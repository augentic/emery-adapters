//! Parsing and Markdown formatting of reference oracle harness output.

use std::fmt::{self, Display, Formatter};

use super::spelled;
use crate::fidelity::HostCheck;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OracleKind {
    #[default]
    Fixtures,
    Scenarios,
}

#[derive(Debug, PartialEq, Eq)]
pub struct GroupSummary {
    pub name: String,
    pub passed: usize,
    pub total: usize,
}

impl GroupSummary {
    pub fn new(name: impl Into<String>, passed: usize, total: usize) -> Self {
        Self {
            name: name.into(),
            passed,
            total,
        }
    }
}

impl Display for GroupSummary {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{} {}", self.passed, self.total, self.name)
    }
}

#[derive(Default)]
pub struct Oracle {
    pub outcomes: Vec<Outcome>,
    pub kind: OracleKind,
    pub inbound: Option<String>,
    pub outbound: Vec<String>,
    pub shared: Vec<String>,
    pub note: Option<String>,
}

impl Oracle {
    pub fn not_run(why: String) -> Self {
        Self {
            note: Some(why),
            ..Self::default()
        }
    }

    pub fn read(check: &HostCheck, fixtures: usize) -> Self {
        let mut oracle = Self::parse(&check.output);
        if oracle.outcomes.is_empty() && oracle.note.is_none() {
            let exit =
                check.exit.map_or_else(|| "killed".to_owned(), |code| format!("exit {code}"));
            let tail = check.note.lines().last().unwrap_or("").trim();
            oracle.note = Some(format!("the harness answered nothing ({exit}): {tail}"));
        } else if oracle.outcomes.len() < fixtures && oracle.note.is_none() {
            oracle.note = Some(format!(
                "the harness answered {} of {fixtures} fixtures",
                oracle.outcomes.len()
            ));
        }
        oracle
    }

    // Parses the `oracle*` protocol lines printed by the staged harness.
    pub fn parse(output: &str) -> Self {
        let mut oracle = Self::default();
        for line in output.lines().map(str::trim) {
            if let Some(rest) = marked(line, "oracle-kind ") {
                if rest == "scenarios" {
                    oracle.kind = OracleKind::Scenarios;
                }
            } else if let Some(rest) = marked(line, "oracle-inbound ") {
                oracle.inbound = Some(rest.to_owned());
            } else if let Some(rest) = marked(line, "oracle-outbound ") {
                oracle.outbound = comma_separated(rest);
            } else if let Some(rest) = marked(line, "oracle-shared ") {
                oracle.shared = comma_separated(rest);
            } else if let Some(rest) = marked(line, "oracle-none ") {
                oracle.note = Some(rest.to_owned());
            } else if let Some(rest) = marked(line, "oracle ") {
                let Some((fixture, rest)) = rest.split_once(" | ") else {
                    continue;
                };
                let Some((expected, verdict)) = rest.split_once(" | ") else {
                    continue;
                };
                let reasons = verdict
                    .strip_prefix("fail: ")
                    .map_or_default(|reasons| reasons.split("; ").map(str::to_owned).collect());
                oracle.outcomes.push(Outcome {
                    fixture: fixture.to_owned(),
                    expected: expected.to_owned(),
                    reasons,
                });
            }
        }
        oracle
    }

    pub fn passed(&self) -> usize {
        self.outcomes.iter().filter(|outcome| outcome.passed()).count()
    }

    pub fn groups(&self) -> Vec<GroupSummary> {
        let mut groups: Vec<GroupSummary> = Vec::new();
        for outcome in &self.outcomes {
            let name = outcome.fixture.split('/').next().unwrap_or("");
            if let Some(group) = groups.iter_mut().find(|group| group.name == name) {
                group.passed += usize::from(outcome.passed());
                group.total += 1;
            } else {
                groups.push(GroupSummary::new(name, usize::from(outcome.passed()), 1));
            }
        }
        groups
    }

    pub fn cell(&self) -> String {
        if self.outcomes.is_empty() {
            return "not run".to_owned();
        }
        format!("{}/{}", self.passed(), self.outcomes.len())
    }
}

impl Display for Oracle {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        writeln!(f, "\n### Oracle\n")?;
        if self.outcomes.is_empty() {
            return writeln!(
                f,
                "- not run: {}",
                self.note.as_deref().unwrap_or("the reference records no fixtures")
            );
        }
        let groups: Vec<String> = self.groups().iter().map(ToString::to_string).collect();
        let scenarios = self.kind == OracleKind::Scenarios;
        if scenarios {
            writeln!(
                f,
                "- {}/{} scenarios pass: {}.",
                self.passed(),
                self.outcomes.len(),
                groups.join(", ")
            )?;
        } else {
            let inbound = self.inbound.as_deref().unwrap_or("none");
            let outbound = if self.outbound.is_empty() {
                "nothing".to_owned()
            } else {
                spelled(&self.outbound)
            };
            writeln!(
                f,
                "- {}/{} fixtures pass: {}; consumed under `{inbound}`, published to {outbound}.",
                self.passed(),
                self.outcomes.len(),
                groups.join(", ")
            )?;
        }
        if let Some(note) = &self.note {
            writeln!(f, "- {note}")?;
        }
        if !self.shared.is_empty() {
            writeln!(
                f,
                "- {} answered from another fixture's recording where the fixture driven \
                 recorded no such read: a table read cache-aside on a miss.",
                spelled(&self.shared)
            )?;
        }
        if scenarios {
            writeln!(f, "\n| scenario | steps | outcome |\n| --- | --- | --- |")?;
        } else {
            writeln!(f, "\n| fixture | recorded | outcome |\n| --- | --- | --- |")?;
        }
        for outcome in &self.outcomes {
            let verdict = if outcome.passed() {
                "pass".to_owned()
            } else {
                format!("fail: {}", outcome.reasons.join("; "))
            };
            writeln!(f, "| `{}` | {} | {verdict} |", outcome.fixture, outcome.expected)?;
        }
        Ok(())
    }
}

fn comma_separated(text: &str) -> Vec<String> {
    text.split(", ").filter(|item| !item.is_empty()).map(str::to_owned).collect()
}

// Matches `marker` either at the start of `line` or after libtest's `test <name> ... ` prefix.
fn marked<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    line.strip_prefix(marker)
        .or_else(|| line.split_once("... ").and_then(|(_, rest)| rest.strip_prefix(marker)))
}

pub struct Outcome {
    fixture: String,
    pub expected: String,
    pub reasons: Vec<String>,
}

impl Outcome {
    const fn passed(&self) -> bool {
        self.reasons.is_empty()
    }
}
