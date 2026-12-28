use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::{AssignmentOperator, LogicalOperator};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::trust::{is_exports, is_exports_definition, GLOBAL_OBJECTS, PROTOTYPE};

const MODULE_NAMES: [&str; 2] = ["exports", "module"];
const CODE_BUILDERS: [&str; 2] = ["eval", "Function"];
const CONSTRUCTOR: &str = "constructor";
const CLASS_NAME: &str = "name";
const WRAPPER_ARGUMENTS: &str = "arguments";

#[derive(Clone, Copy)]
pub enum Unit<'k, 'a> {
    Function(&'k Function<'a>),
    Declarator(&'k VariableDeclarator<'a>),
    Statement(&'k Statement<'a>),
}

#[derive(Default)]
pub struct Seen<'a> {
    pub symbols: FxHashSet<SymbolId>,
    pub words: FxHashSet<&'a str>,
    pub global_escapes: bool,
    pub this_escapes: bool,
    pub exports_escape: bool,
    pub unresolved: bool,
    keeps_words: bool,
}

impl<'a> Seen<'a> {
    pub fn with_words(keeps_words: bool) -> Self {
        Self {
            keeps_words,
            ..Self::default()
        }
    }

    pub fn walk(&mut self, unit: Unit<'_, 'a>, scoping: &Scoping) {
        let mut walk = Walk {
            seen: self,
            scoping,
            own_this: 0,
        };
        match unit {
            Unit::Function(function) => walk.visit_function(function, ScopeFlags::Function),
            Unit::Declarator(declarator) => match own_name_or(declarator) {
                Some(right) => walk.visit_expression(right),
                None => walk.visit_variable_declarator(declarator),
            },
            Unit::Statement(statement) => walk.visit_statement(statement),
        }
    }

    pub fn name(&mut self, id: &IdentifierReference<'a>, scoping: &Scoping) {
        let Some(reference) = id.reference_id.get() else {
            self.unresolved = true;
            return;
        };
        if let Some(symbol) = scoping.get_reference(reference).symbol_id() {
            self.symbols.insert(symbol);
            return;
        }
        let name = id.name.as_str();
        self.global_escapes |= hands_out_code_or_globals(name);
        self.exports_escape |= MODULE_NAMES.contains(&name);
    }

    fn read(&mut self, text: &'a str) {
        if !self.keeps_words {
            return;
        }
        self.global_escapes |= text.contains('\\') || text == CONSTRUCTOR;
        self.words
            .extend(text.split(is_outside_names).filter(|word| !word.is_empty()));
    }
}

fn is_outside_names(character: char) -> bool {
    !(character.is_alphanumeric() || matches!(character, '_' | '$'))
}

struct Walk<'w, 'a, 's> {
    seen: &'w mut Seen<'a>,
    scoping: &'s Scoping,
    own_this: u32,
}

fn is_this(expression: &Expression<'_>) -> bool {
    matches!(
        expression.without_parentheses(),
        Expression::ThisExpression(_)
    )
}

fn asked_of_this<'k, 'a>(
    logical: &'k LogicalExpression<'a>,
) -> Option<&'k StaticMemberExpression<'a>> {
    let Expression::StaticMemberExpression(member) = logical.right.without_parentheses() else {
        return None;
    };
    let asks = logical.operator == LogicalOperator::And
        && is_this(&logical.left)
        && is_this(&member.object);
    asks.then_some(member)
}

fn own_name_or<'k, 'a>(declarator: &'k VariableDeclarator<'a>) -> Option<&'k Expression<'a>> {
    let BindingPattern::BindingIdentifier(id) = &declarator.id else {
        return None;
    };
    let Expression::LogicalExpression(either) = declarator.init.as_ref()?.without_parentheses()
    else {
        return None;
    };
    let Expression::LogicalExpression(left) = either.left.without_parentheses() else {
        return None;
    };
    let name = asked_of_this(left)?.property.name.as_str();
    let is_own = either.operator == LogicalOperator::Or
        && name == id.name.as_str()
        && !hands_out_code_or_globals(name);
    is_own.then_some(&either.right)
}

fn hands_out_code_or_globals(name: &str) -> bool {
    GLOBAL_OBJECTS.contains(&name) || CODE_BUILDERS.contains(&name)
}

fn class_named_by<'k, 'a>(
    member: &'k StaticMemberExpression<'a>,
) -> Option<&'k StaticMemberExpression<'a>> {
    if member.property.name.as_str() != CLASS_NAME {
        return None;
    }
    match member.object.without_parentheses() {
        Expression::StaticMemberExpression(class)
            if class.property.name.as_str() == CONSTRUCTOR =>
        {
            Some(class)
        }
        _ => None,
    }
}

impl Walk<'_, '_, '_> {
    fn is_plain_global(&self, expression: &Expression<'_>) -> bool {
        let Expression::Identifier(id) = expression.without_parentheses() else {
            return false;
        };
        GLOBAL_OBJECTS.contains(&id.name.as_str())
            && id.reference_id.get().is_some_and(|reference| {
                self.scoping.get_reference(reference).symbol_id().is_none()
            })
    }
}

impl<'a> Walk<'_, 'a, '_> {
    fn member(&mut self, it: &StaticMemberExpression<'a>) {
        let name = it.property.name.as_str();
        if self.seen.keeps_words {
            self.seen.words.insert(name);
        }
        let is_named_member = !hands_out_code_or_globals(name)
            && (self.is_plain_global(&it.object) || (self.own_this > 0 && is_this(&it.object)));
        if !is_named_member {
            self.visit_expression(&it.object);
        }
    }
}

impl<'a> VisitJs<'a> for Walk<'_, 'a, '_> {
    untwist_core::hooks!(
        visit_function,
        visit_class,
        visit_identifier_reference,
        visit_this_expression,
        visit_logical_expression,
        visit_assignment_expression,
        visit_call_expression,
        visit_static_member_expression,
        visit_binding_property,
        visit_assignment_target_property_property,
        visit_string_literal,
        visit_template_element
    );

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.own_this += 1;
        walk_js::walk_function(self, it, flags);
        self.own_this -= 1;
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.own_this += 1;
        walk_js::walk_class(self, it);
        self.own_this -= 1;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.seen.name(it, self.scoping);
        self.seen.exports_escape |= self.own_this == 0 && it.name.as_str() == WRAPPER_ARGUMENTS;
    }

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        self.seen.this_escapes = true;
        self.seen.exports_escape |= self.own_this == 0;
    }

    fn visit_logical_expression(&mut self, it: &LogicalExpression<'a>) {
        match asked_of_this(it) {
            Some(member) => self.visit_static_member_expression(member),
            None => walk_js::walk_logical_expression(self, it),
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        match &it.left {
            AssignmentTarget::StaticMemberExpression(member)
                if it.operator == AssignmentOperator::Assign && is_exports(&member.object) =>
            {
                self.seen.exports_escape |= member.property.name.as_str() == PROTOTYPE;
                if self.seen.keeps_words {
                    self.seen.words.insert(member.property.name.as_str());
                }
                self.visit_expression(&it.right);
            }
            AssignmentTarget::StaticMemberExpression(member)
                if it.operator == AssignmentOperator::Assign =>
            {
                self.member(member);
                self.visit_expression(&it.right);
            }
            _ => walk_js::walk_assignment_expression(self, it),
        }
    }

    fn visit_binding_property(&mut self, it: &BindingProperty<'a>) {
        self.seen.global_escapes |= it.key.is_specific_static_name(CONSTRUCTOR);
        walk_js::walk_binding_property(self, it);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        it: &AssignmentTargetPropertyProperty<'a>,
    ) {
        self.seen.global_escapes |= it.name.is_specific_static_name(CONSTRUCTOR);
        walk_js::walk_assignment_target_property_property(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if !is_exports_definition(it) {
            walk_js::walk_call_expression(self, it);
            return;
        }
        self.visit_expression(&it.callee);
        for argument in it.arguments.iter().skip(1) {
            self.visit_argument(argument);
        }
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if let Some(class) = class_named_by(it) {
            self.visit_expression(&class.object);
            return;
        }
        self.seen.global_escapes |= it.property.name.as_str() == CONSTRUCTOR;
        self.member(it);
    }

    fn visit_string_literal(&mut self, it: &StringLiteral<'a>) {
        match it.value.as_str() {
            Some(text) => self.seen.read(text),
            None => self.seen.global_escapes = true,
        }
    }

    fn visit_template_element(&mut self, it: &TemplateElement<'a>) {
        self.seen.read(it.value.raw.as_str());
    }
}
