use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::FxHashMap;

use crate::primitive_names::runs_in_the_declaring_function;
use crate::probe::expression_contains;
use crate::wrapper_args::{is_arithmetic, SiteView};
use crate::wrapper_calls::is_substitutable_argument;

pub(crate) const ALWAYS_DECLARED: [&str; 3] = ["undefined", "NaN", "Infinity"];

#[derive(Default)]
pub(crate) struct LexicalEnds {
    ends: FxHashMap<SymbolId, u32>,
    params: FxHashMap<SymbolId, Span>,
    end: u32,
}

impl<'a> VisitJs<'a> for LexicalEnds {
    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if it.kind.is_lexical() {
            for declarator in &it.declarations {
                self.end = declarator.span.end;
                self.visit_binding_pattern(&declarator.id);
                self.end = 0;
            }
        }
        walk_js::walk_variable_declaration(self, it);
    }

    fn visit_formal_parameters(&mut self, it: &FormalParameters<'a>) {
        let patterns = it
            .items
            .iter()
            .map(|param| &param.pattern)
            .chain(it.rest.iter().map(|rest| &rest.rest.argument));
        for pattern in patterns {
            for id in pattern.get_binding_identifiers() {
                if let Some(symbol) = id.symbol_id.get() {
                    self.params.insert(symbol, it.span);
                }
            }
        }
        walk_js::walk_formal_parameters(self, it);
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if let (Some(symbol), true) = (it.symbol_id.get(), self.end > 0) {
            self.ends.insert(symbol, self.end);
        }
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        if let (Some(symbol), true) = (
            it.id.as_ref().and_then(|id| id.symbol_id.get()),
            it.is_declaration(),
        ) {
            self.ends.insert(symbol, it.span.end);
        }
        walk_js::walk_class(self, it);
    }
}

pub(crate) fn lexical_ends(program: &Program<'_>) -> LexicalEnds {
    let mut ends = LexicalEnds::default();
    ends.visit_program(program);
    ends
}

fn is_lexical(scoping: &Scoping, symbol: SymbolId) -> bool {
    let flags = scoping.symbol_flags(symbol);
    flags.intersects(SymbolFlags::BlockScopedVariable | SymbolFlags::Class)
        && !flags.intersects(SymbolFlags::Function | SymbolFlags::CatchVariable)
}

pub(crate) fn any_argument_reads_a_lexical(
    arguments: &AVec<'_, Argument<'_>>,
    scoping: &Scoping,
) -> bool {
    let reads = |expression: &Expression<'_>| {
        let Expression::Identifier(id) = expression else {
            return false;
        };
        id.reference_id
            .get()
            .and_then(|reference| scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| is_lexical(scoping, symbol))
    };
    arguments
        .iter()
        .filter_map(Argument::as_expression)
        .any(|expression| expression_contains(expression, reads))
}

pub(crate) struct Declared<'r> {
    pub(crate) scoping: &'r Scoping,
    pub(crate) lexical: &'r LexicalEnds,
    pub(crate) view: &'r SiteView<'r>,
}

impl Declared<'_> {
    fn may_be_in_its_dead_zone(&self, id: &IdentifierReference<'_>, symbol: SymbolId) -> bool {
        let scoping = self.scoping;
        if self
            .lexical
            .params
            .get(&symbol)
            .is_some_and(|params| params.start <= id.span.start && id.span.end <= params.end)
        {
            return true;
        }
        if !is_lexical(scoping, symbol) || self.view.holds_a_primitive(id) {
            return false;
        }
        let Some(reference) = id.reference_id.get() else {
            return true;
        };
        let after = self
            .lexical
            .ends
            .get(&symbol)
            .is_some_and(|end| *end <= id.span.start);
        !(after
            && runs_in_the_declaring_function(
                scoping,
                scoping.symbol_scope_id(symbol),
                scoping.get_reference(reference).scope_id(),
            ))
    }

    fn reads_an_undeclared_name(&self, expr: &Expression<'_>) -> bool {
        let scoping = self.scoping;
        let resolved = |id: &IdentifierReference<'_>| {
            id.reference_id
                .get()
                .and_then(|reference| scoping.get_reference(reference).symbol_id())
        };
        match expr.without_parentheses() {
            Expression::Identifier(id) => match resolved(id) {
                None => !ALWAYS_DECLARED.contains(&id.name.as_str()),
                Some(symbol) => self.may_be_in_its_dead_zone(id, symbol),
            },
            Expression::UnaryExpression(unary)
                if unary.operator == UnaryOperator::Typeof
                    && matches!(
                        unary.argument.without_parentheses(),
                        Expression::Identifier(id) if resolved(id).is_none()
                    ) =>
            {
                false
            }
            Expression::UnaryExpression(unary) => self.reads_an_undeclared_name(&unary.argument),
            Expression::BinaryExpression(binary) => {
                self.reads_an_undeclared_name(&binary.left)
                    || self.reads_an_undeclared_name(&binary.right)
            }
            Expression::CallExpression(call) => {
                self.reads_an_undeclared_name(&call.callee)
                    || call
                        .arguments
                        .iter()
                        .filter_map(Argument::as_expression)
                        .any(|argument| self.reads_an_undeclared_name(argument))
            }
            _ => false,
        }
    }

    pub(crate) fn any_argument(&self, arguments: &AVec<'_, Argument<'_>>) -> bool {
        arguments
            .iter()
            .filter_map(Argument::as_expression)
            .filter(|expression| {
                is_substitutable_argument(expression) || expression_contains(expression, is_a_write)
            })
            .any(|expression| self.reads_an_undeclared_name(expression))
    }
}

fn is_a_write(expression: &Expression<'_>) -> bool {
    matches!(expression, Expression::AssignmentExpression(_))
}

pub(crate) fn any_argument_tests_an_object(arguments: &AVec<'_, Argument<'_>>) -> bool {
    let tests = |expression: &Expression<'_>| matches!(expression, Expression::BinaryExpression(binary) if !is_arithmetic(binary.operator));
    arguments
        .iter()
        .filter_map(Argument::as_expression)
        .any(|expression| expression_contains(expression, tests))
}
