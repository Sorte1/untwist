use oxc_allocator::{CloneIn, GetAllocator, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::symbol::SymbolId;

use untwist_core::pass::Cx;

use super::gen_roles::Roles;
use super::gen_shapes::Method;

struct Normal<'r, 'c, 'a, 'x> {
    roles: &'r Roles,
    ctx: SymbolId,
    cx: &'c Cx<'a, 'x>,
    failed: bool,
}

fn is_ctx(expression: &Expression<'_>, ctx: SymbolId, scoping: &Scoping) -> bool {
    super::super::identify::resolved(expression, scoping) == Some(ctx)
}

impl<'a> Normal<'_, '_, 'a, '_> {
    fn scoping(&self) -> &Scoping {
        self.cx.scoping()
    }

    fn name(&self, text: &str) -> IdentifierName<'a> {
        let text: &'a str = GetAllocator::allocator(self.cx).alloc_str(text);
        IdentifierName::new(SPAN, text, self.cx)
    }

    fn method_call(&mut self, call: &mut CallExpression<'a>) -> bool {
        let Expression::StaticMemberExpression(member) = call.callee.without_parentheses_mut()
        else {
            return false;
        };
        if !is_ctx(&member.object, self.ctx, self.cx.scoping()) {
            return false;
        }
        match self.roles.methods.get(member.property.name.as_str()) {
            Some(method) if !call.optional && !member.optional => {
                member.property = self.name(method.canonical());
            }
            _ => self.failed = true,
        }
        true
    }

    fn field(&mut self, expression: &Expression<'a>) -> Option<Expression<'a>> {
        let Expression::StaticMemberExpression(member) = expression else {
            return None;
        };
        if !is_ctx(&member.object, self.ctx, self.scoping()) {
            return None;
        }
        let name = member.property.name.as_str();
        let method = if name == self.roles.address {
            Method::GetAddress
        } else if name == self.roles.received {
            Method::GetReceived
        } else {
            self.failed = true;
            return None;
        };
        if member.optional {
            self.failed = true;
            return None;
        }
        let allocator = GetAllocator::allocator(self.cx);
        let object = member.object.clone_in_with_semantic_ids(allocator);
        let callee = Expression::StaticMemberExpression(StaticMemberExpression::boxed(
            SPAN,
            object,
            self.name(method.canonical()),
            false,
            self.cx,
        ));
        Some(Expression::new_call_expression(
            SPAN,
            callee,
            None,
            AVec::new_in(self.cx),
            false,
            self.cx,
        ))
    }
}

impl<'a> VisitMut<'a> for Normal<'_, '_, 'a, '_> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if let Expression::CallExpression(call) = it {
            if self.method_call(call) {
                for argument in call.arguments.iter_mut() {
                    self.visit_argument(argument);
                }
                return;
            }
        }
        if let Some(read) = self.field(it) {
            *it = read;
            return;
        }
        if let Expression::ComputedMemberExpression(member) = it {
            if is_ctx(&member.object, self.ctx, self.scoping()) {
                self.failed = true;
                return;
            }
        }
        walk_mut::walk_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &mut UnaryExpression<'a>) {
        let member_of_ctx = it
            .argument
            .get_member_expr()
            .is_some_and(|member| is_ctx(member.object(), self.ctx, self.scoping()));
        if it.operator == UnaryOperator::Delete && member_of_ctx {
            self.failed = true;
            return;
        }
        walk_mut::walk_unary_expression(self, it);
    }
}

pub fn normalized<'a>(
    statements: &[Statement<'a>],
    ctx: SymbolId,
    roles: &Roles,
    cx: &Cx<'a, '_>,
) -> Option<AVec<'a, Statement<'a>>> {
    let allocator = GetAllocator::allocator(cx);
    let mut copy = AVec::from_iter_in(
        statements
            .iter()
            .map(|statement| statement.clone_in_with_semantic_ids(allocator)),
        cx,
    );
    let mut normal = Normal {
        roles,
        ctx,
        cx,
        failed: false,
    };
    for statement in copy.iter_mut() {
        normal.visit_statement(statement);
    }
    (!normal.failed).then_some(copy)
}
