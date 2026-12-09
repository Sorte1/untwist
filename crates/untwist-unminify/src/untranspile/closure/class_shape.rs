use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;

use super::super::class_members::{key_allowed, key_is_pure, static_key_name};
use super::chain::resolves_to;
use super::global::{is_site, GLOBAL};
use super::iterate::unsequenced;
use super::runtime::{Key, Runtime};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Member {
    Inherits,
    Method { is_static: bool },
    Accessors { is_static: bool },
}

#[derive(Default)]
pub struct Names {
    pub methods: Vec<(bool, Option<String>)>,
    pub accessors: Vec<(bool, String)>,
}

impl Names {
    pub fn clash(&self, accessors: &[(bool, String)]) -> bool {
        self.methods.iter().any(|(is_static, name)| {
            accessors.iter().any(|(accessor_static, accessor)| {
                is_static == accessor_static && name.as_ref().is_none_or(|name| name == accessor)
            })
        })
    }
}

pub struct Shapes<'r, 's> {
    pub runtime: &'r Runtime,
    pub inherits: &'r Key,
    pub global: Option<&'r Key>,
    pub scoping: &'s Scoping,
}

pub fn is_symbol(expression: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(),
        Expression::Identifier(id) if resolves_to(id, symbol, scoping))
}

pub fn unresolved(id: &IdentifierReference<'_>, scoping: &Scoping) -> bool {
    id.reference_id
        .get()
        .is_none_or(|reference| scoping.get_reference(reference).symbol_id().is_none())
}

pub fn global_named(expression: &Expression<'_>, name: &str, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(),
        Expression::Identifier(id) if id.name.as_str() == name && unresolved(id, scoping))
}

pub fn is_prototype_of(expression: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(),
        Expression::StaticMemberExpression(member)
            if !member.optional
                && member.property.name.as_str() == "prototype"
                && is_symbol(&member.object, symbol, scoping))
}

pub fn plain_function<'k, 'a>(expression: &'k Expression<'a>) -> Option<&'k Function<'a>> {
    match expression.without_parentheses() {
        Expression::FunctionExpression(function)
            if !function.generator && !function.r#async && function.body.is_some() =>
        {
            Some(function)
        }
        _ => None,
    }
}

pub fn anonymous(function: &Function<'_>, scoping: &Scoping) -> bool {
    function.id.as_ref().is_none_or(|id| {
        id.symbol_id
            .get()
            .is_some_and(|symbol| scoping.get_resolved_reference_ids(symbol).is_empty())
    })
}

pub fn is_true(expression: &Expression<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::BooleanLiteral(literal) => literal.value,
        Expression::UnaryExpression(unary) => {
            unary.operator == UnaryOperator::LogicalNot
                && matches!(unary.argument.without_parentheses(),
                    Expression::NumericLiteral(number) if number.value == 0.0)
        }
        _ => false,
    }
}

fn target_kind(object: &Expression<'_>, symbol: SymbolId, scoping: &Scoping) -> Option<bool> {
    if is_prototype_of(object, symbol, scoping) {
        Some(false)
    } else if is_symbol(object, symbol, scoping) {
        Some(true)
    } else {
        None
    }
}

fn name_allowed(name: &str, is_static: bool) -> bool {
    let refused: &[&str] = if is_static {
        &[
            "prototype",
            "name",
            "length",
            "caller",
            "arguments",
            "__proto__",
        ]
    } else {
        &["constructor", "__proto__"]
    };
    !refused.contains(&name)
}

fn key_fits(key: &Expression<'_>, is_static: bool, scoping: &Scoping) -> bool {
    key_is_pure(key, scoping)
        && key_allowed(key, is_static)
        && static_key_name(key) != Some("__proto__")
}

fn method_of(
    assign: &AssignmentExpression<'_>,
    symbol: SymbolId,
    scoping: &Scoping,
) -> Option<Member> {
    if assign.operator != AssignmentOperator::Assign {
        return None;
    }
    let (is_static, name_ok) = match &assign.left {
        AssignmentTarget::StaticMemberExpression(member) if !member.optional => {
            let is_static = target_kind(&member.object, symbol, scoping)?;
            (
                is_static,
                name_allowed(member.property.name.as_str(), is_static),
            )
        }
        AssignmentTarget::ComputedMemberExpression(member) if !member.optional => {
            let is_static = target_kind(&member.object, symbol, scoping)?;
            (is_static, key_fits(&member.expression, is_static, scoping))
        }
        _ => return None,
    };
    let function = plain_function(&assign.right)?;
    (name_ok && anonymous(function, scoping)).then_some(Member::Method { is_static })
}

fn property_name<'k>(property: &'k ObjectProperty<'_>) -> Option<&'k str> {
    if property.computed || property.shorthand || property.method {
        return None;
    }
    if property.kind != PropertyKind::Init {
        return None;
    }
    match &property.key {
        PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
        PropertyKey::StringLiteral(literal) => literal.value.as_str(),
        _ => None,
    }
}

fn accessor_fits(function: &Function<'_>, setter: bool, scoping: &Scoping) -> bool {
    let params = &function.params;
    let count_ok = if setter {
        params.items.len() == 1 && params.items[0].initializer.is_none()
    } else {
        params.items.is_empty()
    };
    count_ok && params.rest.is_none() && anonymous(function, scoping)
}

fn descriptor_fits(value: &Expression<'_>, scoping: &Scoping) -> bool {
    let Expression::ObjectExpression(object) = value.without_parentheses() else {
        return false;
    };
    let mut flags = 0;
    let mut accessors = 0;
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return false;
        };
        let ok = match property_name(property) {
            Some("configurable" | "enumerable") if is_true(&property.value) => {
                flags += 1;
                true
            }
            Some(slot @ ("get" | "set")) => {
                accessors += 1;
                plain_function(&property.value)
                    .is_some_and(|function| accessor_fits(function, slot == "set", scoping))
            }
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    flags == 2 && (1..=2).contains(&accessors) && object.properties.len() == 2 + accessors
}

fn descriptors_fit(map: &ObjectExpression<'_>, is_static: bool, scoping: &Scoping) -> bool {
    !map.properties.is_empty()
        && map.properties.iter().all(|property| {
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                return false;
            };
            let name_ok = property_name(property)
                .is_some_and(|name| name != "__proto__" && name_allowed(name, is_static));
            name_ok && descriptor_fits(&property.value, scoping)
        })
}

impl Shapes<'_, '_> {
    fn defines_properties(&self, callee: &Expression<'_>) -> bool {
        let Expression::StaticMemberExpression(define) = callee.without_parentheses() else {
            return false;
        };
        if define.optional || define.property.name.as_str() != "defineProperties" {
            return false;
        }
        let object = define.object.without_parentheses();
        if global_named(object, "Object", self.scoping) {
            return true;
        }
        let Expression::StaticMemberExpression(object) = object else {
            return false;
        };
        let root = object.object.without_parentheses();
        let global = global_named(root, GLOBAL, self.scoping)
            || self
                .global
                .is_some_and(|key| is_site(root, key, self.runtime, self.scoping));
        !object.optional && object.property.name.as_str() == "Object" && global
    }

    fn accessors_of(&self, call: &CallExpression<'_>, symbol: SymbolId) -> Option<Member> {
        if call.optional || !self.defines_properties(&call.callee) {
            return None;
        }
        let [Argument::ObjectExpression(map), ..] = &call.arguments.as_slice()[1..] else {
            return None;
        };
        if call.arguments.len() != 2 {
            return None;
        }
        let target = call.arguments[0].as_expression()?;
        let is_static = target_kind(target, symbol, self.scoping)?;
        descriptors_fit(map, is_static, self.scoping).then_some(Member::Accessors { is_static })
    }

    pub fn inherits_call<'k, 'a>(
        &self,
        statement: &'k Statement<'a>,
    ) -> Option<(&'k Expression<'a>, &'k Expression<'a>)> {
        let Statement::ExpressionStatement(statement) = statement else {
            return None;
        };
        let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
            return None;
        };
        let callee = unsequenced(&call.callee)?;
        if call.optional || !is_site(callee, self.inherits, self.runtime, self.scoping) {
            return None;
        }
        match call.arguments.as_slice() {
            [child @ Argument::Identifier(_), parent @ Argument::Identifier(_)] => {
                Some((child.as_expression()?, parent.as_expression()?))
            }
            _ => None,
        }
    }

    pub fn note_names(&self, statement: &Statement<'_>, member: Member, names: &mut Names) {
        let Statement::ExpressionStatement(statement) = statement else {
            return;
        };
        match (member, statement.expression.without_parentheses()) {
            (Member::Method { is_static }, Expression::AssignmentExpression(assign)) => {
                let name = match &assign.left {
                    AssignmentTarget::StaticMemberExpression(member) => {
                        Some(member.property.name.as_str().to_string())
                    }
                    AssignmentTarget::ComputedMemberExpression(member) => {
                        static_key_name(&member.expression).map(str::to_string)
                    }
                    _ => None,
                };
                names.methods.push((is_static, name));
            }
            (Member::Accessors { is_static }, Expression::CallExpression(call)) => {
                let Some(Argument::ObjectExpression(map)) = call.arguments.get(1) else {
                    return;
                };
                for property in &map.properties {
                    if let ObjectPropertyKind::ObjectProperty(property) = property {
                        if let Some(name) = property_name(property) {
                            names.accessors.push((is_static, name.to_string()));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub fn member(&self, statement: &Statement<'_>, symbol: SymbolId) -> Option<Member> {
        if let Some((child, _)) = self.inherits_call(statement) {
            return is_symbol(child, symbol, self.scoping).then_some(Member::Inherits);
        }
        let Statement::ExpressionStatement(statement) = statement else {
            return None;
        };
        match statement.expression.without_parentheses() {
            Expression::AssignmentExpression(assign) => method_of(assign, symbol, self.scoping),
            Expression::CallExpression(call) => self.accessors_of(call, symbol),
            _ => None,
        }
    }
}
