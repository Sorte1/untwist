use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::chain::copied_value;
use super::find::{builtin_request, top_function};
use crate::bindings::resolved_symbol;
use crate::hooked::Hooks;

const MAX_DEPTH: u32 = 64;

struct Holder {
    symbol: SymbolId,
    init: Span,
    escaping: Vec<Span>,
}

pub(crate) struct Late {
    spans: Vec<Span>,
    functions: FxHashMap<usize, SymbolId>,
    holders: FxHashMap<usize, Holder>,
    refs: FxHashMap<SymbolId, Vec<Span>>,
    exported: FxHashSet<SymbolId>,
    specifier_lists: FxHashSet<usize>,
    closed: bool,
}

fn references(
    program: &Program<'_>,
    scoping: &Scoping,
    watched: &FxHashSet<SymbolId>,
) -> (FxHashMap<SymbolId, Vec<Span>>, bool) {
    let mut refs: FxHashMap<SymbolId, Vec<Span>> = FxHashMap::default();
    let mut dynamic = false;
    let mut reference = |it: &IdentifierReference<'_>| {
        if let Some(symbol) = resolved_symbol(it, scoping).filter(|s| watched.contains(s)) {
            refs.entry(symbol).or_default().push(it.span);
        }
    };
    let mut expression = |it: &Expression<'_>| {
        dynamic |= matches!(it, Expression::ImportExpression(_));
    };
    Hooks {
        reference: Some(&mut reference),
        expression: Some(&mut expression),
        ..Hooks::default()
    }
    .visit_program(program);
    (refs, dynamic)
}

fn function_symbol(function: &Function<'_>) -> Option<SymbolId> {
    function.id.as_ref()?.symbol_id.get()
}

fn exported_function(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::ExportDeclaration(export) => {
            matches!(export.declaration, Declaration::FunctionDeclaration(_))
        }
        Statement::ExportDefaultDeclaration(export) => matches!(
            export.declaration,
            ExportDefaultDeclarationKind::FunctionDeclaration(_)
        ),
        _ => false,
    }
}

fn escaping(expr: &Expression<'_>, depth: u32, found: &mut Vec<Span>) {
    if depth > MAX_DEPTH {
        return;
    }
    let next = depth + 1;
    match expr.without_parentheses() {
        function @ (Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)) => {
            found.push(function.span());
        }
        Expression::CallExpression(call) => {
            if let Some(value) = copied_value(call) {
                escaping(value, next, found);
            } else if let Expression::ArrowFunctionExpression(arrow) =
                call.callee.without_parentheses()
            {
                if let (false, Some(body)) = (arrow.r#async, arrow.get_expression()) {
                    escaping(body, next, found);
                }
            }
        }
        Expression::ConditionalExpression(conditional) => {
            escaping(&conditional.consequent, next, found);
            escaping(&conditional.alternate, next, found);
        }
        Expression::LogicalExpression(logical) => escaping(&logical.right, next, found),
        Expression::SequenceExpression(sequence) => {
            if let Some(last) = sequence.expressions.last() {
                escaping(last, next, found);
            }
        }
        _ => {}
    }
}

fn read_only(scoping: &Scoping, symbol: SymbolId) -> bool {
    scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
        && scoping.symbol_redeclarations(symbol).is_empty()
        && scoping
            .get_resolved_references(symbol)
            .all(|reference| reference.is_read() && !reference.is_write())
}

fn holder(
    statement: &Statement<'_>,
    scoping: &Scoping,
    exported: &FxHashSet<SymbolId>,
) -> Option<Holder> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    let symbol = declarator.id.get_binding_identifier()?.symbol_id.get()?;
    let init = declarator.init.as_ref()?;
    if !read_only(scoping, symbol) || exported.contains(&symbol) {
        return None;
    }
    let mut found = Vec::new();
    escaping(init, 0, &mut found);
    (!found.is_empty()).then(|| Holder {
        symbol,
        init: init.span(),
        escaping: found,
    })
}

fn within(inner: Span, outer: Span) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

impl Late {
    pub(crate) fn of(program: &Program<'_>, scoping: &Scoping) -> Option<Self> {
        if !program.source_type.is_module() {
            return None;
        }
        let spans: Vec<Span> = program.body.iter().map(GetSpan::span).collect();
        let mut exported = super::exported_symbols(program, scoping);
        let mut functions = FxHashMap::default();
        let mut holders = FxHashMap::default();
        for (index, statement) in program.body.iter().enumerate() {
            if let Some(symbol) = top_function(statement).and_then(function_symbol) {
                functions.insert(index, symbol);
                if exported_function(statement) {
                    exported.insert(symbol);
                }
            } else if let Some(found) = holder(statement, scoping, &exported) {
                holders.insert(index, found);
            }
        }
        let watched: FxHashSet<SymbolId> = functions
            .values()
            .copied()
            .chain(holders.values().map(|holder| holder.symbol))
            .collect();
        let (refs, dynamic) = references(program, scoping, &watched);
        let closed = !dynamic && program.body.iter().all(builtin_request);
        let specifier_lists = program
            .body
            .iter()
            .enumerate()
            .filter(|(_, statement)| matches!(statement, Statement::ExportNamedDeclaration(_)))
            .map(|(index, _)| index)
            .collect();
        Some(Self {
            spans,
            functions,
            holders,
            refs,
            exported,
            specifier_lists,
            closed,
        })
    }

    pub(crate) fn index(&self, span: Span) -> Option<usize> {
        let after = self.spans.partition_point(|s| s.start <= span.start);
        let index = after.checked_sub(1)?;
        (span.end <= self.spans[index].end).then_some(index)
    }

    pub(crate) fn after(&self, span: Span, ready: usize) -> bool {
        self.after_with(span, ready, &mut FxHashSet::default())
    }

    fn after_with(&self, span: Span, ready: usize, seen: &mut FxHashSet<SymbolId>) -> bool {
        let Some(index) = self.index(span) else {
            return false;
        };
        if let Some(symbol) = self.functions.get(&index) {
            return self.reached_after(*symbol, self.spans[index], ready, seen);
        }
        if index > ready {
            return true;
        }
        match self.holders.get(&index) {
            Some(holder) if holder.escaping.iter().any(|f| within(span, *f)) => {
                self.reached_after(holder.symbol, holder.init, ready, seen)
            }
            _ => false,
        }
    }

    fn reached_after(
        &self,
        symbol: SymbolId,
        own: Span,
        ready: usize,
        seen: &mut FxHashSet<SymbolId>,
    ) -> bool {
        if self.exported.contains(&symbol) && !self.closed {
            return false;
        }
        if !seen.insert(symbol) {
            return true;
        }
        let refs = self.refs.get(&symbol).map_or(&[][..], Vec::as_slice);
        refs.iter().all(|reference| {
            within(*reference, own)
                || self.exported_by_specifier(*reference)
                || self.after_with(*reference, ready, seen)
        })
    }

    fn exported_by_specifier(&self, reference: Span) -> bool {
        self.closed
            && self
                .index(reference)
                .is_some_and(|index| self.specifier_lists.contains(&index))
    }
}
