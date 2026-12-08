//! What one build lays and reads of its assignment: the requirements it asks the tree to hold, and the design its decisions spell.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use emery_sdk::Error;
use emery_sdk::target::{Assignment, Decision, Operation, Requirement};

use crate::layout;

// The heading the decisions are laid under, the section the readers of
// roles, streams, and wires read.
const SECTION: &str = "APIs and integrations";

pub struct Work {
    // Every requirement an addition, a change, or the keep list names, as
    // the proposal holds it, in the proposal's order.
    pub touched: Vec<Requirement>,
    // The ids of those of them no source file under `crates/` names, which
    // the scaffold lays.
    laid: BTreeSet<String>,
    // The proposed design as its decisions spell it: one paragraph per
    // decision under one `##` heading, each citing the requirements it
    // governs, so a paragraph that cites none speaks to every part.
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
        let touched: Vec<Requirement> = assignment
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
            design: design(&assignment.decisions),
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

// `<decision> <context> (<id>, <title>; governs <ids>)`, one block per
// decision under the one heading, each on one line so no blank line within
// a decision splits it.
fn design(decisions: &[Decision]) -> String {
    let mut text = format!("# Design\n\n## {SECTION}\n");
    for decision in decisions {
        let governs = if decision.requirements.is_empty() {
            "cross-cutting".to_owned()
        } else {
            format!("governs {}", decision.requirements.join(", "))
        };
        let said: Vec<String> = [&decision.decision, &decision.context]
            .into_iter()
            .map(|text| one_line(text))
            .filter(|text| !text.is_empty())
            .collect();
        let _ = write!(
            text,
            "\n{} ({}, {}; {governs})\n",
            said.join(" "),
            decision.id,
            one_line(&decision.title)
        );
    }
    text
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
