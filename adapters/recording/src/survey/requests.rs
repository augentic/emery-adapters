//! States a `contract` for each request the claimed operations own: its
//! method and path, the keys of its query, the fields of the body it sent,
//! every status it answered, and the fields of the body received with each,
//! applying to the requirements of the operations that own it. A body sent
//! is spelled by field names and types alone, as the recorder keeps it, so
//! no value the user typed reaches a contract.
//!
//! A criterion states the behaviour alone, so the exact request is the
//! contract's. An operation's steps are those its `requirement`, or a
//! `criterion` under it, cites. A later step of the same pass that sent a
//! request of its own joins the operations cited before it, up to the next
//! step a claim cites, unless a cited step sent every route it sent. An
//! operation whose steps changed something owns the changes they sent, and
//! any other the reads. A request no operation owns states no contract, and
//! neither does an inline recording, whose claims cite nothing. A
//! `contract` the model answers gives way to these.

use std::fmt::Write as _;

use emery_sdk::serde_json::json;
use emery_sdk::survey::Lines;
use emery_sdk::{Claim, ClaimKind, Evidence, beneath, kebab, push_unique};

use super::claims;
use super::recording::{Call, Field, Sent};

// A file a claim cites and the lines it cites there.
type Cited = (String, (u64, u64));

// A requirement's id and the lines it and the criteria under it cite.
type Operation<'c> = (&'c str, Vec<Cited>);

// A route the screens requested, with what they recorded of it.
pub struct Request {
    pub route: String,
    stem: Option<String>,
    query: Vec<String>,
    // the body sent, merged over every request that kept one
    sends: Option<(String, Vec<Field>)>,
    answers: Vec<(u16, Option<String>)>,
    pub anchor: Option<String>,
}

impl Request {
    // A route first requested on the screen of `stem`, at `anchor`.
    pub const fn new(route: String, stem: Option<String>, anchor: Option<String>) -> Self {
        Self {
            route,
            stem,
            query: Vec::new(),
            sends: None,
            answers: Vec::new(),
            anchor,
        }
    }

    // One more request of the route, which received `body`.
    pub fn add(&mut self, call: &Call, body: Option<String>) {
        for param in &call.query {
            push_unique(&mut self.query, param.key.clone());
        }
        if let Some(sent) = &call.sent {
            self.send(sent);
        }
        if let Some((_, held)) = self.answers.iter_mut().find(|(status, _)| *status == call.status)
        {
            if held.is_none() {
                *held = body;
            }
        } else {
            self.answers.push((call.status, body));
            self.answers.sort_unstable_by_key(|(status, _)| *status);
        }
    }

    // One more body sent: a field one body holds and another lacks is
    // optional, and the types seen of a field are joined.
    fn send(&mut self, sent: &Sent) {
        let Some((root, fields)) = &mut self.sends else {
            self.sends = Some((sent.root.clone(), sent.fields.clone()));
            return;
        };
        *root = joined(root, &sent.root);
        for field in fields.iter_mut() {
            match sent.fields.iter().find(|other| other.path == field.path) {
                Some(other) => {
                    field.kind = joined(&field.kind, &other.kind);
                    field.required &= other.required;
                }
                None => field.required = false,
            }
        }
        for other in &sent.fields {
            if !fields.iter().any(|field| field.path == other.path) {
                fields.push(Field {
                    required: false,
                    ..other.clone()
                });
            }
        }
        fields.sort_by(|a, b| a.path.cmp(&b.path));
    }

    // Every status the route answered, lowest first.
    pub fn statuses(&self) -> Vec<u16> {
        self.answers.iter().map(|(status, _)| *status).collect()
    }

    // The definition: the route, its query's keys, the body sent, and each
    // status with the body received, fenced so it reads as written.
    fn definition(&self) -> String {
        let mut text = self.route.clone();
        if !self.query.is_empty() {
            let _ = write!(text, "\n  query keys: {}", self.query.join(", "));
        }
        let sends = self.sends.as_ref().and_then(|(root, fields)| claims::spell(root, fields));
        if let Some(body) = sends {
            let _ = write!(text, "\n  sends {}", body.replace('\n', "\n  "));
        }
        for (status, body) in &self.answers {
            match body {
                Some(body) => {
                    let _ =
                        write!(text, "\n  answers {status} with {}", body.replace('\n', "\n  "));
                }
                None => {
                    let _ = write!(text, "\n  answers {status}");
                }
            }
        }
        let fence = "`".repeat(longest_run(&text, '`').max(2) + 1);
        format!("{fence}text\n{text}\n{fence}")
    }

    // `<stem>.request.<route>`, numbered past any id `taken`.
    fn id(&self, taken: &[String]) -> String {
        let mut base = self.stem.clone().map_or_else(String::new, |stem| format!("{stem}."));
        base.push_str("request");
        if let Some(route) = kebab(&self.route) {
            let _ = write!(base, ".{route}");
        }
        let mut id = base.clone();
        let mut count = 1;
        while taken.contains(&id) {
            count += 1;
            id = format!("{base}-{count}");
        }
        id
    }
}

// A step of a pass that sent a request of its own: where it lies, and the
// routes of the reads and of the changes it sent.
pub struct Act {
    pub file: String,
    pub lines: Lines,
    pub reads: Vec<String>,
    pub changes: Vec<String>,
}

impl Act {
    // Whether a line `cited` names lies in the step.
    fn cited(&self, cited: &[Cited]) -> bool {
        cited.iter().any(|(path, (start, end))| {
            *path == self.file
                && *start <= u64::from(self.lines.end)
                && u64::from(self.lines.start) <= *end
        })
    }

    fn routes(&self) -> impl Iterator<Item = &str> {
        self.reads.iter().chain(&self.changes).map(String::as_str)
    }
}

// Returns `evidence` with a `contract` for each route an operation it
// claims owns, after the claims it holds, in the order first requested.
// `passes` holds each scenario's steps that sent a request of their own.
pub fn join(requests: &[Request], passes: &[Vec<Act>], mut evidence: Evidence) -> Evidence {
    let answered = evidence.claims.len();
    evidence.claims.retain(|claim| claim.kind != ClaimKind::Contract);
    let dropped = answered - evidence.claims.len();
    if dropped > 0 {
        emery_sdk::tracing::debug!(
            dropped,
            "contract claims the model answered give way to the recording's"
        );
    }

    let operations = operations(&evidence.claims);
    let owned = owned(&operations, passes);
    let mut ids: Vec<String> = Vec::new();
    let mut contracts = Vec::new();
    for route in requests {
        let serves: Vec<&str> = operations
            .iter()
            .zip(&owned)
            .filter(|(_, routes)| routes.contains(&route.route.as_str()))
            .map(|((id, _), _)| *id)
            .collect();
        if serves.is_empty() {
            continue;
        }
        let id = route.id(&ids);
        let claim = Claim::new(ClaimKind::Contract)
            .with_id(id.clone())
            .with_synopsis(format!(
                "the request `{}` as the screen sent it: every status it answered, with the \
                 fields of the body received",
                route.route
            ))
            .with_extra(Claim::CONTENT, route.definition())
            .with_extra(Claim::REQUIREMENTS, json!(serves));
        contracts.push(claims::anchored(claim, route.anchor.clone()));
        ids.push(id);
    }
    evidence.claims.extend(contracts);
    evidence
}

// The routes each operation owns, in the order of `operations`.
fn owned<'p>(operations: &[Operation<'_>], passes: &'p [Vec<Act>]) -> Vec<Vec<&'p str>> {
    let citing = |act: &Act| -> Vec<usize> {
        let operations = operations.iter().enumerate();
        operations.filter(|(_, (_, cited))| act.cited(cited)).map(|(index, _)| index).collect()
    };
    let mut claimed: Vec<&str> = Vec::new();
    for act in passes.iter().flatten().filter(|act| !citing(act).is_empty()) {
        for route in act.routes() {
            push_unique(&mut claimed, route);
        }
    }

    let mut steps: Vec<Vec<&Act>> = vec![Vec::new(); operations.len()];
    for pass in passes {
        let mut current: Vec<usize> = Vec::new();
        for act in pass {
            let cited = citing(act);
            if !cited.is_empty() {
                current = cited;
            } else if act.routes().all(|route| claimed.contains(&route)) {
                continue;
            }
            for &operation in &current {
                steps[operation].push(act);
            }
        }
    }

    let owning = steps.iter().map(|acts| {
        let changed = acts.iter().any(|act| !act.changes.is_empty());
        let mut routes: Vec<&str> = Vec::new();
        for act in acts {
            let sent = if changed { &act.changes } else { &act.reads };
            for route in sent {
                push_unique(&mut routes, route.as_str());
            }
        }
        routes
    });
    owning.collect()
}

// Each requirement claimed, once in the order first claimed, with the
// lines its claims and the criteria under it cite. A criterion is under
// the requirement whose id is the longest that leads its own.
fn operations(claims: &[Claim]) -> Vec<Operation<'_>> {
    let mut operations: Vec<Operation<'_>> = Vec::new();
    for claim in claims.iter().filter(|claim| claim.kind == ClaimKind::Requirement) {
        if let Some(id) = claim.id.as_deref()
            && !operations.iter().any(|(held, _)| *held == id)
        {
            operations.push((id, Vec::new()));
        }
    }
    for claim in claims {
        let Some(id) = claim.id.as_deref() else { continue };
        let owner = match claim.kind {
            ClaimKind::Requirement => Some(id),
            ClaimKind::Criterion => operations
                .iter()
                .map(|(held, _)| *held)
                .filter(|held| id.strip_prefix(held).is_some_and(|rest| rest.starts_with('.')))
                .max_by_key(|held| held.len()),
            _ => None,
        };
        let (Some(owner), Some(cited)) = (owner, cited(claim)) else { continue };
        if let Some((_, lines)) = operations.iter_mut().find(|(held, _)| *held == owner) {
            push_unique(lines, cited);
        }
    }
    operations
}

// The file and lines `claim` cites, `None` where it cites no lines.
fn cited(claim: &Claim) -> Option<Cited> {
    let anchor = claim.anchor()?.ok()?;
    let lines = anchor.lines?;
    let path = beneath(anchor.path).unwrap_or_else(|_| anchor.path.to_owned());
    Some((path, lines))
}

// The types of `a` and of `b` joined, each once in order: `null|string`.
fn joined(a: &str, b: &str) -> String {
    let mut kinds: Vec<&str> = a.split('|').chain(b.split('|')).filter(|k| !k.is_empty()).collect();
    kinds.sort_unstable();
    kinds.dedup();
    kinds.join("|")
}

fn longest_run(text: &str, mark: char) -> usize {
    let mut longest = 0;
    let mut run = 0;
    for char in text.chars() {
        run = if char == mark { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}
