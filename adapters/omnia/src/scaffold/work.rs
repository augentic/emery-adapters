//! What one build lays and reads of its assignment: the requirements it asks the tree to hold, the entry points its contracts fix, and the design its decisions spell.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use emery_sdk::Error;
use emery_sdk::spec::{Decision, Requirement};
use emery_sdk::target::{Assignment, Operation};

use super::entry_point::EntryPoints;
use crate::layout;

// The heading the decisions are laid under, the section the readers of
// roles, streams, and wires read.
const SECTION: &str = "APIs and integrations";

// The label leading a decision's consequences in its paragraph. A
// consequence is no part of the choice, so a reader of the choice stops
// at it.
pub const CONSEQUENCES: &str = "Consequences:";

pub struct Work {
    // Every requirement an addition, a change, or the keep list names, as
    // the proposal holds it, in the proposal's order.
    pub touched: Vec<Requirement>,
    // The ids of those of them no source file under `crates/` names, which
    // the scaffold lays.
    laid: BTreeSet<String>,
    // The route or message the proposed contracts fix for a requirement.
    pub entry_points: EntryPoints,
    // The proposed design as its decisions spell it: one paragraph per
    // decision under one `##` heading. A paragraph citing no requirement id
    // in its own words speaks to every part.
    pub design: String,
    // The ids of the requirements the assignment retires, whose code a
    // whole write may drop.
    pub retired: BTreeSet<String>,
}

impl Work {
    pub fn of(assignment: &Assignment, root: &Path) -> Result<Self, Error> {
        let named = layout::named_ids(root)?;
        let wanted: BTreeSet<&str> = assignment
            .operations
            .iter()
            .filter(|operation| !matches!(operation, Operation::Retire { .. }))
            .map(Operation::id)
            .chain(assignment.keep.iter().map(String::as_str))
            .collect();
        let specification = &assignment.specification;
        let touched: Vec<Requirement> = specification
            .requirements
            .iter()
            .filter(|requirement| wanted.contains(requirement.id.as_str()))
            .cloned()
            .collect();
        let laid = touched
            .iter()
            .filter(|requirement| !named.contains(&requirement.id))
            .map(|requirement| requirement.id.clone())
            .collect();
        let retired = assignment
            .operations
            .iter()
            .filter(|operation| matches!(operation, Operation::Retire { .. }))
            .map(|operation| operation.id().to_owned())
            .collect();
        Ok(Self {
            touched,
            laid,
            entry_points: EntryPoints::of(&specification.contracts),
            design: design(&specification.decisions),
            retired,
        })
    }

    // The requirements the scaffold lays: the touched ones the tree's code
    // does not name yet. One the code names is the turn's to change in place.
    pub fn laid(&self) -> impl Iterator<Item = &Requirement> {
        self.touched.iter().filter(|requirement| self.laid.contains(&requirement.id))
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.touched.iter().map(|requirement| requirement.id.as_str())
    }
}

// `<decision> <context> (<id>, <title>) Consequences: <each>.`, one block
// per decision under the one heading, each on one line so no blank line
// within a decision splits it. The consequences come last, so a reader of
// the choice that stops at them still reads the title.
fn design(decisions: &[Decision]) -> String {
    let mut text = format!("# Design\n\n## {SECTION}\n");
    for decision in decisions {
        let said: Vec<String> = [&decision.decision, &decision.context]
            .into_iter()
            .map(|text| one_line(text))
            .filter(|text| !text.is_empty())
            .collect();
        let consequences: Vec<String> = decision
            .consequences
            .iter()
            .map(|text| one_line(text).trim_end_matches('.').to_owned())
            .filter(|text| !text.is_empty())
            .collect();
        let _ =
            write!(text, "\n{} ({}, {})", said.join(" "), decision.id, one_line(&decision.title));
        if !consequences.is_empty() {
            let _ = write!(text, " {CONSEQUENCES} {}.", consequences.join("; "));
        }
        text.push('\n');
    }
    text
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
