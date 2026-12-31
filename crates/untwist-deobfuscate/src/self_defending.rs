use std::cell::Cell;

use oxc_allocator::{GetAllocator, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::edit::StmtEdits;
use untwist_core::ast_util::inline::is_plain_function;
use untwist_core::ast_util::literal::{is_false_literal, is_true_literal};
use untwist_core::ast_util::matcher::{anonymous_function, call_parts, iife};
use untwist_core::ast_util::naming_slot::without_unnamed;
use untwist_core::ast_util::prop::{identifier_name, member_parts};
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::builtins::{scan_outside_with_regexp_statics, Builtins, Reliance};
use untwist_core::semantic::{has_module_syntax, AnnexBWrites};

use crate::bindings::{
    has_stray_reference, reaches_a_script_global_once_removed, reference_symbol, resolved_symbol,
};
use crate::control_flow_object::single_declarator;
use crate::directives::remove_protection_statements;
use crate::domain_lock::is_domain_lock_callback;
use crate::flag_home::{is_private_local, Homes, ARGUMENTS, DIRECT_EVAL};
use crate::notes;
use crate::protection_proxies::Proxies;
use crate::protection_shape::{is_protection_callback, skips_plain_wrappers, Roles};

pub const PASS: &str = "self-defending";

const MAX_NARROWED_CONTROLLERS: usize = 16;

const RESERVED_PARAMS: [&str; 2] = [ARGUMENTS, "eval"];

static CALLBACK_RELIES_ON: Reliance = Reliance {
    roots: &[
        "Function", "String", "RegExp", "Symbol", "Number", "Boolean", "Array", "Object",
    ],
    members: &[],
};

fn binding_name<'k>(pattern: &'k BindingPattern<'_>) -> Option<&'k str> {
    let BindingPattern::BindingIdentifier(id) = pattern else {
        return None;
    };
    Some(id.name.as_str())
}

fn plain_function<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k Function<'a>> {
    anonymous_function(expr).filter(|function| is_plain_function(function))
}

fn plain_params<'k>(params: &'k FormalParameters<'_>) -> Option<Vec<&'k str>> {
    if params.rest.is_some() {
        return None;
    }
    let names: Vec<&str> = params
        .items
        .iter()
        .map(|item| {
            item.initializer
                .is_none()
                .then(|| binding_name(&item.pattern))
                .flatten()
        })
        .collect::<Option<_>>()?;
    let distinct = names
        .iter()
        .enumerate()
        .all(|(at, name)| !names[..at].contains(name));
    let reserved = names.iter().any(|name| RESERVED_PARAMS.contains(name));
    (distinct && !reserved).then_some(names)
}

fn sole_declarator<'k, 'a>(
    declaration: &'k VariableDeclaration<'a>,
) -> Option<&'k VariableDeclarator<'a>> {
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    Some(declarator)
}

fn assigned_value<'k, 'a>(
    reset: &'k ExpressionStatement<'a>,
    name: &str,
) -> Option<&'k Expression<'a>> {
    let Expression::AssignmentExpression(assignment) = &reset.expression else {
        return None;
    };
    if assignment.operator != AssignmentOperator::Assign {
        return None;
    }
    let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
        return None;
    };
    (target.name.as_str() == name).then_some(&assignment.right)
}

fn is_bare_var_declaration(statement: &Statement<'_>, shape_names: &[&str]) -> bool {
    let Statement::VariableDeclaration(declaration) = statement else {
        return false;
    };
    declaration.kind == VariableDeclarationKind::Var
        && declaration.declarations.iter().all(|declarator| {
            declarator.init.is_none()
                && binding_name(&declarator.id).is_some_and(|name| !shape_names.contains(&name))
        })
}

fn live_statements<'k, 'a>(
    statements: &'k [Statement<'a>],
    shape_names: &[&str],
) -> Vec<&'k Statement<'a>> {
    statements
        .iter()
        .filter(|statement| !is_bare_var_declaration(statement, shape_names))
        .filter(|statement| !is_inert_iife(statement))
        .collect()
}

fn applies_the_guarded_function(init: &Expression<'_>, context: &str, fn_name: &str) -> bool {
    let Some((callee, arguments)) = call_parts(init) else {
        return false;
    };
    let Some((object, name)) = member_parts(callee) else {
        return false;
    };
    name == "apply"
        && identifier_name(object) == Some(fn_name)
        && arguments.len() == 2
        && arguments[0].as_expression().and_then(identifier_name) == Some(context)
        && arguments[1].as_expression().and_then(identifier_name) == Some("arguments")
}

fn bare_name<'k>(stmt: &'k Statement<'_>) -> Option<&'k str> {
    let Statement::VariableDeclaration(declaration) = stmt else {
        return None;
    };
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    if declarator.init.is_some() {
        return None;
    }
    binding_name(&declarator.id)
}

fn unwrapped<'k, 'a>(
    mut statements: &'k [Statement<'a>],
    shape_names: &[&str],
) -> (&'k [Statement<'a>], Vec<&'k str>) {
    let mut hoisted = Vec::new();
    loop {
        let is_spare = |stmt: &&Statement<'a>| {
            skips_plain_wrappers()
                && bare_name(stmt).is_some_and(|name| !shape_names.contains(&name))
        };
        let mut others = statements.iter().filter(|stmt| !is_spare(stmt));
        let (Some(Statement::BlockStatement(block)), None) = (others.next(), others.next()) else {
            return (statements, hoisted);
        };
        hoisted.extend(statements.iter().filter_map(bare_name));
        statements = &block.body;
    }
}

fn applied_result<'k, 'a>(
    live: &[&'k Statement<'a>],
    declared: &[&str],
) -> Option<(
    &'k str,
    &'k Expression<'a>,
    &'k ExpressionStatement<'a>,
    &'k ReturnStatement<'a>,
)> {
    match live {
        [Statement::VariableDeclaration(declaration), Statement::ExpressionStatement(reset), Statement::ReturnStatement(ret)] =>
        {
            let declarator = sole_declarator(declaration)?;
            let result = binding_name(&declarator.id)?;
            Some((result, declarator.init.as_ref()?, reset, ret))
        }
        [declared_here, Statement::ExpressionStatement(applied), Statement::ExpressionStatement(reset), Statement::ReturnStatement(ret)] =>
        {
            let result = bare_name(declared_here)?;
            Some((result, assigned_value(applied, result)?, reset, ret))
        }
        [Statement::ExpressionStatement(applied), Statement::ExpressionStatement(reset), Statement::ReturnStatement(ret)] =>
        {
            let result = ret.argument.as_ref().and_then(identifier_name)?;
            if !declared.contains(&result) {
                return None;
            }
            Some((result, assigned_value(applied, result)?, reset, ret))
        }
        _ => None,
    }
}

fn returns_guarded_apply(function: &Function<'_>, context: &str, fn_name: &str) -> bool {
    let Some(body) = function.body.as_ref() else {
        return false;
    };
    let shape_names = [context, fn_name, ARGUMENTS];
    let (statements, mut hoisted) = unwrapped(&body.statements, &shape_names);
    let guarded: Vec<&Statement<'_>> = statements
        .iter()
        .filter(|statement| !is_initialised_inert_local(statement, &shape_names))
        .collect();
    hoisted.extend(guarded.iter().filter_map(|stmt| bare_name(stmt)));
    let rest: Vec<&Statement<'_>> = guarded
        .iter()
        .copied()
        .filter(|stmt| bare_name(stmt).is_none())
        .collect();
    let [Statement::IfStatement(statement)] = rest.as_slice() else {
        return false;
    };
    if identifier_name(&statement.test) != Some(fn_name) || statement.alternate.is_some() {
        return false;
    }
    let Statement::BlockStatement(block) = &statement.consequent else {
        return false;
    };
    if hoisted.iter().any(|name| shape_names.contains(name)) {
        return false;
    }
    let (taken, spare) = match skips_plain_wrappers() {
        true => unwrapped(&block.body, &shape_names),
        false => (block.body.as_slice(), Vec::new()),
    };
    let mut declared: Vec<&str> = taken.iter().filter_map(bare_name).collect();
    declared.extend(spare);
    declared.extend(hoisted);
    let live = live_statements(taken, &shape_names);
    let Some((result, init, reset, ret)) = applied_result(&live, &declared) else {
        return false;
    };
    applies_the_guarded_function(init, context, fn_name)
        && assigned_value(reset, fn_name)
            .is_some_and(|value| matches!(value, Expression::NullLiteral(_)))
        && ret.argument.as_ref().and_then(identifier_name) == Some(result)
        && ![context, fn_name, "arguments"].contains(&result)
}

fn is_empty_function(function: &Function<'_>) -> bool {
    has_no_params(function)
        && function
            .body
            .as_ref()
            .is_some_and(|body| body.statements.is_empty())
}

fn has_no_params(function: &Function<'_>) -> bool {
    function.params.items.is_empty() && function.params.rest.is_none()
}

#[derive(Clone, Copy, PartialEq)]
enum Apply {
    Literal,
    AnyKey,
}

fn chooses_the_guarded_function(
    init: &Expression<'_>,
    flag: &str,
    names: (&str, &str),
    apply: Apply,
) -> bool {
    let Expression::ConditionalExpression(choice) = init else {
        return false;
    };
    if identifier_name(&choice.test) != Some(flag) {
        return false;
    }
    let (Some(taken), Some(skipped)) = (
        plain_function(&choice.consequent),
        plain_function(&choice.alternate),
    ) else {
        return false;
    };
    has_no_params(taken)
        && (apply == Apply::AnyKey || returns_guarded_apply(taken, names.0, names.1))
        && is_empty_function(skipped)
}

fn inner_matches(inner: &Function<'_>, flag: &str, apply: Apply) -> bool {
    returner_shape(&inner.params, inner.body.as_deref(), flag, apply)
}

fn returner_matches(
    params: &FormalParameters<'_>,
    body: Option<&FunctionBody<'_>>,
    flag: &str,
) -> bool {
    returner_shape(params, body, flag, Apply::Literal)
}

fn returner_shape(
    params: &FormalParameters<'_>,
    body: Option<&FunctionBody<'_>>,
    flag: &str,
    apply: Apply,
) -> bool {
    let Some(names) = plain_params(params) else {
        return false;
    };
    let &[context, fn_name] = names.as_slice() else {
        return false;
    };
    if [context, fn_name].contains(&flag) {
        return false;
    }
    let Some(body) = body else {
        return false;
    };
    let (statements, _) = unwrapped(&body.statements, &[flag, context, fn_name, ARGUMENTS]);
    let live = live_statements(statements, &[flag]);
    let [Statement::VariableDeclaration(declaration), Statement::ExpressionStatement(reset), Statement::ReturnStatement(ret)] =
        live.as_slice()
    else {
        return false;
    };
    let Some(declarator) = sole_declarator(declaration) else {
        return false;
    };
    let (Some(rfn), Some(init)) = (binding_name(&declarator.id), declarator.init.as_ref()) else {
        return false;
    };
    ![flag, context, fn_name, "arguments"].contains(&rfn)
        && chooses_the_guarded_function(init, flag, (context, fn_name), apply)
        && assigned_value(reset, flag).is_some_and(is_false_literal)
        && ret.argument.as_ref().and_then(identifier_name) == Some(rfn)
}

fn controller_body<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k FunctionBody<'a>> {
    if let Some((outer, arguments)) = iife(expr) {
        if !arguments.is_empty() || !has_no_params(outer) || !is_plain_function(outer) {
            return None;
        }
        return outer.body.as_deref();
    }
    let (callee, arguments) = call_parts(expr)?;
    let Expression::ArrowFunctionExpression(arrow) = callee.without_parentheses() else {
        return None;
    };
    let ArrowFunctionBody::FunctionBody(body) = &arrow.body else {
        return None;
    };
    let plain = arguments.is_empty()
        && arrow.params.items.is_empty()
        && arrow.params.rest.is_none()
        && !arrow.r#async;
    plain.then_some(&**body)
}

pub fn is_call_controller(expr: &Expression<'_>) -> bool {
    controller_shape(expr, Apply::Literal)
}

fn controller_shape(expr: &Expression<'_>, apply: Apply) -> bool {
    let Some(body) = controller_body(expr) else {
        return false;
    };
    let (statements, _) = unwrapped(&body.statements, &[]);
    let live = live_statements(statements, &[]);
    let [Statement::VariableDeclaration(first_call), Statement::ReturnStatement(ret)] =
        live.as_slice()
    else {
        return false;
    };
    if !matches!(
        first_call.kind,
        VariableDeclarationKind::Var | VariableDeclarationKind::Let
    ) {
        return false;
    }
    let Some(declarator) = sole_declarator(first_call) else {
        return false;
    };
    let Some(flag) = binding_name(&declarator.id) else {
        return false;
    };
    if !declarator.init.as_ref().is_some_and(is_true_literal) {
        return false;
    }
    let Some(inner) = ret.argument.as_ref().and_then(plain_function) else {
        return false;
    };
    inner_matches(inner, flag, apply)
}

pub(crate) fn is_loose_call_controller(expr: &Expression<'_>) -> bool {
    controller_shape(expr, Apply::AnyKey)
}

fn loose_controller_declaration(stmt: &Statement<'_>) -> Option<SymbolId> {
    let (id, init) = single_declarator(stmt)?;
    if !controller_shape(init?, Apply::AnyKey) {
        return None;
    }
    id.symbol_id.get()
}

pub(crate) fn controller_declaration(stmt: &Statement<'_>) -> Option<SymbolId> {
    let (id, init) = single_declarator(stmt)?;
    if !is_call_controller(init?) {
        return None;
    }
    id.symbol_id.get()
}

fn is_immediate_controller_call(
    stmt: &Statement<'_>,
    controllers: &FxHashSet<SymbolId>,
    scoping: &Scoping,
) -> bool {
    let Statement::ExpressionStatement(stmt) = stmt else {
        return false;
    };
    let Some((outer, _)) = call_parts(&stmt.expression) else {
        return false;
    };
    let Some((inner, _)) = call_parts(outer) else {
        return false;
    };
    reference_symbol(inner, scoping).is_some_and(|symbol| controllers.contains(&symbol))
}

fn controller_variable(
    stmt: &Statement<'_>,
    controllers: &FxHashSet<SymbolId>,
    scoping: &Scoping,
) -> Option<SymbolId> {
    let (id, init) = single_declarator(stmt)?;
    let (callee, _) = call_parts(init?)?;
    if is_call_controller(callee.without_parentheses()) {
        return id.symbol_id.get();
    }
    let controller = reference_symbol(callee, scoping)?;
    if !controllers.contains(&controller) {
        return None;
    }
    id.symbol_id.get()
}

pub(crate) fn reference_symbol_of_bare_call(
    stmt: &Statement<'_>,
    scoping: &Scoping,
) -> Option<SymbolId> {
    let Statement::ExpressionStatement(stmt) = stmt else {
        return None;
    };
    let (callee, arguments) = call_parts(&stmt.expression)?;
    if !arguments.is_empty() {
        return None;
    }
    reference_symbol(callee, scoping)
}

fn is_bare_call(stmt: &Statement<'_>, variable: SymbolId, scoping: &Scoping) -> bool {
    reference_symbol_of_bare_call(stmt, scoping) == Some(variable)
}

pub(crate) fn shell_statements<'k, 'a>(
    stmt: &'k Statement<'a>,
) -> Option<&'k AVec<'a, Statement<'a>>> {
    let Statement::ExpressionStatement(stmt) = stmt else {
        return None;
    };
    let (function, arguments) = iife(&stmt.expression)?;
    if !arguments.is_empty() || !has_no_params(function) || !is_plain_function(function) {
        return None;
    }
    Some(&function.body.as_ref()?.statements)
}

fn set_flag<'k, 'a>(stmt: &'k Statement<'a>) -> Option<&'k IdentifierReference<'a>> {
    let Statement::ExpressionStatement(stmt) = stmt else {
        return None;
    };
    let Expression::AssignmentExpression(assignment) = &stmt.expression else {
        return None;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
        return None;
    };
    (assignment.operator == AssignmentOperator::Assign && is_true_literal(&assignment.right))
        .then_some(&**target)
}

fn reset_name<'k>(body: Option<&'k FunctionBody<'_>>) -> Option<&'k str> {
    body?.statements.iter().find_map(|stmt| {
        let Statement::ExpressionStatement(stmt) = stmt else {
            return None;
        };
        let Expression::AssignmentExpression(assignment) = &stmt.expression else {
            return None;
        };
        let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
            return None;
        };
        Some(target.name.as_str())
    })
}

fn returner_flag<'f>(expr: &Expression<'_>, flags: &[&'f str]) -> Option<&'f str> {
    let (params, body) = match without_unnamed(expr.without_parentheses()).without_parentheses() {
        Expression::FunctionExpression(function)
            if function.id.is_none() && is_plain_function(function) =>
        {
            (&function.params, function.body.as_deref())
        }
        Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => (&arrow.params, Some(&**body)),
            _ => return None,
        },
        _ => return None,
    };
    let name = reset_name(body)?;
    let flag = flags[flags.binary_search(&name).ok()?];
    returner_matches(params, body, flag).then_some(flag)
}

fn returner(expr: &Expression<'_>, flags: &[&str]) -> bool {
    returner_flag(expr, flags).is_some()
}

fn flag_of_statement<'f>(stmt: &Statement<'_>, flags: &[&'f str]) -> Option<&'f str> {
    if let Some((_, Some(init))) = single_declarator(stmt) {
        return returner_flag(init, flags)
            .or_else(|| call_parts(init).and_then(|(callee, _)| returner_flag(callee, flags)));
    }
    let Statement::ExpressionStatement(stmt) = stmt else {
        return None;
    };
    let (outer, _) = call_parts(&stmt.expression)?;
    let (inner, _) = call_parts(outer.without_parentheses())?;
    returner_flag(inner, flags)
}

struct FlagSet {
    reference: Option<ReferenceId>,
    at: Span,
}

struct FlagUse {
    sets: Vec<FlagSet>,
    returners: Vec<Span>,
    declared_first: bool,
}

fn let_names<'k>(stmt: &'k Statement<'_>) -> impl Iterator<Item = &'k str> {
    let declarations = match stmt {
        Statement::VariableDeclaration(declaration)
            if declaration.kind == VariableDeclarationKind::Let =>
        {
            declaration.declarations.as_slice()
        }
        _ => &[],
    };
    declarations
        .iter()
        .filter_map(|declarator| binding_name(&declarator.id))
}

struct FlagUses {
    flag_use: FlagUse,
    first_use: usize,
    declared_at: Option<usize>,
}

fn flag_uses<'a>(
    it: &AVec<'a, Statement<'a>>,
    returners: FxHashMap<&str, Vec<(usize, Span)>>,
    in_case: bool,
) -> Vec<FlagUse> {
    let mut uses: FxHashMap<&str, FlagUses> = returners
        .into_iter()
        .map(|(flag, found)| {
            let first_use = found.first().map_or(0, |(at, _)| *at);
            let flag_use = FlagUse {
                sets: Vec::new(),
                returners: found.into_iter().map(|(_, span)| span).collect(),
                declared_first: false,
            };
            let uses = FlagUses {
                flag_use,
                first_use,
                declared_at: None,
            };
            (flag, uses)
        })
        .collect();
    for (at, stmt) in it.iter().enumerate() {
        for name in let_names(stmt) {
            if let Some(found) = uses.get_mut(name) {
                found.declared_at.get_or_insert(at);
            }
        }
        let Some(target) = set_flag(stmt) else {
            continue;
        };
        if let Some(found) = uses.get_mut(target.name.as_str()) {
            found.first_use = found.first_use.min(at);
            found.flag_use.sets.push(FlagSet {
                reference: target.reference_id.get(),
                at: stmt.span(),
            });
        }
    }
    uses.into_values()
        .map(|found| FlagUse {
            declared_first: !in_case && found.declared_at.is_some_and(|at| at < found.first_use),
            ..found.flag_use
        })
        .collect()
}

fn flag_controller(stmt: &Statement<'_>, flags: &[&str]) -> Option<SymbolId> {
    let (id, init) = single_declarator(stmt)?;
    returner(init?, flags).then(|| id.symbol_id.get()).flatten()
}

#[derive(Default)]
struct Controllers {
    found: FxHashSet<SymbolId>,
    loose: FxHashSet<SymbolId>,
    inline: bool,
    returner_calls: FxHashSet<Span>,
    flags: Vec<FlagUse>,
    homes: Homes,
    in_case: bool,
}

fn is_returner_variable(stmt: &Statement<'_>, flags: &[&str]) -> bool {
    if flags.is_empty() {
        return false;
    }
    let Some((_, Some(init))) = single_declarator(stmt) else {
        return false;
    };
    let Some((callee, arguments)) = call_parts(init) else {
        return false;
    };
    let made =
        returner(callee.without_parentheses(), flags) || crate::mutants::inline_returners_trusted();
    arguments.len() == 2 && made
}

fn inline_controller_call(stmt: &Statement<'_>) -> bool {
    let Some((_, Some(init))) = single_declarator(stmt) else {
        return false;
    };
    call_parts(init).is_some_and(|(callee, _)| is_call_controller(callee.without_parentheses()))
}

impl<'a> VisitJs<'a> for Controllers {
    fn visit_statements(&mut self, it: &AVec<'a, Statement<'a>>) {
        let in_case = std::mem::take(&mut self.in_case);
        let mut flags: Vec<&str> = it
            .iter()
            .filter_map(|stmt| set_flag(stmt).map(|target| target.name.as_str()))
            .collect();
        flags.sort_unstable();
        flags.dedup();
        let mut returners: FxHashMap<&str, Vec<(usize, Span)>> = FxHashMap::default();
        for (at, stmt) in it.iter().enumerate() {
            if let Some(flag) = flag_of_statement(stmt, &flags) {
                returners.entry(flag).or_default().push((at, stmt.span()));
            }
            if let Some(symbol) = controller_declaration(stmt) {
                self.found.insert(symbol);
            }
            self.loose.extend(loose_controller_declaration(stmt));
            if let Some(symbol) = flag_controller(stmt, &flags) {
                self.found.insert(symbol);
            }
            self.inline |= inline_controller_call(stmt);
            if is_inline_returner_call(stmt, &flags) {
                self.inline = true;
                self.returner_calls.insert(stmt.span());
            }
            if is_returner_variable(stmt, &flags) {
                self.inline = true;
                self.returner_calls.insert(stmt.span());
            }
        }
        if !returners.is_empty() {
            self.flags.extend(flag_uses(it, returners, in_case));
        }
        walk_js::walk_statements(self, it);
    }

    fn visit_switch_case(&mut self, it: &SwitchCase<'a>) {
        if let Some(test) = &it.test {
            self.visit_expression(test);
        }
        self.in_case = true;
        self.visit_statements(&it.consequent);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let scope = it.scope_id.get();
        self.homes.enter(scope, it.params.span, false);
        walk_js::walk_function(self, it, flags);
        self.homes.leave(scope);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        let scope = it.scope_id.get();
        self.homes.enter(scope, it.params.span, true);
        walk_js::walk_arrow_function_expression(self, it);
        self.homes.leave(scope);
    }

    fn visit_with_statement(&mut self, it: &WithStatement<'a>) {
        self.homes.reaches_every_frame();
        walk_js::walk_with_statement(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Expression::Identifier(callee) = it.callee.without_parentheses() {
            if callee.name == DIRECT_EVAL {
                self.homes.reaches_every_frame();
            }
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if it.name == ARGUMENTS {
            self.homes.reads_arguments();
        }
    }
}

#[derive(Default)]
struct Frame {
    declared: FxHashSet<SymbolId>,
    reachable: FxHashSet<SymbolId>,
}

fn is_inert_value(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::FunctionExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::NullLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::StringLiteral(_)
    )
}

fn is_inert_object(expr: &Expression<'_>) -> bool {
    let Expression::ObjectExpression(object) = expr.without_parentheses() else {
        return false;
    };
    object.properties.iter().all(|property| {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return false;
        };
        !property.computed
            && property.kind == PropertyKind::Init
            && !matches!(&property.key, PropertyKey::StaticIdentifier(id) if id.name == "__proto__")
            && (is_inert_value(&property.value) || is_inert_object(&property.value))
    })
}

fn is_inert_local(stmt: &Statement<'_>) -> bool {
    let Statement::VariableDeclaration(declaration) = stmt else {
        return false;
    };
    declaration.declarations.iter().all(|declarator| {
        matches!(declarator.id, BindingPattern::BindingIdentifier(_))
            && declarator
                .init
                .as_ref()
                .is_none_or(|init| is_inert_value(init) || is_inert_object(init))
    })
}

fn is_initialised_inert_local(stmt: &Statement<'_>, shape_names: &[&str]) -> bool {
    let Statement::VariableDeclaration(declaration) = stmt else {
        return false;
    };
    is_inert_local(stmt)
        && declaration.declarations.iter().all(|declarator| {
            declarator.init.is_some()
                && binding_name(&declarator.id).is_some_and(|name| !shape_names.contains(&name))
        })
}

fn is_inert_iife(stmt: &Statement<'_>) -> bool {
    let Statement::ExpressionStatement(stmt) = stmt else {
        return false;
    };
    let Some((function, arguments)) = iife(&stmt.expression) else {
        return false;
    };
    arguments.is_empty()
        && has_no_params(function)
        && is_plain_function(function)
        && function.body.as_ref().is_some_and(|body| {
            body.directives.is_empty() && body.statements.iter().all(is_inert_local)
        })
}

fn is_inert_statement(stmt: &Statement<'_>) -> bool {
    match stmt {
        Statement::FunctionDeclaration(_) | Statement::EmptyStatement(_) => true,
        Statement::VariableDeclaration(declaration) => {
            declaration.declarations.iter().all(|declarator| {
                matches!(declarator.id, BindingPattern::BindingIdentifier(_))
                    && declarator.init.as_ref().is_none_or(is_inert_value)
            })
        }
        _ => false,
    }
}

fn called_body<'k, 'a>(stmt: &'k Statement<'a>) -> Option<&'k AVec<'a, Statement<'a>>> {
    let (_, init) = single_declarator(stmt)?;
    let (callee, arguments) = call_parts(init?.without_parentheses())?;
    if !arguments.is_empty() {
        return None;
    }
    match callee.without_parentheses() {
        Expression::FunctionExpression(function)
            if has_no_params(function) && is_plain_function(function) =>
        {
            Some(&function.body.as_ref()?.statements)
        }
        Expression::ArrowFunctionExpression(arrow)
            if !arrow.r#async && arrow.params.items.is_empty() && arrow.params.rest.is_none() =>
        {
            match &arrow.body {
                ArrowFunctionBody::FunctionBody(body) => Some(&body.statements),
                _ => None,
            }
        }
        _ => None,
    }
}

fn hoisted_body<'k, 'a>(stmt: &'k Statement<'a>) -> Option<&'k AVec<'a, Statement<'a>>> {
    let Statement::FunctionDeclaration(function) = stmt else {
        return None;
    };
    let simple = function.params.rest.is_none()
        && function.params.items.iter().all(|item| {
            item.initializer.is_none()
                && matches!(item.pattern, BindingPattern::BindingIdentifier(_))
        });
    if !simple || !is_plain_function(function) {
        return None;
    }
    Some(&function.body.as_ref()?.statements)
}

struct Removals<'k> {
    controllers: &'k FxHashSet<SymbolId>,
    scoping: &'k Scoping,
    annex_b: &'k AnnexBWrites,
    spans: Vec<Span>,
    removed: FxHashSet<Span>,
    variables: FxHashSet<SymbolId>,
    returner_calls: &'k FxHashSet<Span>,
    proof: &'k FxHashSet<SymbolId>,
    proxies: Option<&'k Proxies>,
    unproven: FxHashSet<SymbolId>,
    kept: bool,
    frames: Vec<Frame>,
    module: bool,
    placed_anywhere: bool,
    with_depth: usize,
}

pub(crate) fn registration<'k, 'a>(
    stmt: &'k Statement<'a>,
) -> Option<(Option<SymbolId>, &'k Expression<'a>)> {
    if let Some((id, init)) = single_declarator(stmt) {
        return Some((id.symbol_id.get(), init?));
    }
    let Statement::ExpressionStatement(stmt) = stmt else {
        return None;
    };
    let (outer, _) = call_parts(&stmt.expression)?;
    Some((None, outer.without_parentheses()))
}

#[derive(Default)]
struct GuardedReturners {
    count: usize,
}

impl<'a> VisitJs<'a> for GuardedReturners {
    fn visit_conditional_expression(&mut self, it: &ConditionalExpression<'a>) {
        let guarded = matches!(it.test.without_parentheses(), Expression::Identifier(_))
            && plain_function(&it.consequent).is_some()
            && plain_function(&it.alternate).is_some_and(is_empty_function);
        if guarded {
            self.count += 1;
        }
        walk_js::walk_conditional_expression(self, it);
    }
}

pub(crate) fn guarded_returners(program: &Program<'_>) -> usize {
    let mut returners = GuardedReturners::default();
    returners.visit_program(program);
    returners.count
}

const CONSOLE: &str = "console";
const PRINTED_SKIPPED_RETURNER: &str = ": function () {}";

#[derive(Default)]
struct ConsoleNamed {
    found: bool,
}

impl<'a> untwist_core::visit_js::VisitJs<'a> for ConsoleNamed {
    untwist_core::hooks!(visit_static_member_expression, visit_string_literal);

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        self.found |= it.property.name == CONSOLE;
        untwist_core::visit_js::walk_js::walk_static_member_expression(self, it);
    }

    fn visit_string_literal(&mut self, it: &StringLiteral<'a>) {
        self.found |= it.value == CONSOLE;
    }
}

struct RemovedConsole {
    spans: FxHashSet<Span>,
    named: ConsoleNamed,
}

impl<'a> untwist_core::visit_js::VisitJs<'a> for RemovedConsole {
    untwist_core::hooks!(visit_statement);

    fn visit_statement(&mut self, it: &Statement<'a>) {
        if self.named.found {
            return;
        }
        if self.spans.contains(&it.span()) {
            self.named.visit_statement(it);
            return;
        }
        untwist_core::visit_js::walk_js::walk_statement(self, it);
    }
}

fn removes_console_silencing(program: &Program<'_>, spans: &[Span]) -> bool {
    let mut removed = RemovedConsole {
        spans: spans.iter().copied().collect(),
        named: ConsoleNamed::default(),
    };
    untwist_core::visit_js::VisitJs::visit_program(&mut removed, program);
    removed.named.found
}

struct LockRegistrations<'k> {
    scoping: &'k Scoping,
    found: bool,
}

impl<'a> VisitJs<'a> for LockRegistrations<'_> {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if self.found {
            return;
        }
        self.found = emitted_arguments(&it.arguments, self.scoping)
            && it.arguments[1]
                .as_expression()
                .is_some_and(is_domain_lock_callback);
        walk_js::walk_call_expression(self, it);
    }
}

fn registers_a_domain_lock(program: &Program<'_>, scoping: &Scoping) -> bool {
    let mut locks = LockRegistrations {
        scoping,
        found: false,
    };
    locks.visit_program(program);
    locks.found
}

fn is_inert_context(expr: &Expression<'_>, scoping: &Scoping) -> bool {
    match expr.without_parentheses() {
        Expression::Identifier(id) => {
            id.name == "undefined" && resolved_symbol(id, scoping).is_none()
        }
        Expression::ThisExpression(_)
        | Expression::NullLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::StringLiteral(_) => true,
        Expression::UnaryExpression(unary) => {
            unary.operator == UnaryOperator::Void
                && matches!(unary.argument, Expression::NumericLiteral(_))
        }
        _ => false,
    }
}

fn is_callback_expression(expr: &Expression<'_>) -> bool {
    matches!(
        without_unnamed(expr.without_parentheses()).without_parentheses(),
        Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)
    )
}

pub(crate) fn emitted_arguments(arguments: &[Argument<'_>], scoping: &Scoping) -> bool {
    let [context, callback] = arguments else {
        return false;
    };
    context
        .as_expression()
        .is_some_and(|context| is_inert_context(context, scoping))
        && callback.as_expression().is_some_and(is_callback_expression)
}

pub(crate) fn emitted_call(stmt: &Statement<'_>, scoping: &Scoping) -> bool {
    if let Statement::ExpressionStatement(expression) = stmt {
        let passes_nothing =
            call_parts(&expression.expression).is_some_and(|(_, arguments)| arguments.is_empty());
        if !passes_nothing {
            return false;
        }
    }
    registration(stmt)
        .and_then(|(_, call)| call_parts(call.without_parentheses()))
        .is_some_and(|(_, arguments)| emitted_arguments(arguments, scoping))
}

fn is_inline_returner_call(stmt: &Statement<'_>, flags: &[&str]) -> bool {
    if flags.is_empty() {
        return false;
    }
    let Statement::ExpressionStatement(stmt) = stmt else {
        return false;
    };
    let Some((outer, arguments)) = call_parts(&stmt.expression) else {
        return false;
    };
    let Some((inner, inner_arguments)) = call_parts(outer.without_parentheses()) else {
        return false;
    };
    arguments.is_empty()
        && inner_arguments.len() == 2
        && (returner(inner.without_parentheses(), flags)
            || crate::mutants::inline_returners_trusted())
}

impl Removals<'_> {
    fn is_shell(&self, stmt: &Statement<'_>) -> bool {
        let Some(body) = shell_statements(stmt) else {
            return false;
        };
        body.iter().all(|inner| {
            is_immediate_controller_call(inner, self.controllers, self.scoping)
                && self.emitted_site(inner)
                && self.runs_only_protection(inner)
        })
    }

    fn runs_only_protection(&self, stmt: &Statement<'_>) -> bool {
        let Some((own, call)) = registration(stmt) else {
            return false;
        };
        let Some((callee, arguments)) = call_parts(call.without_parentheses()) else {
            return false;
        };
        let [_, callback] = arguments.as_slice() else {
            return false;
        };
        let Some(callback) = callback.as_expression() else {
            return false;
        };
        let roles = Roles {
            own,
            controller: reference_symbol(callee, self.scoping),
            protections: Some(self.proof),
            proxies: self.proxies,
            arrows: self.placed_anywhere,
            is_unpolished: false,
        };
        is_protection_callback(callback, roles, self.scoping)
            || (self.placed_anywhere && is_domain_lock_callback(callback))
    }

    fn declared_once(&self, symbol: SymbolId) -> bool {
        self.scoping.symbol_redeclarations(symbol).is_empty() && !self.annex_b.may_write(symbol)
    }

    fn controller_declared_before(&self, stmt: &Statement<'_>) -> bool {
        let controller = registration(stmt)
            .and_then(|(_, call)| call_parts(call.without_parentheses()))
            .and_then(|(callee, _)| reference_symbol(callee, self.scoping));
        self.placed_anywhere
            || controller.is_none_or(|symbol| {
                self.frames.last().is_some_and(|frame| {
                    frame.declared.contains(&symbol) || frame.reachable.contains(&symbol)
                })
            })
    }

    fn emitted_site(&self, stmt: &Statement<'_>) -> bool {
        self.with_depth == 0
            && emitted_call(stmt, self.scoping)
            && self.controller_declared_before(stmt)
    }

    fn record(&mut self, stmt: &Statement<'_>) -> Option<Option<SymbolId>> {
        let declared = single_declarator(stmt)
            .and_then(|(id, _)| id.symbol_id.get())
            .filter(|symbol| self.controllers.contains(symbol));
        if let Some(controller) = declared {
            if self.with_depth > 0 {
                self.unproven.insert(controller);
                self.kept = true;
                return None;
            }
            if let Some(frame) = self.frames.last_mut() {
                frame.declared.insert(controller);
            }
            self.mark(stmt.span());
            return Some(None);
        }
        if self.is_shell(stmt) {
            self.mark(stmt.span());
            return Some(None);
        }
        let returner_call = self.returner_calls.contains(&stmt.span());
        let registers =
            is_immediate_controller_call(stmt, self.controllers, self.scoping) || returner_call;
        let variable = controller_variable(stmt, self.controllers, self.scoping).or_else(|| {
            returner_call
                .then(|| single_declarator(stmt).and_then(|(id, _)| id.symbol_id.get()))
                .flatten()
        });
        if !(registers || variable.is_some()) {
            return None;
        }
        let sound_variable = variable.is_none_or(|symbol| self.declared_once(symbol));
        if !sound_variable || !self.emitted_site(stmt) || !self.runs_only_protection(stmt) {
            self.keep(stmt);
            return None;
        }
        self.mark(stmt.span());
        self.variables.extend(variable);
        Some(variable)
    }

    fn mark(&mut self, span: Span) {
        self.spans.push(span);
        self.removed.insert(span);
    }

    fn keep(&mut self, stmt: &Statement<'_>) {
        let controller = registration(stmt)
            .and_then(|(_, call)| call_parts(call.without_parentheses()))
            .and_then(|(callee, _)| reference_symbol(callee, self.scoping));
        self.unproven.extend(controller);
        self.kept = true;
    }

    fn sets_a_local(&self, stmt: &Statement<'_>) -> bool {
        let root = self.scoping.root_scope_id();
        set_flag(stmt)
            .and_then(|target| resolved_symbol(target, self.scoping))
            .is_some_and(|symbol| self.scoping.symbol_scope_id(symbol) != root)
    }

    fn declared_first(&self, statements: &[Statement<'_>]) -> FxHashSet<SymbolId> {
        let mut found = FxHashSet::default();
        if self.with_depth > 0 || (self.module && self.frames.is_empty()) {
            return found;
        }
        for stmt in statements {
            let controller = single_declarator(stmt)
                .and_then(|(id, _)| id.symbol_id.get())
                .filter(|symbol| self.controllers.contains(symbol));
            match controller {
                Some(symbol) => {
                    found.insert(symbol);
                }
                None if is_inert_statement(stmt) || self.sets_a_local(stmt) => {}
                None => break,
            }
        }
        found
    }

    fn visit_list<'a>(
        &mut self,
        it: &AVec<'a, Statement<'a>>,
        reachable: FxHashSet<SymbolId>,
        leading: FxHashSet<SymbolId>,
    ) {
        let first = self.declared_first(it);
        self.visit_list_after(it, first, (reachable, leading));
    }

    fn visit_list_after<'a>(
        &mut self,
        it: &AVec<'a, Statement<'a>>,
        mut inherited: FxHashSet<SymbolId>,
        (reachable, leading): (FxHashSet<SymbolId>, FxHashSet<SymbolId>),
    ) {
        inherited.extend(reachable.iter().copied());
        let mut opening = reachable.clone();
        opening.extend(leading);
        self.frames.push(Frame {
            declared: FxHashSet::default(),
            reachable: opening,
        });
        let mut armed = FxHashSet::default();
        let mut opening_run = true;
        for (at, stmt) in it.iter().enumerate() {
            if opening_run && at > 0 && !self.removed.contains(&it[at - 1].span()) {
                opening_run = false;
                if let Some(frame) = self.frames.last_mut() {
                    frame.reachable.clone_from(&reachable);
                }
            }
            match self.record(stmt) {
                Some(Some(variable)) if !self.placed_anywhere => {
                    self.remove_later_calls(&it[at + 1..], variable);
                }
                Some(_) => {}
                None => self.visit_unrecorded(stmt, &inherited, &armed),
            }
            armed = self.armed_after(stmt, armed);
        }
        self.frames.pop();
    }

    fn visit_unrecorded<'a>(
        &mut self,
        stmt: &Statement<'a>,
        inherited: &FxHashSet<SymbolId>,
        armed: &FxHashSet<SymbolId>,
    ) {
        if let Some(body) = hoisted_body(stmt) {
            self.visit_list(body, inherited.clone(), FxHashSet::default());
            return;
        }
        match called_body(stmt) {
            Some(body) if !armed.is_empty() => {
                self.visit_list(body, FxHashSet::default(), armed.clone());
            }
            _ => untwist_core::visit_js::walk_js::walk_statement(self, stmt),
        }
    }

    fn armed_after(
        &self,
        stmt: &Statement<'_>,
        mut armed: FxHashSet<SymbolId>,
    ) -> FxHashSet<SymbolId> {
        if self.with_depth > 0 {
            return FxHashSet::default();
        }
        let declared = single_declarator(stmt)
            .and_then(|(id, _)| id.symbol_id.get())
            .filter(|symbol| self.controllers.contains(symbol));
        match declared {
            Some(symbol) => {
                armed.insert(symbol);
                armed
            }
            None if is_inert_statement(stmt) => armed,
            None => FxHashSet::default(),
        }
    }

    fn remove_later_calls(&mut self, later: &[Statement<'_>], variable: SymbolId) {
        let calls: Vec<Span> = later
            .iter()
            .filter(|stmt| is_bare_call(stmt, variable, self.scoping))
            .map(GetSpan::span)
            .collect();
        for span in calls {
            self.mark(span);
        }
    }
}

impl<'a> untwist_core::visit_js::VisitJs<'a> for Removals<'_> {
    untwist_core::hooks!(visit_statements, visit_with_statement, visit_switch_case);

    fn visit_statements(&mut self, it: &AVec<'a, Statement<'a>>) {
        self.visit_list(it, FxHashSet::default(), FxHashSet::default());
    }

    fn visit_with_statement(&mut self, it: &WithStatement<'a>) {
        self.with_depth += 1;
        untwist_core::visit_js::walk_js::walk_with_statement(self, it);
        self.with_depth -= 1;
    }

    fn visit_switch_case(&mut self, it: &SwitchCase<'a>) {
        if let Some(test) = &it.test {
            self.visit_expression(test);
        }
        let none = FxHashSet::default;
        self.visit_list_after(&it.consequent, none(), (none(), none()));
    }
}

enum Plan {
    Nothing,
    Refused,
    KeptTogether,
    LockKept,
    Partial(Vec<Span>, FxHashSet<SymbolId>),
    Remove(Vec<Span>, FxHashSet<SymbolId>),
}

struct BareCalls<'k> {
    variables: &'k FxHashSet<SymbolId>,
    scoping: &'k Scoping,
    spans: Vec<Span>,
    with_depth: usize,
}

impl<'a> VisitJs<'a> for BareCalls<'_> {
    fn visit_statements(&mut self, it: &AVec<'a, Statement<'a>>) {
        for stmt in it {
            let called = self.with_depth == 0
                && reference_symbol_of_bare_call(stmt, self.scoping)
                    .is_some_and(|symbol| self.variables.contains(&symbol));
            if called {
                self.spans.push(stmt.span());
            }
        }
        walk_js::walk_statements(self, it);
    }

    fn visit_with_statement(&mut self, it: &WithStatement<'a>) {
        self.with_depth += 1;
        walk_js::walk_with_statement(self, it);
        self.with_depth -= 1;
    }
}

struct Inputs<'k> {
    scoping: &'k Scoping,
    unsafe_lane: bool,
    annex_b: &'k AnnexBWrites,
    returner_calls: &'k FxHashSet<Span>,
    proof: &'k FxHashSet<SymbolId>,
    proxies: Option<&'k Proxies>,
}

fn removals<'k>(
    program: &Program<'_>,
    inputs: &Inputs<'k>,
    controllers: &'k FxHashSet<SymbolId>,
) -> Removals<'k> {
    let mut removals = Removals {
        controllers,
        scoping: inputs.scoping,
        annex_b: inputs.annex_b,
        spans: Vec::new(),
        removed: FxHashSet::default(),
        variables: FxHashSet::default(),
        returner_calls: inputs.returner_calls,
        proof: inputs.proof,
        proxies: inputs.proxies,
        unproven: FxHashSet::default(),
        kept: false,
        frames: Vec::new(),
        module: program.source_type.is_module(),
        placed_anywhere: inputs.unsafe_lane,
        with_depth: 0,
    };
    untwist_core::visit_js::VisitJs::visit_program(&mut removals, program);
    removals
}

struct RemovedSpans {
    starts: Vec<u32>,
    reach: Vec<u32>,
}

impl RemovedSpans {
    fn of(spans: &[Span]) -> Self {
        let mut sorted = spans.to_vec();
        sorted.sort_unstable_by_key(|span| span.start);
        let starts = sorted.iter().map(|span| span.start).collect();
        let reach = sorted
            .iter()
            .scan(0, |furthest, span| {
                *furthest = span.end.max(*furthest);
                Some(*furthest)
            })
            .collect();
        Self { starts, reach }
    }

    fn contains(&self, inner: Span) -> bool {
        let before = self.starts.partition_point(|&start| start <= inner.start);
        before > 0 && inner.end <= self.reach[before - 1]
    }
}

fn is_settable_flag(scoping: &Scoping, symbol: SymbolId, flag: &FlagUse) -> bool {
    let flags = scoping.symbol_flags(symbol);
    if flags.is_const_variable() {
        return false;
    }
    flags.contains(SymbolFlags::FunctionScopedVariable)
        || (flags.contains(SymbolFlags::BlockScopedVariable) && flag.declared_first)
}

fn flag_read_elsewhere(
    program: &Program<'_>,
    (flags, homes): (&[FlagUse], &Homes),
    spans: &[Span],
    scoping: &Scoping,
) -> bool {
    let removed_spans = RemovedSpans::of(spans);
    let removed: Vec<&FlagUse> = flags
        .iter()
        .filter(|flag| {
            flag.returners
                .iter()
                .any(|&returner| removed_spans.contains(returner))
        })
        .collect();
    if removed.is_empty() {
        return false;
    }
    let mut symbols = FxHashSet::default();
    for flag in &removed {
        for set in &flag.sets {
            let symbol = set
                .reference
                .and_then(|reference| scoping.get_reference(reference).symbol_id());
            let Some(symbol) = symbol else {
                return true;
            };
            if !is_settable_flag(scoping, symbol, flag) || !is_private_local(homes, scoping, symbol)
            {
                return true;
            }
            symbols.insert(symbol);
        }
    }
    let mut ignored = spans.to_vec();
    ignored.extend(
        removed
            .iter()
            .flat_map(|flag| flag.sets.iter().map(|set| set.at)),
    );
    has_stray_reference(program, &symbols, &ignored, scoping)
}

fn unrecognized_controllers(program: &Program<'_>, controllers: &Controllers) -> bool {
    !controllers.loose.is_subset(&controllers.found)
        || (!controllers.inline && guarded_returners(program) > controllers.found.len())
}

#[derive(Clone, Copy, Default)]
struct PartialRemovals {
    forbidden: bool,
    applied: bool,
}

thread_local! {
    static PARTIAL: Cell<PartialRemovals> = Cell::new(PartialRemovals::default());
}

fn update_partial(change: impl FnOnce(&mut PartialRemovals)) {
    PARTIAL.with(|partial| {
        let mut state = partial.get();
        change(&mut state);
        partial.set(state);
    });
}

pub fn partial_removal_unsettled(output: &str) -> bool {
    PARTIAL.with(|partial| partial.get().applied)
        && (output.contains(PRINTED_SKIPPED_RETURNER)
            || crate::debug_protection::keeps_a_live_protection(output))
}

pub fn forget_partial_removals() {
    update_partial(|state| {
        state.applied = false;
    });
}

pub(crate) fn note_provisional_removal() {
    update_partial(|state| state.applied = true);
}

pub struct PartialRemovalsForbidden(bool);

impl PartialRemovalsForbidden {
    pub fn enter() -> Self {
        let mut was = false;
        update_partial(|state| was = std::mem::replace(&mut state.forbidden, true));
        Self(was)
    }
}

impl Drop for PartialRemovalsForbidden {
    fn drop(&mut self) {
        let was = self.0;
        update_partial(|state| state.forbidden = was);
    }
}

pub(crate) fn partial_removals_forbidden() -> bool {
    PARTIAL.with(|partial| partial.get().forbidden)
}

fn plan(program: &Program<'_>, scoping: &Scoping, unsafe_lane: bool) -> Plan {
    let mut controllers = Controllers::default();
    controllers.visit_program(program);
    if controllers.found.is_empty() && controllers.loose.is_empty() && !controllers.inline {
        return Plan::Nothing;
    }
    if !unsafe_lane && registers_a_domain_lock(program, scoping) {
        return Plan::LockKept;
    }
    if controllers.found.is_empty() && !controllers.inline {
        return Plan::Nothing;
    }
    let protections = crate::debug_protection::protection_symbols(program, scoping);
    let proxies = unsafe_lane.then(|| Proxies::of(program, scoping));
    let annex_b = AnnexBWrites::of(program, scoping);
    let inputs = Inputs {
        scoping,
        unsafe_lane,
        annex_b: &annex_b,
        returner_calls: &controllers.returner_calls,
        proof: &protections,
        proxies: proxies.as_ref(),
    };
    let declared_once: FxHashSet<SymbolId> = controllers
        .found
        .iter()
        .copied()
        .filter(|&symbol| {
            scoping.symbol_redeclarations(symbol).is_empty() && !annex_b.may_write(symbol)
        })
        .collect();
    let incomplete = declared_once.len() != controllers.found.len();
    let whole = attempt(program, &inputs, &controllers, &declared_once, incomplete);
    if !unsafe_lane
        || !matches!(whole, Plan::Refused)
        || !(2..=MAX_NARROWED_CONTROLLERS).contains(&declared_once.len())
    {
        return whole;
    }
    narrowed(program, &inputs, &controllers, &declared_once)
}

fn narrowed(
    program: &Program<'_>,
    inputs: &Inputs<'_>,
    controllers: &Controllers,
    declared_once: &FxHashSet<SymbolId>,
) -> Plan {
    let mut candidates: Vec<SymbolId> = declared_once.iter().copied().collect();
    candidates.sort_unstable();
    let removable: FxHashSet<SymbolId> = candidates
        .into_iter()
        .filter(|&symbol| {
            let single = std::iter::once(symbol).collect();
            matches!(
                attempt(program, inputs, controllers, &single, true),
                Plan::Remove(..)
            )
        })
        .collect();
    if removable.is_empty() {
        return Plan::Refused;
    }
    attempt(program, inputs, controllers, &removable, true)
}

fn attempt(
    program: &Program<'_>,
    inputs: &Inputs<'_>,
    controllers: &Controllers,
    declared_once: &FxHashSet<SymbolId>,
    incomplete: bool,
) -> Plan {
    let scoping = inputs.scoping;
    let first = removals(program, inputs, declared_once);
    let kept = first.kept
        || incomplete
        || (!inputs.unsafe_lane && unrecognized_controllers(program, controllers));
    let proven: FxHashSet<SymbolId> = declared_once.difference(&first.unproven).copied().collect();
    let Removals {
        mut spans,
        variables,
        ..
    } = if first.unproven.is_empty() {
        first
    } else {
        removals(program, inputs, &proven)
    };
    if inputs.unsafe_lane {
        let mut bare = BareCalls {
            variables: &variables,
            scoping,
            spans: Vec::new(),
            with_depth: 0,
        };
        bare.visit_program(program);
        spans.extend(bare.spans);
    }
    let mut tracked = proven;
    tracked.extend(variables);
    if has_stray_reference(program, &tracked, &spans, scoping)
        || flag_read_elsewhere(
            program,
            (&controllers.flags, &controllers.homes),
            &spans,
            scoping,
        )
    {
        return Plan::Refused;
    }
    match (spans.is_empty(), kept) {
        (false, _) if !inputs.unsafe_lane && removes_console_silencing(program, &spans) => {
            match partial_removals_forbidden() {
                true => Plan::KeptTogether,
                false => Plan::Partial(spans, tracked),
            }
        }
        (false, _) => Plan::Remove(spans, tracked),
        (true, true) => Plan::Refused,
        (true, false) => Plan::Nothing,
    }
}

fn callback_built_ins_intact<'a>(program: &Program<'a>, spans: &[Span], cx: &Cx<'a, '_>) -> bool {
    let module = has_module_syntax(program);
    let mut skipped: FxHashSet<Span> = spans.iter().copied().collect();
    skipped.extend(crate::debug_protection::planned_removal(program, spans, cx));
    let scan = |plain_keys: Option<&FxHashSet<SymbolId>>| {
        scan_outside_with_regexp_statics(
            program,
            cx.scoping(),
            module,
            &CALLBACK_RELIES_ON,
            (&skipped, plain_keys),
        ) == Builtins::Intact
    };
    if scan(None) {
        return true;
    }
    let ids = crate::calls::agnostic::proven_module_id_params(program, cx.scoping());
    !ids.is_empty() && scan(Some(&ids))
}

#[derive(Default)]
pub struct SelfDefending;

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(SelfDefending)
}

impl<'a> Pass<'a> for SelfDefending {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if crate::legacy_reach::has_runner_containers() {
            let emptied = remove_empty_containers(program, cx);
            cx.changed_by(emptied);
        }
        let (spans, tracked, partial) = match plan(program, cx.scoping(), cx.opts.unsafe_transforms)
        {
            Plan::Nothing => return,
            Plan::Refused => {
                cx.note(notes::SELF_DEFENDING_REFERENCE_KEPT, None);
                return;
            }
            Plan::KeptTogether => {
                cx.note(notes::PROTECTIONS_KEPT_TOGETHER, None);
                return;
            }
            Plan::LockKept => {
                cx.note(notes::DOMAIN_LOCK_KEPT, None);
                return;
            }
            Plan::Partial(spans, tracked) => (spans, tracked, true),
            Plan::Remove(spans, tracked) => (spans, tracked, false),
        };
        match refusal(program, (&spans, &tracked), cx) {
            Some(note) => cx.note(note, None),
            None => remove(program, &spans, cx, partial),
        }
    }
}

fn refusal<'a>(
    program: &Program<'a>,
    (spans, tracked): (&[Span], &FxHashSet<SymbolId>),
    cx: &Cx<'a, '_>,
) -> Option<&'static str> {
    if reaches_a_script_global_once_removed(tracked, spans, program, cx) {
        return Some(notes::SELF_DEFENDING_GLOBAL_REACH);
    }
    if crate::directives::removes_what_an_eval_reads(cx.scoping(), spans) {
        return Some(notes::SELF_DEFENDING_REFERENCE_KEPT);
    }
    if crate::directives::removes_hoist_blocker(cx.scoping(), spans) {
        return Some(notes::PROTECTION_HOIST_BLOCKER_KEPT);
    }
    if !cx.opts.unsafe_transforms && !callback_built_ins_intact(program, spans, cx) {
        return Some(notes::SELF_DEFENDING_BUILTIN_PATCHED);
    }
    None
}

fn remove<'a>(program: &mut Program<'a>, spans: &[Span], cx: &mut Cx<'a, '_>, partial: bool) {
    let (wanted, applied) = match remove_protection_statements(program, spans, cx) {
        Ok(counts) => counts,
        Err(span) => {
            cx.note(notes::SELF_DEFENDING_NO_USABLE_SPAN, Some(span));
            return;
        }
    };
    let mut emptied = remove_emptied_shells(program, spans, cx);
    if crate::legacy_reach::has_runner_containers() {
        emptied += remove_empty_containers(program, cx);
    }
    cx.changed_by(applied + emptied);
    if partial && applied > 0 {
        note_provisional_removal();
    }
    if applied != wanted {
        cx.note(
            notes::planned_and_applied_removals(PASS, wanted, applied),
            None,
        );
    }
}

struct EmptiedShells<'s> {
    removed: &'s [Span],
    found: Vec<Span>,
}

impl<'a> VisitJs<'a> for EmptiedShells<'_> {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        let span = it.span();
        let held = self
            .removed
            .iter()
            .any(|inner| span.start <= inner.start && inner.end <= span.end && span != *inner);
        if !held {
            return;
        }
        if is_empty_shell(it) {
            self.found.push(span);
            return;
        }
        walk_js::walk_statement(self, it);
    }
}

fn is_empty_shell(stmt: &Statement<'_>) -> bool {
    let Statement::ExpressionStatement(stmt) = stmt else {
        return false;
    };
    let Some((function, arguments)) = iife(&stmt.expression) else {
        return false;
    };
    arguments.is_empty() && is_empty_body(function)
}

fn is_empty_container(stmt: &Statement<'_>) -> bool {
    let Statement::ExpressionStatement(stmt) = stmt else {
        return false;
    };
    matches!(stmt.expression.without_parentheses(),
        Expression::FunctionExpression(function) if is_empty_body(function))
}

fn is_empty_body(function: &Function<'_>) -> bool {
    has_no_params(function)
        && is_plain_function(function)
        && function
            .body
            .as_ref()
            .is_some_and(|body| body.directives.is_empty() && all_empty(&body.statements))
}

fn all_empty(statements: &[Statement<'_>]) -> bool {
    statements.iter().all(|stmt| match stmt {
        Statement::EmptyStatement(_) => true,
        Statement::BlockStatement(block) => all_empty(&block.body),
        _ => false,
    })
}

fn remove_emptied_shells<'a>(
    program: &mut Program<'a>,
    removed: &[Span],
    cx: &mut Cx<'a, '_>,
) -> usize {
    let mut shells = EmptiedShells {
        removed,
        found: Vec::new(),
    };
    shells.visit_program(program);
    let mut removals = StmtEdits::new();
    for span in shells.found {
        removals.remove(span);
    }
    removals.apply(program, cx.allocator(), cx.scoping_mut())
}

#[derive(Default)]
struct EmptyContainers {
    found: Vec<Span>,
}

impl<'a> untwist_core::visit_js::VisitJs<'a> for EmptyContainers {
    untwist_core::hooks!(visit_statement);

    fn visit_statement(&mut self, it: &Statement<'a>) {
        let span = it.span();
        let container = crate::legacy_reach::is_runner_container(span)
            || crate::legacy_reach::containers_reprinted();
        if container && is_empty_container(it) {
            self.found.push(span);
            return;
        }
        untwist_core::visit_js::walk_js::walk_statement(self, it);
    }
}

fn remove_empty_containers<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>) -> usize {
    let mut containers = EmptyContainers::default();
    untwist_core::visit_js::VisitJs::visit_program(&mut containers, program);
    if containers.found.is_empty() {
        return 0;
    }
    let mut removals = StmtEdits::new();
    for span in containers.found {
        removals.remove(span);
    }
    removals.apply(program, cx.allocator(), cx.scoping_mut())
}
