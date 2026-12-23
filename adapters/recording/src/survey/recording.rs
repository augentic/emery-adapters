//! Reads the parts of a `behaviour-recorder/behaviour@1` recording the survey uses.
//!
//! Fields the survey does not use are ignored, and a missing list reads as
//! empty, since the recorder checks the whole schema when it writes. A field
//! the survey needs that is missing, or not of its type, refuses the whole
//! recording, since a step's lines are found by its place in the file.

use emery_sdk::serde_json::Value;

use super::causes::Cause;

pub const SCHEMA: &str = "behaviour-recorder/behaviour@1";

pub struct Recording {
    pub screen: String,
    pub scenarios: Vec<Scenario>,
    pub shapes: Vec<Shape>,
    // The hashes of the values the responses, queries, tables, and fields
    // held, as the recorder compares values.
    pub held: Vec<String>,
}

impl Recording {
    // The error names the first field the survey needs that `value` lacks.
    pub fn read(value: &Value) -> Result<Self, String> {
        let at = At {
            value,
            path: String::new(),
        };
        Ok(Self {
            screen: at.text("screen")?,
            scenarios: at.each("scenarios", Scenario::read)?,
            shapes: at.each("shapes", Shape::read)?,
            held: at.texts("value_hashes"),
        })
    }
}

pub struct Scenario {
    pub reference: String,
    pub adapter: String,
    pub title_masked: String,
    pub steps: Vec<Step>,
}

impl Scenario {
    fn read(at: &At<'_>) -> Result<Self, String> {
        Ok(Self {
            reference: at.text("ref")?,
            adapter: at.optional("adapter").unwrap_or_default(),
            title_masked: at.optional("title_masked").unwrap_or_default(),
            steps: at.each("steps", Step::read)?,
        })
    }

    // Whether any step of the scenario acts.
    pub fn acts(&self) -> bool {
        self.steps.iter().any(Step::acts)
    }
}

pub struct Step {
    pub action: Action,
    pub route: Option<String>,
    pub in_scope: bool,
    pub controls: Vec<Control>,
    pub tables: Vec<Table>,
    pub texts: Vec<String>,
    pub calls: Vec<Call>,
    // Whether the step is the screen's, and what each request was to it, as
    // `causes::mark` reads them across the source.
    pub taken: bool,
    pub causes: Vec<Cause>,
}

impl Step {
    fn read(at: &At<'_>) -> Result<Self, String> {
        let action = at.child("action").ok_or_else(|| at.lacks("action", "an object"))?;
        Ok(Self {
            action: Action::read(&action)?,
            route: at.optional("route"),
            in_scope: at.flag("in_scope"),
            controls: at.each("controls", Control::read)?,
            tables: at.each("tables", Table::read)?,
            texts: at.texts("texts"),
            calls: at.each("calls", Call::read)?,
            taken: false,
            causes: Vec::new(),
        })
    }

    // A step acts when it sent a request of its own on the screen.
    pub fn acts(&self) -> bool {
        self.causes.contains(&Cause::Own)
    }

    // The step that left the screen's scope from within it.
    pub const fn leaves(&self) -> bool {
        self.taken && !self.in_scope
    }

    // Each request the step sent for `cause`, with its place among the step's.
    pub fn caused(&self, cause: Cause) -> impl Iterator<Item = (usize, &Call)> {
        let calls = self.calls.iter().enumerate();
        calls.filter(move |(index, _)| self.causes.get(*index) == Some(&cause))
    }

    // Each request the screen sent at the step: every one within its scope,
    // and the step's own where it left.
    pub fn requested(&self) -> impl Iterator<Item = (usize, &Call)> {
        let calls = self.calls.iter().enumerate();
        calls.filter(move |(index, _)| match self.causes.get(*index) {
            Some(Cause::Own) => true,
            Some(Cause::Background) => self.in_scope,
            _ => false,
        })
    }
}

pub struct Action {
    pub kind: String,
    pub target: Option<Target>,
    pub value: Option<Typed>,
    pub path: Option<String>,
}

impl Action {
    fn read(at: &At<'_>) -> Result<Self, String> {
        Ok(Self {
            kind: at.text("kind")?,
            target: at.child("target").map(|target| Target::read(&target)),
            value: at.child("value").map(|value| Typed::read(&value)),
            path: at.optional("path"),
        })
    }
}

pub struct Target {
    pub role: Option<String>,
    pub name: Option<String>,
    pub name_hash: Option<String>,
    pub label: Option<String>,
    pub field: Option<String>,
    pub selector: Option<String>,
}

impl Target {
    fn read(at: &At<'_>) -> Self {
        Self {
            role: at.optional("role"),
            name: at.optional("name"),
            name_hash: at.optional("name_hash"),
            label: at.optional("label"),
            field: at.optional("field"),
            selector: at.optional("selector"),
        }
    }
}

// What the user typed or chose: a placeholder's name, or the value's shape
// and hash, never the value.
pub struct Typed {
    pub kind: String,
    pub placeholder: Option<String>,
    pub shape: Option<String>,
    pub hash: Option<String>,
}

impl Typed {
    fn read(at: &At<'_>) -> Self {
        Self {
            kind: at.optional("kind").unwrap_or_default(),
            placeholder: at.optional("placeholder"),
            shape: at.optional("shape"),
            hash: at.optional("hash"),
        }
    }
}

pub struct Control {
    pub role: String,
    pub name: String,
    pub name_hash: Option<String>,
    pub states: Vec<String>,
}

impl Control {
    fn read(at: &At<'_>) -> Result<Self, String> {
        Ok(Self {
            role: at.text("role")?,
            name: at.optional("name").unwrap_or_default(),
            name_hash: at.optional("name_hash"),
            states: at.texts("states"),
        })
    }

    // The control as a brief names it: `button "Save"`.
    pub fn label(&self) -> String {
        format!("{} \"{}\"", self.role, self.name)
    }
}

pub struct Table {
    pub name: String,
    pub headers: Vec<String>,
    pub row_count: u64,
    pub columns: Vec<Column>,
}

impl Table {
    fn read(at: &At<'_>) -> Result<Self, String> {
        Ok(Self {
            name: at.optional("name").unwrap_or_default(),
            headers: at.texts("headers"),
            row_count: at.count("row_count"),
            columns: at.each("columns", Column::read)?,
        })
    }
}

pub struct Column {
    pub header: String,
    pub sorted: Option<String>,
}

impl Column {
    fn read(at: &At<'_>) -> Result<Self, String> {
        Ok(Self {
            header: at.text("header")?,
            sorted: at.optional("sorted"),
        })
    }
}

pub struct Call {
    pub method: String,
    pub path: String,
    pub status: u16,
    pub query: Vec<Param>,
    pub shape: Option<String>,
    // The fields of the body the request sent, where the recorder kept
    // them; a recording made before it did keeps none.
    pub sent: Option<Sent>,
}

impl Call {
    fn read(at: &At<'_>) -> Result<Self, String> {
        Ok(Self {
            method: at.text("method")?,
            path: at.text("path")?,
            status: at.status("status")?,
            query: at.each("query", Param::read)?,
            shape: at.optional("shape"),
            sent: at.child("request_body").map(|body| Sent::read(&body)).transpose()?,
        })
    }

    // The route the request reached: `POST /api/items/{id}`.
    pub fn route(&self) -> String {
        format!("{} {}", self.method, self.path)
    }

    // Whether the request asked the server to change something.
    pub fn changes(&self) -> bool {
        !matches!(self.method.as_str(), "GET" | "HEAD" | "OPTIONS")
    }
}

// A query parameter's key, and its value's exact hash; the recorder keeps
// no value.
#[derive(PartialEq, Eq)]
pub struct Param {
    pub key: String,
    pub hash: Option<String>,
}

impl Param {
    fn read(at: &At<'_>) -> Result<Self, String> {
        Ok(Self {
            key: at.text("key")?,
            hash: at.optional("exact_hash"),
        })
    }
}

pub struct Shape {
    pub key: String,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub root: String,
    pub fields: Vec<Field>,
    pub samples: u64,
}

impl Shape {
    fn read(at: &At<'_>) -> Result<Self, String> {
        Ok(Self {
            key: at.text("key")?,
            method: at.text("method")?,
            path: at.text("path")?,
            status: at.status("status")?,
            root: at.text("root")?,
            fields: at.each("fields", Field::read)?,
            samples: at.count("samples"),
        })
    }
}

// The body a request sent, by its fields' names and types as a response
// shape spells them; the recorder keeps no value of it.
pub struct Sent {
    pub root: String,
    pub fields: Vec<Field>,
}

impl Sent {
    fn read(at: &At<'_>) -> Result<Self, String> {
        Ok(Self {
            root: at.text("root")?,
            fields: at.each("fields", Field::read)?,
        })
    }
}

// A field of a body under its path, `/*/owner/name`, with `*` for
// an array's items, and its types joined, `null|string`.
#[derive(Clone)]
pub struct Field {
    pub path: String,
    pub kind: String,
    pub required: bool,
}

impl Field {
    fn read(at: &At<'_>) -> Result<Self, String> {
        Ok(Self {
            path: at.text("path")?,
            kind: at.text("type")?,
            required: at.flag("required"),
        })
    }
}

// A value of the recording and where it sits, `scenarios[0].steps[2]`, for
// a refusal to name.
struct At<'v> {
    value: &'v Value,
    path: String,
}

impl At<'_> {
    fn at(&self, key: &str) -> String {
        if self.path.is_empty() { key.to_owned() } else { format!("{}.{key}", self.path) }
    }

    fn lacks(&self, key: &str, what: &str) -> String {
        format!("`{}` is not {what}", self.at(key))
    }

    fn text(&self, key: &str) -> Result<String, String> {
        self.optional(key).ok_or_else(|| self.lacks(key, "a string"))
    }

    fn optional(&self, key: &str) -> Option<String> {
        self.value.get(key)?.as_str().map(str::to_owned)
    }

    fn status(&self, key: &str) -> Result<u16, String> {
        let status = self.value.get(key).and_then(Value::as_u64);
        status
            .and_then(|status| u16::try_from(status).ok())
            .ok_or_else(|| self.lacks(key, "a status"))
    }

    fn count(&self, key: &str) -> u64 {
        self.value.get(key).and_then(Value::as_u64).unwrap_or_default()
    }

    // A flag the recorder always writes reads as set where a hand-made
    // recording leaves it out: a step in scope, a field required.
    fn flag(&self, key: &str) -> bool {
        self.value.get(key).and_then(Value::as_bool).unwrap_or(true)
    }

    fn texts(&self, key: &str) -> Vec<String> {
        let items = self.value.get(key).and_then(Value::as_array);
        items.into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
    }

    fn child(&self, key: &str) -> Option<Self> {
        let value = self.value.get(key).filter(|value| value.is_object())?;
        Some(Self {
            value,
            path: self.at(key),
        })
    }

    fn each<T>(
        &self, key: &str, read: impl Fn(&Self) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        let items = match self.value.get(key) {
            None | Some(Value::Null) => return Ok(Vec::new()),
            Some(Value::Array(items)) => items,
            Some(_) => return Err(self.lacks(key, "a list")),
        };
        let path = self.at(key);
        let each = items.iter().enumerate();
        each.map(|(index, value)| {
            read(&At {
                value,
                path: format!("{path}[{index}]"),
            })
        })
        .collect()
    }
}
