use std::cell::OnceCell;

use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_str::Ident;
use oxc_syntax::identifier::is_identifier_name;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;

use super::chain::resolves_to;
use super::object_rest::{member_key, tail, Tail};

const SEGMENT_BUDGET: usize = 1 << 21;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

#[derive(Default)]
pub struct Spent {
    decls: FxHashSet<Pos>,
    lines: FxHashSet<usize>,
}

impl Spent {
    pub fn live(&self, pos: Pos) -> bool {
        !self.decls.contains(&pos)
    }

    pub fn line_live(&self, statements: &[Statement<'_>], at: usize) -> bool {
        if self.lines.contains(&at) {
            return false;
        }
        match statements.get(at) {
            Some(Statement::VariableDeclaration(declaration)) => {
                (0..declaration.declarations.len()).any(|index| self.live(Pos { at, index }))
            }
            Some(_) => true,
            None => false,
        }
    }

    pub fn first_live(&self, statements: &[Statement<'_>], at: usize) -> Option<Pos> {
        let Some(Statement::VariableDeclaration(declaration)) = statements.get(at) else {
            return None;
        };
        (0..declaration.declarations.len())
            .map(|index| Pos { at, index })
            .find(|pos| self.live(*pos))
    }

    pub fn last_live(&self, statements: &[Statement<'_>], pos: Pos) -> bool {
        let Some(Statement::VariableDeclaration(declaration)) = statements.get(pos.at) else {
            return false;
        };
        (pos.index + 1..declaration.declarations.len())
            .all(|index| !self.live(Pos { at: pos.at, index }))
    }
}

#[derive(Clone, Copy)]
struct Segment {
    from: Pos,
    to: Option<Pos>,
}

fn is_var(statement: &Statement<'_>) -> bool {
    matches!(statement, Statement::VariableDeclaration(declaration)
        if declaration.kind == VariableDeclarationKind::Var)
}

fn is_delete_line(statement: &Statement<'_>) -> bool {
    matches!(statement, Statement::ExpressionStatement(it)
        if matches!(it.expression.without_parentheses(), Expression::UnaryExpression(unary)
            if unary.operator == UnaryOperator::Delete))
}

fn joins(init: Option<&Expression<'_>>) -> bool {
    matches!(
        init.map(Expression::without_parentheses),
        Some(
            Expression::StaticMemberExpression(_)
                | Expression::ComputedMemberExpression(_)
                | Expression::ConditionalExpression(_)
                | Expression::ObjectExpression(_)
                | Expression::SequenceExpression(_)
        )
    )
}

fn cuts(statements: &[Statement<'_>]) -> Vec<Pos> {
    let mut out = Vec::new();
    let mut after_delete = false;
    let mut in_chain = false;
    for (at, statement) in statements.iter().enumerate() {
        let Statement::VariableDeclaration(declaration) = statement else {
            after_delete = is_delete_line(statement);
            in_chain = false;
            continue;
        };
        if !is_var(statement) {
            after_delete = false;
            in_chain = false;
            continue;
        }
        for (index, found) in declaration.declarations.iter().enumerate() {
            let cut = !after_delete && (!in_chain || !joins(found.init.as_ref()));
            if cut {
                out.push(Pos { at, index });
            }
            in_chain = true;
        }
    }
    out
}

fn segments(statements: &[Statement<'_>]) -> Vec<Segment> {
    let starts = cuts(statements);
    starts
        .iter()
        .enumerate()
        .map(|(at, from)| Segment {
            from: *from,
            to: starts.get(at + 1).copied(),
        })
        .collect()
}

fn chains(statements: &[Statement<'_>], spent: &Spent, segment: Segment) -> Vec<Vec<Pos>> {
    let Segment { from, to } = segment;
    let last = to
        .map_or(statements.len(), |to| to.at + 1)
        .min(statements.len());
    let mut out = Vec::new();
    let mut current = Vec::new();
    for (at, statement) in statements.iter().enumerate().take(last).skip(from.at) {
        if spent.lines.contains(&at) {
            continue;
        }
        let Statement::VariableDeclaration(declaration) = statement else {
            out.push(std::mem::take(&mut current));
            continue;
        };
        if declaration.kind != VariableDeclarationKind::Var {
            out.push(std::mem::take(&mut current));
            continue;
        }
        let first = if at == from.at { from.index } else { 0 };
        let end = match to {
            Some(to) if to.at == at => to.index,
            _ => declaration.declarations.len(),
        };
        current.extend(
            (first..end)
                .map(|index| Pos { at, index })
                .filter(|pos| spent.live(*pos)),
        );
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

fn last_leaf<'k>(
    pattern: &'k BindingPattern<'_>,
    through_arrays: bool,
) -> Option<&'k BindingIdentifier<'k>> {
    match pattern {
        BindingPattern::BindingIdentifier(id) => Some(id),
        BindingPattern::ArrayPattern(array) if through_arrays && array.rest.is_none() => {
            last_leaf(array.elements.last()?.as_ref()?, through_arrays)
        }
        BindingPattern::ObjectPattern(object) if object.rest.is_none() => {
            last_leaf(&object.properties.last()?.value, through_arrays)
        }
        BindingPattern::AssignmentPattern(assignment) => {
            last_leaf(&assignment.left, through_arrays)
        }
        _ => None,
    }
}

fn names_leaf(pattern: &BindingPattern<'_>, through_arrays: bool) -> bool {
    match pattern {
        BindingPattern::ArrayPattern(array) if through_arrays && array.rest.is_none() => array
            .elements
            .last()
            .and_then(Option::as_ref)
            .is_some_and(|last| names_leaf(last, through_arrays)),
        BindingPattern::ObjectPattern(object) if object.rest.is_none() => object
            .properties
            .last()
            .is_some_and(|last| names_leaf(&last.value, through_arrays)),
        BindingPattern::AssignmentPattern(assignment) => {
            let named = matches!(assignment.left, BindingPattern::BindingIdentifier(_))
                && assignment.right.is_anonymous_function_definition();
            named || names_leaf(&assignment.left, through_arrays)
        }
        _ => false,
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

fn lexical_of(statements: &[Statement<'_>]) -> Lexical {
    let mut out = Lexical::default();
    for (at, statement) in statements.iter().enumerate() {
        match statement {
            Statement::VariableDeclaration(declaration) if declaration.kind.is_lexical() => {
                let symbols = declaration
                    .declarations
                    .iter()
                    .flat_map(|declarator| declarator.id.get_binding_identifiers())
                    .filter_map(|id| id.symbol_id.get());
                out.extend(symbols.map(|symbol| (symbol, at)));
            }
            Statement::ClassDeclaration(class) => {
                out.extend(
                    class
                        .id
                        .as_ref()
                        .and_then(|id| id.symbol_id.get())
                        .map(|symbol| (symbol, at)),
                );
            }
            _ => {}
        }
    }
    out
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

type Lexical = FxHashMap<SymbolId, usize>;

struct Matcher<'k, 'a, 's> {
    statements: &'k [Statement<'a>],
    scoping: &'s Scoping,
    spent: &'s Spent,
    lexical: &'s OnceCell<Lexical>,
    unsafe_lane: bool,
    names_observed: bool,
}

impl Matcher<'_, '_, '_> {
    fn initialised(&self, symbol: SymbolId, at: usize) -> bool {
        let flags = self.scoping.symbol_flags(symbol);
        flags.is_function_scoped_declaration()
            || flags.is_function()
            || self
                .lexical
                .get_or_init(|| lexical_of(self.statements))
                .get(&symbol)
                .is_some_and(|declared| *declared < at)
    }

    fn declared_key(&self, expression: &Expression<'_>, at: usize) -> bool {
        match expression {
            Expression::StringLiteral(_) | Expression::NumericLiteral(_) => true,
            Expression::Identifier(id) => id
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| self.initialised(symbol, at)),
            _ => false,
        }
    }

    fn reads_member(&self, read: Pos, holder: SymbolId) -> bool {
        let init = decl(self.statements, read).and_then(|found| found.init.as_ref());
        match init {
            Some(Expression::StaticMemberExpression(member)) => {
                !member.optional && is_symbol(&member.object, holder, self.scoping)
            }
            Some(Expression::ComputedMemberExpression(member)) => {
                !member.optional
                    && is_symbol(&member.object, holder, self.scoping)
                    && self.declared_key(&member.expression, read.at)
            }
            _ => false,
        }
    }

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
            if !self.reads_member(read, holder) {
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
        let symbol = last_leaf(&found.id, self.unsafe_lane)?.symbol_id.get()?;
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

    fn names_holder(&self, found: &VariableDeclarator<'_>) -> bool {
        if !self.names_observed {
            return false;
        }
        match &found.id {
            BindingPattern::BindingIdentifier(_) => found
                .init
                .as_ref()
                .is_some_and(Expression::is_anonymous_function_definition),
            pattern => names_leaf(pattern, self.unsafe_lane),
        }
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
            self.spent,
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
        let whole = (alias
            || (self.scoping.get_resolved_reference_ids(symbol).len() == reads
                && self.removable(symbol)))
            && !self.names_holder(found);
        (whole || direct).then_some(Plan {
            holder,
            symbol,
            whole,
            picks,
            tail,
        })
    }
}

fn first_plan(chains: &[Vec<Pos>], matcher: &Matcher<'_, '_, '_>) -> Option<Plan> {
    let plans: Vec<Plan> = chains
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

fn apply<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    plan: &Plan,
    spent: &mut Spent,
    cx: &Cx<'a, '_>,
) -> Option<()> {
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
    spent.decls.extend(consumed(plan));
    if let Some(found) = &plan.tail {
        spent.lines.extend(found.statements.iter().copied());
    }
    Some(())
}

fn compact(statements: &mut AVec<'_, Statement<'_>>, spent: &Spent) {
    for (at, statement) in statements.iter_mut().enumerate() {
        if let Statement::VariableDeclaration(declaration) = statement {
            let mut index = 0;
            declaration.declarations.retain(|_| {
                let keep = spent.live(Pos { at, index });
                index += 1;
                keep
            });
        }
    }
    let mut at = 0;
    statements.retain(|statement| {
        let emptied = matches!(statement, Statement::VariableDeclaration(declaration) if declaration.declarations.is_empty());
        let keep = !emptied && !spent.lines.contains(&at);
        at += 1;
        keep
    });
}

struct Settled {
    changes: usize,
    failed: bool,
}

fn settle<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    segment: Segment,
    spent: &mut Spent,
    lexical: &OnceCell<Lexical>,
    unsafe_lane: bool,
    cx: &Cx<'a, '_>,
) -> Settled {
    let mut changes = 0;
    let mut work = 0;
    loop {
        let found = chains(statements, spent, segment);
        let size: usize = found.iter().map(Vec::len).sum();
        work += size;
        if changes > 0 && work > SEGMENT_BUDGET {
            return Settled {
                changes,
                failed: false,
            };
        }
        let matcher = Matcher {
            statements,
            scoping: cx.scoping(),
            spent,
            lexical,
            unsafe_lane,
            names_observed: cx.names_observed(),
        };
        let Some(plan) = first_plan(&found, &matcher) else {
            return Settled {
                changes,
                failed: false,
            };
        };
        if apply(statements, &plan, spent, cx).is_none() {
            return Settled {
                changes,
                failed: true,
            };
        }
        changes += 1;
    }
}

pub fn rewrite_list<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    unsafe_lane: bool,
    cx: &Cx<'a, '_>,
) -> usize {
    let mut spent = Spent::default();
    let lexical = OnceCell::new();
    let mut changes = 0;
    for segment in segments(statements) {
        let settled = settle(statements, segment, &mut spent, &lexical, unsafe_lane, cx);
        changes += settled.changes;
        if settled.failed {
            break;
        }
    }
    if changes > 0 {
        compact(statements, &spent);
    }
    changes
}
