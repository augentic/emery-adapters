//! Renders the files a scaffold writes: the stem's manifest and entry, the part, and its tests.

mod item;

use std::fmt::Write as _;

use emery_sdk::Route;

use self::item::{
    BODY_WIDTH, Call, Chain, Const, Consts, Doc, Enum, Expr, Fence, Field, Fn, Impl, Item, Mod,
    Source, Struct, Uses, Variant, Vis, block, width,
};
pub use self::item::{MAX_WIDTH, TAB, pad};
use super::gate::Gating;
use super::lists::{Place, insert};
use super::names::{escape, flat, snake};
use super::reference::Gate;
use super::settings::Settings;
use super::stem::{Act, Consumer, Function, Handler, Kind, Stated, Stem, Test, Type};
use super::trigger;
use super::types::{Body, DefaultFn, LaidField, LaidVariant};
use crate::layout::STEM_DEPENDENCIES;
use crate::syntax;

// Identifiers `render_module` and `render_tests` import or declare, reserved
// before naming a part's own items.
pub const RESERVED_MODULE_VALUES: &[&str] =
    &["handlers", "get", "post", "put", "patch", "delete", "load"];

pub const RESERVED_TEST_VALUES: &[&str] =
    &["backends", "boot", "call", "send", "deliver", "support"];

pub const RESERVED_TYPES: &[&str] = &[
    "Backends",
    "Bytes",
    "Context",
    "Delivery",
    "Deployment",
    "Deserialize",
    "Error",
    "Handlers",
    "HeaderMap",
    "IntoResponse",
    "Json",
    "Metadata",
    "Path",
    "Provides",
    "Query",
    "Request",
    "Response",
    "Result",
    "Router",
    "Runtime",
    "Serialize",
    "Settings",
    "StatusCode",
    "Value",
    "WasiHttp",
];

const DERIVES: &str = "Debug, Clone, PartialEq, Eq, Serialize, Deserialize";

// The derives of a type a float reaches, which `Eq` cannot hold.
const DERIVES_WITHOUT_EQ: &str = "Debug, Clone, PartialEq, Serialize, Deserialize";

// The value a seeded setting holds until the turn fills it.
const PLACEHOLDER: &str = "<value>";

// The laid gate's body block, which the turn's edit replaces.
pub fn gate_stub(gate: &Gate) -> String {
    render_block(gate_stub_lines(gate))
}

fn gate_stub_lines(gate: &Gate) -> Vec<String> {
    let mut lines = vec!["let _ = headers;".to_owned()];
    lines.extend(marker_lines(&gate.marker()));
    lines
}

// Relative to the stem's crate directory.
pub fn data_file(reader: &str) -> String {
    format!("data/{reader}.json")
}

pub fn dependency_line(name: &str) -> String {
    format!("{name}.workspace = true")
}

pub fn topic_constant(constant: &str, topic: &str) -> String {
    let topic = escape(topic);
    render_item(Consts::new([Const::new(constant, "&str", format!("\"{topic}\""))
        .docs([format!("The `{topic}` topic.")])
        .vis(Vis::Pub)]))
}

// Borrows unused bindings so the scaffold passes clippy before the turn replaces the block.
pub fn stub(names: &[&str], marker: &str) -> String {
    render_block(stub_lines(names, marker))
}

fn stub_lines(names: &[&str], marker: &str) -> Vec<String> {
    let borrow = match names {
        [] => return marker_lines(marker),
        [one] => format!("let _ = &{one};"),
        several => {
            let borrowed: Vec<String> = several.iter().map(|name| format!("&{name}")).collect();
            format!("let _ = ({});", borrowed.join(", "))
        }
    };
    let mut lines = vec![borrow];
    lines.extend(marker_lines(marker));
    lines
}

fn marker_lines(marker: &str) -> Vec<String> {
    Expr::Macro(Call::new("todo!", [format!("\"{}\"", escape(marker))])).tail(0)
}

fn render_block(lines: Vec<String>) -> String {
    block(lines).collect::<Vec<_>>().join("\n")
}

fn render_item(item: impl Into<Item>) -> String {
    let mut source = Source::default();
    source.push(item);
    source.render().trim_end().to_owned()
}

pub fn fenced(lang: &str, text: &str) -> String {
    let fence = Fence::around(text);
    format!("{fence}{lang}\n{}\n{fence}\n", text.trim_end_matches('\n'))
}

pub struct ExtendedModule {
    pub text: String,
    pub unanchored: Vec<String>,
}

#[derive(Default)]
struct RouteActs {
    with_body: bool,
    with_gate: bool,
}

#[derive(Default)]
struct TestActs {
    routes: Option<RouteActs>,
    delivering: bool,
}

impl TestActs {
    const fn sending(&self) -> bool {
        self.routes.is_some()
    }

    fn imports(&self) -> Uses {
        let mut uses = Uses::default();
        let mut host = vec!["Backends"];
        if let Some(routes) = &self.routes {
            let mut headers = Vec::new();
            if routes.with_gate {
                headers.push("AUTHORIZATION");
            }
            if routes.with_body {
                headers.push("CONTENT_TYPE");
            }
            uses.add("axum::http::header", &headers);
            uses.add("axum::http", &["Request", "StatusCode"]);
            uses.add("bytes", &["Bytes"]);
            uses.add("omnia", &["Provides", "Runtime"]);
            uses.add("omnia_wasi_http", &["WasiHttp"]);
            uses.add("serde_json", &["Value"]);
            host.push("send");
        }
        if self.delivering {
            uses.add("common", &["topic"]);
            host.push("deliver");
        }
        uses.add("omnia_test::host", &host);
        if self.sending() || self.delivering {
            uses.add("support", &["boot"]);
        }
        uses
    }
}

impl Stem {
    pub fn render(&self, kind: Kind) -> String {
        match kind {
            Kind::Manifest => self.render_manifest(),
            Kind::Harness(harness) => harness.render(self.member()),
            Kind::Entry => self.render_entry(),
            Kind::Module => self.render_module(),
            Kind::Tests => self.render_tests(),
        }
    }

    fn render_manifest(&self) -> String {
        let mut dependencies: Vec<String> =
            STEM_DEPENDENCIES.iter().copied().map(dependency_line).collect();
        dependencies.extend(self.dependencies());
        dependencies.sort_by(|a, b| dependency_name(a).cmp(dependency_name(b)));
        format!("{}\n{}\n", self.member().manifest_header(), dependencies.join("\n"))
    }

    fn render_entry(&self) -> String {
        let mut source = Source::default();
        source.push(Doc::new([
            format!("# {}", self.name()),
            String::new(),
            format!("The `{}` stem.", self.name()),
        ]));
        source.push(Mod::new(&self.part).vis(Vis::Pub));
        let mut uses = Uses::default();
        uses.add("omnia_sdk", &["Handlers"]);
        source.push(uses);
        source.push(
            Fn::new("handlers")
                .docs(["The stem's handlers, merged onto the root router."])
                .vis(Vis::Pub)
                .returns("Handlers")
                .body(["Handlers::from([])"]),
        );
        let text = source.render();
        if !self.registers() {
            return text;
        }
        let line = format!("{}::handlers()", self.part);
        insert(&text, &line, Place::HandlerList).unwrap_or(text)
    }

    fn render_module(&self) -> String {
        let mut source = Source::default();
        source.push(Doc::new(self.doc.iter().cloned()));
        let uses = self.imports();
        if !uses.is_empty() {
            source.push(uses);
        }
        if !self.handlers.is_empty() {
            source.push(self.path_consts().comment("The paths the part serves."));
        }
        if self.registers() {
            source.push(self.handlers_fn());
        }
        self.push_module_items(&mut source);
        source.render()
    }

    fn render_tests(&self) -> String {
        let acts = self.test_acts();
        let mut source = Source::default();
        source.push(Doc::new([format!(
            "The acceptance scenarios of the `{}` part of the `{}` stem, over the host backends.",
            self.part,
            self.name()
        )]));
        source.push(Mod::new("support"));
        source.push(acts.imports());
        source.push(backends(&self.seeded()));
        if acts.sending() {
            source.push(call());
        }
        self.push_tests(&mut source);
        source.render()
    }

    fn imports(&self) -> Uses {
        let routed = !self.handlers.is_empty();
        let consuming = !self.consumers.is_empty();
        let mut uses = Uses::default();
        if self.types.iter().any(|design_type| design_type.body.uses_map()) {
            uses.add("std::collections", &["BTreeMap"]);
        }
        let laying = self.laid_gate().is_some();
        if routed {
            uses.add("axum", &["Json"]);
            if self.handlers.iter().any(|handler| !handler.params.is_empty()) {
                uses.add("axum::extract", &["Path"]);
            }
            let mut http = Vec::new();
            if self.handlers.iter().any(|handler| handler.gated) || laying {
                http.push("HeaderMap");
            }
            if self.handlers.iter().any(|handler| handler.status) || laying {
                http.push("StatusCode");
            }
            uses.add("axum::http", &http);
            if laying {
                uses.add("axum::response", &["IntoResponse", "Response"]);
            }
            let methods: Vec<&str> = self
                .handlers
                .iter()
                .map(|handler| trigger::method_fn(&handler.route.method))
                .collect();
            uses.add("axum::routing", &methods);
        }
        if consuming {
            uses.add("common", &["topic"]);
        }
        if let Some(path) = self.gating.as_ref().and_then(Gating::imported) {
            uses.add(path, &[Gate::ERROR, Gate::FN]);
        }
        let tabled = self.types.iter().any(|design_type| design_type.body.is_table());
        let returns_sdk_result = self.handlers.iter().any(|handler| !handler.gated)
            || consuming
            || tabled
            || !self.functions.is_empty();
        let has_settings =
            self.settings.is_some() || self.laid_gate().is_some_and(|gate| gate.settings.is_some());
        let mut sdk = Vec::new();
        if tabled {
            sdk.push("Error");
        }
        if routed || consuming {
            sdk.push("Handlers");
        }
        if returns_sdk_result {
            sdk.push("Result");
        }
        if has_settings {
            sdk.push("Settings");
        }
        uses.add("omnia_sdk", &sdk);
        let deserializing = consuming
            || !self.types.is_empty()
            || self.handlers.iter().any(|handler| handler.input.is_some());
        let serializing = routed || !self.types.is_empty();
        let mut serde = Vec::new();
        if deserializing {
            serde.push("Deserialize");
        }
        if serializing {
            serde.push("Serialize");
        }
        uses.add("serde", &serde);
        uses
    }

    fn path_consts(&self) -> Consts {
        Consts::new(self.paths.iter().map(|entry| {
            Const::new(&entry.constant, "&str", format!("\"{}\"", escape(&entry.path)))
                .vis(Vis::Crate)
        }))
    }

    fn registrations(&self) -> impl Iterator<Item = Call> {
        self.handlers
            .iter()
            .map(Handler::registration)
            .chain(self.consumers.iter().map(Consumer::registration))
    }

    fn handlers_fn(&self) -> Fn {
        Fn::new("handlers")
            .vis(Vis::Crate)
            .returns("Handlers")
            .body(Chain::new("Handlers::new()", self.registrations()).tail(0))
    }

    fn push_module_items(&self, source: &mut Source) {
        if let Some(settings) = &self.settings {
            source.push(settings.render("part"));
        }
        if let Some(gate) = self.laid_gate() {
            gate.render(source);
        }
        for design_type in &self.types {
            design_type.render(source);
        }
        for handler in &self.handlers {
            handler.render(source);
        }
        for consumer in &self.consumers {
            consumer.render(source);
        }
        for function in &self.functions {
            source.push(function.render());
        }
    }

    fn push_tests(&self, source: &mut Source) {
        for test in &self.scenarios {
            source.push(
                test.render(self)
                    .comments(test.steps())
                    .attr("#[tokio::test]")
                    .attr(test.ignored()),
            );
        }
    }

    fn test_acts(&self) -> TestActs {
        let mut acts = TestActs::default();
        for test in &self.scenarios {
            match &test.act {
                Act::Route(route) => {
                    let routes = acts.routes.get_or_insert_default();
                    routes.with_body |= self.sends_body(route);
                    routes.with_gate |= self.gates(route);
                }
                Act::Topic(_) => acts.delivering = true,
                Act::Call => {}
            }
        }
        acts
    }

    pub fn extend_module(&self, text: &str) -> ExtendedModule {
        let parsed = syntax::parse(text).ok();
        let mut next = text.to_owned();
        let mut unanchored = Vec::new();
        let calls: Vec<String> = self.registrations().map(|call| call.inline()).collect();
        if !calls.is_empty() && self.held_fn("handlers") {
            if let Some(at) =
                parsed.as_ref().and_then(|file| syntax::chain_end(text, file, "handlers"))
            {
                next.insert_str(at, &calls.concat());
            } else {
                for call in calls {
                    unanchored.push(format!("`{call}` in `handlers()` of `{}`", self.module.path));
                }
            }
        }

        let uses = missing_uses(self.imports(), parsed.as_ref());
        insert_uses(&mut next, uses, parsed.as_ref());

        let mut appended = Source::default();
        if !self.paths.is_empty() {
            appended.push(self.path_consts());
        }
        if self.registers() && !self.held_fn("handlers") {
            appended.push(self.handlers_fn());
        }
        self.push_module_items(&mut appended);
        append_source(&mut next, &appended);
        ExtendedModule {
            text: next,
            unanchored,
        }
    }

    pub fn extend_tests(&self, text: &str) -> String {
        if self.scenarios.is_empty() {
            return text.to_owned();
        }
        let acts = self.test_acts();
        let parsed = syntax::parse(text).ok();
        let mut next = text.to_owned();
        let uses = missing_uses(acts.imports(), parsed.as_ref());
        insert_uses(&mut next, uses, parsed.as_ref());
        ensure_support_mod(&mut next, parsed.as_ref());

        let mut appended = Source::default();
        if !self.held_fn("backends") {
            appended.push(backends(&self.seeded()));
        }
        if acts.sending() && !self.held_fn("call") {
            appended.push(call());
        }
        self.push_tests(&mut appended);
        append_source(&mut next, &appended);
        next
    }
}

// Crate name before `.workspace` or ` =` on a `[dependencies]` line.
fn dependency_name(line: &str) -> &str {
    line.split(['.', ' ', '=']).next().unwrap_or(line)
}

fn backends(keys: &[&str]) -> Fn {
    let item = Fn::new("backends").asynchronous().returns("Backends");
    if keys.is_empty() {
        return item
            .comments([
                "The backends every scenario starts from: set a setting or a double on them in \
                 the arrangement.",
            ])
            .body(["Backends::defaults().await"]);
    }
    let seeds: Vec<String> =
        keys.iter().map(|key| format!("(\"{}\", \"{PLACEHOLDER}\")", escape(key))).collect();
    let inline = format!("[{}]", seeds.join(", "));
    let joined = format!("Backends::defaults().await.config({inline})");
    let body = if width(&joined) <= BODY_WIDTH {
        vec![joined]
    } else {
        let mut lines = seeded(&seeds, &inline);
        lines.push("Backends::defaults().await.config(settings)".to_owned());
        lines
    };
    item.comments([
        "The backends every scenario starts from, the part's settings seeded: give each its",
        "value for the scenarios, and set a double on the backends in the arrangement.",
    ])
    .body(body)
}

// `let settings = [..];` as the formatter lays an array: on one line where
// it fits, beneath the binding where it fits there, else one seed per line.
fn seeded(seeds: &[String], inline: &str) -> Vec<String> {
    let joined = format!("let settings = {inline};");
    if width(&joined) <= BODY_WIDTH {
        return vec![joined];
    }
    if TAB + width(inline) < BODY_WIDTH {
        return vec!["let settings =".to_owned(), format!("{}{inline};", pad(TAB))];
    }
    let mut lines = vec!["let settings = [".to_owned()];
    lines.extend(seeds.iter().map(|seed| format!("{}{seed},", pad(TAB))));
    lines.push("];".to_owned());
    lines
}

fn call() -> Fn {
    Fn::new("call")
        .comments([
            "One request through the stem's component, answered as its status and its body as \
             JSON:",
            "`Value::Null` for an empty body, the text as a `Value::String` where it is not JSON.",
        ])
        .asynchronous()
        .generics("<B: Provides<WasiHttp>>")
        .params(["runtime: &Runtime<B>", "request: Request<Bytes>"])
        .returns("(StatusCode, Value)")
        .body([
            "let response = send(runtime, request).await.expect(\"request served\");",
            "let status = response.status();",
            "let body = response.into_body();",
            "let body = if body.is_empty() {",
            "    Value::Null",
            "} else {",
            "    serde_json::from_slice(&body)",
            "        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()))",
            "};",
            "(status, body)",
        ])
}

fn missing_uses(mut uses: Uses, file: Option<&syn::File>) -> Uses {
    if let Some(mentions) = file.map(syntax::Mentions::of) {
        uses.retain(|path, name| {
            let ident = name.split_whitespace().next().unwrap_or(name);
            let tail = [path.rsplit("::").next().unwrap_or(path), ident];
            !(mentions.path_ends(&tail) || mentions.contains(ident))
        });
    }
    uses
}

fn insert_uses(text: &mut String, uses: Uses, file: Option<&syn::File>) {
    if uses.is_empty() {
        return;
    }
    let rendered = render_item(uses);
    let lines: Vec<&str> = text.lines().collect();
    if let Some(last) = file
        .and_then(syntax::last_use_line)
        .and_then(|line| line.checked_sub(1))
        .or_else(|| lines.iter().rposition(|line| line.starts_with("use ")))
    {
        *text = insert_lines(lines, last, &[&rendered]);
        return;
    }
    insert_section(text, &["mod ", "//!"], &rendered);
}

fn ensure_support_mod(text: &mut String, file: Option<&syn::File>) {
    let declared = file.map_or_else(
        || text.lines().any(|line| line.trim() == "mod support;"),
        |file| syntax::mods(file).iter().any(|name| name == "support"),
    );
    if !declared {
        insert_section(text, &["//!"], "mod support;");
    }
}

fn insert_section(text: &mut String, after_prefixes: &[&str], block: &str) {
    let lines: Vec<&str> = text.lines().collect();
    if let Some(last) = after_prefixes
        .iter()
        .find_map(|prefix| lines.iter().rposition(|line| line.starts_with(prefix)))
    {
        *text = insert_lines(lines, last, &["", block]);
    } else {
        *text = format!("{block}\n\n{text}");
    }
}

fn insert_lines<'a>(mut lines: Vec<&'a str>, after: usize, inserted: &[&'a str]) -> String {
    let at = after + 1;
    lines.splice(at..at, inserted.iter().copied());
    format!("{}\n", lines.join("\n"))
}

fn append_source(text: &mut String, appended: &Source) {
    let rendered = appended.render();
    if rendered.is_empty() {
        return;
    }
    let trimmed = text.trim_end();
    if trimmed.is_empty() {
        *text = rendered;
    } else {
        *text = format!("{trimmed}\n\n{rendered}");
    }
}

impl Handler {
    fn registration(&self) -> Call {
        let service = Call::new(trigger::method_fn(&self.route.method), [self.name.as_str()]);
        Call::new(".route", [Expr::from(self.constant.as_str()), service.into()])
    }

    fn render(&self, source: &mut Source) {
        let route = escape(&format!("{} {}", self.route.method, self.route.path));
        if let Some(input) = &self.input {
            source.push(
                Struct::new(input)
                    .docs([format!("The input of `{route}`.")])
                    .attr("#[derive(Debug, Deserialize)]")
                    .vis(Vis::Pub),
            );
        }
        source.push(
            Struct::new(&self.output)
                .docs([format!("The output of `{route}`.")])
                .attr("#[derive(Debug, Serialize)]")
                .vis(Vis::Pub),
        );
        let mut params = Vec::new();
        if self.gated {
            params.push("headers: HeaderMap".to_owned());
        }
        match self.params.as_slice() {
            [] => {}
            [one] => params.push(format!("Path({}): Path<String>", one.field)),
            several => {
                let fields: Vec<&str> = several.iter().map(|param| param.field.as_str()).collect();
                let types = vec!["String"; several.len()];
                params.push(format!("Path(({})): Path<({})>", fields.join(", "), types.join(", ")));
            }
        }
        if let Some(input) = &self.input {
            params.push(format!("Json(input): Json<{input}>"));
        }
        let answered = if self.status {
            format!("(StatusCode, Json<{}>)", self.output)
        } else {
            format!("Json<{}>", self.output)
        };
        let returns = if self.gated {
            format!("std::result::Result<{answered}, {}>", Gate::ERROR)
        } else {
            format!("Result<{answered}>")
        };
        let mut body = Vec::new();
        if self.gated {
            body.push(format!("{}(&headers).await?;", Gate::FN));
        }
        body.extend(stub_lines(&self.borrowed(), &self.marker));
        source.push(
            Fn::new(&self.name)
                .comments(stated(&self.stated))
                .vis(Vis::Crate)
                .asynchronous()
                .params(params)
                .returns(returns)
                .body(body),
        );
    }
}

fn stated(stated: &[Stated]) -> Vec<String> {
    stated
        .iter()
        .map(|stated| format!("{} {}: {}", stated.id, stated.subject, stated.statement))
        .collect()
}

impl Gate {
    fn render(&self, source: &mut Source) {
        if let Some(settings) = &self.settings {
            source.push(settings.render("gate"));
        }
        source.push(
            Enum::new(Self::ERROR)
                .docs([format!("Why the gate under `{}` refused a request.", escape(&self.prefix))])
                .attr("#[derive(Debug, thiserror::Error)]")
                .vis(Vis::Pub)
                .variants([
                    Variant::new("Unauthorized")
                        .docs(["The request carried no accepted credential."])
                        .attrs([format!("#[error(\"{}\")]", escape(&self.code))]),
                    Variant::new("Host")
                        .docs(["The settings or a capability failed."])
                        .attrs(["#[error(transparent)]"])
                        .payload("#[from] omnia_sdk::Error"),
                ]),
        );
        source.push(Impl::new(format!("impl From<anyhow::Error> for {}", Self::ERROR)).body([
            "fn from(error: anyhow::Error) -> Self {",
            "    Self::Host(error.into())",
            "}",
        ]));
        source.push(Impl::new(format!("impl IntoResponse for {}", Self::ERROR)).body([
            "fn into_response(self) -> Response {".to_owned(),
            "    match self {".to_owned(),
            "        Self::Unauthorized => {".to_owned(),
            format!(
                "            let body = serde_json::json!({{ \"error\": \"{}\" }});",
                escape(&self.code)
            ),
            "            (StatusCode::UNAUTHORIZED, Json(body)).into_response()".to_owned(),
            "        }".to_owned(),
            "        Self::Host(inner) => inner.into_response(),".to_owned(),
            "    }".to_owned(),
            "}".to_owned(),
        ]));
        source.push(self.signature().docs([
            format!(
                "The gate every route under `{}` passes first, as the design's rules state it.",
                escape(&self.prefix)
            ),
            String::new(),
            "# Errors".to_owned(),
            String::new(),
            format!(
                "[`{}::Unauthorized`] where the request carries no accepted credential.",
                Self::ERROR
            ),
        ]));
    }

    fn signature(&self) -> Fn {
        Fn::new(Self::FN)
            .vis(Vis::Pub)
            .asynchronous()
            .params(["headers: &HeaderMap"])
            .returns(format!("std::result::Result<(), {}>", Self::ERROR))
            .body(gate_stub_lines(self))
    }
}

impl Consumer {
    fn registration(&self) -> Call {
        Call::new(".topic", [format!("topic::{}", self.constant), self.name.clone()])
    }

    fn render(&self, source: &mut Source) {
        source.push(
            Struct::new(&self.input)
                .docs([format!("A delivery of `{}`.", escape(&self.topic))])
                .attr("#[derive(Debug, Deserialize)]")
                .vis(Vis::Pub),
        );
        source.push(
            Fn::new(&self.name)
                .comments(stated(&self.stated))
                .vis(Vis::Crate)
                .asynchronous()
                .params([format!("input: {}", self.input)])
                .returns("Result<()>")
                .body(stub_lines(&["input"], &self.marker)),
        );
    }
}

impl Function {
    // Includes the signature so the turn can choose parameters and return type.
    pub fn block(&self) -> String {
        render_item(self.signature())
    }

    fn render(&self) -> Fn {
        self.signature().comments(stated(std::slice::from_ref(&self.stated))).docs([
            format!("The behaviour `{}` states.", self.stated.subject),
            String::new(),
            "# Errors".to_owned(),
            String::new(),
            "As the requirement states.".to_owned(),
        ])
    }

    fn signature(&self) -> Fn {
        Fn::new(&self.name).vis(Vis::Pub).returns("Result<()>").body(marker_lines(&self.marker))
    }
}

impl Settings {
    fn render(&self, reader: &str) -> Struct {
        let keys: Vec<String> = self.keys().map(|key| format!("`{key}`")).collect();
        let fields = self.fields.iter().map(|field| {
            Field::new(&field.name, "String").attrs(
                field.explicit.then(|| format!("#[setting(key = \"{}\")]", escape(&field.key))),
            )
        });
        Struct::new(&self.name)
            .comments([format!("The settings the {reader} reads: {}.", keys.join(", "))])
            .attr("#[derive(Debug, Settings)]")
            .attrs(self.prefix.as_ref().map(|prefix| format!("#[setting(prefix = \"{prefix}\")]")))
            .vis(Vis::Crate)
            .fields(fields)
    }
}

impl Type {
    fn render(&self, source: &mut Source) {
        let name = self.name.as_str();
        match &self.body {
            Body::Table { element, .. } => self.render_table(element, source),
            Body::Struct {
                generics,
                attrs,
                fields,
                defaults,
                eq,
                ..
            } => {
                let derives = if *eq { DERIVES } else { DERIVES_WITHOUT_EQ };
                source.push(
                    Struct::new(name)
                        .docs(self.type_docs())
                        .attr(format!("#[derive({derives})]"))
                        .attrs(attrs)
                        .vis(Vis::Pub)
                        .generics(generics)
                        .fields(fields.iter().map(laid_field)),
                );
                for default in defaults {
                    source.push(default_fn(default));
                }
            }
            Body::Enum { variants, numeric } => {
                let mut docs = self.type_docs();
                if *numeric {
                    docs.push("");
                    docs.push(
                        "The source enumerates by number; the wire carries each variant's name \
                         here.",
                    );
                }
                source.push(
                    Enum::new(name)
                        .docs(docs)
                        .attr(format!("#[derive({DERIVES})]"))
                        .vis(Vis::Pub)
                        .variants(variants.iter().map(laid_variant)),
                );
            }
            Body::Marker { is_enum: true } => {
                source.push(
                    Enum::new(name)
                        .docs(self.type_docs())
                        .attr(format!("#[derive({DERIVES})]"))
                        .vis(Vis::Pub),
                );
            }
            Body::Marker { is_enum: false } => {
                source.push(
                    Struct::new(name)
                        .docs(self.type_docs())
                        .attr(format!("#[derive({DERIVES})]"))
                        .vis(Vis::Pub),
                );
            }
        }
    }

    fn type_docs(&self) -> Doc {
        let fence = Fence::around(&self.signature);
        let mut docs = Doc::new([
            format!("The design type `{}`.", self.key),
            String::new(),
            format!("{fence}text"),
        ]);
        for line in self.signature.lines() {
            docs.push(line.trim_end());
        }
        docs.push(fence.to_string());
        docs
    }

    fn render_table(&self, element: &str, source: &mut Source) {
        let first = self.signature.lines().next().unwrap_or_default().trim_end();
        let fence = Fence::around(first);
        let file = data_file(&self.name);
        let docs = Doc::new([
            format!("The design type `{}`, its rows the file `{file}`.", self.key),
            String::new(),
            format!("{fence}text"),
            first.to_owned(),
            fence.to_string(),
            String::new(),
            "# Errors".to_owned(),
            String::new(),
            format!("A row of the file that `{element}` does not read."),
        ]);
        source.push(
            Fn::new(&self.name)
                .docs(docs)
                .vis(Vis::Pub)
                .returns(format!("Result<Vec<{element}>>"))
                .body([
                    format!("serde_json::from_str(include_str!(\"../{file}\"))"),
                    format!(
                        "{}.map_err(|error| Error::server_error(\"data\", error.to_string()))",
                        pad(TAB)
                    ),
                ]),
        );
    }
}

fn laid_field(field: &LaidField) -> Field {
    Field::new(&field.name, &field.ty).docs(field.docs.clone()).attrs(&field.attrs).vis(Vis::Pub)
}

fn default_fn(default: &DefaultFn) -> Fn {
    let item = Fn::new(&default.name).returns(&default.ret).body([default.value.as_str()]);
    if default.constant { item.constant() } else { item }
}

fn laid_variant(variant: &LaidVariant) -> Variant {
    Variant::new(&variant.name).docs(variant.docs.clone()).attrs(&variant.attrs)
}

impl Test {
    // Includes `#[ignore]` so replacing the marker block enables the test.
    pub fn block(&self, stem: &Stem) -> String {
        render_item(self.render(stem).attr(self.ignored()))
    }

    fn render(&self, stem: &Stem) -> Fn {
        let mut body = self.act_lines(stem);
        body.extend(marker_lines(&self.marker));
        Fn::new(&self.name).asynchronous().body(body)
    }

    fn ignored(&self) -> String {
        format!("#[ignore = \"{}\"]", escape(&self.ignore))
    }

    fn steps(&self) -> Vec<String> {
        let mut lines =
            vec![format!("{} {}: {}", self.id, self.subject, flat(&self.scenario.name))];
        lines.extend(self.scenario.given.iter().map(|given| format!("  Given {}", flat(given))));
        lines.push(format!("  When {}", flat(&self.scenario.when)));
        lines.push(format!("  Then {}", flat(&self.scenario.then)));
        lines.extend(self.scenario.and.iter().map(|and| format!("  And {}", flat(and))));
        lines
    }

    fn act_lines(&self, stem: &Stem) -> Vec<String> {
        match &self.act {
            Act::Route(route) => route_act(route, stem),
            Act::Topic(topic) => topic_act(topic, stem),
            Act::Call => {
                vec!["let backends = backends().await;".to_owned(), "let _ = &backends;".to_owned()]
            }
        }
    }
}

fn route_act(route: &Route, stem: &Stem) -> Vec<String> {
    let mut lines = Vec::new();
    let mut format = String::new();
    for segment in route.path.split('/') {
        if let Some(name) = segment.strip_prefix('{').and_then(|rest| rest.strip_suffix('}')) {
            let wire = name.trim_start_matches('*');
            let field = snake(wire);
            let _ = write!(format, "{{{field}}}");
            lines.push(format!("let {field} = \"<{}>\";", escape(wire)));
        } else {
            format.push_str(segment);
        }
        format.push('/');
    }
    format.pop();
    let parameterized = !lines.is_empty();
    let gated = stem.gates(route);
    if gated {
        lines.push("let authorization = \"<authorization>\";".to_owned());
    }
    lines.push("let runtime = boot(backends().await).await;".to_owned());
    let target = if parameterized {
        Expr::Macro(Call::new("format!", [format!("\"{}\"", escape(&format))]))
    } else {
        Expr::from(format!("\"{}\"", escape(&route.path)))
    };
    let mut calls = Vec::new();
    if gated {
        calls.push(Call::new(".header", ["AUTHORIZATION", "authorization"]));
    }
    if stem.sends_body(route) {
        calls.push(Call::new(".header", ["CONTENT_TYPE", "\"application/json\""]));
        calls.push(Call::new(".body", ["Bytes::from(\"{}\")"]));
    } else {
        calls.push(Call::new(".body", ["Bytes::new()"]));
    }
    calls.push(Call::new(".expect", ["\"request\""]));
    let receiver = Call::new(format!("Request::{}", trigger::method_fn(&route.method)), [target]);
    lines.extend(Chain::new(receiver, calls).bound(0, "request"));
    lines.push("let (status, body) = call(&runtime, request).await;".to_owned());
    lines.push("runtime.shutdown();".to_owned());
    lines.push("let _ = (&status, &body);".to_owned());
    lines
}

fn topic_act(topic: &str, stem: &Stem) -> Vec<String> {
    let constant = stem
        .consumers
        .iter()
        .find(|consumer| consumer.topic == topic)
        .map_or("TOPIC", |consumer| consumer.constant.as_str());
    let delivery = Call::new(
        "deliver",
        ["&runtime".to_owned(), format!("topic::{constant}"), "b\"{}\"".to_owned()],
    );
    let mut lines = vec![
        "let backends = backends().await;".to_owned(),
        "let runtime = boot(backends.clone()).await;".to_owned(),
    ];
    lines.extend(Chain::new(delivery, []).awaited().bound(0, "outcome"));
    lines.push("runtime.shutdown();".to_owned());
    lines.push("let _ = (&backends, &outcome);".to_owned());
    lines
}
