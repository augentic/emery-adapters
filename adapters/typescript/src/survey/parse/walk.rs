//! Walks one module's syntax tree into its `Module`.

use emery_sdk::survey::Lines;
use emery_sdk::survey::code::{
    self, Arg, Assigned, Assignment, Binding, BindingKind, Call, Callee, ClassDecl, Decision,
    Decorated, Dynamic, EnvRead, Export, ExportKind, Import, Imported, Init, Invocation, Link,
    Member, MemberKind, Property, Reexport, Reference, Scalar, Scope, TypeDecl, TypeKind, Use,
};
use oxc_allocator::Allocator;
use oxc_ast::AstKind;
use oxc_ast::ast::{
    Argument, AssignmentExpression, AssignmentOperator, AssignmentTarget, AwaitExpression,
    BinaryOperator, BindingPattern, CallExpression, CatchClause, ChainElement, Class, ClassElement,
    ComputedMemberExpression, ConditionalExpression, Declaration, Decorator, ExportAllDeclaration,
    ExportDeclaration, ExportDefaultDeclaration, ExportDefaultDeclarationKind,
    ExportFromDeclaration, ExportNamedDeclaration, Expression, ExpressionStatement,
    FormalParameters, IdentifierReference, IfStatement, ImportDeclaration,
    ImportDeclarationSpecifier, ImportExpression, ImportOrExportKind, MethodDefinition,
    MethodDefinitionKind, NewExpression, ObjectExpression, ObjectPropertyKind, PropertyDefinition,
    PropertyKey, ReturnStatement, StaticMemberExpression, SwitchStatement, TSAccessibility,
    TSEnumDeclaration, TSInterfaceDeclaration, TSType, TSTypeAliasDeclaration, TSTypeAnnotation,
    TSTypeName, ThrowStatement, UnaryOperator, VariableDeclaration, VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

use super::Module;
use crate::survey::DIALECT;

const INIT_TEXT: usize = 160;
const TIMERS: &[&str] =
    &["setTimeout", "setInterval", "setImmediate", "schedule", "scheduleJob", "cron", "every"];
const WRAPPERS: &[&str] = &["Number", "String", "Boolean", "BigInt", "parseInt", "parseFloat"];

pub fn read(path: &str, text: &str) -> Module {
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(path).unwrap_or_else(|_| SourceType::ts());
    let parsed = Parser::new(&allocator, text, source_type).parse();
    if parsed.diagnostics.has_errors() {
        let first = parsed.diagnostics.errors().next().map(|d| d.message.to_string());
        emery_sdk::tracing::warn!(
            path,
            error = first.as_deref().unwrap_or("unknown"),
            "module did not parse cleanly; read as far as the parser got"
        );
    }

    let mut walker = Walker {
        text,
        starts: std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| u32::try_from(i + 1).unwrap_or(u32::MAX)))
            .collect(),
        module: Module {
            core: code::Module {
                path: path.to_owned(),
                parsed: !parsed.fatal_error,
                ..code::Module::default()
            },
        },
        ..Walker::default()
    };
    walker.visit_program(&parsed.program);
    walker.module
}

#[derive(Default)]
struct Walker<'s> {
    text: &'s str,
    starts: Vec<u32>,
    module: Module,
    frames: Vec<Frame>,
    classes: Vec<String>,
    next_frame: u32,
    arg_nesting: usize,
    positions: Vec<bool>,
    discarded: Option<Span>,
    awaited: Option<Span>,
    bound: Option<Span>,
    chained: Vec<Span>,
    pending_name: Option<String>,
    constructor: bool,
    keyword: Option<&'static str>,
}

impl<'s> Walker<'s> {
    fn line(&self, offset: u32) -> u32 {
        u32::try_from(self.starts.partition_point(|&start| start <= offset)).unwrap_or(u32::MAX)
    }

    fn lines(&self, span: Span) -> Lines {
        let last = span.end.saturating_sub(1).max(span.start);
        Lines {
            start: self.line(span.start),
            end: self.line(last),
        }
    }

    fn slice(&self, start: u32, end: u32) -> &'s str {
        self.text.get(start as usize..end as usize).unwrap_or("")
    }

    fn excerpt(&self, span: Span) -> String {
        first_line(self.slice(span.start, span.end))
    }

    fn initializer(&self, value: Option<&Expression<'_>>) -> (Init, Option<String>) {
        value.map_or((Init::Other, None), |value| {
            (classify(value), Some(self.excerpt(value.span())))
        })
    }

    fn scope(&self) -> Scope {
        self.frames.last().map_or(Scope::Module, |frame| Scope::Function(frame.id))
    }

    fn bind(&mut self, name: String, scope: Scope, kind: BindingKind, span: Span) {
        let lines = self.lines(span);
        self.module.bindings.push(Binding {
            name,
            scope,
            kind,
            lines,
        });
    }

    fn decide(&mut self, span: Span, text: String) {
        let lines = self.lines(span);
        self.module.decisions.push(Decision {
            lines,
            function: self.frames.iter().rev().find_map(|frame| frame.name.clone()),
            class: self.classes.last().cloned(),
            text,
        });
    }

    fn enter_function(&mut self, name: Option<String>, params: &FormalParameters<'_>) {
        let raise = self.arg_nesting > 0 && self.positions.last().copied().unwrap_or(false);
        let depth = self.frames.last().map_or(0, |frame| frame.depth) + usize::from(raise);
        let id = self.next_frame;
        self.next_frame += 1;

        let class = self.classes.last().cloned();
        for param in &params.items {
            let Some(name) = pattern_name(&param.pattern) else { continue };
            let type_path = typed(param.type_annotation.as_deref());
            let property = param.accessibility.is_some() || param.readonly;
            match (&class, self.constructor && property) {
                (Some(class), true) => self.bind(
                    name,
                    Scope::Class(class.clone()),
                    BindingKind::Field {
                        type_path,
                        root: None,
                        init: Init::Other,
                        head: None,
                    },
                    param.span,
                ),
                _ => self.bind(
                    name,
                    Scope::Function(id),
                    BindingKind::Param { type_path },
                    param.span,
                ),
            }
        }

        self.frames.push(Frame {
            id,
            name,
            depth,
            saved_nesting: self.arg_nesting,
            saved_constructor: self.constructor,
        });
        self.arg_nesting = 0;
        self.constructor = false;
    }

    fn leave_function(&mut self) {
        if let Some(frame) = self.frames.pop() {
            self.arg_nesting = frame.saved_nesting;
            self.constructor = frame.saved_constructor;
        }
    }

    fn enter_class(&mut self, class: &Class<'_>) {
        let name =
            class.id.as_ref().map_or_else(|| "<anonymous>".to_owned(), |id| id.name.to_string());
        let lines = self.lines(class.span);
        let bases = bases(class);
        if class.id.is_some() {
            let kind = BindingKind::Class { bases: bases.clone() };
            self.bind(name.clone(), self.scope(), kind, class.span);
        }
        let head = self.lines(Span::new(
            class.decorators.first().map_or(class.span.start, |decorator| decorator.span.start),
            class.body.span.start,
        ));
        for decorator in &class.decorators {
            self.decorate(&name, None, decorator, head, lines);
        }

        let header = self.slice(class.span.start, class.body.span.start).trim_end().to_owned();
        let mut members = Vec::new();
        for element in &class.body.body {
            match element {
                ClassElement::MethodDefinition(method) => {
                    let Some(key) = key_name(&method.key) else { continue };
                    let end =
                        method.value.body.as_ref().map_or(method.span.end, |body| body.span.start);
                    let member_lines = self.lines(method.span);
                    members.push(Member {
                        name: key.clone(),
                        kind: match method.kind {
                            MethodDefinitionKind::Constructor => MemberKind::Constructor,
                            MethodDefinitionKind::Method => MemberKind::Method,
                            MethodDefinitionKind::Get => MemberKind::Getter,
                            MethodDefinitionKind::Set => MemberKind::Setter,
                        },
                        private: hidden(method.accessibility, &key),
                        lines: member_lines,
                        signature: self.slice(method.span.start, end).trim_end().to_owned(),
                        table: None,
                    });
                    let head = self.lines(Span::new(
                        method.decorators.first().map_or(method.span.start, |d| d.span.start),
                        end,
                    ));
                    for decorator in &method.decorators {
                        self.decorate(&name, Some(&key), decorator, head, member_lines);
                    }
                }
                ClassElement::PropertyDefinition(property) => {
                    let Some(key) = key_name(&property.key) else { continue };
                    let end = property
                        .value
                        .as_ref()
                        .map_or(property.span.end, |value| value.span().start);
                    let signature = self
                        .slice(property.span.start, end)
                        .trim_end()
                        .trim_end_matches(['=', ';'])
                        .trim_end()
                        .to_owned();
                    let value = property.value.as_ref();
                    let (init, head) = self.initializer(value);
                    let table = value.filter(|value| table(value) && !empty(value)).map(|_| {
                        self.slice(property.span.start, property.span.end)
                            .trim_end()
                            .trim_end_matches(';')
                            .trim_end()
                            .to_owned()
                    });
                    members.push(Member {
                        name: key.clone(),
                        kind: MemberKind::Field,
                        private: hidden(property.accessibility, &key),
                        lines: self.lines(property.span),
                        signature,
                        table,
                    });
                    self.bind(
                        key,
                        Scope::Class(name.clone()),
                        BindingKind::Field {
                            type_path: typed(property.type_annotation.as_deref()),
                            root: property.value.as_ref().and_then(head_path),
                            init,
                            head,
                        },
                        property.span,
                    );
                }
                _ => {}
            }
        }

        self.module.classes.push(ClassDecl {
            name: name.clone(),
            exported: false,
            lines,
            header,
            bases,
            members,
        });
        self.classes.push(name);
    }

    fn decorate(
        &mut self, class: &str, member: Option<&str>, decorator: &Decorator<'_>, head: Lines,
        lines: Lines,
    ) {
        let Some(callee) = callee(&decorator.expression) else { return };
        let literal = callee
            .links
            .last()
            .and_then(|link| link.call.as_ref())
            .or(callee.head_call.as_ref())
            .and_then(|invocation| invocation.literal.clone())
            .or_else(|| object_path(&decorator.expression));
        self.module.decorated.push(Decorated {
            class: Some(class.to_owned()),
            member: member.map(str::to_owned),
            name: callee.path(),
            literal,
            keywords: Vec::new(),
            head,
            lines,
        });
    }

    fn record_call(
        &mut self, callee_expr: &Expression<'_>, arguments: &[Argument<'_>], constructs: bool,
        span: Span,
    ) -> Option<&Call> {
        let callee = callee(callee_expr)?;
        let literal = arguments.first().and_then(|a| a.as_expression()).and_then(string_value);
        if !callee.structural(literal.as_deref(), &DIALECT)
            && let Some(inner) = inner_call(callee_expr)
        {
            self.chained.push(inner);
        }
        let args = arguments.iter().map(|argument| self.arg(argument)).collect();
        let lines = self.lines(span);
        if TIMERS.contains(&callee.method()) {
            let text = self.excerpt(span);
            self.decide(span, text);
        }
        self.module.calls.push(Call {
            callee,
            constructs,
            args,
            depth: self.frames.last().map_or(0, |frame| frame.depth),
            value: if self.discarded == Some(span) {
                Use::Discarded
            } else if self.awaited == Some(span) {
                Use::Awaited
            } else if self.bound == Some(span) {
                Use::Bound
            } else {
                Use::Consumed
            },
            inner: self.chained.contains(&span),
            frames: self.frames.iter().map(|frame| frame.id).collect(),
            function: self.frames.iter().rev().find_map(|frame| frame.name.clone()),
            class: self.classes.last().cloned(),
            lines,
        });
        self.module.calls.last()
    }

    fn arg(&self, argument: &Argument<'_>) -> Arg {
        let lines = self.lines(argument.span());
        let head = self.excerpt(argument.span());
        let Some(expr) = argument.as_expression() else {
            return Arg {
                keyword: None,
                literal: None,
                root: None,
                called: false,
                inner: None,
                function: false,
                properties: Vec::new(),
                head,
                lines,
            };
        };
        Arg {
            keyword: None,
            literal: string_value(expr),
            root: head_path(expr),
            called: matches!(core(expr), Core::Call(_) | Core::New(_)),
            inner: inner(expr),
            function: fn_valued(expr),
            properties: properties(expr),
            head,
            lines,
        }
    }

    fn import(&mut self, local: &str, specifier: &str, imported: Imported, type_only: bool) {
        self.module.imports.push(Import {
            local: local.to_owned(),
            specifier: specifier.to_owned(),
            imported,
            type_only,
            target: None,
        });
    }

    fn dynamic(&mut self, source: Option<&Expression<'_>>, span: Span) {
        let lines = self.lines(span);
        self.module.dynamic.push(Dynamic {
            lines,
            specifier: source.and_then(literal_head),
            scope: None,
        });
    }

    fn export(&mut self, name: &str, local: Option<&str>, kind: ExportKind, span: Span) {
        let lines = self.lines(span);
        self.module.exports.push(Export {
            name: name.to_owned(),
            local: local.map(str::to_owned),
            kind,
            lines,
        });
    }

    fn export_declaration(&mut self, declaration: &Declaration<'_>, span: Span) {
        match declaration {
            Declaration::FunctionDeclaration(function) => {
                if let Some(id) = &function.id {
                    self.export(&id.name, None, ExportKind::Function, span);
                }
            }
            Declaration::ClassDeclaration(class) => {
                if let Some(id) = &class.id {
                    self.export(&id.name, None, ExportKind::Class, span);
                }
            }
            Declaration::VariableDeclaration(declaration) => {
                for declarator in &declaration.declarations {
                    if let Some(name) = pattern_name(&declarator.id) {
                        self.export(&name, None, ExportKind::Value, declarator.span);
                    }
                }
            }
            Declaration::TSTypeAliasDeclaration(alias) => {
                self.export(&alias.id.name, None, ExportKind::Type, span);
            }
            Declaration::TSInterfaceDeclaration(interface) => {
                self.export(&interface.id.name, None, ExportKind::Type, span);
            }
            Declaration::TSEnumDeclaration(declaration) => {
                self.export(&declaration.id.name, None, ExportKind::Type, span);
            }
            _ => {}
        }
    }

    fn type_decl(&mut self, name: &str, kind: TypeKind, span: Span) {
        let lines = self.lines(span);
        let text = self.slice(span.start, span.end).to_owned();
        self.module.types.push(TypeDecl {
            name: name.to_owned(),
            kind,
            exported: false,
            lines,
            text,
        });
    }

    fn env_read(&mut self, key: &str, span: Span) {
        let lines = self.lines(span);
        self.module.env.push(EnvRead {
            key: key.to_owned(),
            lines,
        });
    }
}

impl<'a> Visit<'a> for Walker<'_> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        match kind {
            AstKind::Function(function) => {
                let declared = function.id.as_ref().map(|id| id.name.to_string());
                if let Some(name) = &declared {
                    self.bind(name.clone(), self.scope(), BindingKind::Function, function.span);
                }
                let name = declared.or_else(|| self.pending_name.take());
                self.enter_function(name, &function.params);
            }
            AstKind::ArrowFunctionExpression(arrow) => {
                let name = self.pending_name.take();
                self.enter_function(name, &arrow.params);
            }
            AstKind::Class(class) => self.enter_class(class),
            _ => {}
        }
    }

    fn leave_node(&mut self, kind: AstKind<'a>) {
        match kind {
            AstKind::Function(_) | AstKind::ArrowFunctionExpression(_) => self.leave_function(),
            AstKind::Class(_) => {
                self.classes.pop();
            }
            _ => {}
        }
    }

    fn visit_arguments(&mut self, it: &oxc_allocator::Vec<'a, Argument<'a>>) {
        self.arg_nesting += 1;
        walk::walk_arguments(self, it);
        self.arg_nesting -= 1;
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if is_require(&it.callee) {
            let argument = it.arguments.first().and_then(|a| a.as_expression());
            if argument.and_then(string_value).is_none() {
                self.dynamic(argument, it.span);
            }
        }
        let handler = self
            .record_call(&it.callee, &it.arguments, false, it.span)
            .is_some_and(|call| !call.structural(&DIALECT));
        self.positions.push(handler);
        walk::walk_call_expression(self, it);
        self.positions.pop();
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        let handler = self
            .record_call(&it.callee, &it.arguments, true, it.span)
            .is_some_and(|call| !call.structural(&DIALECT));
        self.positions.push(handler);
        walk::walk_new_expression(self, it);
        self.positions.pop();
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if it.operator == AssignmentOperator::Assign
            && let AssignmentTarget::StaticMemberExpression(target) = &it.left
            && let Expression::Identifier(object) = bare(&target.object)
        {
            let lines = self.lines(it.span);
            self.module.assignments.push(Assignment {
                object: object.name.to_string(),
                member: target.property.name.to_string(),
                value: assigned(&it.right),
                frames: self.frames.iter().map(|frame| frame.id).collect(),
                lines,
            });
        }
        walk::walk_assignment_expression(self, it);
    }

    fn visit_expression_statement(&mut self, it: &ExpressionStatement<'a>) {
        self.discarded = match core(&it.expression) {
            Core::Call(call) => Some(call.span),
            Core::New(new) => Some(new.span),
            Core::Other(_) => None,
        };
        walk::walk_expression_statement(self, it);
    }

    fn visit_await_expression(&mut self, it: &AwaitExpression<'a>) {
        self.awaited = match core(&it.argument) {
            Core::Call(call) => Some(call.span),
            Core::New(new) => Some(new.span),
            Core::Other(_) => None,
        };
        walk::walk_await_expression(self, it);
    }

    fn visit_if_statement(&mut self, it: &IfStatement<'a>) {
        let text = format!("if ({})", self.excerpt(it.test.span()));
        self.decide(it.span, text);
        walk::walk_if_statement(self, it);
    }

    fn visit_switch_statement(&mut self, it: &SwitchStatement<'a>) {
        let text = format!("switch ({})", self.excerpt(it.discriminant.span()));
        self.decide(it.span, text);
        walk::walk_switch_statement(self, it);
    }

    fn visit_conditional_expression(&mut self, it: &ConditionalExpression<'a>) {
        let text = format!("{} ? …", self.excerpt(it.test.span()));
        self.decide(it.span, text);
        walk::walk_conditional_expression(self, it);
    }

    fn visit_throw_statement(&mut self, it: &ThrowStatement<'a>) {
        let text = self.excerpt(it.span);
        self.decide(it.span, text);
        walk::walk_throw_statement(self, it);
    }

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        if it.argument.is_some() {
            let lines = self.lines(it.span);
            self.module.returns.push(lines);
        }
        walk::walk_return_statement(self, it);
    }

    fn visit_catch_clause(&mut self, it: &CatchClause<'a>) {
        let text = it.param.as_ref().map_or_else(
            || "catch".to_owned(),
            |param| format!("catch ({})", self.excerpt(param.pattern.span())),
        );
        self.decide(it.span, text);
        walk::walk_catch_clause(self, it);
    }

    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        let outer = self.keyword.replace(it.kind.as_str());
        walk::walk_variable_declaration(self, it);
        self.keyword = outer;
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        let init = it.init.as_ref();
        let call = init
            .is_some_and(|init| matches!(core(init), Core::Call(_) | Core::New(_)))
            .then_some(self.module.calls.len());
        let root = init.and_then(head_path);
        let string = init.and_then(string_value);
        let type_path = typed(it.type_annotation.as_deref());
        let (kind, head) = self.initializer(init);
        let required = init.and_then(|init| match core(init) {
            Core::Call(call) if is_require(&call.callee) => {
                call.arguments.first().and_then(|a| a.as_expression()).and_then(string_value)
            }
            _ => None,
        });
        if kind == Init::Function {
            self.pending_name = pattern_name(&it.id);
        }

        let scope = self.scope();
        match &it.id {
            BindingPattern::BindingIdentifier(id) => {
                if let Some(specifier) = &required {
                    self.import(&id.name, specifier, Imported::Whole, false);
                }
                let table = init.filter(|init| table(init) && !empty(init)).map(|_| {
                    let keyword = self.keyword.unwrap_or("const");
                    format!("{keyword} {}", self.slice(it.span.start, it.span.end))
                });
                self.bind(
                    id.name.to_string(),
                    scope,
                    BindingKind::Value {
                        root,
                        type_path,
                        call,
                        string,
                        init: kind,
                        head,
                        table,
                    },
                    it.span,
                );
            }
            BindingPattern::ObjectPattern(pattern) => {
                for property in &pattern.properties {
                    let Some(key) = key_name(&property.key) else { continue };
                    let Some(local) = pattern_name(&property.value) else { continue };
                    if let Some(specifier) = &required {
                        self.import(&local, specifier, Imported::Named(key.clone()), false);
                    }
                    let root = root.as_ref().map(|root| {
                        let mut path = root.clone();
                        path.push(key);
                        path
                    });
                    self.bind(
                        local,
                        scope.clone(),
                        BindingKind::Value {
                            root,
                            type_path: None,
                            call: None,
                            string: None,
                            init: Init::Other,
                            head: None,
                            table: None,
                        },
                        property.span,
                    );
                }
            }
            _ => {}
        }
        self.bound = init.and_then(|init| match core(init) {
            Core::Call(call) => Some(call.span),
            Core::New(new) => Some(new.span),
            Core::Other(_) => None,
        });
        walk::walk_variable_declarator(self, it);
    }

    fn visit_method_definition(&mut self, it: &MethodDefinition<'a>) {
        self.pending_name = key_name(&it.key);
        self.constructor = it.kind == MethodDefinitionKind::Constructor;
        walk::walk_method_definition(self, it);
        self.constructor = false;
        self.pending_name = None;
    }

    fn visit_property_definition(&mut self, it: &PropertyDefinition<'a>) {
        if it.value.as_ref().is_some_and(is_function) {
            self.pending_name = key_name(&it.key);
        }
        walk::walk_property_definition(self, it);
        self.pending_name = None;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let line = self.line(it.span.start);
        self.module.references.push(Reference {
            name: it.name.to_string(),
            line,
        });
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if is_process_env(&it.object) {
            self.env_read(&it.property.name, it.span);
        }
        walk::walk_static_member_expression(self, it);
    }

    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        if is_process_env(&it.object)
            && let Some(key) = string_value(&it.expression)
        {
            self.env_read(&key, it.span);
        }
        walk::walk_computed_member_expression(self, it);
    }

    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        if let Some(specifier) = it.source.value.as_str() {
            let type_only = it.import_kind == ImportOrExportKind::Type;
            match &it.specifiers {
                None => self.import("", specifier, Imported::Effect, false),
                Some(specifiers) => {
                    for specifier_node in specifiers {
                        match specifier_node {
                            ImportDeclarationSpecifier::ImportSpecifier(s) => self.import(
                                &s.local.name,
                                specifier,
                                Imported::Named(s.imported.name().to_string()),
                                type_only || s.import_kind == ImportOrExportKind::Type,
                            ),
                            ImportDeclarationSpecifier::ImportDefaultSpecifier(s) => {
                                self.import(&s.local.name, specifier, Imported::Default, type_only);
                            }
                            ImportDeclarationSpecifier::ImportNamespaceSpecifier(s) => {
                                self.import(&s.local.name, specifier, Imported::Whole, type_only);
                            }
                        }
                    }
                }
            }
        }
        walk::walk_import_declaration(self, it);
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        if let Some(specifier) = string_value(&it.source) {
            self.import("", &specifier, Imported::Effect, false);
        } else {
            self.dynamic(Some(&it.source), it.span);
        }
        walk::walk_import_expression(self, it);
    }

    fn visit_export_declaration(&mut self, it: &ExportDeclaration<'a>) {
        self.export_declaration(&it.declaration, it.span);
        walk::walk_export_declaration(self, it);
    }

    fn visit_export_named_declaration(&mut self, it: &ExportNamedDeclaration<'a>) {
        let type_only = it.export_kind == ImportOrExportKind::Type;
        for specifier in &it.specifiers {
            let kind = if type_only || specifier.export_kind == ImportOrExportKind::Type {
                ExportKind::Type
            } else {
                ExportKind::Unknown
            };
            let local = specifier.local.name().to_string();
            self.export(&specifier.exported.name(), Some(&local), kind, specifier.span);
        }
        walk::walk_export_named_declaration(self, it);
    }

    fn visit_export_from_declaration(&mut self, it: &ExportFromDeclaration<'a>) {
        if let Some(specifier) = it.source.value.as_str() {
            let names = it
                .specifiers
                .iter()
                .map(|s| (s.local.name().to_string(), s.exported.name().to_string()))
                .collect();
            self.module.reexports.push(Reexport {
                specifier: specifier.to_owned(),
                names: Some(names),
                type_only: it.export_kind == ImportOrExportKind::Type,
                target: None,
            });
        }
        walk::walk_export_from_declaration(self, it);
    }

    fn visit_export_all_declaration(&mut self, it: &ExportAllDeclaration<'a>) {
        if let Some(specifier) = it.source.value.as_str() {
            self.module.reexports.push(Reexport {
                specifier: specifier.to_owned(),
                names: None,
                type_only: it.export_kind == ImportOrExportKind::Type,
                target: None,
            });
        }
        walk::walk_export_all_declaration(self, it);
    }

    fn visit_export_default_declaration(&mut self, it: &ExportDefaultDeclaration<'a>) {
        match &it.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                let local = function.id.as_ref().map(|id| id.name.to_string());
                self.export("default", local.as_deref(), ExportKind::Function, it.span);
            }
            ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                let local = class.id.as_ref().map(|id| id.name.to_string());
                self.export("default", local.as_deref(), ExportKind::Class, it.span);
            }
            ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => {
                self.export("default", None, ExportKind::Type, it.span);
            }
            other => match other.as_expression() {
                Some(Expression::Identifier(id)) => {
                    self.export("default", Some(&id.name), ExportKind::Unknown, it.span);
                }
                _ => self.export("default", None, ExportKind::Value, it.span),
            },
        }
        walk::walk_export_default_declaration(self, it);
    }

    fn visit_ts_interface_declaration(&mut self, it: &TSInterfaceDeclaration<'a>) {
        self.type_decl(&it.id.name, TypeKind::Interface, it.span);
        walk::walk_ts_interface_declaration(self, it);
    }

    fn visit_ts_type_alias_declaration(&mut self, it: &TSTypeAliasDeclaration<'a>) {
        self.type_decl(&it.id.name, TypeKind::Alias, it.span);
        walk::walk_ts_type_alias_declaration(self, it);
    }

    fn visit_ts_enum_declaration(&mut self, it: &TSEnumDeclaration<'a>) {
        self.type_decl(&it.id.name, TypeKind::Enum, it.span);
        walk::walk_ts_enum_declaration(self, it);
    }
}

struct Frame {
    id: u32,
    name: Option<String>,
    depth: usize,
    saved_nesting: usize,
    saved_constructor: bool,
}

fn hidden(accessibility: Option<TSAccessibility>, key: &str) -> bool {
    matches!(accessibility, Some(TSAccessibility::Private | TSAccessibility::Protected))
        || key.starts_with('#')
}

fn bases(class: &Class<'_>) -> Vec<String> {
    class
        .heritage
        .as_ref()
        .and_then(|heritage| head_path(&heritage.expression)?.pop())
        .into_iter()
        .collect()
}

fn inner(expr: &Expression<'_>) -> Option<String> {
    let leading = |arguments: &[Argument<'_>]| {
        arguments.first().and_then(|a| a.as_expression()).and_then(string_value)
    };
    match core(expr) {
        Core::Call(call) => leading(&call.arguments),
        Core::New(new) => leading(&new.arguments),
        Core::Other(Expression::ArrayExpression(array)) => {
            array.elements.first().and_then(|e| e.as_expression()).and_then(string_value)
        }
        Core::Other(_) => None,
    }
}

fn typed(annotation: Option<&TSTypeAnnotation<'_>>) -> Option<Vec<String>> {
    type_path(&annotation?.type_annotation)
}

fn bare<'a, 'b>(expr: &'b Expression<'a>) -> &'b Expression<'a> {
    match expr {
        Expression::ParenthesizedExpression(e) => bare(&e.expression),
        Expression::TSAsExpression(e) => bare(&e.expression),
        Expression::TSSatisfiesExpression(e) => bare(&e.expression),
        Expression::TSNonNullExpression(e) => bare(&e.expression),
        Expression::TSTypeAssertion(e) => bare(&e.expression),
        Expression::TSInstantiationExpression(e) => bare(&e.expression),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::TSNonNullExpression(e) => bare(&e.expression),
            _ => expr,
        },
        other => other,
    }
}

enum Core<'a, 'b> {
    Call(&'b CallExpression<'a>),
    New(&'b NewExpression<'a>),
    Other(&'b Expression<'a>),
}

fn core<'a, 'b>(expr: &'b Expression<'a>) -> Core<'a, 'b> {
    let expr = bare(expr);
    match expr {
        Expression::AwaitExpression(e) => core(&e.argument),
        Expression::UnaryExpression(e)
            if matches!(e.operator, UnaryOperator::Void | UnaryOperator::LogicalNot) =>
        {
            core(&e.argument)
        }
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => Core::Call(call),
            _ => Core::Other(expr),
        },
        Expression::CallExpression(call) => Core::Call(call),
        Expression::NewExpression(new) => Core::New(new),
        other => Core::Other(other),
    }
}

fn is_function(expr: &Expression<'_>) -> bool {
    matches!(
        core(expr),
        Core::Other(Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_))
    )
}

fn classify(expr: &Expression<'_>) -> Init {
    if is_function(expr) {
        return Init::Function;
    }
    if reads_env(expr) {
        return Init::Env;
    }
    match core(expr) {
        Core::Other(Expression::RegExpLiteral(_)) => Init::Pattern,
        Core::New(new) if is_regexp(&new.callee) && all_literal(&new.arguments) => Init::Pattern,
        Core::Other(other) if literal(other) || settings(other) => Init::Literal,
        Core::Call(call) if wraps(call) => Init::Literal,
        Core::Call(call) if is_require(&call.callee) => Init::Construction,
        Core::Call(call) => invoked(&call.arguments),
        Core::New(new) => invoked(&new.arguments),
        Core::Other(Expression::ImportExpression(_)) => Init::Construction,
        Core::Other(_) => Init::Other,
    }
}

fn invoked(arguments: &[Argument<'_>]) -> Init {
    let mut exprs = arguments.iter().filter_map(Argument::as_expression);
    let spelled = exprs.clone().any(spelled);
    if spelled && !exprs.any(fn_valued) { Init::Definition } else { Init::Construction }
}

fn literal(expr: &Expression<'_>) -> bool {
    match bare(expr) {
        Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::RegExpLiteral(_)
        | Expression::StringLiteral(_) => true,
        Expression::Identifier(id) => matches!(id.name.as_str(), "undefined" | "Infinity" | "NaN"),
        Expression::TemplateLiteral(template) => template.expressions.iter().all(literal),
        Expression::ArrayExpression(array) => {
            array.elements.iter().all(|element| element.as_expression().is_some_and(literal))
        }
        Expression::ObjectExpression(object) => {
            object.properties.iter().all(|property| match property {
                ObjectPropertyKind::ObjectProperty(p) => literal(&p.value),
                ObjectPropertyKind::MethodProperty(_) | ObjectPropertyKind::SpreadProperty(_) => {
                    false
                }
            })
        }
        Expression::UnaryExpression(unary) => {
            matches!(
                unary.operator,
                UnaryOperator::UnaryNegation
                    | UnaryOperator::UnaryPlus
                    | UnaryOperator::LogicalNot
                    | UnaryOperator::BitwiseNot
            ) && literal(&unary.argument)
        }
        Expression::BinaryExpression(binary) => literal(&binary.left) && literal(&binary.right),
        Expression::LogicalExpression(logical) => literal(&logical.left) && literal(&logical.right),
        Expression::ConditionalExpression(conditional) => {
            literal(&conditional.test)
                && literal(&conditional.consequent)
                && literal(&conditional.alternate)
        }
        Expression::CallExpression(call) => wraps(call),
        _ => false,
    }
}

fn assigned(expr: &Expression<'_>) -> Assigned {
    if let Some(scalar) = scalar(expr) {
        return Assigned::Literal(scalar);
    }
    match core(expr) {
        Core::New(new) => head_path(&new.callee).map_or(Assigned::Other, Assigned::Construction),
        Core::Other(
            other @ (Expression::Identifier(_) | Expression::StaticMemberExpression(_)),
        ) => head_path(other).map_or(Assigned::Other, Assigned::Read),
        Core::Call(_) | Core::Other(_) => Assigned::Other,
    }
}

// The kind of a literal, a negated or signed number and a template with no
// substitution among them.
fn scalar(expr: &Expression<'_>) -> Option<Scalar> {
    match bare(expr) {
        Expression::NumericLiteral(number) => {
            Some(if number.value.fract() == 0.0 { Scalar::Integer } else { Scalar::Float })
        }
        Expression::BigIntLiteral(_) => Some(Scalar::Integer),
        Expression::StringLiteral(_) => Some(Scalar::String),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
            Some(Scalar::String)
        }
        Expression::BooleanLiteral(_) => Some(Scalar::Boolean),
        Expression::UnaryExpression(unary)
            if matches!(
                unary.operator,
                UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus
            ) =>
        {
            scalar(&unary.argument).filter(|kind| matches!(kind, Scalar::Integer | Scalar::Float))
        }
        _ => None,
    }
}

fn settings(expr: &Expression<'_>) -> bool {
    fn plain(expr: &Expression<'_>) -> bool {
        match bare(expr) {
            Expression::Identifier(_) | Expression::StaticMemberExpression(_) => true,
            other => is_function(other) || literal(other) || settings(other),
        }
    }
    let (mut any, mut all) = (false, true);
    match bare(expr) {
        Expression::ObjectExpression(object) => {
            for property in &object.properties {
                match property {
                    ObjectPropertyKind::ObjectProperty(p) => {
                        any |= literal(&p.value);
                        all &= plain(&p.value);
                    }
                    ObjectPropertyKind::MethodProperty(_) => {}
                    ObjectPropertyKind::SpreadProperty(_) => all = false,
                }
            }
        }
        Expression::ArrayExpression(array) => {
            for element in &array.elements {
                match element.as_expression() {
                    Some(value) => {
                        any |= literal(value);
                        all &= plain(value);
                    }
                    None => all = false,
                }
            }
        }
        _ => return false,
    }
    any && all
}

fn table(expr: &Expression<'_>) -> bool {
    fn datum(expr: &Expression<'_>) -> bool {
        match bare(expr) {
            Expression::Identifier(_) | Expression::StaticMemberExpression(_) => true,
            other => literal(other) || table(other),
        }
    }
    match bare(expr) {
        Expression::ObjectExpression(object) => {
            object.properties.iter().all(|property| match property {
                ObjectPropertyKind::ObjectProperty(p) => datum(&p.value),
                ObjectPropertyKind::MethodProperty(_) | ObjectPropertyKind::SpreadProperty(_) => {
                    false
                }
            })
        }
        Expression::ArrayExpression(array) => {
            array.elements.iter().all(|element| element.as_expression().is_some_and(datum))
        }
        _ => false,
    }
}

fn empty(expr: &Expression<'_>) -> bool {
    match bare(expr) {
        Expression::ObjectExpression(object) => object.properties.is_empty(),
        Expression::ArrayExpression(array) => array.elements.is_empty(),
        _ => false,
    }
}

fn wraps(call: &CallExpression<'_>) -> bool {
    matches!(&call.callee, Expression::Identifier(id) if WRAPPERS.contains(&id.name.as_str()))
        && !call.arguments.is_empty()
        && all_literal(&call.arguments)
}

fn all_literal(arguments: &[Argument<'_>]) -> bool {
    arguments.iter().all(|argument| argument.as_expression().is_some_and(literal))
}

fn spelled(expr: &Expression<'_>) -> bool {
    match bare(expr) {
        Expression::ArrayExpression(_)
        | Expression::ObjectExpression(_)
        | Expression::TemplateLiteral(_) => true,
        other => literal(other),
    }
}

fn is_require(callee: &Expression<'_>) -> bool {
    matches!(callee, Expression::Identifier(id) if id.name.as_str() == "require")
}

fn is_regexp(callee: &Expression<'_>) -> bool {
    matches!(callee, Expression::Identifier(id) if id.name.as_str() == "RegExp")
}

fn reads_env(expr: &Expression<'_>) -> bool {
    struct Finder(bool);

    impl<'a> Visit<'a> for Finder {
        fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
            self.0 |= is_process_env(&it.object);
            walk::walk_static_member_expression(self, it);
        }

        fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
            self.0 |= is_process_env(&it.object) && string_value(&it.expression).is_some();
            walk::walk_computed_member_expression(self, it);
        }
    }

    let mut finder = Finder(false);
    finder.visit_expression(expr);
    finder.0
}

fn first_line(text: &str) -> String {
    let (first, more) = text.split_once('\n').map_or((text, false), |(first, _)| (first, true));
    let first = first.trim_end();
    match first.char_indices().nth(INIT_TEXT) {
        Some((cut, _)) => format!("{}…", first[..cut].trim_end()),
        None if more => format!("{first}…"),
        None => first.to_owned(),
    }
}

fn inner_call(callee_expr: &Expression<'_>) -> Option<Span> {
    let object = match bare(callee_expr) {
        Expression::StaticMemberExpression(member) => &member.object,
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(member) => &member.object,
            _ => return None,
        },
        _ => return None,
    };
    match core(object) {
        Core::Call(call) => Some(call.span),
        Core::New(new) => Some(new.span),
        Core::Other(_) => None,
    }
}

fn callee(expr: &Expression<'_>) -> Option<Callee> {
    match bare(expr) {
        Expression::Identifier(id) => Some(Callee {
            head: id.name.to_string(),
            head_call: None,
            links: Vec::new(),
        }),
        Expression::ThisExpression(_) => Some(Callee {
            head: DIALECT.self_name.to_owned(),
            head_call: None,
            links: Vec::new(),
        }),
        Expression::StaticMemberExpression(member) => {
            let mut callee = callee(&member.object)?;
            callee.links.push(Link {
                name: member.property.name.to_string(),
                call: None,
            });
            Some(callee)
        }
        Expression::CallExpression(call) => Some(called(callee(&call.callee)?, &call.arguments)),
        Expression::NewExpression(new) => Some(called(callee(&new.callee)?, &new.arguments)),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => {
                Some(called(callee(&call.callee)?, &call.arguments))
            }
            other => callee(other.as_member_expression()?.as_expression()),
        },
        Expression::AwaitExpression(e) => callee(&e.argument),
        _ => None,
    }
}

fn called(mut callee: Callee, arguments: &[Argument<'_>]) -> Callee {
    let literal = arguments.first().and_then(|a| a.as_expression()).and_then(string_value);
    let invocation = Invocation { literal };
    match callee.links.last_mut() {
        Some(link) => link.call = Some(invocation),
        None => callee.head_call = Some(invocation),
    }
    callee
}

fn head_path(expr: &Expression<'_>) -> Option<Vec<String>> {
    callee(expr).map(Callee::path)
}

fn string_value(expr: &Expression<'_>) -> Option<String> {
    match bare(expr) {
        Expression::StringLiteral(literal) => literal.value.as_str().map(str::to_owned),
        Expression::TemplateLiteral(template) => {
            template.single_quasi().and_then(|quasi| quasi.as_str().map(str::to_owned))
        }
        _ => None,
    }
}

fn object_path(expr: &Expression<'_>) -> Option<String> {
    let Expression::CallExpression(call) = bare(expr) else { return None };
    let Expression::ObjectExpression(object) = bare(call.arguments.first()?.as_expression()?)
    else {
        return None;
    };
    object.properties.iter().find_map(|property| match property {
        ObjectPropertyKind::ObjectProperty(p) if key_name(&p.key).as_deref() == Some("path") => {
            string_value(&p.value)
        }
        _ => None,
    })
}

fn properties(expr: &Expression<'_>) -> Vec<Property> {
    fn collect(object: &ObjectExpression<'_>, prefix: &str, out: &mut Vec<Property>) {
        for property in &object.properties {
            let ObjectPropertyKind::ObjectProperty(p) = property else { continue };
            let Some(name) = key_name(&p.key) else { continue };
            let key = if prefix.is_empty() { name } else { format!("{prefix}.{name}") };
            match bare(&p.value) {
                Expression::ObjectExpression(nested) => collect(nested, &key, out),
                value => {
                    if let Some(literal) = string_value(value) {
                        out.push(Property {
                            key,
                            value: literal,
                            relative: false,
                        });
                    } else if let Some(path) = module_relative(value) {
                        out.push(Property {
                            key,
                            value: path,
                            relative: true,
                        });
                    }
                }
            }
        }
    }
    let Expression::ObjectExpression(object) = bare(expr) else { return Vec::new() };
    let mut out = Vec::new();
    collect(object, "", &mut out);
    out
}

fn module_relative(expr: &Expression<'_>) -> Option<String> {
    match bare(expr) {
        Expression::CallExpression(call) => {
            if !matches!(callee(&call.callee)?.method(), "join" | "resolve") {
                return None;
            }
            let mut arguments = call.arguments.iter().map(Argument::as_expression);
            if !arguments.next()?.is_some_and(is_module_dir) {
                return None;
            }
            let segments: Option<Vec<String>> =
                arguments.map(|argument| argument.and_then(string_value)).collect();
            Some(segments?.join("/"))
        }
        Expression::TemplateLiteral(template) => {
            let [head] = template.expressions.as_slice() else { return None };
            let [lead, tail] = template.quasis.as_slice() else { return None };
            (is_module_dir(head) && lead.value.cooked?.is_empty())
                .then(|| tail.value.cooked?.as_str().map(str::to_owned))
                .flatten()
        }
        Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
            is_module_dir(&binary.left).then(|| string_value(&binary.right)).flatten()
        }
        _ => None,
    }
}

fn literal_head(expr: &Expression<'_>) -> Option<String> {
    let lead = match bare(expr) {
        Expression::TemplateLiteral(template) => {
            template.quasis.first()?.value.cooked?.as_str()?.to_owned()
        }
        Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
            string_value(&binary.left)?
        }
        _ => return None,
    };
    if !lead.starts_with('.') {
        return None;
    }
    let (dir, _) = lead.rsplit_once('/')?;
    Some(dir.to_owned())
}

fn is_module_dir(expr: &Expression<'_>) -> bool {
    match bare(expr) {
        Expression::Identifier(id) => id.name == "__dirname",
        Expression::StaticMemberExpression(member) => {
            member.property.name == "dirname"
                && matches!(bare(&member.object), Expression::ImportMeta(_))
        }
        _ => false,
    }
}

fn fn_valued(expr: &Expression<'_>) -> bool {
    match bare(expr) {
        Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_) => true,
        Expression::ObjectExpression(object) => {
            object.properties.iter().any(|property| match property {
                ObjectPropertyKind::ObjectProperty(p) => fn_valued(&p.value),
                ObjectPropertyKind::MethodProperty(_) => true,
                ObjectPropertyKind::SpreadProperty(_) => false,
            })
        }
        Expression::CallExpression(call) => {
            callee(&call.callee).is_some_and(|callee| !callee.structural(None, &DIALECT))
                && call.arguments.iter().any(|a| a.as_expression().is_some_and(fn_valued))
        }
        Expression::AwaitExpression(e) => fn_valued(&e.argument),
        _ => false,
    }
}

fn type_path(ty: &TSType<'_>) -> Option<Vec<String>> {
    match ty {
        TSType::TSTypeReference(reference) => type_name_path(&reference.type_name),
        _ => None,
    }
}

fn type_name_path(name: &TSTypeName<'_>) -> Option<Vec<String>> {
    match name {
        TSTypeName::IdentifierReference(id) => Some(vec![id.name.to_string()]),
        TSTypeName::QualifiedName(qualified) => {
            let mut path = type_name_path(&qualified.left)?;
            path.push(qualified.right.name.to_string());
            Some(path)
        }
        TSTypeName::ThisExpression(_) => None,
    }
}

fn pattern_name(pattern: &BindingPattern<'_>) -> Option<String> {
    match pattern {
        BindingPattern::BindingIdentifier(id) => Some(id.name.to_string()),
        BindingPattern::AssignmentPattern(assignment) => pattern_name(&assignment.left),
        _ => None,
    }
}

fn key_name(key: &PropertyKey<'_>) -> Option<String> {
    match key {
        PropertyKey::PrivateIdentifier(id) => Some(format!("#{}", id.name)),
        other => other.static_name().and_then(|name| name.as_str().map(str::to_owned)),
    }
}

fn is_process_env(object: &Expression<'_>) -> bool {
    matches!(
        object,
        Expression::StaticMemberExpression(member)
            if member.property.name.as_str() == "env"
                && matches!(&member.object, Expression::Identifier(id) if id.name.as_str() == "process")
    )
}
