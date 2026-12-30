mod answers;
mod entries;
mod frames;
mod texts;
mod values;

use oxc_ast::ast::{
    ArrowFunctionExpression, AssignmentOperator, AssignmentTarget, BinaryExpression,
    BindingIdentifier, BindingPattern, CallExpression, Class, Expression, ForStatement,
    ForStatementInit, Function, IdentifierReference, MemberExpression, SimpleAssignmentTarget,
    Statement,
};
use oxc_span::Span;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator, UpdateOperator};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::visit_js::{walk_js, VisitJs};

use crate::stack;
pub(super) use entries::is_plain;
use frames::{frames, DEEPEST_NEST};
use texts::{Names, Texts};

const LARGEST_CONSTANT: f64 = 4_294_967_296.0;
const LENGTH: &str = "length";
const CHAR_AT: &str = "charAt";

fn named<'e, 'a>(expr: &'e Expression<'a>) -> Option<&'e IdentifierReference<'a>> {
    match expr.without_parentheses() {
        Expression::Identifier(id) => Some(id),
        _ => None,
    }
}

fn key_read<'e, 'a>(
    member: &'e MemberExpression<'a>,
) -> Option<(&'e IdentifierReference<'a>, String)> {
    let key = member.static_property_name()?.as_str()?.to_string();
    Some((named(member.object())?, key))
}

fn method_read<'e, 'a>(
    call: &'e CallExpression<'a>,
) -> Option<(&'e IdentifierReference<'a>, String)> {
    key_read(call.callee.without_parentheses().as_member_expression()?)
}

fn written_name<'a>(target: &SimpleAssignmentTarget<'a>) -> Option<&'a str> {
    match target {
        SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => Some(id.name.as_str()),
        other => {
            let member = other.as_member_expression()?;
            Some(named(member.object())?.name.as_str())
        }
    }
}

#[derive(Default)]
struct Writes<'a>(FxHashMap<&'a str, usize>);

impl<'a> Writes<'a> {
    fn of(visit: impl FnOnce(&mut Self)) -> Self {
        let mut writes = Self::default();
        visit(&mut writes);
        writes
    }

    fn add(&mut self, name: &'a str) {
        *self.0.entry(name).or_default() += 1;
    }

    fn times(&self, name: &str) -> usize {
        self.0.get(name).copied().unwrap_or(0)
    }
}

impl<'a> VisitJs<'a> for Writes<'a> {
    untwist_core::hooks!(
        visit_statement,
        visit_expression,
        visit_assignment_target,
        visit_binding_pattern,
        visit_binding_identifier,
        visit_simple_assignment_target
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

    fn visit_binding_pattern(&mut self, it: &BindingPattern<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_binding_pattern(self, it));
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.add(it.name.as_str());
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let Some(name) = written_name(it) {
            self.add(name);
        }
        walk_js::walk_simple_assignment_target(self, it);
    }
}

fn constant(expr: &Expression<'_>) -> Option<f64> {
    stack::maybe_grow(|| constant_here(expr))
}

fn constant_here(expr: &Expression<'_>) -> Option<f64> {
    match expr.without_parentheses() {
        Expression::NumericLiteral(number) => Some(number.value),
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::UnaryNegation => {
            Some(-constant(&unary.argument)?)
        }
        Expression::BinaryExpression(both) => {
            let (left, right) = (constant(&both.left)?, constant(&both.right)?);
            match both.operator {
                BinaryOperator::Addition => Some(left + right),
                BinaryOperator::Subtraction => Some(left - right),
                BinaryOperator::Multiplication => Some(left * right),
                _ => None,
            }
        }
        _ => None,
    }
}

fn is_constant(expr: &Expression<'_>) -> bool {
    constant(expr).is_some_and(|value| value.abs() <= LARGEST_CONSTANT)
}

fn length_owner<'a>(expr: &Expression<'a>) -> Option<&'a str> {
    let (id, key) = key_read(expr.without_parentheses().as_member_expression()?)?;
    (key == LENGTH).then_some(id.name.as_str())
}

fn assigned<'e, 'a>(expr: &'e Expression<'a>, name: &str) -> Vec<&'e Expression<'a>> {
    match expr.without_parentheses() {
        Expression::SequenceExpression(all) => all
            .expressions
            .iter()
            .flat_map(|one| assigned(one, name))
            .collect(),
        Expression::AssignmentExpression(it) if it.operator == AssignmentOperator::Assign => {
            match &it.left {
                AssignmentTarget::AssignmentTargetIdentifier(id) if id.name == name => {
                    vec![&it.right]
                }
                _ => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

fn start<'e, 'a>(it: &'e ForStatement<'a>, name: &str) -> Option<&'e Expression<'a>> {
    let found = match it.init.as_ref()? {
        ForStatementInit::VariableDeclaration(declaration) => declaration
            .declarations
            .iter()
            .filter(
                |one| matches!(&one.id, BindingPattern::BindingIdentifier(id) if id.name == name),
            )
            .filter_map(|one| one.init.as_ref())
            .collect(),
        init => assigned(init.as_expression()?, name),
    };
    match found.as_slice() {
        [only] => Some(only),
        _ => None,
    }
}

fn counted_up<'a>(expr: &Expression<'a>) -> Option<&'a str> {
    match expr.without_parentheses() {
        Expression::UpdateExpression(step) if step.operator == UpdateOperator::Increment => {
            match &step.argument {
                SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => Some(id.name.as_str()),
                _ => None,
            }
        }
        _ => None,
    }
}

fn declares(it: &ForStatement<'_>, name: &str) -> bool {
    match &it.init {
        Some(ForStatementInit::VariableDeclaration(declaration)) => declaration
            .declarations
            .iter()
            .any(|one| matches!(&one.id, BindingPattern::BindingIdentifier(id) if id.name == name)),
        _ => false,
    }
}

struct Judge<'l, 'a> {
    it: &'l ForStatement<'a>,
    begun: Writes<'a>,
    turned: Writes<'a>,
    facts: Names<'l, 'a>,
}

impl<'l, 'a> Judge<'l, 'a> {
    fn new(it: &'l ForStatement<'a>, facts: Names<'l, 'a>) -> Self {
        Self {
            it,
            begun: Writes::of(|writes| {
                if let Some(init) = &it.init {
                    writes.visit_for_statement_init(init);
                }
            }),
            turned: Writes::of(|writes| {
                if let Some(test) = &it.test {
                    writes.visit_expression(test);
                }
                if let Some(update) = &it.update {
                    writes.visit_expression(update);
                }
                writes.visit_statement(&it.body);
            }),
            facts,
        }
    }

    fn starts_once(&self, name: &str, fits: impl FnOnce(&Expression<'a>) -> bool) -> bool {
        self.begun.times(name) == 1
            && (declares(self.it, name) || self.facts.owns(name))
            && !self.facts.is_written_inside(name)
            && start(self.it, name).is_some_and(fits)
    }

    fn is_counter(&self, name: &str) -> bool {
        self.turned.times(name) == 1 && self.starts_once(name, is_constant)
    }

    fn is_text(&self, name: &str) -> bool {
        self.turned.times(name) == 0 && self.facts.is_text(name)
    }

    fn is_limit(&self, limit: &Expression<'a>) -> bool {
        let fixed = |expr: &Expression<'a>| {
            is_constant(expr) || length_owner(expr).is_some_and(|text| self.is_text(text))
        };
        fixed(limit)
            || named(limit).is_some_and(|id| {
                let name = id.name.as_str();
                self.turned.times(name) == 0 && self.starts_once(name, fixed)
            })
    }

    fn counts_to_a_limit(&self, test: &BinaryExpression<'a>) -> bool {
        let step = self.it.update.as_ref().and_then(counted_up);
        let below = matches!(
            test.operator,
            BinaryOperator::LessThan | BinaryOperator::LessEqualThan
        );
        below
            && named(&test.left).is_some_and(|id| {
                step == Some(id.name.as_str()) && self.is_counter(id.name.as_str())
            })
            && self.is_limit(&test.right)
    }

    fn reads_a_text_to_its_end(&self, read: &Expression<'a>) -> bool {
        let Expression::CallExpression(call) = read.without_parentheses() else {
            return false;
        };
        let Some((text, key)) = method_read(call) else {
            return false;
        };
        let [argument] = call.arguments.as_slice() else {
            return false;
        };
        key == CHAR_AT
            && self.is_text(text.name.as_str())
            && argument
                .as_expression()
                .and_then(counted_up)
                .is_some_and(|name| self.is_counter(name))
    }

    fn ends(&self) -> bool {
        match self.it.test.as_ref().map(Expression::without_parentheses) {
            Some(Expression::BinaryExpression(test)) => self.counts_to_a_limit(test),
            Some(Expression::AssignmentExpression(test)) => {
                test.operator == AssignmentOperator::Assign
                    && matches!(test.left, AssignmentTarget::AssignmentTargetIdentifier(_))
                    && self.reads_a_text_to_its_end(&test.right)
            }
            _ => false,
        }
    }
}

struct Loops<'s, 'a> {
    texts: &'s Texts<'a>,
    within: Vec<Option<usize>>,
    around: usize,
    ending: FxHashSet<Span>,
}

impl<'a> VisitJs<'a> for Loops<'_, 'a> {
    untwist_core::hooks!(
        visit_statement,
        visit_expression,
        visit_assignment_target,
        visit_binding_pattern,
        visit_for_statement,
        visit_function,
        visit_arrow_function_expression,
        visit_class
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

    fn visit_binding_pattern(&mut self, it: &BindingPattern<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_binding_pattern(self, it));
    }

    fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
        if self.around >= DEEPEST_NEST {
            return;
        }
        if let Some(Some(frame)) = self.within.last() {
            if Judge::new(it, self.texts.scope(*frame)).ends() {
                self.ending.insert(it.span);
            }
        }
        self.around += 1;
        walk_js::walk_for_statement(self, it);
        self.around -= 1;
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.within.push(self.texts.frame_at(it.span));
        walk_js::walk_function(self, it, flags);
        self.within.pop();
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.within.push(self.texts.frame_at(it.span));
        walk_js::walk_arrow_function_expression(self, it);
        self.within.pop();
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.within.push(None);
        walk_js::walk_class(self, it);
        self.within.pop();
    }
}

pub(super) struct Unit<'s> {
    pub(super) decoder: &'s str,
    pub(super) array: &'s str,
    pub(super) is_plain: bool,
}

pub(super) fn ending_loops(function: &Function<'_>, unit: &Unit<'_>) -> FxHashSet<Span> {
    let frames = frames(function, unit.decoder, unit.array);
    if frames.is_too_deep {
        return FxHashSet::default();
    }
    let texts = Texts::new(frames, unit.is_plain);
    let mut loops = Loops {
        texts: &texts,
        within: Vec::new(),
        around: 0,
        ending: FxHashSet::default(),
    };
    loops.visit_function(function, ScopeFlags::Function);
    loops.ending
}

#[cfg(test)]
mod tests;
