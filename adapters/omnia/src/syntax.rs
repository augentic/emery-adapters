//! Rust syntax queries over `syn` shared by the scaffold and the checks.

use std::collections::BTreeSet;
use std::mem;

use proc_macro2::{Ident, Span, TokenStream, TokenTree};
use syn::visit::{self, Visit};
use syn::{
    Expr, ExprLit, ExprMethodCall, FnArg, GenericArgument, Item, ItemFn, ItemUse, Lit, LitStr,
    Macro, MetaList, Path, PathArguments, ReturnType, Type, UseTree, Visibility,
};

pub struct Unparsed {
    pub line: usize,
    pub message: String,
}

pub fn parse(text: &str) -> Result<syn::File, Unparsed> {
    syn::parse_file(text).map_err(|err| Unparsed {
        line: line(err.span()),
        message: err.to_string(),
    })
}

pub fn line(span: Span) -> usize {
    span.start().line
}

// Identifiers and multi-segment paths from the syntax tree and macro or attribute token streams.
// Names inside string literals and comments are excluded.
#[derive(Default)]
pub struct Mentions {
    idents: BTreeSet<String>,
    paths: Vec<MentionedPath>,
}

struct MentionedPath {
    line: usize,
    segments: Vec<String>,
}

impl MentionedPath {
    fn ends_with(&self, tail: &[&str]) -> bool {
        self.segments.len() >= tail.len()
            && self
                .segments
                .iter()
                .rev()
                .zip(tail.iter().rev())
                .all(|(segment, name)| segment == name)
    }
}

impl Mentions {
    pub fn of(file: &syn::File) -> Self {
        let mut mentions = Self::default();
        mentions.visit_file(file);
        mentions
    }

    pub fn contains(&self, name: &str) -> bool {
        self.idents.contains(name)
    }

    // Whether any multi-segment path starts with `head`.
    pub fn path_leads(&self, head: &str) -> bool {
        self.paths.iter().any(|path| path.segments.first().is_some_and(|first| first == head))
    }

    pub fn path_ends(&self, tail: &[&str]) -> bool {
        self.first_path_ending(tail).is_some()
    }

    pub fn first_path_ending(&self, tail: &[&str]) -> Option<usize> {
        self.paths.iter().filter(|path| path.ends_with(tail)).map(|path| path.line).min()
    }

    pub fn paths(&self) -> impl Iterator<Item = &[String]> {
        self.paths.iter().map(|path| path.segments.as_slice())
    }

    fn ident(&mut self, ident: &Ident) {
        self.idents.insert(ident.to_string());
    }

    fn path(&mut self, line: usize, segments: Vec<String>) {
        if segments.len() > 1 {
            self.paths.push(MentionedPath { line, segments });
        }
    }

    // Expands a `use` tree into full paths at each leaf's line, using `*` for globs.
    fn use_paths(&mut self, tree: &UseTree, prefix: &mut Vec<String>) {
        match tree {
            UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.use_paths(&path.tree, prefix);
                prefix.pop();
            }
            UseTree::Name(name) => {
                self.use_leaf(line(name.ident.span()), prefix, &name.ident.to_string());
            }
            UseTree::Rename(rename) => {
                self.use_leaf(line(rename.ident.span()), prefix, &rename.ident.to_string());
            }
            UseTree::Glob(glob) => self.use_leaf(line(glob.star_token.span), prefix, "*"),
            UseTree::Group(group) => {
                for item in &group.items {
                    self.use_paths(item, prefix);
                }
            }
        }
    }

    fn use_leaf(&mut self, line: usize, prefix: &[String], last: &str) {
        let segments = prefix.iter().cloned().chain([last.to_owned()]).collect();
        self.path(line, segments);
    }

    // Collects identifiers and `::`-separated paths from an unparsed macro or attribute token stream.
    fn tokens(&mut self, stream: TokenStream) {
        let mut path: Vec<String> = Vec::new();
        let mut path_line = 0;
        let mut colons = 0;
        for token in stream {
            match token {
                TokenTree::Ident(ident) => {
                    self.ident(&ident);
                    if colons != 2 {
                        self.path(path_line, mem::take(&mut path));
                    }
                    if path.is_empty() {
                        path_line = line(ident.span());
                    }
                    path.push(ident.to_string());
                    colons = 0;
                }
                TokenTree::Punct(punct) if punct.as_char() == ':' => colons += 1,
                TokenTree::Group(group) => {
                    self.path(path_line, mem::take(&mut path));
                    colons = 0;
                    self.tokens(group.stream());
                }
                TokenTree::Punct(_) | TokenTree::Literal(_) => {
                    self.path(path_line, mem::take(&mut path));
                    colons = 0;
                }
            }
        }
        self.path(path_line, path);
    }
}

impl<'ast> Visit<'ast> for Mentions {
    fn visit_ident(&mut self, node: &'ast Ident) {
        self.ident(node);
    }

    fn visit_path(&mut self, node: &'ast Path) {
        let at = node.segments.first().map_or(0, |segment| line(segment.ident.span()));
        self.path(at, node.segments.iter().map(|segment| segment.ident.to_string()).collect());
        visit::visit_path(self, node);
    }

    fn visit_item_use(&mut self, node: &'ast ItemUse) {
        self.use_paths(&node.tree, &mut Vec::new());
        visit::visit_item_use(self, node);
    }

    fn visit_macro(&mut self, node: &'ast Macro) {
        self.tokens(node.tokens.clone());
        visit::visit_macro(self, node);
    }

    fn visit_meta_list(&mut self, node: &'ast MetaList) {
        self.tokens(node.tokens.clone());
        visit::visit_meta_list(self, node);
    }
}

// Top-level `pub const`, with `value` populated when the initializer is a string literal.
pub struct Const {
    pub line: usize,
    pub name: String,
    pub value: Option<String>,
}

pub fn pub_consts(file: &syn::File) -> Vec<Const> {
    file.items
        .iter()
        .filter_map(|item| {
            let Item::Const(item) = item else { return None };
            is_pub(&item.vis).then(|| Const {
                line: line(item.const_token.span),
                name: item.ident.to_string(),
                value: str_lit(&item.expr).map(LitStr::value),
            })
        })
        .collect()
}

pub const fn str_lit(expr: &Expr) -> Option<&LitStr> {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Str(lit), ..
        }) => Some(lit),
        _ => None,
    }
}

const fn is_pub(vis: &Visibility) -> bool {
    matches!(vis, Visibility::Public(_))
}

// Line of a top-level bare `pub fn <name>`.
pub fn pub_fn(file: &syn::File, name: &str) -> Option<usize> {
    file.items.iter().find_map(|item| {
        let Item::Fn(item) = item else { return None };
        (is_pub(&item.vis) && item.sig.ident == name).then(|| line(item.sig.fn_token.span))
    })
}

pub fn fn_item<'a>(file: &'a syn::File, name: &str) -> Option<&'a ItemFn> {
    file.items.iter().find_map(|item| match item {
        Item::Fn(item) if item.sig.ident == name => Some(item),
        _ => None,
    })
}

pub fn fn_blocks<'a>(file: &'a syn::File, name: &'a str) -> impl Iterator<Item = &'a syn::Block> {
    file.items.iter().filter_map(move |item| match item {
        Item::Fn(item) if item.sig.ident == name => Some(&*item.block),
        _ => None,
    })
}

// Top-level bare `pub fn`, with `from..=to` spanning `pub` to the body's opening brace.
pub struct Exported {
    pub name: String,
    pub from: usize,
    pub to: usize,
    pub doc: Option<String>,
    inputs: BTreeSet<String>,
}

impl Exported {
    // Whether any parameter type mentions `ty` as a path segment's final identifier.
    pub fn takes(&self, ty: &str) -> bool {
        self.inputs.contains(ty)
    }

    // Single-line signature from `text` without the trailing `{`.
    pub fn signature(&self, text: &str) -> String {
        let joined = text
            .lines()
            .skip(self.from.saturating_sub(1))
            .take(self.to.saturating_sub(self.from) + 1)
            .map(str::trim)
            .collect::<Vec<_>>()
            .join(" ");
        joined.trim_end_matches('{').trim_end().to_owned()
    }
}

pub fn exported_fns(file: &syn::File) -> Vec<Exported> {
    file.items
        .iter()
        .filter_map(|item| {
            let Item::Fn(item) = item else { return None };
            let Visibility::Public(pub_token) = &item.vis else { return None };
            let doc = item.attrs.iter().find_map(|attr| {
                if !attr.path().is_ident("doc") {
                    return None;
                }
                let syn::Meta::NameValue(pair) = &attr.meta else { return None };
                let text = str_lit(&pair.value)?.value();
                let trimmed = text.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            });
            Some(Exported {
                name: item.sig.ident.to_string(),
                from: line(pub_token.span),
                to: line(item.block.brace_token.span.open()),
                doc,
                inputs: InputTypes::of(&item.sig.inputs),
            })
        })
        .collect()
}

#[derive(Default)]
struct InputTypes(BTreeSet<String>);

impl InputTypes {
    fn of<'a>(inputs: impl IntoIterator<Item = &'a FnArg>) -> BTreeSet<String> {
        let mut found = Self::default();
        for arg in inputs {
            if let FnArg::Typed(typed) = arg {
                found.visit_type(&typed.ty);
            }
        }
        found.0
    }
}

impl<'ast> Visit<'ast> for InputTypes {
    fn visit_path(&mut self, node: &'ast Path) {
        if let Some(segment) = node.segments.last() {
            self.0.insert(segment.ident.to_string());
        }
        visit::visit_path(self, node);
    }
}

// Names of out-of-line `mod <name>;` declarations, excluding inline `mod <name> { .. }` blocks.
pub fn mods(file: &syn::File) -> Vec<String> {
    file.items
        .iter()
        .filter_map(|item| {
            let Item::Mod(item) = item else { return None };
            item.content.is_none().then(|| item.ident.to_string())
        })
        .collect()
}

pub struct ItemHead {
    pub line: usize,
    pub head: String,
}

// Declaration head (`fn read`, `struct Order`) for items a finding names, or `None` for imports.
pub fn item_head(item: &Item) -> Option<ItemHead> {
    let (span, head) = match item {
        Item::Fn(item) => (item.sig.fn_token.span, format!("fn {}", item.sig.ident)),
        Item::Struct(item) => (item.struct_token.span, format!("struct {}", item.ident)),
        Item::Enum(item) => (item.enum_token.span, format!("enum {}", item.ident)),
        Item::Union(item) => (item.union_token.span, format!("union {}", item.ident)),
        Item::Const(item) => (item.const_token.span, format!("const {}", item.ident)),
        Item::Static(item) => (item.static_token.span, format!("static {}", item.ident)),
        Item::Type(item) => (item.type_token.span, format!("type {}", item.ident)),
        Item::Trait(item) => (item.trait_token.span, format!("trait {}", item.ident)),
        Item::TraitAlias(item) => (item.trait_token.span, format!("trait {}", item.ident)),
        Item::Mod(item) => (item.mod_token.span, format!("mod {}", item.ident)),
        Item::Impl(item) => {
            let head = match &*item.self_ty {
                Type::Path(type_path) => type_path
                    .path
                    .segments
                    .last()
                    .map_or_else(|| "impl".to_owned(), |segment| format!("impl {}", segment.ident)),
                _ => "impl".to_owned(),
            };
            (item.impl_token.span, head)
        }
        Item::Macro(item) => {
            let segment = item.mac.path.segments.last()?;
            (segment.ident.span(), format!("{}!", segment.ident))
        }
        _ => return None,
    };
    Some(ItemHead {
        line: line(span),
        head,
    })
}

// What a whole write of a held file keeps of what stood in it: each
// top-level declaration's head and each requirement id the file names. An
// item spans from its leading comments and attributes to the next item's,
// and one naming a requirement in `retired` is kept no more, nor is that id.
// A file `syn` refuses keeps nothing.
pub fn standing_keeps(text: &str, retired: &BTreeSet<String>) -> Vec<String> {
    let Ok(file) = parse(text) else { return Vec::new() };
    let lines: Vec<&str> = text.lines().collect();
    let heads: Vec<ItemHead> = file.items.iter().filter_map(item_head).collect();
    let mut starts: Vec<usize> = Vec::with_capacity(heads.len());
    for (index, head) in heads.iter().enumerate() {
        let floor = index.checked_sub(1).map_or(0, |before| heads[before].line);
        let mut start = head.line.saturating_sub(1).max(floor);
        while start > floor {
            let above = lines.get(start - 1).map_or("", |line| line.trim_start());
            if !(above.starts_with("//") || above.starts_with("#[")) {
                break;
            }
            start -= 1;
        }
        starts.push(start);
    }
    let mut keeps = Vec::new();
    for (index, head) in heads.iter().enumerate() {
        let end = starts.get(index + 1).copied().unwrap_or(lines.len());
        let span = lines.get(starts[index]..end).unwrap_or_default();
        if span.iter().any(|line| retired.iter().any(|id| names_id(line, id))) {
            continue;
        }
        if !(head.head.starts_with("impl") || head.head.ends_with('!')) {
            keeps.push(head.head.clone());
        }
    }
    keeps.extend(requirement_ids(text).into_iter().filter(|id| !retired.contains(id)));
    keeps
}

// Whether `line` names `id` whole, so `REQ-1` is not read in `REQ-12`.
fn names_id(line: &str, id: &str) -> bool {
    line.match_indices(id)
        .any(|(at, _)| !line[at + id.len()..].starts_with(|ch: char| ch.is_ascii_digit()))
}

// Every `REQ-<digits>` id `text` names.
pub fn requirement_ids(text: &str) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let mut rest = text;
    while let Some(at) = rest.find("REQ-") {
        let after = &rest[at + 4..];
        let digits = after.len() - after.trim_start_matches(|ch: char| ch.is_ascii_digit()).len();
        if digits > 0 {
            ids.insert(format!("REQ-{}", &after[..digits]));
        }
        rest = &after[digits..];
    }
    ids
}

// Each test a scenario marker names, `(REQ-NNN, SCN-NNN, fn)`: the next
// function after a `// REQ-NNN <subject>: SCN-NNN` comment or an
// `#[ignore = "REQ-NNN SCN-NNN: .."]` attribute.
pub fn scenario_markers(text: &str) -> Vec<(String, String, String)> {
    let mut found = Vec::new();
    let mut pending: Option<(String, String)> = None;
    for line in text.lines().map(str::trim) {
        if let Some(pair) = commented(line).or_else(|| ignored(line)) {
            pending.get_or_insert(pair);
            continue;
        }
        if let Some(name) = function(line)
            && let Some((requirement, scenario)) = pending.take()
        {
            found.push((requirement, scenario, name.to_owned()));
        }
    }
    found
}

fn commented(line: &str) -> Option<(String, String)> {
    let (head, scenario) = line.strip_prefix("// ")?.split_once(": ")?;
    let requirement = head.split_whitespace().next()?;
    scenario_ids(requirement, scenario.trim())
}

fn ignored(line: &str) -> Option<(String, String)> {
    let (head, _) = line.strip_prefix("#[ignore = \"")?.split_once(':')?;
    let mut words = head.split_whitespace();
    let (requirement, scenario) = (words.next()?, words.next()?);
    scenario_ids(requirement, scenario)
}

fn scenario_ids(requirement: &str, scenario: &str) -> Option<(String, String)> {
    let numbered = |id: &str, prefix: &str| {
        id.strip_prefix(prefix).is_some_and(|digits| {
            !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
        })
    };
    (numbered(requirement, "REQ-") && numbered(scenario, "SCN-"))
        .then(|| (requirement.to_owned(), scenario.to_owned()))
}

// The name of the function a line declares.
fn function(line: &str) -> Option<&str> {
    let at = line.find("fn ")?;
    let before = &line[..at];
    if !before.split_whitespace().all(|word| matches!(word, "pub" | "async" | "pub(crate)")) {
        return None;
    }
    let rest = &line[at + 3..];
    let end = rest.find(|ch: char| !(ch.is_alphanumeric() || ch == '_'))?;
    Some(&rest[..end]).filter(|name| !name.is_empty())
}

pub fn head_line(expr: &Expr) -> Option<usize> {
    match expr {
        Expr::Call(call) => head_line(&call.func),
        Expr::MethodCall(call) => head_line(&call.receiver),
        Expr::Await(awaited) => head_line(&awaited.base),
        Expr::Try(tried) => head_line(&tried.expr),
        Expr::Field(field) => head_line(&field.base),
        Expr::Path(path) => path.path.segments.first().map(|segment| line(segment.ident.span())),
        Expr::Macro(mac) => mac.mac.path.segments.first().map(|segment| line(segment.ident.span())),
        Expr::Reference(reference) => Some(line(reference.and_token.span)),
        Expr::Return(returned) => Some(line(returned.return_token.span)),
        Expr::Tuple(tuple) => Some(line(tuple.paren_token.span.open())),
        Expr::Paren(paren) => Some(line(paren.paren_token.span.open())),
        Expr::Block(block) => Some(line(block.block.brace_token.span.open())),
        _ => None,
    }
}

pub fn path_ends(path: &Path, tail: &[&str]) -> bool {
    path.segments.len() >= tail.len()
        && path
            .segments
            .iter()
            .rev()
            .zip(tail.iter().rev())
            .all(|(segment, name)| segment.ident == name)
}

pub struct TodoMarker {
    pub line: usize,
    pub text: String,
}

impl TodoMarker {
    // Requirement ids before `:`, comma-separated as `REQ-<n> <subject>`.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        let named = self.text.split_once(':').map_or(self.text.as_str(), |(named, _)| named);
        named.split(',').filter_map(|entry| entry.split_whitespace().next()).filter(|id| {
            id.strip_prefix("REQ-").is_some_and(|digits| {
                !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit())
            })
        })
    }
}

// Extracts a `todo!("REQ-..")` scaffold marker.
pub fn todo_marker(mac: &Macro) -> Option<TodoMarker> {
    if !path_ends(&mac.path, &["todo"]) {
        return None;
    }
    let text = mac.parse_body::<LitStr>().ok()?.value();
    text.starts_with("REQ-").then(|| TodoMarker {
        line: line(mac.bang_token.span),
        text,
    })
}

// A `pub(crate) const` string literal naming a route path.
pub struct PathConst {
    pub constant: String,
    pub path: String,
}

#[derive(Default)]
pub struct Declared {
    pub fns: Vec<String>,
    pub types: Vec<String>,
    pub constants: Vec<String>,
    pub paths: Vec<PathConst>,
}

impl Declared {
    pub fn of(file: &syn::File) -> Self {
        let mut declared = Self::default();
        for item in &file.items {
            match item {
                Item::Fn(item) => declared.fns.push(item.sig.ident.to_string()),
                Item::Struct(item) => declared.types.push(item.ident.to_string()),
                Item::Enum(item) => declared.types.push(item.ident.to_string()),
                Item::Type(item) => declared.types.push(item.ident.to_string()),
                Item::Union(item) => declared.types.push(item.ident.to_string()),
                Item::Trait(item) => declared.types.push(item.ident.to_string()),
                Item::Const(item) => {
                    let name = item.ident.to_string();
                    if is_crate(&item.vis)
                        && let Some(lit) = str_lit(&item.expr)
                    {
                        declared.paths.push(PathConst {
                            constant: name.clone(),
                            path: lit.value(),
                        });
                    }
                    declared.constants.push(name);
                }
                Item::Static(item) => declared.constants.push(item.ident.to_string()),
                _ => {}
            }
        }
        declared
    }
}

fn is_crate(vis: &Visibility) -> bool {
    matches!(vis, Visibility::Restricted(restricted) if restricted.path.is_ident("crate"))
}

// Line of the semicolon ending the last top-level `use` item.
pub fn last_use_line(file: &syn::File) -> Option<usize> {
    file.items
        .iter()
        .filter_map(|item| match item {
            Item::Use(item) => Some(line(item.semi_token.span)),
            _ => None,
        })
        .max()
}

const REGISTRATIONS: [&str; 4] = ["route", "topic", "topic_with", "command"];

// Byte offset right after the closing `)` of `fn <name>`'s `Handlers::new()` registration chain.
pub fn chain_end(text: &str, file: &syn::File, name: &str) -> Option<usize> {
    let item = fn_item(file, name)?;
    let syn::Stmt::Expr(expr, None) = item.block.stmts.last()? else {
        return None;
    };
    let span = match expr {
        Expr::MethodCall(call) if is_registration_chain(expr) => call.paren_token.span.close(),
        Expr::Call(call) if is_handlers_new(call) => call.paren_token.span.close(),
        _ => return None,
    };
    let end = span.end();
    byte_offset(text, end.line, end.column)
}

pub fn is_registration_chain(mut expr: &Expr) -> bool {
    while let Expr::MethodCall(call) = expr {
        if !REGISTRATIONS.iter().any(|method| call.method == method) {
            return false;
        }
        expr = &call.receiver;
    }
    matches!(expr, Expr::Call(call) if is_handlers_new(call))
}

fn is_handlers_new(call: &syn::ExprCall) -> bool {
    call.args.is_empty()
        && matches!(&*call.func, Expr::Path(path) if path_ends(&path.path, &["Handlers", "new"]))
}

fn byte_offset(text: &str, line: usize, column: usize) -> Option<usize> {
    let mut current_line = 1;
    let mut offset = 0;
    for segment in text.split_inclusive('\n') {
        if current_line == line {
            let col_bytes: usize = segment.chars().take(column).map(char::len_utf8).sum();
            return (col_bytes <= segment.len()).then_some(offset + col_bytes);
        }
        offset += segment.len();
        current_line += 1;
    }
    (current_line == line && column == 0).then_some(offset)
}

// Lines of `.topic(..)` calls in `handlers()` whose consumer no longer holds its scaffold marker.
pub fn json_registrations(file: &syn::File) -> Vec<usize> {
    struct JsonTopics<'s, 'ast> {
        stubs: &'s BTreeSet<&'ast Ident>,
        lines: Vec<usize>,
    }

    impl<'ast> Visit<'ast> for JsonTopics<'_, 'ast> {
        fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
            if call.method == "topic" {
                let is_stub = call.args.iter().nth(1).is_some_and(|arg| {
                    matches!(arg, Expr::Path(path) if path.path.get_ident().is_some_and(|ident| self.stubs.contains(ident)))
                });
                if !is_stub {
                    self.lines.push(line(call.method.span()));
                }
            }
            visit::visit_expr_method_call(self, call);
        }
    }

    let stubs: BTreeSet<&Ident> = file
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Fn(item) if holds_marker(&item.block) => Some(&item.sig.ident),
            _ => None,
        })
        .collect();
    let mut found = JsonTopics {
        stubs: &stubs,
        lines: Vec::new(),
    };
    for block in fn_blocks(file, "handlers") {
        found.visit_block(block);
    }
    found.lines
}

// Whether `handlers()` registers any `.topic(..)` or `.topic_with(..)`, including unfilled stubs.
pub fn registers_topic(file: &syn::File) -> bool {
    struct Topics(bool);

    impl<'ast> Visit<'ast> for Topics {
        fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
            if call.method == "topic" || call.method == "topic_with" {
                self.0 = true;
                return;
            }
            visit::visit_expr_method_call(self, call);
        }
    }

    let mut topics = Topics(false);
    for block in fn_blocks(file, "handlers") {
        topics.visit_block(block);
        if topics.0 {
            return true;
        }
    }
    false
}

pub fn handlers_from(file: &syn::File) -> Option<usize> {
    struct Fold(Option<usize>);

    impl<'ast> Visit<'ast> for Fold {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if self.0.is_none()
                && let Expr::Path(path) = &*call.func
                && path_ends(&path.path, &["Handlers", "from"])
            {
                self.0 = Some(line(call.paren_token.span.open()));
            }
            visit::visit_expr_call(self, call);
        }
    }

    let mut fold = Fold(None);
    for block in fn_blocks(file, "handlers") {
        fold.visit_block(block);
    }
    fold.0
}

// Whether `block` contains a `todo!("REQ-..")` scaffold marker.
pub fn holds_marker(block: &syn::Block) -> bool {
    struct Markers(bool);

    impl<'ast> Visit<'ast> for Markers {
        fn visit_macro(&mut self, node: &'ast Macro) {
            self.0 |= todo_marker(node).is_some();
            visit::visit_macro(self, node);
        }
    }

    let mut markers = Markers(false);
    markers.visit_block(block);
    markers.0
}

// Whether `block` contains any `todo!`, including the gate stub whose marker names no requirement.
pub fn holds_todo(block: &syn::Block) -> bool {
    struct Todos(bool);

    impl<'ast> Visit<'ast> for Todos {
        fn visit_macro(&mut self, node: &'ast Macro) {
            self.0 |= path_ends(&node.path, &["todo"]);
            visit::visit_macro(self, node);
        }
    }

    let mut todos = Todos(false);
    todos.visit_block(block);
    todos.0
}

pub struct HandlerFn {
    pub line: usize,
    pub name: String,
}

// Top-level `pub(crate) async fn` handlers or consumers referenced by no other function in `file`.
pub fn unregistered_handlers(file: &syn::File) -> Vec<HandlerFn> {
    struct FnRefs<'ast> {
        name: &'ast Ident,
        idents: BTreeSet<String>,
    }

    let fns: Vec<FnRefs<'_>> = file
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Fn(item) => Some(FnRefs {
                name: &item.sig.ident,
                idents: Idents::of(&item.block),
            }),
            _ => None,
        })
        .collect();
    file.items
        .iter()
        .filter_map(|item| {
            let Item::Fn(item) = item else { return None };
            if !is_handler_fn(item) {
                return None;
            }
            let name = item.sig.ident.to_string();
            let referenced = fns
                .iter()
                .any(|other| other.name != &item.sig.ident && other.idents.contains(&name));
            (!referenced).then(|| HandlerFn {
                line: line(item.sig.fn_token.span),
                name,
            })
        })
        .collect()
}

#[derive(Default)]
struct Idents(BTreeSet<String>);

impl Idents {
    fn of(block: &syn::Block) -> BTreeSet<String> {
        let mut idents = Self::default();
        idents.visit_block(block);
        idents.0
    }
}

impl<'ast> Visit<'ast> for Idents {
    fn visit_ident(&mut self, node: &'ast Ident) {
        self.0.insert(node.to_string());
    }
}

const EXTRACTORS: &[&str] =
    &["Context", "HeaderMap", "Json", "Metadata", "Path", "Query", "Request"];

// Route handler or topic consumer: a `pub(crate) async fn` with owned parameters.
// Matches when an input is a known extractor or the return type is a handler response.
fn is_handler_fn(item: &ItemFn) -> bool {
    if !is_crate(&item.vis) || item.sig.asyncness.is_none() {
        return false;
    }
    let mut has_extractor = false;
    for arg in &item.sig.inputs {
        let FnArg::Typed(typed) = arg else { return false };
        if matches!(&*typed.ty, Type::Reference(_)) {
            return false;
        }
        if let Type::Path(ty) = &*typed.ty
            && EXTRACTORS.iter().any(|name| path_ends(&ty.path, &[name]))
        {
            has_extractor = true;
        }
    }
    let ReturnType::Type(_, output) = &item.sig.output else {
        return false;
    };
    has_extractor || is_handler_output(output, !item.sig.inputs.is_empty())
}

fn is_handler_output(ty: &Type, has_inputs: bool) -> bool {
    let ok = first_type_arg(ty, "Result").unwrap_or(ty);
    match ok {
        Type::ImplTrait(_) => true,
        Type::Tuple(tuple) if tuple.elems.is_empty() => has_inputs,
        Type::Tuple(tuple) => tuple.elems.iter().any(is_response_type),
        _ => is_response_type(ok),
    }
}

const RESPONSES: &[&str] = &["Bytes", "Html", "Json", "Message", "Response", "StatusCode"];

fn is_response_type(ty: &Type) -> bool {
    let Type::Path(type_path) = ty else { return false };
    if RESPONSES.iter().any(|name| path_ends(&type_path.path, &[name])) {
        return true;
    }
    matches!(
        first_type_arg(ty, "Option"),
        Some(Type::Path(inner)) if path_ends(&inner.path, &["Message"])
    )
}

pub fn first_type_arg<'a>(ty: &'a Type, wrapper: &str) -> Option<&'a Type> {
    let Type::Path(type_path) = ty else { return None };
    let segment = type_path.path.segments.last()?;
    if segment.ident != wrapper {
        return None;
    }
    let PathArguments::AngleBracketed(args) = &segment.arguments else {
        return None;
    };
    match args.args.first()? {
        GenericArgument::Type(inner) => Some(inner),
        _ => None,
    }
}
