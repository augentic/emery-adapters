//! Rejects empty cache misses on constant keys, `data` response wrappers, swallowed refusals, and refused skips.

use std::fmt;

use syn::visit::{self, Visit};
use syn::{
    Arm, Expr, ExprCall, ExprIf, ExprMethodCall, ExprReturn, Fields, ImplItemFn, Item, ItemFn,
    ItemStruct, Local, Macro, Pat, PatGuard, PatIdent, Path, Stmt, TraitItemFn,
};

use super::{Module, REFUSALS, Tree, derives, pat_leads};
use crate::layout;
use crate::scaffold::{Scaffold, Skip};
use crate::syntax::{self, path_ends};

impl Tree<'_> {
    pub fn empty_misses(&self) -> Option<String> {
        let mut lines: Vec<String> = self.modules.iter().flat_map(Module::empty_misses).collect();
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        lines.dedup();
        Some(format!(
            "a table read from the store under one key answers empty on a miss, so the table is \
             never loaded: on `Ok(None)` the function fetches the table from its upstream, as the \
             design spells the call, stores it under the same key with a TTL, and answers what it \
             fetched, never an empty collection; repair each read named through `edit_files`, \
             writing the fetch in the same function:\n{}",
            lines.join("\n")
        ))
    }

    pub fn response_wrappers(&self) -> Option<String> {
        let mut lines: Vec<String> = self
            .modules
            .iter()
            .filter(|module| !module.is_common())
            .flat_map(Module::response_wrappers)
            .collect();
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        Some(format!(
            "a struct wraps an HTTP response in a single `data` field, which is the source's \
             HTTP client property (`response.data`) and never a field on the wire: remove each \
             wrapper struct named through `edit_files` and deserialize `response.body()` \
             directly into the body's own shape, a top-level `Vec<T>` for a JSON array or a \
             struct with the body's fields at its root:\n{}",
            lines.join("\n")
        ))
    }

    pub fn swallowed_rejections(&self) -> Option<String> {
        let mut lines: Vec<String> =
            self.modules.iter().flat_map(Module::swallowed_rejections).collect();
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        Some(format!(
            "a delivery or a call the code refused is answered `Ok(())`, as processed, so the \
             refusal is lost: return the error with `?` — `bad_request!` for a validation or \
             timeliness rejection, `bad_gateway!` for an upstream that refused — and answer \
             `Ok(())` only for a valid message the rule filters out; repair each line named \
             through `edit_files`:\n{}",
            lines.join("\n")
        ))
    }

    // Held to stems of the build that consume a stream (laying a consumer or
    // having a part-level inbound stream in the design).
    pub fn refused_skips(&self, scaffold: &Scaffold) -> Option<String> {
        let skips = scaffold.skips();
        if skips.is_empty() {
            return None;
        }
        let mut lines = Vec::new();
        for stem in scaffold.stems() {
            let bound = scaffold.inbound().is_some_and(|inbound| inbound.stems.contains(stem));
            if !(scaffold.consumes(stem) || bound) {
                continue;
            }
            let own: Vec<&Skip> = skips.iter().filter(|skip| skip.stem == stem).collect();
            if own.is_empty() {
                continue;
            }
            let prefix = format!("crates/{}/src/", layout::crate_dir(stem));
            for module in self.modules.iter().filter(|module| module.path.starts_with(&prefix)) {
                lines.extend(module.refused_skips(&own));
            }
        }
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        Some(format!(
            "a requirement whose statement says the message produces no events is a skip, not a \
             refusal: the consumer answers `Ok(())` after its `tracing` counter event and \
             publishes nothing, since an `Err` is recorded by the host as a rejected delivery; \
             `Err` is the malformed or invalid delivery's alone, as the handlers reference shows \
             under \"A skipped message\"; repair each line named through `edit_files`:\n{}",
            lines.join("\n")
        ))
    }
}

const MARKER_LEAD: &str = "// REQ-";

struct MarkerRun {
    line: usize,
    ids: Vec<String>,
}

impl Module {
    fn swallowed_rejections(&self) -> Vec<String> {
        let mut swallowed = Swallowed {
            module: self,
            open: Vec::new(),
            lines: Vec::new(),
        };
        if let Some(file) = self.file() {
            swallowed.visit_file(file);
        }
        swallowed.lines
    }

    fn empty_misses(&self) -> Vec<String> {
        let mut functions = Functions {
            module: self,
            lines: Vec::new(),
        };
        if let Some(file) = self.file() {
            functions.visit_file(file);
        }
        functions.lines
    }

    fn response_wrappers(&self) -> Vec<String> {
        let mut wrappers = Wrappers {
            module: self,
            lines: Vec::new(),
        };
        if let Some(file) = self.file() {
            wrappers.visit_file(file);
        }
        wrappers.lines
    }

    // Runs that mix a skip with a non-skip requirement are left alone, since a
    // consumer that also rejects malformed messages constructs its refusal there.
    fn refused_skips(&self, skips: &[&Skip]) -> Vec<String> {
        let Some(file) = self.file() else { return Vec::new() };
        let runs = self.marker_runs();
        let mut starts: Vec<usize> = file
            .items
            .iter()
            .filter_map(|item| syntax::item_head(item).map(|head| head.line))
            .collect();
        starts.sort_unstable();
        let mut refusals = Refusals::default();
        refusals.visit_file(file);
        refusals.found.sort();
        let mut lines = Vec::new();
        for (at, run) in runs.iter().enumerate() {
            let subjects: Vec<&Skip> = run
                .ids
                .iter()
                .filter_map(|id| skips.iter().copied().find(|skip| skip.id == *id))
                .collect();
            if subjects.len() != run.ids.len() {
                continue;
            }

            // close the window at the next run or the following item
            let next_run = runs.get(at + 1).map(|next| next.line);
            let next_item = starts.iter().copied().filter(|&start| start > run.line).nth(1);
            let to = [next_run, next_item].into_iter().flatten().min().unwrap_or(usize::MAX);
            let Some(refusal) =
                refusals.found.iter().find(|refusal| refusal.line > run.line && refusal.line < to)
            else {
                continue;
            };
            let named = subjects
                .iter()
                .map(|skip| format!("{} {}", skip.id, skip.subject))
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(format!(
                "{}:{}: {named} answers a refusal (`{}`) where its statement says the \
                 message produces no events",
                self.path, refusal.line, refusal.what
            ));
        }
        lines
    }

    fn marker_runs(&self) -> Vec<MarkerRun> {
        let mut runs: Vec<MarkerRun> = Vec::new();
        let mut last: Option<usize> = None;
        for (index, line) in self.text.lines().enumerate() {
            let number = index + 1;
            let Some(rest) = line.trim_start().strip_prefix(MARKER_LEAD) else { continue };
            let id =
                format!("REQ-{}", rest.split(|ch: char| !ch.is_ascii_digit()).next().unwrap_or(""));
            match (last, runs.last_mut()) {
                (Some(previous), Some(run)) if previous + 1 == number => run.ids.push(id),
                _ => runs.push(MarkerRun {
                    line: number,
                    ids: vec![id],
                }),
            }
            last = Some(number);
        }
        runs
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Refusal {
    line: usize,
    what: String,
}

#[derive(Default)]
struct Refusals {
    found: Vec<Refusal>,
}

impl<'ast> Visit<'ast> for Refusals {
    fn visit_expr_call(&mut self, node: &'ast ExprCall) {
        if let Expr::Path(func) = &*node.func {
            let what = if path_ends(&func.path, &["Err"]) {
                Some("Err(..)".to_owned())
            } else {
                REFUSALS
                    .iter()
                    .find(|name| path_ends(&func.path, &["Error", name]))
                    .map(|name| format!("Error::{name}(..)"))
            };
            if let Some(what) = what {
                let line = syntax::head_line(&node.func).unwrap_or_default();
                self.found.push(Refusal { line, what });
            }
        }
        visit::visit_expr_call(self, node);
    }

    fn visit_macro(&mut self, node: &'ast Macro) {
        if let Some(segment) = node.path.segments.last()
            && REFUSALS.iter().any(|name| segment.ident == name)
        {
            self.found.push(Refusal {
                line: syntax::line(segment.ident.span()),
                what: format!("{}!", segment.ident),
            });
        }
        visit::visit_macro(self, node);
    }
}

// Tracks open error-catching blocks so an `Ok(())` inside nested catches reports each.
struct Swallowed<'m> {
    module: &'m Module,
    open: Vec<Catch>,
    lines: Vec<String>,
}

impl Swallowed<'_> {
    fn caught(&mut self, catch: Catch, body: impl FnOnce(&mut Self)) {
        self.open.push(catch);
        body(self);
        self.open.pop();
    }
}

impl<'ast> Visit<'ast> for Swallowed<'_> {
    fn visit_item(&mut self, node: &'ast Item) {
        let open = std::mem::take(&mut self.open);
        visit::visit_item(self, node);
        self.open = open;
    }

    fn visit_local(&mut self, node: &'ast Local) {
        let Some(init) = &node.init else { return };
        self.visit_expr(&init.expr);
        let Some((_, diverge)) = &init.diverge else { return };
        if let Some(catch) = Catch::from_local(node, &init.expr) {
            self.caught(catch, |this| this.visit_expr(diverge));
        } else {
            self.visit_expr(diverge);
        }
    }

    fn visit_expr_if(&mut self, node: &'ast ExprIf) {
        self.visit_expr(&node.cond);
        if let Some(catch) = Catch::from_if(node) {
            self.caught(catch, |this| this.visit_block(&node.then_branch));
        } else {
            self.visit_block(&node.then_branch);
        }
        if let Some((_, otherwise)) = &node.else_branch {
            self.visit_expr(otherwise);
        }
    }

    fn visit_arm(&mut self, node: &'ast Arm) {
        if let Some(catch) = Catch::from_arm(node) {
            self.caught(catch, |this| this.visit_expr(&node.body));
        } else {
            visit::visit_arm(self, node);
        }
    }

    fn visit_expr_call(&mut self, node: &'ast ExprCall) {
        if is_unit_ok(node) {
            let line = syntax::head_line(&node.func).unwrap_or_default();
            for catch in &self.open {
                let opener = if catch.line == line {
                    String::new()
                } else {
                    format!(" at line {}", catch.line)
                };
                self.lines.push(format!(
                    "{}:{line}: `Ok(())` answers the refusal the {}{opener} caught",
                    self.module.path, catch.kind
                ));
            }
        }
        visit::visit_expr_call(self, node);
    }
}

#[derive(Clone, Copy)]
enum CatchKind {
    LetOkElse,
    OkElse,
    IfLetErr,
    IsErr,
    ErrArm,
}

impl fmt::Display for CatchKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::LetOkElse => "`let Ok(..) = .. else` block",
            Self::OkElse => "`.ok() else` block",
            Self::IfLetErr => "`if let Err(..)` branch",
            Self::IsErr => "`is_err()` branch",
            Self::ErrArm => "`Err(..) =>` arm",
        })
    }
}

#[derive(Clone, Copy)]
struct Catch {
    kind: CatchKind,
    line: usize,
}

impl Catch {
    fn from_local(node: &Local, init: &Expr) -> Option<Self> {
        let kind = if pat_leads(&node.pat, "Ok") {
            CatchKind::LetOkElse
        } else if pat_leads(&node.pat, "Some") && calls(init, "ok") {
            CatchKind::OkElse
        } else {
            return None;
        };
        Some(Self {
            kind,
            line: syntax::line(node.let_token.span),
        })
    }

    fn from_if(node: &ExprIf) -> Option<Self> {
        let kind = match &*node.cond {
            Expr::Let(bound) if pat_leads(&bound.pat, "Err") => CatchKind::IfLetErr,
            Expr::Let(_) => return None,
            cond if calls(cond, "is_err") => CatchKind::IsErr,
            _ => return None,
        };
        Some(Self {
            kind,
            line: syntax::line(node.if_token.span),
        })
    }

    fn from_arm(node: &Arm) -> Option<Self> {
        pat_leads(&node.pat, "Err").then(|| Self {
            kind: CatchKind::ErrArm,
            line: pat_line(&node.pat)
                .unwrap_or_else(|| syntax::line(node.fat_arrow_token.spans[0])),
        })
    }
}

// Zero-argument method call anywhere inside `expr`.
fn calls(expr: &Expr, name: &str) -> bool {
    struct Calls<'n> {
        name: &'n str,
        found: bool,
    }

    impl<'ast> Visit<'ast> for Calls<'_> {
        fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
            self.found |= node.method == self.name && node.args.is_empty();
            visit::visit_expr_method_call(self, node);
        }
    }

    let mut calls = Calls { name, found: false };
    calls.visit_expr(expr);
    calls.found
}

fn pat_line(pat: &Pat) -> Option<usize> {
    match pat {
        Pat::TupleStruct(tuple) => {
            tuple.path.segments.first().map(|segment| syntax::line(segment.ident.span()))
        }
        Pat::Or(or) => or.cases.first().and_then(pat_line),
        Pat::Paren(paren) => Some(syntax::line(paren.paren_token.span.open())),
        Pat::Guard(guard) => pat_line(&guard.pat),
        _ => None,
    }
}

fn is_unit_ok(call: &ExprCall) -> bool {
    let Expr::Path(func) = &*call.func else { return false };
    path_ends(&func.path, &["Ok"])
        && call.args.len() == 1
        && matches!(call.args.first(), Some(Expr::Tuple(tuple)) if tuple.elems.is_empty())
}

struct Wrappers<'m> {
    module: &'m Module,
    lines: Vec<String>,
}

impl<'ast> Visit<'ast> for Wrappers<'_> {
    fn visit_item_struct(&mut self, node: &'ast ItemStruct) {
        let Fields::Named(fields) = &node.fields else { return };
        let data = fields.named.len() == 1
            && fields
                .named
                .first()
                .and_then(|field| field.ident.as_ref())
                .is_some_and(|ident| ident == "data");
        if data && derives(&node.attrs, "Deserialize") {
            self.lines.push(format!(
                "{}:{}: response wrapper struct `{}` wraps a single `data` field",
                self.module.path,
                syntax::line(node.struct_token.span),
                node.ident
            ));
        }
    }
}

// Each function body is checked on its own, nested functions included.
struct Functions<'m> {
    module: &'m Module,
    lines: Vec<String>,
}

impl Functions<'_> {
    fn body(&mut self, block: &syn::Block) {
        let mut misses = Misses {
            module: self.module,
            read: None,
            lines: Vec::new(),
        };
        misses.visit_block(block);
        self.lines.append(&mut misses.lines);
    }
}

impl<'ast> Visit<'ast> for Functions<'_> {
    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        self.body(&node.block);
        visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        self.body(&node.block);
        visit::visit_impl_item_fn(self, node);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast TraitItemFn) {
        if let Some(block) = &node.default {
            self.body(block);
        }
        visit::visit_trait_item_fn(self, node);
    }
}

// Tracks statements after a constant-keyed store read, skipping `Some(..)` /
// `Ok(Some(..))` hit branches and clearing at `let Some(..) = .. else` once the
// miss has diverged.
struct Misses<'m> {
    module: &'m Module,
    read: Option<usize>,
    lines: Vec<String>,
}

impl Misses<'_> {
    fn found(&mut self, line: usize, what: &str, spelling: &str) {
        let Some(read) = self.read else { return };
        self.lines.push(format!(
            "{}:{line}: {what} (`{spelling}`) after the read at line {read}",
            self.module.path
        ));
    }

    fn answered(&mut self, line: usize, spelling: &str) {
        self.found(line, "a miss answered as no entries", spelling);
    }

    fn defaulted(&mut self, line: usize, spelling: &str) {
        self.found(line, "a miss defaulted", spelling);
    }
}

impl<'ast> Visit<'ast> for Misses<'_> {
    fn visit_item(&mut self, _: &'ast Item) {}

    fn visit_stmt(&mut self, node: &'ast Stmt) {
        if self.read.is_some()
            && let Stmt::Expr(expr, _) = node
            && let Some(spelling) = empty_answer(expr)
        {
            self.answered(syntax::head_line(expr).unwrap_or_default(), &spelling);
            return;
        }
        visit::visit_stmt(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast ExprCall) {
        if let Some(line) = constant_keyed_read(node) {
            self.read = Some(line);
        }
        visit::visit_expr_call(self, node);
    }

    fn visit_expr_return(&mut self, node: &'ast ExprReturn) {
        if self.read.is_some()
            && let Some(spelling) = node.expr.as_deref().and_then(empty_answer)
        {
            self.answered(syntax::line(node.return_token.span), &format!("return {spelling}"));
            return;
        }
        visit::visit_expr_return(self, node);
    }

    // Visits the receiver first so `bucket.read(KEY).await?.unwrap_or_default()`
    // records the read before checking `.unwrap_or_default()`.
    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        visit::visit_expr_method_call(self, node);
        if let Some(line) = constant_keyed_method_read(node) {
            self.read = Some(line);
        }
        if self.read.is_some()
            && let Some(spelling) = defaulted(node)
        {
            self.defaulted(syntax::line(node.method.span()), spelling);
        }
    }

    fn visit_arm(&mut self, node: &'ast Arm) {
        if self.read.is_none() {
            return visit::visit_arm(self, node);
        }
        if is_hit(&node.pat) {
            return;
        }
        if pat_names(&node.pat, "None")
            && let Some(spelling) = empty_answer(&node.body)
        {
            let arrow = syntax::line(node.fat_arrow_token.spans[0]);
            let line = syntax::head_line(&node.body).unwrap_or(arrow);
            let spelled = if line == arrow { self.module.line(line) } else { &spelling };
            self.answered(line, spelled);
            return;
        }
        visit::visit_arm(self, node);
    }

    fn visit_expr_if(&mut self, node: &'ast ExprIf) {
        self.visit_expr(&node.cond);
        let hit =
            self.read.is_some() && matches!(&*node.cond, Expr::Let(bound) if is_hit(&bound.pat));
        if !hit {
            self.visit_block(&node.then_branch);
        }
        if let Some((_, otherwise)) = &node.else_branch {
            self.visit_expr(otherwise);
        }
    }

    fn visit_local(&mut self, node: &'ast Local) {
        let Some(init) = &node.init else { return };
        self.visit_expr(&init.expr);
        let Some((_, diverge)) = &init.diverge else { return };
        self.visit_expr(diverge);
        if pat_leads(&node.pat, "Some") {
            self.read = None;
        }
    }
}

// Store resource reads that return `None` on a miss.
const READS: &[(&str, &[&str])] = &[
    ("Bucket", &["read", "get_json", "get_json_entry"]),
    ("Collection", &["read", "get_json"]),
    ("Container", &["read"]),
];

fn constant_keyed_read(call: &ExprCall) -> Option<usize> {
    let Expr::Path(func) = &*call.func else { return None };
    let is_store_read = READS.iter().any(|&(resource, methods)| {
        methods.iter().any(|&method| path_ends(&func.path, &[resource, method]))
    });
    if !is_store_read || !call.args.iter().skip(1).any(is_constant_key) {
        return None;
    }
    syntax::head_line(&call.func)
}

fn constant_keyed_method_read(call: &ExprMethodCall) -> Option<usize> {
    let is_store_read =
        READS.iter().flat_map(|(_, methods)| *methods).any(|name| call.method == name);
    if !is_store_read || call.args.len() != 1 || !call.args.first().is_some_and(is_constant_key) {
        return None;
    }
    syntax::head_line(&call.receiver)
}

fn is_constant_key(mut key: &Expr) -> bool {
    while let Expr::Reference(reference) = key {
        key = &reference.expr;
    }
    let Expr::Path(key) = key else { return false };
    let Some(name) = key.path.segments.last().map(|segment| segment.ident.to_string()) else {
        return false;
    };
    name.chars().any(|ch| ch.is_ascii_uppercase())
        && name.chars().all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_')
}

fn is_hit(pat: &Pat) -> bool {
    if pat_leads(pat, "Some") {
        return true;
    }
    match pat {
        Pat::TupleStruct(tuple) if path_ends(&tuple.path, &["Ok"]) => {
            tuple.elems.len() == 1
                && tuple.elems.first().is_some_and(|inner| pat_leads(inner, "Some"))
        }
        Pat::Or(or) => or.cases.first().is_some_and(is_hit),
        Pat::Paren(paren) => is_hit(&paren.pat),
        _ => false,
    }
}

const NOTHING: &[(&[&str], &str)] = &[
    (&["Vec", "new"], "Vec::new()"),
    (&["HashMap", "new"], "HashMap::new()"),
    (&["BTreeMap", "new"], "BTreeMap::new()"),
    (&["HashSet", "new"], "HashSet::new()"),
    (&["BTreeSet", "new"], "BTreeSet::new()"),
    (&["Default", "default"], "Default::default()"),
];

const EMPTY_VEC: &str = "vec![]";

const DEFAULTED_WITH: &[(&[&str], &str)] = &[
    (&["Vec", "new"], ".unwrap_or_else(Vec::new)"),
    (&["HashMap", "new"], ".unwrap_or_else(HashMap::new)"),
    (&["Default", "default"], ".unwrap_or_else(Default::default)"),
];

fn empty_answer(expr: &Expr) -> Option<String> {
    if let Some(spelling) = nothing(expr) {
        return Some(spelling.to_owned());
    }
    let Expr::Call(call) = expr else { return None };
    let Expr::Path(func) = &*call.func else { return None };
    if !path_ends(&func.path, &["Ok"]) || call.args.len() != 1 {
        return None;
    }
    call.args.first().and_then(nothing).map(|spelling| format!("Ok({spelling})"))
}

fn nothing(expr: &Expr) -> Option<&'static str> {
    match expr {
        Expr::Call(call) if call.args.is_empty() => {
            let Expr::Path(func) = &*call.func else { return None };
            NOTHING
                .iter()
                .find(|(tail, _)| path_ends(&func.path, tail))
                .map(|(_, spelling)| *spelling)
        }
        Expr::Macro(mac) if path_ends(&mac.mac.path, &["vec"]) && mac.mac.tokens.is_empty() => {
            Some(EMPTY_VEC)
        }
        _ => None,
    }
}

fn defaulted(call: &ExprMethodCall) -> Option<&'static str> {
    let arg = match call.args.len() {
        0 => None,
        1 => call.args.first(),
        _ => return None,
    };
    if call.method == "unwrap_or_default" && arg.is_none() {
        return Some(".unwrap_or_default()");
    }
    if call.method == "unwrap_or_else"
        && let Some(Expr::Path(with)) = arg
    {
        return DEFAULTED_WITH
            .iter()
            .find(|(tail, _)| path_ends(&with.path, tail))
            .map(|(_, spelling)| *spelling);
    }
    if call.method == "unwrap_or"
        && let Some(with) = arg
        && nothing(with) == Some("Vec::new()")
    {
        return Some(".unwrap_or(Vec::new())");
    }
    None
}

// Matches `name` anywhere in `pat` (`None`, `Ok(None)`, `Some(..) | None`).
fn pat_names(pat: &Pat, name: &str) -> bool {
    struct Names<'n> {
        name: &'n str,
        found: bool,
    }

    impl<'ast> Visit<'ast> for Names<'_> {
        fn visit_pat_ident(&mut self, node: &'ast PatIdent) {
            self.found |= node.ident == self.name;
            visit::visit_pat_ident(self, node);
        }

        fn visit_path(&mut self, node: &'ast Path) {
            self.found |= path_ends(node, &[self.name]);
            visit::visit_path(self, node);
        }

        fn visit_pat_guard(&mut self, node: &'ast PatGuard) {
            self.visit_pat(&node.pat);
        }
    }

    let mut names = Names { name, found: false };
    names.visit_pat(pat);
    names.found
}
