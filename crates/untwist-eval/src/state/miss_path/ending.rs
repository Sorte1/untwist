mod facts;

use oxc_ast::ast::{
    ArrowFunctionExpression, AssignmentOperator, AssignmentTarget, BinaryExpression,
    BindingIdentifier, BindingPattern, CallExpression, Expression, ForStatement, ForStatementInit,
    Function, IdentifierReference, MemberExpression, SimpleAssignmentTarget, Statement,
};
use oxc_span::Span;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator, UpdateOperator};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::visit_js::{walk_js, VisitJs};

use crate::stack;
use facts::Facts;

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
    facts: &'l Facts<'a>,
}

impl<'l, 'a> Judge<'l, 'a> {
    fn new(it: &'l ForStatement<'a>, facts: &'l Facts<'a>) -> Self {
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

#[derive(Default)]
struct Loops<'a> {
    within: Vec<Facts<'a>>,
    ending: FxHashSet<Span>,
}

impl<'a> Loops<'a> {
    fn judge(&mut self, it: &ForStatement<'a>) {
        let ends = self
            .within
            .last()
            .is_some_and(|facts| Judge::new(it, facts).ends());
        if ends {
            self.ending.insert(it.span);
        }
    }
}

impl<'a> VisitJs<'a> for Loops<'a> {
    untwist_core::hooks!(
        visit_statement,
        visit_expression,
        visit_assignment_target,
        visit_binding_pattern,
        visit_for_statement,
        visit_function,
        visit_arrow_function_expression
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
        self.judge(it);
        walk_js::walk_for_statement(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.within.push(Facts::of_function(it));
        walk_js::walk_function(self, it, flags);
        self.within.pop();
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.within.push(Facts::of_arrow(it));
        walk_js::walk_arrow_function_expression(self, it);
        self.within.pop();
    }
}

pub(super) fn ending_loops(function: &Function<'_>) -> FxHashSet<Span> {
    let mut loops = Loops::default();
    loops.visit_function(function, ScopeFlags::Function);
    loops.ending
}

#[cfg(test)]
mod tests {
    use oxc_allocator::Allocator;
    use oxc_ast::ast::{ForStatement, Statement};
    use oxc_span::{SourceType, Span};
    use oxc_syntax::scope::ScopeFlags;
    use untwist_core::parse::parse_with;
    use untwist_core::visit_js::{walk_js, VisitJs};

    use super::ending_loops;

    struct All(Vec<Span>);

    impl<'a> VisitJs<'a> for All {
        untwist_core::hooks!(visit_for_statement);

        fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
            self.0.push(it.span);
            walk_js::walk_for_statement(self, it);
        }
    }

    fn all_end(body: &str) -> bool {
        let source = format!("function f(s, k) {{ var i, j, c, n, r = '', t = []; {body} }}");
        let allocator = Allocator::default();
        let parsed = parse_with(&allocator, &source, SourceType::cjs());
        assert!(parsed.diagnostics.is_empty(), "{body}");
        let Some(Statement::FunctionDeclaration(function)) = parsed.program.body.first() else {
            panic!("{body}");
        };
        let mut all = All(Vec::new());
        all.visit_function(function, ScopeFlags::Function);
        let ending = ending_loops(function);
        !all.0.is_empty() && all.0.iter().all(|span| ending.contains(span))
    }

    #[test]
    fn the_loops_of_ordinary_decoders_end() {
        for body in [
            "for (i = 0x0; i < 0x100; i++) { t[i] = i; }",
            "for (i = 0; i < 0x1 * 0x200 + -0x100; ++i) { t[i] = k.charCodeAt(i % k['length']); }",
            "for (let q = 0; q < 9; q++) { let z = () => q; }",
            "for (var q = 0, m = 9; q < m; q++) { r += m; }",
            "var u = 'abc'; for (i = 0; i < u.length; i++) { r += u.charCodeAt(i); }",
            "var u = 'abc'; for (let q = 0, m = u.length; q < m; q++) { r += '%' + u.charCodeAt(q); }",
            "var u = String(s).replace(/=+$/, ''); for (let q = 0, c; c = u.charAt(q++); ) { r += c; }",
            "for (i = 0; i < 9; i++) { r += i; } for (i = 0; i < r.length; i++) {}",
            "var u; for (i = 0; i < 9; i++) {} var g = function () { var w = 'ab'; for (var e = 0; e < w.length; e++) {} };",
            "var u = r + s, v = u.slice(1); for (i = 0; i < v.length; i++) {}",
        ] {
            assert!(all_end(body), "{body}");
        }
    }

    #[test]
    fn a_text_that_is_not_proven_a_string_does_not_end_a_loop() {
        for body in [
            "for (i = 0; i < s.length; i++) { s.charAt(i); }",
            "for (i = 0; c = s.charAt(i++); ) {}",
            "var u = k; for (i = 0; c = u.charAt(i++); ) {}",
            "var u; u = 'a'; for (i = 0; c = u.charAt(i++); ) {}",
            "var u = 'a'; u = k; for (i = 0; c = u.charAt(i++); ) {}",
            "var u = 'a'; u++; for (i = 0; c = u.charAt(i++); ) {}",
            "var u = 'a'; u -= 1; for (i = 0; c = u.charAt(i++); ) {}",
            "var u = 'a'; [u] = k; for (i = 0; c = u.charAt(i++); ) {}",
            "var u = 'a'; var g = function () { u = k; }; for (i = 0; c = u.charAt(i++); ) {}",
            "var u = 'a'; var g = function () { var u = 'b'; }; for (i = 0; c = u.charAt(i++); ) {}",
            "var u = 'a'; u.charAt = g; for (i = 0; c = u.charAt(i++); ) {}",
            "var u = 'a'; var g = function () { u.length = 9; }; for (i = 0; i < u.length; i++) {}",
            "var u = ['a']; for (i = 0; c = u.charAt(i++); ) {}",
            "var u = function () {}; for (i = 0; c = u.charAt(i++); ) {}",
            "var u = new String('a'); for (i = 0; c = u.charAt(i++); ) {}",
            "var u = v, v = u; for (i = 0; c = u.charAt(i++); ) {}",
            "var u = k.slice(1); for (i = 0; c = u.charAt(i++); ) {}",
            "var u = k + s; for (i = 0; c = u.charAt(i++); ) {}",
            "for (i = 0; c = w.charAt(i++); ) {}",
            "w = 'a'; for (i = 0; c = w.charAt(i++); ) {}",
            "var u = 'a'; for (i = 0; i < u.length; i++) { u += 'b'; }",
            "var u = 'a'; for (i = 0; c = u.charAt(i++); ) { u += c; }",
        ] {
            assert!(!all_end(body), "{body}");
        }
    }

    #[test]
    fn a_second_write_to_the_counter_or_the_limit_does_not_end_a_loop() {
        for body in [
            "for (var q = 0, w = (q = -1 / 0); q < 9; q++) {}",
            "for (var q = 0, w = [q = -1 / 0]; q < 9; q++) {}",
            "for (let q = 0, w = (q = -1 / 0); q < 9; q++) {}",
            "for (i = 0, j = (i = -1 / 0); i < 9; i++) {}",
            "for (var q = 0, m = 9, w = (m = 1 / 0); q < m; q++) {}",
            "for (i = 0; i < 9; i++) { g(); } function g() { { let i; } i = 0; }",
            "for (i = 0; i < 9; i++) { g(); } function g() { { const i = 5; } i = 0; }",
            "for (i = 0; i < 9; i++) { g(); } function g() { try { g(); } catch (i) {} i = 0; }",
            "for (i = 0; i < 9; i++) { g(); } function g() { for (let i = 0; i < 1; i++) {} i = 0; }",
            "for (i = 0; i < 9; i++) { g(); } function g() { var i = 0; }",
            "for (i = 0; i < 9; i++) { new K(); } class K { x = (i = 0); }",
            "for (i = 0, n = 9; i < n; i++) { g(); } function g() { { let n; } n++; }",
            "var g = function () { for (i = 0; i < 9; i++) { h(); } }; function h() { i = 0; }",
            "for (s = 0; s < 9; s++) {}",
            "for (i = 0, n = 9; i < n; i++) { n++; }",
            "var u = 'a'; for (i = 0, n = u.length; i < n; i++) { n++; }",
            "var u = 'a'; for (i = 0; c = u.charAt(i++); ) { i = 0; }",
            "var u = 'a'; for (i = 0; c = u.charAt(i++); ) { g(); } function g() { i = 0; }",
            "var u = 'a'; for (i = 0; c = u.charAt(i); ) {}",
            "var u = 'a'; for (i = 0; c = u.indexOf(i++); ) {}",
        ] {
            assert!(!all_end(body), "{body}");
        }
    }

    #[test]
    fn a_loop_whose_end_is_not_evident_is_not_said_to_end() {
        for body in [
            "for (;;) {}",
            "for (i = 0; ; i++) {}",
            "for (i = 0; i < 1e300; i++) {}",
            "for (i = 0; i < 4e9 * 4e9; i++) {}",
            "for (i = 0; i < 9; ) { i++; }",
            "for (i = 0; i < 9; i++) { i = 0; }",
            "for (i = 0; i < 9; i++) { var i = 0; }",
            "for (i = 0; i < 9; i--) {}",
            "for (i = k; i < 9; i++) {}",
            "for (i = -1 / 0; i < 9; i++) {}",
            "for (; i < 9; i++) {}",
            "for (i = 0; i < k; i++) {}",
            "for (i = 0; i < 9; i++) { g(); } function g() { i = 0; }",
            "for (i = 0; i < 9; i++) { g(); } var g = () => { i = 0; };",
            "for (i = 0; i < s.length; i++) { s += s.charAt(i); }",
            "for (i = 0; i < t.length; i++) { t.push(1); }",
            "for (i = 0; i < t.length; i++) { t.charAt(0); t.push(1); }",
            "for (i = 0; i < t.length; i++) { t.charAt(0); t[t.length] = 1; }",
            "for (i = 0, n = s.length; i < n; i++) { s.charAt(i); n++; }",
            "for (i = 0, n = 9; i < n; i++) { g(); } function g() { n++; }",
            "for (i = 0; c = s.charAt(i++); ) { i = 0; }",
            "for (i = 0; c = s.charAt(i++); ) { s += c; }",
            "for (i = 0; c = s.charAt(i++); ) { g(); } function g() { i = 0; }",
            "for (i = 0; c = s.charAt(i); ) {}",
            "for (i = 0; c = s.indexOf(i++); ) {}",
            "for (i = 0; i < 9; i++) { for (;;) {} }",
        ] {
            assert!(!all_end(body), "{body}");
        }
    }
}
