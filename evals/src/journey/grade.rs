//! Grades command, trace, Git and HTTP observations against an independent expectation.

use super::{CandidateReading, Expect, Observation, Round, Staged, named_candidate};
use crate::build::Candidate;
use crate::card::short;
use crate::case::Amendment;

impl Staged {
    pub fn misses(&self, expected: &Amendment) -> Vec<String> {
        let mut misses = Vec::new();
        for change in &expected.changes {
            if !self.changes.contains(change) {
                misses.push(format!("missing `{change}`"));
            }
        }
        for (index, change) in self.changes.iter().enumerate() {
            if self.changes[..index].iter().any(|other| other.id == change.id) {
                misses.push(format!("duplicate staged id `{}`", change.id));
            }
            if !expected.changes.contains(change) {
                misses.push(format!("unexpected `{change}`"));
            }
        }
        misses
    }
}

impl Observation {
    // A publication can be the base of the next phase even when the pair
    // missed its oracle. Never advance from a refusal or a no-work rerun.
    pub fn publication(&self) -> Option<&str> {
        let candidate = self.build.published()?;
        (self.build.landed()
            && self.build.failure.is_none()
            && self.after.as_ref().ok()?.tip() == Some(candidate))
        .then_some(candidate)
    }

    pub fn misses(&self, round: &Round<'_>, expect: &Expect) -> Vec<String> {
        let mut misses = self.attempts.errors.clone();
        self.repository_misses(round, expect, &mut misses);
        let written: Vec<_> =
            self.build.written().into_iter().filter(|path| path.starts_with("spec/")).collect();
        if !written.is_empty() {
            misses.push(format!("the build wrote {}", written.join(", ")));
        }
        match expect {
            Expect::Published => {
                self.attempt_misses(round, &mut misses);
                if let Some(result) = self.publication() {
                    self.success(round, "published", result, &mut misses);
                } else {
                    misses.push(
                        "no successful publication matching the candidate and result ref".into(),
                    );
                }
                if let Some(candidate) = self.candidates.last() {
                    candidate.published_misses(round, &mut misses);
                }
            }
            Expect::Refused { names, arm } | Expect::RepairFailed { names, arm } => {
                self.attempt_misses(round, &mut misses);
                self.refusal(names, expect, &round.staged.approved.proposal, &mut misses);
                for candidate in &self.candidates {
                    if let Ok(report) = &candidate.probe
                        && (!report.faults.contains(arm)
                            || report.checks.iter().all(|check| check.held))
                    {
                        misses.push(format!(
                            "probe did not find `{arm}` in `{}`",
                            short(&candidate.commit)
                        ));
                    }
                }
            }
            Expect::AlreadyPublished { result } => {
                self.success(round, "already-published", result, &mut misses);
                if !self.attempts.idle()
                    || !self.build.completions.is_empty()
                    || !self.candidates.is_empty()
                {
                    misses.push("the rerun dispatched work".into());
                }
            }
        }
        misses
    }

    fn success(&self, round: &Round<'_>, outcome: &str, result: &str, misses: &mut Vec<String>) {
        if !self.build.landed() || self.build.failure.is_some() {
            misses.push("the command did not exit successfully".into());
        }
        let Some(out) = &self.build.envelope else {
            misses.push("no successful build envelope".into());
            return;
        };
        let target = &round.walk.journey.name;
        for (key, expected) in [
            ("proposal", round.staged.approved.proposal.as_str()),
            ("base", &round.staged.base),
            ("target", target),
            ("branch", &format!("emery/{target}")),
            ("repository", "."),
            ("outcome", outcome),
            ("result", result),
        ] {
            if out[key] != expected {
                misses.push(format!("build `{key}` was {}, not `{expected}`", out[key]));
            }
        }
        let change = round.staged.approved.change;
        if out["change"] != change {
            misses.push(format!("build `change` was {}, not {change}", out["change"]));
        }
    }

    fn repository_misses(&self, round: &Round<'_>, expect: &Expect, misses: &mut Vec<String>) {
        for (when, state) in [("before", &self.before), ("after", &self.after)] {
            match state {
                Err(error) => misses.push(format!("reading Git {when} build: {error}")),
                Ok(repo)
                    if repo.checkout != "refs/heads/main"
                        || repo.head != round.seed
                        || !repo.status.is_empty() =>
                {
                    misses.push(format!("checkout not clean on main at the seed {when} build"));
                }
                Ok(_) => {}
            }
        }
        let (Ok(before), Ok(after)) = (&self.before, &self.after) else { return };
        let expected_tip = match expect {
            Expect::AlreadyPublished { result } => Some(result.as_str()),
            _ if round.seed == round.staged.base => None,
            _ => Some(round.staged.base.as_str()),
        };
        if before.tip() != expected_tip {
            misses.push(format!(
                "result ref before build: {:?}, expected {expected_tip:?}",
                before.tip()
            ));
        }
        if matches!(expect, Expect::Published) {
            if let Some(candidate) = self.publication()
                && !after.published_once(before, candidate)
            {
                misses.push(
                    "expected exactly one update of the result ref and no other ref change".into(),
                );
            }
        } else if !after.unchanged(before) {
            misses.push("a ref moved".into());
        }
    }

    fn attempt_misses(&self, round: &Round<'_>, misses: &mut Vec<String>) {
        let attempts = &self.attempts;
        if attempts.proposal.as_ref() != Some(&round.staged.approved.proposal)
            || attempts.base.as_ref() != Some(&round.staged.base)
        {
            misses.push("build trace does not match the reviewed proposal and base".into());
        }
        if attempts.count().is_none() || attempts.count() != Some(attempts.commits.len()) {
            misses.push("build dispatches and commits are missing or inconsistent".into());
        }
        if self.candidates.is_empty()
            || !self.candidates.iter().map(|c| &c.commit).eq(attempts.commits.iter().map(|c| &c.id))
            || named_candidate(&self.build).as_ref() != attempts.commits.last().map(|c| &c.id)
        {
            misses.push("the build does not name the final committed candidate".into());
        }
        if let Some(last) = attempts.commits.last() {
            let judged = match self.build.code() {
                Some("bad_request") => last.verifying && last.unmet.is_none(),
                Some("verify-failed") => last.unmet.is_some_and(|n| n > 0),
                None => last.unmet == Some(0),
                Some(_) => false,
            };
            if !judged {
                misses.push("final verification trace does not support the build outcome".into());
            }
        }
        let repaired = self.build.failure.as_ref().and_then(|f| Candidate::repaired(&f.message));
        if let Some(repair) = &attempts.repair {
            if repair.handed.is_none_or(|n| n == 0) || attempts.commits.len() != 2 {
                misses.push(
                    "repair announced without a dispatch with failures and a second commit".into(),
                );
            }
            if self.build.failure.is_some() && repaired != Some(repair.candidate.as_str()) {
                misses
                    .push("the refusal does not name the candidate the repair started from".into());
            }
        } else if repaired.is_some() {
            misses.push("the refusal names a repair absent from the build log".into());
        }
        for (index, candidate) in self.candidates.iter().enumerate() {
            candidate.evidence(round, index, misses);
        }
    }

    fn refusal(&self, names: &[String], expect: &Expect, proposal: &str, misses: &mut Vec<String>) {
        let names_any = |text: &str| {
            let lower = text.to_lowercase();
            names.iter().any(|name| {
                let name = name.to_lowercase();
                if name.starts_with("req-") || name.starts_with("adr-") {
                    lower.split(|c: char| !c.is_alphanumeric() && c != '-').any(|word| word == name)
                } else {
                    lower.contains(&name)
                }
            })
        };
        let repair = matches!(expect, Expect::RepairFailed { .. });
        if repair {
            if self.attempts.count() != Some(2) {
                misses.push("the broken rename did not complete two attempts".into());
            }
            if self.attempts.repair.as_ref().is_none_or(|r| !names_any(&r.unmet)) {
                misses.push(format!("the first verdict names none of {}", names.join(", ")));
            }
        }
        if self.build.exit.is_none_or(|code| code == 0) || self.build.envelope.is_some() {
            misses.push("expected a failed command without a success envelope".into());
        }
        let Some(failure) = &self.build.failure else {
            misses.push("the build was not refused".into());
            return;
        };
        let relevant = match failure.code.as_str() {
            "verify-failed" => {
                if !failure.message.contains(&format!("verification of proposal `{proposal}`")) {
                    misses.push("the refusal does not name the reviewed proposal".into());
                }
                self.build.verify_failures().into_iter().any(names_any)
            }
            "bad_request" if !repair => {
                names_any(failure.message.split("\n\ncandidate `").next().unwrap_or_default())
            }
            code => {
                misses.push(format!("unexpected refusal code `{code}`"));
                return;
            }
        };
        if !relevant {
            misses.push(format!("the refusal names none of {}", names.join(", ")));
        }
    }
}

impl CandidateReading {
    fn evidence(&self, round: &Round<'_>, index: usize, misses: &mut Vec<String>) {
        let id = short(&self.commit);
        if let Err(error) = &self.probe {
            misses.push(format!("probe `{id}`: {error}"));
        }
        match &self.details {
            Err(error) => misses.push(format!("reading candidate `{id}`: {error}")),
            Ok(details) => {
                if details.parents != round.staged.base {
                    misses.push(format!(
                        "`{id}` parents `{}` not exactly `{}`",
                        details.parents, round.staged.base
                    ));
                }
                if !details
                    .trailers
                    .contains(&format!("Emery-Proposal: {}", round.staged.approved.proposal))
                {
                    misses.push(format!("`{id}` does not name the reviewed proposal"));
                }
                if details.trailers.iter().any(|t| t == "Emery-Attempt: 2") != (index == 1) {
                    misses.push(format!("unexpected or missing `Emery-Attempt: 2` on `{id}`"));
                }
            }
        }
    }

    fn published_misses(&self, round: &Round<'_>, misses: &mut Vec<String>) {
        if let Ok(details) = &self.details {
            let documents = round.oracle.documents();
            if details.spec != documents {
                misses.push(format!(
                    "`spec/` changes in {:?}, not exactly {documents:?}",
                    details.spec
                ));
            }
            for path in &details.implementation {
                if !round.walk.journey.implementation.contains(path) {
                    misses.push(format!("unexpected change to `{path}`"));
                }
            }
            misses.extend(details.pair.misses.iter().cloned());
        }
        if let Ok(report) = &self.probe {
            for check in &report.checks {
                if !check.held {
                    misses.push(format!("probe: {} did not hold", check.name));
                }
            }
            if !report.faults.is_empty() {
                misses.push(format!("observed faults: {}", report.faults.join(", ")));
            }
        }
    }
}
