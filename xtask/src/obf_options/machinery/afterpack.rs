use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use untwist_core::parse::parse_program;

use super::shapes::ident_name;
use super::Found;

const PRINTABLE_SPAN: f64 = 95.0;
const GLOBAL: &str = "globalThis";

pub const AFTERPACK: [&str; 9] = [
    "afterpack_coercion_chars",
    "afterpack_ascii_shift",
    "afterpack_global_params",
    "afterpack_counter_steps",
    "afterpack_copy_chains",
    "afterpack_state_loops",
    "afterpack_mba",
    "afterpack_opaque_values",
    "afterpack_loop_helpers",
];

const LOOP_HELPER_PARAMS: [&[&str]; 3] = [
    &["o", "step"],
    &["cond", "step", "runFirst"],
    &["init", "test", "next", "step"],
];

const GLOBAL_CONSTANTS: [&str; 3] = ["undefined", "NaN", "Infinity"];

pub fn measure_into(source: &str, found: &mut Found) {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let mut scan = Scan::default();
    scan.visit_program(&parsed.program);
    for (class, count) in scan.found.counts {
        found.add(class, count);
    }
}

#[derive(Default)]
struct Scan {
    found: Found,
}

fn is_empty_string(expr: &Expression) -> bool {
    matches!(expr.without_parentheses(), Expression::StringLiteral(s) if s.value.is_empty())
}

fn coerces(expr: &Expression) -> bool {
    let Expression::BinaryExpression(binary) = expr.without_parentheses() else {
        return false;
    };
    binary.operator == BinaryOperator::Addition
        && is_empty_string(&binary.right)
        && !matches!(
            binary.left.without_parentheses(),
            Expression::StringLiteral(_) | Expression::Identifier(_)
        )
}

fn is_coercion_char(member: &ComputedMemberExpression) -> bool {
    matches!(member.expression, Expression::NumericLiteral(_)) && coerces(&member.object)
}

fn is_number(expr: &Expression, value: f64) -> bool {
    matches!(expr.without_parentheses(), Expression::NumericLiteral(n) if n.value == value)
}

fn is_xor(expr: &Expression) -> bool {
    matches!(expr.without_parentheses(), Expression::BinaryExpression(b) if b.operator == BinaryOperator::BitwiseXOR)
}

fn is_state_test(expr: &Expression) -> bool {
    let Expression::BinaryExpression(binary) = expr.without_parentheses() else {
        return false;
    };
    binary.operator == BinaryOperator::StrictInequality
        && is_xor(&binary.left)
        && matches!(
            binary.right.without_parentheses(),
            Expression::NumericLiteral(_)
        )
}

fn is_counter_step(value: &Expression) -> bool {
    let Expression::SequenceExpression(sequence) = value.without_parentheses() else {
        return false;
    };
    let [first, _] = sequence.expressions.as_slice() else {
        return false;
    };
    matches!(first.without_parentheses(), Expression::CallExpression(call)
        if call.arguments.is_empty() && ident_name(&call.callee).is_some())
}

fn arrow_locals<'k>(arrow: &'k ArrowFunctionExpression<'_>) -> Vec<&'k str> {
    let parameters = arrow
        .params
        .items
        .iter()
        .filter_map(|item| match &item.pattern {
            BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
            _ => None,
        });
    let statements = arrow
        .get_function_body()
        .map_or(&[][..], |body| &body.statements[..]);
    let lexical = statements
        .iter()
        .filter_map(|statement| match statement {
            Statement::VariableDeclaration(declaration) => Some(declaration.declarations.iter()),
            _ => None,
        })
        .flatten()
        .filter_map(|declarator| match &declarator.id {
            BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
            _ => None,
        });
    parameters.chain(lexical).collect()
}

fn names_local(expr: &Expression, locals: &[&str]) -> bool {
    ident_name(expr.without_parentheses()).is_some_and(|name| locals.contains(&name))
}

fn carries_local(expr: &Expression, locals: &[&str]) -> bool {
    if names_local(expr, locals) || copies_local(expr, locals) {
        return true;
    }
    match expr.without_parentheses() {
        Expression::SequenceExpression(sequence) => sequence
            .expressions
            .last()
            .is_some_and(|last| carries_local(last, locals)),
        _ => false,
    }
}

fn copies_local(expr: &Expression, locals: &[&str]) -> bool {
    match expr.without_parentheses() {
        Expression::SequenceExpression(sequence) => sequence
            .expressions
            .iter()
            .any(|element| copies_local(element, locals)),
        Expression::AssignmentExpression(assignment) => {
            let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
                return false;
            };
            locals.contains(&target.name.as_str()) && carries_local(&assignment.right, locals)
        }
        _ => false,
    }
}

fn statement_copies(statement: &Statement, locals: &[&str]) -> bool {
    match statement {
        Statement::ExpressionStatement(expression) => copies_local(&expression.expression, locals),
        Statement::ReturnStatement(ret) => ret
            .argument
            .as_ref()
            .is_some_and(|argument| copies_local(argument, locals)),
        Statement::VariableDeclaration(declaration) => {
            declaration.declarations.iter().any(|declarator| {
                declarator
                    .init
                    .as_ref()
                    .is_some_and(|init| names_local(init, locals))
            })
        }
        _ => false,
    }
}

fn is_copy_chain(call: &CallExpression) -> bool {
    let Expression::ArrowFunctionExpression(arrow) = call.callee.without_parentheses() else {
        return false;
    };
    if !call.arguments.is_empty() || arrow.params.items.is_empty() {
        return false;
    }
    let locals = arrow_locals(arrow);
    if let Some(expression) = arrow.get_expression() {
        return copies_local(expression, &locals);
    }
    arrow.get_function_body().is_some_and(|body| {
        body.statements
            .iter()
            .any(|statement| statement_copies(statement, &locals))
    })
}

fn is_double_not(unary: &UnaryExpression) -> bool {
    unary.operator == UnaryOperator::BitwiseNot
        && matches!(unary.argument.without_parentheses(), Expression::UnaryExpression(inner)
            if inner.operator == UnaryOperator::BitwiseNot
                && matches!(inner.argument.without_parentheses(), Expression::UnaryExpression(_) | Expression::BinaryExpression(_)))
}

fn holds_global(expr: &Expression) -> bool {
    match expr.without_parentheses() {
        Expression::ConditionalExpression(conditional) => {
            holds_global(&conditional.consequent) || holds_global(&conditional.alternate)
        }
        other => ident_name(other) == Some(GLOBAL),
    }
}

fn is_opaque_value(member: &StaticMemberExpression) -> bool {
    GLOBAL_CONSTANTS.contains(&member.property.name.as_str()) && holds_global(&member.object)
}

fn passes_global(call: &CallExpression) -> bool {
    matches!(
        call.callee.without_parentheses(),
        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
    ) && call.arguments.iter().any(|argument| {
        argument
            .as_expression()
            .is_some_and(|expr| ident_name(expr) == Some(GLOBAL))
    })
}

fn param_names<'k>(arrow: &'k ArrowFunctionExpression<'_>) -> Vec<&'k str> {
    arrow
        .params
        .items
        .iter()
        .filter_map(|item| match &item.pattern {
            BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
            _ => None,
        })
        .collect()
}

fn is_loop_helper(arrow: &ArrowFunctionExpression) -> bool {
    let names = param_names(arrow);
    LOOP_HELPER_PARAMS
        .iter()
        .any(|row| *row == names.as_slice())
}

fn is_self_application(call: &CallExpression) -> bool {
    let Expression::ArrowFunctionExpression(arrow) = call.callee.without_parentheses() else {
        return false;
    };
    let [name] = param_names(arrow)[..] else {
        return false;
    };
    let Some(Expression::CallExpression(inner)) =
        arrow.get_expression().map(Expression::without_parentheses)
    else {
        return false;
    };
    let [argument] = inner.arguments.as_slice() else {
        return false;
    };
    ident_name(inner.callee.without_parentheses()) == Some(name)
        && argument.as_expression().and_then(ident_name) == Some(name)
}

impl<'a> Visit<'a> for Scan {
    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        if is_loop_helper(it) {
            self.found.bump("afterpack_loop_helpers");
        }
        walk::walk_arrow_function_expression(self, it);
    }

    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        if is_coercion_char(it) {
            self.found.bump("afterpack_coercion_chars");
        }
        walk::walk_computed_member_expression(self, it);
    }

    fn visit_binary_expression(&mut self, it: &BinaryExpression<'a>) {
        if it.operator == BinaryOperator::Remainder && is_number(&it.right, PRINTABLE_SPAN) {
            self.found.bump("afterpack_ascii_shift");
        }
        walk::walk_binary_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if passes_global(it) {
            self.found.bump("afterpack_global_params");
        }
        if is_copy_chain(it) {
            self.found.bump("afterpack_copy_chains");
        }
        if is_self_application(it) {
            self.found.bump("afterpack_loop_helpers");
        }
        walk::walk_call_expression(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if is_counter_step(&it.right) {
            self.found.bump("afterpack_counter_steps");
        }
        walk::walk_assignment_expression(self, it);
    }

    fn visit_while_statement(&mut self, it: &WhileStatement<'a>) {
        if is_state_test(&it.test) {
            self.found.bump("afterpack_state_loops");
        }
        walk::walk_while_statement(self, it);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if is_opaque_value(it) {
            self.found.bump("afterpack_opaque_values");
        }
        walk::walk_static_member_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if is_double_not(it) {
            self.found.bump("afterpack_mba");
        }
        walk::walk_unary_expression(self, it);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(source: &str) -> Vec<&'static str> {
        let mut found = Found::default();
        measure_into(source, &mut found);
        found.present(&AFTERPACK)
    }

    #[test]
    fn each_afterpack_shape_is_named() {
        let rows = [
            ("f(({}+\"\")[12]);", "afterpack_coercion_chars"),
            ("f(32 + (c - 32 - 9 + 9500) % 95);", "afterpack_ascii_shift"),
            (
                "(X => X.console.log(1))(globalThis);",
                "afterpack_global_params",
            ),
            ("var a; a = (k8(), b); f(a);", "afterpack_counter_steps"),
            (
                "var s = 1; while ((s ^ h) !== 3) s = 3 ^ h;",
                "afterpack_state_loops",
            ),
            ("f(~~(~~(h * h - h) & ~~1));", "afterpack_mba"),
            ("var X = +globalThis.NaN & 7;", "afterpack_opaque_values"),
            (
                "var X = +(X === X ? 806 : globalThis).undefined | 0;",
                "afterpack_opaque_values",
            ),
            (
                "f(((a, b) => (a = g(), b = a))());",
                "afterpack_copy_chains",
            ),
            (
                "f(((a, b) => (a = g(), b = (h, a)))());",
                "afterpack_copy_chains",
            ),
            (
                "f(((a) => { a = g(); const c = a; return c; })());",
                "afterpack_copy_chains",
            ),
            (
                "const q = (init, test, next, step) => { for (let v = init; test(v); v = next(v)) step(v); };",
                "afterpack_loop_helpers",
            ),
            ("run(((d) => d(d))(r));", "afterpack_loop_helpers"),
        ];
        for (source, class) in rows {
            assert_eq!(classes(source), [class], "{source}");
        }
    }

    #[test]
    fn plain_code_measures_clean() {
        let source = "var s = 'ab'; console.log((s + '')[0], (1 + 2) % 9, ~~x, (f(), g)(), y = (a, b), globalThis.x, ((a) => a + 1)(2), ((a) => { a = g(); return a; })(), (() => { const c = g(); return c; })());";
        assert!(classes(source).is_empty());
    }
}
