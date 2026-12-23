use std::cell::RefCell;

use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::LogicalOperator;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::callable_methods::{delegates, has, result, Kind};
use untwist_core::semantic::is_hoisted_block_function;
use untwist_eval::fold::{fold_binary, fold_unary, Const};

use crate::bindings::resolved_symbol;
use crate::callable_facts::{self, Facts};
use crate::callable_regexp;

mod guard;

const GLOBAL: &str = "globalThis";
const MAX_DEPTH: u32 = 16;
const CALLABLE_BUILT_INS: [&str; 15] = [
    "Array",
    "Boolean",
    "Date",
    "Error",
    "Function",
    "Number",
    "Object",
    "RegExp",
    "String",
    "Symbol",
    "TypeError",
    "isFinite",
    "isNaN",
    "parseFloat",
    "parseInt",
];
const FUNCTION_MAKER: &str = "Function";
const NAMESPACES: [&str; 1] = ["Reflect"];
const CALLABLE_MEMBERS: [(&str, &[&str]); 3] = [
    (
        "Reflect",
        &[
            "apply",
            "construct",
            "defineProperty",
            "get",
            "getPrototypeOf",
            "has",
            "ownKeys",
            "set",
            "setPrototypeOf",
        ],
    ),
    (
        "Object",
        &[
            "assign",
            "create",
            "defineProperty",
            "freeze",
            "getPrototypeOf",
            "keys",
            "setPrototypeOf",
        ],
    ),
    ("String", &["fromCharCode"]),
];

pub(crate) fn trusted_globals() -> impl Iterator<Item = &'static str> {
    CALLABLE_BUILT_INS
        .into_iter()
        .chain(NAMESPACES)
        .chain(CALLABLE_MEMBERS.into_iter().map(|(owner, _)| owner))
}

#[derive(Clone, Copy)]
pub(crate) struct Lane {
    pub(crate) built_ins_intact: bool,
    pub(crate) unsafe_lane: bool,
}

impl Lane {
    pub(crate) fn of(unsafe_lane: bool) -> Self {
        Self {
            built_ins_intact: unsafe_lane,
            unsafe_lane,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bound {
    Callable,
    BuiltIn(&'static str),
}

pub(crate) struct Callee<'s> {
    scoping: &'s Scoping,
    values: &'s FxHashMap<SymbolId, Const>,
    built_ins_intact: bool,
    methods_intact: bool,
    decoded: Option<&'s FxHashMap<Span, Const>>,
    functions: FxHashSet<SymbolId>,
    bound: FxHashMap<SymbolId, Bound>,
    facts: Facts,
    fixed: RefCell<FxHashMap<SymbolId, bool>>,
    regexp_makers: FxHashSet<SymbolId>,
}

#[derive(Clone, Copy)]
enum Reduced<'k, 'a> {
    Value,
    Expr(&'k Expression<'a>),
}

pub(crate) fn truthy(value: &Const) -> bool {
    match value {
        Const::Num(number) => *number != 0.0 && !number.is_nan(),
        Const::Str(text) => !text.is_empty(),
        Const::Bool(flag) => *flag,
        Const::Null | Const::Undefined => false,
    }
}

fn is_function(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
    )
}

fn is_object_literal(reduced: Option<Reduced<'_, '_>>) -> bool {
    matches!(reduced, Some(Reduced::Expr(expr)) if matches!(
        expr.without_parentheses(),
        Expression::ArrayExpression(_) | Expression::ObjectExpression(_)
    ))
}

fn built_in_name(name: &str) -> Option<&'static str> {
    CALLABLE_BUILT_INS
        .iter()
        .chain(NAMESPACES.iter())
        .find(|known| **known == name)
        .copied()
}

fn callable_member(object: &str, member: &str) -> bool {
    CALLABLE_MEMBERS
        .iter()
        .any(|(owner, members)| *owner == object && members.contains(&member))
}

fn index_of(value: &Const) -> Option<usize> {
    match value {
        Const::Num(number) if *number >= 0.0 && number.fract() == 0.0 => Some(*number as usize),
        _ => None,
    }
}

impl<'s> Callee<'s> {
    pub(crate) fn new(
        program: &Program<'_>,
        scoping: &'s Scoping,
        values: &'s FxHashMap<SymbolId, Const>,
        unsafe_lane: bool,
    ) -> Self {
        Self::build(program, scoping, values, None, Lane::of(unsafe_lane))
    }

    pub(crate) fn with_built_ins(
        program: &Program<'_>,
        scoping: &'s Scoping,
        values: &'s FxHashMap<SymbolId, Const>,
        lane: Lane,
    ) -> Self {
        Self::build(program, scoping, values, None, lane)
    }

    pub(crate) fn decoding(
        program: &Program<'_>,
        scoping: &'s Scoping,
        values: &'s FxHashMap<SymbolId, Const>,
        decoded: &'s FxHashMap<Span, Const>,
        lane: Lane,
    ) -> Self {
        let mut callee = Self::build(program, scoping, values, Some(decoded), lane);
        callee.methods_intact = true;
        callee
    }

    fn build(
        program: &Program<'_>,
        scoping: &'s Scoping,
        values: &'s FxHashMap<SymbolId, Const>,
        decoded: Option<&'s FxHashMap<Span, Const>>,
        lane: Lane,
    ) -> Self {
        let built_ins_intact = lane.built_ins_intact || lane.unsafe_lane;
        let mut callee = Callee {
            scoping,
            values,
            built_ins_intact,
            methods_intact: built_ins_intact,
            decoded,
            functions: FxHashSet::default(),
            bound: FxHashMap::default(),
            facts: callable_facts::facts(program, scoping, lane.unsafe_lane, decoded),
            fixed: RefCell::default(),
            regexp_makers: FxHashSet::default(),
        };
        let mut functions = Functions {
            found: FxHashSet::default(),
            parameters: FxHashMap::default(),
        };
        functions.visit_program(program);
        callee.functions = functions.found;
        let mut parameters = Parameters {
            callee,
            functions: functions.parameters,
            calls: FxHashMap::default(),
            passed: FxHashMap::default(),
        };
        parameters.visit_program(program);
        let mut callee = parameters.settle();
        let makers = callable_regexp::makers(
            program,
            scoping,
            &|symbol| callee.symbol_bound(symbol) == Some(Bound::BuiltIn("RegExp")),
            &|test| callee.constant(test, 0).map(|value| truthy(&value)),
        );
        callee.regexp_makers = makers;
        callee
    }

    fn fixed(&self, symbol: SymbolId) -> bool {
        if let Some(&known) = self.fixed.borrow().get(&symbol) {
            return known;
        }
        let known = self.unwritten(symbol);
        self.fixed.borrow_mut().insert(symbol, known);
        known
    }

    fn unwritten(&self, symbol: SymbolId) -> bool {
        self.scoping.symbol_redeclarations(symbol).is_empty()
            && self
                .scoping
                .get_resolved_references(symbol)
                .all(|reference| !reference.is_write())
    }

    fn constant(&self, expr: &Expression<'_>, depth: u32) -> Option<Const> {
        if depth > MAX_DEPTH {
            return None;
        }
        match expr.without_parentheses() {
            Expression::NumericLiteral(literal) => Some(Const::Num(literal.value)),
            Expression::BooleanLiteral(literal) => Some(Const::Bool(literal.value)),
            Expression::Identifier(id) => {
                let symbol = resolved_symbol(id, self.scoping)?;
                self.values.get(&symbol).cloned()
            }
            Expression::UnaryExpression(unary) => {
                fold_unary(unary.operator, &self.constant(&unary.argument, depth + 1)?)
            }
            Expression::LogicalExpression(logical) => {
                let left = self.constant(&logical.left, depth + 1)?;
                let short = match logical.operator {
                    LogicalOperator::And => !truthy(&left),
                    LogicalOperator::Or => truthy(&left),
                    LogicalOperator::Coalesce => !matches!(left, Const::Null | Const::Undefined),
                };
                match short {
                    true => Some(left),
                    false => self.constant(&logical.right, depth + 1),
                }
            }
            Expression::BinaryExpression(binary) => fold_binary(
                binary.operator,
                &self.constant(&binary.left, depth + 1)?,
                &self.constant(&binary.right, depth + 1)?,
            ),
            _ => None,
        }
    }

    fn reduce<'k, 'a>(&self, expr: &'k Expression<'a>, depth: u32) -> Option<Reduced<'k, 'a>> {
        if depth > MAX_DEPTH {
            return None;
        }
        if self.constant(expr, depth).is_some() {
            return Some(Reduced::Value);
        }
        let next = depth + 1;
        match expr.without_parentheses() {
            Expression::SequenceExpression(sequence) => {
                self.reduce(sequence.expressions.last()?, next)
            }
            Expression::LogicalExpression(logical) => self.reduce_logical(expr, logical, next),
            Expression::ConditionalExpression(conditional) => {
                match truthy(&self.constant(&conditional.test, next)?) {
                    true => self.reduce(&conditional.consequent, next),
                    false => self.reduce(&conditional.alternate, next),
                }
            }
            Expression::ComputedMemberExpression(member) => {
                let Some(array) = self.reduced_array(&member.object, next) else {
                    return Some(Reduced::Expr(expr));
                };
                let Some(key) = self.constant(&member.expression, next) else {
                    return Some(Reduced::Expr(expr));
                };
                let index = index_of(&key)?;
                let element = array.elements.get(index)?.as_expression()?;
                let plain = array
                    .elements
                    .iter()
                    .all(|element| element.as_expression().is_some());
                plain.then(|| self.reduce(element, next)).flatten()
            }
            _ => Some(Reduced::Expr(expr)),
        }
    }

    fn reduced_array<'k, 'a>(
        &self,
        expr: &'k Expression<'a>,
        depth: u32,
    ) -> Option<&'k ArrayExpression<'a>> {
        if let Expression::ArrayExpression(array) = expr.without_parentheses() {
            return Some(array);
        }
        match self.reduce(expr, depth)? {
            Reduced::Expr(reduced) => match reduced.without_parentheses() {
                Expression::ArrayExpression(array) => Some(array),
                _ => None,
            },
            Reduced::Value => None,
        }
    }

    fn reduce_logical<'k, 'a>(
        &self,
        expr: &'k Expression<'a>,
        logical: &'k LogicalExpression<'a>,
        next: u32,
    ) -> Option<Reduced<'k, 'a>> {
        let takes_right = |left: bool| {
            matches!(
                (logical.operator, left),
                (LogicalOperator::Or, false) | (LogicalOperator::And, true)
            )
        };
        if let Some(value) = self.constant(&logical.left, next) {
            return match takes_right(truthy(&value)) {
                true => self.reduce(&logical.right, next),
                false => self.reduce(&logical.left, next),
            };
        }
        let reduced = self.reduce(&logical.left, next);
        if !is_object_literal(reduced) && self.reduced_bound(reduced, next).is_none() {
            return Some(Reduced::Expr(expr));
        }
        match takes_right(true) {
            true => self.reduce(&logical.right, next),
            false => reduced,
        }
    }

    fn is_global(&self, expr: &Expression<'_>) -> bool {
        matches!(expr.without_parentheses(), Expression::Identifier(id)
            if id.name == GLOBAL && resolved_symbol(id, self.scoping).is_none())
    }

    fn key_text<'k>(&'k self, key: &'k Expression<'_>) -> Option<&'k str> {
        match key.without_parentheses() {
            Expression::StringLiteral(text) => text.value.as_str(),
            Expression::CallExpression(call) => match self.decoded?.get(&call.span)? {
                Const::Str(text) => Some(text.as_str()),
                _ => None,
            },
            Expression::Identifier(id) => {
                let symbol = resolved_symbol(id, self.scoping)?;
                self.fixed(symbol)
                    .then(|| self.facts.texts.get(&symbol))
                    .flatten()
                    .map(String::as_str)
            }
            _ => None,
        }
    }

    fn decoded_text(&self, call: &CallExpression<'_>) -> bool {
        self.decoded
            .is_some_and(|decoded| matches!(decoded.get(&call.span), Some(Const::Str(_))))
    }

    fn member_key<'k>(&'k self, member: &'k MemberExpression<'_>) -> Option<&'k str> {
        match member {
            MemberExpression::StaticMemberExpression(member) => Some(member.property.name.as_str()),
            MemberExpression::ComputedMemberExpression(member) => self.key_text(&member.expression),
            MemberExpression::PrivateFieldExpression(_) => None,
        }
    }

    fn method<'k>(
        &'k self,
        member: &'k MemberExpression<'_>,
        depth: u32,
    ) -> Option<(Kind, &'k str)> {
        if !self.methods_intact || member.optional() {
            return None;
        }
        let kind = self.kind_of(member.object(), depth + 1)?;
        let key = self.member_key(member)?;
        has(kind, key).then_some((kind, key))
    }

    fn kind_of(&self, expr: &Expression<'_>, depth: u32) -> Option<Kind> {
        if depth > MAX_DEPTH {
            return None;
        }
        match expr.without_parentheses() {
            Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => Some(Kind::Text),
            Expression::ArrayExpression(_) => Some(Kind::List),
            Expression::Identifier(id) => {
                let symbol = resolved_symbol(id, self.scoping)?;
                (self.fixed(symbol) && self.facts.texts.contains_key(&symbol)).then_some(Kind::Text)
            }
            Expression::CallExpression(call) if self.decoded_text(call) => Some(Kind::Text),
            Expression::CallExpression(call) if !call.optional => {
                let member = call.callee.without_parentheses().as_member_expression()?;
                let (kind, key) = self.method(member, depth + 1)?;
                if delegates(key) && !self.plain_pattern(call.arguments.first(), depth + 1) {
                    return None;
                }
                result(kind, key)
            }
            _ => None,
        }
    }

    fn plain_pattern(&self, pattern: Option<&Argument<'_>>, depth: u32) -> bool {
        let Some(pattern) = pattern else {
            return true;
        };
        pattern
            .as_expression()
            .is_some_and(|pattern| match pattern.without_parentheses() {
                Expression::RegExpLiteral(_) => true,
                Expression::CallExpression(call) if self.fresh_regexp(call, depth) => true,
                _ => self.kind_of(pattern, depth) == Some(Kind::Text),
            })
    }

    fn fresh_regexp(&self, call: &CallExpression<'_>, depth: u32) -> bool {
        let Expression::Identifier(maker) = call.callee.without_parentheses() else {
            return false;
        };
        let texts = call.arguments.iter().all(|argument| {
            argument
                .as_expression()
                .is_some_and(|argument| self.kind_of(argument, depth + 1) == Some(Kind::Text))
        });
        !call.optional
            && texts
            && resolved_symbol(maker, self.scoping)
                .is_some_and(|symbol| self.regexp_makers.contains(&symbol))
    }

    fn global_name(&self, expr: &Expression<'_>) -> Option<&'static str> {
        if !self.built_ins_intact {
            return None;
        }
        match expr {
            Expression::Identifier(id) if resolved_symbol(id, self.scoping).is_none() => {
                built_in_name(id.name.as_str())
            }
            Expression::StaticMemberExpression(member) if self.is_global(&member.object) => {
                built_in_name(member.property.name.as_str())
            }
            Expression::ComputedMemberExpression(member) if self.is_global(&member.object) => {
                built_in_name(self.key_text(&member.expression)?)
            }
            _ => None,
        }
    }

    fn bound_of(&self, expr: &Expression<'_>, depth: u32) -> Option<Bound> {
        self.reduced_bound(self.reduce(expr, depth), depth)
    }

    fn reduced_bound(&self, reduced: Option<Reduced<'_, '_>>, depth: u32) -> Option<Bound> {
        let Reduced::Expr(reduced) = reduced? else {
            return None;
        };
        let reduced = reduced.without_parentheses();
        if is_function(reduced) {
            return Some(Bound::Callable);
        }
        if let Some(name) = self.global_name(reduced) {
            return Some(Bound::BuiltIn(name));
        }
        match reduced {
            Expression::Identifier(id) => self.symbol_bound(resolved_symbol(id, self.scoping)?),
            Expression::CallExpression(call) if !call.optional => {
                self.makes_function(&call.callee, depth)
            }
            Expression::NewExpression(made) => self.makes_function(&made.callee, depth),
            Expression::ComputedMemberExpression(_) => {
                let member = reduced.as_member_expression()?;
                self.method(member, depth).map(|_| Bound::Callable)
            }
            Expression::StaticMemberExpression(member) => {
                if self
                    .method(reduced.as_member_expression()?, depth)
                    .is_some()
                {
                    return Some(Bound::Callable);
                }
                match self.bound_of(&member.object, depth + 1)? {
                    Bound::BuiltIn(owner) if callable_member(owner, &member.property.name) => {
                        Some(Bound::Callable)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn makes_function(&self, callee: &Expression<'_>, depth: u32) -> Option<Bound> {
        (self.bound_of(callee, depth + 1)? == Bound::BuiltIn(FUNCTION_MAKER))
            .then_some(Bound::Callable)
    }

    fn symbol_bound(&self, symbol: SymbolId) -> Option<Bound> {
        if !self.fixed(symbol) {
            return self
                .facts
                .assigned
                .contains(&symbol)
                .then_some(Bound::Callable);
        }
        let declared_function = self
            .scoping
            .symbol_flags(symbol)
            .contains(SymbolFlags::Function)
            && self.initialised_on_entry(symbol);
        if declared_function || self.functions.contains(&symbol) {
            return Some(Bound::Callable);
        }
        self.bound.get(&symbol).copied()
    }

    fn initialised_on_entry(&self, symbol: SymbolId) -> bool {
        let at_root = self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id();
        !is_hoisted_block_function(self.scoping, symbol)
            && (!at_root || self.facts.root_functions.contains(&symbol))
    }

    fn reduced_arrow<'k, 'a>(
        &self,
        expr: &'k Expression<'a>,
    ) -> Option<&'k ArrowFunctionExpression<'a>> {
        match self.reduce(expr, 0)? {
            Reduced::Expr(reduced) => match reduced.without_parentheses() {
                Expression::ArrowFunctionExpression(arrow) => Some(arrow),
                _ => None,
            },
            Reduced::Value => None,
        }
    }

    pub(crate) fn callable(&self, expr: &Expression<'_>) -> bool {
        match self.bound_of(expr, 0) {
            Some(Bound::Callable) => true,
            Some(Bound::BuiltIn(name)) => CALLABLE_BUILT_INS.contains(&name),
            None => false,
        }
    }
}

fn parameter_symbols(params: &FormalParameters<'_>) -> Vec<Option<SymbolId>> {
    params
        .items
        .iter()
        .map(
            |param| match (&param.pattern, param.initializer.is_none()) {
                (BindingPattern::BindingIdentifier(id), true) => id.symbol_id.get(),
                _ => None,
            },
        )
        .collect()
}

fn literal_value(expr: &Expression<'_>) -> Option<Const> {
    match expr.without_parentheses() {
        Expression::NumericLiteral(literal) => Some(Const::Num(literal.value)),
        Expression::BooleanLiteral(literal) => Some(Const::Bool(literal.value)),
        Expression::NullLiteral(_) => Some(Const::Null),
        _ => None,
    }
}

fn literally_picked<'k, 'a>(expr: &'k Expression<'a>) -> &'k Expression<'a> {
    if let Expression::SequenceExpression(sequence) = expr.without_parentheses() {
        return match sequence.expressions.split_last() {
            Some((last, before)) if before.iter().all(|part| literal_value(part).is_some()) => {
                literally_picked(last)
            }
            _ => expr,
        };
    }
    let Expression::LogicalExpression(logical) = expr.without_parentheses() else {
        return expr;
    };
    let Some(left) = literal_value(&logical.left) else {
        return expr;
    };
    let right = match logical.operator {
        LogicalOperator::Or => !truthy(&left),
        LogicalOperator::And => truthy(&left),
        LogicalOperator::Coalesce => matches!(left, Const::Null | Const::Undefined),
    };
    match right {
        true => literally_picked(&logical.right),
        false => expr,
    }
}

fn arrow_parameters(expr: &Expression<'_>) -> Option<Vec<Option<SymbolId>>> {
    match literally_picked(expr).without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) => Some(parameter_symbols(&arrow.params)),
        _ => None,
    }
}

struct Functions {
    found: FxHashSet<SymbolId>,
    parameters: FxHashMap<SymbolId, Vec<Option<SymbolId>>>,
}

impl<'a> Visit<'a> for Functions {
    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if it.kind == VariableDeclarationKind::Const {
            for declarator in &it.declarations {
                let symbol = match &declarator.id {
                    BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
                    _ => None,
                };
                let Some((symbol, init)) = symbol.zip(declarator.init.as_ref()) else {
                    continue;
                };
                if is_function(literally_picked(init)) {
                    self.found.insert(symbol);
                }
                if let Some(parameters) = arrow_parameters(init) {
                    self.parameters.insert(symbol, parameters);
                }
            }
        }
        walk::walk_variable_declaration(self, it);
    }
}

struct Parameters<'s> {
    callee: Callee<'s>,
    functions: FxHashMap<SymbolId, Vec<Option<SymbolId>>>,
    calls: FxHashMap<SymbolId, usize>,
    passed: FxHashMap<SymbolId, Option<Bound>>,
}

impl<'s> Parameters<'s> {
    fn bind(&mut self, symbols: &[Option<SymbolId>], arguments: &[Argument<'_>]) {
        for (index, symbol) in symbols.iter().enumerate() {
            let Some(symbol) = symbol else {
                continue;
            };
            let bound = arguments
                .get(index)
                .and_then(Argument::as_expression)
                .and_then(|argument| self.callee.bound_of(argument, 0));
            self.passed
                .entry(*symbol)
                .and_modify(|known| {
                    if *known != bound {
                        *known = None;
                    }
                })
                .or_insert(bound);
        }
    }

    fn called(&mut self, call: &CallExpression<'_>) {
        let Expression::Identifier(id) = &call.callee else {
            return;
        };
        let Some(symbol) = resolved_symbol(id, self.callee.scoping) else {
            return;
        };
        let Some(symbols) = self.functions.get(&symbol).cloned() else {
            return;
        };
        *self.calls.entry(symbol).or_default() += 1;
        self.bind(&symbols, &call.arguments);
    }

    fn settle(mut self) -> Callee<'s> {
        for (function, symbols) in &self.functions {
            let every_use_called = self.calls.get(function).copied().unwrap_or(0)
                == self
                    .callee
                    .scoping
                    .get_resolved_reference_ids(*function)
                    .len();
            if !every_use_called || !self.callee.fixed(*function) {
                continue;
            }
            for symbol in symbols.iter().flatten() {
                if let Some(Some(bound)) = self.passed.get(symbol) {
                    self.callee.bound.entry(*symbol).or_insert(*bound);
                }
            }
        }
        self.callee
    }
}

impl<'a> Visit<'a> for Parameters<'_> {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let spread = it
            .arguments
            .iter()
            .any(|argument| argument.as_expression().is_none());
        if !spread {
            if let Some(arrow) = self.callee.reduced_arrow(&it.callee) {
                for (param, argument) in arrow.params.items.iter().zip(&it.arguments) {
                    let symbol = match (&param.pattern, param.initializer.is_none()) {
                        (BindingPattern::BindingIdentifier(id), true) => id.symbol_id.get(),
                        _ => None,
                    };
                    let bound = argument
                        .as_expression()
                        .and_then(|argument| self.callee.bound_of(argument, 0));
                    if let (Some(symbol), Some(bound)) = (symbol, bound) {
                        self.callee.bound.insert(symbol, bound);
                    }
                }
            }
            self.called(it);
        }
        walk::walk_call_expression(self, it);
    }
}
