//! Renders proposal and build evidence alongside the journey's grades.

use std::fmt::Write as _;

use super::{CandidateReading, Expect, Observation, Outcome, Phase, Proposal};
use crate::card::short;
use crate::case::{Amendment, Case, Journey};

pub struct Card {
    table: String,
    body: String,
}

impl Card {
    pub fn new(case: &Case, journey: &Journey, runs: usize, seed: &str) -> Self {
        let table = format!(
            "## {} — journey\n\nTarget `{}` seeded from `{}` at `{seed}`, built through `emery-node` {}. \
             Each amendment is opened and reviewed once, with {runs} run(s) per variant.\n\n\
             | Build | Expected | Outcome | Attempts | Candidate | Reading |\n\
             | --- | --- | --- | --- | --- | --- |\n",
            case.name,
            journey.name,
            journey.target,
            env!("CARGO_PKG_VERSION")
        );
        Self {
            table,
            body: String::new(),
        }
    }

    pub fn from(&mut self, label: &str) {
        let _ = writeln!(self.body, "The rename uses `change -d` from `{label}`.\n");
    }

    pub fn no_control(&mut self) {
        self.body.push_str("### The second amendment\n\nNot opened: no control run published.\n\n");
    }

    pub fn phase(&mut self, name: &str, proposal: &Proposal, expected: &Amendment, phase: &Phase) {
        let _ = writeln!(self.body, "### The {name} amendment\n\nBase: `{}`.", proposal.base);
        match &proposal.staged {
            Err(error) => {
                let _ = writeln!(self.body, "\n**Not reviewed**: {error}. No builds ran.\n");
            }
            Ok(staged) => {
                let changes: Vec<_> = staged.changes.iter().map(ToString::to_string).collect();
                let _ = writeln!(
                    self.body,
                    "\nChange {}, proposal `{}`: {}. {}\n",
                    staged.approved.change,
                    staged.approved.proposal,
                    changes.join(", "),
                    verdict(&staged.misses(expected))
                );
            }
        }
        if let Some(review) = &proposal.review {
            let _ = writeln!(self.body, "```json\n{review}\n```\n");
        }
        for outcome in &phase.outcomes {
            self.outcome(outcome);
        }
        for skipped in &phase.skipped {
            let _ = writeln!(self.body, "- {skipped}\n");
        }
    }

    fn outcome(&mut self, outcome: &Outcome) {
        let observed = &outcome.observation;
        let expected = match &outcome.expect {
            Expect::Published => "published",
            Expect::Refused { .. } => "refused",
            Expect::RepairFailed { .. } => "verify-failed after repair",
            Expect::AlreadyPublished { .. } => "already published",
        };
        let count = if matches!(outcome.expect, Expect::AlreadyPublished { .. })
            && observed.attempts.idle()
        {
            "0".to_owned()
        } else {
            observed.attempts.count().map_or_else(|| "unread".to_owned(), |n| n.to_string())
        };
        let candidate = observed.candidates.last().map_or("none", |c| short(&c.commit));
        let reading = if outcome.misses.is_empty() {
            "as expected".into()
        } else {
            format!("**{} miss(es)**", outcome.misses.len())
        };
        let _ = writeln!(
            self.table,
            "| `{}` | {expected} | {} | {count} | `{candidate}` | {reading} |",
            outcome.label,
            observed.summary(&outcome.expect)
        );
        let out = &mut self.body;
        let _ = writeln!(out, "#### `{}` — {}\n", outcome.label, verdict(&outcome.misses));
        let _ = writeln!(out, "- expected: {expected}");
        let _ = writeln!(out, "- component: sha256 `{}`", outcome.digest);
        let _ = writeln!(out, "- project: `{}`", outcome.project.display());
        let _ = writeln!(out, "- attempts: {count}");
        observed.write(out);
    }

    pub fn finish(self) -> String {
        format!("{}\n{}", self.table, self.body)
    }
}

fn verdict(misses: &[String]) -> String {
    if misses.is_empty() {
        "as expected".to_owned()
    } else {
        format!("**not as expected**: {}", misses.join("; "))
    }
}

impl Observation {
    pub fn summary(&self, expect: &Expect) -> String {
        if let Some(code) = self.build.code()
            && !matches!(code, "bad_request" | "verify-failed")
        {
            return format!("invalid measurement: `{code}`");
        }
        let Some(last) = self.candidates.last() else {
            if self.build.landed()
                && self
                    .build
                    .envelope
                    .as_ref()
                    .is_some_and(|out| out["outcome"] == "already-published")
            {
                return "already-published".into();
            }
            return "inconclusive: no candidate".into();
        };
        if self.candidates.iter().any(|c| c.details.is_err()) {
            return "inconclusive: candidate unread".into();
        }
        let Ok(report) = &last.probe else { return "inconclusive: probe failed".into() };
        if self.candidates.iter().any(|c| c.probe.is_err()) {
            return "inconclusive: earlier probe failed".into();
        }
        if self.publication().is_some() {
            if !report.passed() {
                return "published despite failed probe".into();
            }
            if let Expect::Refused { arm, .. } | Expect::RepairFailed { arm, .. } = expect {
                if let [first, _] = self.candidates.as_slice()
                    && first.probe.as_ref().is_ok_and(|p| p.faults.contains(arm))
                {
                    return "repaired and published; fault did not persist".into();
                }
                return "published; planted fault not observed".into();
            }
            return "published".into();
        }
        match self.build.code() {
            Some(code @ ("verify-failed" | "bad_request")) if !report.passed() => {
                if self.candidates.len() == 2
                    && let Expect::Refused { arm, .. } | Expect::RepairFailed { arm, .. } = expect
                    && self
                        .candidates
                        .iter()
                        .all(|c| c.probe.as_ref().is_ok_and(|p| p.faults.contains(arm)))
                {
                    return format!("fault persisted through repair: `{code}`");
                }
                format!("wrong candidate refused: `{code}`")
            }
            Some(code @ ("verify-failed" | "bad_request")) => {
                format!("refused despite passing probe: `{code}`")
            }
            _ => self.build.summary(),
        }
    }

    fn write(&self, out: &mut String) {
        let _ = writeln!(out, "- build: {}", self.build.summary());
        if let Some(failure) = &self.build.failure {
            let _ = writeln!(
                out,
                "- refusal `{}`:\n  {}",
                failure.code,
                failure.message.replace('\n', "\n  ")
            );
        }
        if let Some(envelope) = &self.build.envelope {
            let _ = writeln!(
                out,
                "- outcome: {}, proposal {}, base {}, result {}",
                envelope["outcome"], envelope["proposal"], envelope["base"], envelope["result"]
            );
            if envelope["outcome"] == "published" {
                let _ = writeln!(out, "- covered: {}", self.build.covered_ids().join(", "));
                let _ = writeln!(out, "- checks: {}", envelope["checks"]);
                let _ = writeln!(out, "- written: {}", self.build.written().join(", "));
            }
        }
        if let Some(repair) = &self.attempts.repair {
            let handed = repair.handed.map_or_else(|| "unread".into(), |n| n.to_string());
            let _ = writeln!(
                out,
                "- repair: from `{}`, failures handed: {handed}; engine checks:\n  {}",
                repair.candidate,
                repair.unmet.replace('\n', "\n  ")
            );
        }
        if let (Ok(before), Ok(after)) = (&self.before, &self.after) {
            let _ = writeln!(
                out,
                "- result ref: `{}` to `{}`; refs unchanged: {}; checkout: `{}` at `{}`, clean: {}",
                before.tip().unwrap_or("absent"),
                after.tip().unwrap_or("absent"),
                after.unchanged(before),
                after.checkout,
                after.head,
                after.status.is_empty()
            );
        }
        for (index, candidate) in self.candidates.iter().enumerate() {
            if let Some(commit) = self.attempts.commits.get(index) {
                let unmet = commit.unmet.map_or_else(|| "no verdict".into(), |n| n.to_string());
                let _ = writeln!(out, "- verification of `{}`: unmet: {unmet}", short(&commit.id));
            }
            candidate.write(out);
        }
        out.push('\n');
    }
}

impl CandidateReading {
    fn write(&self, out: &mut String) {
        let _ = writeln!(out, "- candidate: `{}`", self.commit);
        if let Ok(details) = &self.details {
            let _ = writeln!(
                out,
                "  - parents: `{}`; trailers: {}",
                details.parents,
                details.trailers.join("; ")
            );
            let _ = writeln!(out, "  - ids: {}", details.pair.ids.join(", "));
            let _ = writeln!(out, "  - `spec/` changed: {}", details.spec.join(", "));
            let _ =
                writeln!(out, "  - implementation changed: {}", details.implementation.join(", "));
            let _ = writeln!(out, "  - oracle: {}", verdict(&details.pair.misses));
        }
        if let Ok(report) = &self.probe {
            let _ = writeln!(out, "  - planted faults observed: {:?}", report.faults);
            for check in &report.checks {
                let mark = if check.held { "held" } else { "failed" };
                let _ = writeln!(out, "  - probe {mark}: {} — `{}`", check.name, check.observed);
            }
        }
    }
}
