//! Holds a required deployment setting to the part's `#[derive(Settings)]` struct.

use std::collections::BTreeSet;

use syn::visit::{self, Visit};
use syn::{Expr, ExprCall, ExprMatch, ExprMethodCall, ItemConst, Lit, Local, Macro, Pat};

use super::{Module, Tree};
use crate::syntax::{self, path_ends};

const CONFIG_FNS: &[&str] = &["require", "get", "parse"];

const REFUSAL_MACROS: &[&str] = &[
    "bad_request",
    "not_found",
    "conflict",
    "server_error",
    "bad_gateway",
    "bail",
    "panic",
    "unreachable",
];

impl Tree<'_> {
    pub fn old_settings(&self) -> Option<String> {
        let mut lines: Vec<String> = self.modules.iter().flat_map(Module::old_settings).collect();
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        lines.dedup();
        Some(format!(
            "a deployment setting a part requires is a field of its `#[derive(Settings)]` \
             struct, loaded once with `<Part>Settings::load().await?`, and never a \
             `pub(crate) const` key read through `config::require` or `config::get`, or a key \
             spelled at the read: declare the struct, `#[setting(prefix = \"<PART>_\")]` over \
             the shared prefix or `#[setting(key = \"..\")]` per field, typed as its value \
             parses, and replace each read named through `edit_files`:\n{}",
            lines.join("\n")
        ))
    }
}

impl Module {
    fn old_settings(&self) -> Vec<String> {
        let Some(file) = self.file() else { return Vec::new() };
        let local_fns = file
            .items
            .iter()
            .filter_map(|item| match item {
                syn::Item::Fn(item) => Some(item.sig.ident.to_string()),
                _ => None,
            })
            .collect();
        let mut reads = Reads {
            module: self,
            constants: file.items.iter().filter_map(setting_constant).collect(),
            local_fns,
            lines: Vec::new(),
        };
        reads.visit_file(file);
        reads.lines
    }
}

// A `pub(crate) const KEY: &str = "KEY"` setting constant, by name.
fn setting_constant(item: &syn::Item) -> Option<String> {
    let syn::Item::Const(ItemConst { ident, expr, .. }) = item else { return None };
    let Expr::Lit(literal) = &**expr else { return None };
    let Lit::Str(value) = &literal.lit else { return None };
    let name = ident.to_string();
    let screaming = name.contains('_')
        && name.chars().all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_');
    (screaming && value.value() == name).then_some(name)
}

// Each required read of a setting — `config::require(KEY).await?`, or
// `config::{get, parse}(KEY).await?` turned into an error or panic on
// `None` — under a setting constant or a key spelled at the read; an
// optional read (`config::get("KEY").await?`, `config::parse("KEY").await?`,
// or `.await.ok()`) is no finding.
struct Reads<'m> {
    module: &'m Module,
    constants: Vec<String>,
    local_fns: BTreeSet<String>,
    lines: Vec<String>,
}

impl Reads<'_> {
    fn read(&mut self, line: usize, key: &Expr) {
        let spelled = match key {
            Expr::Lit(literal) => match &literal.lit {
                Lit::Str(value) => format!("`\"{}\"` spelled at the read", value.value()),
                _ => return,
            },
            Expr::Path(path) => {
                let Some(name) = path.path.get_ident().map(ToString::to_string) else { return };
                if !self.constants.contains(&name) {
                    return;
                }
                format!("the `pub(crate) const {name}` key")
            }
            Expr::Reference(reference) => return self.read(line, &reference.expr),
            _ => return,
        };
        self.lines.push(format!(
            "{}:{line}: a required setting is read under {spelled}",
            self.module.path
        ));
    }

    fn config_call<'a>(&self, expr: &'a Expr) -> Option<(&'static str, usize, &'a Expr)> {
        let Expr::Call(ExprCall { func, args, .. }) = expr else {
            return None;
        };
        if args.len() != 1 {
            return None;
        }
        let key = args.first()?;
        let Expr::Path(path) = &**func else { return None };
        let name = CONFIG_FNS.iter().copied().find(|&name| {
            if path_ends(&path.path, &["config", name]) {
                return true;
            }
            path.path.is_ident(name)
                && !self.local_fns.contains(name)
                && (self.module.mentions.path_ends(&["config", name])
                    || self.module.mentions.path_ends(&["config", "*"]))
        })?;
        Some((name, syntax::head_line(func).unwrap_or_default(), key))
    }
}

impl<'ast> Visit<'ast> for Reads<'_> {
    fn visit_expr_try(&mut self, node: &'ast syn::ExprTry) {
        let inner = peel_await(&node.expr);
        if let Some(("require", line, key)) = self.config_call(inner) {
            self.read(line, key);
        } else if let Expr::Try(tried) = inner
            && let Some(("get" | "parse", line, key)) = self.config_call(peel_await(&tried.expr))
        {
            self.read(line, key);
        }
        visit::visit_expr_try(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        if (node.method == "ok_or" || node.method == "ok_or_else")
            && let Some(("get" | "parse", line, key)) =
                self.config_call(peel_try_await(&node.receiver))
        {
            self.read(line, key);
        } else if node.method == "expect" || node.method == "unwrap" {
            if let Some(("require", line, key)) = self.config_call(peel_await(&node.receiver)) {
                self.read(line, key);
            } else if let Some(("get" | "parse", line, key)) =
                self.config_call(peel_try_await(&node.receiver))
            {
                self.read(line, key);
            }
        }
        visit::visit_expr_method_call(self, node);
    }

    fn visit_local(&mut self, node: &'ast Local) {
        if let Some(init) = &node.init
            && let Some((_, diverge)) = &init.diverge
            && pat_leads_some(&node.pat)
            && refuses(diverge)
            && let Some(("get" | "parse", line, key)) = self.config_call(peel_try_await(&init.expr))
        {
            self.read(line, key);
        }
        visit::visit_local(self, node);
    }

    fn visit_expr_match(&mut self, node: &'ast ExprMatch) {
        if let Some(("get" | "parse", line, key)) = self.config_call(peel_try_await(&node.expr))
            && node.arms.iter().any(|arm| pat_is_none(&arm.pat) && refuses(&arm.body))
        {
            self.read(line, key);
        }
        visit::visit_expr_match(self, node);
    }
}

fn peel_await(mut expr: &Expr) -> &Expr {
    loop {
        match expr {
            Expr::Await(awaited) => expr = &awaited.base,
            Expr::Paren(paren) => expr = &paren.expr,
            _ => return expr,
        }
    }
}

fn peel_try_await(mut expr: &Expr) -> &Expr {
    loop {
        match expr {
            Expr::Await(awaited) => expr = &awaited.base,
            Expr::Try(tried) => expr = &tried.expr,
            Expr::Paren(paren) => expr = &paren.expr,
            _ => return expr,
        }
    }
}

fn pat_leads_some(pat: &Pat) -> bool {
    match pat {
        Pat::TupleStruct(tuple) => path_ends(&tuple.path, &["Some"]),
        Pat::Or(or) => or.cases.first().is_some_and(pat_leads_some),
        Pat::Paren(paren) => pat_leads_some(&paren.pat),
        Pat::Guard(guard) => pat_leads_some(&guard.pat),
        _ => false,
    }
}

fn pat_is_none(pat: &Pat) -> bool {
    match pat {
        Pat::Ident(ident) => ident.ident == "None",
        Pat::Path(path) => path_ends(&path.path, &["None"]),
        Pat::Or(or) => or.cases.iter().any(pat_is_none),
        Pat::Paren(paren) => pat_is_none(&paren.pat),
        Pat::Guard(guard) => pat_is_none(&guard.pat),
        _ => false,
    }
}

fn refuses(expr: &Expr) -> bool {
    #[derive(Default)]
    struct Refusal(bool);

    impl<'ast> Visit<'ast> for Refusal {
        fn visit_expr_call(&mut self, node: &'ast ExprCall) {
            if let Expr::Path(func) = &*node.func {
                self.0 |= path_ends(&func.path, &["Err"]);
            }
            visit::visit_expr_call(self, node);
        }

        fn visit_macro(&mut self, node: &'ast Macro) {
            if let Some(segment) = node.path.segments.last() {
                let name = segment.ident.to_string();
                self.0 |= REFUSAL_MACROS.contains(&name.as_str());
            }
            visit::visit_macro(self, node);
        }
    }

    let mut refusal = Refusal::default();
    refusal.visit_expr(expr);
    refusal.0
}
