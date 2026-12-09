use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_str::Ident;
use oxc_syntax::identifier::is_identifier_name;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;
use untwist_core::pass::Cx;

use super::chain::resolves_to;
use super::object_rest::{member_key, tail, Tail};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pos {
    pub at: usize,
    pub index: usize,
}

#[derive(Clone, Copy, Debug)]
struct Pick {
    read: Pos,
    bind: Pos,
}

impl Pick {
    fn defaulted(self) -> bool {
        self.read != self.bind
    }
}

struct Plan {
    holder: Pos,
    symbol: SymbolId,
    whole: bool,
    picks: Vec<Pick>,
    tail: Option<Tail>,
}

fn chains(statements: &[Statement<'_>]) -> Vec<Vec<Pos>> {
    let mut out = Vec::new();
    let mut current = Vec::new();
    for (at, statement) in statements.iter().enumerate() {
        match statement {
            Statement::VariableDeclaration(declaration)
                if declaration.kind == VariableDeclarationKind::Var =>
            {
                current.extend((0..declaration.declarations.len()).map(|index| Pos { at, index }));
            }
            _ => out.push(std::mem::take(&mut current)),
        }
    }
    out.push(current);
    out.retain(|chain| chain.len() > 1);
    out
}

pub fn decl<'k, 'a>(
    statements: &'k [Statement<'a>],
    pos: Pos,
) -> Option<&'k VariableDeclarator<'a>> {
    match statements.get(pos.at)? {
        Statement::VariableDeclaration(declaration) => declaration.declarations.get(pos.index),
        _ => None,
    }
}

fn decl_mut<'k, 'a>(
    statements: &'k mut [Statement<'a>],
    pos: Pos,
) -> Option<&'k mut VariableDeclarator<'a>> {
    match statements.get_mut(pos.at)? {
        Statement::VariableDeclaration(declaration) => declaration.declarations.get_mut(pos.index),
        _ => None,
    }
}

fn last_leaf<'k>(pattern: &'k BindingPattern<'_>) -> Option<&'k BindingIdentifier<'k>> {
    match pattern {
        BindingPattern::BindingIdentifier(id) => Some(id),
        BindingPattern::ArrayPattern(array) if array.rest.is_none() => {
            last_leaf(array.elements.last()?.as_ref()?)
        }
        BindingPattern::ObjectPattern(object) if object.rest.is_none() => {
            last_leaf(&object.properties.last()?.value)
        }
        BindingPattern::AssignmentPattern(assignment) => last_leaf(&assignment.left),
        _ => None,
    }
}

fn last_leaf_mut<'k, 'a>(
    pattern: &'k mut BindingPattern<'a>,
) -> Option<&'k mut BindingPattern<'a>> {
    match pattern {
        BindingPattern::BindingIdentifier(_) => Some(pattern),
        BindingPattern::ArrayPattern(array) => last_leaf_mut(array.elements.last_mut()?.as_mut()?),
        BindingPattern::ObjectPattern(object) => {
            last_leaf_mut(&mut object.properties.last_mut()?.value)
        }
        BindingPattern::AssignmentPattern(assignment) => last_leaf_mut(&mut assignment.left),
    }
}

pub fn stable(symbol: SymbolId, scoping: &Scoping) -> bool {
    scoping.symbol_redeclarations(symbol).is_empty()
        && scoping
            .get_resolved_references(symbol)
            .all(|reference| !reference.is_write())
}

fn is_symbol(expression: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(), Expression::Identifier(id) if resolves_to(id, symbol, scoping))
}

fn declared_key(expression: &Expression<'_>, scoping: &Scoping) -> bool {
    match expression {
        Expression::StringLiteral(_) | Expression::NumericLiteral(_) => true,
        Expression::Identifier(id) => id
            .reference_id
            .get()
            .is_some_and(|reference| scoping.get_reference(reference).symbol_id().is_some()),
        _ => false,
    }
}

fn reads_member(init: Option<&Expression<'_>>, holder: SymbolId, scoping: &Scoping) -> bool {
    match init {
        Some(Expression::StaticMemberExpression(member)) => {
            !member.optional && is_symbol(&member.object, holder, scoping)
        }
        Some(Expression::ComputedMemberExpression(member)) => {
            !member.optional
                && is_symbol(&member.object, holder, scoping)
                && declared_key(&member.expression, scoping)
        }
        _ => false,
    }
}

fn defaults(init: Option<&Expression<'_>>, temp: SymbolId, scoping: &Scoping) -> bool {
    let Some(Expression::ConditionalExpression(conditional)) = init else {
        return false;
    };
    let Expression::BinaryExpression(test) = conditional.test.without_parentheses() else {
        return false;
    };
    let undefined = matches!(test.right.without_parentheses(), Expression::UnaryExpression(unary)
        if unary.operator == UnaryOperator::Void && matches!(unary.argument, Expression::NumericLiteral(_)));
    test.operator == BinaryOperator::StrictEquality
        && undefined
        && is_symbol(&test.left, temp, scoping)
        && is_symbol(&conditional.alternate, temp, scoping)
}

struct Matcher<'k, 'a, 's> {
    statements: &'k [Statement<'a>],
    scoping: &'s Scoping,
    unsafe_lane: bool,
}

impl Matcher<'_, '_, '_> {
    fn removable(&self, symbol: SymbolId) -> bool {
        self.unsafe_lane || self.scoping.symbol_scope_id(symbol) != self.scoping.root_scope_id()
    }

    fn temp_of(&self, read: Pos, next: Option<Pos>) -> Option<Pos> {
        let next = next?;
        let BindingPattern::BindingIdentifier(id) = &decl(self.statements, read)?.id else {
            return None;
        };
        let temp = id.symbol_id.get()?;
        let only = stable(temp, self.scoping)
            && self.scoping.get_resolved_reference_ids(temp).len() == 2
            && self.removable(temp);
        let init = decl(self.statements, next)?.init.as_ref();
        (only && defaults(init, temp, self.scoping)).then_some(next)
    }

    fn picks(&self, chain: &[Pos], holder: SymbolId) -> Vec<Pick> {
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(read) = chain.get(at).copied() {
            let init = decl(self.statements, read).and_then(|found| found.init.as_ref());
            if !reads_member(init, holder, self.scoping) {
                break;
            }
            let bind = self
                .temp_of(read, chain.get(at + 1).copied())
                .unwrap_or(read);
            at += if bind == read { 1 } else { 2 };
            out.push(Pick { read, bind });
        }
        out
    }

    fn source(&self, found: &VariableDeclarator<'_>) -> Option<(SymbolId, bool)> {
        let symbol = last_leaf(&found.id)?.symbol_id.get()?;
        if !stable(symbol, self.scoping) {
            return None;
        }
        let alias = match (&found.id, found.init.as_ref()) {
            (BindingPattern::BindingIdentifier(_), Some(Expression::Identifier(id)))
                if self.scoping.get_resolved_reference_ids(symbol).is_empty()
                    && self.removable(symbol) =>
            {
                self.scoping
                    .get_reference(id.reference_id.get()?)
                    .symbol_id()
                    .filter(|aliased| stable(*aliased, self.scoping))
            }
            _ => None,
        };
        Some(alias.map_or((symbol, false), |aliased| (aliased, true)))
    }

    fn tail_of(&self, chain: &[Pos], source: SymbolId, picks: &[Pick]) -> Option<Tail> {
        if !self.unsafe_lane {
            return None;
        }
        let keys = picks
            .iter()
            .map(|pick| {
                let read = decl(self.statements, pick.read)?.init.as_ref()?;
                member_key(read, self.scoping)
            })
            .collect::<Option<Vec<_>>>()?;
        let used: usize = picks
            .iter()
            .map(|pick| if pick.defaulted() { 2 } else { 1 })
            .sum();
        tail(
            self.statements,
            self.scoping,
            chain.get(used..)?,
            source,
            &keys,
        )
    }

    fn plan_at(&self, chain: &[Pos], start: usize) -> Option<Plan> {
        let holder = *chain.get(start)?;
        let found = decl(self.statements, holder)?;
        let direct = matches!(found.id, BindingPattern::BindingIdentifier(_));
        if direct && found.init.is_none() {
            return None;
        }
        let (symbol, alias) = self.source(found)?;
        let after = chain.get(start + 1..)?;
        let picks = self.picks(after, symbol);
        if picks.is_empty() {
            return None;
        }
        let tail = self.tail_of(after, symbol, &picks);
        let reads = picks.len() + usize::from(tail.is_some());
        let whole = alias
            || (self.scoping.get_resolved_reference_ids(symbol).len() == reads
                && self.removable(symbol));
        (whole || direct).then_some(Plan {
            holder,
            symbol,
            whole,
            picks,
            tail,
        })
    }
}

fn first_plan(statements: &[Statement<'_>], scoping: &Scoping, unsafe_lane: bool) -> Option<Plan> {
    let matcher = Matcher {
        statements,
        scoping,
        unsafe_lane,
    };
    let plans: Vec<Plan> = chains(statements)
        .iter()
        .flat_map(|chain| (0..chain.len()).filter_map(|start| matcher.plan_at(chain, start)))
        .collect();
    let whole = plans.iter().position(|plan| plan.whole).unwrap_or(0);
    plans.into_iter().nth(whole)
}

fn property<'a>(
    statements: &mut [Statement<'a>],
    pick: Pick,
    cx: &Cx<'a, '_>,
) -> Option<BindingProperty<'a>> {
    let read = decl_mut(statements, pick.read)?;
    let member = read.init.take()?;
    let (key, computed) = match member {
        Expression::StaticMemberExpression(member) => {
            let name = member.unbox().property.name;
            (PropertyKey::new_static_identifier(SPAN, name, cx), false)
        }
        Expression::ComputedMemberExpression(member) => match member.unbox().expression {
            Expression::StringLiteral(literal)
                if literal.value.as_str().is_some_and(is_identifier_name) =>
            {
                let name = Ident::from_str_in(literal.value.as_str()?, cx);
                (PropertyKey::new_static_identifier(SPAN, name, cx), false)
            }
            key @ (Expression::StringLiteral(_) | Expression::NumericLiteral(_)) => {
                (PropertyKey::from(key), false)
            }
            key => (PropertyKey::from(key), true),
        },
        _ => return None,
    };
    let bind = decl_mut(statements, pick.bind)?;
    let dummy = BindingPattern::new_binding_identifier(SPAN, "", cx);
    let target = std::mem::replace(&mut bind.id, dummy);
    let value = if pick.defaulted() {
        let Some(Expression::ConditionalExpression(conditional)) = bind.init.as_mut() else {
            return None;
        };
        let fallback = cx.unnamed_value(conditional.consequent.take_in(cx));
        BindingPattern::new_assignment_pattern(SPAN, target, fallback, cx)
    } else {
        target
    };
    let shorthand = !computed
        && matches!((&key, &value), (PropertyKey::StaticIdentifier(name), BindingPattern::BindingIdentifier(id))
            if name.name == id.name);
    Some(BindingProperty::new(
        SPAN, key, value, shorthand, computed, cx,
    ))
}

fn consumed(plan: &Plan) -> Vec<Pos> {
    let mut out: Vec<Pos> = plan
        .picks
        .iter()
        .flat_map(|pick| [pick.read, pick.bind])
        .collect();
    if !plan.whole {
        out.retain(|pos| *pos != plan.picks[0].read);
    }
    if let Some(found) = &plan.tail {
        out.extend([found.copy, found.rest]);
    }
    out
}

fn apply<'a>(statements: &mut AVec<'a, Statement<'a>>, plan: &Plan, cx: &Cx<'a, '_>) -> Option<()> {
    let mut properties = AVec::new_in(cx);
    for pick in &plan.picks {
        properties.push(property(statements, *pick, cx)?);
    }
    let rest = match &plan.tail {
        Some(found) => {
            let target = decl_mut(statements, found.rest)?;
            let dummy = BindingPattern::new_binding_identifier(SPAN, "", cx);
            let argument = std::mem::replace(&mut target.id, dummy);
            Some(oxc_allocator::Box::new_in(
                BindingRestElement::new(SPAN, argument, cx),
                cx,
            ))
        }
        None => None,
    };
    let pattern = BindingPattern::new_object_pattern(SPAN, properties, rest, cx);
    if plan.whole {
        let holder = decl_mut(statements, plan.holder)?;
        *last_leaf_mut(&mut holder.id)? = pattern;
    } else {
        let name = Ident::from_str_in(cx.scoping().symbol_name(plan.symbol), cx);
        let first = decl_mut(statements, plan.picks.first()?.read)?;
        first.id = pattern;
        first.init = Some(Expression::new_identifier(SPAN, name, cx));
    }
    let gone = consumed(plan);
    for (at, statement) in statements.iter_mut().enumerate() {
        if let Statement::VariableDeclaration(declaration) = statement {
            let mut index = 0;
            declaration.declarations.retain(|_| {
                let keep = !gone.contains(&Pos { at, index });
                index += 1;
                keep
            });
        }
    }
    let lines = plan
        .tail
        .as_ref()
        .map_or(&[][..], |found| found.statements.as_slice());
    let mut at = 0;
    statements.retain(|statement| {
        let emptied = matches!(statement, Statement::VariableDeclaration(declaration) if declaration.declarations.is_empty());
        let keep = !emptied && !lines.contains(&at);
        at += 1;
        keep
    });
    Some(())
}

pub fn rewrite_list<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    unsafe_lane: bool,
    cx: &Cx<'a, '_>,
) -> usize {
    let mut changes = 0;
    while let Some(plan) = first_plan(statements, cx.scoping(), unsafe_lane) {
        if apply(statements, &plan, cx).is_none() {
            break;
        }
        changes += 1;
    }
    changes
}
