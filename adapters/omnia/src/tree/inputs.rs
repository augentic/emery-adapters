//! Checks new prerequisites of a handler against the records that govern it.

use std::collections::{BTreeMap, BTreeSet};

use emery_sdk::Route;
use emery_sdk::spec::{Specification, When};
use syn::punctuated::Punctuated;
use syn::{BinOp, Expr, FnArg, Ident, Item, ItemFn, Pat, Stmt, Token, Type, UnOp};

use super::{Module, Tree, pat_leads, settings};
use crate::scaffold::{cited, sentences, texts_of};
use crate::syntax::{self, path_ends};

// A handler move is not a new prerequisite. Requiring the same input on a
// second route is, even if both routes share a handler.
#[derive(Default)]
pub struct Inputs(BTreeMap<Route, Handler>);

#[derive(Default)]
struct Handler {
    path: String,
    ids: BTreeSet<String>,
    headers: BTreeMap<String, usize>,
    // A successful load requires every non-optional field, even if only
    // one supplies the address. Keep them all for the standing comparison.
    required: BTreeSet<String>,
    address: Option<Address>,
}

struct Address {
    key: String,
    line: usize,
    suffix: String,
}

struct Record<'a> {
    text: &'a str,
    specific: bool,
}

impl Tree<'_> {
    pub fn inputs(&self) -> Inputs {
        let mut inputs = Inputs::default();
        for module in &self.modules {
            module.inputs(&mut inputs);
        }
        inputs
    }
}

impl Inputs {
    pub fn findings(&self, standing: &Self, specification: &Specification) -> Vec<String> {
        let mut findings = Vec::new();
        for (route, handler) in &self.0 {
            if handler.headers.is_empty() && handler.address.is_none() {
                continue;
            }
            let Some(records) = handler.records(specification) else { continue };
            let before = standing.0.get(route);
            let path = &handler.path;
            if let Some(address) = &handler.address
                && !before.is_some_and(|old| old.required.contains(&address.key))
                && address.replaces_fixed(&records)
            {
                findings.push(format!(
                    "{path}:{}: required setting `{}` replaces a fixed upstream address \
                     on {route}; use the stated address and remove the test seed",
                    address.line, address.key
                ));
            }
            for (name, line) in &handler.headers {
                if !before.is_some_and(|old| old.headers.contains_key(name))
                    && handler.additional_header(&records, name)
                {
                    findings.push(format!(
                        "{path}:{line}: required caller header `{name}` is not specified for {route}; \
                         remove that prerequisite from the handler and its tests. Leave unresolved \
                         permission [unknown] and the affected obligation out of `covered`"
                    ));
                }
            }
        }
        findings
    }
}

impl Handler {
    fn records<'s>(&'s self, specification: &'s Specification) -> Option<Vec<Record<'s>>> {
        let applies = |id: &String| {
            self.ids.contains(id)
                || (self.ids.is_empty()
                    && matches!(specification.requirements.as_slice(), [only] if only.id == *id))
        };
        let mut records: Vec<_> =
            texts_of(specification.requirements.iter().filter(|r| applies(&r.id)))
                .map(|text| Record { text, specific: true })
                .collect();
        if records.is_empty() {
            return None;
        }
        for decision in &specification.decisions {
            let words = [&decision.title, &decision.decision, &decision.context];
            let ids: Vec<_> = words.iter().flat_map(|text| cited(text)).collect();
            if ids.is_empty() || ids.iter().any(applies) {
                records.extend(words.map(|text| Record {
                    text,
                    specific: !ids.is_empty(),
                }));
            }
        }
        for contract in &specification.contracts {
            if !contract.requirements.is_empty() && !contract.requirements.iter().any(applies) {
                continue;
            }
            if !contract.is_example() {
                records.push(Record {
                    text: &contract.content,
                    specific: !contract.requirements.is_empty(),
                });
            } else if let Ok(Some(example)) = contract.example()
                && let When::Request(request) = example.when
            {
                // include only request headers, never response or upstream fixtures
                records.extend(
                    self.headers
                        .keys()
                        .filter(|name| {
                            request.headers.keys().any(|key| key.eq_ignore_ascii_case(name))
                        })
                        .map(|text| Record {
                            text,
                            specific: false,
                        }),
                );
            }
        }
        Some(records)
    }
}

impl Address {
    // A system-wide URL needs a matching literal path. A whole setting or
    // a suffix like `/{id}` alone could point to an unrelated service.
    fn replaces_fixed(&self, records: &[Record<'_>]) -> bool {
        let mut fixed = BTreeSet::new();
        let mut specific = false;
        for record in records {
            let text = record.text;
            if text
                .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
                .any(|word| word == self.key)
            {
                return false;
            }
            for sentence in sentences(text) {
                let clause = sentence.to_ascii_lowercase();
                let address = ["address", "endpoint", "url", "upstream", "uri", "host"]
                    .iter()
                    .any(|word| clause.contains(word));
                let variable = ["configur", "deployment", "setting", "environment", "[unknown]"]
                    .iter()
                    .any(|word| clause.contains(word));
                if address && variable {
                    return false;
                }
                for url in sentence
                    .split([' ', '\t', '`', '"', '\'', '(', ')', '<', '>'])
                    .filter(|word| word.starts_with("https://") || word.starts_with("http://"))
                {
                    if variable
                        || ["for example", "such as", "default", "sample"]
                            .iter()
                            .any(|word| clause.contains(word))
                        || text.contains("e.g.")
                    {
                        return false;
                    }
                    if address
                        || ["get ", "post ", "read ", "fetch ", "call "]
                            .iter()
                            .any(|word| clause.contains(word))
                    {
                        fixed.insert(url.trim_end_matches(['.', ';', ',']));
                        specific |= record.specific;
                    }
                }
            }
        }
        let path = self.suffix.split(['?', '#']).next().unwrap_or_default();
        let literal = path
            .split('/')
            .skip(1)
            .any(|part| !part.contains('{') && part.chars().any(|ch| ch.is_ascii_alphanumeric()));
        (specific || literal)
            && fixed.len() == 1
            && fixed.first().is_some_and(|url| template(url).ends_with(&self.suffix))
    }
}

fn template(url: &str) -> String {
    let mut parts = url.split('{');
    let mut path = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        path.push_str("{}");
        if let Some((_, rest)) = part.split_once('}') {
            path.push_str(rest);
        }
    }
    path
}

impl Handler {
    // Only challenge a second prerequisite beside a named, implemented gate.
    fn additional_header(&self, records: &[Record<'_>], name: &str) -> bool {
        let mut caller = false;
        for record in records {
            let text = record.text.to_ascii_lowercase();
            for clause in sentences(&text) {
                let inbound = clause.contains("caller")
                    || clause.contains("incoming")
                    || clause.contains("inbound")
                    || clause.contains("identif");
                if !inbound && (clause.contains("upstream") || clause.contains("outbound")) {
                    continue;
                }
                let mut tokens = clause
                    .split(|ch: char| !ch.is_ascii_alphanumeric() && !matches!(ch, '-' | '_'));
                if tokens.clone().any(|word| word == name) {
                    return false;
                }
                if clause.contains("header") && (inbound || clause.contains("request")) {
                    if clause.contains("[unknown]")
                        || !tokens.any(|word| self.headers.contains_key(word))
                    {
                        return false;
                    }
                    caller = true;
                }
            }
        }
        caller
    }
}

impl Module {
    fn inputs(&self, inputs: &mut Inputs) {
        let Some(file) = self.file() else { return };
        let Some(handlers) = self.fn_item("handlers") else { return };
        let lines: Vec<_> = self.text.lines().collect();
        for (route, handler) in routes(file, handlers) {
            let line = syntax::line(handler.sig.fn_token.span);
            let ids = lines[..line.saturating_sub(1)]
                .iter()
                .rev()
                .map(|line| line.trim_start())
                .take_while(|line| line.starts_with("//") || line.starts_with("#["))
                .flat_map(syntax::requirement_ids)
                .collect();
            let mut found = Handler {
                path: self.path.clone(),
                ids,
                ..Handler::default()
            };
            let mut headers = header_map(handler);
            for (index, stmt) in handler.block.stmts.iter().enumerate() {
                if let Some(param) = headers
                    && let Some((key, at)) = required_header(stmt, param)
                {
                    found.headers.entry(key).or_insert(at);
                }
                let Stmt::Local(local) = stmt else { continue };
                let Pat::Ident(binding) = &local.pat else { continue };
                if headers == Some(&binding.ident) {
                    headers = None;
                }
                let Some(init) = &local.init else { continue };
                let Some(settings) = loaded(file, &init.expr) else { continue };
                for (field, ty, key) in settings::keys(settings) {
                    if syntax::first_type_arg(ty, "Option").is_some() {
                        continue;
                    }
                    if let Some(suffix) =
                        upstream(&handler.block.stmts[index + 1..], &binding.ident, field)
                    {
                        found.address = Some(Address {
                            key: key.clone(),
                            line: syntax::line(local.let_token.span),
                            suffix,
                        });
                    }
                    found.required.insert(key);
                }
            }
            inputs.0.insert(route, found);
        }
    }
}

// Read the part's registrations, not the scaffold: the build chooses the
// entry point when no contract fixes one.
fn routes<'a>(file: &'a syn::File, handlers: &ItemFn) -> Vec<(Route, &'a ItemFn)> {
    let mut routes = Vec::new();
    let paths = syntax::Declared::of(file).paths;
    let Some(Stmt::Expr(expr, None)) = handlers.block.stmts.last() else { return routes };
    if !syntax::is_registration_chain(expr) {
        return routes;
    }
    let mut chain = expr;
    while let Expr::MethodCall(call) = chain {
        chain = &call.receiver;
        if call.method != "route" || call.args.len() != 2 {
            continue;
        }
        let path = match &call.args[0] {
            Expr::Path(path) => paths
                .iter()
                .find(|p| path.path.is_ident(p.constant.as_str()))
                .map(|p| p.path.clone()),
            expr => syntax::str_lit(expr).map(syn::LitStr::value),
        };
        let Some(path) = path else { continue };
        let Expr::Call(method) = &call.args[1] else { continue };
        if let Expr::Path(func) = &*method.func
            && let Some(verb) = func.path.segments.last()
            && let Ok(route) = Route::parse(&format!("{} {path}", verb.ident))
            && let Some(Expr::Path(arg)) = method.args.first()
            && let Some(name) = arg.path.get_ident()
            && let Some(handler) = syntax::fn_item(file, &name.to_string())
        {
            routes.push((route, handler));
        }
    }
    routes
}

fn loaded<'a>(file: &'a syn::File, expr: &Expr) -> Option<&'a syn::ItemStruct> {
    let Expr::Try(tried) = expr else { return None };
    let Expr::Await(awaited) = &*tried.expr else { return None };
    let Expr::Call(call) = &*awaited.base else { return None };
    let Expr::Path(path) = &*call.func else { return None };
    if path.path.segments.len() != 2 || !path_ends(&path.path, &["load"]) {
        return None;
    }
    let name = &path.path.segments.first()?.ident;
    file.items.iter().find_map(|item| match item {
        Item::Struct(node) if node.ident == *name => Some(node),
        _ => None,
    })
}

fn upstream(stmts: &[Stmt], binding: &Ident, field: &Ident) -> Option<String> {
    let mut urls = BTreeMap::new();
    let mut found = None;
    for stmt in stmts {
        let (local, expr) = match stmt {
            Stmt::Local(local) => {
                let Some(init) = &local.init else { continue };
                (Some(&local.pat), &*init.expr)
            }
            Stmt::Expr(expr, _) => (None, expr),
            _ => continue,
        };
        if let Some(url) = request_url(expr) {
            if found.is_some() {
                return None;
            }
            found = Some(match url {
                Expr::Path(p) => urls.get(p.path.get_ident()?).cloned()?,
                _ => base_url(url, binding, field)?,
            });
        }
        if let Some(Pat::Ident(var)) = local {
            if var.ident == *binding {
                break;
            }
            urls.remove(&var.ident);
            if var.mutability.is_none()
                && let Some(suffix) = base_url(expr, binding, field)
            {
                urls.insert(var.ident.clone(), suffix);
            }
        }
    }
    found
}

fn request_url(mut expr: &Expr) -> Option<&Expr> {
    loop {
        expr = match expr {
            Expr::Try(tried) => &tried.expr,
            Expr::Await(awaited) => &awaited.base,
            Expr::MethodCall(call) => &call.receiver,
            Expr::Call(call) => {
                let Expr::Path(func) = &*call.func else { return None };
                if path_ends(&func.path, &["http", "get"])
                    || path_ends(&func.path, &["http", "post"])
                {
                    return call.args.first();
                }
                return None;
            }
            _ => return None,
        };
    }
}

// Only the base of `format!("{}/...", settings.url)` is an address. A
// field interpolated into the path of a fixed URL is not.
fn base_url(expr: &Expr, binding: &Ident, field: &Ident) -> Option<String> {
    match expr {
        Expr::Field(access) => (matches!(&access.member, syn::Member::Named(name) if name == field)
            && matches!(&*access.base, Expr::Path(base) if base.path.is_ident(binding)))
        .then(String::new),
        Expr::Reference(reference) => base_url(&reference.expr, binding, field),
        Expr::MethodCall(call)
            if matches!(
                call.method.to_string().as_str(),
                "as_str" | "trim_end_matches" | "clone"
            ) =>
        {
            base_url(&call.receiver, binding, field)
        }
        Expr::Macro(mac) if mac.mac.path.is_ident("format") => {
            let args =
                mac.mac.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated).ok()?;
            let mut args = args.iter();
            let fmt = syntax::str_lit(args.next()?)?.value();
            let mut base = base_url(args.next()?, binding, field)?;
            base.push_str(&template(fmt.strip_prefix("{}")?));
            Some(base)
        }
        _ => None,
    }
}

fn header_map(handler: &ItemFn) -> Option<&Ident> {
    handler.sig.inputs.iter().find_map(|arg| {
        let FnArg::Typed(arg) = arg else { return None };
        let Pat::Ident(param) = &*arg.pat else { return None };
        let Type::Path(ty) = &*arg.ty else { return None };
        path_ends(&ty.path, &["HeaderMap"]).then_some(&param.ident)
    })
}

fn required_header(stmt: &Stmt, headers: &Ident) -> Option<(String, usize)> {
    let mut access = match stmt {
        Stmt::Local(local) => {
            let init = local.init.as_ref()?;
            if let Some((_, otherwise)) = &init.diverge {
                let Expr::Block(block) = &**otherwise else { return None };
                if !pat_leads(&local.pat, "Some") || !returns_error(&block.block) {
                    return None;
                }
                &*init.expr
            } else {
                propagated(&init.expr)?
            }
        }
        Stmt::Expr(Expr::If(branch), _) if returns_error(&branch.then_branch) => {
            match &*branch.cond {
                Expr::MethodCall(call) if call.method == "is_none" => &*call.receiver,
                Expr::Binary(test)
                    if matches!(test.op, BinOp::Ne(_))
                        && matches!(&*test.right, Expr::Call(call)
                        if matches!(&*call.func, Expr::Path(path) if path.path.is_ident("Some"))) =>
                {
                    &*test.left
                }
                Expr::Unary(not)
                    if matches!(not.op, UnOp::Not(_))
                        && matches!(&*not.expr, Expr::MethodCall(call) if call.method == "contains_key") =>
                {
                    &*not.expr
                }
                _ => return None,
            }
        }
        Stmt::Expr(expr, _) => propagated(expr)?,
        _ => return None,
    };
    while let Expr::MethodCall(call) = access
        && (call.method == "and_then" || call.method == "filter" || call.method == "map")
    {
        access = &call.receiver;
    }
    let Expr::MethodCall(call) = access else { return None };
    if !(call.method == "get" || call.method == "contains_key")
        || !matches!(&*call.receiver, Expr::Path(path) if path.path.is_ident(headers))
    {
        return None;
    }
    let key = syntax::str_lit(call.args.first()?)?;
    Some((key.value().to_ascii_lowercase(), syntax::line(call.method.span())))
}

fn propagated(expr: &Expr) -> Option<&Expr> {
    let Expr::Try(tried) = expr else { return None };
    let Expr::MethodCall(call) = &*tried.expr else { return None };
    (call.method == "ok_or" || call.method == "ok_or_else").then_some(&call.receiver)
}

fn returns_error(block: &syn::Block) -> bool {
    let Some(Stmt::Expr(Expr::Return(ret), _)) = block.stmts.last() else { return false };
    matches!(ret.expr.as_deref(), Some(Expr::Call(call))
        if matches!(&*call.func, Expr::Path(path) if path_ends(&path.path, &["Err"])))
}
