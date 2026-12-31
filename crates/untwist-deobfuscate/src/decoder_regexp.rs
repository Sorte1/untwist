use std::cell::Cell;

use oxc_ast::ast::*;
use oxc_ast::AstKind;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::BinaryOperator;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashSet;
use untwist_core::visit_js::VisitJs;

const REACHING_NAMES: [&str; 16] = [
    "RegExp",
    "Function",
    "eval",
    "execScript",
    "Reflect",
    "Symbol",
    "constructor",
    "globalThis",
    "window",
    "self",
    "global",
    "match",
    "matchAll",
    "search",
    "test",
    "exec",
];
const REACHING_WITHOUT_A_TEXT: [&str; 3] = ["replace", "replaceAll", "split"];

#[derive(Default)]
struct RegexpRuns {
    text_calls: FxHashSet<Span>,
    found: bool,
}

fn joined_text(expression: &Expression<'_>) -> Option<String> {
    match expression.without_parentheses() {
        Expression::StringLiteral(literal) => literal.value.as_str().map(str::to_string),
        Expression::TemplateLiteral(template) => {
            let cooked = template.single_quasi()?;
            cooked.as_str().map(str::to_string)
        }
        Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
            Some(joined_text(&binary.left)? + &joined_text(&binary.right)?)
        }
        _ => None,
    }
}

fn holds_a_text(expression: &Expression<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => true,
        Expression::BinaryExpression(binary) => {
            holds_a_text(&binary.left) || holds_a_text(&binary.right)
        }
        _ => false,
    }
}

fn reaches(name: &str) -> bool {
    REACHING_NAMES.contains(&name) || REACHING_WITHOUT_A_TEXT.contains(&name)
}

impl RegexpRuns {
    fn call(&mut self, call: &CallExpression<'_>) -> bool {
        let Some(member) = call.callee.without_parentheses().as_member_expression() else {
            return false;
        };
        let name = match member {
            MemberExpression::ComputedMemberExpression(computed) => {
                joined_text(&computed.expression)
            }
            _ => member
                .static_property_name()
                .and_then(|name| name.as_str().map(str::to_string)),
        };
        let Some(name) = name else {
            return true;
        };
        let by_text = call
            .arguments
            .first()
            .and_then(Argument::as_expression)
            .is_some_and(|first| joined_text(first).is_some());
        if by_text && REACHING_WITHOUT_A_TEXT.contains(&name.as_str()) {
            self.text_calls.insert(member.span());
        }
        false
    }

    fn member(&self, span: Span, name: &str) -> bool {
        reaches(name) && !self.text_calls.contains(&span)
    }

    fn computed(&self, member: &ComputedMemberExpression<'_>) -> bool {
        match joined_text(&member.expression) {
            Some(name) => self.member(member.span, &name),
            None => holds_a_text(&member.expression),
        }
    }

    fn runs(&mut self, kind: AstKind<'_>) -> bool {
        match kind {
            AstKind::RegExpLiteral(_) | AstKind::TaggedTemplateExpression(_) => true,
            AstKind::IdentifierReference(id) => reaches(id.name.as_str()),
            AstKind::CallExpression(call) => self.call(call),
            AstKind::StaticMemberExpression(member) => {
                self.member(member.span, member.property.name.as_str())
            }
            AstKind::ComputedMemberExpression(member) => self.computed(member),
            AstKind::BindingProperty(property) => property
                .key
                .static_name()
                .and_then(|name| name.as_str().map(reaches))
                .unwrap_or(true),
            AstKind::VariableDeclarator(declarator) => declarator
                .init
                .as_ref()
                .and_then(joined_text)
                .is_some_and(|text| reaches(&text)),
            AstKind::AssignmentExpression(assign) => {
                joined_text(&assign.right).is_some_and(|text| reaches(&text))
            }
            _ => false,
        }
    }
}

impl<'a> VisitJs<'a> for RegexpRuns {
    untwist_core::hooks!(enter_node);

    fn enter_node(&mut self, kind: AstKind<'a>) {
        self.found = self.found || self.runs(kind);
    }
}

pub(crate) fn may_run_a_regexp(
    functions: &[&Function<'_>],
    rotator: Option<&Expression<'_>>,
) -> bool {
    let mut runs = RegexpRuns::default();
    for function in functions {
        runs.visit_function(function, ScopeFlags::Function);
    }
    if let Some(rotator) = rotator {
        runs.visit_expression(rotator);
    }
    runs.found
}

pub(crate) fn statement_may_run_a_regexp(statement: &Statement<'_>) -> bool {
    let mut runs = RegexpRuns::default();
    runs.visit_statement(statement);
    runs.found
}

#[derive(Clone, Copy, Default)]
struct RegexpUnits {
    forbidden: bool,
    decoded: bool,
}

thread_local! {
    static UNITS: Cell<RegexpUnits> = Cell::new(RegexpUnits::default());
}

fn update_units(change: impl FnOnce(&mut RegexpUnits)) {
    UNITS.with(|units| {
        let mut state = units.get();
        change(&mut state);
        units.set(state);
    });
}

pub(crate) fn note_regexp_unit() {
    update_units(|state| state.decoded = true);
}

pub(crate) fn forget_regexp_units() {
    update_units(|state| state.decoded = false);
}

pub fn regexp_unit_decoded() -> bool {
    UNITS.with(|units| units.get().decoded)
}

pub fn regexp_units_forbidden() -> bool {
    UNITS.with(|units| units.get().forbidden)
}

pub struct RegexpUnitsForbidden(bool);

impl RegexpUnitsForbidden {
    pub fn enter() -> Self {
        let mut was = false;
        update_units(|state| was = std::mem::replace(&mut state.forbidden, true));
        Self(was)
    }
}

impl Drop for RegexpUnitsForbidden {
    fn drop(&mut self) {
        let was = self.0;
        update_units(|state| state.forbidden = was);
    }
}

#[cfg(test)]
mod tests {
    use oxc_allocator::Allocator;
    use oxc_ast::ast::Statement;
    use untwist_core::parse::parse_program;

    use super::may_run_a_regexp;

    fn may_run(body: &str, rotator: &str) -> bool {
        let source = format!("function f(d, k) {{ {body} }}\n{rotator};");
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, &source);
        let [Statement::FunctionDeclaration(function), Statement::ExpressionStatement(rotator)] =
            parsed.program.body.as_slice()
        else {
            panic!("{source}");
        };
        may_run_a_regexp(&[&**function], Some(&rotator.expression))
    }

    #[test]
    fn every_way_to_run_a_regexp_is_seen() {
        for body in [
            "return /z/.test(d);",
            "return d[k]('z');",
            "return d.search('z');",
            "return d.replace(k, '');",
            "var n = 'match', m = d[n]; return m;",
            "var n; n = 'match'; return d[n];",
            "var { match } = d; return match;",
            "return new RegExp(k);",
        ] {
            assert!(may_run(body, "0"), "{body}");
        }
        assert!(may_run("return d;", "(function () { /z/.test('z'); })()"));
    }

    #[test]
    fn a_decoder_that_only_uses_texts_runs_no_regexp() {
        for body in [
            "return d;",
            "return d.split('').join('');",
            "return d.replace('a', 'b');",
            "return d.charCodeAt(0) + d[k];",
        ] {
            assert!(
                !may_run(body, "(function () { a.push(a.shift()); })()"),
                "{body}"
            );
        }
    }
}
