use oxc_allocator::{Allocator, TakeIn, Vec as ArenaVec};
use oxc_ast::ast::{
    CallExpression, Expression, JSXExpression, MemberExpression, ObjectProperty, Program,
    PropertyKey,
};
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk_js_mut, VisitJsMut};

struct AsReparsed<'a> {
    alloc: &'a Allocator,
    readable: bool,
}

fn is_sequence(expr: &Expression<'_>) -> bool {
    matches!(expr, Expression::SequenceExpression(_))
}

fn is_bare_jsx(expr: &Expression<'_>) -> bool {
    matches!(expr, Expression::JSXElement(_) | Expression::JSXFragment(_))
}

impl<'a> AsReparsed<'a> {
    fn settle_sequence(&self, expr: &mut Expression<'a>) {
        let Expression::SequenceExpression(sequence) = expr else {
            return;
        };
        if sequence.expressions.iter().any(is_sequence) {
            let builder = AstBuilder::new(self.alloc);
            let parts = sequence.expressions.take_in(&builder);
            let mut flat = ArenaVec::with_capacity_in(parts.len() + 1, &builder);
            for part in parts {
                match part {
                    Expression::SequenceExpression(inner) => {
                        flat.extend(inner.unbox().expressions);
                    }
                    other => flat.push(other),
                }
            }
            sequence.expressions = flat;
        }
        if sequence.expressions.len() == 1 {
            if let Some(only) = sequence.expressions.pop() {
                *expr = only;
            }
        }
    }
}

impl<'a> VisitJsMut<'a> for AsReparsed<'a> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        walk_js_mut::walk_expression(self, it);
        self.settle_sequence(it);
    }

    fn visit_jsx_expression(&mut self, it: &mut JSXExpression<'a>) {
        walk_js_mut::walk_jsx_expression(self, it);
        self.readable &= !it.as_expression().is_some_and(is_sequence);
    }

    fn visit_member_expression(&mut self, it: &mut MemberExpression<'a>) {
        walk_js_mut::walk_member_expression(self, it);
        self.readable &= !is_bare_jsx(it.object());
    }

    fn visit_call_expression(&mut self, it: &mut CallExpression<'a>) {
        walk_js_mut::walk_call_expression(self, it);
        self.readable &= !is_bare_jsx(&it.callee);
    }

    fn visit_object_property(&mut self, it: &mut ObjectProperty<'a>) {
        walk_js_mut::walk_object_property(self, it);
        it.computed |= matches!(
            &it.key,
            PropertyKey::NumericLiteral(number)
                if number.value.is_sign_negative() || !number.value.is_finite()
        );
    }
}

pub fn read_as_reparsed<'a>(alloc: &'a Allocator, program: &mut Program<'a>) -> bool {
    let mut settle = AsReparsed {
        alloc,
        readable: true,
    };
    settle.visit_program(program);
    settle.readable
}
