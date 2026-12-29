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

use super::own_names;
use crate::stack;

const LARGEST_CONSTANT: f64 = 4_294_967_296.0;
const LENGTH: &str = "length";
const CHAR_AT: &str = "charAt";
const TEXT_READS: [&str; 2] = [CHAR_AT, "charCodeAt"];

#[derive(Default)]
struct LoopUses<'a> {
    writes: FxHashMap<&'a str, usize>,
    uses: Vec<(&'a str, Span)>,
    quiet: FxHashSet<Span>,
    texts: FxHashSet<&'a str>,
}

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

impl<'a> LoopUses<'a> {
    fn of(it: &ForStatement<'a>) -> Self {
        let mut uses = Self::default();
        if let Some(test) = &it.test {
            uses.visit_expression(test);
        }
        if let Some(update) = &it.update {
            uses.visit_expression(update);
        }
        uses.visit_statement(&it.body);
        uses
    }

    fn write(&mut self, name: &'a str) {
        *self.writes.entry(name).or_default() += 1;
    }

    fn times_written(&self, name: &str) -> usize {
        self.writes.get(name).copied().unwrap_or(0)
    }

    fn is_steady_text(&self, name: &str) -> bool {
        self.times_written(name) == 0
            && self.texts.contains(name)
            && self
                .uses
                .iter()
                .all(|(used, span)| *used != name || self.quiet.contains(span))
    }
}

impl<'a> VisitJs<'a> for LoopUses<'a> {
    untwist_core::hooks!(
        visit_statement,
        visit_expression,
        visit_assignment_target,
        visit_binding_pattern,
        visit_binding_identifier,
        visit_simple_assignment_target,
        visit_identifier_reference,
        visit_member_expression,
        visit_call_expression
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
        self.write(it.name.as_str());
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        match it {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => self.write(id.name.as_str()),
            other => {
                if let Some(id) = other
                    .as_member_expression()
                    .and_then(|member| named(member.object()))
                {
                    self.write(id.name.as_str());
                }
            }
        }
        walk_js::walk_simple_assignment_target(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.uses.push((it.name.as_str(), it.span));
    }

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        if let Some((id, _)) = key_read(it).filter(|(_, key)| key == LENGTH) {
            self.quiet.insert(id.span);
        }
        walk_js::walk_member_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Some((id, _)) = method_read(it).filter(|(_, key)| TEXT_READS.contains(&key.as_str()))
        {
            self.quiet.insert(id.span);
            self.texts.insert(id.name.as_str());
        }
        walk_js::walk_call_expression(self, it);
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

struct Judge<'l, 'a> {
    it: &'l ForStatement<'a>,
    uses: LoopUses<'a>,
    shared: &'l FxHashSet<&'a str>,
}

impl<'a> Judge<'_, 'a> {
    fn is_counter(&self, name: &str) -> bool {
        self.uses.times_written(name) == 1
            && !self.shared.contains(name)
            && start(self.it, name).is_some_and(is_constant)
    }

    fn is_text(&self, name: &str) -> bool {
        !self.shared.contains(name) && self.uses.is_steady_text(name)
    }

    fn is_limit(&self, limit: &Expression<'a>) -> bool {
        let fixed = |expr: &Expression<'a>| {
            is_constant(expr) || length_owner(expr).is_some_and(|text| self.is_text(text))
        };
        let kept = || {
            named(limit).is_some_and(|id| {
                let name = id.name.as_str();
                self.uses.times_written(name) == 0
                    && !self.shared.contains(name)
                    && start(self.it, name).is_some_and(fixed)
            })
        };
        fixed(limit) || kept()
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
}

pub(super) fn ends<'a>(it: &ForStatement<'a>, shared: &FxHashSet<&'a str>) -> bool {
    let judge = Judge {
        it,
        uses: LoopUses::of(it),
        shared,
    };
    match it.test.as_ref().map(Expression::without_parentheses) {
        Some(Expression::BinaryExpression(test)) => judge.counts_to_a_limit(test),
        Some(Expression::AssignmentExpression(test)) => {
            test.operator == AssignmentOperator::Assign
                && matches!(test.left, AssignmentTarget::AssignmentTargetIdentifier(_))
                && judge.reads_a_text_to_its_end(&test.right)
        }
        _ => false,
    }
}

#[derive(Default)]
struct Shared<'a> {
    own: Vec<FxHashSet<&'a str>>,
    names: FxHashSet<&'a str>,
}

impl<'a> Shared<'a> {
    fn write(&mut self, name: &'a str) {
        if !self.own.last().is_some_and(|own| own.contains(name)) {
            self.names.insert(name);
        }
    }
}

impl<'a> VisitJs<'a> for Shared<'a> {
    untwist_core::hooks!(
        visit_statement,
        visit_expression,
        visit_assignment_target,
        visit_binding_pattern,
        visit_simple_assignment_target,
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

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = it {
            self.write(id.name.as_str());
        }
        walk_js::walk_simple_assignment_target(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.own.push(own_names(it));
        walk_js::walk_function(self, it, flags);
        self.own.pop();
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.own.push(FxHashSet::default());
        walk_js::walk_arrow_function_expression(self, it);
        self.own.pop();
    }
}

pub(super) fn written_from_inside<'a>(function: &Function<'a>) -> FxHashSet<&'a str> {
    let mut shared = Shared::default();
    shared.visit_function(function, ScopeFlags::Function);
    shared.names
}

#[cfg(test)]
mod tests {
    use oxc_allocator::Allocator;
    use oxc_ast::ast::{ForStatement, Function, Statement};
    use oxc_span::SourceType;
    use oxc_syntax::scope::ScopeFlags;
    use untwist_core::parse::parse_with;
    use untwist_core::visit_js::{walk_js, VisitJs};

    use super::{ends, written_from_inside};

    struct All<'s, 'a> {
        shared: &'s rustc_hash::FxHashSet<&'a str>,
        judged: Vec<bool>,
    }

    impl<'a> VisitJs<'a> for All<'_, 'a> {
        untwist_core::hooks!(visit_for_statement);

        fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
            self.judged.push(ends(it, self.shared));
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
        let function: &Function<'_> = function;
        let shared = written_from_inside(function);
        let mut all = All {
            shared: &shared,
            judged: Vec::new(),
        };
        all.visit_function(function, ScopeFlags::Function);
        !all.judged.is_empty() && all.judged.iter().all(|ended| *ended)
    }

    #[test]
    fn the_loops_of_ordinary_decoders_end() {
        for body in [
            "for (i = 0x0; i < 0x100; i++) { t[i] = i; }",
            "for (i = 0; i < 0x1 * 0x200 + -0x100; ++i) { t[i] = k.charCodeAt(i % k['length']); }",
            "for (let q = 0; q < s['length']; q++) { i = (i + 1) % 256; r += s['charCodeAt'](q); }",
            "for (let q = 0, m = s.length; q < m; q++) { r += '%' + s.charCodeAt(q); }",
            "for (let q = 0, c, b, m = 0; b = s['charAt'](m++); ~b && (c = q % 4 ? c * 64 + b : b, q++ % 4) ? r += c : 0) { b = k.indexOf(b); }",
        ] {
            assert!(all_end(body), "{body}");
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
