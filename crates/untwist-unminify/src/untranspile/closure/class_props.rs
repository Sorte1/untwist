use oxc_allocator::{GetAllocator, TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_str::Ident;
use oxc_syntax::identifier::is_identifier_name;
use oxc_syntax::scope::ScopeFlags;
use untwist_core::pass::Cx;

use super::class_shape::unresolved;
use super::class_super::{is_parent, Parent};
use super::classes::Plan;

pub fn key_of<'a>(key: &PropertyKey<'a>, cx: &Cx<'a, '_>) -> PropertyKey<'a> {
    let name = match key {
        PropertyKey::StaticIdentifier(id) => id.name.as_str(),
        PropertyKey::StringLiteral(literal) => literal.value.as_str().unwrap_or_default(),
        _ => "",
    };
    let text: &'a str = GetAllocator::allocator(cx).alloc_str(name);
    if is_identifier_name(text) {
        PropertyKey::new_static_identifier(SPAN, Ident::from(text), cx)
    } else {
        PropertyKey::new_string_literal(SPAN, text, None, cx)
    }
}

fn super_member<'a>(key: &str, cx: &Cx<'a, '_>) -> Expression<'a> {
    let object = Expression::new_super(SPAN, cx);
    let text: &'a str = GetAllocator::allocator(cx).alloc_str(key);
    if is_identifier_name(text) {
        let name = IdentifierName::new(SPAN, text, cx);
        Expression::StaticMemberExpression(StaticMemberExpression::boxed(
            SPAN, object, name, false, cx,
        ))
    } else {
        let literal = Expression::new_string_literal(SPAN, text, None, cx);
        Expression::ComputedMemberExpression(ComputedMemberExpression::boxed(
            SPAN, object, literal, false, cx,
        ))
    }
}

struct Home<'p, 's> {
    parent: &'p Parent,
    is_static: bool,
    scoping: &'s Scoping,
}

impl Home<'_, '_> {
    fn is_home(&self, expression: &Expression<'_>) -> bool {
        if self.is_static {
            return is_parent(expression, self.parent, self.scoping);
        }
        matches!(expression.without_parentheses(),
            Expression::StaticMemberExpression(member)
                if !member.optional
                    && member.property.name.as_str() == "prototype"
                    && is_parent(&member.object, self.parent, self.scoping))
    }

    fn method_call(&self, call: &CallExpression<'_>) -> Option<String> {
        let Expression::StaticMemberExpression(callee) = call.callee.without_parentheses() else {
            return None;
        };
        let Expression::StaticMemberExpression(method) = callee.object.without_parentheses() else {
            return None;
        };
        let fits = !call.optional
            && !callee.optional
            && !method.optional
            && callee.property.name.as_str() == "call"
            && matches!(call.arguments.first(), Some(Argument::ThisExpression(_)))
            && self.is_home(&method.object);
        fits.then(|| method.property.name.to_string())
    }

    fn reflect_get(&self, call: &CallExpression<'_>) -> Option<String> {
        let Expression::StaticMemberExpression(callee) = call.callee.without_parentheses() else {
            return None;
        };
        let reflect = matches!(callee.object.without_parentheses(),
            Expression::Identifier(id) if id.name.as_str() == "Reflect" && unresolved(id, self.scoping));
        if call.optional || callee.optional || !reflect || callee.property.name.as_str() != "get" {
            return None;
        }
        match call.arguments.as_slice() {
            [target, Argument::StringLiteral(key), Argument::ThisExpression(_)] => target
                .as_expression()
                .is_some_and(|target| self.is_home(target))
                .then(|| key.value.as_str().map(str::to_string))
                .flatten(),
            _ => None,
        }
    }
}

struct Supers<'h, 'p, 's, 'x, 'a, 'c> {
    home: &'h Home<'p, 's>,
    depth: u32,
    cx: &'x Cx<'a, 'c>,
}

impl<'a> VisitMut<'a> for Supers<'_, '_, '_, '_, 'a, '_> {
    fn visit_function(&mut self, it: &mut Function<'a>, flags: ScopeFlags) {
        self.depth += 1;
        walk_mut::walk_function(self, it, flags);
        self.depth -= 1;
    }

    fn visit_class(&mut self, _it: &mut Class<'a>) {}

    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        walk_mut::walk_expression(self, it);
        if self.depth > 1 {
            return;
        }
        let Expression::CallExpression(call) = it else {
            return;
        };
        if let Some(key) = self.home.reflect_get(call) {
            *it = super_member(&key, self.cx);
            return;
        }
        let Some(key) = self.home.method_call(call) else {
            return;
        };
        let mut arguments = call.arguments.take_in(self.cx);
        arguments.remove(0);
        let callee = super_member(&key, self.cx);
        *it = Expression::new_call_expression(SPAN, callee, None, arguments, false, self.cx);
    }
}

pub fn supers<'a>(body: &mut AVec<'a, ClassElement<'a>>, plan: &Plan, cx: &Cx<'a, '_>) {
    let Some(parent) = plan.parent.as_ref() else {
        return;
    };
    for element in body.iter_mut() {
        let ClassElement::MethodDefinition(method) = element else {
            continue;
        };
        let home = Home {
            parent,
            is_static: method.r#static,
            scoping: cx.scoping(),
        };
        let mut supers = Supers {
            home: &home,
            depth: 0,
            cx,
        };
        supers.visit_function(&mut method.value, ScopeFlags::Function);
    }
}
