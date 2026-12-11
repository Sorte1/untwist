use oxc_allocator::{Box as ABox, TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_str::Ident;
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;

use untwist_core::pass::Cx;

use super::chain::resolves_to;
use super::global::is_site;
use super::leading::{leading, leading_mut};
use super::mentions::plain_mentions;
use super::rest_loop;
use super::runtime::{Key, Runtime};

pub struct Gate<'r> {
    pub runtime: &'r Runtime,
    pub make: Key,
    pub from: Option<Key>,
    pub literal_only: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Decl(usize, usize),
    Expr(usize),
    Loop(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lead {
    Slot(Slot),
    Return(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Bind,
    Assign,
}

#[derive(Clone, Copy, Debug)]
enum Elem {
    Next(Slot),
    Hole(Slot),
    Default(Slot, Slot),
    Rest(Slot),
    Reuse(Slot),
}

impl Elem {
    fn slots(self) -> Vec<Slot> {
        match self {
            Elem::Next(slot) | Elem::Hole(slot) | Elem::Rest(slot) | Elem::Reuse(slot) => {
                vec![slot]
            }
            Elem::Default(temp, target) => vec![temp, target],
        }
    }
}

struct Run {
    make: Slot,
    iterator: SymbolId,
    elems: Vec<Elem>,
    kind: Kind,
    inline: Option<Lead>,
}

impl Run {
    fn holds_value(&self) -> bool {
        self.inline.is_some() || matches!(self.elems.last(), Some(Elem::Reuse(_)))
    }

    fn keeps_declaration(&self) -> bool {
        self.kind == Kind::Assign && self.holds_value() && matches!(self.make, Slot::Decl(..))
    }
}

fn slots(statements: &[Statement<'_>]) -> Vec<Option<Slot>> {
    let mut out = Vec::new();
    for (at, statement) in statements.iter().enumerate() {
        match statement {
            Statement::VariableDeclaration(declaration)
                if declaration.kind == VariableDeclarationKind::Var =>
            {
                out.extend(
                    (0..declaration.declarations.len()).map(|index| Some(Slot::Decl(at, index))),
                );
            }
            Statement::ExpressionStatement(_) => out.push(Some(Slot::Expr(at))),
            Statement::ForStatement(_) => out.push(Some(Slot::Loop(at))),
            _ => out.push(None),
        }
    }
    out
}

fn declarator<'k, 'a>(
    statements: &'k [Statement<'a>],
    slot: Slot,
) -> Option<&'k VariableDeclarator<'a>> {
    let Slot::Decl(at, index) = slot else {
        return None;
    };
    match statements.get(at)? {
        Statement::VariableDeclaration(declaration) => declaration.declarations.get(index),
        _ => None,
    }
}

fn expression<'k, 'a>(statements: &'k [Statement<'a>], slot: Slot) -> Option<&'k Expression<'a>> {
    let Slot::Expr(at) = slot else {
        return None;
    };
    match statements.get(at)? {
        Statement::ExpressionStatement(it) => Some(&it.expression),
        _ => None,
    }
}

fn binding(declarator: &VariableDeclarator<'_>) -> Option<SymbolId> {
    match &declarator.id {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

fn plain_assignment<'k, 'a>(
    expression: &'k Expression<'a>,
) -> Option<&'k AssignmentExpression<'a>> {
    match expression.without_parentheses() {
        Expression::AssignmentExpression(assignment)
            if assignment.operator == AssignmentOperator::Assign
                && assignment
                    .left
                    .as_simple_assignment_target()
                    .is_some_and(|target| {
                        matches!(
                            target,
                            SimpleAssignmentTarget::AssignmentTargetIdentifier(_)
                                | SimpleAssignmentTarget::StaticMemberExpression(_)
                        )
                    }) =>
        {
            Some(assignment)
        }
        _ => None,
    }
}

fn assigned_symbol(assignment: &AssignmentExpression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let AssignmentTarget::AssignmentTargetIdentifier(id) = &assignment.left else {
        return None;
    };
    scoping.get_reference(id.reference_id.get()?).symbol_id()
}

fn is_symbol(expression: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(), Expression::Identifier(id) if resolves_to(id, symbol, scoping))
}

fn is_next(expression: &Expression<'_>, iterator: SymbolId, scoping: &Scoping) -> bool {
    let Expression::CallExpression(call) = expression.without_parentheses() else {
        return false;
    };
    let plain = call.arguments.is_empty() && !call.optional;
    plain
        && matches!(call.callee.without_parentheses(), Expression::StaticMemberExpression(member)
            if !member.optional && member.property.name.as_str() == "next"
                && is_symbol(&member.object, iterator, scoping))
}

fn is_next_value(expression: &Expression<'_>, iterator: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(), Expression::StaticMemberExpression(member)
        if !member.optional && member.property.name.as_str() == "value"
            && is_next(&member.object, iterator, scoping))
}

fn next_statement_lead(statements: &[Statement<'_>], at: usize) -> Option<Lead> {
    match statements.get(at)? {
        Statement::VariableDeclaration(declaration)
            if declaration.kind == VariableDeclarationKind::Var =>
        {
            Some(Lead::Slot(Slot::Decl(at, 0)))
        }
        Statement::ExpressionStatement(_) => Some(Lead::Slot(Slot::Expr(at))),
        Statement::ReturnStatement(it) if it.argument.is_some() => Some(Lead::Return(at)),
        _ => None,
    }
}

fn lead_of<'k, 'a>(statements: &'k [Statement<'a>], lead: Lead) -> Option<&'k Expression<'a>> {
    match lead {
        Lead::Slot(slot @ Slot::Decl(..)) => {
            let found = declarator(statements, slot)?;
            matches!(found.id, BindingPattern::BindingIdentifier(_)).then_some(found.init.as_ref()?)
        }
        Lead::Slot(slot @ Slot::Expr(_)) => expression(statements, slot),
        Lead::Slot(Slot::Loop(_)) => None,
        Lead::Return(at) => match statements.get(at)? {
            Statement::ReturnStatement(it) => it.argument.as_ref(),
            _ => None,
        },
    }
}

struct Matcher<'g, 'r, 's, 'k, 'a> {
    gate: &'g Gate<'r>,
    scoping: &'s Scoping,
    statements: &'k [Statement<'a>],
}

impl<'k, 'a> Matcher<'_, '_, '_, 'k, 'a> {
    fn helper_call(&self, expression: &'k Expression<'a>, key: &Key) -> Option<&'k Expression<'a>> {
        let Expression::CallExpression(call) = expression.without_parentheses() else {
            return None;
        };
        let callee = match call.callee.without_parentheses() {
            Expression::SequenceExpression(sequence) if sequence.expressions.len() == 2 => {
                matches!(
                    sequence.expressions.first()?.without_parentheses(),
                    Expression::NumericLiteral(_)
                )
                .then_some(())?;
                sequence.expressions.last()?
            }
            other => other,
        };
        let fits = !call.optional
            && call.arguments.len() == 1
            && is_site(callee, key, self.gate.runtime, self.scoping);
        fits.then(|| call.arguments.first()?.as_expression())
            .flatten()
    }

    fn source_fits(&self, source: &Expression<'_>) -> bool {
        !self.gate.literal_only
            || matches!(source.without_parentheses(), Expression::ArrayExpression(array)
                if array.elements.iter().all(|element| !matches!(element, ArrayExpressionElement::SpreadElement(_))))
            || matches!(source.without_parentheses(), Expression::StringLiteral(_))
    }

    fn make(&self, slot: Slot) -> Option<SymbolId> {
        let (symbol, value) = match slot {
            Slot::Loop(_) => return None,
            Slot::Decl(..) => {
                let found = declarator(self.statements, slot)?;
                (binding(found)?, found.init.as_ref()?)
            }
            Slot::Expr(_) => {
                let assignment = plain_assignment(expression(self.statements, slot)?)?;
                (
                    assigned_symbol(assignment, self.scoping)?,
                    &assignment.right,
                )
            }
        };
        let source = self.helper_call(value, &self.gate.make)?;
        self.source_fits(source).then_some(symbol)
    }

    fn value_of(&self, slot: Slot) -> Option<(Kind, &'k Expression<'a>)> {
        match slot {
            Slot::Loop(_) => None,
            Slot::Decl(..) => {
                let found = declarator(self.statements, slot)?;
                binding(found)?;
                Some((Kind::Bind, found.init.as_ref()?))
            }
            Slot::Expr(_) => {
                let assignment = plain_assignment(expression(self.statements, slot)?)?;
                Some((Kind::Assign, &assignment.right))
            }
        }
    }

    fn target_symbol(&self, slot: Slot) -> Option<SymbolId> {
        match slot {
            Slot::Loop(_) => None,
            Slot::Decl(..) => binding(declarator(self.statements, slot)?),
            Slot::Expr(_) => assigned_symbol(
                plain_assignment(expression(self.statements, slot)?)?,
                self.scoping,
            ),
        }
    }

    fn defaulted(&self, temp: SymbolId, slot: Slot) -> bool {
        let Some((_, value)) = self.value_of(slot) else {
            return false;
        };
        let Expression::ConditionalExpression(conditional) = value.without_parentheses() else {
            return false;
        };
        let Expression::BinaryExpression(test) = conditional.test.without_parentheses() else {
            return false;
        };
        let undefined = matches!(test.right.without_parentheses(), Expression::UnaryExpression(unary)
            if unary.operator == UnaryOperator::Void && matches!(unary.argument, Expression::NumericLiteral(_)));
        test.operator == BinaryOperator::StrictEquality
            && undefined
            && is_symbol(&test.left, temp, self.scoping)
            && is_symbol(&conditional.alternate, temp, self.scoping)
    }

    fn temp_only(&self, temp: SymbolId, slot: Slot) -> bool {
        let writes = usize::from(matches!(slot, Slot::Expr(_)));
        self.scoping.get_resolved_reference_ids(temp).len() == writes + 2
    }

    fn elem(&self, iterator: SymbolId, rest: &[Option<Slot>]) -> Option<(Elem, Kind, usize)> {
        let slot = (*rest.first()?)?;
        if let Slot::Loop(at) = slot {
            let drains = rest_loop::drains(self.statements.get(at)?, iterator, self.scoping);
            return drains.then_some((Elem::Rest(slot), Kind::Bind, 1));
        }
        if let Some(found) = expression(self.statements, slot) {
            if is_next(found, iterator, self.scoping) {
                return Some((Elem::Hole(slot), Kind::Assign, 1));
            }
        }
        let (kind, value) = self.value_of(slot)?;
        if let Some(from) = &self.gate.from {
            if self
                .helper_call(value, from)
                .is_some_and(|argument| is_symbol(argument, iterator, self.scoping))
            {
                return Some((Elem::Rest(slot), kind, 1));
            }
        }
        if !is_next_value(value, iterator, self.scoping) {
            return None;
        }
        if kind == Kind::Assign && self.target_symbol(slot) == Some(iterator) {
            return Some((Elem::Reuse(slot), kind, 1));
        }
        let next = rest.get(1).copied().flatten();
        if let (Some(temp), Some(target)) = (self.target_symbol(slot), next) {
            if self.defaulted(temp, target) && self.temp_only(temp, slot) {
                let (kind, _) = self.value_of(target)?;
                return Some((Elem::Default(slot, target), kind, 2));
            }
        }
        Some((Elem::Next(slot), kind, 1))
    }

    fn run_from(&self, items: &[Option<Slot>], at: usize) -> Option<Run> {
        let make = (*items.get(at)?)?;
        let iterator = self.make(make)?;
        let mut elems = Vec::new();
        let mut kind = None;
        let mut next = at + 1;
        while let Some((elem, found, used)) = self.elem(iterator, items.get(next..).unwrap_or(&[]))
        {
            if !matches!(elem, Elem::Hole(_) | Elem::Reuse(_)) {
                if kind.is_some_and(|known| known != found) {
                    break;
                }
                kind = Some(found);
            }
            elems.push(elem);
            next += used;
            if matches!(elem, Elem::Rest(_) | Elem::Reuse(_)) {
                break;
            }
        }
        let ends = matches!(elems.last(), Some(Elem::Rest(_) | Elem::Reuse(_)));
        while matches!(elems.last(), Some(Elem::Hole(_))) {
            elems.pop();
        }
        let inline = match (ends, elems.last()) {
            (false, Some(last)) => self.inline_after(*last, iterator),
            _ => None,
        };
        let later = match elems.last() {
            Some(Elem::Reuse(Slot::Expr(at))) => plain_mentions(
                self.statements.get(at + 1..).unwrap_or(&[]),
                iterator,
                self.scoping,
            ),
            _ => 0,
        };
        let reads = elems.len() + usize::from(inline.is_some()) + later;
        let writes = usize::from(matches!(make, Slot::Expr(_)))
            + usize::from(matches!(elems.last(), Some(Elem::Reuse(_))));
        let whole = self.scoping.get_resolved_reference_ids(iterator).len() == reads + writes;
        let run = Run {
            make,
            iterator,
            elems,
            kind: kind?,
            inline,
        };
        let bindable =
            !(run.kind == Kind::Bind && run.holds_value()) || matches!(run.make, Slot::Decl(..));
        (whole && !run.elems.is_empty() && bindable).then_some(run)
    }

    fn inline_after(&self, last: Elem, iterator: SymbolId) -> Option<Lead> {
        let lead = match *last.slots().last()? {
            Slot::Decl(at, index) => {
                let Statement::VariableDeclaration(declaration) = self.statements.get(at)? else {
                    return None;
                };
                if index + 1 < declaration.declarations.len() {
                    Lead::Slot(Slot::Decl(at, index + 1))
                } else {
                    next_statement_lead(self.statements, at + 1)?
                }
            }
            Slot::Expr(at) => next_statement_lead(self.statements, at + 1)?,
            Slot::Loop(_) => return None,
        };
        let expression = lead_of(self.statements, lead)?;
        is_next_value(leading(expression), iterator, self.scoping).then_some(lead)
    }
}

fn first_run(statements: &[Statement<'_>], gate: &Gate<'_>, scoping: &Scoping) -> Option<Run> {
    let matcher = Matcher {
        gate,
        scoping,
        statements,
    };
    let items = slots(statements);
    (0..items.len()).find_map(|at| matcher.run_from(&items, at))
}

fn take_declarator<'k, 'a>(
    statements: &'k mut [Statement<'a>],
    slot: Slot,
) -> Option<&'k mut VariableDeclarator<'a>> {
    let Slot::Decl(at, index) = slot else {
        return None;
    };
    match statements.get_mut(at)? {
        Statement::VariableDeclaration(declaration) => declaration.declarations.get_mut(index),
        _ => None,
    }
}

fn take_assignment<'k, 'a>(
    statements: &'k mut [Statement<'a>],
    slot: Slot,
) -> Option<&'k mut AssignmentExpression<'a>> {
    let Slot::Expr(at) = slot else {
        return None;
    };
    match statements.get_mut(at)? {
        Statement::ExpressionStatement(it) => match it.expression.without_parentheses_mut() {
            Expression::AssignmentExpression(assignment) => Some(assignment),
            _ => None,
        },
        _ => None,
    }
}

fn value_mut<'k, 'a>(
    statements: &'k mut [Statement<'a>],
    slot: Slot,
) -> Option<&'k mut Expression<'a>> {
    match slot {
        Slot::Decl(..) => take_declarator(statements, slot)?.init.as_mut(),
        Slot::Expr(_) => Some(&mut take_assignment(statements, slot)?.right),
        Slot::Loop(_) => None,
    }
}

fn source<'a>(
    statements: &mut [Statement<'a>],
    slot: Slot,
    cx: &Cx<'a, '_>,
) -> Option<Expression<'a>> {
    let Expression::CallExpression(call) = value_mut(statements, slot)?.without_parentheses_mut()
    else {
        return None;
    };
    let argument = call.arguments.first_mut()?.as_expression_mut()?;
    Some(argument.take_in(cx))
}

fn default_of<'a>(
    statements: &mut [Statement<'a>],
    slot: Slot,
    cx: &Cx<'a, '_>,
) -> Option<Expression<'a>> {
    let Expression::ConditionalExpression(conditional) =
        value_mut(statements, slot)?.without_parentheses_mut()
    else {
        return None;
    };
    Some(cx.unnamed_value(conditional.consequent.take_in(cx)))
}

fn bound<'a>(
    statements: &mut [Statement<'a>],
    slot: Slot,
    cx: &Cx<'a, '_>,
) -> Option<BindingPattern<'a>> {
    let dummy = BindingPattern::new_binding_identifier(SPAN, "", cx);
    let id = match slot {
        Slot::Loop(at) => rest_loop::list_binding(statements.get_mut(at)?)?,
        _ => &mut take_declarator(statements, slot)?.id,
    };
    Some(std::mem::replace(id, dummy))
}

fn assigned<'a>(
    statements: &mut [Statement<'a>],
    slot: Slot,
    cx: &Cx<'a, '_>,
) -> Option<AssignmentTarget<'a>> {
    let found = take_assignment(statements, slot)?;
    Some(found.left.take_in(cx))
}

fn binding_pattern<'a>(
    statements: &mut [Statement<'a>],
    run: &Run,
    cx: &Cx<'a, '_>,
) -> Option<BindingPattern<'a>> {
    let mut elements = AVec::new_in(cx);
    let mut rest = None;
    for elem in &run.elems {
        match *elem {
            Elem::Hole(_) => elements.push(None),
            Elem::Next(slot) => elements.push(Some(bound(statements, slot, cx)?)),
            Elem::Default(_, target) => {
                let init = default_of(statements, target, cx)?;
                let left = bound(statements, target, cx)?;
                elements.push(Some(BindingPattern::new_assignment_pattern(
                    SPAN, left, init, cx,
                )));
            }
            Elem::Rest(slot) => {
                let argument = bound(statements, slot, cx)?;
                rest = Some(ABox::new_in(
                    BindingRestElement::new(SPAN, argument, cx),
                    cx,
                ));
            }
            Elem::Reuse(_) => elements.push(Some(bound(statements, run.make, cx)?)),
        }
    }
    if run.inline.is_some() {
        elements.push(Some(bound(statements, run.make, cx)?));
    }
    Some(BindingPattern::new_array_pattern(SPAN, elements, rest, cx))
}

fn assignment_pattern<'a>(
    statements: &mut [Statement<'a>],
    run: &Run,
    cx: &Cx<'a, '_>,
) -> Option<AssignmentTarget<'a>> {
    let mut elements = AVec::new_in(cx);
    let mut rest = None;
    for elem in &run.elems {
        match *elem {
            Elem::Hole(_) => elements.push(None),
            Elem::Next(slot) => elements.push(Some(AssignmentTargetMaybeDefault::from(assigned(
                statements, slot, cx,
            )?))),
            Elem::Default(_, target) => {
                let init = default_of(statements, target, cx)?;
                let binding = assigned(statements, target, cx)?;
                elements.push(Some(
                    AssignmentTargetMaybeDefault::new_assignment_target_with_default(
                        SPAN, binding, init, cx,
                    ),
                ));
            }
            Elem::Rest(slot) => {
                let target = assigned(statements, slot, cx)?;
                rest = Some(ABox::new_in(
                    AssignmentTargetRest::new(SPAN, target, cx),
                    cx,
                ));
            }
            Elem::Reuse(slot) => elements.push(Some(AssignmentTargetMaybeDefault::from(assigned(
                statements, slot, cx,
            )?))),
        }
    }
    if run.inline.is_some() {
        let name = cx.scoping().symbol_name(run.iterator);
        let target = AssignmentTarget::new_assignment_target_identifier(
            SPAN,
            Ident::from_str_in(name, cx),
            cx,
        );
        elements.push(Some(AssignmentTargetMaybeDefault::from(target)));
    }
    Some(AssignmentTarget::ArrayAssignmentTarget(
        ArrayAssignmentTarget::boxed(SPAN, elements, rest, cx),
    ))
}

enum Made<'a> {
    Declarator(VariableDeclarator<'a>),
    Statement(Statement<'a>),
}

fn inline_mut<'k, 'a>(
    statements: &'k mut [Statement<'a>],
    lead: Lead,
) -> Option<&'k mut Expression<'a>> {
    let found = match lead {
        Lead::Slot(slot @ Slot::Decl(..)) => take_declarator(statements, slot)?.init.as_mut()?,
        Lead::Slot(Slot::Expr(at)) => match statements.get_mut(at)? {
            Statement::ExpressionStatement(it) => &mut it.expression,
            _ => return None,
        },
        Lead::Slot(Slot::Loop(_)) => return None,
        Lead::Return(at) => match statements.get_mut(at)? {
            Statement::ReturnStatement(it) => it.argument.as_mut()?,
            _ => return None,
        },
    };
    leading_mut(found)
}

fn replace_inline<'a>(statements: &mut [Statement<'a>], run: &Run, cx: &Cx<'a, '_>) -> Option<()> {
    let Some(slot) = run.inline else {
        return Some(());
    };
    let name = Ident::from_str_in(cx.scoping().symbol_name(run.iterator), cx);
    *inline_mut(statements, slot)? = Expression::new_identifier(SPAN, name, cx);
    Some(())
}

fn made<'a>(statements: &mut [Statement<'a>], run: &Run, cx: &Cx<'a, '_>) -> Option<Made<'a>> {
    replace_inline(statements, run, cx)?;
    let init = source(statements, run.make, cx)?;
    Some(match run.kind {
        Kind::Bind => {
            let pattern = binding_pattern(statements, run, cx)?;
            Made::Declarator(VariableDeclarator::new(
                SPAN,
                pattern,
                None,
                Some(init),
                false,
                cx,
            ))
        }
        Kind::Assign => {
            let target = assignment_pattern(statements, run, cx)?;
            let assignment = Expression::new_assignment_expression(
                SPAN,
                AssignmentOperator::Assign,
                target,
                init,
                cx,
            );
            Made::Statement(Statement::new_expression_statement(SPAN, assignment, cx))
        }
    })
}

fn consumed(run: &Run) -> Vec<Slot> {
    let mut out = vec![run.make];
    out.extend(run.elems.iter().flat_map(|elem| elem.slots()));
    out
}

fn rebuild<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    run: &Run,
    made: Made<'a>,
    cx: &Cx<'a, '_>,
) -> Option<()> {
    let gone = consumed(run);
    let (anchor, anchor_index) = match run.make {
        Slot::Decl(at, index) => (at, Some(index)),
        Slot::Expr(at) | Slot::Loop(at) => (at, None),
    };
    let mut made = Some(made);
    let old = statements.take_in(cx);
    for (at, mut statement) in old.into_iter().enumerate() {
        let mut after = None;
        if let Statement::VariableDeclaration(declaration) = &mut statement {
            let taken = std::mem::replace(&mut declaration.declarations, AVec::new_in(cx));
            for (index, declarator) in taken.into_iter().enumerate() {
                if at == anchor && anchor_index == Some(index) {
                    match made.take()? {
                        Made::Declarator(new) => declaration.declarations.push(new),
                        Made::Statement(new) => {
                            if run.keeps_declaration() {
                                let mut kept = declarator;
                                kept.init = None;
                                declaration.declarations.push(kept);
                            }
                            after = Some(new);
                        }
                    }
                } else if !gone.contains(&Slot::Decl(at, index)) {
                    declaration.declarations.push(declarator);
                }
            }
            if !declaration.declarations.is_empty() {
                statements.push(statement);
            }
        } else if at == anchor && anchor_index.is_none() {
            match made.take()? {
                Made::Statement(new) => statements.push(new),
                Made::Declarator(new) => {
                    let declarations = AVec::from_iter_in([new], cx);
                    statements.push(Statement::new_variable_declaration(
                        SPAN,
                        VariableDeclarationKind::Var,
                        declarations,
                        false,
                        cx,
                    ));
                }
            }
        } else if !gone.contains(&Slot::Expr(at)) && !gone.contains(&Slot::Loop(at)) {
            statements.push(statement);
        }
        statements.extend(after);
    }
    made.is_none().then_some(())
}

fn split_sequences<'a>(statements: &mut AVec<'a, Statement<'a>>, gate: &Gate<'_>, cx: &Cx<'a, '_>) {
    let old = statements.take_in(cx);
    for statement in old {
        if !makes(&statement, gate, cx.scoping()) {
            statements.push(statement);
            continue;
        }
        let Statement::ExpressionStatement(mut it) = statement else {
            continue;
        };
        let Expression::SequenceExpression(sequence) = it.expression.take_in(cx) else {
            continue;
        };
        for part in sequence.unbox().expressions {
            statements.push(Statement::new_expression_statement(SPAN, part, cx));
        }
    }
}

fn makes(statement: &Statement<'_>, gate: &Gate<'_>, scoping: &Scoping) -> bool {
    let Statement::ExpressionStatement(it) = statement else {
        return false;
    };
    let Expression::SequenceExpression(sequence) = &it.expression else {
        return false;
    };
    let matcher = Matcher {
        gate,
        scoping,
        statements: &[],
    };
    sequence.expressions.iter().any(|part| {
        plain_assignment(part)
            .is_some_and(|assignment| matcher.helper_call(&assignment.right, &gate.make).is_some())
    })
}

pub fn rewrite_list<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    gate: &Gate<'_>,
    cx: &Cx<'a, '_>,
) -> usize {
    if statements
        .iter()
        .any(|statement| makes(statement, gate, cx.scoping()))
    {
        split_sequences(statements, gate, cx);
    }
    rest_loop::split_loop_heads(statements, cx);
    let mut changes = 0;
    while let Some(run) = first_run(statements, gate, cx.scoping()) {
        let Some(made) = made(statements, &run, cx) else {
            return changes;
        };
        if rebuild(statements, &run, made, cx).is_none() {
            return changes;
        }
        changes += 1;
    }
    changes
}
