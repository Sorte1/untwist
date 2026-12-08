use std::collections::{BTreeMap, BTreeSet};

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use untwist_core::parse::parse_program;

use super::confuser::Declared;
use super::shapes::{ident_name, member_name, param_names};
use super::Found;

const ZOMBIE_PREFIX: char = '_';
const REVERSE_CHAIN: [&str; 3] = ["join", "reverse", "split"];

pub const LITE: [&str; 8] = [
    "lite_string_arrays",
    "lite_reversed_strings",
    "lite_xor_numbers",
    "lite_binary_wrappers",
    "lite_assignment_junk",
    "lite_cff_dispatch",
    "lite_zombies",
    "lite_eval_codes",
];

pub fn measure_into(source: &str, found: &mut Found) {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, source);
    let mut declared = Declared::default();
    declared.visit_program(&parsed.program);
    found.add(
        "lite_string_arrays",
        declared
            .literal_arrays
            .iter()
            .filter(|name| declared.only_indexed(name))
            .count(),
    );
    let mut writes = Writes::default();
    writes.visit_program(&parsed.program);
    found.add("lite_zombies", writes.zombies());
    let mut scan = Scan::default();
    scan.visit_program(&parsed.program);
    for (class, count) in scan.found.counts {
        found.add(class, count);
    }
}

#[derive(Default)]
struct Writes {
    declared: BTreeSet<String>,
    references: BTreeMap<String, usize>,
    written: BTreeMap<String, usize>,
}

impl Writes {
    fn zombies(&self) -> usize {
        self.declared
            .iter()
            .filter(|name| name.starts_with(ZOMBIE_PREFIX))
            .filter(|name| self.references.get(*name) == self.written.get(*name))
            .count()
    }
}

impl<'a> Visit<'a> for Writes {
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(_)) = (&it.id, &it.init) {
            self.declared.insert(id.name.to_string());
        }
        walk::walk_variable_declarator(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        *self.references.entry(it.name.to_string()).or_default() += 1;
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if it.operator == AssignmentOperator::Assign {
            if let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.left {
                *self.written.entry(id.name.to_string()).or_default() += 1;
            }
        }
        walk::walk_assignment_expression(self, it);
    }
}

#[derive(Default)]
struct Scan {
    found: Found,
}

fn is_empty_string(argument: Option<&Argument>) -> bool {
    matches!(argument, Some(Argument::StringLiteral(s)) if s.value.is_empty())
}

fn reverses(call: &CallExpression) -> bool {
    let mut current = call;
    for (step, name) in REVERSE_CHAIN.iter().enumerate() {
        let Some((object, member)) = member_name(&current.callee) else {
            return false;
        };
        let wants_empty = *name != "reverse";
        if member != *name || (wants_empty && !is_empty_string(current.arguments.first())) {
            return false;
        }
        if step + 1 == REVERSE_CHAIN.len() {
            return true;
        }
        let Expression::CallExpression(inner) = object.without_parentheses() else {
            return false;
        };
        current = inner;
    }
    false
}

fn single_return<'b, 'a>(function: &'b Function<'a>) -> Option<&'b Expression<'a>> {
    match function.body.as_ref()?.statements.as_slice() {
        [Statement::ReturnStatement(ret)] => ret.argument.as_ref(),
        _ => None,
    }
}

fn wraps_binary(function: &Function, arguments: usize) -> bool {
    let Some(params) = param_names(function) else {
        return false;
    };
    let Some(Expression::BinaryExpression(binary)) = single_return(function) else {
        return false;
    };
    params.len() == 2
        && arguments == 2
        && ident_name(&binary.left) == Some(params[0])
        && ident_name(&binary.right) == Some(params[1])
}

fn is_junk(function: &Function, arguments: usize) -> bool {
    function.params.items.is_empty()
        && arguments == 0
        && single_return(function).is_some_and(|value| {
            !matches!(
                value.without_parentheses(),
                Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)
            )
        })
}

fn is_dispatch(discriminant: &Expression) -> bool {
    let inner = match discriminant.without_parentheses() {
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::UnaryPlus => {
            unary.argument.without_parentheses()
        }
        other => other,
    };
    let Expression::ComputedMemberExpression(member) = inner else {
        return false;
    };
    matches!(&member.expression, Expression::UpdateExpression(update) if !update.prefix)
}

fn is_char_codes(argument: Option<&Argument>) -> bool {
    let Some(Expression::CallExpression(call)) = argument.and_then(Argument::as_expression) else {
        return false;
    };
    member_name(&call.callee).is_some_and(|(_, name)| name == "fromCharCode")
}

impl<'a> Visit<'a> for Scan {
    fn visit_binary_expression(&mut self, it: &BinaryExpression<'a>) {
        if it.operator == BinaryOperator::BitwiseXOR
            && matches!(it.left.without_parentheses(), Expression::NumericLiteral(_))
            && matches!(
                it.right.without_parentheses(),
                Expression::NumericLiteral(_)
            )
        {
            self.found.bump("lite_xor_numbers");
        }
        walk::walk_binary_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if reverses(it) {
            self.found.bump("lite_reversed_strings");
        }
        if let Expression::FunctionExpression(function) = it.callee.without_parentheses() {
            if wraps_binary(function, it.arguments.len()) {
                self.found.bump("lite_binary_wrappers");
            }
            if is_junk(function, it.arguments.len()) {
                self.found.bump("lite_assignment_junk");
            }
        }
        if ident_name(&it.callee) == Some("eval") && is_char_codes(it.arguments.first()) {
            self.found.bump("lite_eval_codes");
        }
        walk::walk_call_expression(self, it);
    }

    fn visit_switch_statement(&mut self, it: &SwitchStatement<'a>) {
        if is_dispatch(&it.discriminant) {
            self.found.bump("lite_cff_dispatch");
        }
        walk::walk_switch_statement(self, it);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(source: &str) -> Vec<&'static str> {
        let mut found = Found::default();
        measure_into(source, &mut found);
        found.present(&LITE)
    }

    #[test]
    fn each_lite_shape_is_named() {
        let rows = [
            ("var _0 = [\"a\", \"b\"]; f(_0[1]);", "lite_string_arrays"),
            ("f(\"cba\".split(\"\").reverse().join(\"\"));", "lite_reversed_strings"),
            ("f(12 ^ 13);", "lite_xor_numbers"),
            ("var x = function (s, h) { return s + h; }(a, b); f(x);", "lite_binary_wrappers"),
            ("y = function () { return 1; }(); f(y);", "lite_assignment_junk"),
            ("var o = \"0|1\".split(\"|\"); var i = 0; while (1) { switch (+o[i++]) {} break; } f(o);", "lite_cff_dispatch"),
            ("var _ = 1; _ = 2;", "lite_zombies"),
            ("f(eval(String.fromCharCode(49)));", "lite_eval_codes"),
        ];
        for (source, class) in rows {
            assert_eq!(classes(source), [class], "{source}");
        }
    }

    #[test]
    fn plain_code_measures_clean() {
        let source = "var _a = [\"x\"]; var b = _a.length; console.log(b ^ 1, \"ab\".split(\"\"), (function () { var c = 1; return c; })());";
        assert!(classes(source).is_empty());
    }
}
