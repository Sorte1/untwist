use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::LogicalOperator;
use oxc_syntax::symbol::SymbolId;

use super::super::fingerprint;
use super::chain::{callee_path, resolves_to, Uses};
use super::prints::{self, CAP};
use super::runtime::{Key, Role, Runtime};

pub const NATIVE: [&str; 98] = [
    "Array.from",
    "Array.of",
    "Array.prototype.at",
    "Array.prototype.copyWithin",
    "Array.prototype.entries",
    "Array.prototype.fill",
    "Array.prototype.find",
    "Array.prototype.findIndex",
    "Array.prototype.findLast",
    "Array.prototype.findLastIndex",
    "Array.prototype.flat",
    "Array.prototype.flatMap",
    "Array.prototype.includes",
    "Array.prototype.keys",
    "Array.prototype.toReversed",
    "Array.prototype.toSorted",
    "Array.prototype.toSpliced",
    "Array.prototype.values",
    "Array.prototype.with",
    "Iterator",
    "Iterator.prototype.drop",
    "Iterator.prototype.every",
    "Iterator.prototype.filter",
    "Iterator.prototype.find",
    "Iterator.prototype.flatMap",
    "Iterator.prototype.forEach",
    "Iterator.prototype.map",
    "Iterator.prototype.reduce",
    "Iterator.prototype.some",
    "Iterator.prototype.take",
    "Iterator.prototype.toArray",
    "Map",
    "Math.acosh",
    "Math.asinh",
    "Math.atanh",
    "Math.cbrt",
    "Math.clz32",
    "Math.cosh",
    "Math.expm1",
    "Math.fround",
    "Math.hypot",
    "Math.imul",
    "Math.log10",
    "Math.log1p",
    "Math.log2",
    "Math.sign",
    "Math.sinh",
    "Math.tanh",
    "Math.trunc",
    "Number.EPSILON",
    "Number.MAX_SAFE_INTEGER",
    "Number.MIN_SAFE_INTEGER",
    "Number.isFinite",
    "Number.isInteger",
    "Number.isNaN",
    "Number.isSafeInteger",
    "Number.parseFloat",
    "Number.parseInt",
    "Object.assign",
    "Object.entries",
    "Object.fromEntries",
    "Object.getOwnPropertyDescriptors",
    "Object.getOwnPropertySymbols",
    "Object.hasOwn",
    "Object.is",
    "Object.setPrototypeOf",
    "Object.values",
    "Promise",
    "Promise.allSettled",
    "Promise.any",
    "Promise.prototype.finally",
    "Reflect",
    "Reflect.apply",
    "Reflect.construct",
    "Reflect.defineProperty",
    "Reflect.deleteProperty",
    "Reflect.get",
    "Reflect.getOwnPropertyDescriptor",
    "Reflect.getPrototypeOf",
    "Reflect.has",
    "Reflect.isExtensible",
    "Reflect.ownKeys",
    "Reflect.preventExtensions",
    "Reflect.set",
    "Reflect.setPrototypeOf",
    "Set",
    "String.fromCodePoint",
    "String.prototype.codePointAt",
    "String.prototype.endsWith",
    "String.prototype.includes",
    "String.prototype.repeat",
    "String.prototype.startsWith",
    "String.raw",
    "Symbol",
    "Symbol.asyncIterator",
    "Symbol.iterator",
    "Symbol.toStringTag",
    "WeakMap",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Factory {
    GuardFirst,
    Known(Option<usize>),
    Opaque,
}

#[derive(Debug)]
pub struct Call {
    pub at: usize,
    pub span: Span,
    pub target: String,
    pub factory: Factory,
}

impl Call {
    pub fn native(&self) -> bool {
        NATIVE.contains(&self.target.as_str())
    }

    pub fn inert(&self) -> bool {
        match self.factory {
            Factory::GuardFirst => self.native(),
            Factory::Known(_) => true,
            Factory::Opaque => false,
        }
    }
}

fn is_param(expression: &Expression<'_>, param: SymbolId, scoping: &Scoping) -> bool {
    matches!(expression.without_parentheses(), Expression::Identifier(id) if resolves_to(id, param, scoping))
}

fn returns_param(statement: &Statement<'_>, param: SymbolId, scoping: &Scoping) -> bool {
    match statement {
        Statement::ReturnStatement(ret) => ret
            .argument
            .as_ref()
            .is_some_and(|argument| is_param(argument, param, scoping)),
        Statement::BlockStatement(block) => matches!(block.body.as_slice(),
            [only] if returns_param(only, param, scoping)),
        _ => false,
    }
}

fn returns_param_first(argument: &Expression<'_>, param: SymbolId, scoping: &Scoping) -> bool {
    match argument.without_parentheses() {
        Expression::ConditionalExpression(conditional) => {
            is_param(&conditional.test, param, scoping)
                && is_param(&conditional.consequent, param, scoping)
        }
        Expression::LogicalExpression(logical) => {
            logical.operator == LogicalOperator::Or && is_param(&logical.left, param, scoping)
        }
        other => is_param(other, param, scoping),
    }
}

fn guard_first(function: &Function<'_>, scoping: &Scoping) -> bool {
    if function.generator || function.r#async {
        return false;
    }
    let Some(BindingPattern::BindingIdentifier(param)) =
        function.params.items.first().map(|item| &item.pattern)
    else {
        return false;
    };
    let Some(param) = param.symbol_id.get() else {
        return false;
    };
    let Some(body) = function.body.as_ref() else {
        return false;
    };
    let first = body
        .statements
        .iter()
        .find(|statement| !matches!(statement, Statement::FunctionDeclaration(_)));
    match first {
        Some(Statement::IfStatement(guard)) => {
            is_param(&guard.test, param, scoping)
                && returns_param(&guard.consequent, param, scoping)
        }
        Some(Statement::ReturnStatement(ret)) => ret
            .argument
            .as_ref()
            .is_some_and(|argument| returns_param_first(argument, param, scoping)),
        _ => false,
    }
}

fn is_polyfill_callee(callee: &Expression<'_>, runtime: &Runtime, scoping: &Scoping) -> bool {
    let Some((key, _)) = runtime.role(Role::Polyfill) else {
        return false;
    };
    match (key, runtime.namespace) {
        (Key::Path(path), Some(root)) => {
            callee_path(callee, root, scoping).is_some_and(|found| found == *path)
        }
        (Key::Symbol(symbol), _) => matches!(callee.without_parentheses(),
            Expression::Identifier(id) if resolves_to(id, *symbol, scoping)),
        _ => false,
    }
}

fn parts<'k, 'a>(
    statement: &'k Statement<'a>,
    runtime: &Runtime,
    scoping: &Scoping,
) -> Option<(&'k str, &'k Function<'a>)> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
        return None;
    };
    if call.optional || !(2..=4).contains(&call.arguments.len()) {
        return None;
    }
    if !is_polyfill_callee(&call.callee, runtime, scoping) {
        return None;
    }
    let mut arguments = call
        .arguments
        .iter()
        .map(|argument| argument.as_expression());
    let Some(Some(Expression::StringLiteral(target))) = arguments.next() else {
        return None;
    };
    let Some(Some(Expression::FunctionExpression(factory))) = arguments.next() else {
        return None;
    };
    let rest_literal =
        arguments.all(|argument| matches!(argument, Some(Expression::StringLiteral(_))));
    let target = target.value.as_str()?;
    rest_literal.then_some((target, factory))
}

fn known_factory(
    target: &str,
    factory: &Function<'_>,
    runtime: &Runtime,
    scoping: &Scoping,
) -> Factory {
    let root_scope = scoping.root_scope_id();
    let (print, deps) = match runtime.namespace {
        Some(root) => {
            let Some(print) = fingerprint::of_function(factory, None, root_scope, scoping, CAP)
                .filter(|print| print.external.iter().all(|(symbol, _)| symbol == root))
            else {
                return Factory::Opaque;
            };
            let mut uses = Uses::new(root, scoping);
            uses.visit_function(factory, oxc_syntax::scope::ScopeFlags::Function);
            let deps = uses
                .reads
                .iter()
                .map(|read| runtime.resolve_path(read))
                .collect::<Vec<_>>();
            (print, deps)
        }
        None => {
            let Some(print) = fingerprint::of_function(factory, None, root_scope, scoping, CAP)
            else {
                return Factory::Opaque;
            };
            let deps = print
                .external
                .iter()
                .map(|(symbol, _)| Key::Symbol(symbol))
                .collect::<Vec<_>>();
            (print, deps)
        }
    };
    prints::record(|| {
        let external: Vec<String> = print
            .external
            .iter()
            .filter(|(symbol, _)| Some(*symbol) != runtime.namespace)
            .map(|(symbol, _)| scoping.symbol_name(symbol).to_string())
            .collect();
        format!(
            "factory {target} {:#034x} tokens {} external {external:?}",
            print.hash, print.tokens
        )
    });
    let Some(known) = prints::factory(target, print.hash) else {
        return Factory::Opaque;
    };
    if runtime.namespace.is_none() && !runtime.hashes_match(&deps, known.external) {
        return Factory::Opaque;
    }
    Factory::Known(runtime.deps_ready(&deps))
}

pub fn calls(program: &Program<'_>, runtime: &Runtime, scoping: &Scoping) -> Vec<Call> {
    program
        .body
        .iter()
        .enumerate()
        .filter_map(|(at, statement)| {
            let (target, factory) = parts(statement, runtime, scoping)?;
            let kind = if guard_first(factory, scoping) {
                Factory::GuardFirst
            } else {
                known_factory(target, factory, runtime, scoping)
            };
            Some(Call {
                at,
                span: statement.span(),
                target: target.to_string(),
                factory: kind,
            })
        })
        .collect()
}
