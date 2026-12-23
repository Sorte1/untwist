use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;

use crate::bridge::DecodeRequest;

const WRAPPER_ROUNDS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Hidden {
    Unresolved,
    AnyDecoding,
}

struct Forwarders<'s> {
    scoping: &'s Scoping,
    known: &'s FxHashSet<SymbolId>,
    found: Vec<SymbolId>,
}

impl Forwarders<'_> {
    fn names_known(&self, expr: &Expression<'_>) -> bool {
        let Expression::Identifier(id) = expr.without_parentheses() else {
            return false;
        };
        resolved(self.scoping, id).is_some_and(|symbol| self.known.contains(&symbol))
    }

    fn forwards(&self, body: &FunctionBody<'_>) -> bool {
        let [Statement::ReturnStatement(ret)] = body.statements.as_slice() else {
            return false;
        };
        matches!(
            ret.argument.as_ref().map(Expression::without_parentheses),
            Some(Expression::CallExpression(call)) if self.names_known(&call.callee)
        )
    }
}

impl<'a> VisitJs<'a> for Forwarders<'_> {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let symbol = it.id.as_ref().and_then(|id| id.symbol_id.get());
        if let (Some(symbol), Some(body)) = (symbol, it.body.as_ref()) {
            if !self.known.contains(&symbol) && self.forwards(body) {
                self.found.push(symbol);
            }
        }
        walk_js::walk_function(self, it, flags);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            let symbol = id.symbol_id.get();
            if let Some(symbol) = symbol.filter(|symbol| !self.known.contains(symbol)) {
                if self.names_known(init)
                    && untwist_core::semantic::never_rebound(self.scoping, symbol)
                {
                    self.found.push(symbol);
                }
            }
        }
        walk_js::walk_variable_declarator(self, it);
    }
}

fn resolved(scoping: &Scoping, id: &IdentifierReference<'_>) -> Option<SymbolId> {
    scoping.get_reference(id.reference_id.get()?).symbol_id()
}

fn decoding_functions(
    program: &Program<'_>,
    scoping: &Scoping,
    request: &DecodeRequest<'_>,
) -> FxHashSet<SymbolId> {
    let mut known: FxHashSet<SymbolId> = request
        .guard
        .symbols
        .iter()
        .map(|(symbol, _)| *symbol)
        .collect();
    for _ in 0..WRAPPER_ROUNDS {
        let mut scan = Forwarders {
            scoping,
            known: &known,
            found: Vec::new(),
        };
        scan.visit_program(program);
        if scan.found.is_empty() {
            break;
        }
        let found = scan.found;
        known.extend(found);
    }
    known
}

struct Latent<'s> {
    scoping: &'s Scoping,
    within: Span,
    decoding: &'s FxHashSet<SymbolId>,
    names: FxHashSet<&'s str>,
    calls: &'s FxHashSet<Span>,
    owners: Vec<Option<(SymbolId, Vec<SymbolId>)>>,
    inside: bool,
    unresolved: bool,
    resolved: bool,
    dispatch: bool,
}

impl Latent<'_> {
    fn note_decoding(&mut self, call: &CallExpression<'_>) {
        if self.calls.contains(&call.span) {
            self.resolved = true;
            return;
        }
        let Expression::Identifier(id) = call.callee.without_parentheses() else {
            return;
        };
        self.unresolved |= match resolved(self.scoping, id) {
            Some(symbol) => self.decoding.contains(&symbol),
            None => self.names.contains(id.name.as_str()),
        };
    }

    fn encloses(&self, span: Span) -> bool {
        !span.is_empty() && self.within.start <= span.start && span.end <= self.within.end
    }

    fn names(&self, expr: &Expression<'_>, symbol: SymbolId) -> bool {
        matches!(expr.without_parentheses(), Expression::Identifier(id) if resolved(self.scoping, id) == Some(symbol))
    }

    fn table_key<'e>(callee: &'e Expression<'e>) -> Option<&'e Expression<'e>> {
        let element = match callee.without_parentheses() {
            Expression::StaticMemberExpression(member) if member.property.name == "call" => {
                member.object.without_parentheses()
            }
            other => other,
        };
        match element {
            Expression::ComputedMemberExpression(element) => Some(&element.expression),
            _ => None,
        }
    }

    fn dispatches(&self, call: &CallExpression<'_>) -> bool {
        let Some(Some((owner, params))) = self.owners.last() else {
            return false;
        };
        let keyed = Self::table_key(&call.callee)
            .is_some_and(|key| params.iter().any(|param| self.names(key, *param)));
        keyed
            && call
                .arguments
                .iter()
                .filter_map(Argument::as_expression)
                .any(|argument| self.names(argument, *owner))
    }

    fn settled(&self) -> bool {
        self.unresolved || (self.resolved && self.dispatch)
    }
}

fn param_symbols(params: &FormalParameters<'_>) -> Vec<SymbolId> {
    params
        .items
        .iter()
        .filter_map(|param| match &param.pattern {
            BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
            _ => None,
        })
        .collect()
}

impl<'a> VisitJs<'a> for Latent<'_> {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if self.settled() {
            return;
        }
        let owner = it
            .id
            .as_ref()
            .and_then(|id| id.symbol_id.get())
            .filter(|_| it.span.contains_inclusive(self.within))
            .map(|symbol| (symbol, param_symbols(&it.params)));
        self.owners.push(owner);
        walk_js::walk_function(self, it, flags);
        self.owners.pop();
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        if self.settled() {
            return;
        }
        self.owners.push(None);
        walk_js::walk_arrow_function_expression(self, it);
        self.owners.pop();
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if self.settled() {
            return;
        }
        if it.span == self.within {
            self.dispatch = self.dispatches(it);
        }
        if self.inside {
            self.note_decoding(it);
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if self.settled() {
            return;
        }
        let outer = self.inside;
        self.inside |= self.encloses(it.span());
        walk_js::walk_expression(self, it);
        self.inside = outer;
    }
}

pub(super) fn hides_decoded_keys(
    (program, scoping): (&Program<'_>, &Scoping),
    request: &DecodeRequest<'_>,
    (reach, hidden): (Span, Hidden),
) -> bool {
    if reach.is_empty() {
        return false;
    }
    let decoding = decoding_functions(program, scoping, request);
    let calls: FxHashSet<Span> = request.calls.iter().map(|call| call.span).collect();
    let mut latent = Latent {
        scoping,
        within: reach,
        decoding: &decoding,
        names: decoding
            .iter()
            .map(|symbol| scoping.symbol_name(*symbol))
            .collect(),
        calls: &calls,
        owners: Vec::new(),
        inside: false,
        unresolved: false,
        resolved: false,
        dispatch: false,
    };
    latent.visit_program(program);
    match hidden {
        Hidden::AnyDecoding => latent.unresolved || latent.resolved,
        Hidden::Unresolved => latent.settled(),
    }
}
