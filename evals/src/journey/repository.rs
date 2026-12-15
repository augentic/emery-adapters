//! Reads publication history and each candidate without moving the checkout.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use super::{Round, oracle, probe};
use crate::stage::git;

#[derive(Debug, PartialEq, Eq)]
struct History {
    tip: String,
    log: Vec<String>,
}

pub struct Repository {
    refs: BTreeMap<String, History>,
    result: String,
    pub checkout: String,
    pub head: String,
    pub status: String,
}

impl Repository {
    pub fn read(project: &Path, target: &str) -> io::Result<Self> {
        let mut refs = BTreeMap::new();
        for line in git(project, &["for-each-ref", "--format=%(refname) %(objectname)"])?.lines() {
            let (name, tip) =
                line.split_once(' ').ok_or_else(|| io::Error::other("malformed Git ref"))?;
            let log = git(project, &["reflog", "show", "--format=%H", name])?
                .lines()
                .map(str::to_owned)
                .collect();
            refs.insert(
                name.to_owned(),
                History {
                    tip: tip.to_owned(),
                    log,
                },
            );
        }
        Ok(Self {
            refs,
            result: format!("refs/heads/emery/{target}"),
            checkout: git(project, &["symbolic-ref", "HEAD"])?,
            head: git(project, &["rev-parse", "HEAD"])?,
            status: git(project, &["status", "--porcelain"])?,
        })
    }

    pub fn tip(&self) -> Option<&str> {
        self.refs.get(&self.result).map(|history| history.tip.as_str())
    }

    pub fn unchanged(&self, before: &Self) -> bool {
        self.refs == before.refs
    }

    pub fn published_once(&self, before: &Self, commit: &str) -> bool {
        let others = |name: &&String| *name != &self.result;
        let Some(now) = self.refs.get(&self.result) else { return false };
        let previous = before.refs.get(&self.result);
        let history = previous.into_iter().flat_map(|old| &old.log);
        before.tip() != Some(commit)
            && now.tip == commit
            && now
                .log
                .iter()
                .map(String::as_str)
                .eq(std::iter::once(commit).chain(history.map(String::as_str)))
            && self
                .refs
                .iter()
                .filter(|(name, _)| others(name))
                .eq(before.refs.iter().filter(|(name, _)| others(name)))
    }
}

pub struct CandidateReading {
    pub commit: String,
    pub details: io::Result<Details>,
    pub probe: Result<probe::Report, String>,
}

pub struct Details {
    pub parents: String,
    pub trailers: Vec<String>,
    pub spec: Vec<String>,
    pub implementation: Vec<String>,
    pub pair: oracle::Reading,
}

impl CandidateReading {
    pub fn read(
        round: &Round<'_>, project: &Path, commit: &str,
        probe: impl FnOnce() -> Result<probe::Report, String>,
    ) -> Self {
        if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Self {
                commit: commit.to_owned(),
                details: Err(io::Error::other("invalid candidate id")),
                probe: Err("invalid candidate id".into()),
            };
        }
        Self {
            commit: commit.to_owned(),
            details: Details::read(round, project, commit),
            probe: probe(),
        }
    }
}

impl Details {
    fn read(round: &Round<'_>, project: &Path, commit: &str) -> io::Result<Self> {
        let base = &round.staged.base;
        let diff = git(project, &["diff", "--name-only", "--no-renames", base, commit])?;
        let (spec, implementation) =
            diff.lines().map(str::to_owned).partition(|path| path.starts_with("spec/"));
        Ok(Self {
            parents: git(project, &["show", "-s", "--format=%P", commit])?,
            trailers: git(project, &["show", "-s", "--format=%(trailers:only)", commit])?
                .lines()
                .map(str::to_owned)
                .collect(),
            spec,
            implementation,
            pair: round.oracle.read(project, base, commit)?,
        })
    }
}
