use oxc_ast::ast::*;
use untwist_core::visit_js::VisitJs;

use super::flow::{Flow, Key, Params};
use super::pieces::{Piece, Pieces};
use super::scan::{Mode, Scan};

const OWN_NAME: &str = "__filename";
pub(super) const REQUIRE: &str = "require";
pub(super) const PROCESS: &str = "process";
const MODULE: &str = "module";
const ARGV: &str = "argv";
pub(super) const URL: &str = "URL";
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
const LAST_SEGMENT_CALLS: [&str; 4] = ["resolve", "join", "basename", "relative"];
const SAME_SEGMENTS: [&str; 3] = [".", "", "./"];
const SAME_VALUE_METHODS: [&str; 13] = [
    "toString",
    "valueOf",
    "trim",
    "trimStart",
    "trimEnd",
    "replace",
    "replaceAll",
    "slice",
    "substring",
    "substr",
    "normalize",
    "toLowerCase",
    "toUpperCase",
];
const ARGV_SLICE: &str = "slice";
const BUFFER: &str = "Buffer";
const BUFFER_FROM: &str = "from";
const ARGV_AT: &str = "at";
const EXEC_PATH: [&str; 2] = ["execPath", "argv0"];
const RERUNS: [&str; 4] = ["spawn", "spawnSync", "execFile", "execFileSync"];
const FORK: &str = "fork";
const SELF_REFERENCE_PREFIXES: [char; 2] = ['?', '#'];
const SCRIPT_INDEX: u32 = 1;
const FIRST_ARGUMENT: u32 = 2;
const PROMISIFY: &str = "promisify";
const ARGV_LENGTH: &str = "length";
const ARGV_SEARCHES: [&str; 3] = ["indexOf", "lastIndexOf", "includes"];
const GLOBAL_OBJECTS: [&str; 4] = ["globalThis", "global", "window", "self"];
const URL_TAILS: [char; 2] = ['?', '#'];
pub(super) const SCRIPT_EXTENSIONS: [&str; 8] =
    [".js", ".cjs", ".mjs", ".jsx", ".ts", ".cts", ".mts", ".tsx"];

pub(super) const PROCESS_MODULES: [&str; 2] = ["process", "node:process"];
const MODULE_LOADERS: [&str; 2] = ["require", "getBuiltinModule"];

const SEPARATORS: [char; 2] = ['/', '\\'];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    Named,
    Extension,
}

fn script_tail(text: &str) -> Option<Script> {
    let file = text.rsplit(SEPARATORS).next().unwrap_or(text);
    let bytes = file.as_bytes();
    let extension = SCRIPT_EXTENSIONS.iter().find(|extension| {
        bytes
            .len()
            .checked_sub(extension.len())
            .and_then(|start| bytes.get(start..))
            .is_some_and(|tail| tail.eq_ignore_ascii_case(extension.as_bytes()))
    })?;
    match bytes.len() > extension.len() {
        true => Some(Script::Named),
        false => Some(Script::Extension),
    }
}

fn script_text(text: &str) -> Option<Script> {
    let path = text.split(URL_TAILS).next().unwrap_or(text);
    match (script_tail(text), script_tail(path)) {
        (Some(Script::Named), _) | (_, Some(Script::Named)) => Some(Script::Named),
        (Some(Script::Extension), _) | (_, Some(Script::Extension)) => Some(Script::Extension),
        _ => None,
    }
}

fn names_a_script(text: &str) -> bool {
    script_text(text) == Some(Script::Named)
}

fn holds_a_separator(text: &str) -> bool {
    text.split(URL_TAILS)
        .next()
        .unwrap_or(text)
        .contains(SEPARATORS)
}

pub(super) fn mentions_a_script(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'.')
        .any(|(at, _)| {
            SCRIPT_EXTENSIONS.iter().any(|extension| {
                bytes
                    .get(at..at + extension.len())
                    .is_some_and(|window| window.eq_ignore_ascii_case(extension.as_bytes()))
            })
        })
}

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
        Expression::SequenceExpression(sequence) => {
            sequence.expressions.last().and_then(callee_name)
        }
        Expression::CallExpression(call) if callee_name(&call.callee) == Some(PROMISIFY) => call
            .arguments
            .first()
            .and_then(Argument::as_expression)
            .and_then(callee_name),
        Expression::StaticMemberExpression(member) => Some(member.property.name.as_str()),
        Expression::ComputedMemberExpression(member) => match &member.expression {
            Expression::StringLiteral(key) => key.value.as_str(),
            _ => None,
        },
        _ => None,
    }
}

fn constant_member<'k, 'a>(
    member: &'k MemberExpression<'a>,
) -> Option<(&'k Expression<'a>, &'k str)> {
    match member {
        MemberExpression::StaticMemberExpression(member) => {
            Some((&member.object, member.property.name.as_str()))
        }
        MemberExpression::ComputedMemberExpression(member) => match &member.expression {
            Expression::StringLiteral(key) => key.value.as_str().map(|key| (&member.object, key)),
            _ => None,
        },
        MemberExpression::PrivateFieldExpression(_) => None,
    }
}

pub(super) fn member<'k, 'a>(
    expression: &'k Expression<'a>,
) -> Option<(&'k Expression<'a>, &'k str)> {
    match expression.without_parentheses() {
        Expression::ChainExpression(chain) => chain
            .expression
            .as_member_expression()
            .and_then(constant_member),
        other => other.as_member_expression().and_then(constant_member),
    }
}

pub(super) fn text_of(expression: &Expression<'_>) -> Option<String> {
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

fn refers_to_itself(expression: &Expression<'_>) -> bool {
    text_of(expression)
        .is_some_and(|text| text.is_empty() || text.starts_with(SELF_REFERENCE_PREFIXES))
}

fn process_module(expression: &Expression<'_>) -> bool {
    let named = |source: &Expression<'_>| {
        text_of(source).is_some_and(|text| PROCESS_MODULES.contains(&text.as_str()))
    };
    match expression.without_parentheses() {
        Expression::AwaitExpression(wait) => process_module(&wait.argument),
        Expression::ImportExpression(import) => named(&import.source),
        Expression::CallExpression(call) => {
            callee_name(&call.callee).is_some_and(|name| MODULE_LOADERS.contains(&name))
                && matches!(
                    call.arguments.as_slice(),
                    [only] if only.as_expression().is_some_and(named)
                )
        }
        _ => false,
    }
}

pub(super) struct Paths<'k, 'a, 's> {
    flow: &'k Flow<'a, 's>,
    params: Option<&'k Params<'a>>,
}

impl<'k, 'a, 's> Paths<'k, 'a, 's> {
    pub(super) fn new(flow: &'k Flow<'a, 's>, params: Option<&'k Params<'a>>) -> Self {
        Self { flow, params }
    }

    pub(super) fn global(&self, expression: &Expression<'a>, name: &str) -> bool {
        let Expression::Identifier(id) = expression.without_parentheses() else {
            return matches!(
                member(expression),
                Some((object, key)) if key == name && self.global_object(object)
            );
        };
        let key = self.flow.read(id);
        let aliased = self.flow.aliases.get(&key) == Some(&name);
        match key {
            Key::Name(_) => id.name == name || aliased,
            Key::Symbol(_) => aliased,
        }
    }

    pub(super) fn global_object(&self, expression: &Expression<'a>) -> bool {
        matches!(expression.without_parentheses(), Expression::Identifier(_))
            && GLOBAL_OBJECTS
                .iter()
                .any(|name| self.global(expression, name))
    }

    pub(super) fn process(&self, expression: &Expression<'a>) -> bool {
        self.global(expression, PROCESS) || process_module(expression)
    }

    fn argv_offset(&self, expression: &Expression<'a>) -> Option<Option<u32>> {
        if self.argv(expression) {
            return Some(Some(0));
        }
        let Expression::CallExpression(call) = expression.without_parentheses() else {
            return None;
        };
        let (object, method) = member(&call.callee)?;
        if method != ARGV_SLICE {
            return None;
        }
        let offset = self.argv_offset(object)?;
        let start = call
            .arguments
            .first()
            .and_then(Argument::as_expression)
            .map_or(Some(0), index_of);
        Some(
            offset
                .zip(start)
                .map(|(offset, start)| offset.saturating_add(start)),
        )
    }

    fn script_at(&self, object: &Expression<'a>, index: Option<u32>) -> bool {
        self.argv_offset(object).is_some_and(|offset| {
            offset
                .zip(index)
                .is_none_or(|(offset, index)| offset.saturating_add(index) == SCRIPT_INDEX)
        })
    }

    pub(super) fn own(&self, expression: &Expression<'a>) -> bool {
        if let Some(pieces) = self.pieces(expression) {
            return self.own_pieces(&pieces);
        }
        match expression.without_parentheses() {
            Expression::Identifier(id) => self.own_name(id),
            Expression::StaticMemberExpression(_) => self.own_member(expression),
            Expression::ComputedMemberExpression(computed) => {
                self.own_member(expression)
                    || self.script_at(&computed.object, index_of(&computed.expression))
            }
            Expression::CallExpression(call) => self.own_call(call),
            Expression::NewExpression(new) => self.own_url(new),
            Expression::ChainExpression(chain) => self.own_chain(expression, &chain.expression),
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

    fn own_chain(&self, expression: &Expression<'a>, element: &ChainElement<'a>) -> bool {
        match element {
            ChainElement::CallExpression(call) => self.own_call(call),
            ChainElement::ComputedMemberExpression(computed) => {
                self.own_member(expression)
                    || self.script_at(&computed.object, index_of(&computed.expression))
            }
            _ => self.own_member(expression),
        }
    }

    fn own_pieces(&self, pieces: &Pieces<'_, 'a>) -> bool {
        let list = pieces.list.as_slice();
        let after_separator = |at: usize| {
            at == 0
                || matches!(list.get(at - 1), Some(Piece::Text(text)) if text.ends_with(SEPARATORS))
        };
        if let [.., Piece::Value(last)] = list {
            if after_separator(list.len() - 1) && self.own(last) {
                return true;
            }
        }
        if self.params.is_some() {
            return false;
        }
        match list {
            [Piece::Text(text)] => names_a_script(text),
            [.., Piece::Text(text)] => holds_a_separator(text) && names_a_script(text),
            [.., Piece::Value(_)] => after_separator(list.len() - 1) && pieces.has_dir(),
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
        let buffer = name == BUFFER_FROM
            && member(&call.callee).is_some_and(|(object, _)| self.global(object, BUFFER));
        if SAME_PATH_CALLS.contains(&name) || buffer {
            return argument(Some(0));
        }
        if LAST_SEGMENT_CALLS.contains(&name) {
            let last = call.arguments.iter().rposition(|argument| {
                argument
                    .as_expression()
                    .and_then(text_of)
                    .is_none_or(|text| !SAME_SEGMENTS.contains(&text.as_str()))
            });
            return argument(last);
        }
        if name == ARGV_AT {
            if let Some((object, _)) = member(&call.callee) {
                let index = call
                    .arguments
                    .first()
                    .and_then(Argument::as_expression)
                    .and_then(index_of);
                if self.script_at(object, index) {
                    return true;
                }
            }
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
                    Some((object, "mainModule")) if self.process(object)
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
                Some((object, ARGV)) if self.process(object)
            ),
        }
    }

    pub(super) fn destructured(
        &self,
        pattern: &BindingPattern<'a>,
        value: &Expression<'a>,
    ) -> Vec<(Key<'a>, bool)> {
        match pattern {
            BindingPattern::ArrayPattern(array) => {
                let Some(offset) = self.argv_offset(value) else {
                    return Vec::new();
                };
                array
                    .elements
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| {
                        offset.is_none_or(|offset| {
                            (offset as usize).saturating_add(*index) == SCRIPT_INDEX as usize
                        })
                    })
                    .filter_map(|(_, element)| element.as_ref())
                    .flat_map(BindingPattern::get_binding_identifiers)
                    .map(|id| (self.flow.bound(id), true))
                    .collect()
            }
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

    pub(super) fn settled_argv(&self, expression: &Expression<'a>) -> bool {
        if matches!(self.argv_offset(expression), Some(Some(offset)) if offset >= FIRST_ARGUMENT) {
            return true;
        }
        match expression.without_parentheses() {
            Expression::StaticMemberExpression(member) => {
                member.property.name == ARGV_LENGTH && self.argv_offset(&member.object).is_some()
            }
            Expression::ComputedMemberExpression(computed) => {
                index_of(&computed.expression).is_some()
                    && matches!(self.argv_offset(&computed.object), Some(Some(_)))
            }
            Expression::CallExpression(call) => {
                let Some((object, method)) = member(&call.callee) else {
                    return false;
                };
                let indexed = method == ARGV_AT
                    && matches!(
                        call.arguments.as_slice(),
                        [index] if index.as_expression().and_then(index_of).is_some()
                    );
                (indexed && matches!(self.argv_offset(object), Some(Some(_))))
                    || (ARGV_SEARCHES.contains(&method) && self.argv_offset(object).is_some())
            }
            _ => false,
        }
    }

    pub(super) fn aliases_argv(
        &self,
        pattern: &BindingPattern<'a>,
        value: &Expression<'a>,
    ) -> bool {
        match pattern {
            BindingPattern::BindingIdentifier(_) => self.argv(value),
            BindingPattern::ArrayPattern(array) => match self.argv_offset(value) {
                Some(Some(offset)) => {
                    array.rest.is_none() || {
                        let first_rest = u32::try_from(array.elements.len()).unwrap_or(u32::MAX);
                        offset.saturating_add(first_rest) >= FIRST_ARGUMENT
                    }
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn runs_node(&self, expression: &Expression<'a>) -> bool {
        match member(expression) {
            Some((object, field)) if EXEC_PATH.contains(&field) => self.process(object),
            _ => match expression.without_parentheses() {
                Expression::ComputedMemberExpression(computed) => {
                    self.argv(&computed.object) && index_of(&computed.expression) == Some(0)
                }
                _ => false,
            },
        }
    }

    pub(super) fn reruns_itself(&self, name: &str, arguments: &[Argument<'a>]) -> bool {
        let at = |index: usize| arguments.get(index).and_then(Argument::as_expression);
        let rest = |from: usize| {
            arguments
                .get(from..)
                .is_none_or(|rest| !self.mentioned(rest))
        };
        if name == FORK {
            return at(0).is_some_and(|path| self.own(path)) && rest(1);
        }
        if !RERUNS.contains(&name) || !at(0).is_some_and(|command| self.runs_node(command)) {
            return false;
        }
        let Some(Expression::ArrayExpression(list)) = at(1).map(Expression::without_parentheses)
        else {
            return false;
        };
        let only_itself = matches!(
            list.elements.as_slice(),
            [only] if only.as_expression().is_some_and(|only| self.own(only))
        );
        only_itself && rest(2)
    }

    pub(super) fn mentions(&self, expression: &Expression<'a>) -> bool {
        let mut scan = Scan::new(self.flow, Mode::Mentions(self.params));
        scan.visit_expression(expression);
        scan.found
    }

    pub(super) fn mentioned(&self, arguments: &[Argument<'a>]) -> bool {
        let mut scan = Scan::new(self.flow, Mode::Mentions(self.params));
        for argument in arguments {
            scan.visit_argument(argument);
        }
        scan.found
    }
}
