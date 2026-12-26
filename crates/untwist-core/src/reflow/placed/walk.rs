use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk_js_mut, VisitJsMut};
use oxc_span::Span;
use oxc_str::Ident;
use oxc_syntax::scope::ScopeFlags;

use super::super::guard_key::guard_key;
use super::super::guards::{
    fixed_point_text, guard_candidate, handed_out, may_hold_a_guard, statement_guard, GuardRecord,
};
use super::super::line_tests::{spelled_tests, tests_in, Joined};
use crate::guard_shape::{holder_read_target, may_be_a_guard, read_target};
use crate::print::Seen;
use crate::print::{function_text, pretty_function_text};
use crate::text::holds_a_line_terminator;

pub(super) const MARKER: &str = "\u{E000}";
pub(crate) const PLACED: Span = Span::new(u32::MAX, u32::MAX);

pub(super) struct Shape {
    pub(super) count: usize,
    pub(super) elided: bool,
    pub(super) wrapped: bool,
    pub(super) objects: Vec<usize>,
}

pub(super) enum Event {
    Enter,
    Exit(usize),
    Candidate,
}

pub(super) struct Target {
    pub(super) text: String,
    pub(super) prefix: &'static str,
    pub(super) printed: String,
}

#[derive(Default)]
pub(super) struct Doubt {
    pub(super) target: bool,
    pub(super) unbroken: bool,
}

struct Test<'a> {
    target: *const Function<'a>,
    joined: String,
}

#[derive(Default)]
struct Tests<'a> {
    seen: usize,
    waiting: Vec<Test<'a>>,
    placed: usize,
    uncertain: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Settled {
    Yes,
    No,
    Contradicted,
}

impl<'a> Tests<'a> {
    fn wait(&mut self, functions: [&Function<'a>; 2], joined: Joined) {
        let texts = functions.into_iter().zip(joined);
        self.waiting.extend(texts.filter_map(|(target, joined)| {
            joined.map(|joined| Test {
                target: std::ptr::from_ref(target),
                joined,
            })
        }));
    }

    fn take(&mut self, function: &Function<'a>) -> Option<String> {
        let at = self
            .waiting
            .iter()
            .position(|test| std::ptr::eq(test.target, function))?;
        Some(self.waiting.swap_remove(at).joined)
    }

    fn settled(&self, printed: &str) -> Settled {
        let alike = !self.uncertain && self.waiting.is_empty();
        match alike && spelled_tests(printed) == self.seen {
            true => Settled::Yes,
            false if self.placed == 0 => Settled::No,
            false => Settled::Contradicted,
        }
    }
}

struct Pending<'a> {
    target: *const Function<'a>,
    compacted: Option<String>,
}

pub(super) struct Placer<'a> {
    alloc: &'a Allocator,
    pub(super) shapes: Vec<Shape>,
    pub(super) events: Vec<Event>,
    pub(super) targets: Vec<Target>,
    pub(super) record: GuardRecord,
    pub(super) doubt: Doubt,
    candidate: bool,
    method: bool,
    pending: Option<Pending<'a>>,
    source: &'a str,
    arrays: usize,
    tests: Tests<'a>,
    pub(super) seen: Seen,
}

fn placed<'a>(alloc: &'a Allocator, name: &'static str) -> BindingIdentifier<'a> {
    BindingIdentifier::new(PLACED, Ident::from(name), &AstBuilder::new(alloc))
}

fn wrapped(element: &ArrayExpressionElement<'_>) -> bool {
    let Some(expression) = element.as_expression() else {
        return false;
    };
    match expression.without_parentheses() {
        Expression::SequenceExpression(_) => true,
        Expression::FunctionExpression(function) => function.pife,
        Expression::ArrowFunctionExpression(arrow) => arrow.pife,
        _ => false,
    }
}

fn shape(array: &ArrayExpression<'_>) -> Shape {
    Shape {
        count: array.elements.len(),
        elided: array
            .elements
            .iter()
            .any(|element| matches!(element, ArrayExpressionElement::Elision(_))),
        wrapped: array.elements.iter().any(wrapped),
        objects: array
            .elements
            .iter()
            .enumerate()
            .filter(|(_, element)| is_an_object(element))
            .map(|(index, _)| index)
            .collect(),
    }
}

fn is_an_object(element: &ArrayExpressionElement<'_>) -> bool {
    element.as_expression().is_some_and(|expression| {
        matches!(
            expression.without_parentheses(),
            Expression::ObjectExpression(_)
        )
    })
}

fn holds_a_branch(statements: &[Statement<'_>]) -> bool {
    for statement in statements {
        if matches!(statement, Statement::IfStatement(_)) {
            return true;
        }
    }
    false
}

fn printed_by_its_keyword(function: &Function<'_>) -> bool {
    function.id.is_none() && !function.generator && !function.declare
}

impl<'a> Placer<'a> {
    pub(super) fn new(alloc: &'a Allocator, source: &'a str) -> Self {
        Placer {
            alloc,
            shapes: Vec::new(),
            events: Vec::new(),
            targets: Vec::new(),
            record: GuardRecord::default(),
            doubt: Doubt::default(),
            candidate: false,
            method: false,
            pending: None,
            source,
            arrays: 0,
            tests: Tests::default(),
            seen: Seen::default(),
        }
    }

    fn note_candidate(&mut self) {
        if !self.candidate {
            self.candidate = true;
            self.events.push(Event::Candidate);
        }
    }

    fn settle(&mut self, init: &Expression<'a>) {
        if self.pending.is_some() {
            return;
        }
        let Some(function) = guard_candidate(init) else {
            return;
        };
        if !may_be_a_guard(function) {
            return;
        }
        if let Some(target) = read_target(function) {
            self.hold(target);
        }
    }

    fn settle_handed_out(&mut self, function: &Function<'a>) {
        if self.pending.is_some() && self.candidate {
            return;
        }
        let Some(target) = handed_out(function) else {
            return;
        };
        if self.pending.is_none() {
            self.hold(target);
        }
        self.note_candidate();
    }

    fn hold(&mut self, target: &Function<'a>) {
        let compacted = self.compacts(target);
        self.pending = Some(Pending {
            target: std::ptr::from_ref(target),
            compacted,
        });
    }

    fn compacts(&mut self, target: &Function<'a>) -> Option<String> {
        let printed = function_text(target, false);
        if !holds_a_line_terminator(&printed) {
            self.doubt.unbroken = true;
            return None;
        }
        let compact = printed.replace('\n', "");
        let key = guard_key(&compact);
        let fixed = fixed_point_text(target, &compact, true);
        match fixed {
            Some(_) => self.record.note_compacted(key),
            None => self.record.note_kept(key),
        }
        fixed
    }

    fn pending_target(&self, function: &Function<'a>) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| std::ptr::eq(pending.target, function))
    }

    pub(super) fn tests_settled(&self, printed: &str) -> Settled {
        self.tests.settled(printed)
    }

    fn in_a_compacted_guard(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| pending.compacted.is_some())
    }

    fn note_tests(&mut self, statements: &[Statement<'a>]) {
        if !holds_a_branch(statements) {
            return;
        }
        for found in tests_in(statements) {
            self.tests.seen += 1;
            if self.in_a_compacted_guard() {
                continue;
            }
            match found.joined(self.source) {
                Some(joined) if self.arrays == 0 || joined == Joined::default() => {
                    self.tests.wait(found.functions, joined);
                }
                _ => self.tests.uncertain = true,
            }
        }
    }

    fn joined_test(&mut self, function: &Function<'a>) -> Option<String> {
        if self.tests.waiting.is_empty() {
            return None;
        }
        let joined = self.tests.take(function)?;
        (!self.in_a_compacted_guard()).then_some(joined)
    }

    fn name(&mut self, function: &mut Function<'a>, compacted: bool) {
        let method = std::mem::take(&mut self.method);
        if method || !printed_by_its_keyword(function) {
            self.doubt.target |= compacted;
            return;
        }
        function.id = Some(placed(self.alloc, if compacted { MARKER } else { "" }));
    }

    fn finish_target(&mut self, function: &Function<'a>) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        if let Some(text) = pending.compacted {
            self.push_target(function, text);
        }
    }

    fn push_target(&mut self, function: &Function<'a>, text: String) {
        let prefix = if function.r#async {
            "async function "
        } else {
            "function "
        };
        self.targets.push(Target {
            text,
            prefix,
            printed: pretty_function_text(function),
        });
    }
}

impl<'a> VisitJsMut<'a> for Placer<'a> {
    fn visit_binding_identifier(&mut self, it: &mut BindingIdentifier<'a>) {
        self.seen.numbers.binding(it.name.as_str());
    }

    fn visit_numeric_literal(&mut self, it: &mut NumericLiteral<'a>) {
        self.seen.numbers.literal(it.value);
    }

    fn visit_call_expression(&mut self, it: &mut CallExpression<'a>) {
        self.seen.numbers.call(it);
        walk_js_mut::walk_call_expression(self, it);
    }

    fn visit_jsx_element(&mut self, it: &mut JSXElement<'a>) {
        self.seen.jsx = true;
        walk_js_mut::walk_jsx_element(self, it);
    }

    fn visit_jsx_fragment(&mut self, it: &mut JSXFragment<'a>) {
        self.seen.jsx = true;
        walk_js_mut::walk_jsx_fragment(self, it);
    }

    fn visit_property_key(&mut self, it: &mut PropertyKey<'a>) {
        self.seen.numbers.key(it);
        walk_js_mut::walk_property_key(self, it);
    }

    fn visit_with_statement(&mut self, it: &mut WithStatement<'a>) {
        self.seen.numbers.with_statement();
        walk_js_mut::walk_with_statement(self, it);
    }

    fn visit_function(&mut self, it: &mut Function<'a>, flags: ScopeFlags) {
        self.settle_handed_out(it);
        let target = self.pending_target(it);
        let test = self.joined_test(it);
        let compacted = target && self.in_a_compacted_guard();
        self.name(it, compacted || test.is_some());
        walk_js_mut::walk_function(self, it, flags);
        if target {
            self.finish_target(it);
        }
        if let Some(joined) = test {
            self.tests.placed += 1;
            self.push_target(it, joined);
        }
    }

    fn visit_function_body(&mut self, it: &mut FunctionBody<'a>) {
        self.note_tests(&it.statements);
        walk_js_mut::walk_function_body(self, it);
    }

    fn visit_block_statement(&mut self, it: &mut BlockStatement<'a>) {
        self.note_tests(&it.body);
        walk_js_mut::walk_block_statement(self, it);
    }

    fn visit_object_property(&mut self, it: &mut ObjectProperty<'a>) {
        let method = it.method || it.kind != PropertyKind::Init;
        self.visit_property_key(&mut it.key);
        self.method = method && matches!(it.value, Expression::FunctionExpression(_));
        self.visit_expression(&mut it.value);
    }

    fn visit_method_definition(&mut self, it: &mut MethodDefinition<'a>) {
        self.visit_decorators(&mut it.decorators);
        self.visit_property_key(&mut it.key);
        self.method = true;
        self.visit_function(&mut it.value, ScopeFlags::Function);
    }

    fn visit_array_expression(&mut self, it: &mut ArrayExpression<'a>) {
        if it.elements.len() <= 2 {
            walk_js_mut::walk_array_expression(self, it);
            return;
        }
        let index = self.shapes.len();
        self.shapes.push(shape(it));
        self.events.push(Event::Enter);
        self.arrays += 1;
        walk_js_mut::walk_array_expression(self, it);
        self.arrays -= 1;
        self.events.push(Event::Exit(index));
    }

    fn visit_variable_declarator(&mut self, it: &mut VariableDeclarator<'a>) {
        if may_hold_a_guard(it.init.as_ref()) {
            if let Some(init) = &it.init {
                self.settle(init);
            }
        }
        walk_js_mut::walk_variable_declarator(self, it);
    }

    fn visit_expression_statement(&mut self, it: &mut ExpressionStatement<'a>) {
        if let Some(init) = statement_guard(it) {
            self.settle(init);
        }
        walk_js_mut::walk_expression_statement(self, it);
    }

    fn visit_object_expression(&mut self, it: &mut ObjectExpression<'a>) {
        if self.pending.is_none() {
            if let Some(target) = holder_read_target(it) {
                self.note_candidate();
                let compacted = self.compacts(target);
                self.pending = Some(Pending {
                    target: std::ptr::from_ref(target),
                    compacted,
                });
            }
        }
        walk_js_mut::walk_object_expression(self, it);
    }
}

struct Restorer;

impl<'a> VisitJsMut<'a> for Restorer {
    fn visit_function(&mut self, it: &mut Function<'a>, flags: ScopeFlags) {
        if it.id.as_ref().is_some_and(|id| id.span == PLACED) {
            it.id = None;
        }
        walk_js_mut::walk_function(self, it, flags);
    }
}

pub(super) fn restore(program: &mut Program<'_>) {
    Restorer.visit_program(program);
}

#[cfg(test)]
mod unit_tests {
    use super::{Settled, Test, Tests};

    const SPELLED: &str = "(\"\\n\") === -1";

    fn tests<'a>(waiting: usize, placed: usize) -> Tests<'a> {
        let waiting = (0..waiting).map(|_| Test {
            target: std::ptr::null(),
            joined: String::new(),
        });
        Tests {
            seen: 1,
            waiting: waiting.collect(),
            placed,
            uncertain: false,
        }
    }

    #[test]
    fn a_test_whose_function_was_never_visited_is_not_settled() {
        assert!(tests(0, 2).settled(SPELLED) == Settled::Yes);
        assert!(tests(2, 0).settled(SPELLED) == Settled::No);
        assert!(tests(1, 1).settled(SPELLED) == Settled::Contradicted);
    }
}
