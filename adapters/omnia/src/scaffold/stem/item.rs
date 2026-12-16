//! The typed items a stem's part module and test file declare.

use emery_sdk::Route;
use emery_sdk::spec::{Requirement, Scenario};

use crate::scaffold::names::flat;
use crate::scaffold::render;

pub struct Handler {
    pub name: String,
    // The type the body is read into, where the method carries one.
    pub input: Option<String>,
    pub output: String,
    pub constant: String,
    pub route: Route,
    pub params: Vec<Param>,
    // Whether a scenario states a status other than `200`, so the handler
    // answers its output under a status of its own.
    pub status: bool,
    // Whether the handler takes the request's headers and calls the gate
    // before anything else, its route falling under the gate's prefix.
    pub gated: bool,
    pub stated: Vec<Stated>,
    pub marker: String,
}

impl Handler {
    // The names the body borrows as laid, each path parameter and the
    // input, so the lints stay quiet.
    pub fn borrowed(&self) -> Vec<&str> {
        self.params
            .iter()
            .map(|param| param.field.as_str())
            .chain(self.input.as_ref().map(|_| "input"))
            .collect()
    }

    // The body as the file holds it: the borrow and the marker, the one
    // block the turn replaces.
    pub fn stub(&self) -> String {
        render::stub(&self.borrowed(), &self.marker)
    }
}

pub struct Consumer {
    pub name: String,
    pub input: String,
    pub constant: String,
    pub topic: String,
    pub declared: bool,
    pub stated: Vec<Stated>,
    pub marker: String,
}

impl Consumer {
    pub fn stub(&self) -> String {
        render::stub(&["input"], &self.marker)
    }
}

pub struct Param {
    pub field: String,
}

pub struct Stated {
    pub id: String,
    pub subject: String,
    pub statement: String,
}

impl Stated {
    // A requirement the engine lowers with no statement is one its sources
    // conflict over, so its line says so rather than ending at the colon.
    const CONFLICT: &str = "[conflict] the sources disagree; the specification's notes under this id say what each \
         states";

    pub fn of(requirement: &Requirement) -> Self {
        let statement = Some(flat(&requirement.statement))
            .filter(|line| !line.is_empty())
            .unwrap_or_else(|| Self::CONFLICT.to_owned());
        Self {
            id: requirement.id.clone(),
            subject: requirement.subject.clone(),
            statement,
        }
    }

    pub fn from_group(group: &[&Requirement]) -> Vec<Self> {
        group.iter().map(|requirement| Self::of(requirement)).collect()
    }

    // `REQ-001 orders.read, REQ-002 orders.refuse`, as a marker names the
    // requirements it stands for.
    pub fn named(stated: &[Self]) -> String {
        stated
            .iter()
            .map(|stated| format!("{} {}", stated.id, stated.subject))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub struct Function {
    pub name: String,
    pub stated: Stated,
    pub marker: String,
}

pub struct Test {
    pub name: String,
    pub id: String,
    pub subject: String,
    // The scenario's 1-based place in its requirement, the number a check
    // names it by.
    pub number: usize,
    pub scenario: Scenario,
    pub ignore: String,
    pub marker: String,
    pub act: Act,
}

// What a scenario's test acts through: the route or the topic a contract
// fixes for its requirement, or the backends alone for a function.
#[derive(Clone)]
pub enum Act {
    Route(Route),
    Topic(String),
    Call,
}
