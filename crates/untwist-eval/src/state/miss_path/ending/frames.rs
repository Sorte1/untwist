use oxc_ast::ast::{
    ArrowFunctionBody, ArrowFunctionExpression, AssignmentExpression, AssignmentTarget,
    AssignmentTargetPattern, BinaryExpression, BindingIdentifier, BindingPattern, CallExpression,
    Class, DoWhileStatement, Expression, ForInStatement, ForOfStatement, ForStatement,
    FormalParameters, Function, IdentifierReference, MemberExpression, ReturnStatement,
    SimpleAssignmentTarget, SpreadElement, Statement, UpdateExpression, VariableDeclaration,
    VariableDeclarationKind, VariableDeclarator, WhileStatement, WithStatement,
};
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::visit_js::{walk_js, VisitJs};

use super::super::names::INTRINSICS;
use super::values::{static_key, Callee, Reader, Value};
use super::{named, written_name};
use crate::stack;

const ARGUMENTS: &str = "arguments";
const EVAL: &str = "eval";
pub(super) const DEEPEST_NEST: usize = 64;

#[derive(Debug)]
pub(super) struct Write<'a> {
    pub(super) value: Value<'a>,
    pub(super) span: Span,
    pub(super) settled: bool,
}

#[derive(Debug, Default)]
pub(super) struct Locals<'a> {
    pub(super) params: FxHashSet<&'a str>,
    pub(super) owned: FxHashSet<&'a str>,
    pub(super) inside: FxHashSet<&'a str>,
    pub(super) writes: FxHashMap<&'a str, Vec<Write<'a>>>,
    pub(super) returns: Vec<Value<'a>>,
    pub(super) ends_in_a_return: bool,
    pub(super) unusual: bool,
    settled: FxHashSet<Span>,
    loops: usize,
}

#[derive(Debug)]
pub(super) struct Call<'a> {
    pub(super) callee: Callee<'a>,
    pub(super) arguments: Vec<Value<'a>>,
    pub(super) frame: usize,
}

#[derive(Debug, Default)]
pub(super) struct Frames<'a> {
    pub(super) all: Vec<Locals<'a>>,
    pub(super) at: FxHashMap<Span, usize>,
    pub(super) calls: Vec<Call<'a>>,
    pub(super) functions: Vec<(&'a str, Span)>,
    pub(super) installed: Vec<(&'a str, Installed<'a>)>,
    pub(super) arrays: FxHashSet<&'a str>,
    pub(super) keyed: Vec<(Value<'a>, usize)>,
    pub(super) loose: FxHashSet<&'a str>,
    pub(super) loose_keys: FxHashSet<&'a str>,
    pub(super) is_open: bool,
    pub(super) is_too_deep: bool,
    written: FxHashMap<&'a str, usize>,
    bound: FxHashSet<&'a str>,
    read: FxHashSet<&'a str>,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Installed<'a> {
    Function(Span),
    Named(&'a str),
    Other,
}

impl Frames<'_> {
    pub(super) fn written_once(&self, name: &str) -> bool {
        self.written.get(name) == Some(&1)
    }
}

struct Collector<'s, 'a> {
    decoder: &'s str,
    array: &'s str,
    found: Frames<'a>,
    within: Vec<usize>,
    expected: FxHashSet<Span>,
    called: FxHashSet<Span>,
    targets: FxHashSet<Span>,
}

fn settled_in(statements: &[Statement<'_>]) -> FxHashSet<Span> {
    let mut settled = FxHashSet::default();
    for statement in statements {
        match statement {
            Statement::ExpressionStatement(it) => {
                settled.insert(it.expression.without_parentheses().span());
            }
            Statement::VariableDeclaration(it) => {
                settled.extend(it.declarations.iter().map(|one| one.span));
            }
            _ => {}
        }
    }
    settled
}

impl<'a> Collector<'_, 'a> {
    fn frame(&mut self) -> &mut Locals<'a> {
        let index = self.within.last().copied().unwrap_or(0);
        &mut self.found.all[index]
    }

    fn reader(&mut self) -> Reader<'_> {
        let looped = self.frame().loops > 0;
        Reader::new(self.decoder, looped)
    }

    fn value(&mut self, expr: &Expression<'a>) -> Value<'a> {
        self.reader().value(expr)
    }

    fn enter(&mut self, span: Span, frame: Locals<'a>) {
        let index = self.found.all.len();
        self.found.at.insert(span, index);
        self.found.all.push(frame);
        self.within.push(index);
        self.found.is_too_deep |= self.within.len() > DEEPEST_NEST;
    }

    fn written(&mut self, name: &'a str, value: Value<'a>, span: Span) {
        *self.found.written.entry(name).or_default() += 1;
        let (index, outer) = match self.within.split_last() {
            Some((index, outer)) => (*index, outer),
            None => return,
        };
        if !self.found.is_too_deep {
            for frame in outer {
                self.found.all[*frame].inside.insert(name);
            }
        }
        let frame = &mut self.found.all[index];
        let settled = frame.settled.contains(&span) && !matches!(value, Value::Appended(_));
        frame.writes.entry(name).or_default().push(Write {
            value,
            span,
            settled,
        });
    }

    fn params(&mut self, params: &FormalParameters<'a>) {
        self.frame().unusual |= params.rest.is_some();
        for (index, param) in params.items.iter().enumerate() {
            let plain = match (&param.pattern, &param.initializer) {
                (BindingPattern::BindingIdentifier(id), None) => Some(id),
                _ => None,
            };
            let Some(id) = plain else {
                self.frame().unusual = true;
                self.visit_formal_parameter(param);
                continue;
            };
            let name = id.name.as_str();
            self.found.bound.insert(name);
            let start = Span::empty(id.span.start);
            let repeated = !self.frame().params.insert(name);
            self.frame().unusual |= repeated;
            self.written(name, Value::Param(index), start);
        }
    }

    fn own(&mut self, declaration: &VariableDeclaration<'a>) {
        for declarator in &declaration.declarations {
            if let BindingPattern::BindingIdentifier(id) = &declarator.id {
                self.frame().owned.insert(id.name.as_str());
            }
        }
    }

    fn body(&mut self, statements: &[Statement<'a>]) {
        for statement in statements {
            if let Statement::VariableDeclaration(declaration) = statement {
                self.own(declaration);
            }
        }
        let frame = self.frame();
        frame.settled = settled_in(statements);
        frame.ends_in_a_return = matches!(statements.last(), Some(Statement::ReturnStatement(_)));
        for statement in statements {
            self.visit_statement(statement);
        }
    }

    fn function(&mut self, it: &Function<'a>) {
        let unusual = it.generator || it.r#async || (it.id.is_some() && !it.is_declaration());
        self.enter(
            it.span,
            Locals {
                unusual,
                ..Locals::default()
            },
        );
        self.params(&it.params);
        if let Some(body) = &it.body {
            self.body(&body.statements);
        }
        self.within.pop();
    }

    fn looped(&mut self, body: impl FnOnce(&mut Self)) {
        self.frame().loops += 1;
        body(self);
        self.frame().loops -= 1;
    }

    fn expects(&mut self, expr: &Expression<'a>) {
        if let Some(id) = named(expr) {
            self.expected.insert(id.span);
        }
    }

    fn install(&mut self, it: &AssignmentExpression<'a>) {
        let Some(member) = it.left.as_member_expression() else {
            return;
        };
        let on_decoder = named(member.object()).is_some_and(|id| id.name == self.decoder);
        let Some(key) = static_key(member).filter(|_| on_decoder) else {
            return;
        };
        if it.operator != AssignmentOperator::Assign {
            return;
        }
        self.expected.insert(member.span());
        let installed = match it.right.without_parentheses() {
            Expression::FunctionExpression(function) => Installed::Function(function.span),
            Expression::Identifier(id) => Installed::Named(id.name.as_str()),
            _ => Installed::Other,
        };
        self.expects(&it.right);
        self.found.installed.push((key, installed));
    }

    fn is_the_array(&self, init: &Expression<'a>) -> bool {
        matches!(init.without_parentheses(), Expression::CallExpression(call)
            if call.arguments.is_empty()
                && named(&call.callee).is_some_and(|id| id.name == self.array))
    }
}

impl<'a> VisitJs<'a> for Collector<'_, 'a> {
    untwist_core::hooks!(
        visit_statement,
        visit_expression,
        visit_assignment_target,
        visit_assignment_target_pattern,
        visit_binding_pattern,
        visit_binding_identifier,
        visit_variable_declaration,
        visit_variable_declarator,
        visit_assignment_expression,
        visit_simple_assignment_target,
        visit_update_expression,
        visit_binary_expression,
        visit_call_expression,
        visit_member_expression,
        visit_identifier_reference,
        visit_return_statement,
        visit_spread_element,
        visit_function,
        visit_arrow_function_expression,
        visit_class,
        visit_with_statement,
        visit_for_statement,
        visit_for_in_statement,
        visit_for_of_statement,
        visit_while_statement,
        visit_do_while_statement
    );

    fn visit_statement(&mut self, it: &Statement<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_statement(self, it));
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_expression(self, it));
    }

    fn visit_assignment_target(&mut self, it: &AssignmentTarget<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_assignment_target(self, it));
    }

    fn visit_assignment_target_pattern(&mut self, it: &AssignmentTargetPattern<'a>) {
        self.found.is_open = true;
        walk_js::walk_assignment_target_pattern(self, it);
    }

    fn visit_binding_pattern(&mut self, it: &BindingPattern<'a>) {
        self.found.is_open |= !matches!(it, BindingPattern::BindingIdentifier(_));
        stack::maybe_grow_dyn(&mut || walk_js::walk_binding_pattern(self, it));
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.found.bound.insert(it.name.as_str());
        self.written(it.name.as_str(), Value::Other, it.span);
    }

    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if it.kind == VariableDeclarationKind::Var {
            self.own(it);
        }
        walk_js::walk_variable_declaration(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        let BindingPattern::BindingIdentifier(id) = &it.id else {
            walk_js::walk_variable_declarator(self, it);
            return;
        };
        let name = id.name.as_str();
        self.found.bound.insert(name);
        let Some(init) = &it.init else {
            self.written(name, Value::Undefined, it.span);
            return;
        };
        if let Expression::FunctionExpression(function) = init.without_parentheses() {
            self.found.functions.push((name, function.span));
        }
        if self.is_the_array(init) {
            self.found.arrays.insert(name);
            if let Expression::CallExpression(call) = init.without_parentheses() {
                self.expects(&call.callee);
            }
        }
        let value = self.value(init);
        self.written(name, value, it.span);
        self.visit_expression(init);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.left else {
            self.install(it);
            walk_js::walk_assignment_expression(self, it);
            return;
        };
        let value = match it.operator {
            AssignmentOperator::Assign => self.value(&it.right),
            AssignmentOperator::Addition => Value::Appended(Box::new(self.value(&it.right))),
            operator if operator.is_logical() => Value::Other,
            _ => Value::Number,
        };
        self.found.read.insert(id.name.as_str());
        self.written(id.name.as_str(), value, it.span);
        self.visit_expression(&it.right);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let Some(name) = written_name(it) {
            self.written(name, Value::Other, it.span());
        }
        self.targets.insert(it.span());
        walk_js::walk_simple_assignment_target(self, it);
    }

    fn visit_update_expression(&mut self, it: &UpdateExpression<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = &it.argument {
            self.written(id.name.as_str(), Value::Number, it.span);
            self.visit_identifier_reference(id);
            return;
        }
        walk_js::walk_update_expression(self, it);
    }

    fn visit_binary_expression(&mut self, it: &BinaryExpression<'a>) {
        if it.operator == BinaryOperator::Addition {
            self.expects(&it.left);
            self.expects(&it.right);
        }
        walk_js::walk_binary_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let reader = self.reader();
        let callee = reader.callee(&it.callee);
        let arguments = it
            .arguments
            .iter()
            .map_while(|argument| argument.as_expression())
            .map(|argument| reader.value(argument))
            .collect();
        let frame = self.within.last().copied().unwrap_or(0);
        self.called.insert(it.callee.without_parentheses().span());
        if let Some(callee) = callee {
            if !matches!(callee, Callee::Name(name) if name == self.array) {
                self.expected.insert(it.callee.without_parentheses().span());
            }
            self.found.calls.push(Call {
                callee,
                arguments,
                frame,
            });
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        let span = it.span();
        if !self.called.contains(&span) && !self.targets.contains(&span) {
            if let Some(id) = named(it.object()) {
                if self.found.arrays.contains(id.name.as_str()) {
                    self.expected.insert(id.span);
                }
            }
        }
        match (static_key(it), it) {
            (Some(key), _) => {
                if !self.expected.contains(&span) {
                    self.found.loose_keys.insert(key);
                }
            }
            (None, MemberExpression::ComputedMemberExpression(member)) => {
                let key = self.reader().key(&member.expression);
                let frame = self.within.last().copied().unwrap_or(0);
                self.found.keyed.push((key, frame));
            }
            _ => self.found.is_open = true,
        }
        walk_js::walk_member_expression(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let name = it.name.as_str();
        self.found.read.insert(name);
        if !self.expected.contains(&it.span) {
            self.found.loose.insert(name);
        }
        if (name == ARGUMENTS || name == EVAL) && !self.found.is_too_deep {
            for index in &self.within {
                self.found.all[*index].unusual = true;
            }
        }
    }

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        let value = match &it.argument {
            Some(argument) => self.value(argument),
            None => Value::Undefined,
        };
        self.frame().returns.push(value);
        walk_js::walk_return_statement(self, it);
    }

    fn visit_spread_element(&mut self, it: &SpreadElement<'a>) {
        self.found.is_open = true;
        walk_js::walk_spread_element(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, _flags: ScopeFlags) {
        if let Some(id) = &it.id {
            let name = id.name.as_str();
            self.found.bound.insert(name);
            self.written(name, Value::Other, id.span);
            if it.is_declaration() {
                self.found.functions.push((name, it.span));
            }
        }
        self.function(it);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.enter(
            it.span,
            Locals {
                unusual: true,
                ..Locals::default()
            },
        );
        self.params(&it.params);
        match &it.body {
            ArrowFunctionBody::FunctionBody(body) => self.body(&body.statements),
            body => {
                if let Some(expr) = body.as_expression() {
                    self.visit_expression(expr);
                }
            }
        }
        self.within.pop();
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.found.is_open = true;
        if let Some(id) = &it.id {
            self.visit_binding_identifier(id);
        }
        self.enter(
            it.span,
            Locals {
                unusual: true,
                ..Locals::default()
            },
        );
        walk_js::walk_class(self, it);
        self.within.pop();
    }

    fn visit_with_statement(&mut self, it: &WithStatement<'a>) {
        self.found.is_open = true;
        if !self.found.is_too_deep {
            for index in &self.within {
                self.found.all[*index].unusual = true;
            }
        }
        walk_js::walk_with_statement(self, it);
    }

    fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
        if let Some(init) = &it.init {
            self.visit_for_statement_init(init);
        }
        self.looped(|frames| {
            if let Some(test) = &it.test {
                frames.visit_expression(test);
            }
            if let Some(update) = &it.update {
                frames.visit_expression(update);
            }
            frames.visit_statement(&it.body);
        });
    }

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        self.looped(|frames| walk_js::walk_for_in_statement(frames, it));
    }

    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
        self.looped(|frames| walk_js::walk_for_of_statement(frames, it));
    }

    fn visit_while_statement(&mut self, it: &WhileStatement<'a>) {
        self.looped(|frames| walk_js::walk_while_statement(frames, it));
    }

    fn visit_do_while_statement(&mut self, it: &DoWhileStatement<'a>) {
        self.looped(|frames| walk_js::walk_do_while_statement(frames, it));
    }
}

pub(super) fn frames<'a>(function: &Function<'a>, decoder: &str, array: &str) -> Frames<'a> {
    let mut collector = Collector {
        decoder,
        array,
        found: Frames::default(),
        within: Vec::new(),
        expected: FxHashSet::default(),
        called: FxHashSet::default(),
        targets: FxHashSet::default(),
    };
    collector.function(function);
    let mut found = collector.found;
    let known = |name: &&str| {
        found.bound.contains(*name)
            || INTRINSICS.contains(name)
            || [decoder, array, ARGUMENTS].contains(name)
    };
    found.is_open |= !found.read.iter().all(known) || found.bound.contains(decoder);
    found
}
