use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

#[derive(Clone, Copy)]
struct Init {
    end: u32,
    own_function: Option<Span>,
}

pub(super) fn settled_roots(program: &Program<'_>, scoping: &Scoping) -> FxHashSet<SymbolId> {
    let inits = first_inits(program, scoping);
    if inits.is_empty() {
        return FxHashSet::default();
    }
    let mut reads = Reads {
        scoping,
        inits: &inits,
        unsettled: FxHashSet::default(),
        hoisted: 0,
        functions: Vec::new(),
    };
    reads.visit_program(program);
    inits
        .keys()
        .filter(|symbol| !reads.unsettled.contains(*symbol))
        .copied()
        .collect()
}

fn first_inits(program: &Program<'_>, scoping: &Scoping) -> FxHashMap<SymbolId, Init> {
    let root = scoping.root_scope_id();
    let mut inits: FxHashMap<SymbolId, Init> = FxHashMap::default();
    for stmt in &program.body {
        for (symbol, init) in statement_inits(stmt, scoping) {
            if scoping.symbol_scope_id(symbol) == root {
                inits.entry(symbol).or_insert(init);
            }
        }
    }
    inits
}

fn statement_inits(stmt: &Statement<'_>, scoping: &Scoping) -> Vec<(SymbolId, Init)> {
    match stmt {
        Statement::VariableDeclaration(declaration) => declared_inits(declaration),
        Statement::ForStatement(statement) => match &statement.init {
            Some(ForStatementInit::VariableDeclaration(declaration)) => declared_inits(declaration),
            _ => Vec::new(),
        },
        Statement::ExpressionStatement(statement) => {
            assigned(&statement.expression, scoping, statement.span.end)
                .into_iter()
                .collect()
        }
        _ => Vec::new(),
    }
}

fn declared_inits(declaration: &VariableDeclaration<'_>) -> Vec<(SymbolId, Init)> {
    declaration
        .declarations
        .iter()
        .filter_map(|declarator| {
            let init = declarator.init.as_ref()?;
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return None;
            };
            let symbol = id.symbol_id.get()?;
            Some((symbol, init_of(init, declarator.span.end)))
        })
        .collect()
}

fn assigned(expr: &Expression<'_>, scoping: &Scoping, end: u32) -> Option<(SymbolId, Init)> {
    let Expression::AssignmentExpression(assign) = expr.without_parentheses() else {
        return None;
    };
    if !assign.operator.is_assign() {
        return None;
    }
    let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
        return None;
    };
    let symbol = scoping.get_reference(id.reference_id.get()?).symbol_id()?;
    Some((symbol, init_of(&assign.right, end)))
}

fn init_of(init: &Expression<'_>, end: u32) -> Init {
    let own_function = match init.without_parentheses() {
        Expression::FunctionExpression(function) => Some(function.span),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.span),
        _ => None,
    };
    Init { end, own_function }
}

struct Reads<'r> {
    scoping: &'r Scoping,
    inits: &'r FxHashMap<SymbolId, Init>,
    unsettled: FxHashSet<SymbolId>,
    hoisted: u32,
    functions: Vec<Span>,
}

impl Reads<'_> {
    fn read_before(&self, init: Init, at: u32) -> bool {
        if self.hoisted > 0 {
            return true;
        }
        if at >= init.end {
            return false;
        }
        init.own_function
            .is_none_or(|own| self.functions.first() != Some(&own))
    }
}

impl<'a> VisitJs<'a> for Reads<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let Some(reference) = it.reference_id.get() else {
            return;
        };
        let reference = self.scoping.get_reference(reference);
        let Some(symbol) = reference.symbol_id() else {
            return;
        };
        let Some(init) = self.inits.get(&symbol) else {
            return;
        };
        if reference.is_read() && self.read_before(*init, it.span.start) {
            self.unsettled.insert(symbol);
        }
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let hoisted = it.is_declaration() && self.functions.is_empty();
        self.hoisted += u32::from(hoisted);
        self.functions.push(it.span);
        walk_js::walk_function(self, it, flags);
        self.functions.pop();
        self.hoisted -= u32::from(hoisted);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.functions.push(it.span());
        walk_js::walk_arrow_function_expression(self, it);
        self.functions.pop();
    }
}
