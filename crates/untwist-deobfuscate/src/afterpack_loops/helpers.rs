use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use untwist_core::print::expression_text;

use super::template::{self, bind, squeezed};
use crate::bindings::resolved_symbol;
use crate::hooked::Hooks;

const FIRST_PARAMS: [&str; 4] = ["o", "cond", "init", "t"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    EachOf,
    EachOfHeld,
    EachIn,
    While,
    For,
    Trampoline,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Sentinels {
    pub(super) undefined: SymbolId,
    pub(super) skip: SymbolId,
    pub(super) stop: SymbolId,
    pub(super) boxed: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Helper {
    pub(super) kind: Kind,
    pub(super) sentinels: Option<Sentinels>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Value {
    Undefined,
    Fresh,
}

struct Pending {
    symbol: SymbolId,
    kind: Kind,
    bound: FxHashMap<u8, String>,
    free: FxHashMap<String, SymbolId>,
}

#[derive(Default)]
pub(super) struct Known {
    pub(super) helpers: FxHashMap<SymbolId, Helper>,
    pub(super) values: FxHashMap<SymbolId, Value>,
    pub(super) declarators: FxHashMap<SymbolId, Span>,
}

struct Free {
    names: FxHashMap<String, SymbolId>,
    global: bool,
}

fn free(arrow: &ArrowFunctionExpression<'_>, scoping: &Scoping) -> Free {
    let mut found = Free {
        names: FxHashMap::default(),
        global: false,
    };
    let inside = arrow.span;
    let mut reference = |it: &IdentifierReference<'_>| {
        let Some(symbol) = resolved_symbol(it, scoping) else {
            found.global = true;
            return;
        };
        let declared = scoping.symbol_span(symbol);
        if !(inside.start <= declared.start && declared.end <= inside.end) {
            found.names.insert(it.name.to_string(), symbol);
        }
    };
    Hooks {
        reference: Some(&mut reference),
        ..Hooks::default()
    }
    .visit_arrow_function_expression(arrow);
    found
}

fn first_param<'k>(arrow: &'k ArrowFunctionExpression<'_>) -> Option<&'k str> {
    match &arrow.params.items.first()?.pattern {
        BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
        _ => None,
    }
}

fn unwrapped(text: &str) -> &str {
    text.strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
        .unwrap_or(text)
}

fn kind_of(text: &str) -> Option<(Kind, FxHashMap<u8, String>)> {
    let rows = [
        (template::EACH_OF, Kind::EachOf),
        (template::EACH_IN, Kind::EachIn),
        (template::WHILE, Kind::While),
        (template::FOR, Kind::For),
        (template::TRAMPOLINE, Kind::Trampoline),
        (template::TRAMPOLINE_BOXED, Kind::Trampoline),
    ];
    rows.iter()
        .find_map(|(row, kind)| bind(row, text).map(|bound| (*kind, bound)))
}

fn held_kind(text: &str) -> Option<(Kind, FxHashMap<u8, String>)> {
    let Some(unheld) = template::unheld(text) else {
        return kind_of(text);
    };
    match kind_of(&unheld)? {
        (Kind::EachOf, bound) => Some((Kind::EachOfHeld, bound)),
        _ => None,
    }
}

pub(super) fn undefined_read(expr: &Expression<'_>) -> bool {
    let Expression::ComputedMemberExpression(member) = expr.without_parentheses() else {
        return false;
    };
    let empty = matches!(member.object.without_parentheses(), Expression::ArrayExpression(array) if array.elements.is_empty());
    let zero = matches!(member.expression.without_parentheses(), Expression::NumericLiteral(n) if n.value == 0.0);
    empty && zero && !member.optional
}

fn fresh(expr: &Expression<'_>) -> bool {
    matches!(expr.without_parentheses(), Expression::ObjectExpression(object) if object.properties.is_empty())
}

fn comma_last<'k, 'a>(init: &'k Expression<'a>) -> &'k Expression<'a> {
    let inner = init.without_parentheses();
    let Expression::SequenceExpression(sequence) = inner else {
        return inner;
    };
    match sequence.expressions.split_last() {
        Some((last, before))
            if before
                .iter()
                .all(|e| matches!(e.without_parentheses(), Expression::NumericLiteral(_))) =>
        {
            last.without_parentheses()
        }
        _ => inner,
    }
}

fn helper_arrow<'k, 'a>(init: &'k Expression<'a>) -> Option<&'k ArrowFunctionExpression<'a>> {
    let Expression::ArrowFunctionExpression(arrow) = init.without_parentheses() else {
        return None;
    };
    let named = first_param(arrow).is_some_and(|name| FIRST_PARAMS.contains(&name));
    let sized = matches!(
        (
            arrow.params.items.len(),
            arrow
                .get_function_body()
                .map_or(0, |body| body.statements.len())
        ),
        (1, 3) | (2, 2) | (3, 3) | (4, 2)
    );
    (!arrow.r#async && !arrow.is_expression() && named && sized).then_some(arrow)
}

struct Collect<'s> {
    scoping: &'s Scoping,
    known: Known,
    pending: Vec<Pending>,
}

impl Collect<'_> {
    fn record(&mut self, declarator: &VariableDeclarator<'_>) {
        let BindingPattern::BindingIdentifier(id) = &declarator.id else {
            return;
        };
        let (Some(symbol), Some(init)) = (id.symbol_id.get(), declarator.init.as_ref()) else {
            return;
        };
        if undefined_read(init) {
            self.known.values.insert(symbol, Value::Undefined);
            self.known.declarators.insert(symbol, declarator.span);
            return;
        }
        if fresh(init) {
            self.known.values.insert(symbol, Value::Fresh);
            self.known.declarators.insert(symbol, declarator.span);
            return;
        }
        let init = comma_last(init);
        let Some(arrow) = helper_arrow(init) else {
            return;
        };
        let text = squeezed(&expression_text(init));
        let text = template::unchosen(&template::unboxed(&text));
        let Some((kind, bound)) = held_kind(unwrapped(&text)) else {
            return;
        };
        let free = free(arrow, self.scoping);
        if free.global {
            return;
        }
        self.known.declarators.insert(symbol, declarator.span);
        self.pending.push(Pending {
            symbol,
            kind,
            bound,
            free: free.names,
        });
    }
}

impl Known {
    fn sentinel(&self, pending: &Pending, slot: u8, value: Value) -> Option<SymbolId> {
        let symbol = *pending.free.get(pending.bound.get(&slot)?)?;
        (self.values.get(&symbol) == Some(&value)).then_some(symbol)
    }

    fn sentinels(&self, pending: &Pending) -> Option<Sentinels> {
        let found = Sentinels {
            undefined: self.sentinel(pending, b'U', Value::Undefined)?,
            skip: self.sentinel(pending, b'C', Value::Fresh)?,
            stop: self.sentinel(pending, b'B', Value::Fresh)?,
            boxed: false,
        };
        (found.skip != found.stop && pending.free.len() == 3).then_some(found)
    }

    fn settle(&mut self, pending: Vec<Pending>) {
        for row in pending {
            let sentinels = match row.kind {
                Kind::Trampoline if row.free.is_empty() => None,
                Kind::Trampoline => continue,
                _ => match self.sentinels(&row) {
                    Some(found) => Some(found),
                    None => continue,
                },
            };
            self.helpers.insert(
                row.symbol,
                Helper {
                    kind: row.kind,
                    sentinels,
                },
            );
        }
    }
}

pub(super) fn known(program: &Program<'_>, scoping: &Scoping) -> Known {
    let mut collect = Collect {
        scoping,
        known: Known::default(),
        pending: Vec::new(),
    };
    let mut declaration = |it: &VariableDeclaration<'_>| {
        if it.kind == VariableDeclarationKind::Const {
            for declarator in &it.declarations {
                collect.record(declarator);
            }
        }
    };
    Hooks {
        declaration: Some(&mut declaration),
        ..Hooks::default()
    }
    .visit_program(program);
    let mut known = collect.known;
    known.settle(collect.pending);
    known
}
