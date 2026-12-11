use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, LogicalOperator, UnaryOperator};
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::pass::Cx;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::class_shape::global_named;

const NOT_ITERABLE: &str = " is not an iterable or ArrayLike";

struct Site {
    probe: usize,
    guard: usize,
    run: Option<(usize, usize)>,
    holder: SymbolId,
}

fn symbol_of(expression: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Expression::Identifier(id) = expression.without_parentheses() else {
        return None;
    };
    scoping.get_reference(id.reference_id.get()?).symbol_id()
}

fn is(expression: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    symbol_of(expression, scoping) == Some(symbol)
}

fn symbol_iterator(expression: &Expression<'_>, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(), Expression::StaticMemberExpression(member)
        if !member.optional
            && member.property.name.as_str() == "iterator"
            && global_named(&member.object, "Symbol", scoping))
}

fn string_is(expression: &Expression<'_>, text: &str) -> bool {
    matches!(expression.without_parentheses(), Expression::StringLiteral(literal)
        if literal.value.as_str() == Some(text))
}

fn typeof_compare(
    expression: &Expression<'_>,
    equal: bool,
    text: &str,
    operand: impl Fn(&Expression<'_>) -> bool,
) -> bool {
    let Expression::BinaryExpression(binary) = expression.without_parentheses() else {
        return false;
    };
    let operator = if equal {
        matches!(
            binary.operator,
            BinaryOperator::Equality | BinaryOperator::StrictEquality
        )
    } else {
        matches!(
            binary.operator,
            BinaryOperator::Inequality | BinaryOperator::StrictInequality
        )
    };
    let typed = matches!(binary.left.without_parentheses(), Expression::UnaryExpression(unary)
        if unary.operator == UnaryOperator::Typeof && operand(&unary.argument));
    operator && typed && string_is(&binary.right, text)
}

fn and_parts<'k, 'a>(
    expression: &'k Expression<'a>,
) -> Option<(&'k Expression<'a>, &'k Expression<'a>)> {
    match expression.without_parentheses() {
        Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
            Some((&logical.left, &logical.right))
        }
        _ => None,
    }
}

fn probe_source<'k, 'a>(init: &'k Expression<'a>, scoping: &Scoping) -> Option<&'k Expression<'a>> {
    let (head, read) = and_parts(init)?;
    let (guard, iterator) = and_parts(head)?;
    let defined = typeof_compare(guard, false, "undefined", |operand| {
        global_named(operand, "Symbol", scoping)
    });
    let Expression::ComputedMemberExpression(member) = read.without_parentheses() else {
        return None;
    };
    let shaped = defined
        && symbol_iterator(iterator, scoping)
        && !member.optional
        && symbol_iterator(&member.expression, scoping)
        && symbol_of(&member.object, scoping).is_some();
    shaped.then_some(&member.object)
}

fn single<'k, 'a>(statement: &'k Statement<'a>) -> &'k Statement<'a> {
    match statement {
        Statement::BlockStatement(block) if block.body.len() == 1 => &block.body[0],
        other => other,
    }
}

fn assigned<'k, 'a>(
    statement: &'k Statement<'a>,
    target: SymbolId,
    scoping: &Scoping,
) -> Option<&'k Expression<'a>> {
    let Statement::ExpressionStatement(statement) = single(statement) else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = statement.expression.without_parentheses()
    else {
        return None;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
        return None;
    };
    let hits = id
        .reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
        == Some(target);
    (assign.operator == AssignmentOperator::Assign && hits).then_some(&assign.right)
}

fn calls_probe(
    expression: &Expression<'_>,
    probe: SymbolId,
    source: SymbolId,
    scoping: &Scoping,
) -> bool {
    let Expression::CallExpression(call) = expression.without_parentheses() else {
        return false;
    };
    let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
        return false;
    };
    !call.optional
        && !member.optional
        && member.property.name.as_str() == "call"
        && is(&member.object, probe, scoping)
        && matches!(call.arguments.as_slice(), [Argument::Identifier(id)]
            if id.reference_id.get().and_then(|reference| scoping.get_reference(reference).symbol_id()) == Some(source))
}

fn throws_not_iterable(statement: &Statement<'_>, source: SymbolId, scoping: &Scoping) -> bool {
    let Statement::ThrowStatement(throw) = single(statement) else {
        return false;
    };
    let Expression::CallExpression(call) = throw.argument.without_parentheses() else {
        return false;
    };
    let [Argument::BinaryExpression(message)] = call.arguments.as_slice() else {
        return false;
    };
    let stringified = matches!(message.left.without_parentheses(), Expression::CallExpression(inner)
        if global_named(&inner.callee, "String", scoping)
            && matches!(inner.arguments.as_slice(), [argument]
                if argument.as_expression().is_some_and(|value| is(value, source, scoping))));
    global_named(&call.callee, "Error", scoping)
        && message.operator == BinaryOperator::Addition
        && stringified
        && string_is(&message.right, NOT_ITERABLE)
}

fn array_fallback(
    statement: &Statement<'_>,
    holder: SymbolId,
    source: SymbolId,
    scoping: &Scoping,
) -> bool {
    let Statement::IfStatement(inner) = single(statement) else {
        return false;
    };
    let length = typeof_compare(&inner.test, true, "number", |operand| {
        matches!(operand.without_parentheses(), Expression::StaticMemberExpression(member)
            if member.property.name.as_str() == "length" && is(&member.object, source, scoping))
    });
    let next = assigned(&inner.consequent, holder, scoping).is_some_and(|value| {
        matches!(value.without_parentheses(), Expression::ObjectExpression(object)
            if object.properties.len() == 1)
    });
    length
        && next
        && inner
            .alternate
            .as_ref()
            .is_some_and(|alternate| throws_not_iterable(alternate, source, scoping))
}

fn guard_of(
    statement: &Statement<'_>,
    probe: SymbolId,
    source: SymbolId,
    scoping: &Scoping,
) -> Option<SymbolId> {
    let Statement::IfStatement(it) = statement else {
        return None;
    };
    if !is(&it.test, probe, scoping) {
        return None;
    }
    let Statement::ExpressionStatement(first) = single(&it.consequent) else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = first.expression.without_parentheses() else {
        return None;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
        return None;
    };
    let holder = scoping.get_reference(id.reference_id.get()?).symbol_id()?;
    let fits = assign.operator == AssignmentOperator::Assign
        && calls_probe(&assign.right, probe, source, scoping)
        && it
            .alternate
            .as_ref()
            .is_some_and(|alternate| array_fallback(alternate, holder, source, scoping));
    fits.then_some(holder)
}

fn binding(declarator: &VariableDeclarator<'_>) -> Option<SymbolId> {
    match &declarator.id {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

fn next_value(expression: &Expression<'_>, iterator: SymbolId, scoping: &Scoping) -> bool {
    let Expression::StaticMemberExpression(value) = expression.without_parentheses() else {
        return false;
    };
    let Expression::CallExpression(call) = value.object.without_parentheses() else {
        return false;
    };
    let Expression::StaticMemberExpression(next) = call.callee.without_parentheses() else {
        return false;
    };
    value.property.name.as_str() == "value"
        && !value.optional
        && !call.optional
        && call.arguments.is_empty()
        && !next.optional
        && next.property.name.as_str() == "next"
        && is(&next.object, iterator, scoping)
}

fn reads_next(
    declaration: &VariableDeclaration<'_>,
    iterator: SymbolId,
    scoping: &Scoping,
) -> bool {
    declaration.kind == VariableDeclarationKind::Var
        && declaration.declarations.iter().all(|declarator| {
            binding(declarator).is_some()
                && declarator
                    .init
                    .as_ref()
                    .is_some_and(|init| next_value(init, iterator, scoping))
        })
}

fn run_of(
    statements: &[Statement<'_>],
    at: usize,
    holder: SymbolId,
    scoping: &Scoping,
) -> Option<Run> {
    let Statement::VariableDeclaration(declaration) = statements.get(at)? else {
        return None;
    };
    let (first, rest) = declaration.declarations.split_first()?;
    let iterator = binding(first)?;
    let aliased = first
        .init
        .as_ref()
        .is_some_and(|init| is(init, holder, scoping));
    let head = declaration.kind == VariableDeclarationKind::Var
        && aliased
        && rest.iter().all(|declarator| {
            binding(declarator).is_some()
                && declarator
                    .init
                    .as_ref()
                    .is_some_and(|init| next_value(init, iterator, scoping))
        });
    if !head {
        return None;
    }
    let mut count = rest.len();
    let mut end = at + 1;
    while let Some(Statement::VariableDeclaration(next)) = statements.get(end) {
        if !reads_next(next, iterator, scoping) {
            break;
        }
        count += next.declarations.len();
        end += 1;
    }
    (count > 0).then_some(Run {
        iterator,
        count,
        end,
    })
}

struct Run {
    iterator: SymbolId,
    count: usize,
    end: usize,
}

fn used(symbol: SymbolId, reads: usize, writes: usize, scoping: &Scoping) -> bool {
    let references: Vec<bool> = scoping
        .get_resolved_references(symbol)
        .map(|reference| reference.is_write())
        .collect();
    scoping.symbol_redeclarations(symbol).is_empty()
        && references.iter().filter(|write| !**write).count() == reads
        && references.iter().filter(|write| **write).count() == writes
}

fn probe_at(statement: &Statement<'_>, scoping: &Scoping) -> Option<(SymbolId, SymbolId)> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let last = declaration.declarations.last()?;
    let source = probe_source(last.init.as_ref()?, scoping)?;
    Some((binding(last)?, symbol_of(source, scoping)?))
}

fn site_at(
    statements: &[Statement<'_>],
    probe: usize,
    guards: &Guards,
    scoping: &Scoping,
) -> Option<Site> {
    let (probe_symbol, source) = probe_at(statements.get(probe)?, scoping)?;
    let holder = guard_of(statements.get(probe + 1)?, probe_symbol, source, scoping)?;
    let distinct = source != holder && source != probe_symbol;
    if !distinct
        || written_by_another_function(source, scoping)
        || guards.foreign(source, scoping)
        || !used(probe_symbol, 2, 0, scoping)
        || !holder_writes(holder, scoping)
    {
        return None;
    }
    let run = run_of(statements, probe + 2, holder, scoping).filter(|run| {
        run.iterator != source
            && used(holder, 1, 2, scoping)
            && used(run.iterator, run.count, 0, scoping)
    });
    Some(Site {
        probe,
        guard: probe + 1,
        run: run.map(|run| (probe + 2, run.end)),
        holder,
    })
}

fn function_of(scope: ScopeId, scoping: &Scoping) -> ScopeId {
    scoping
        .scope_ancestors(scope)
        .find(|ancestor| scoping.scope_flags(*ancestor).is_function())
        .unwrap_or_else(|| scoping.root_scope_id())
}

fn written_by_another_function(symbol: SymbolId, scoping: &Scoping) -> bool {
    let home = function_of(scoping.symbol_scope_id(symbol), scoping);
    scoping
        .get_resolved_references(symbol)
        .filter(|reference| reference.is_write())
        .any(|reference| function_of(reference.scope_id(), scoping) != home)
}

#[derive(Default)]
struct Guards {
    class_written: FxHashSet<SymbolId>,
    argument_users: FxHashSet<ScopeId>,
}

impl Guards {
    fn foreign(&self, symbol: SymbolId, scoping: &Scoping) -> bool {
        let home = function_of(scoping.symbol_scope_id(symbol), scoping);
        self.class_written.contains(&symbol) || self.argument_users.contains(&home)
    }
}

struct GuardScan<'s> {
    scoping: &'s Scoping,
    guards: Guards,
    functions: Vec<ScopeId>,
    classes: usize,
}

impl GuardScan<'_> {
    fn note_arguments(&mut self, it: &IdentifierReference<'_>) {
        let unresolved = it
            .reference_id
            .get()
            .is_none_or(|reference| self.scoping.get_reference(reference).symbol_id().is_none());
        if it.name == "arguments" && unresolved {
            let home = self
                .functions
                .last()
                .copied()
                .unwrap_or_else(|| self.scoping.root_scope_id());
            self.guards.argument_users.insert(home);
        }
    }

    fn note_class_write(&mut self, it: &IdentifierReference<'_>) {
        let Some(reference) = it.reference_id.get() else {
            return;
        };
        let reference = self.scoping.get_reference(reference);
        if let Some(symbol) = reference.symbol_id().filter(|_| reference.is_write()) {
            self.guards.class_written.insert(symbol);
        }
    }
}

impl<'a> VisitJs<'a> for GuardScan<'_> {
    untwist_core::hooks!(visit_function, visit_class, visit_identifier_reference);

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let pushed = it.scope_id.get().map(|scope| self.functions.push(scope));
        walk_js::walk_function(self, it, flags);
        if pushed.is_some() {
            self.functions.pop();
        }
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.classes += 1;
        walk_js::walk_class(self, it);
        self.classes -= 1;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.note_arguments(it);
        if self.classes > 0 {
            self.note_class_write(it);
        }
    }
}

fn guards_of(program: &Program<'_>, scoping: &Scoping) -> Guards {
    let mut scan = GuardScan {
        scoping,
        guards: Guards::default(),
        functions: Vec::new(),
        classes: 0,
    };
    scan.visit_program(program);
    scan.guards
}

fn holder_writes(holder: SymbolId, scoping: &Scoping) -> bool {
    scoping.symbol_redeclarations(holder).is_empty()
        && scoping
            .get_resolved_references(holder)
            .filter(|reference| reference.is_write())
            .count()
            == 2
}

fn source_expression<'a>(statement: &mut Statement<'a>, cx: &Cx<'a, '_>) -> Option<Expression<'a>> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let mut last = declaration.declarations.pop()?;
    let Some(Expression::LogicalExpression(logical)) = last.init.as_mut() else {
        return None;
    };
    let Expression::ComputedMemberExpression(member) = &mut logical.right else {
        return None;
    };
    Some(member.object.take_in(cx))
}

fn pattern<'a>(
    statements: &mut [Statement<'a>],
    (run, end): (usize, usize),
    cx: &Cx<'a, '_>,
) -> BindingPattern<'a> {
    let mut elements = AVec::new_in(cx);
    for (offset, statement) in statements[run..end].iter_mut().enumerate() {
        let Statement::VariableDeclaration(declaration) = statement else {
            continue;
        };
        let skip = usize::from(offset == 0);
        for declarator in declaration.declarations.iter_mut().skip(skip) {
            let dummy = BindingPattern::new_binding_identifier(SPAN, "", cx);
            elements.push(Some(std::mem::replace(&mut declarator.id, dummy)));
        }
    }
    BindingPattern::new_array_pattern(SPAN, elements, None, cx)
}

fn holder_at(statements: &[Statement<'_>], holder: SymbolId) -> Option<(usize, usize)> {
    statements.iter().enumerate().find_map(|(at, statement)| {
        let Statement::VariableDeclaration(declaration) = statement else {
            return None;
        };
        if declaration.kind != VariableDeclarationKind::Var {
            return None;
        }
        declaration
            .declarations
            .iter()
            .position(|declarator| declarator.init.is_none() && binding(declarator) == Some(holder))
            .map(|index| (at, index))
    })
}

fn emptied(statement: &Statement<'_>) -> bool {
    matches!(statement, Statement::VariableDeclaration(declaration) if declaration.declarations.is_empty())
}

fn remove_all(statements: &mut AVec<'_, Statement<'_>>, mut gone: Vec<usize>) {
    gone.sort_unstable();
    gone.dedup();
    for at in gone.into_iter().rev() {
        statements.remove(at);
    }
}

fn apply_run<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    site: &Site,
    (run, end): (usize, usize),
    cx: &Cx<'a, '_>,
) -> Option<()> {
    let (holder_statement, holder_index) = holder_at(statements, site.holder)?;
    let source = source_expression(&mut statements[site.probe], cx)?;
    let target = pattern(statements, (run, end), cx);
    let declarator = VariableDeclarator::new(SPAN, target, None, Some(source), false, cx);
    statements[run] = Statement::new_variable_declaration(
        SPAN,
        VariableDeclarationKind::Var,
        AVec::from_iter_in([declarator], cx),
        false,
        cx,
    );
    if let Statement::VariableDeclaration(declaration) = &mut statements[holder_statement] {
        declaration.declarations.remove(holder_index);
    }
    let mut gone: Vec<usize> = std::iter::once(site.guard).chain(run + 1..end).collect();
    gone.extend(
        [site.probe, holder_statement]
            .into_iter()
            .filter(|at| emptied(&statements[*at])),
    );
    remove_all(statements, gone);
    Some(())
}

fn iterator_read<'a>(statement: &mut Statement<'a>, cx: &Cx<'a, '_>) -> Option<Expression<'a>> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let mut last = declaration.declarations.pop()?;
    let Some(Expression::LogicalExpression(logical)) = last.init.as_mut() else {
        return None;
    };
    let read = logical.right.take_in(cx);
    Some(Expression::new_call_expression(
        SPAN,
        read,
        None,
        AVec::new_in(cx),
        false,
        cx,
    ))
}

fn apply_read<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    site: &Site,
    cx: &Cx<'a, '_>,
) -> Option<()> {
    let call = iterator_read(&mut statements[site.probe], cx)?;
    let Statement::IfStatement(guard) = &mut statements[site.guard] else {
        return None;
    };
    let mut kept = guard.consequent.take_in(cx);
    if let Statement::BlockStatement(block) = &mut kept {
        kept = block.body.pop()?;
    }
    let Statement::ExpressionStatement(assign) = &mut kept else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = assign.expression.without_parentheses_mut()
    else {
        return None;
    };
    assign.right = call;
    statements[site.guard] = kept;
    if emptied(&statements[site.probe]) {
        statements.remove(site.probe);
    }
    Some(())
}

fn apply<'a>(statements: &mut AVec<'a, Statement<'a>>, site: &Site, cx: &Cx<'a, '_>) -> Option<()> {
    match site.run {
        Some(run) => apply_run(statements, site, run, cx),
        None => apply_read(statements, site, cx),
    }
}

fn rewrite_list<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    guards: &Guards,
    cx: &Cx<'a, '_>,
) -> usize {
    let mut changes = 0;
    loop {
        let scoping = cx.scoping();
        let found = (0..statements.len())
            .filter_map(|at| site_at(statements, at, guards, scoping))
            .find(|site| site.run.is_none() || holder_at(statements, site.holder).is_some());
        let Some(site) = found else {
            break;
        };
        if apply(statements, &site, cx).is_none() {
            break;
        }
        changes += 1;
    }
    changes
}

struct Lists<'c, 'a, 'x> {
    cx: &'c Cx<'a, 'x>,
    guards: Guards,
    changes: usize,
}

impl<'a> VisitMut<'a> for Lists<'_, 'a, '_> {
    fn visit_statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        walk_mut::walk_statements(self, it);
        self.changes += rewrite_list(it, &self.guards, self.cx);
    }
}

pub fn may_hold(source: &str) -> bool {
    source.contains(NOT_ITERABLE)
}

pub fn convert<'a>(program: &mut Program<'a>, cx: &Cx<'a, '_>) -> usize {
    let guards = guards_of(program, cx.scoping());
    let mut lists = Lists {
        cx,
        guards,
        changes: 0,
    };
    lists.visit_program(program);
    lists.changes
}
