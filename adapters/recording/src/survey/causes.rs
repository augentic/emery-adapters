//! Tells the requests a step caused from those that only repeat around it.
//!
//! A screen keeps up a session, a profile, and counters while the user
//! acts, so a step's requests are not all its own. A route is background
//! across the source where the recordings show it repeating whatever the
//! steps did:
//!
//! - a read sent again on a step that loaded no page, stayed on its page,
//!   and changed nothing, asking what the route was last asked;
//! - a change sent while a page loaded;
//! - a read sent on steps that ended on different pages;
//! - a read sent beside one whose body the screen shows, where the screen
//!   shows no field of its own body and its path shares no word with the
//!   page's, such as the user, settings, or counters a page loads with;
//! - a change sent beside one whose body holds a field the user filled in
//!   the pass, where its own body holds none or it sent no body, such as a
//!   token refreshed as the user signs in.
//!
//! The last two need no other page, so they hold where a source records one
//! scenario of one page. A route the recordings show the screen's way at
//! any step stays the screen's: a read whose body the screen shows, or a
//! change carrying what the user filled.
//!
//! A step is the screen's where it is within the screen's scope or follows
//! a step that is, so the step leaving the screen is still the screen's:
//! the change it sent is its own, and the reads it sent load the page it
//! reached.

use emery_sdk::push_unique;

use super::Read;
use super::recording::{Call, Field, Param, Recording, Step};

// What a request was to the step that sent it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    // what the step's action did on the screen
    Own,
    // a route that repeats whatever the steps did
    Background,
    // a read of the step leaving the screen, loading the page it reached
    Reached,
    // a request of a step that is not the screen's
    Outside,
}

// The kinds of action that load a page.
const LOADS: [&str; 4] = ["open", "goto", "reload", "navigate"];

// Marks each step of every recording with whether it is the screen's and
// what each of its requests was to it.
pub fn mark(reads: &mut [Read]) {
    let background = background(reads);
    for read in reads.iter_mut() {
        for scenario in &mut read.recording.scenarios {
            let mut before = false;
            for step in &mut scenario.steps {
                let taken = step.in_scope || before;
                let leaves = taken && !step.in_scope;
                step.taken = taken;
                step.causes = step
                    .calls
                    .iter()
                    .map(|call| {
                        if !taken {
                            Cause::Outside
                        } else if background.contains(&call.route()) {
                            Cause::Background
                        } else if leaves && !call.changes() {
                            Cause::Reached
                        } else {
                            Cause::Own
                        }
                    })
                    .collect();
                before = step.in_scope;
            }
        }
    }
}

// The routes that repeat whatever the steps did, across every recording.
fn background(reads: &[Read]) -> Vec<String> {
    let mut background: Vec<String> = Vec::new();
    let mut pages: Vec<(String, Vec<&str>)> = Vec::new();
    for read in reads {
        for scenario in &read.recording.scenarios {
            let mut asked: Vec<(String, &[Param])> = Vec::new();
            let mut before: Option<&Step> = None;
            for step in &scenario.steps {
                let loads = LOADS.contains(&step.action.kind.as_str());
                let stayed = before.is_some_and(|before| {
                    step.route.is_some() && before.route.as_deref() == step.route.as_deref()
                });
                let idle = !loads && stayed && !step.calls.iter().any(Call::changes);

                for call in &step.calls {
                    let route = call.route();
                    if call.changes() {
                        if loads {
                            push_unique(&mut background, route);
                        }
                        continue;
                    }
                    let repeated = asked
                        .iter()
                        .any(|(held, query)| *held == route && *query == call.query.as_slice());
                    if idle && repeated {
                        push_unique(&mut background, route.clone());
                    }
                    if let Some(page) = step.route.as_deref() {
                        match pages.iter_mut().find(|(held, _)| *held == route) {
                            Some((_, seen)) => push_unique(seen, page),
                            None => pages.push((route, vec![page])),
                        }
                    }
                }

                for call in &step.calls {
                    let route = call.route();
                    match asked.iter_mut().find(|(held, _)| *held == route) {
                        Some((_, query)) => *query = call.query.as_slice(),
                        None => asked.push((route, call.query.as_slice())),
                    }
                }
                before = Some(step);
            }
        }
    }
    for (route, seen) in pages {
        if seen.len() > 1 {
            push_unique(&mut background, route);
        }
    }

    let mut verdicts = Verdicts::default();
    for read in reads {
        for scenario in &read.recording.scenarios {
            let mut filled: Vec<String> = Vec::new();
            for step in &scenario.steps {
                verdicts.reads(&read.recording, step);
                verdicts.changes(step, &filled);
                if FILLS.contains(&step.action.kind.as_str())
                    && let Some(target) = &step.action.target
                {
                    for name in [&target.label, &target.name, &target.field].into_iter().flatten() {
                        for word in words(name) {
                            push_unique(&mut filled, word);
                        }
                    }
                }
            }
        }
    }
    for route in verdicts.background() {
        push_unique(&mut background, route);
    }
    background
}

// The kinds of action that put the user's own value in a field.
const FILLS: [&str; 5] = ["fill", "type", "select", "check", "choose"];

// The routes a step showed as the screen's or as beside it, where another
// request of the same step was the screen's.
#[derive(Default)]
struct Verdicts {
    own: Vec<String>,
    beside: Vec<String>,
}

impl Verdicts {
    // The reads of `step` beside one whose body the screen shows. A read
    // whose body names no field is left unjudged, such as an empty list or
    // an image.
    fn reads(&mut self, recording: &Recording, step: &Step) {
        let screen = screen(step);
        let page: Vec<String> = step.route.as_deref().map_or_default(words);
        let mut judged: Vec<(String, bool)> = Vec::new();
        for call in step.calls.iter().filter(|call| !call.changes()) {
            let route = call.route();
            if judged.iter().any(|(held, _)| *held == route) {
                continue;
            }
            let fields = call
                .shape
                .as_deref()
                .and_then(|key| recording.shapes.iter().find(|shape| shape.key == key))
                .map_or_default(|shape| shape.fields.as_slice());
            let near = words(&call.path).iter().any(|word| page.contains(word));
            if near {
                judged.push((route, true));
            } else if fields.iter().any(|field| !named(field).is_empty()) {
                judged.push((route, holds(fields, &screen)));
            }
        }
        self.judge(judged);
    }

    // The changes of `step` beside one whose body holds a field the user
    // filled earlier in the pass, `filled` the words naming those fields.
    fn changes(&mut self, step: &Step, filled: &[String]) {
        let mut judged: Vec<(String, bool)> = Vec::new();
        for call in step.calls.iter().filter(|call| call.changes()) {
            let route = call.route();
            if !judged.iter().any(|(held, _)| *held == route) {
                let carries = call.sent.as_ref().is_some_and(|sent| holds(&sent.fields, filled));
                judged.push((route, carries));
            }
        }
        self.judge(judged);
    }

    // With a request the screen's among `judged`, the others are beside it.
    fn judge(&mut self, judged: Vec<(String, bool)>) {
        if judged.len() < 2 || !judged.iter().any(|(_, own)| *own) {
            return;
        }
        for (route, own) in judged {
            push_unique(if own { &mut self.own } else { &mut self.beside }, route);
        }
    }

    // The routes beside the screen's that no step showed as its own.
    fn background(self) -> Vec<String> {
        let own = self.own;
        self.beside.into_iter().filter(|route| !own.contains(route)).collect()
    }
}

// The words the screen showed after `step`: its tables' names and headers,
// its controls' names, and its texts.
fn screen(step: &Step) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let tables = step.tables.iter().flat_map(|table| {
        let columns = table.columns.iter().map(|column| &column.header);
        std::iter::once(&table.name).chain(&table.headers).chain(columns)
    });
    let controls = step.controls.iter().map(|control| &control.name);
    for text in tables.chain(controls).chain(&step.texts) {
        for word in words(text) {
            push_unique(&mut seen, word);
        }
    }
    seen
}

// Whether any of `fields` is named by words all among `seen`.
fn holds(fields: &[Field], seen: &[String]) -> bool {
    fields.iter().any(|field| {
        let named = named(field);
        !named.is_empty() && named.iter().all(|word| seen.contains(word))
    })
}

// The words naming a field: its own name, the last of its path.
fn named(field: &Field) -> Vec<String> {
    let name = field.path.rsplit('/').find(|segment| *segment != "*").unwrap_or_default();
    words(name)
}

// The words of `text` a name and a label share: runs of letters, split
// where a lower-case letter meets an upper-case one, lower-cased, of three
// letters or more, a plural read as its singular. `{id}` and other
// templated segments hold no word.
fn words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut lower = false;
    let mut braced = false;
    let flush = |word: &mut String, words: &mut Vec<String>| {
        if word.chars().count() >= 3 {
            let singular = singular(word);
            push_unique(words, singular);
        }
        word.clear();
    };
    for char in text.chars() {
        match char {
            '{' => {
                flush(&mut word, &mut words);
                braced = true;
            }
            '}' => braced = false,
            _ if braced => {}
            _ if char.is_alphabetic() => {
                if lower && char.is_uppercase() {
                    flush(&mut word, &mut words);
                }
                lower = char.is_lowercase();
                word.extend(char.to_lowercase());
            }
            _ => {
                flush(&mut word, &mut words);
                lower = false;
            }
        }
    }
    flush(&mut word, &mut words);
    words
}

fn singular(word: &str) -> String {
    if let Some(stem) = word.strip_suffix("ies")
        && stem.chars().count() >= 2
    {
        return format!("{stem}y");
    }
    match word.strip_suffix('s') {
        Some(stem) if stem.chars().count() >= 3 && !stem.ends_with('s') => stem.to_owned(),
        _ => word.to_owned(),
    }
}
