use std::borrow::Cow;

use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use crate::ast_util::prop::literal_key;

use super::Printed;

const PATTERN_TESTS: [&str; 2] = ["test", "exec"];
const BORROWS: [&str; 2] = ["call", "apply"];
const REGEXP: &str = "RegExp";
const READS_ITS_RECEIVER: [&str; 11] = [
    "match",
    "matchAll",
    "search",
    "replace",
    "replaceAll",
    "split",
    "includes",
    "indexOf",
    "lastIndexOf",
    "startsWith",
    "endsWith",
];
const TO_STRING: &str = "toString";
const STRING: &str = "String";

#[derive(Clone)]
struct Own {
    name: String,
    symbol: Option<SymbolId>,
    key: Slot,
}

#[derive(Clone, PartialEq, Eq)]
enum Slot {
    Binding,
    Named(String),
    Any,
}

#[derive(Default)]
struct Owned {
    by_name: FxHashMap<String, Vec<Own>>,
}

impl Owned {
    fn extend(&mut self, names: &[Own]) {
        for own in names {
            self.by_name
                .entry(own.name.clone())
                .or_default()
                .push(own.clone());
        }
    }

    fn named(&self, name: &str) -> &[Own] {
        self.by_name.get(name).map_or(&[], Vec::as_slice)
    }
}

struct Frame {
    names: Vec<Own>,
    span: Span,
}

pub(super) struct PatternTests<'s, 't> {
    scoping: Option<&'s Scoping>,
    printed: Printed<'t>,
    frames: Vec<Frame>,
    pending: Option<Vec<Own>>,
    patterns: Owned,
    testers: Owned,
    pub(super) found: bool,
    pub(super) broken: bool,
}

pub(super) fn pattern_tests(
    program: &Program<'_>,
    scoping: Option<&Scoping>,
    printed: Printed<'_>,
) -> (bool, bool) {
    let mut tests = PatternTests {
        scoping,
        printed,
        frames: Vec::new(),
        pending: None,
        patterns: Owned::default(),
        testers: Owned::default(),
        found: false,
        broken: false,
    };
    tests.visit_program(program);
    (tests.found, tests.broken)
}

enum Key<'k> {
    Named(Cow<'k, str>),
    Unknown,
}

fn callee_parts<'k, 'a>(callee: &'k Expression<'a>) -> Option<(&'k Expression<'a>, Key<'k>)> {
    match callee.without_parentheses() {
        Expression::StaticMemberExpression(member) => Some((
            &member.object,
            Key::Named(Cow::Borrowed(member.property.name.as_str())),
        )),
        Expression::ComputedMemberExpression(member) => Some((
            &member.object,
            literal_key(&member.expression).map_or(Key::Unknown, Key::Named),
        )),
        _ => None,
    }
}

impl PatternTests<'_, '_> {
    fn own_of_reference(&self, id: &IdentifierReference<'_>) -> Own {
        let symbol = self.scoping.and_then(|scoping| {
            id.reference_id
                .get()
                .and_then(|reference| scoping.get_reference(reference).symbol_id())
        });
        Own {
            name: id.name.to_string(),
            symbol,
            key: Slot::Binding,
        }
    }

    fn names_it(&self, own: &Own, id: &IdentifierReference<'_>, key: Option<&Key<'_>>) -> bool {
        let symbol = self.scoping.map(|scoping| {
            id.reference_id
                .get()
                .and_then(|reference| scoping.get_reference(reference).symbol_id())
        });
        let keyed = match (key, &own.key) {
            (None, Slot::Binding) => true,
            (None, _) | (Some(_), Slot::Binding) => false,
            (Some(Key::Unknown), _) | (Some(_), Slot::Any) => true,
            (Some(Key::Named(key)), Slot::Named(own)) => key.as_ref() == own.as_str(),
        };
        own.name == id.name.as_str() && symbol.is_none_or(|symbol| own.symbol == symbol) && keyed
    }

    fn matching_frames(&self, id: &IdentifierReference<'_>, key: Option<&Key<'_>>) -> Vec<usize> {
        self.frames
            .iter()
            .enumerate()
            .filter(|(_, frame)| frame.names.iter().any(|own| self.names_it(own, id, key)))
            .map(|(index, _)| index)
            .collect()
    }

    fn listed(&self, list: &Owned, expr: &Expression<'_>) -> bool {
        if list.by_name.is_empty() {
            return false;
        }
        match expr.without_parentheses() {
            Expression::Identifier(id) => list
                .named(id.name.as_str())
                .iter()
                .any(|own| self.names_it(own, id, None)),
            member => Self::keyed_member(member).is_some_and(|(id, key)| {
                list.named(id.name.as_str())
                    .iter()
                    .any(|own| self.names_it(own, id, Some(&key)))
            }),
        }
    }

    fn is_pattern(&self, expr: &Expression<'_>) -> bool {
        match expr.without_parentheses() {
            Expression::RegExpLiteral(_) => true,
            Expression::NewExpression(new) => match new.callee.without_parentheses() {
                Expression::Identifier(id) => id.name == REGEXP,
                callee => matches!(callee, Expression::CallExpression(_)),
            },
            Expression::CallExpression(call) => matches!(
                call.callee.without_parentheses(),
                Expression::Identifier(id) if id.name == REGEXP
            ),
            other => self.listed(&self.patterns, other),
        }
    }

    fn is_tester(&self, expr: &Expression<'_>) -> bool {
        match callee_parts(expr) {
            Some((_, Key::Named(key))) => PATTERN_TESTS.contains(&key.as_ref()),
            Some((object, Key::Unknown)) => self.is_pattern(object),
            None => self.listed(&self.testers, expr),
        }
    }

    fn keyed_member<'k, 'a>(
        expr: &'k Expression<'a>,
    ) -> Option<(&'k IdentifierReference<'a>, Key<'k>)> {
        let (object, key) = callee_parts(expr)?;
        match object.without_parentheses() {
            Expression::Identifier(id) => Some((id, key)),
            _ => None,
        }
    }

    fn carried(&self, expr: &Expression<'_>) -> Vec<usize> {
        match expr.without_parentheses() {
            Expression::Identifier(id) => self.matching_frames(id, None),
            Expression::StaticMemberExpression(_) | Expression::ComputedMemberExpression(_) => {
                Self::keyed_member(expr.without_parentheses())
                    .map(|(id, key)| self.matching_frames(id, Some(&key)))
                    .unwrap_or_default()
            }
            Expression::BinaryExpression(sum) if sum.operator == BinaryOperator::Addition => {
                let mut frames = self.carried(&sum.left);
                frames.extend(self.carried(&sum.right));
                frames
            }
            Expression::TemplateLiteral(template) => template
                .expressions
                .iter()
                .flat_map(|expr| self.carried(expr))
                .collect(),
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .last()
                .map(|last| self.carried(last))
                .unwrap_or_default(),
            Expression::ArrayExpression(array) => array
                .elements
                .iter()
                .flat_map(|element| match element {
                    ArrayExpressionElement::SpreadElement(spread) => self.carried(&spread.argument),
                    element => element
                        .as_expression()
                        .map(|expr| self.carried(expr))
                        .unwrap_or_default(),
                })
                .collect(),
            Expression::CallExpression(call) => self.carried_by_call(call),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => self.carried_by_call(call),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    fn carried_by_call(&self, call: &CallExpression<'_>) -> Vec<usize> {
        if matches!(call.callee.without_parentheses(), Expression::Identifier(id) if id.name == STRING)
        {
            return self.carried_arguments(call);
        }
        match callee_parts(&call.callee) {
            Some((object, Key::Named(key))) if key == TO_STRING => self.carried(object),
            _ => Vec::new(),
        }
    }

    fn carried_arguments(&self, call: &CallExpression<'_>) -> Vec<usize> {
        call.arguments
            .iter()
            .flat_map(|argument| match argument {
                Argument::SpreadElement(spread) => self.carried(&spread.argument),
                argument => argument
                    .as_expression()
                    .map(|expr| self.carried(expr))
                    .unwrap_or_default(),
            })
            .collect()
    }

    fn tested(&self, call: &CallExpression<'_>) -> Vec<usize> {
        let Some((object, key)) = callee_parts(&call.callee) else {
            return Vec::new();
        };
        let tests = match &key {
            Key::Unknown => self.is_pattern(object),
            Key::Named(key) if PATTERN_TESTS.contains(&key.as_ref()) => true,
            Key::Named(key) if BORROWS.contains(&key.as_ref()) => self.is_tester(object),
            Key::Named(_) => false,
        };
        let mut frames = match tests {
            true => self.carried_arguments(call),
            false => Vec::new(),
        };
        let receiver = object.without_parentheses();
        if matches!(&key, Key::Named(key) if READS_ITS_RECEIVER.contains(&key.as_ref()))
            && receiver.as_member_expression().is_none()
        {
            frames.extend(self.carried(receiver));
        }
        frames
    }

    fn note_value(&mut self, names: &[Own], value: &Expression<'_>) {
        if self.is_pattern(value) {
            self.patterns.extend(names);
        }
        if self.is_tester(value) {
            self.testers.extend(names);
        }
        self.alias(names, value);
    }

    fn alias(&mut self, names: &[Own], value: &Expression<'_>) {
        let frames = self.carried(value);
        for index in frames {
            if let Some(frame) = self.frames.get_mut(index) {
                frame.names.extend(names.iter().cloned());
            }
        }
    }

    fn in_frame(&mut self, names: Vec<Own>, span: Span, visit: impl FnOnce(&mut Self)) {
        let pending = self.pending.take();
        let mut names = names;
        names.extend(pending.iter().flatten().cloned());
        self.frames.push(Frame { names, span });
        visit(self);
        self.frames.pop();
        self.pending = pending;
    }

    fn with_pending(&mut self, names: Vec<Own>, visit: impl FnOnce(&mut Self)) {
        let was = self.pending.replace(names);
        visit(self);
        self.pending = was;
    }

    fn bound_names(pattern: &BindingPattern<'_>) -> Vec<Own> {
        let mut names = BoundNames { names: Vec::new() };
        names.visit_binding_pattern(pattern);
        names.names
    }

    fn target_names(&self, target: &AssignmentTarget<'_>) -> Vec<Own> {
        if let Some(member) = target.as_member_expression() {
            let Expression::Identifier(object) = member.object().without_parentheses() else {
                return Vec::new();
            };
            let key = match member {
                MemberExpression::StaticMemberExpression(member) => {
                    Slot::Named(member.property.name.to_string())
                }
                MemberExpression::ComputedMemberExpression(member) => {
                    literal_key(&member.expression)
                        .map_or(Slot::Any, |key| Slot::Named(key.to_string()))
                }
                MemberExpression::PrivateFieldExpression(member) => {
                    Slot::Named(format!("#{}", member.field.name))
                }
            };
            return vec![Own {
                key,
                ..self.own_of_reference(object)
            }];
        }
        let mut names = TargetNames { names: Vec::new() };
        names.visit_assignment_target(target);
        names
            .names
            .iter()
            .map(|id| self.own_of_reference(id))
            .collect()
    }
}

struct BoundNames {
    names: Vec<Own>,
}

impl<'a> VisitJs<'a> for BoundNames {
    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.names.push(Own {
            name: it.name.to_string(),
            symbol: it.symbol_id.get(),
            key: Slot::Binding,
        });
    }

    fn visit_expression(&mut self, _: &Expression<'a>) {}
}

struct TargetNames<'k, 'a> {
    names: Vec<&'k IdentifierReference<'a>>,
}

impl<'k, 'a> TargetNames<'k, 'a> {
    fn visit_assignment_target(&mut self, target: &'k AssignmentTarget<'a>) {
        match target {
            AssignmentTarget::AssignmentTargetIdentifier(id) => self.names.push(id),
            AssignmentTarget::ArrayAssignmentTarget(array) => {
                for element in array.elements.iter().flatten() {
                    self.visit_maybe_default(element);
                }
                if let Some(rest) = &array.rest {
                    self.visit_assignment_target(&rest.target);
                }
            }
            AssignmentTarget::ObjectAssignmentTarget(object) => {
                for property in &object.properties {
                    match property {
                        AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(id) => {
                            self.names.push(&id.binding);
                        }
                        AssignmentTargetProperty::AssignmentTargetPropertyProperty(property) => {
                            self.visit_maybe_default(&property.binding);
                        }
                    }
                }
                if let Some(rest) = &object.rest {
                    self.visit_assignment_target(&rest.target);
                }
            }
            _ => {}
        }
    }

    fn visit_maybe_default(&mut self, target: &'k AssignmentTargetMaybeDefault<'a>) {
        match target {
            AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(with) => {
                self.visit_assignment_target(&with.binding);
            }
            target => {
                if let Some(target) = target.as_assignment_target() {
                    self.visit_assignment_target(target);
                }
            }
        }
    }
}

impl<'a> VisitJs<'a> for PatternTests<'_, '_> {
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        let Some(init) = &it.init else {
            walk_js::walk_variable_declarator(self, it);
            return;
        };
        let names = Self::bound_names(&it.id);
        self.note_value(&names, init);
        self.visit_binding_pattern(&it.id);
        self.with_pending(names, |tests| tests.visit_expression(init));
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if it.operator != AssignmentOperator::Assign {
            walk_js::walk_assignment_expression(self, it);
            return;
        }
        let names = self.target_names(&it.left);
        self.note_value(&names, &it.right);
        self.visit_assignment_target(&it.left);
        self.with_pending(names, |tests| tests.visit_expression(&it.right));
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let names: Vec<Own> = it
            .id
            .iter()
            .map(|id| Own {
                name: id.name.to_string(),
                symbol: id.symbol_id.get(),
                key: Slot::Binding,
            })
            .collect();
        self.in_frame(names, it.span, |tests| {
            walk_js::walk_function(tests, it, flags)
        });
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.in_frame(Vec::new(), it.span, |tests| {
            walk_js::walk_arrow_function_expression(tests, it)
        });
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        let names: Vec<Own> = it
            .id
            .iter()
            .map(|id| Own {
                name: id.name.to_string(),
                symbol: id.symbol_id.get(),
                key: Slot::Binding,
            })
            .collect();
        self.in_frame(names, it.span, |tests| walk_js::walk_class(tests, it));
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let frames = self.tested(it);
        for index in frames {
            let Some(span) = self.frames.get(index).map(|frame| frame.span) else {
                continue;
            };
            self.found = true;
            self.broken |= !self.printed.on_one_line(span);
        }
        let pending = self.pending.take();
        walk_js::walk_call_expression(self, it);
        self.pending = pending;
    }
}
