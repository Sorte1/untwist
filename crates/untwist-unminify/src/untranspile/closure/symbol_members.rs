use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::symbol::SymbolId;
use untwist_core::ast_util::global::is_global_reference;
use untwist_core::pass::Cx;

use super::chain::resolves_to;
use super::namespace::is_function;
use super::walk::Walk;

const WELL_KNOWN: [&str; 2] = ["iterator", "asyncIterator"];

fn is_plain_property(property: &ObjectPropertyKind<'_>, scoping: &Scoping) -> bool {
    let ObjectPropertyKind::ObjectProperty(property) = property else {
        return false;
    };
    let named = !property.computed
        && matches!(&property.key, PropertyKey::StaticIdentifier(key)
            if key.name.as_str() != "__proto__");
    let symbol = property.computed
        && property
            .key
            .as_expression()
            .is_some_and(|key| is_symbol(key, scoping));
    property.kind == PropertyKind::Init && (named || symbol)
}

fn is_symbol(key: &Expression<'_>, scoping: &Scoping) -> bool {
    let Expression::StaticMemberExpression(member) = key.without_parentheses() else {
        return false;
    };
    !member.optional
        && WELL_KNOWN.contains(&member.property.name.as_str())
        && matches!(member.object.without_parentheses(), Expression::Identifier(root)
            if root.name.as_str() == "Symbol" && is_global_reference(scoping, root))
}

fn object_binding(statement: &Statement<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    let BindingPattern::BindingIdentifier(id) = &declarator.id else {
        return None;
    };
    let Expression::ObjectExpression(object) = declarator.init.as_ref()? else {
        return None;
    };
    object
        .properties
        .iter()
        .all(|property| is_plain_property(property, scoping))
        .then(|| id.symbol_id.get())
        .flatten()
}

fn is_member_of(statement: &Statement<'_>, object: SymbolId, scoping: &Scoping) -> bool {
    let Statement::ExpressionStatement(statement) = statement else {
        return false;
    };
    let Expression::AssignmentExpression(assign) = &statement.expression else {
        return false;
    };
    let AssignmentTarget::ComputedMemberExpression(member) = &assign.left else {
        return false;
    };
    let own = matches!(&member.object, Expression::Identifier(id)
        if resolves_to(id, object, scoping));
    if assign.operator != AssignmentOperator::Assign
        || member.optional
        || !own
        || !is_symbol(&member.expression, scoping)
        || !is_function(&assign.right)
    {
        return false;
    }
    let mut walk = Walk::symbols(scoping);
    walk.visit_expression(&assign.right);
    !walk.found.contains(&object)
}

fn member_property<'a>(
    statement: &mut Statement<'a>,
    cx: &Cx<'a, '_>,
) -> Option<ObjectPropertyKind<'a>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = &mut statement.expression else {
        return None;
    };
    let AssignmentTarget::ComputedMemberExpression(member) = &mut assign.left else {
        return None;
    };
    let key = member.expression.take_in(cx);
    let value = cx.unnamed_value(assign.right.take_in(cx));
    Some(ObjectPropertyKind::new_object_property(
        SPAN,
        PropertyKind::Init,
        PropertyKey::from(key),
        value,
        false,
        false,
        true,
        cx,
    ))
}

fn object_of<'k, 'a>(statement: &'k mut Statement<'a>) -> Option<&'k mut ObjectExpression<'a>> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    match declaration.declarations.first_mut()?.init.as_mut()? {
        Expression::ObjectExpression(object) => Some(object),
        _ => None,
    }
}

struct Merge<'c, 'a, 'x> {
    cx: &'c Cx<'a, 'x>,
    changes: usize,
}

impl<'a> Merge<'_, 'a, '_> {
    fn list(&mut self, statements: &mut AVec<'a, Statement<'a>>) {
        let scoping = self.cx.scoping();
        let holds_member = statements.windows(2).any(|pair| {
            object_binding(&pair[0], scoping)
                .is_some_and(|object| is_member_of(&pair[1], object, scoping))
        });
        if !holds_member {
            return;
        }
        let old = statements.take_in(self.cx);
        for mut statement in old {
            let object = statements
                .last()
                .and_then(|last| object_binding(last, scoping))
                .filter(|object| is_member_of(&statement, *object, scoping));
            let target = match object {
                Some(_) => statements.last_mut().and_then(object_of),
                None => None,
            };
            let Some(target) = target else {
                statements.push(statement);
                continue;
            };
            if let Some(property) = member_property(&mut statement, self.cx) {
                target.properties.push(property);
                self.changes += 1;
            }
        }
    }
}

impl<'a> VisitMut<'a> for Merge<'_, 'a, '_> {
    fn visit_statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        walk_mut::walk_statements(self, it);
        self.list(it);
    }
}

pub fn merge<'a>(program: &mut Program<'a>, cx: &Cx<'a, '_>) -> usize {
    let mut merge = Merge { cx, changes: 0 };
    merge.visit_program(program);
    merge.changes
}
