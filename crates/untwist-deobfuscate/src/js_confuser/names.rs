use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_eval::fold::Const;

use super::canon::Lens;

pub(super) struct Names<'s> {
    scoping: &'s Scoping,
    literals: Option<(SymbolId, Vec<Const>)>,
    noops: FxHashSet<SymbolId>,
}

impl<'s> Names<'s> {
    pub(super) fn lens(&self) -> Lens<'_> {
        Lens {
            scoping: self.scoping,
            literals: self
                .literals
                .as_ref()
                .map(|(array, values)| (*array, values.as_slice())),
            noops: &self.noops,
            template: false,
        }
    }

    pub(super) fn is_noop(&self, symbol: SymbolId) -> bool {
        self.noops.contains(&symbol)
    }

    pub(super) fn noops(&self) -> FxHashSet<SymbolId> {
        self.noops.clone()
    }

    pub(super) fn with_literals(mut self, array: SymbolId, values: &[Const]) -> Self {
        self.literals = Some((array, values.to_vec()));
        self
    }
}

fn simple(params: &FormalParameters<'_>) -> bool {
    params.rest.is_none()
        && params.items.iter().all(|p| {
            p.initializer.is_none() && matches!(p.pattern, BindingPattern::BindingIdentifier(_))
        })
}

fn empty_function(function: &Function<'_>) -> bool {
    !function.r#async
        && !function.generator
        && simple(&function.params)
        && function
            .body
            .as_ref()
            .is_some_and(|b| b.statements.is_empty() && b.directives.is_empty())
}

fn redefines_itself(statement: &Statement<'_>, own: SymbolId, scoping: &Scoping) -> bool {
    let Statement::ExpressionStatement(statement) = statement else {
        return false;
    };
    let Expression::AssignmentExpression(assign) = &statement.expression else {
        return false;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(target) = &assign.left else {
        return false;
    };
    let Expression::FunctionExpression(replacement) = &assign.right else {
        return false;
    };
    assign.operator == oxc_syntax::operator::AssignmentOperator::Assign
        && empty_function(replacement)
        && target
            .reference_id
            .get()
            .and_then(|r| scoping.get_reference(r).symbol_id())
            == Some(own)
}

fn no_op(function: &Function<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let symbol = function.id.as_ref()?.symbol_id.get()?;
    let body = function.body.as_ref()?;
    if function.r#async
        || function.generator
        || !simple(&function.params)
        || !body.directives.is_empty()
        || !scoping.symbol_redeclarations(symbol).is_empty()
    {
        return None;
    }
    let writes = scoping
        .get_resolved_references(symbol)
        .filter(|r| r.is_write())
        .count();
    let fits = match body.statements.as_slice() {
        [] => writes == 0,
        [only] => writes == 1 && redefines_itself(only, symbol, scoping),
        _ => false,
    };
    fits.then_some(symbol)
}

struct Collect<'s> {
    scoping: &'s Scoping,
    noops: FxHashSet<SymbolId>,
}

impl Collect<'_> {
    fn list(&mut self, statements: &[Statement<'_>]) {
        for statement in statements {
            if let Statement::FunctionDeclaration(function) = statement {
                if let Some(symbol) = no_op(function, self.scoping) {
                    self.noops.insert(symbol);
                }
            }
        }
    }
}

impl<'a> VisitJs<'a> for Collect<'_> {
    fn visit_program(&mut self, it: &Program<'a>) {
        self.list(&it.body);
        walk_js::walk_program(self, it);
    }

    fn visit_function_body(&mut self, it: &FunctionBody<'a>) {
        self.list(&it.statements);
        walk_js::walk_function_body(self, it);
    }
}

pub(super) fn names<'s>(program: &Program<'_>, scoping: &'s Scoping) -> Names<'s> {
    let mut collect = Collect {
        scoping,
        noops: FxHashSet::default(),
    };
    collect.visit_program(program);
    Names {
        scoping,
        literals: None,
        noops: collect.noops,
    }
}
