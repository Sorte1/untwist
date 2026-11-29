use oxc_ast::ast::*;
use oxc_syntax::operator::BinaryOperator;
use untwist_core::visit_js::VisitJs;

use super::flow::{Flow, Key, Params};
use super::scan::{Mode, Scan};

const OWN_NAME: &str = "__filename";
const REQUIRE: &str = "require";
const PROCESS: &str = "process";
const MODULE: &str = "module";
const ARGV: &str = "argv";
const URL: &str = "URL";
const HOST_FIELDS: [&str; 2] = ["filename", "url"];
const URL_FIELDS: [&str; 2] = ["href", "pathname"];
const SAME_PATH_CALLS: [&str; 9] = [
    "String",
    "fileURLToPath",
    "pathToFileURL",
    "normalize",
    "realpathSync",
    "realpath",
    "toNamespacedPath",
    "decodeURI",
    "decodeURIComponent",
];
const LAST_SEGMENT_CALLS: [&str; 3] = ["resolve", "join", "basename"];
const SAME_VALUE_METHODS: [&str; 3] = ["toString", "valueOf", "trim"];
const SELF_REFERENCE_PREFIXES: [char; 2] = ['?', '#'];
const SCRIPT_INDEX: u32 = 1;

fn whole(value: f64) -> Option<u32> {
    let rounded = value as u32;
    (f64::from(rounded) == value).then_some(rounded)
}

fn index_of(expression: &Expression<'_>) -> Option<u32> {
    match expression.without_parentheses() {
        Expression::NumericLiteral(number) => whole(number.value),
        _ => None,
    }
}

pub(super) fn callee_name<'k>(callee: &'k Expression<'_>) -> Option<&'k str> {
    match callee.without_parentheses() {
        Expression::Identifier(id) => Some(id.name.as_str()),
        Expression::StaticMemberExpression(member) => Some(member.property.name.as_str()),
        Expression::ComputedMemberExpression(member) => match &member.expression {
            Expression::StringLiteral(key) => key.value.as_str(),
            _ => None,
        },
        _ => None,
    }
}

fn member<'k, 'a>(expression: &'k Expression<'a>) -> Option<(&'k Expression<'a>, &'k str)> {
    match expression.without_parentheses() {
        Expression::StaticMemberExpression(member) => {
            Some((&member.object, member.property.name.as_str()))
        }
        Expression::ComputedMemberExpression(member) => match &member.expression {
            Expression::StringLiteral(key) => key.value.as_str().map(|key| (&member.object, key)),
            _ => None,
        },
        _ => None,
    }
}

fn text_of(expression: &Expression<'_>) -> Option<String> {
    match expression.without_parentheses() {
        Expression::StringLiteral(text) => text.value.as_str().map(str::to_string),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => template
            .quasis
            .iter()
            .map(|quasi| {
                quasi
                    .value
                    .cooked
                    .and_then(|cooked| cooked.as_str())
                    .map(str::to_string)
            })
            .collect(),
        _ => None,
    }
}

fn empty(expression: &Expression<'_>) -> bool {
    text_of(expression).is_some_and(|text| text.is_empty())
}

fn refers_to_itself(expression: &Expression<'_>) -> bool {
    text_of(expression)
        .is_some_and(|text| text.is_empty() || text.starts_with(SELF_REFERENCE_PREFIXES))
}

pub(super) struct Paths<'k, 'a, 's> {
    flow: &'k Flow<'a, 's>,
    params: Option<&'k Params<'a>>,
}

impl<'k, 'a, 's> Paths<'k, 'a, 's> {
    pub(super) fn new(flow: &'k Flow<'a, 's>, params: Option<&'k Params<'a>>) -> Self {
        Self { flow, params }
    }

    fn global(&self, expression: &Expression<'a>, name: &str) -> bool {
        matches!(
            expression.without_parentheses(),
            Expression::Identifier(id) if id.name == name && matches!(self.flow.read(id), Key::Name(_))
        )
    }

    pub(super) fn own(&self, expression: &Expression<'a>) -> bool {
        match expression.without_parentheses() {
            Expression::Identifier(id) => self.own_name(id),
            Expression::StaticMemberExpression(_) => self.own_member(expression),
            Expression::ComputedMemberExpression(computed) => {
                self.own_member(expression)
                    || (self.argv(&computed.object)
                        && index_of(&computed.expression).is_none_or(|index| index == SCRIPT_INDEX))
            }
            Expression::CallExpression(call) => self.own_call(call),
            Expression::NewExpression(new) => self.own_url(new),
            Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
                (self.own(&binary.left) && empty(&binary.right))
                    || (empty(&binary.left) && self.own(&binary.right))
            }
            Expression::TemplateLiteral(template) => {
                let blank = template
                    .quasis
                    .iter()
                    .all(|quasi| quasi.value.raw.is_empty());
                blank && matches!(template.expressions.as_slice(), [only] if self.own(only))
            }
            Expression::ConditionalExpression(choice) => {
                self.own(&choice.consequent) || self.own(&choice.alternate)
            }
            Expression::LogicalExpression(logical) => {
                self.own(&logical.left) || self.own(&logical.right)
            }
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .last()
                .is_some_and(|last| self.own(last)),
            Expression::AwaitExpression(wait) => self.own(&wait.argument),
            Expression::AssignmentExpression(assignment) => self.own(&assignment.right),
            _ => false,
        }
    }

    fn own_name(&self, id: &IdentifierReference<'a>) -> bool {
        let key = self.flow.read(id);
        match self.params {
            Some(params) => params.contains(&key),
            None => key == Key::Name(OWN_NAME) || self.flow.own.contains(&key),
        }
    }

    fn own_member(&self, expression: &Expression<'a>) -> bool {
        let Some((object, property)) = member(expression) else {
            return false;
        };
        (HOST_FIELDS.contains(&property) && self.host(object))
            || (URL_FIELDS.contains(&property) && self.own(object))
            || (self.params.is_none() && self.flow.properties.contains(property))
    }

    fn own_call(&self, call: &CallExpression<'a>) -> bool {
        let Some(name) = callee_name(&call.callee) else {
            return false;
        };
        let argument = |index: Option<usize>| {
            index
                .and_then(|index| call.arguments.get(index))
                .and_then(Argument::as_expression)
                .is_some_and(|argument| self.own(argument))
        };
        if SAME_PATH_CALLS.contains(&name) {
            return argument(Some(0));
        }
        if LAST_SEGMENT_CALLS.contains(&name) {
            return argument(call.arguments.len().checked_sub(1));
        }
        SAME_VALUE_METHODS.contains(&name)
            && member(&call.callee).is_some_and(|(object, _)| self.own(object))
    }

    fn own_url(&self, new: &NewExpression<'a>) -> bool {
        if !self.global(&new.callee, URL) {
            return false;
        }
        let at = |index: usize| new.arguments.get(index).and_then(Argument::as_expression);
        match (at(0), at(1)) {
            (Some(target), None) => self.own(target),
            (Some(target), Some(base)) => {
                self.own(target) || (refers_to_itself(target) && self.own(base))
            }
            _ => false,
        }
    }

    pub(super) fn host(&self, expression: &Expression<'a>) -> bool {
        if self.params.is_some() {
            return false;
        }
        match expression.without_parentheses() {
            Expression::ImportMeta(_) => true,
            Expression::Identifier(id) => {
                self.global(expression, MODULE) || self.flow.hosts.contains(&self.flow.read(id))
            }
            Expression::ConditionalExpression(choice) => {
                self.host(&choice.consequent) || self.host(&choice.alternate)
            }
            Expression::LogicalExpression(logical) => {
                self.host(&logical.left) || self.host(&logical.right)
            }
            other => {
                matches!(
                    member(other),
                    Some((object, "main")) if self.global(object, REQUIRE)
                ) || matches!(
                    member(other),
                    Some((object, "mainModule")) if self.global(object, PROCESS)
                )
            }
        }
    }

    pub(super) fn argv(&self, expression: &Expression<'a>) -> bool {
        if self.params.is_some() {
            return false;
        }
        match expression.without_parentheses() {
            Expression::Identifier(id) => self.flow.argvs.contains(&self.flow.read(id)),
            other => matches!(
                member(other),
                Some((object, ARGV)) if self.global(object, PROCESS)
            ),
        }
    }

    pub(super) fn destructured(
        &self,
        pattern: &BindingPattern<'a>,
        value: &Expression<'a>,
    ) -> Vec<(Key<'a>, bool)> {
        match pattern {
            BindingPattern::ArrayPattern(array) if self.argv(value) => array
                .elements
                .get(SCRIPT_INDEX as usize)
                .and_then(Option::as_ref)
                .and_then(|element| match element {
                    BindingPattern::BindingIdentifier(id) => {
                        Some(vec![(self.flow.bound(id), true)])
                    }
                    _ => None,
                })
                .unwrap_or_default(),
            BindingPattern::ObjectPattern(object) if self.host(value) => object
                .properties
                .iter()
                .filter_map(|property| {
                    let key = property.key.static_name()?;
                    let field = key.as_js_str().as_str()?;
                    let BindingPattern::BindingIdentifier(id) = &property.value else {
                        return None;
                    };
                    Some((self.flow.bound(id), HOST_FIELDS.contains(&field)))
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    pub(super) fn mentioned(&self, arguments: &[Argument<'a>]) -> bool {
        let mut scan = Scan::new(self.flow, Mode::Mentions(self.params));
        for argument in arguments {
            scan.visit_argument(argument);
        }
        scan.found
    }
}
