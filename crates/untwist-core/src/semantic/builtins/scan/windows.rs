use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::semantic::{window_escapes_elsewhere, window_written_elsewhere};

use super::keys::{literal_text, ConstKeys};
use super::reach::{call_of, key_of, member_of, Key, CODE_RUNNERS, TIMERS};
use super::{Builtins, Scan, This, GLOBAL_OBJECTS};

const WINDOW_CALLS: [&str; 2] = ["open", PATH_CALL];

const WINDOW_ROUTES: [&str; 9] = [
    "defaultView",
    "contentWindow",
    "currentTarget",
    "target",
    "srcElement",
    "view",
    "source",
    "opener",
    "ownerGlobal",
];

const PATH_CALL: &str = "composedPath";

const ITEM_METHODS: [&str; 7] = [
    "pop",
    "shift",
    "at",
    "find",
    "findLast",
    "reduce",
    "reduceRight",
];

const PLAIN_METHODS: [&str; 11] = [
    "includes",
    "indexOf",
    "lastIndexOf",
    "findIndex",
    "findLastIndex",
    "some",
    "every",
    "join",
    "forEach",
    "push",
    "unshift",
];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Holds {
    Window(SymbolId),
    Path(SymbolId),
}

#[derive(Default)]
pub(super) struct WindowLocals(FxHashSet<Holds>);

impl WindowLocals {
    pub(super) fn contains(&self, holds: Holds) -> bool {
        self.0.contains(&holds)
    }
}

impl Holds {
    fn slot(self) -> usize {
        match self {
            Holds::Window(symbol) => symbol.index() * 2,
            Holds::Path(symbol) => symbol.index() * 2 + 1,
        }
    }

    fn at_slot(slot: usize) -> Self {
        let symbol = SymbolId::from_usize(slot / 2);
        match slot % 2 {
            0 => Holds::Window(symbol),
            _ => Holds::Path(symbol),
        }
    }
}

const WORD: usize = u64::BITS as usize;

pub(super) fn defer(deferred: &mut Vec<u64>, holds: Holds) {
    let index = holds.slot();
    if deferred.len() <= index / WORD {
        deferred.resize(index / WORD + 1, 0);
    }
    deferred[index / WORD] |= 1 << (index % WORD);
}

pub(super) fn is_route(name: &str) -> bool {
    WINDOW_ROUTES.contains(&name) || GLOBAL_OBJECTS.contains(&name)
}

fn routes_through(key: Key<'_>) -> bool {
    matches!(key, Key::Name(name) if is_route(name))
}

pub(super) fn is_route_key(
    key: &PropertyKey<'_>,
    text_of: impl Fn(&Expression<'_>) -> Option<String>,
) -> bool {
    match key.static_name() {
        Some(name) => name.as_str().is_some_and(is_route),
        None => key
            .as_expression()
            .and_then(text_of)
            .is_some_and(|name| is_route(&name)),
    }
}

pub(super) fn bound_target<'e, 'a>(
    target: &'e AssignmentTargetMaybeDefault<'a>,
) -> Option<&'e AssignmentTarget<'a>> {
    match target {
        AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(with) => Some(&with.binding),
        other => other.as_assignment_target(),
    }
}

fn calls_for_a_window(expression: &Expression<'_>) -> bool {
    let Some(call) = call_of(expression) else {
        return false;
    };
    match call.callee.without_parentheses() {
        Expression::Identifier(id) => WINDOW_CALLS.contains(&id.name.as_str()),
        other => member_of(other).is_some_and(|(_, key)| match key {
            Key::Name(name) => WINDOW_CALLS.contains(&name),
            Key::Other => false,
            Key::Unknown(key) => {
                literal_text(key).is_none_or(|name| WINDOW_CALLS.contains(&name.as_str()))
            }
        }),
    }
}

fn is_key_one_of(key: Key<'_>, names: &[&str]) -> bool {
    match key {
        Key::Name(name) => names.contains(&name),
        Key::Unknown(key) => literal_text(key).is_some_and(|name| names.contains(&name.as_str())),
        Key::Other => false,
    }
}

fn method_call<'e, 'a>(expression: &'e Expression<'a>) -> Option<(&'e Expression<'a>, Key<'e>)> {
    member_of(&call_of(expression)?.callee)
}

fn bound_symbol(pattern: &BindingPattern<'_>) -> Option<SymbolId> {
    match pattern {
        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
        BindingPattern::AssignmentPattern(assignment) => bound_symbol(&assignment.left),
        _ => None,
    }
}

const LIST_PARAM: usize = 2;

fn callback_params(argument: &Argument<'_>) -> Vec<Holds> {
    let params = match argument
        .as_expression()
        .map(Expression::without_parentheses)
    {
        Some(Expression::ArrowFunctionExpression(arrow)) => &arrow.params,
        Some(Expression::FunctionExpression(function)) => &function.params,
        _ => return Vec::new(),
    };
    params
        .items
        .iter()
        .enumerate()
        .filter_map(|(index, param)| Some((index, bound_symbol(&param.pattern)?)))
        .flat_map(|(index, symbol)| {
            let list = (index >= LIST_PARAM).then_some(Holds::Path(symbol));
            [Some(Holds::Window(symbol)), list]
        })
        .flatten()
        .collect()
}

type IsLocalPath<'l> = &'l mut dyn FnMut(&IdentifierReference<'_>) -> bool;

fn is_a_path(expression: &Expression<'_>, is_local: IsLocalPath<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::Identifier(id) => is_local(id),
        Expression::LogicalExpression(logical) => {
            is_a_path(&logical.left, is_local) || is_a_path(&logical.right, is_local)
        }
        Expression::ConditionalExpression(choice) => {
            is_a_path(&choice.consequent, is_local) || is_a_path(&choice.alternate, is_local)
        }
        Expression::AssignmentExpression(assignment) => is_a_path(&assignment.right, is_local),
        other => method_call(other).is_some_and(|(object, key)| {
            is_key_one_of(key, &[PATH_CALL])
                || (!is_key_one_of(key, &ITEM_METHODS)
                    && !is_key_one_of(key, &PLAIN_METHODS)
                    && is_a_path(object, is_local))
        }),
    }
}

fn is_index(key: Key<'_>) -> bool {
    match key {
        Key::Name(name) => name.bytes().all(|byte| byte.is_ascii_digit()),
        Key::Unknown(_) => true,
        Key::Other => false,
    }
}

fn comes_from_a_path(expression: &Expression<'_>, is_local: IsLocalPath<'_>) -> bool {
    match method_call(expression) {
        Some((object, key)) => !is_key_one_of(key, &PLAIN_METHODS) && is_a_path(object, is_local),
        None => member_of(expression)
            .is_some_and(|(object, key)| is_index(key) && is_a_path(object, is_local)),
    }
}

pub(super) fn window_locals(
    program: &Program<'_>,
    scoping: &Scoping,
    consts: &ConstKeys,
) -> WindowLocals {
    let mut windows = Windows {
        scoping,
        consts,
        links: FxHashMap::default(),
        found: Vec::new(),
    };
    windows.visit_program(program);
    windows.follow_links()
}

struct Windows<'s> {
    scoping: &'s Scoping,
    consts: &'s ConstKeys,
    links: FxHashMap<Holds, Vec<Holds>>,
    found: Vec<Holds>,
}

impl Windows<'_> {
    fn symbol_of(&self, id: &IdentifierReference<'_>) -> Option<SymbolId> {
        id.reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
    }

    fn follow_links(mut self) -> WindowLocals {
        let mut locals = WindowLocals::default();
        while let Some(holds) = self.found.pop() {
            if locals.0.insert(holds) {
                self.found
                    .extend(self.links.get(&holds).into_iter().flatten());
            }
        }
        locals
    }

    fn holds_window(&self, expression: &Expression<'_>, sources: &mut Vec<Holds>) -> bool {
        match expression.without_parentheses() {
            Expression::Identifier(id) => match self.symbol_of(id) {
                Some(symbol) => {
                    sources.push(Holds::Window(symbol));
                    false
                }
                None => is_route(id.name.as_str()),
            },
            Expression::ConditionalExpression(conditional) => {
                self.holds_window(&conditional.consequent, sources)
                    || self.holds_window(&conditional.alternate, sources)
            }
            Expression::LogicalExpression(logical) => {
                self.holds_window(&logical.left, sources)
                    || self.holds_window(&logical.right, sources)
            }
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .last()
                .is_some_and(|last| self.holds_window(last, sources)),
            Expression::AssignmentExpression(assignment) => {
                self.holds_window(&assignment.right, sources)
            }
            other if calls_for_a_window(other) => true,
            other if comes_from_a_path(other, &mut |id| self.note_path(id, sources)) => true,
            other => member_of(other).is_some_and(|(object, key)| match key {
                Key::Other => self.holds_window(object, sources),
                Key::Unknown(key) => self.key_text(key).is_some_and(|name| is_route(&name)),
                Key::Name(_) => routes_through(key),
            }),
        }
    }

    fn note_path(&self, id: &IdentifierReference<'_>, sources: &mut Vec<Holds>) -> bool {
        sources.extend(self.symbol_of(id).map(Holds::Path));
        false
    }

    fn holds_path(&self, expression: &Expression<'_>, sources: &mut Vec<Holds>) -> bool {
        is_a_path(expression, &mut |id| self.note_path(id, sources))
    }

    fn add_callbacks(&mut self, list: &Expression<'_>, arguments: &[Argument<'_>]) {
        let params: Vec<Holds> = arguments.iter().flat_map(callback_params).collect();
        if params.is_empty() {
            return;
        }
        let mut sources = Vec::new();
        let is_found = self.holds_path(list, &mut sources);
        for param in params {
            self.link(param, is_found, &sources);
        }
    }

    fn link(&mut self, holds: Holds, is_found: bool, sources: &[Holds]) {
        if is_found {
            self.found.push(holds);
            return;
        }
        for &source in sources {
            self.links.entry(source).or_default().push(holds);
        }
    }

    fn key_text(&self, key: &Expression<'_>) -> Option<String> {
        if let Some(text) = literal_text(key) {
            return Some(text);
        }
        let Expression::Identifier(id) = key.without_parentheses() else {
            return None;
        };
        self.consts.get(&self.symbol_of(id)?).cloned()
    }

    fn add_value(&mut self, symbol: Option<SymbolId>, value: &Expression<'_>) {
        let Some(symbol) = symbol else {
            return;
        };
        let mut sources = Vec::new();
        let is_window = self.holds_window(value, &mut sources);
        self.link(Holds::Window(symbol), is_window, &sources);
        sources.clear();
        let is_path = self.holds_path(value, &mut sources);
        self.link(Holds::Path(symbol), is_path, &sources);
    }

    fn add(&mut self, symbol: Option<SymbolId>) {
        self.found.extend(symbol.map(Holds::Window));
    }

    fn add_target(&mut self, target: &AssignmentTargetMaybeDefault<'_>) {
        if let Some(AssignmentTarget::AssignmentTargetIdentifier(id)) = bound_target(target) {
            self.add(self.symbol_of(id));
        }
    }
}

impl<'a> VisitJs<'a> for Windows<'_> {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Some((object, _)) = member_of(&it.callee) {
            self.add_callbacks(object, &it.arguments);
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            self.add_value(id.symbol_id.get(), init);
        }
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if let AssignmentTarget::AssignmentTargetIdentifier(id) = &it.left {
            self.add_value(self.symbol_of(id), &it.right);
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_binding_property(&mut self, it: &BindingProperty<'a>) {
        if is_route_key(&it.key, |key| self.key_text(key)) {
            self.add(bound_symbol(&it.value));
        }
        walk_js::walk_binding_property(self, it);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        it: &AssignmentTargetPropertyProperty<'a>,
    ) {
        if is_route_key(&it.name, |key| self.key_text(key)) {
            self.add_target(&it.binding);
        }
        walk_js::walk_assignment_target_property_property(self, it);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        it: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        if is_route(it.binding.name.as_str()) {
            self.add(self.symbol_of(&it.binding));
        }
        walk_js::walk_assignment_target_property_identifier(self, it);
    }
}

impl Scan<'_> {
    fn takes_from_a_path(&self, expression: &Expression<'_>) -> bool {
        comes_from_a_path(expression, &mut |id| {
            self.symbol_of(id)
                .is_some_and(|symbol| self.window_holds(Holds::Path(symbol)))
        })
    }

    pub(super) fn property_route(&self, key: &PropertyKey<'_>) -> bool {
        is_route_key(key, |key| self.known_key(key))
    }

    pub(super) fn may_be_window(&self, expression: &Expression<'_>) -> bool {
        match expression.without_parentheses() {
            Expression::Identifier(id) => {
                self.global_named(id, &GLOBAL_OBJECTS)
                    || id
                        .reference_id
                        .get()
                        .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                        .map_or(is_route(id.name.as_str()), |symbol| {
                            self.window_local(symbol)
                        })
            }
            Expression::ThisExpression(_) => self.this_value() != This::NotGlobal,
            Expression::ConditionalExpression(conditional) => {
                self.may_be_window(&conditional.consequent)
                    || self.may_be_window(&conditional.alternate)
            }
            Expression::LogicalExpression(logical) => {
                self.may_be_window(&logical.left) || self.may_be_window(&logical.right)
            }
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .last()
                .is_some_and(|last| self.may_be_window(last)),
            Expression::AssignmentExpression(assignment) => self.may_be_window(&assignment.right),
            other if calls_for_a_window(other) || self.takes_from_a_path(other) => true,
            other => member_of(other).is_some_and(|(object, key)| match key {
                Key::Other => self.may_be_window(object),
                Key::Unknown(key) => self.known_key(key).is_some_and(|name| is_route(&name)),
                Key::Name(_) => routes_through(key),
            }),
        }
    }

    pub(super) fn window_value(&self, expression: &Expression<'_>) -> bool {
        match expression.without_parentheses() {
            Expression::Identifier(id) => {
                !self.global_named(id, &GLOBAL_OBJECTS) && self.may_be_window(expression)
            }
            Expression::ThisExpression(_)
            | Expression::ConditionalExpression(_)
            | Expression::LogicalExpression(_)
            | Expression::SequenceExpression(_)
            | Expression::AssignmentExpression(_) => false,
            other => self.may_be_window(other),
        }
    }

    pub(super) fn is_window_slot(&self, name: &str) -> bool {
        self.is_builtin_root_name(name)
            || GLOBAL_OBJECTS.contains(&name)
            || CODE_RUNNERS.contains(&name)
            || TIMERS.contains(&name)
    }

    pub(super) fn writes_window_key(
        &self,
        object: &Expression<'_>,
        key: Option<&Expression<'_>>,
    ) -> bool {
        let known;
        let name = match key.map(|key| self.sharpen(key_of(key))) {
            Some(Key::Other) => return false,
            Some(Key::Name(name)) => Some(name),
            Some(Key::Unknown(key)) => {
                known = self.known_key(key);
                known.as_deref()
            }
            None => None,
        };
        self.judged_write(object, name)
    }

    pub(super) fn writes_window_name(&self, object: &Expression<'_>, name: &str) -> bool {
        self.judged_write(object, Some(name))
    }

    fn judged_write(&self, object: &Expression<'_>, name: Option<&str>) -> bool {
        if name.is_some_and(|name| !self.is_window_slot(name)) {
            return false;
        }
        let window = self.may_be_window(object);
        if !window {
            self.note_write(object, name);
        }
        window
    }

    fn note_write(&self, object: &Expression<'_>, name: Option<&str>) {
        let symbol = match object.without_parentheses() {
            Expression::Identifier(id) => id
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id()),
            _ => None,
        };
        if let Some(symbol) = symbol.filter(|_| self.flow) {
            self.store_writes.borrow_mut().insert(symbol);
            return;
        }
        self.window_writes.set(true);
        match name.filter(|name| symbol.is_none() && self.is_plain_builtin(name)) {
            Some(name) if self.flow => {
                self.names_written.borrow_mut().insert(name.to_string());
            }
            Some(_) => {}
            None => self.any_name_written.set(true),
        }
    }

    fn is_plain_builtin(&self, name: &str) -> bool {
        self.is_builtin_root_name(name)
            && !GLOBAL_OBJECTS.contains(&name)
            && !CODE_RUNNERS.contains(&name)
            && !TIMERS.contains(&name)
    }

    pub(super) fn escapes_now(&self, expression: &Expression<'_>) -> bool {
        self.deferring.set(self.lazy);
        let escapes = self.window_value(expression);
        self.deferring.set(false);
        escapes
    }

    pub(super) fn deferred_escape(&self) -> bool {
        let deferred = self.deferred.take();
        deferred.iter().enumerate().any(|(word, bits)| {
            (0..WORD)
                .filter(|bit| bits & (1 << bit) != 0)
                .any(|bit| self.window_holds(Holds::at_slot(word * WORD + bit)))
        })
    }

    pub(super) fn settle_window_flows(&mut self) {
        let open = !self.writes_only && self.verdict == Builtins::Intact;
        let elsewhere = window_written_elsewhere();
        let written = self.window_writes.get() || elsewhere;
        if open && written && !self.window_escaped && self.deferred_escape() {
            self.window_escaped = true;
        }
        let met_elsewhere =
            window_escapes_elsewhere() && (self.any_name_written.get() || elsewhere);
        let joined = (self.window_escaped && written) || met_elsewhere;
        if joined && !self.is_closed() {
            self.not_allowed();
        }
    }
}
