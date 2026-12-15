//! Probes one committed candidate independently of the adapter's verdict.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::oracle::Oracle;
use crate::Settings;
use crate::build::Candidate;
use crate::case::Journey;
use crate::run::tail;
use crate::stage::export;

#[derive(Debug)]
pub struct Report {
    pub checks: Vec<Probed>,
    pub faults: Vec<String>,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.checks.iter().all(|check| check.held) && self.faults.is_empty()
    }
}

#[derive(Debug)]
pub struct Probed {
    pub name: String,
    pub held: bool,
    pub observed: String,
}

// The candidate exported beside the project as `<project>.<step>.candidate`,
// its packages installed, and the case's probe run over it for the count's
// `field`, each under `candidate_command`.
pub fn run(
    project: &Path, step: &str, settings: &Settings, journey: &Journey, commit: &str,
    oracle: &Oracle<'_>,
) -> Result<Report, String> {
    let candidate = Candidate {
        repository: project.to_path_buf(),
        commit: commit.to_owned(),
    };
    let tree = PathBuf::from(format!("{}.{step}.candidate", project.display()));
    export(&candidate, &tree).map_err(|error| format!("exporting the candidate: {error}"))?;
    let installed = candidate_command("npm", &tree)
        .args(["install", "--no-audit", "--no-fund"])
        .output()
        .map_err(|error| format!("npm install: {error}"))?;
    if !installed.status.success() {
        return Err(format!(
            "npm install: {}",
            tail(&String::from_utf8_lossy(&installed.stderr)).trim()
        ));
    }
    let output = candidate_command("node", &tree)
        .arg(settings.root.join(&journey.probe))
        .arg(&tree)
        .arg(&oracle.amendment.field)
        .args(oracle.previous)
        .output()
        .map_err(|error| format!("node: {error}"))?;
    probed(
        output.status.success(),
        &String::from_utf8_lossy(&output.stdout),
        &String::from_utf8_lossy(&output.stderr),
    )
}

// The checks a probe printed, read strictly: a probe that exited
// unsuccessfully, printed an `error`, no `checks` array or an empty one, or
// a check without a name and a boolean `held`, judged nothing.
pub fn probed(succeeded: bool, stdout: &str, stderr: &str) -> Result<Report, String> {
    if !succeeded {
        return Err(format!("the probe exited unsuccessfully: {}", tail(stderr).trim()));
    }
    let read: Value = serde_json::from_str(stdout)
        .map_err(|_unparsed| format!("the probe printed no JSON: {}", tail(stderr).trim()))?;
    if let Some(error) = read.get("error") {
        return Err(error.as_str().unwrap_or("the probe reported an error").to_owned());
    }
    let checks = read["checks"].as_array().ok_or("the probe printed no `checks` array")?;
    if checks.is_empty() {
        return Err("the probe judged no check".to_owned());
    }
    let checks = checks
        .iter()
        .map(|check| {
            let name = check["name"]
                .as_str()
                .filter(|name| !name.trim().is_empty())
                .ok_or("a check has no `name`")?;
            let held = check["held"]
                .as_bool()
                .ok_or_else(|| format!("check `{name}` has no boolean `held`"))?;
            Ok(Probed {
                name: name.to_owned(),
                held,
                observed: check["observed"].to_string(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let faults = read
        .get("faults")
        .map(|value| serde_json::from_value(value.clone()))
        .transpose()
        .map_err(|error| format!("probe faults: {error}"))?
        .unwrap_or_default();
    Ok(Report { checks, faults })
}

// The variables a candidate's `npm install` and probe keep. Both run code the
// model wrote, so the rest of the operator's environment, every backend's
// key among it, is cleared rather than stripped by name. This covers
// variables alone: the code still runs as the operator and can read files
// under `HOME`.
const CANDIDATE_ENV: &[&str] = &[
    "PATH",
    "HOME",
    "TMPDIR",
    "LANG",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "https_proxy",
    "http_proxy",
    "no_proxy",
    "NODE_EXTRA_CA_CERTS",
];

#[expect(clippy::disallowed_types, reason = "the eval runs the host's `npm` and `node`")]
fn candidate_command(program: &str, at: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command.current_dir(at).env_clear();
    for name in CANDIDATE_ENV {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
}
