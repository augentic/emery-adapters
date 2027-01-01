//! Holds required deployment settings to `#[derive(Settings)]` structs and parser formats to constants.

use std::collections::BTreeSet;

use syn::ext::IdentExt as _;
use syn::visit::{self, Visit};
use syn::{
    Attribute, Expr, ExprCall, ExprMatch, ExprMethodCall, Fields, Ident, ImplItemConst, ItemConst,
    ItemStruct, Lit, Local, Macro, Pat,
};

use super::{Module, REFUSALS, Tree, derives, pat_leads};
use crate::syntax::{self, path_ends};

impl Tree<'_> {
    pub fn direct_settings(&self) -> Option<String> {
        let mut lines: Vec<String> =
            self.modules.iter().flat_map(Module::direct_settings).collect();
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        lines.dedup();
        Some(format!(
            "a deployment setting a part requires is a field of its `#[derive(Settings)]` \
             struct, loaded once with `<Part>Settings::load().await?`, and never a \
             `pub(crate) const` key read through `config::require` or `config::get`, or a key \
             spelled at the read. For a fixed value, remove the read and use that value. \
             For an approved deployment input, declare the struct, `#[setting(prefix = \"<PART>_\")]` over \
             the shared prefix or `#[setting(key = \"..\")]` per field, typed as its value \
             parses, and replace each read named through `edit_files`:\n{}",
            lines.join("\n")
        ))
    }

    pub fn format_settings(&self) -> Option<String> {
        let mut lines: Vec<String> =
            self.modules.iter().flat_map(Module::format_settings).collect();
        if lines.is_empty() {
            return None;
        }
        lines.sort();
        Some(format!(
            "a format is the parser's syntax and never a deployment value: a date or time format \
             a criterion spells (`DD/MM/YYYY`) is a `const` of the module that parses with it, \
             holding the parser's own syntax (`\"%d/%m/%Y\"`), and no field of a \
             `#[derive(Settings)]` struct or setting read through `omnia_sdk::config`; replace \
             each setting named with that constant through `edit_files`:\n{}",
            lines.join("\n")
        ))
    }
}

impl Module {
    fn direct_settings(&self) -> Vec<String> {
        let Some(file) = self.file() else { return Vec::new() };
        let local_fns = file
            .items
            .iter()
            .filter_map(|item| match item {
                syn::Item::Fn(item) => Some(&item.sig.ident),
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

    fn format_settings(&self) -> Vec<String> {
        let mut settings = FormatSettings {
            module: self,
            lines: Vec::new(),
        };
        if let Some(file) = self.file() {
            settings.visit_file(file);
        }
        settings.lines
    }
}

// `pub(crate) const KEY: &str = "KEY"` setting constant.
fn setting_constant(item: &syn::Item) -> Option<String> {
    let syn::Item::Const(ItemConst { ident, expr, .. }) = item else { return None };
    let Expr::Lit(literal) = &**expr else { return None };
    let Lit::Str(value) = &literal.lit else { return None };
    let key = value.value();
    let screaming = key.contains('_')
        && key.chars().all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_');
    (screaming && ident == &key).then_some(key)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConfigFn {
    Require,
    Get,
    Parse,
}

impl ConfigFn {
    const ALL: [Self; 3] = [Self::Require, Self::Get, Self::Parse];

    const fn name(self) -> &'static str {
        match self {
            Self::Require => "require",
            Self::Get => "get",
            Self::Parse => "parse",
        }
    }

    const fn is_optional(self) -> bool {
        matches!(self, Self::Get | Self::Parse)
    }
}

#[derive(Clone, Copy)]
struct ConfigCall<'a> {
    kind: ConfigFn,
    line: usize,
    key: &'a Expr,
}

// Optional reads (`config::get("KEY").await?` or `.await.ok()`) are left alone;
// only `config::require` or `config::{get, parse}` turned into an error or panic on `None` is flagged.
struct Reads<'m> {
    module: &'m Module,
    constants: Vec<String>,
    local_fns: BTreeSet<&'m Ident>,
    lines: Vec<String>,
}

impl Reads<'_> {
    fn read(&mut self, call: ConfigCall<'_>) {
        let mut key = call.key;
        while let Expr::Reference(reference) = key {
            key = &reference.expr;
        }
        let spelled = match key {
            Expr::Lit(literal) => match &literal.lit {
                Lit::Str(value) => format!("`\"{}\"` spelled at the read", value.value()),
                _ => return,
            },
            Expr::Path(path) => {
                let Some(ident) = path.path.get_ident() else { return };
                if !self.constants.iter().any(|constant| ident == constant) {
                    return;
                }
                format!("the `pub(crate) const {ident}` key")
            }
            _ => return,
        };
        self.lines.push(format!(
            "{}:{}: a required setting is read under {spelled}",
            self.module.path, call.line
        ));
    }

    fn config_call<'a>(&self, expr: &'a Expr) -> Option<ConfigCall<'a>> {
        let Expr::Call(ExprCall { func, args, .. }) = expr else {
            return None;
        };
        if args.len() != 1 {
            return None;
        }
        let key = args.first()?;
        let Expr::Path(path) = &**func else { return None };
        let kind = ConfigFn::ALL.into_iter().find(|kind| {
            let name = kind.name();
            if path_ends(&path.path, &["config", name]) {
                return true;
            }
            path.path
                .get_ident()
                .is_some_and(|ident| ident == name && !self.local_fns.contains(ident))
                && (self.module.mentions.path_ends(&["config", name])
                    || self.module.mentions.path_ends(&["config", "*"]))
        })?;
        Some(ConfigCall {
            kind,
            line: syntax::head_line(func).unwrap_or_default(),
            key,
        })
    }
}

impl<'ast> Visit<'ast> for Reads<'_> {
    fn visit_expr_try(&mut self, node: &'ast syn::ExprTry) {
        let inner = peel_await(&node.expr);
        if let Some(call) = self.config_call(inner)
            && call.kind == ConfigFn::Require
        {
            self.read(call);
        } else if let Expr::Try(tried) = inner
            && let Some(call) = self.config_call(peel_await(&tried.expr))
            && call.kind.is_optional()
        {
            self.read(call);
        }
        visit::visit_expr_try(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        if (node.method == "ok_or" || node.method == "ok_or_else")
            && let Some(call) = self.config_call(peel_try_await(&node.receiver))
            && call.kind.is_optional()
        {
            self.read(call);
        } else if node.method == "expect" || node.method == "unwrap" {
            if let Some(call) = self.config_call(peel_await(&node.receiver))
                && call.kind == ConfigFn::Require
            {
                self.read(call);
            } else if let Some(call) = self.config_call(peel_try_await(&node.receiver))
                && call.kind.is_optional()
            {
                self.read(call);
            }
        }
        visit::visit_expr_method_call(self, node);
    }

    fn visit_local(&mut self, node: &'ast Local) {
        if let Some(init) = &node.init
            && let Some((_, diverge)) = &init.diverge
            && pat_leads(&node.pat, "Some")
            && refuses(diverge)
            && let Some(call) = self.config_call(peel_try_await(&init.expr))
            && call.kind.is_optional()
        {
            self.read(call);
        }
        visit::visit_local(self, node);
    }

    fn visit_expr_match(&mut self, node: &'ast ExprMatch) {
        if let Some(call) = self.config_call(peel_try_await(&node.expr))
            && call.kind.is_optional()
            && node.arms.iter().any(|arm| pat_is_none(&arm.pat) && refuses(&arm.body))
        {
            self.read(call);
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
        expr = peel_await(expr);
        let Expr::Try(tried) = expr else { return expr };
        expr = &tried.expr;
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

const DIVERGING_MACROS: &[&str] = &["bail", "panic", "unreachable"];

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
                self.0 |= REFUSALS.iter().chain(DIVERGING_MACROS).any(|name| segment.ident == name);
            }
            visit::visit_macro(self, node);
        }
    }

    let mut refusal = Refusal::default();
    refusal.visit_expr(expr);
    refusal.0
}

// `const KEY: &str = "KEY"` declarations and `#[derive(Settings)]` fields whose key contains `FORMAT`.
struct FormatSettings<'m> {
    module: &'m Module,
    lines: Vec<String>,
}

impl FormatSettings<'_> {
    fn setting(&mut self, line: usize, name: &Ident, expr: &Expr) {
        let Expr::Lit(literal) = expr else { return };
        let Lit::Str(value) = &literal.lit else { return };
        let key = value.value();
        if name == &key {
            self.key(line, &key);
        }
    }

    fn key(&mut self, line: usize, key: &str) {
        if key.split('_').any(|segment| segment == "FORMAT") {
            self.lines.push(format!("{}:{line}: setting `{key}` names a format", self.module.path));
        }
    }
}

impl<'ast> Visit<'ast> for FormatSettings<'_> {
    fn visit_item_const(&mut self, node: &'ast ItemConst) {
        self.setting(syntax::line(node.const_token.span), &node.ident, &node.expr);
        visit::visit_item_const(self, node);
    }

    fn visit_impl_item_const(&mut self, node: &'ast ImplItemConst) {
        self.setting(syntax::line(node.const_token.span), &node.ident, &node.expr);
        visit::visit_impl_item_const(self, node);
    }

    fn visit_item_struct(&mut self, node: &'ast ItemStruct) {
        for (ident, _, key) in keys(node) {
            self.key(syntax::line(ident.span()), &key);
        }
    }
}

pub fn keys(node: &ItemStruct) -> impl Iterator<Item = (&Ident, &syn::Type, String)> {
    let prefix = setting_attr(&node.attrs, "prefix").unwrap_or_default();
    let fields = match &node.fields {
        Fields::Named(fields) if derives(&node.attrs, "Settings") => Some(&fields.named),
        _ => None,
    };
    fields.into_iter().flatten().filter_map(move |field| {
        let ident = field.ident.as_ref()?;
        let key = setting_attr(&field.attrs, "key").unwrap_or_else(|| {
            format!("{prefix}{}", ident.unraw().to_string().to_ascii_uppercase())
        });
        Some((ident, &field.ty, key))
    })
}

fn setting_attr(attrs: &[Attribute], name: &str) -> Option<String> {
    attrs.iter().filter(|attr| attr.path().is_ident("setting")).find_map(|attr| {
        let mut value = None;
        let _ = attr.parse_nested_meta(|meta| {
            if meta.path.is_ident(name) {
                let lit: syn::LitStr = meta.value()?.parse()?;
                value = Some(lit.value());
            }
            Ok(())
        });
        value
    })
}
