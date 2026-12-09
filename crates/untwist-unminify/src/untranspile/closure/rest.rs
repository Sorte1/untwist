use oxc_allocator::{Box as ABox, Vec as AVec};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span, SPAN};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolFlags;
use untwist_core::pass::Cx;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::gen_spine::number;
use super::global::is_site;
use super::runtime::{Key, Runtime};

pub struct RestGate<'r> {
    pub runtime: &'r Runtime,
    pub key: Key,
}

fn rest_call(expression: &Expression<'_>, gate: &RestGate<'_>, scoping: &Scoping) -> Option<u32> {
    let Expression::CallExpression(call) = expression.without_parentheses() else {
        return None;
    };
    let Expression::StaticMemberExpression(apply) = call.callee.without_parentheses() else {
        return None;
    };
    let shaped = !call.optional
        && !apply.optional
        && apply.property.name.as_str() == "apply"
        && is_site(&apply.object, &gate.key, gate.runtime, scoping);
    let [from, Argument::Identifier(args)] = call.arguments.as_slice() else {
        return None;
    };
    let unresolved = args.name.as_str() == "arguments"
        && args
            .reference_id
            .get()
            .is_some_and(|reference| scoping.get_reference(reference).symbol_id().is_none());
    (shaped && unresolved)
        .then(|| number(from.as_expression()?))
        .flatten()
}

struct Arguments {
    functions: u32,
    count: usize,
}

impl<'a> VisitJs<'a> for Arguments {
    untwist_core::hooks!(visit_function, visit_identifier_reference);

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.functions += 1;
        walk_js::walk_function(self, it, flags);
        self.functions -= 1;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if self.functions == 0 && it.name.as_str() == "arguments" {
            self.count += 1;
        }
    }
}

pub(super) fn arguments_reads(body: &FunctionBody<'_>) -> usize {
    let mut found = Arguments {
        functions: 0,
        count: 0,
    };
    for statement in &body.statements {
        found.visit_statement(statement);
    }
    found.count
}

pub(super) fn simple(function: &Function<'_>) -> bool {
    let params = &function.params;
    let plain = params.rest.is_none()
        && params.items.iter().all(|item| {
            item.initializer.is_none()
                && matches!(item.pattern, BindingPattern::BindingIdentifier(_))
        });
    let strict = function.body.as_ref().is_some_and(|body| {
        body.directives
            .iter()
            .any(|directive| directive.directive.as_str() == "use strict")
    });
    plain && !strict && !function.generator && !function.r#async && distinct(params)
}

fn distinct(params: &FormalParameters<'_>) -> bool {
    let mut seen = rustc_hash::FxHashSet::default();
    params.items.iter().all(|item| match &item.pattern {
        BindingPattern::BindingIdentifier(id) => seen.insert(id.name.as_str()),
        _ => false,
    })
}

fn own_binding(pattern: &BindingPattern<'_>, scoping: &Scoping) -> bool {
    let BindingPattern::BindingIdentifier(id) = pattern else {
        return false;
    };
    id.symbol_id.get().is_some_and(|symbol| {
        scoping.symbol_redeclarations(symbol).is_empty()
            && scoping
                .symbol_flags(symbol)
                .is_function_scoped_declaration()
            && !scoping.symbol_flags(symbol).is_function()
    })
}

fn eager<'k, 'a>(
    expression: &'k mut Expression<'a>,
    found: &mut dyn FnMut(&mut Expression<'a>) -> bool,
) -> bool {
    if found(expression) {
        return true;
    }
    match expression {
        Expression::ParenthesizedExpression(it) => eager(&mut it.expression, found),
        Expression::CallExpression(call) => {
            if eager(&mut call.callee, found) {
                return true;
            }
            call.arguments
                .iter_mut()
                .filter_map(Argument::as_expression_mut)
                .any(|argument| eager(argument, found))
        }
        Expression::StaticMemberExpression(member) => eager(&mut member.object, found),
        Expression::AssignmentExpression(assignment) => eager(&mut assignment.right, found),
        Expression::BinaryExpression(binary) => {
            eager(&mut binary.left, found) || eager(&mut binary.right, found)
        }
        _ => false,
    }
}

fn declared_rest<'a>(
    body: &mut FunctionBody<'a>,
    gate: &RestGate<'_>,
    count: u32,
    scoping: &Scoping,
) -> Option<BindingPattern<'a>> {
    let Some(Statement::VariableDeclaration(declaration)) = body.statements.first_mut() else {
        return None;
    };
    if declaration.kind != VariableDeclarationKind::Var {
        return None;
    }
    let first = declaration.declarations.first()?;
    let fits = own_binding(&first.id, scoping)
        && first
            .init
            .as_ref()
            .and_then(|init| rest_call(init, gate, scoping))
            == Some(count);
    if !fits {
        return None;
    }
    let declarator = declaration.declarations.remove(0);
    if declaration.declarations.is_empty() {
        body.statements.remove(0);
    }
    Some(declarator.id)
}

fn inline_rest<'a>(
    function: &mut Function<'a>,
    gate: &RestGate<'_>,
    count: u32,
    cx: &mut Cx<'a, '_>,
) -> Option<BindingPattern<'a>> {
    let scope = function.scope_id.get()?;
    let body = function.body.as_mut()?;
    let statement = body.statements.first_mut()?;
    let expression = match statement {
        Statement::ReturnStatement(it) => it.argument.as_mut()?,
        Statement::ExpressionStatement(it) => &mut it.expression,
        _ => return None,
    };
    let scoping = cx.scoping();
    let mut site: Option<Span> = None;
    eager(expression, &mut |candidate| {
        let hit = rest_call(candidate, gate, scoping) == Some(count);
        if hit {
            site = Some(candidate.span());
        }
        hit
    });
    let span = site?;
    let bound = cx
        .tcx
        .generate_uid("args", scope, SymbolFlags::FunctionScopedVariable);
    let read = bound.create_read_expression(cx.tcx);
    let mut read = Some(read);
    eager(expression, &mut |candidate| {
        if candidate.span() != span {
            return false;
        }
        if let Some(value) = read.take() {
            *candidate = value;
        }
        true
    });
    Some(bound.create_binding_pattern(cx.tcx))
}

pub fn rewrite<'a>(
    function: &mut Function<'a>,
    gate: &RestGate<'_>,
    cx: &mut Cx<'a, '_>,
) -> Option<()> {
    if !simple(function) {
        return None;
    }
    let count = u32::try_from(function.params.items.len()).ok()?;
    let body = function.body.as_mut()?;
    (arguments_reads(body) == 1).then_some(())?;
    let pattern = match declared_rest(body, gate, count, cx.scoping()) {
        Some(pattern) => pattern,
        None => inline_rest(function, gate, count, cx)?,
    };
    let element = BindingRestElement::new(SPAN, pattern, &*cx);
    let rest = FormalParameterRest::new(SPAN, AVec::new_in(&*cx), element, None, &*cx);
    function.params.rest = Some(ABox::new_in(rest, &*cx));
    Some(())
}
