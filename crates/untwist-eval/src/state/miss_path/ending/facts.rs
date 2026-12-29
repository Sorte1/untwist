use oxc_ast::ast::{
    ArrowFunctionBody, ArrowFunctionExpression, AssignmentExpression, AssignmentTarget,
    BindingIdentifier, BindingPattern, CallExpression, Class, Declaration, Expression, Function,
    SimpleAssignmentTarget, Statement, VariableDeclaration, VariableDeclarationKind,
    VariableDeclarator,
};
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, UnaryOperator};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::visit_js::{walk_js, VisitJs};

use super::written_name;
use crate::stack;

const TEXT_FUNCTIONS: [&str; 6] = [
    "String",
    "decodeURIComponent",
    "encodeURIComponent",
    "decodeURI",
    "encodeURI",
    "unescape",
];
const TEXT_METHODS: [&str; 8] = [
    "replace",
    "slice",
    "substring",
    "substr",
    "charAt",
    "toString",
    "toLowerCase",
    "trim",
];
const FROM_CODES: [&str; 2] = ["fromCharCode", "fromCodePoint"];

#[derive(Clone)]
enum Text<'a> {
    Always,
    When(&'a str),
    Unproven,
}

impl<'a> Text<'a> {
    fn of(expr: &Expression<'a>) -> Self {
        match expr.without_parentheses() {
            Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => Text::Always,
            Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::Typeof => {
                Text::Always
            }
            Expression::Identifier(id) => Text::When(id.name.as_str()),
            Expression::BinaryExpression(both) if both.operator == BinaryOperator::Addition => {
                Text::joined(&both.left, &both.right)
            }
            Expression::CallExpression(call) => Text::returned(call),
            _ => Text::Unproven,
        }
    }

    fn joined(left: &Expression<'a>, right: &Expression<'a>) -> Self {
        let mut found = Text::Unproven;
        stack::maybe_grow_dyn(&mut || {
            found = match (Text::of(left), Text::of(right)) {
                (Text::Always, _) | (_, Text::Always) => Text::Always,
                (Text::When(name), _) | (_, Text::When(name)) => Text::When(name),
                _ => Text::Unproven,
            };
        });
        found
    }

    fn returned(call: &CallExpression<'a>) -> Self {
        if let Expression::Identifier(id) = call.callee.without_parentheses() {
            return match TEXT_FUNCTIONS.contains(&id.name.as_str()) {
                true => Text::Always,
                false => Text::Unproven,
            };
        }
        let Some(member) = call.callee.without_parentheses().as_member_expression() else {
            return Text::Unproven;
        };
        let Some(key) = member.static_property_name().and_then(|key| key.as_str()) else {
            return Text::Unproven;
        };
        let object = member.object().without_parentheses();
        let on_string = matches!(object, Expression::Identifier(id) if id.name == "String");
        if on_string && FROM_CODES.contains(&key) {
            return Text::Always;
        }
        let mut found = Text::Unproven;
        if TEXT_METHODS.contains(&key) {
            stack::maybe_grow_dyn(&mut || found = Text::of(object));
        }
        found
    }
}

#[derive(Default)]
pub(super) struct Facts<'a> {
    owned: FxHashSet<&'a str>,
    inside: FxHashSet<&'a str>,
    values: FxHashMap<&'a str, Vec<Text<'a>>>,
    depth: usize,
}

impl<'a> Facts<'a> {
    pub(super) fn of_function(function: &Function<'a>) -> Self {
        let mut facts = Self::default();
        if let Some(body) = &function.body {
            facts.own_lexical(&body.statements);
        }
        walk_js::walk_function(&mut facts, function, ScopeFlags::Function);
        facts
    }

    pub(super) fn of_arrow(function: &ArrowFunctionExpression<'a>) -> Self {
        let mut facts = Self::default();
        if let ArrowFunctionBody::FunctionBody(body) = &function.body {
            facts.own_lexical(&body.statements);
        }
        walk_js::walk_arrow_function_expression(&mut facts, function);
        facts
    }

    pub(super) fn owns(&self, name: &str) -> bool {
        self.owned.contains(name)
    }

    pub(super) fn is_written_inside(&self, name: &str) -> bool {
        self.inside.contains(name)
    }

    pub(super) fn is_text(&self, name: &str) -> bool {
        self.proven(name, &mut FxHashSet::default())
    }

    fn proven(&self, name: &str, asked: &mut FxHashSet<String>) -> bool {
        if !self.owns(name) || self.is_written_inside(name) || !asked.insert(name.to_string()) {
            return false;
        }
        let mut all = false;
        stack::maybe_grow_dyn(&mut || {
            all = self.values.get(name).is_some_and(|values| {
                values.iter().all(|value| match value {
                    Text::Always => true,
                    Text::When(other) => self.proven(other, asked),
                    Text::Unproven => false,
                })
            });
        });
        all
    }

    fn own_lexical(&mut self, statements: &[Statement<'a>]) {
        for statement in statements {
            let Some(Declaration::VariableDeclaration(declaration)) = statement.as_declaration()
            else {
                continue;
            };
            self.own(declaration);
        }
    }

    fn own(&mut self, declaration: &VariableDeclaration<'a>) {
        for declarator in &declaration.declarations {
            if let BindingPattern::BindingIdentifier(id) = &declarator.id {
                self.owned.insert(id.name.as_str());
            }
        }
    }

    fn written(&mut self, name: &'a str, value: Text<'a>) {
        if self.depth > 0 {
            self.inside.insert(name);
        } else {
            self.values.entry(name).or_default().push(value);
        }
    }

    fn nested(&mut self, body: impl FnOnce(&mut Self)) {
        self.depth += 1;
        body(self);
        self.depth -= 1;
    }
}

impl<'a> VisitJs<'a> for Facts<'a> {
    untwist_core::hooks!(
        visit_statement,
        visit_expression,
        visit_assignment_target,
        visit_binding_pattern,
        visit_binding_identifier,
        visit_variable_declaration,
        visit_variable_declarator,
        visit_assignment_expression,
        visit_simple_assignment_target,
        visit_function,
        visit_arrow_function_expression,
        visit_class
    );

    fn visit_statement(&mut self, it: &Statement<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_statement(self, it));
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_expression(self, it));
    }

    fn visit_assignment_target(&mut self, it: &AssignmentTarget<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_assignment_target(self, it));
    }

    fn visit_binding_pattern(&mut self, it: &BindingPattern<'a>) {
        stack::maybe_grow_dyn(&mut || walk_js::walk_binding_pattern(self, it));
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.written(it.name.as_str(), Text::Unproven);
    }

    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if self.depth == 0 && it.kind == VariableDeclarationKind::Var {
            self.own(it);
        }
        walk_js::walk_variable_declaration(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        match (&it.id, &it.init) {
            (BindingPattern::BindingIdentifier(id), Some(init)) => {
                self.written(id.name.as_str(), Text::of(init));
                self.visit_expression(init);
            }
            _ => walk_js::walk_variable_declarator(self, it),
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.left else {
            walk_js::walk_assignment_expression(self, it);
            return;
        };
        let value = match it.operator {
            AssignmentOperator::Assign => Text::of(&it.right),
            AssignmentOperator::Addition => Text::Always,
            _ => Text::Unproven,
        };
        self.written(id.name.as_str(), value);
        self.visit_expression(&it.right);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let Some(name) = written_name(it) {
            self.written(name, Text::Unproven);
        }
        walk_js::walk_simple_assignment_target(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if let Some(id) = &it.id {
            self.written(id.name.as_str(), Text::Unproven);
        }
        self.nested(|facts| walk_js::walk_function(facts, it, flags));
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.nested(|facts| walk_js::walk_arrow_function_expression(facts, it));
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        if let Some(id) = &it.id {
            self.written(id.name.as_str(), Text::Unproven);
        }
        self.nested(|facts| walk_js::walk_class(facts, it));
    }
}
