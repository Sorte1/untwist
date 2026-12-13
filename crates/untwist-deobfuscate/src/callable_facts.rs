use std::cell::RefCell;

use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::semantic::is_shared_global;

use oxc_syntax::operator::LogicalOperator;
use untwist_eval::fold::{fold_binary, fold_unary, Const};

use crate::callable::truthy;

use crate::bindings::resolved_symbol;
use crate::callable_globals::GlobalWrites;
use crate::hooked::Hooks;

#[derive(Default)]
pub(crate) struct Facts {
    pub(crate) texts: FxHashMap<SymbolId, String>,
    pub(crate) assigned: FxHashSet<SymbolId>,
    pub(crate) root_functions: FxHashSet<SymbolId>,
}

#[derive(Default)]
struct Seen {
    texts: FxHashMap<SymbolId, String>,
    writes: FxHashMap<SymbolId, (Span, u32)>,
    twice: FxHashSet<SymbolId>,
    reads: FxHashMap<SymbolId, Vec<Span>>,
    declared_writes: FxHashSet<SymbolId>,
    functions: Vec<Span>,
}

fn is_function(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)
    )
}

fn simple(params: &FormalParameters<'_>) -> bool {
    params.rest.is_none()
        && params.items.iter().all(|item| {
            item.initializer.is_none()
                && matches!(item.pattern, BindingPattern::BindingIdentifier(_))
        })
}

struct Levels {
    spans: Vec<Span>,
    parents: Vec<Option<usize>>,
}

impl Levels {
    fn new(mut spans: Vec<Span>) -> Self {
        spans.sort_unstable_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
        spans.dedup();
        let mut parents = Vec::with_capacity(spans.len());
        let mut open: Vec<usize> = Vec::new();
        for (index, span) in spans.iter().enumerate() {
            while open.last().is_some_and(|&top| spans[top].end <= span.start) {
                open.pop();
            }
            parents.push(open.last().copied());
            open.push(index);
        }
        Levels { spans, parents }
    }

    fn innermost(&self, at: u32) -> Option<usize> {
        let mut index = self
            .spans
            .partition_point(|span| span.start <= at)
            .checked_sub(1);
        while let Some(current) = index {
            if at < self.spans[current].end {
                return Some(current);
            }
            index = self.parents[current];
        }
        None
    }
}

impl Seen {
    fn assigned(&mut self, statements: &AVec<'_, Statement<'_>>, scoping: &Scoping) {
        let Some(end) = statements.last().map(|last| last.span().end) else {
            return;
        };
        for statement in statements {
            let Statement::ExpressionStatement(statement) = statement else {
                continue;
            };
            let Expression::AssignmentExpression(assignment) =
                statement.expression.without_parentheses()
            else {
                continue;
            };
            let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
                continue;
            };
            let Some(symbol) = resolved_symbol(target, scoping) else {
                continue;
            };
            if assignment.operator != AssignmentOperator::Assign || !is_function(&assignment.right)
            {
                continue;
            }
            if self.writes.insert(symbol, (statement.span, end)).is_some() {
                self.twice.insert(symbol);
            }
        }
    }

    fn reference(&mut self, it: &IdentifierReference<'_>, scoping: &Scoping) {
        let Some(symbol) = resolved_symbol(it, scoping) else {
            return;
        };
        let read = it
            .reference_id
            .get()
            .is_none_or(|id| scoping.get_reference(id).is_read());
        if read {
            self.reads.entry(symbol).or_default().push(it.span);
        }
    }

    fn declared(&mut self, pattern: &BindingPattern<'_>) {
        for id in pattern.get_binding_identifiers() {
            self.declared_writes.extend(id.symbol_id.get());
        }
    }

    fn declaration(&mut self, declaration: &VariableDeclaration<'_>) {
        for declarator in &declaration.declarations {
            let plain = matches!(declarator.id, BindingPattern::BindingIdentifier(_));
            if declarator.init.is_some() || !plain {
                self.declared(&declarator.id);
            }
        }
    }

    fn loop_head(&mut self, left: &ForStatementLeft<'_>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = left {
            for declarator in &declaration.declarations {
                self.declared(&declarator.id);
            }
        }
    }

    fn mapped_parameters(&mut self, function: &Function<'_>, scoping: &Scoping) {
        let strict = function
            .scope_id
            .get()
            .is_none_or(|scope| scoping.scope_flags(scope).is_strict_mode());
        if strict || !simple(&function.params) {
            return;
        }
        for item in &function.params.items {
            self.declared(&item.pattern);
        }
    }

    fn root_safe(
        &self,
        symbol: SymbolId,
        scoping: &Scoping,
        globals: Option<&GlobalWrites>,
    ) -> bool {
        if scoping.symbol_scope_id(symbol) != scoping.root_scope_id() {
            return true;
        }
        let name = scoping.symbol_name(symbol);
        globals.is_some_and(|globals| !is_shared_global(name) && globals.leave(name))
    }

    fn settles(
        &self,
        symbol: SymbolId,
        levels: &Levels,
        scoping: &Scoping,
        globals: Option<&GlobalWrites>,
    ) -> bool {
        let Some(&(write, end)) = self.writes.get(&symbol) else {
            return false;
        };
        let writes = scoping
            .get_resolved_references(symbol)
            .filter(|reference| reference.is_write())
            .count();
        let level = levels.innermost(write.start);
        let reads_after = self.reads.get(&symbol).is_none_or(|reads| {
            reads.iter().all(|read| {
                write.end <= read.start && read.end <= end && levels.innermost(read.start) == level
            })
        });
        writes == 1
            && !self.twice.contains(&symbol)
            && !self.declared_writes.contains(&symbol)
            && scoping.symbol_redeclarations(symbol).is_empty()
            && reads_after
            && self.root_safe(symbol, scoping, globals)
    }
}

const MAX_DEPTH: u32 = 16;

fn constant_value(
    expr: &Expression<'_>,
    decoded: Option<&FxHashMap<Span, Const>>,
    depth: u32,
) -> Option<Const> {
    if depth > MAX_DEPTH {
        return None;
    }
    let next = depth + 1;
    match expr.without_parentheses() {
        Expression::StringLiteral(text) => {
            text.value.as_str().map(|text| Const::Str(text.to_string()))
        }
        Expression::NumericLiteral(number) => Some(Const::Num(number.value)),
        Expression::BooleanLiteral(flag) => Some(Const::Bool(flag.value)),
        Expression::CallExpression(call) => decoded?.get(&call.span).cloned(),
        Expression::UnaryExpression(unary) => fold_unary(
            unary.operator,
            &constant_value(&unary.argument, decoded, next)?,
        ),
        Expression::BinaryExpression(binary) => fold_binary(
            binary.operator,
            &constant_value(&binary.left, decoded, next)?,
            &constant_value(&binary.right, decoded, next)?,
        ),
        Expression::LogicalExpression(logical) => {
            let left = constant_value(&logical.left, decoded, next)?;
            let short = match logical.operator {
                LogicalOperator::And => !truthy(&left),
                LogicalOperator::Or => truthy(&left),
                LogicalOperator::Coalesce => !matches!(left, Const::Null | Const::Undefined),
            };
            match short {
                true => Some(left),
                false => constant_value(&logical.right, decoded, next),
            }
        }
        Expression::SequenceExpression(sequence) => {
            constant_value(sequence.expressions.last()?, decoded, next)
        }
        Expression::ComputedMemberExpression(member) => {
            let array = picked_array(&member.object, decoded, next)?;
            let index = match constant_value(&member.expression, decoded, next)? {
                Const::Num(number) if number >= 0.0 && number.fract() == 0.0 => number as usize,
                _ => return None,
            };
            let plain = array.elements.iter().all(|e| e.as_expression().is_some());
            let element = array.elements.get(index)?.as_expression()?;
            plain
                .then(|| constant_value(element, decoded, next))
                .flatten()
        }
        Expression::ConditionalExpression(conditional) => {
            match truthy(&constant_value(&conditional.test, decoded, next)?) {
                true => constant_value(&conditional.consequent, decoded, next),
                false => constant_value(&conditional.alternate, decoded, next),
            }
        }
        _ => None,
    }
}

fn picked_array<'k, 'a>(
    expr: &'k Expression<'a>,
    decoded: Option<&FxHashMap<Span, Const>>,
    depth: u32,
) -> Option<&'k ArrayExpression<'a>> {
    if depth > MAX_DEPTH {
        return None;
    }
    let next = depth + 1;
    match expr.without_parentheses() {
        Expression::ArrayExpression(array) => Some(array),
        Expression::LogicalExpression(logical) => {
            let left = constant_value(&logical.left, decoded, next)?;
            let right = match logical.operator {
                LogicalOperator::And => truthy(&left),
                LogicalOperator::Or => !truthy(&left),
                LogicalOperator::Coalesce => matches!(left, Const::Null | Const::Undefined),
            };
            right
                .then(|| picked_array(&logical.right, decoded, next))
                .flatten()
        }
        Expression::ConditionalExpression(conditional) => {
            match truthy(&constant_value(&conditional.test, decoded, next)?) {
                true => picked_array(&conditional.consequent, decoded, next),
                false => picked_array(&conditional.alternate, decoded, next),
            }
        }
        _ => None,
    }
}

fn constant_text(
    init: &Expression<'_>,
    decoded: Option<&FxHashMap<Span, Const>>,
) -> Option<String> {
    match constant_value(init, decoded, 0)? {
        Const::Str(text) => Some(text),
        _ => None,
    }
}

fn root_functions(
    program: &Program<'_>,
    scoping: &Scoping,
    safe: impl Fn(SymbolId) -> bool,
) -> FxHashSet<SymbolId> {
    let module = program.source_type.is_module();
    scoping
        .get_bindings(scoping.root_scope_id())
        .values()
        .copied()
        .filter(|symbol| {
            scoping
                .symbol_flags(*symbol)
                .contains(SymbolFlags::Function)
        })
        .filter(|symbol| module || safe(*symbol))
        .collect()
}

pub(crate) fn facts(
    program: &Program<'_>,
    scoping: &Scoping,
    unsafe_lane: bool,
    decoded: Option<&FxHashMap<Span, Const>>,
) -> Facts {
    let seen = RefCell::new(Seen::default());
    {
        let mut declaration = |it: &VariableDeclaration<'_>| {
            seen.borrow_mut().declaration(it);
            if it.kind != VariableDeclarationKind::Const {
                return;
            }
            for declarator in &it.declarations {
                let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                else {
                    continue;
                };
                if let (Some(symbol), Some(value)) =
                    (id.symbol_id.get(), constant_text(init, decoded))
                {
                    seen.borrow_mut().texts.insert(symbol, value);
                }
            }
        };
        let mut statements = |it: &AVec<'_, Statement<'_>>| seen.borrow_mut().assigned(it, scoping);
        let mut reference = |it: &IdentifierReference<'_>| seen.borrow_mut().reference(it, scoping);
        let mut statement = |it: &Statement<'_>| match it {
            Statement::ForInStatement(it) => seen.borrow_mut().loop_head(&it.left),
            Statement::ForOfStatement(it) => seen.borrow_mut().loop_head(&it.left),
            _ => {}
        };
        let mut function = |it: &Function<'_>| {
            let mut seen = seen.borrow_mut();
            seen.functions.push(it.span);
            seen.mapped_parameters(it, scoping);
            true
        };
        let mut arrow = |it: &ArrowFunctionExpression<'_>| {
            seen.borrow_mut().functions.push(it.span);
            true
        };
        let mut class = |it: &Class<'_>| {
            seen.borrow_mut().functions.push(it.span);
            true
        };
        Hooks {
            declaration: Some(&mut declaration),
            statement: Some(&mut statement),
            statements: Some(&mut statements),
            reference: Some(&mut reference),
            function: Some(&mut function),
            arrow: Some(&mut arrow),
            class: Some(&mut class),
            ..Hooks::default()
        }
        .visit_program(program);
    }
    let mut seen = seen.into_inner();
    let levels = Levels::new(std::mem::take(&mut seen.functions));
    let globals = unsafe_lane.then(|| GlobalWrites::of(program, scoping, &seen.texts));
    let assigned = seen
        .writes
        .keys()
        .copied()
        .filter(|symbol| seen.settles(*symbol, &levels, scoping, globals.as_ref()))
        .collect();
    let root_functions = root_functions(program, scoping, |symbol| {
        seen.root_safe(symbol, scoping, globals.as_ref())
    });
    Facts {
        texts: seen.texts,
        assigned,
        root_functions,
    }
}
