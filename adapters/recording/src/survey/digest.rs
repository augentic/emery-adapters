//! Writes the brief of a seam: each scenario's steps, the requests each
//! sent, and what the screen showed.
//!
//! The first step of a scenario lists the screen whole, and every later
//! step only what changed from the step before, so a step's change is read
//! off the brief rather than worked out from two snapshots. A control on
//! screen at every step of every scenario is listed once, ahead of them. A
//! step's own requests are told apart from the background and from the
//! page a step that leaves the screen reached.

use std::fmt::Write as _;

use super::Read;
use super::causes::Cause;
use super::recording::{Action, Call, Control, Scenario, Shape, Step, Table};

// The brief of the seam over `scenarios`, indexes into the recording `read`
// holds, led by `label`.
pub fn brief(read: &Read, label: &str, scenarios: &[usize]) -> String {
    let recording = &read.recording;
    let mut brief = Brief {
        read,
        frame: frame(&recording.scenarios),
        out: format!("{label}\n"),
    };
    brief.lead(scenarios);

    let mut shapes: Vec<&str> = Vec::new();
    for &index in scenarios {
        let scenario = &recording.scenarios[index];
        brief.scenario(index, scenario);
        for (_, call) in scenario.steps.iter().flat_map(Step::requested) {
            if let Some(key) = call.shape.as_deref()
                && !shapes.contains(&key)
            {
                shapes.push(key);
            }
        }
    }

    let bodies: Vec<String> = recording
        .shapes
        .iter()
        .filter(|shape| shapes.contains(&shape.key.as_str()))
        .filter_map(body)
        .collect();
    if !bodies.is_empty() {
        brief
            .out
            .push_str("\nResponse bodies by field name, whose `type` claims the adapter states:\n");
        for line in bodies {
            let _ = writeln!(brief.out, "- {line}");
        }
    }
    brief.out
}

struct Brief<'r> {
    read: &'r Read,
    frame: Vec<String>,
    out: String,
}

impl Brief<'_> {
    fn lead(&mut self, scenarios: &[usize]) {
        if let Some(stem) = &self.read.stem {
            let _ = writeln!(self.out, "\nIds lead with `{stem}`, the screen's stem.");
        }
        if self.read.file.is_some() {
            self.out.push_str(
                "A step that sent a request of its own on the screen carries its anchor, the lines \
                 a claim about it cites.\n",
            );
        }
        let steps = scenarios.iter().flat_map(|&index| &self.read.recording.scenarios[index].steps);
        if steps.flat_map(|step| &step.causes).any(|cause| *cause == Cause::Background) {
            self.out.push_str(
                "A background request repeats whatever the step did, such as a session check or \
                 polling, so it is no operation's own.\n",
            );
        }
        if !self.frame.is_empty() {
            let _ = writeln!(
                self.out,
                "\nOn screen at every step of every scenario: {}.",
                self.frame.join("; ")
            );
        }
    }

    fn scenario(&mut self, index: usize, scenario: &Scenario) {
        let _ = write!(self.out, "\nScenario `{}`", scenario.reference);
        let title = scenario.title_masked.trim();
        if !title.is_empty() {
            let _ = write!(self.out, ": {title}");
        }
        if !scenario.adapter.is_empty() {
            let _ = write!(self.out, " (recorded by {})", scenario.adapter);
        }
        self.out.push('\n');

        let mut before: Option<&Step> = None;
        for (n, step) in scenario.steps.iter().enumerate() {
            let _ = write!(self.out, "{}. {}", n + 1, action(&step.action, step.route.as_deref()));
            if step.leaves() {
                self.out.push_str(" (leaves the screen's scope)");
            } else if !step.in_scope {
                self.out.push_str(" (outside the screen's scope)");
            }
            if step.acts()
                && let Some(anchor) = self.read.anchor(self.read.spans.step(index, n))
            {
                let _ = write!(self.out, " — anchor `{anchor}`");
            }
            self.out.push('\n');

            if let Some(route) = step.route.as_deref()
                && before.is_some_and(|before| before.route.as_deref() != Some(route))
            {
                let _ = writeln!(self.out, "   now at `{route}`");
            }
            if step.calls.is_empty() {
                self.out.push_str("   no request\n");
            } else if step.taken {
                self.requests(step);
            } else {
                let requests: Vec<String> = step.calls.iter().map(request).collect();
                let _ = writeln!(self.out, "   requests: {}", requests.join("; "));
            }
            match before {
                None => self.shows(step),
                Some(before) => self.changes(before, step),
            }
            before = Some(step);
        }
    }

    fn requests(&mut self, step: &Step) {
        let own: Vec<String> = step.caused(Cause::Own).map(|(_, call)| request(call)).collect();
        if own.is_empty() {
            self.out.push_str("   no request of its own\n");
        } else {
            let _ = writeln!(self.out, "   requests: {}", own.join("; "));
        }
        let others =
            [(Cause::Reached, "loads the page it reached"), (Cause::Background, "background")];
        for (cause, lead) in others {
            let calls: Vec<String> = step.caused(cause).map(|(_, call)| request(call)).collect();
            if !calls.is_empty() {
                let _ = writeln!(self.out, "   {lead}: {}", calls.join("; "));
            }
        }
    }

    // the screen whole, less the frame
    fn shows(&mut self, step: &Step) {
        let mut items: Vec<String> = step.tables.iter().map(table).collect();
        for (label, count, states) in tally(&step.controls) {
            if !self.frame.contains(&label) {
                items.push(format!("{}{}", stated(&label, states), times(count)));
            }
        }
        items.extend(step.texts.iter().map(|text| format!("text \"{text}\"")));
        if items.is_empty() {
            self.out.push_str("   shows nothing the recording names\n");
        } else {
            let _ = writeln!(self.out, "   shows: {}", items.join("; "));
        }
    }

    // what changed from `before`, less the frame
    fn changes(&mut self, before: &Step, step: &Step) {
        let (mut appeared, mut gone, mut changed) = (Vec::new(), Vec::new(), Vec::new());
        let mut lines: Vec<String> = Vec::new();

        for shown in &step.tables {
            match before.tables.iter().find(|held| held.name == shown.name) {
                Some(held) => lines.extend(table_change(held, shown)),
                None => appeared.push(table(shown)),
            }
        }
        for held in &before.tables {
            if !step.tables.iter().any(|shown| shown.name == held.name) {
                gone.push(format!("table \"{}\"", held.name));
            }
        }

        let (was, now) = (tally(&before.controls), tally(&step.controls));
        for (label, count, states) in now.iter().filter(|(label, ..)| !self.frame.contains(label)) {
            let held = was.iter().find(|(held, ..)| held == label);
            let count_was = held.map_or(0, |(_, count, _)| *count);
            if *count > count_was {
                appeared.push(format!("{}{}", stated(label, states), times(count - count_was)));
            } else if let Some((_, 1, states_was)) = held
                && *count == 1
                && states_was != states
            {
                changed.push(format!("{label}: {} → {}", listed(states_was), listed(states)));
            }
        }
        for (label, count_was, _) in was.iter().filter(|(label, ..)| !self.frame.contains(label)) {
            let count =
                now.iter().find(|(held, ..)| held == label).map_or(0, |(_, count, _)| *count);
            if *count_was > count {
                gone.push(format!("{label}{}", times(count_was - count)));
            }
        }

        let quoted = |text: &String| format!("text \"{text}\"");
        appeared.extend(step.texts.iter().filter(|text| !before.texts.contains(text)).map(quoted));
        gone.extend(before.texts.iter().filter(|text| !step.texts.contains(text)).map(quoted));

        for (lead, items) in [("appeared", appeared), ("gone", gone), ("changed", changed)] {
            if !items.is_empty() {
                lines.push(format!("{lead}: {}", items.join("; ")));
            }
        }
        if lines.is_empty() {
            self.out.push_str("   no visible change\n");
        }
        for line in lines {
            let _ = writeln!(self.out, "   {line}");
        }
    }
}

fn action(action: &Action, route: Option<&str>) -> String {
    let kind = action.kind.as_str();
    if kind == "open" || kind == "goto" {
        let path = action.path.as_deref().or(route).unwrap_or("the screen");
        return format!("open `{path}`");
    }
    let mut out = kind.to_owned();
    if let Some(target) = &action.target {
        let name = target.name.as_deref().filter(|name| !name.is_empty());
        if let Some(role) = target.role.as_deref().filter(|role| !role.is_empty()) {
            let _ = write!(out, " {role}");
            if let Some(name) = name {
                let _ = write!(out, " \"{name}\"");
            }
        } else if let Some(label) = target.label.as_deref().or(target.field.as_deref()) {
            let _ = write!(out, " the field labelled \"{label}\"");
        } else if let Some(name) = name {
            let _ = write!(out, " \"{name}\"");
        } else if let Some(selector) = target.selector.as_deref() {
            let _ = write!(out, " the element at `{selector}`");
        }
    }
    if let Some(value) = &action.value {
        match (value.kind.as_str(), &value.placeholder, &value.shape) {
            ("placeholder", Some(name), _) => {
                let _ = write!(out, " with the value `{{{{{name}}}}}`");
            }
            (_, _, Some(shape)) => {
                let _ = write!(out, " with a value shaped `{shape}`");
            }
            _ => {}
        }
    }
    out
}

fn request(call: &Call) -> String {
    let mut query = String::new();
    for (index, param) in call.query.iter().enumerate() {
        query.push(if index == 0 { '?' } else { '&' });
        query.push_str(&param.key);
    }
    format!("`{}{query}` answered {}", call.route(), call.status)
}

fn table(table: &Table) -> String {
    let rows = if table.row_count == 1 { "row" } else { "rows" };
    format!("table \"{}\" ({}), {} {rows}", table.name, table.headers.join(" | "), table.row_count)
}

fn table_change(before: &Table, table: &Table) -> Vec<String> {
    let name = &table.name;
    let mut lines = Vec::new();
    if before.headers != table.headers {
        lines.push(format!("table \"{name}\" now ({})", table.headers.join(" | ")));
    }
    if before.row_count != table.row_count {
        let rows = if table.row_count == 1 { "row" } else { "rows" };
        lines.push(format!("table \"{name}\": {} → {} {rows}", before.row_count, table.row_count));
    }
    for column in &table.columns {
        let was = before.columns.iter().find(|held| held.header == column.header);
        let sorted = column.sorted.as_deref();
        if was.and_then(|held| held.sorted.as_deref()) != sorted {
            let header = &column.header;
            lines.push(match sorted {
                Some("asc") => format!("table \"{name}\" sorted by {header} ascending"),
                Some("desc") => format!("table \"{name}\" sorted by {header} descending"),
                Some(other) => format!("table \"{name}\" sorted by {header} ({other})"),
                None => format!("table \"{name}\" no longer sorted by {header}"),
            });
        }
    }
    lines
}

// Each control's label once, in first-seen order, with how many the step
// shows and the states of the first. A column header is left to its table.
fn tally(controls: &[Control]) -> Vec<(String, usize, &[String])> {
    let mut tally: Vec<(String, usize, &[String])> = Vec::new();
    for control in controls.iter().filter(|control| control.role != "columnheader") {
        let label = control.label();
        match tally.iter_mut().find(|(held, ..)| *held == label) {
            Some((_, count, _)) => *count += 1,
            None => tally.push((label, 1, &control.states)),
        }
    }
    tally
}

fn stated(label: &str, states: &[String]) -> String {
    if states.is_empty() { label.to_owned() } else { format!("{label} [{}]", states.join(", ")) }
}

fn listed(states: &[String]) -> String {
    if states.is_empty() { "no state".to_owned() } else { states.join(", ") }
}

fn times(count: usize) -> String {
    if count > 1 { format!(" ×{count}") } else { String::new() }
}

// The controls on screen at every step of every scenario, such as the
// navigation and header around the screen. A recording of one step has no
// frame to tell apart.
fn frame(scenarios: &[Scenario]) -> Vec<String> {
    let steps: Vec<&Step> = scenarios.iter().flat_map(|scenario| &scenario.steps).collect();
    let [first, rest @ ..] = steps.as_slice() else { return Vec::new() };
    if rest.is_empty() {
        return Vec::new();
    }
    let mut frame: Vec<String> =
        tally(&first.controls).into_iter().map(|(label, ..)| label).collect();
    for step in rest {
        frame.retain(|held| step.controls.iter().any(|control| control.label() == *held));
    }
    frame
}

// A response body's top-level field names, or `None` for a body with none.
fn body(shape: &Shape) -> Option<String> {
    let (lead, prefix) = match shape.root.as_str() {
        "array" => {
            let item = shape.fields.iter().find(|field| field.path == "/*")?;
            if !item.kind.split('|').any(|kind| kind == "object") {
                return Some(format!("`{}`: a list of {}", shape.key, item.kind));
            }
            ("a list of records with", "/*/")
        }
        "object" => ("a record with", "/"),
        _ => return None,
    };
    let names: Vec<String> = shape
        .fields
        .iter()
        .filter_map(|field| field.path.strip_prefix(prefix))
        .filter(|name| !name.is_empty() && !name.contains('/'))
        .map(|name| format!("`{name}`"))
        .collect();
    (!names.is_empty()).then(|| format!("`{}`: {lead} {}", shape.key, names.join(", ")))
}
