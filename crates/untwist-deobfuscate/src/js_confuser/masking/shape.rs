use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;

use untwist_eval::fold::Const;

use super::super::ast::Ctx;
use super::super::refs::literal_value;
use super::super::slots::{SlotKeys, NAMED};

const MAX_SLOT: f64 = 255.0;

pub(super) struct Masked {
    pub(super) span: Span,
    pub(super) length_statement: Option<Span>,
    pub(super) params: u32,
    pub(super) slots: Vec<(Span, u32)>,
    pub(super) locals: Vec<u32>,
    pub(super) name: Option<SymbolId>,
    pub(super) length_unread: bool,
    pub(super) reads_this: bool,
    pub(super) reads_new_target: bool,
    pub(super) called_slots: Vec<u32>,
}

struct Uses<'c, 's> {
    cx: &'c Ctx<'s>,
    literals: Option<(SymbolId, &'c [Const])>,
    keys: SlotKeys,
    rest: SymbolId,
    slots: Vec<(Span, u32, bool)>,
    lengths: Vec<Span>,
    declared_depth: usize,
    function_depth: usize,
    reads_this: bool,
    reads_new_target: bool,
    called: Vec<Span>,
    bad: bool,
    probe: bool,
}

type Lens<'c, 's> = (&'c Ctx<'s>, Option<(SymbolId, &'c [Const])>);

pub(super) fn resolved(expr: &Expression<'_>, (cx, literals): Lens<'_, '_>) -> Option<Const> {
    if let Some(value) = literal_value(expr) {
        return Some(value);
    }
    match expr.without_parentheses() {
        Expression::UnaryExpression(u)
            if u.operator == oxc_syntax::operator::UnaryOperator::UnaryNegation =>
        {
            match resolved(&u.argument, (cx, literals))? {
                Const::Num(n) => Some(Const::Num(-n)),
                _ => None,
            }
        }
        Expression::ComputedMemberExpression(m) if !m.optional => {
            let (array, values) = literals?;
            if !cx.is(&m.object, array) {
                return None;
            }
            match literal_value(&m.expression)? {
                Const::Num(n) if n.fract() == 0.0 && n >= 0.0 => values.get(n as usize).cloned(),
                _ => None,
            }
        }
        _ => None,
    }
}

fn may_resolve(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::UnaryExpression(u)
            if u.operator == oxc_syntax::operator::UnaryOperator::UnaryNegation =>
        {
            may_resolve(&u.argument)
        }
        Expression::ComputedMemberExpression(m) if !m.optional => {
            matches!(m.object.without_parentheses(), Expression::Identifier(_))
                && matches!(literal_value(&m.expression), Some(Const::Num(n)) if n.fract() == 0.0 && n >= 0.0)
        }
        _ => false,
    }
}

fn count(expr: &Expression<'_>, lens: Lens<'_, '_>) -> Option<u32> {
    match resolved(expr, lens)? {
        Const::Num(n) if n.fract() == 0.0 && (0.0..=MAX_SLOT).contains(&n) => Some(n as u32),
        _ => None,
    }
}

fn length_key(value: &Option<Const>) -> bool {
    matches!(value, Some(Const::Str(s)) if s == "length")
}

impl Uses<'_, '_> {
    fn slot_member(&self, expr: &Expression<'_>) -> bool {
        let expr = expr.without_parentheses();
        expr.as_member_expression()
            .is_some_and(|m| self.cx.is(m.object(), self.rest))
    }

    fn refuse_slot(&mut self, expr: &Expression<'_>) {
        if self.slot_member(expr) {
            self.bad = true;
        }
    }

    fn call_slot(&mut self, expr: &Expression<'_>) {
        if self.slot_member(expr) {
            self.called.push(expr.without_parentheses().span());
        }
    }

    fn member(&mut self, span: Span, value: Option<Const>, optional: bool) {
        if optional {
            self.bad = true;
            return;
        }
        if length_key(&value) {
            self.lengths.push(span);
            return;
        }
        match value.as_ref().and_then(|v| self.keys.key(v)) {
            Some(key) => self.slots.push((span, key, self.declared_depth > 0)),
            None => self.bad = true,
        }
    }
}

impl<'a> VisitJs<'a> for Uses<'_, '_> {
    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        if !self.cx.is(&it.object, self.rest) {
            walk_js::walk_computed_member_expression(self, it);
            return;
        }
        let value = resolved(&it.expression, (self.cx, self.literals));
        if value.is_none() && self.probe && !it.optional && may_resolve(&it.expression) {
            self.slots.push((it.span, 0, self.declared_depth > 0));
            return;
        }
        self.member(it.span, value, it.optional);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if !self.cx.is(&it.object, self.rest) {
            walk_js::walk_static_member_expression(self, it);
            return;
        }
        self.member(
            it.span,
            Some(Const::Str(it.property.name.to_string())),
            it.optional,
        );
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let symbol = it
            .reference_id
            .get()
            .and_then(|r| self.cx.scoping.get_reference(r).symbol_id());
        if symbol == Some(self.rest) || (symbol.is_none() && it.name == "arguments") {
            self.bad = true;
        }
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let declared = it.is_declaration();
        self.declared_depth += usize::from(declared);
        self.function_depth += 1;
        walk_js::walk_function(self, it, flags);
        self.function_depth -= 1;
        self.declared_depth -= usize::from(declared);
    }

    fn visit_this_expression(&mut self, _: &ThisExpression) {
        self.reads_this |= self.function_depth == 0;
    }

    fn visit_new_target(&mut self, _: &NewTarget) {
        self.reads_new_target |= self.function_depth == 0;
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == oxc_syntax::operator::UnaryOperator::Delete {
            self.refuse_slot(&it.argument);
        }
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.call_slot(&it.callee);
        walk_js::walk_call_expression(self, it);
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        self.call_slot(&it.tag);
        walk_js::walk_tagged_template_expression(self, it);
    }
}

fn rest_symbol(params: &FormalParameters<'_>) -> Option<SymbolId> {
    let rest = params.rest.as_ref().filter(|_| params.items.is_empty())?;
    match &rest.rest.argument {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        _ => None,
    }
}

fn length_statement(
    body: &FunctionBody<'_>,
    lengths: &[Span],
    lens: Lens<'_, '_>,
) -> Option<(Span, u32)> {
    let Some(Statement::ExpressionStatement(first)) = body.statements.first() else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = first.expression.without_parentheses() else {
        return None;
    };
    let target = assign.left.as_member_expression()?.span();
    let count = count(&assign.right, lens)?;
    (assign.operator == AssignmentOperator::Assign && lengths == [target])
        .then_some((first.span, count))
}

fn local_without_length(body: &FunctionBody<'_>, slots: &[(Span, u32, bool)], index: u32) -> bool {
    let mine: Vec<&(Span, u32, bool)> = slots.iter().filter(|s| s.1 == index).collect();
    let Some(first) = mine.iter().min_by_key(|s| s.0.start) else {
        return false;
    };
    if mine.iter().any(|s| s.2) {
        return false;
    }
    body.statements.iter().any(|statement| {
        let Statement::ExpressionStatement(written) = statement else {
            return false;
        };
        let Expression::AssignmentExpression(assign) = &written.expression else {
            return false;
        };
        let target = assign.left.as_member_expression().map(GetSpan::span);
        assign.operator == AssignmentOperator::Assign
            && target == Some(first.0)
            && !mine.iter().any(|s| {
                s.0 != first.0 && written.span.start <= s.0.start && s.0.end <= written.span.end
            })
    })
}

fn uses_of<'c, 's>(
    (cx, literals): Lens<'c, 's>,
    (params, body): (&FormalParameters<'_>, &FunctionBody<'_>),
    probe: bool,
) -> Option<Uses<'c, 's>> {
    let rest = rest_symbol(params)?;
    if !body.directives.is_empty() {
        return None;
    }
    let mut uses = Uses {
        cx,
        literals,
        keys: SlotKeys::default(),
        rest,
        slots: Vec::new(),
        lengths: Vec::new(),
        declared_depth: 0,
        function_depth: 0,
        reads_this: false,
        reads_new_target: false,
        called: Vec::new(),
        bad: false,
        probe,
    };
    uses.visit_function_body(body);
    let references = cx.scoping.get_resolved_reference_ids(rest).len();
    let fits =
        !uses.bad && !uses.slots.is_empty() && references == uses.slots.len() + uses.lengths.len();
    fits.then_some(uses)
}

pub(super) fn may_be_masked(
    cx: &Ctx<'_>,
    function: (&FormalParameters<'_>, &FunctionBody<'_>),
) -> bool {
    uses_of((cx, None), function, true).is_some()
}

pub(super) fn masked(
    (cx, literals): Lens<'_, '_>,
    (params, body): (&FormalParameters<'_>, &FunctionBody<'_>),
    span: Span,
) -> Option<Masked> {
    let uses = uses_of((cx, literals), (params, body), false)?;
    let mut indices: Vec<u32> = uses.slots.iter().map(|s| s.1).collect();
    indices.sort_unstable();
    indices.dedup();
    let (length_statement, params, locals) =
        match length_statement(body, &uses.lengths, (cx, literals)) {
            Some((statement, count)) => (
                Some(statement),
                count,
                indices.iter().copied().filter(|i| *i >= count).collect(),
            ),
            None if uses.lengths.is_empty() => {
                let locals: Vec<u32> = indices
                    .iter()
                    .copied()
                    .filter(|i| *i >= NAMED || local_without_length(body, &uses.slots, *i))
                    .collect();
                let params = indices
                    .iter()
                    .filter(|i| !locals.contains(i))
                    .max()
                    .map_or(0, |max| max + 1);
                let locals = locals.into_iter().filter(|i| *i >= params).collect();
                (None, params, locals)
            }
            None => return None,
        };
    let mut called_slots: Vec<u32> = uses
        .slots
        .iter()
        .filter(|s| uses.called.contains(&s.0))
        .map(|s| s.1)
        .collect();
    called_slots.sort_unstable();
    called_slots.dedup();
    Some(Masked {
        span,
        length_statement,
        params,
        slots: uses.slots.iter().map(|s| (s.0, s.1)).collect(),
        locals,
        name: None,
        length_unread: false,
        reads_this: uses.reads_this,
        reads_new_target: uses.reads_new_target,
        called_slots,
    })
}
