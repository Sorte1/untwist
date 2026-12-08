use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use untwist_core::parse::parse_program;

use super::shapes::ident_name;
use super::Found;

const PRINTABLE_SPAN: f64 = 95.0;
const GLOBAL: &str = "globalThis";

pub const AFTERPACK: [&str; 6] = [
    "afterpack_coercion_chars",
    "afterpack_ascii_shift",
    "afterpack_global_params",
    "afterpack_counter_steps",
    "afterpack_state_loops",
    "afterpack_mba",
];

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

fn is_double_not(unary: &UnaryExpression) -> bool {
    unary.operator == UnaryOperator::BitwiseNot
        && matches!(unary.argument.without_parentheses(), Expression::UnaryExpression(inner)
            if inner.operator == UnaryOperator::BitwiseNot
                && matches!(inner.argument.without_parentheses(), Expression::UnaryExpression(_) | Expression::BinaryExpression(_)))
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

impl<'a> Visit<'a> for Scan {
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
        ];
        for (source, class) in rows {
            assert_eq!(classes(source), [class], "{source}");
        }
    }

    #[test]
    fn plain_code_measures_clean() {
        let source = "var s = 'ab'; console.log((s + '')[0], (1 + 2) % 9, ~~x, (f(), g)(), y = (a, b), globalThis.x);";
        assert!(classes(source).is_empty());
    }
}
