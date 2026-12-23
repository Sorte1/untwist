use oxc_ast::ast::*;
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};

use super::allow::{Root, BUILTIN_ROOTS, HOST_ROOTS};
use super::keys::literal_text;
use super::{Scan, This, DEFINERS, GLOBAL_OBJECTS};

pub(super) const REACHING_KEYS: [&str; 4] = [
    "__proto__",
    "constructor",
    "__lookupGetter__",
    "__lookupSetter__",
];

pub(super) const FORWARDING_KEYS: [&str; 3] = ["call", "apply", "bind"];

const PROTOTYPE_READERS: [(&str, &str); 3] = [
    ("Object", "getPrototypeOf"),
    ("Reflect", "getPrototypeOf"),
    ("Reflect", "get"),
];

pub(super) const CODE_RUNNERS: [&str; 3] = ["eval", "Function", "execScript"];

pub(super) const PROTOTYPE_OWNERS: [&str; 2] = ["Object", "Reflect"];

pub(super) const PROTOTYPE_READER_NAMES: [&str; 2] = ["getPrototypeOf", "get"];

pub(super) const CONTEXT_RUNNERS: [&str; 5] = [
    "runInThisContext",
    "runInNewContext",
    "runInContext",
    "compileFunction",
    "_compile",
];

pub(super) const TIMERS: [&str; 10] = [
    "setTimeout",
    "setInterval",
    "setImmediate",
    "requestAnimationFrame",
    "webkitRequestAnimationFrame",
    "mozRequestAnimationFrame",
    "msRequestAnimationFrame",
    "requestIdleCallback",
    "queueMicrotask",
    "postTask",
];

pub(super) const RECEIVER_METHODS: [&str; 1] = ["valueOf"];

#[derive(Clone, Copy)]
pub(super) enum Key<'k> {
    Name(&'k str),
    Other,
    Unknown(&'k Expression<'k>),
}

pub(super) fn key_of<'k>(expression: &'k Expression<'k>) -> Key<'k> {
    match expression.without_parentheses() {
        Expression::StringLiteral(literal) => literal
            .value
            .as_str()
            .map_or(Key::Unknown(expression), Key::Name),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => template
            .quasis
            .first()
            .and_then(|quasi| quasi.value.cooked)
            .and_then(|cooked| cooked.as_str())
            .map_or(Key::Unknown(expression), Key::Name),
        Expression::NumericLiteral(_) | Expression::BigIntLiteral(_) => Key::Other,
        Expression::UpdateExpression(_) => Key::Other,
        Expression::UnaryExpression(unary) if is_numeric_unary(unary.operator) => Key::Other,
        Expression::BinaryExpression(binary) if is_numeric_binary(binary.operator) => Key::Other,
        _ => Key::Unknown(expression),
    }
}

fn is_numeric_unary(operator: UnaryOperator) -> bool {
    matches!(
        operator,
        UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus | UnaryOperator::BitwiseNot
    )
}

fn is_numeric_binary(operator: BinaryOperator) -> bool {
    (operator.is_arithmetic() && operator != BinaryOperator::Addition) || operator.is_bitwise()
}

pub(super) fn member_of<'e, 'a>(
    expression: &'e Expression<'a>,
) -> Option<(&'e Expression<'a>, Key<'e>)> {
    match expression.without_parentheses() {
        Expression::StaticMemberExpression(member) => {
            Some((&member.object, Key::Name(member.property.name.as_str())))
        }
        Expression::ComputedMemberExpression(member) => {
            Some((&member.object, key_of(&member.expression)))
        }
        Expression::ChainExpression(chain) => match chain.expression.as_member_expression()? {
            MemberExpression::StaticMemberExpression(member) => {
                Some((&member.object, Key::Name(member.property.name.as_str())))
            }
            MemberExpression::ComputedMemberExpression(member) => {
                Some((&member.object, key_of(&member.expression)))
            }
            MemberExpression::PrivateFieldExpression(_) => None,
        },
        _ => None,
    }
}

pub(super) fn member_parts<'e, 'a>(
    expression: &'e Expression<'a>,
) -> Option<(&'e Expression<'a>, Option<&'e Expression<'a>>)> {
    let member = match expression.without_parentheses() {
        Expression::ChainExpression(chain) => chain.expression.as_member_expression()?,
        other => other.as_member_expression()?,
    };
    let key = match member {
        MemberExpression::ComputedMemberExpression(computed) => Some(&computed.expression),
        MemberExpression::StaticMemberExpression(_)
        | MemberExpression::PrivateFieldExpression(_) => None,
    };
    Some((member.object(), key))
}

fn last_of_sequence<'e, 'a>(expression: &'e Expression<'a>) -> &'e Expression<'a> {
    let mut current = expression.without_parentheses();
    while let Expression::SequenceExpression(sequence) = current {
        match sequence.expressions.last() {
            Some(last) => current = last.without_parentheses(),
            None => break,
        }
    }
    current
}

pub(super) fn call_of<'e, 'a>(expression: &'e Expression<'a>) -> Option<&'e CallExpression<'a>> {
    match expression.without_parentheses() {
        Expression::CallExpression(call) => Some(call),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => Some(call),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn callee_of<'e, 'a>(expression: &'e Expression<'a>) -> Option<&'e Expression<'a>> {
    match expression.without_parentheses() {
        Expression::TaggedTemplateExpression(tagged) => Some(&tagged.tag),
        other => call_of(other).map(|call| &call.callee),
    }
}

impl Scan<'_> {
    pub(super) fn reads_prototypes(&self, expression: &Expression<'_>) -> bool {
        let Some((object, Key::Name(name))) = member_of(expression) else {
            return false;
        };
        let Expression::Identifier(owner) = last_of_sequence(object) else {
            return false;
        };
        PROTOTYPE_READERS
            .iter()
            .any(|(root, method)| *method == name && self.global_named(owner, &[root]))
    }

    pub(super) fn is_reached(&self, expression: &Expression<'_>) -> bool {
        let address = std::ptr::from_ref(expression.without_parentheses()).addr();
        if let Some(known) = self.reached.borrow().get(&address) {
            return *known;
        }
        let reached = self.reached_now(expression);
        self.reached.borrow_mut().insert(address, reached);
        reached
    }

    fn reached_now(&self, expression: &Expression<'_>) -> bool {
        if matches!(
            expression.without_parentheses(),
            Expression::ThisExpression(_)
        ) {
            return self.this_value() == This::MaybeGlobal;
        }
        if let Some((object, key)) = member_of(expression) {
            return self.reached_member(object, key);
        }
        if call_of(expression).is_some_and(|call| {
            self.loads_a_safe_builtin(call) || self.reflected_read(call).is_some()
        }) {
            return false;
        }
        callee_of(expression).is_some_and(|callee| {
            self.reads_prototypes(callee)
                || self.is_reached(callee)
                || self.hands_back_a_root(callee)
        })
    }

    fn hands_back_a_root(&self, callee: &Expression<'_>) -> bool {
        let Some((object, key)) = member_of(callee) else {
            return false;
        };
        let object = object.without_parentheses();
        let name = match key {
            Key::Name(name) => Some(name.to_string()),
            Key::Other => None,
            Key::Unknown(expression) => self.known_key(expression),
        };
        if self.is_maybe_global_this(object) || self.allow_root(object) == Some(Root::Global) {
            return name.is_none_or(|name| RECEIVER_METHODS.contains(&name.as_str()));
        }
        if let Some(root @ (Root::Builtin(_) | Root::Host(_))) = self.allow_root(object) {
            return name.is_none_or(|name| !self.read_allowed(root, Key::Name(&name)));
        }
        self.is_root(object)
    }

    fn reached_member(&self, object: &Expression<'_>, key: Key<'_>) -> bool {
        match self.sharpen(key) {
            Key::Name(name) if self.names_a_global_builtin(object, name) => false,
            Key::Name(name) => self.reached_name(object, name),
            Key::Other => false,
            Key::Unknown(key) => match self.known_key(key) {
                Some(name) if self.names_a_global_builtin(object, &name) => false,
                Some(name) => {
                    self.names_a_root_part(object, &name) || self.reached_name(object, &name)
                }
                None => self.is_root(object) || !self.unknown_keys_plain,
            },
        }
    }

    fn names_a_root_part(&self, object: &Expression<'_>, name: &str) -> bool {
        let root_part =
            self.root_named(name).is_some() || DEFINERS.iter().any(|(_, method)| *method == name);
        root_part && self.is_root(object)
    }

    fn reached_name(&self, object: &Expression<'_>, name: &str) -> bool {
        match name {
            name if REACHING_KEYS.contains(&name) => true,
            name if self.names_a_root(name) || PROTOTYPE_OWNERS.contains(&name) => true,
            name if CODE_RUNNERS.contains(&name) || CONTEXT_RUNNERS.contains(&name) => true,
            name if BUILTIN_ROOTS.contains(&name)
                || TIMERS.contains(&name)
                || HOST_ROOTS.contains(&name) =>
            {
                self.is_reached(object)
            }
            name if GLOBAL_OBJECTS.contains(&name) => self.is_root(object),
            "prototype" => self.is_reached(object) || self.is_named_root(object),
            name if FORWARDING_KEYS.contains(&name) => {
                self.is_reached(object)
                    || self.reads_prototypes(object)
                    || self.is_code_runner_name(object)
                    || self.timer_member(object).is_some()
                    || matches!(
                        self.allow_root(object),
                        Some(Root::Builtin(_) | Root::Global | Root::Runner(_))
                    )
            }
            name if PROTOTYPE_READER_NAMES.contains(&name) => self.is_root(object),
            _ => false,
        }
    }

    pub(super) fn is_relied_global_builtin(&self, expression: &Expression<'_>) -> bool {
        member_of(expression).is_some()
            && matches!(
                self.allow_root(expression),
                Some(Root::Builtin(name)) if self.names_a_root(name)
            )
    }

    fn names_a_global_builtin(&self, object: &Expression<'_>, name: &str) -> bool {
        self.allow_root(object) == Some(Root::Global)
            && BUILTIN_ROOTS.contains(&name)
            && self.root_named(name) == Some(Root::Builtin(name))
    }

    pub(super) fn known_key(&self, key: &Expression<'_>) -> Option<String> {
        if let Some(text) = literal_text(key) {
            return Some(text);
        }
        let Expression::Identifier(id) = key.without_parentheses() else {
            return None;
        };
        let symbol = id
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())?;
        self.const_key(symbol)
    }

    pub(super) fn names_a_root(&self, name: &str) -> bool {
        self.reliance.roots.contains(&name)
    }

    pub(super) fn relies_on_key(&self, key: Option<&str>) -> bool {
        let Some(key) = key else {
            return true;
        };
        let unlisted = self.reliance.roots.iter().any(|root| {
            !self
                .reliance
                .members
                .iter()
                .any(|(owner, _, _)| owner == root)
        });
        unlisted
            || key == "__proto__"
            || self.names_a_root(key)
            || self
                .reliance
                .members
                .iter()
                .any(|(_, _, keys)| keys.contains(&key))
    }

    pub(super) fn is_code_runner_name(&self, expression: &Expression<'_>) -> bool {
        matches!(self.allow_root(expression), Some(Root::Runner(_)))
    }

    pub(super) fn timer_member<'e, 'a>(
        &self,
        expression: &'e Expression<'a>,
    ) -> Option<&'e Expression<'a>> {
        let (object, key) = member_of(expression)?;
        let timer = match key {
            Key::Name(name) => TIMERS.contains(&name),
            Key::Other => false,
            Key::Unknown(key) => self
                .known_key(key)
                .is_some_and(|name| TIMERS.contains(&name.as_str())),
        };
        timer.then_some(object)
    }

    fn timer_root(&self, expression: &Expression<'_>) -> bool {
        matches!(self.allow_root(expression), Some(Root::Runner(name)) if TIMERS.contains(&name))
    }

    pub(super) fn runs_code(&self, callee: &Expression<'_>, arguments: &[Argument<'_>]) -> bool {
        match callee.without_parentheses() {
            Expression::SequenceExpression(sequence) => {
                return sequence
                    .expressions
                    .last()
                    .is_some_and(|last| self.runs_code(last, arguments));
            }
            Expression::LogicalExpression(logical) => {
                return self.runs_code(&logical.left, arguments)
                    || self.runs_code(&logical.right, arguments);
            }
            Expression::ConditionalExpression(conditional) => {
                return self.runs_code(&conditional.consequent, arguments)
                    || self.runs_code(&conditional.alternate, arguments);
            }
            _ => {}
        }
        if self.timer_root(callee) {
            return !self.calls_back(arguments.first());
        }
        if self.is_code_runner_name(callee) || self.is_reached(callee) {
            return true;
        }
        if self.timer_member(callee).is_some() {
            return !self.calls_back(arguments.first());
        }
        let named = |names: &[&str]| match callee.without_parentheses() {
            Expression::Identifier(id) => self.global_named(id, names),
            other => member_of(other).is_some_and(|(object, key)| {
                matches!(key, Key::Name(name) if names.contains(&name))
                    && (self.is_global_object(object) || self.is_reached(object))
            }),
        };
        named(&CODE_RUNNERS) || (named(&TIMERS) && !self.calls_back(arguments.first()))
    }

    fn calls_back(&self, first: Option<&Argument<'_>>) -> bool {
        first
            .and_then(Argument::as_expression)
            .is_some_and(|expression| self.is_function_value(expression))
    }

    fn is_function_value(&self, expression: &Expression<'_>) -> bool {
        match expression.without_parentheses() {
            Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_) => true,
            Expression::Identifier(id) => id
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| {
                    self.only_a_function(symbol) && !self.is_reachable_by_scripts(symbol)
                }),
            _ => false,
        }
    }
}
