use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk, walk_mut, Visit, VisitMut};
use oxc_span::Span;
use oxc_syntax::number::NumberBase;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};
use oxc_syntax::scope::ScopeFlags;

use super::eval_reach::{is_direct_eval, Reach};

const NAMES: [&str; 2] = ["Infinity", "NaN"];

fn special(value: f64) -> bool {
    !value.is_finite()
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Numbers {
    shadowed: bool,
    evaluated: bool,
    literal: bool,
    keyed: bool,
}

impl Numbers {
    pub fn binding(&mut self, name: &str) {
        self.shadowed |= NAMES.contains(&name);
    }

    pub fn literal(&mut self, value: f64) {
        self.literal |= special(value);
    }

    pub fn with_statement(&mut self) {
        self.shadowed = true;
    }

    pub fn call(&mut self, call: &CallExpression<'_>) {
        self.evaluated |= is_direct_eval(call);
    }

    pub fn key(&mut self, key: &PropertyKey<'_>) {
        self.keyed |= matches!(key, PropertyKey::NumericLiteral(it) if special(it.value));
    }

    pub fn needed(self) -> bool {
        self.keyed || (self.literal && (self.shadowed || self.evaluated))
    }
}

#[derive(Default)]
struct Scan {
    numbers: Numbers,
}

impl<'a> Visit<'a> for Scan {
    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.numbers.binding(it.name.as_str());
    }

    fn visit_numeric_literal(&mut self, it: &NumericLiteral<'a>) {
        self.numbers.literal(it.value);
    }

    fn visit_property_key(&mut self, it: &PropertyKey<'a>) {
        self.numbers.key(it);
        walk::walk_property_key(self, it);
    }

    fn visit_with_statement(&mut self, it: &WithStatement<'a>) {
        self.numbers.with_statement();
        walk::walk_with_statement(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.numbers.call(it);
        walk::walk_call_expression(self, it);
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        match it {
            Expression::NumericLiteral(literal) => self.numbers.literal(literal.value),
            Expression::Identifier(_)
            | Expression::StringLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::ThisExpression(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::Super(_) => {}
            Expression::StaticMemberExpression(member) => self.visit_expression(&member.object),
            _ => walk::walk_expression(self, it),
        }
    }
}

pub fn found_in(program: &Program<'_>) -> Numbers {
    let mut scan = Scan::default();
    scan.visit_program(program);
    scan.numbers
}

struct Rewrite<'a> {
    builder: AstBuilder<'a>,
    reach: Reach,
    changed: bool,
}

impl<'a> Rewrite<'a> {
    fn inside(&mut self, reach: Reach, visit: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.reach, reach);
        visit(self);
        self.reach = outer;
    }

    fn number(&self, span: Span, value: f64) -> Expression<'a> {
        Expression::new_numeric_literal(span, value, None, NumberBase::Decimal, &self.builder)
    }

    fn quotient(&self, span: Span, value: f64) -> Expression<'a> {
        let top = if value.is_nan() { 0.0 } else { 1.0 };
        let division = Expression::new_binary_expression(
            span,
            self.number(span, top),
            BinaryOperator::Division,
            self.number(span, 0.0),
            &self.builder,
        );
        if value.is_sign_negative() && !value.is_nan() {
            return Expression::new_unary_expression(
                span,
                UnaryOperator::UnaryNegation,
                division,
                &self.builder,
            );
        }
        division
    }

    fn spell_key(&mut self, key: &mut PropertyKey<'a>, computed: bool) {
        let PropertyKey::NumericLiteral(literal) = key else {
            return;
        };
        if computed || !special(literal.value) {
            return;
        }
        self.changed = true;
        *key = self.named_key(literal.span, literal.value);
    }

    fn named_key(&self, span: Span, value: f64) -> PropertyKey<'a> {
        if value == f64::NEG_INFINITY {
            return PropertyKey::new_string_literal(span, "-Infinity", None, &self.builder);
        }
        let name = if value.is_nan() { "NaN" } else { "Infinity" };
        PropertyKey::new_static_identifier(span, name, &self.builder)
    }
}

impl<'a> VisitMut<'a> for Rewrite<'a> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if let Expression::NumericLiteral(literal) = it {
            if self.reach.reached && special(literal.value) {
                self.changed = true;
                *it = self.quotient(literal.span, literal.value);
            }
            return;
        }
        walk_mut::walk_expression(self, it);
    }

    fn visit_function(&mut self, it: &mut Function<'a>, _: ScopeFlags) {
        let strict = self.reach.strict_if(it.has_use_strict_directive());
        let params = strict.within(|own| own.visit_formal_parameters(&it.params));
        self.inside(params, |rewrite| {
            rewrite.visit_formal_parameters(&mut it.params);
            if let Some(body) = &mut it.body {
                let reach = params.within(|own| own.visit_function_body(body));
                rewrite.inside(reach, |rewrite| rewrite.visit_function_body(body));
            }
        });
    }

    fn visit_arrow_function_expression(&mut self, it: &mut ArrowFunctionExpression<'a>) {
        let strict = self.reach.strict_if(it.has_use_strict_directive());
        let params = strict.within(|own| own.visit_formal_parameters(&it.params));
        self.inside(params, |rewrite| {
            rewrite.visit_formal_parameters(&mut it.params);
            let reach = params.within(|own| own.visit_arrow_function_body(&it.body));
            rewrite.inside(reach, |rewrite| {
                rewrite.visit_arrow_function_body(&mut it.body);
            });
        });
    }

    fn visit_class(&mut self, it: &mut Class<'a>) {
        let strict = self.reach.strict_if(true);
        self.inside(strict, |rewrite| walk_mut::walk_class(rewrite, it));
    }

    fn visit_assignment_target_property_property(
        &mut self,
        it: &mut AssignmentTargetPropertyProperty<'a>,
    ) {
        self.spell_key(&mut it.name, it.computed);
        walk_mut::walk_assignment_target_property_property(self, it);
    }

    fn visit_object_property(&mut self, it: &mut ObjectProperty<'a>) {
        self.spell_key(&mut it.key, it.computed);
        walk_mut::walk_object_property(self, it);
    }

    fn visit_method_definition(&mut self, it: &mut MethodDefinition<'a>) {
        self.spell_key(&mut it.key, it.computed);
        walk_mut::walk_method_definition(self, it);
    }

    fn visit_property_definition(&mut self, it: &mut PropertyDefinition<'a>) {
        self.spell_key(&mut it.key, it.computed);
        walk_mut::walk_property_definition(self, it);
    }

    fn visit_accessor_property(&mut self, it: &mut AccessorProperty<'a>) {
        self.spell_key(&mut it.key, it.computed);
        walk_mut::walk_accessor_property(self, it);
    }

    fn visit_binding_property(&mut self, it: &mut BindingProperty<'a>) {
        self.spell_key(&mut it.key, it.computed);
        walk_mut::walk_binding_property(self, it);
    }
}

pub fn rewrite<'a>(program: &mut Program<'a>, allocator: &'a Allocator, numbers: Numbers) -> bool {
    let reach = match numbers.shadowed {
        true => Reach::everywhere(),
        false => Reach::of_program(program),
    };
    let mut rewrite = Rewrite {
        builder: AstBuilder::new(allocator),
        reach,
        changed: false,
    };
    rewrite.visit_program(program);
    rewrite.changed
}
