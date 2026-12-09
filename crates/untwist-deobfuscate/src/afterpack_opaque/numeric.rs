use std::cell::Cell;

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::FxHashMap;
use untwist_eval::fold::{fold_binary, fold_unary, Const};

use crate::bindings::resolved_symbol;

pub(super) const GLOBAL: &str = "globalThis";

const ARGUMENTS: &str = "arguments";

#[derive(Clone, PartialEq)]
enum Value {
    Plain(Const),
    Global,
}

pub(super) struct Numeric<'s> {
    pub(super) scoping: &'s Scoping,
    pub(super) scope: ScopeId,
    pub(super) params: Span,
    pub(super) values: FxHashMap<SymbolId, Const>,
    pub(super) touched_global: Cell<bool>,
}

fn is_numeric_unary(operator: UnaryOperator) -> bool {
    matches!(
        operator,
        UnaryOperator::UnaryPlus
            | UnaryOperator::UnaryNegation
            | UnaryOperator::BitwiseNot
            | UnaryOperator::LogicalNot
    )
}

fn truthy(value: &Const) -> bool {
    match value {
        Const::Num(number) => *number != 0.0 && !number.is_nan(),
        Const::Str(text) => !text.is_empty(),
        Const::Bool(flag) => *flag,
        Const::Null | Const::Undefined => false,
    }
}

fn global_key(key: &str) -> Option<Const> {
    match key {
        "undefined" => Some(Const::Undefined),
        "NaN" => Some(Const::Num(f64::NAN)),
        "Infinity" => Some(Const::Num(f64::INFINITY)),
        _ => None,
    }
}

impl Numeric<'_> {
    pub(super) fn owns(&self, symbol: SymbolId) -> bool {
        self.scoping.symbol_scope_id(symbol) == self.scope
            && self.scoping.symbol_redeclarations(symbol).is_empty()
            && self
                .scoping
                .symbol_flags(symbol)
                .intersects(SymbolFlags::FunctionScopedVariable | SymbolFlags::BlockScopedVariable)
    }

    fn is_global(&self, id: &IdentifierReference<'_>) -> bool {
        id.name == GLOBAL && resolved_symbol(id, self.scoping).is_none()
    }

    fn read(&self, id: &IdentifierReference<'_>) -> Option<Value> {
        if self.is_global(id) {
            return Some(Value::Global);
        }
        let symbol = resolved_symbol(id, self.scoping).filter(|symbol| self.owns(*symbol))?;
        if let Some(value) = self.values.get(&symbol) {
            return Some(Value::Plain(value.clone()));
        }
        self.hoisted_var(symbol)
            .then_some(Value::Plain(Const::Undefined))
    }

    fn hoisted_var(&self, symbol: SymbolId) -> bool {
        let declared = self.scoping.symbol_span(symbol);
        let parameter = self.params.start <= declared.start && declared.end <= self.params.end;
        self.scoping
            .symbol_flags(symbol)
            .contains(SymbolFlags::FunctionScopedVariable)
            && !parameter
            && self.scoping.symbol_name(symbol) != ARGUMENTS
    }

    pub(super) fn plain(&self, expr: &Expression<'_>) -> Option<Const> {
        match self.value(expr)? {
            Value::Plain(value) => Some(value),
            Value::Global => None,
        }
    }

    fn logical(&self, logical: &LogicalExpression<'_>) -> Option<Value> {
        let left = self.plain(&logical.left)?;
        let short = match logical.operator {
            LogicalOperator::And => !truthy(&left),
            LogicalOperator::Or => truthy(&left),
            LogicalOperator::Coalesce => !matches!(left, Const::Null | Const::Undefined),
        };
        match short {
            true => Some(Value::Plain(left)),
            false => self.plain(&logical.right).map(Value::Plain),
        }
    }

    fn member(&self, member: &StaticMemberExpression<'_>) -> Option<Value> {
        match self.value(&member.object)? {
            Value::Global => {
                self.touched_global.set(true);
                global_key(member.property.name.as_str()).map(Value::Plain)
            }
            Value::Plain(_) => None,
        }
    }

    fn value(&self, expr: &Expression<'_>) -> Option<Value> {
        match expr.without_parentheses() {
            Expression::NumericLiteral(literal) => Some(Value::Plain(Const::Num(literal.value))),
            Expression::Identifier(id) => self.read(id),
            Expression::UnaryExpression(unary) if is_numeric_unary(unary.operator) => {
                fold_unary(unary.operator, &self.plain(&unary.argument)?).map(Value::Plain)
            }
            Expression::BinaryExpression(binary) => {
                let left = self.plain(&binary.left)?;
                let right = self.plain(&binary.right)?;
                fold_binary(binary.operator, &left, &right).map(Value::Plain)
            }
            Expression::LogicalExpression(logical) => self.logical(logical),
            Expression::ConditionalExpression(conditional) => {
                match truthy(&self.plain(&conditional.test)?) {
                    true => self.value(&conditional.consequent),
                    false => self.value(&conditional.alternate),
                }
            }
            Expression::StaticMemberExpression(member) => self.member(member),
            _ => None,
        }
    }
}
