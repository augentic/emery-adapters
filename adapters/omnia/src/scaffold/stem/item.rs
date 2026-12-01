//! The typed items a stem's part module, data directory, and test file declare.

use emery_sdk::Route;
use emery_sdk::target::{Requirement, Scenario};

use crate::scaffold::names::flat;
use crate::scaffold::{render, types};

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
        let statement = requirement
            .statement
            .first()
            .map(|line| flat(line))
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

pub struct Type {
    pub name: String,
    pub key: String,
    pub signature: String,
    pub body: types::Body,
}

impl Type {
    // `struct Order` or `enum Status`, as the marker declares it, or `fn
    // zones` for a table's reader.
    pub fn declaration(&self) -> String {
        let keyword = if self.body.is_table() {
            "fn"
        } else if self.body.is_enum() {
            "enum"
        } else {
            "struct"
        };
        format!("{keyword} {}", self.name)
    }
}

// A table's data file: its path from the tree's root and its text, the
// rows as one JSON array.
pub struct Data {
    pub path: String,
    pub text: String,
    // The design key of the table the file holds, and the fn reading it.
    pub key: String,
    pub reader: String,
}

pub struct Test {
    pub name: String,
    pub id: String,
    pub subject: String,
    pub scenario: Scenario,
    pub ignore: String,
    pub marker: String,
    pub act: Act,
}

// What a scenario's test acts through: the route or the topic its
// requirement carries, or the backends alone for a function.
#[derive(Clone)]
pub enum Act {
    Route(Route),
    Topic(String),
    Call,
}
