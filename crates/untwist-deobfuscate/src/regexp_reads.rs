use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast::AstKind;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{BinaryOperator, LogicalOperator};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::parse::{has_error, parse_program};
use untwist_core::semantic::build_scoping;
use untwist_core::visit_js::VisitJs;

mod code_text;
mod facts;

use facts::{Facts, Key};

const REGEXP: &str = "RegExp";
const CONSTRUCTOR: &str = "constructor";
const REFLECTORS: [&str; 2] = ["Object", "Reflect"];
const STATICS: [&str; 21] = [
    "$1",
    "$2",
    "$3",
    "$4",
    "$5",
    "$6",
    "$7",
    "$8",
    "$9",
    "$_",
    "$&",
    "$+",
    "$`",
    "$'",
    "$*",
    "input",
    "lastMatch",
    "lastParen",
    "leftContext",
    "rightContext",
    "multiline",
];

fn names_a_static(name: &str) -> bool {
    STATICS.contains(&name)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StaticsReads {
    reads: bool,
    hands_on: bool,
    reads_a_key: bool,
}

impl StaticsReads {
    const EVERY: Self = Self {
        reads: true,
        hands_on: true,
        reads_a_key: true,
    };

    pub fn of(code: &str) -> Self {
        reads_within(code, 0)
    }

    pub fn joined(self, other: Self) -> Self {
        Self {
            reads: self.reads || other.reads,
            hands_on: self.hands_on || other.hands_on,
            reads_a_key: self.reads_a_key || other.reads_a_key,
        }
    }

    pub fn possible(self) -> bool {
        self.reads || (self.hands_on && self.reads_a_key)
    }
}

fn reads_within(code: &str, depth: usize) -> StaticsReads {
    let alloc = Allocator::default();
    let parsed = parse_program(&alloc, code);
    if has_error(&parsed.diagnostics) {
        return StaticsReads::EVERY;
    }
    reads_of(&parsed.program, depth)
}

fn reads_of(program: &Program<'_>, depth: usize) -> StaticsReads {
    let scoping = build_scoping(program).scoping;
    let mut reads = Reads {
        facts: Facts::of(program, &scoping),
        settled: FxHashSet::default(),
        found: StaticsReads::default(),
        depth,
    };
    reads.visit_program(program);
    reads.found
}

struct Reads<'s> {
    facts: Facts<'s>,
    settled: FxHashSet<Span>,
    found: StaticsReads,
    depth: usize,
}

fn compares(operator: BinaryOperator) -> bool {
    operator.is_equality() || operator == BinaryOperator::Instanceof
}

impl Reads<'_> {
    fn settle(&mut self, expression: &Expression<'_>) {
        self.settled.insert(expression.without_parentheses().span());
    }

    fn read_key(&mut self, on_regexp: bool, key: Key) {
        if matches!(key, Key::Other) {
            return;
        }
        self.found.reads |= on_regexp;
        self.found.reads_a_key = true;
    }

    fn member(&mut self, object: &Expression<'_>, key: Key) {
        let on_regexp = self.facts.may_be_regexp(object);
        if on_regexp {
            self.settle(object);
        }
        self.read_key(on_regexp, key);
    }

    fn handed_on(&mut self, expression: &Expression<'_>) {
        let settled = self.settled.contains(&expression.span());
        self.found.hands_on |= !settled && self.facts.may_be_regexp(expression);
        self.found.reads |= !settled && self.facts.runs_code(expression);
    }

    fn call(&mut self, callee: &Expression<'_>, arguments: &[Argument<'_>]) {
        self.settle(callee);
        self.reflected(callee, arguments);
        self.run_as_code(callee, arguments);
    }

    fn reflected(&mut self, callee: &Expression<'_>, arguments: &[Argument<'_>]) {
        let reflects = callee
            .without_parentheses()
            .as_member_expression()
            .is_some_and(|member| self.facts.is_unbound(member.object(), &REFLECTORS));
        self.found.reads |= reflects
            && arguments
                .iter()
                .filter_map(Argument::as_expression)
                .any(|argument| self.facts.may_be_regexp(argument));
    }

    fn pattern(&mut self, pattern: &BindingPattern<'_>, init: &Expression<'_>) {
        if !self.facts.may_be_regexp(init) {
            return;
        }
        match pattern {
            BindingPattern::BindingIdentifier(_) => self.settle(init),
            _ => self.found.reads = true,
        }
    }

    fn assignment(&mut self, assign: &AssignmentExpression<'_>) {
        if let Some(target) = assign.left.as_simple_assignment_target() {
            self.settled.insert(target.span());
        }
        if !self.facts.may_be_regexp(&assign.right) {
            return;
        }
        match &assign.left {
            AssignmentTarget::AssignmentTargetIdentifier(id) if self.facts.symbol(id).is_some() => {
                self.settle(&assign.right);
            }
            AssignmentTarget::ObjectAssignmentTarget(_) => self.found.reads = true,
            _ => {}
        }
    }

    fn property(&mut self, name: Option<&str>) {
        match name {
            Some(REGEXP | CONSTRUCTOR) => self.found.hands_on = true,
            Some(name) => self.found.reads_a_key |= names_a_static(name),
            None => self.found.reads_a_key = true,
        }
    }

    fn settle_tested(&mut self, kind: AstKind<'_>) {
        match kind {
            AstKind::BinaryExpression(binary) if compares(binary.operator) => {
                self.settle(&binary.left);
                self.settle(&binary.right);
            }
            AstKind::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
                self.settle(&logical.left);
            }
            AstKind::UnaryExpression(unary) => self.settle(&unary.argument),
            AstKind::ConditionalExpression(choice) => self.settle(&choice.test),
            AstKind::IfStatement(choice) => self.settle(&choice.test),
            AstKind::ExpressionStatement(statement) => self.settle(&statement.expression),
            _ => {}
        }
    }

    fn judge(&mut self, kind: AstKind<'_>) {
        self.settle_tested(kind);
        match kind {
            AstKind::StaticMemberExpression(member) => {
                self.member(&member.object, Key::named(member.property.name.as_str()));
            }
            AstKind::ComputedMemberExpression(member) => {
                self.member(&member.object, self.facts.key(&member.expression));
            }
            AstKind::CallExpression(call) => self.call(&call.callee, &call.arguments),
            AstKind::NewExpression(made) => self.call(&made.callee, &made.arguments),
            AstKind::VariableDeclarator(declarator) => {
                if let Some(init) = &declarator.init {
                    self.pattern(&declarator.id, init);
                }
            }
            AstKind::AssignmentExpression(assign) => self.assignment(assign),
            AstKind::SpreadElement(spread) => {
                self.found.reads |= self.facts.may_be_regexp(&spread.argument);
            }
            AstKind::BindingProperty(property) => {
                self.property(self.facts.property_name(&property.key).as_deref());
            }
            AstKind::AssignmentTargetPropertyIdentifier(property) => {
                self.property(Some(property.binding.name.as_str()));
            }
            AstKind::AssignmentTargetPropertyProperty(property) => {
                self.property(self.facts.property_name(&property.name).as_deref());
            }
            AstKind::StringLiteral(text) => {
                self.found.reads_a_key |= text.value.as_str().is_some_and(names_a_static);
            }
            AstKind::IdentifierReference(id) => {
                self.found.reads_a_key |=
                    self.facts.symbol(id).is_none() && names_a_static(id.name.as_str());
            }
            _ => {}
        }
    }
}

impl<'a> VisitJs<'a> for Reads<'_> {
    untwist_core::hooks!(enter_node, visit_expression);

    fn enter_node(&mut self, kind: AstKind<'a>) {
        self.judge(kind);
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        self.handed_on(it);
        untwist_core::visit_js::walk_js::walk_expression(self, it);
    }
}

#[cfg(test)]
mod tests;
