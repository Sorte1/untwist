use oxc_allocator::{Allocator, CloneIn};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk, walk_mut, Visit, VisitMut};
use oxc_span::Span;
use oxc_syntax::number::NumberBase;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};

const NAMES: [&str; 2] = ["Infinity", "NaN"];

fn special(value: f64) -> bool {
    !value.is_finite()
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Numbers {
    shadowed: bool,
    literal: bool,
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

    pub fn needed(self) -> bool {
        self.shadowed && self.literal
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

    fn visit_with_statement(&mut self, it: &WithStatement<'a>) {
        self.numbers.with_statement();
        walk::walk_with_statement(self, it);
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

pub fn needed(program: &Program<'_>) -> bool {
    let mut scan = Scan::default();
    scan.visit_program(program);
    scan.numbers.needed()
}

struct Rewrite<'a> {
    builder: AstBuilder<'a>,
    computed_key: bool,
}

impl<'a> Rewrite<'a> {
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
}

impl<'a> VisitMut<'a> for Rewrite<'a> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if let Expression::NumericLiteral(literal) = it {
            if special(literal.value) {
                *it = self.quotient(literal.span, literal.value);
            }
            return;
        }
        walk_mut::walk_expression(self, it);
    }

    fn visit_property_key(&mut self, it: &mut PropertyKey<'a>) {
        let computed = std::mem::replace(&mut self.computed_key, false);
        if computed || !matches!(it, PropertyKey::NumericLiteral(_)) {
            walk_mut::walk_property_key(self, it);
        }
    }

    fn visit_object_property(&mut self, it: &mut ObjectProperty<'a>) {
        self.computed_key = it.computed;
        walk_mut::walk_object_property(self, it);
    }

    fn visit_method_definition(&mut self, it: &mut MethodDefinition<'a>) {
        self.computed_key = it.computed;
        walk_mut::walk_method_definition(self, it);
    }

    fn visit_property_definition(&mut self, it: &mut PropertyDefinition<'a>) {
        self.computed_key = it.computed;
        walk_mut::walk_property_definition(self, it);
    }

    fn visit_accessor_property(&mut self, it: &mut AccessorProperty<'a>) {
        self.computed_key = it.computed;
        walk_mut::walk_accessor_property(self, it);
    }

    fn visit_binding_property(&mut self, it: &mut BindingProperty<'a>) {
        self.computed_key = it.computed;
        walk_mut::walk_binding_property(self, it);
    }
}

pub fn rewritten<'a>(program: &Program<'_>, allocator: &'a Allocator) -> Program<'a> {
    let mut copy = program.clone_in(allocator);
    let mut rewrite = Rewrite {
        builder: AstBuilder::new(allocator),
        computed_key: false,
    };
    rewrite.visit_program(&mut copy);
    copy
}
