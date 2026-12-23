//! Correlates engine commits and repair requests with SDK build dispatches.

#[derive(Default)]
pub struct Attempts {
    pub proposal: Option<String>,
    pub base: Option<String>,
    dispatched: bool,
    pub commits: Vec<Commit>,
    pub repair: Option<Repair>,
    pub errors: Vec<String>,
}

pub struct Commit {
    pub id: String,
    pub verifying: bool,
    pub unmet: Option<usize>,
}

// The engine's one repair: the failed candidate, the checks its verdict
// failed as the engine logged them, and how many failures the repair's
// build was handed, as the SDK logged them.
pub struct Repair {
    pub candidate: String,
    pub unmet: String,
    pub handed: Option<usize>,
}

const STARTED: &str = " emery_engine::build: building ";
const COMMITTED: &str = " emery_engine::build: committed ";
const REPAIRING: &str =
    " emery_engine::build: the verdict did not pass; building once more from the base";
const SDK_BUILDING: &str = " emery_sdk::target: building ";
const VERIFYING: &str = " emery_sdk::target::verify: verifying ";
const VERIFIED: &str = " emery_sdk::target::verify: verified ";

impl Attempts {
    pub fn read(stderr: &str) -> Self {
        let lines: Vec<&str> = stderr.lines().collect();
        let mut attempts = Self::default();
        for (index, line) in lines.iter().enumerate() {
            if let Some((_, rest)) = line.split_once(STARTED) {
                if attempts.proposal.is_some() {
                    attempts.errors.push("the engine started more than one build".into());
                }
                attempts.proposal = field(rest, "proposal").map(str::to_owned);
                attempts.base = field(rest, "base").map(str::to_owned);
                if attempts.proposal.is_none() || attempts.base.is_none() {
                    attempts.errors.push("the engine did not log both proposal and base".into());
                }
            } else if let Some((_, rest)) = line.split_once(COMMITTED) {
                if attempts.count() != Some(attempts.commits.len() + 1) {
                    attempts.errors.push("commit without a matching build dispatch".into());
                }
                if let Some(commit) = field(rest, "candidate") {
                    if attempts.commits.iter().any(|seen| seen.id == commit) {
                        attempts.errors.push("the repair reused the first commit".into());
                    }
                    attempts.commits.push(Commit {
                        id: commit.to_owned(),
                        verifying: false,
                        unmet: None,
                    });
                } else {
                    attempts.errors.push("commit without a candidate id".into());
                }
            } else if let Some((_, rest)) = line.split_once(VERIFYING) {
                if let Some(commit) = attempts.commits.last_mut()
                    && commit.unmet.is_none()
                    && field(rest, "proposal") == attempts.proposal.as_deref()
                {
                    commit.verifying = true;
                } else {
                    attempts
                        .errors
                        .push("verification without a matching proposal and commit".into());
                }
            } else if let Some((_, rest)) = line.split_once(VERIFIED) {
                if let Some(commit) = attempts.commits.last_mut()
                    && commit.verifying
                    && commit.unmet.is_none()
                    && let Some(count) = field(rest, "unmet").and_then(|n| n.parse().ok())
                {
                    commit.unmet = Some(count);
                } else {
                    attempts.errors.push("unmatched or unreadable verification verdict".into());
                }
            } else if let Some((_, rest)) = line.split_once(REPAIRING) {
                if attempts.repair.is_some() {
                    attempts.errors.push("the engine requested more than one repair".into());
                    continue;
                }
                let candidate = field(rest, "candidate").unwrap_or_default().to_owned();
                if !matches!(attempts.commits.as_slice(), [first] if first.id == candidate && first.unmet.is_some_and(|n| n > 0))
                {
                    attempts.errors.push(
                        "the repair does not follow the first candidate's failed verdict".into(),
                    );
                }

                // the last field runs to the next logged line, newlines and all
                let mut unmet =
                    rest.split_once(" unmet=").map_or("", |(_, unmet)| unmet).to_owned();
                if unmet.trim().starts_with("- `") {
                    for more in lines[index + 1..].iter().take_while(|more| !logged(more)) {
                        unmet.push('\n');
                        unmet.push_str(more);
                    }
                } else {
                    attempts.errors.push("the repair log names no failed checks".into());
                }
                attempts.repair = Some(Repair {
                    candidate,
                    unmet,
                    handed: None,
                });
            } else if let Some((_, rest)) = line.split_once(SDK_BUILDING) {
                attempts.dispatch(rest);
            }
        }
        attempts
    }

    // The engine retries upstream errors inside one attempt. A second SDK
    // dispatch alone is not a repair.
    fn dispatch(&mut self, line: &str) {
        if self.proposal.is_none() || field(line, "proposal") != self.proposal.as_deref() {
            self.errors.push("SDK build does not match the engine proposal".into());
        }
        let handed = field(line, "failures").and_then(|n| n.parse::<usize>().ok());
        if let Some(repair) = &mut self.repair {
            if !matches!(self.commits.as_slice(), [first] if first.unmet == handed && handed.is_some_and(|n| n > 0))
            {
                self.errors.push(
                    "repair dispatch does not match the failed candidate and its checks".into(),
                );
            }
            repair.handed = handed;
        } else {
            if !self.commits.is_empty() || handed != Some(0) {
                self.errors.push("unexpected initial build dispatch".into());
            }
            self.dispatched = true;
        }
    }

    pub fn count(&self) -> Option<usize> {
        self.dispatched
            .then(|| 1 + usize::from(self.repair.as_ref().is_some_and(|r| r.handed.is_some())))
    }

    pub const fn idle(&self) -> bool {
        self.proposal.is_none()
            && !self.dispatched
            && self.commits.is_empty()
            && self.repair.is_none()
    }
}

// The value of `key=` among a log line's fields, its quotes aside: the
// first field of `text`, or one after a space.
fn field<'t>(text: &'t str, key: &str) -> Option<&'t str> {
    let key = format!("{key}=");
    let rest = text.strip_prefix(&key).or_else(|| {
        let (_, rest) = text.split_once(&format!(" {key}"))?;
        Some(rest)
    })?;
    let value = rest.split_whitespace().next()?;
    Some(value.trim_matches('"'))
}

// Whether a line opens a log record, `2026-12-14T03:45:35.579604Z  INFO …`,
// or the failure envelope, rather than continuing the record before it.
fn logged(line: &str) -> bool {
    let bytes = line.as_bytes();
    line == "{"
        || (bytes.len() > 10
            && bytes[..4].iter().all(u8::is_ascii_digit)
            && bytes[4] == b'-'
            && bytes[10] == b'T')
}
