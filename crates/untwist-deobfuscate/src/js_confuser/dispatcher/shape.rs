use oxc_ast::ast::*;
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, LogicalOperator};
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use untwist_core::semantic::is_written_constant;

use super::super::strings::lifted::rest_symbol;
pub(super) use super::lifted::lifted_head;
use super::lifted::{lifted_params, unpacks_into_lets};

pub(super) struct Entry {
    pub(super) key: String,
    pub(super) lifted: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Anchor {
    Declared,
    Assigned(ReferenceId),
}

pub(super) struct Machine {
    pub(super) dispatcher: SymbolId,
    pub(super) payload: SymbolId,
    pub(super) cache: SymbolId,
    pub(super) setter: SymbolId,
    pub(super) wrapper: SymbolId,
    pub(super) fns: SymbolId,
    pub(super) anchor: Anchor,
    pub(super) scope: ScopeId,
    pub(super) lifted: bool,
    pub(super) keys: [String; 4],
    pub(super) lengths: FxHashMap<String, f64>,
    pub(super) entries: Vec<Entry>,
    pub(super) payload_refs: Vec<ReferenceId>,
    pub(super) cache_refs: Vec<ReferenceId>,
}

pub(super) const CLEAR: usize = 0;
pub(super) const NON_CALL: usize = 1;
pub(super) const AS_OBJECT: usize = 2;
pub(super) const PROPERTY: usize = 3;

use super::super::ast::PatternParts;
pub(super) use super::super::ast::{member, property_key, string, Ctx, Key};

fn indexed(cx: &Ctx<'_>, expr: &Expression<'_>, object: SymbolId, index: SymbolId) -> bool {
    matches!(member(expr), Some((o, Key::Expr(k))) if cx.is(o, object) && cx.is(k, index))
}

fn body_of<'k, 'a>(stmt: &'k Statement<'a>) -> &'k [Statement<'a>] {
    match stmt {
        Statement::BlockStatement(block) => &block.body,
        other => std::slice::from_ref(other),
    }
}

fn expression_of<'k, 'a>(stmt: &'k Statement<'a>) -> Option<&'k Expression<'a>> {
    match stmt {
        Statement::ExpressionStatement(s) => Some(&s.expression),
        _ => None,
    }
}

fn single_expression<'k, 'a>(stmt: &'k Statement<'a>) -> Option<&'k Expression<'a>> {
    match body_of(stmt) {
        [only] => expression_of(only),
        _ => None,
    }
}

fn returned<'k, 'a>(stmt: &'k Statement<'a>) -> Option<&'k Expression<'a>> {
    match body_of(stmt) {
        [Statement::ReturnStatement(ret)] => ret.argument.as_ref(),
        _ => None,
    }
}

pub(super) fn reference(expr: &Expression<'_>) -> Option<ReferenceId> {
    match expr.without_parentheses() {
        Expression::Identifier(id) => id.reference_id.get(),
        _ => None,
    }
}

pub(super) fn assignment<'k, 'a>(
    cx: &Ctx<'_>,
    expr: &'k Expression<'a>,
) -> Option<(SymbolId, ReferenceId, &'k Expression<'a>)> {
    let Expression::AssignmentExpression(assign) = expr.without_parentheses() else {
        return None;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
        return None;
    };
    if assign.operator != AssignmentOperator::Assign {
        return None;
    }
    let reference = id.reference_id.get()?;
    let symbol = cx.scoping.get_reference(reference).symbol_id()?;
    Some((symbol, reference, &assign.right))
}

type Declared<'k, 'a> = Vec<(SymbolId, Option<&'k Expression<'a>>)>;

fn leading_vars<'k, 'a>(
    cx: &Ctx<'_>,
    statements: &'k [Statement<'a>],
    lifted: bool,
) -> Option<(Declared<'k, 'a>, usize)> {
    let mut declared = Vec::new();
    let mut used = 0;
    for statement in statements {
        let Statement::VariableDeclaration(declaration) = statement else {
            break;
        };
        let kind_ok = match declaration.kind {
            VariableDeclarationKind::Var => !lifted,
            VariableDeclarationKind::Let | VariableDeclarationKind::Const => lifted,
            _ => false,
        };
        if !kind_ok {
            return None;
        }
        for declarator in &declaration.declarations {
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return None;
            };
            let symbol = id.symbol_id.get()?;
            if is_written_constant(cx.scoping, symbol) {
                return None;
            }
            declared.push((symbol, declarator.init.as_ref()));
        }
        used += 1;
    }
    Some((declared, used))
}

struct Locals {
    lifted: bool,
    name: SymbolId,
    flag: SymbolId,
    returns: SymbolId,
    lengths: SymbolId,
    output: SymbolId,
    fns: SymbolId,
}

fn plain_param(item: &FormalParameter<'_>) -> Option<SymbolId> {
    match (&item.pattern, &item.initializer) {
        (BindingPattern::BindingIdentifier(id), None) => id.symbol_id.get(),
        _ => None,
    }
}

fn lengths_of(object: &ObjectExpression<'_>) -> Option<FxHashMap<String, f64>> {
    object
        .properties
        .iter()
        .map(|property| {
            let ObjectPropertyKind::ObjectProperty(p) = property else {
                return None;
            };
            if p.kind != PropertyKind::Init || p.method || p.shorthand {
                return None;
            }
            let Expression::NumericLiteral(n) = &p.value else {
                return None;
            };
            Some((property_key(&p.key, p.computed)?, n.value))
        })
        .collect()
}

#[derive(Default)]
struct Found {
    payload: Option<SymbolId>,
    cache: Option<SymbolId>,
    setter: Option<SymbolId>,
    wrapper: Option<SymbolId>,
    payload_refs: Vec<ReferenceId>,
    cache_refs: Vec<ReferenceId>,
    keys: [Option<String>; 4],
}

impl Found {
    fn payload(&mut self, symbol: SymbolId, reference: ReferenceId) -> Option<()> {
        if *self.payload.get_or_insert(symbol) != symbol {
            return None;
        }
        self.payload_refs.push(reference);
        Some(())
    }

    fn cache(&mut self, expr: &Expression<'_>, cx: &Ctx<'_>) -> Option<()> {
        Found::same(&mut self.cache, cx.symbol(expr)?)?;
        self.cache_refs.push(reference(expr)?);
        Some(())
    }

    fn same(slot: &mut Option<SymbolId>, symbol: SymbolId) -> Option<()> {
        (*slot.get_or_insert(symbol) == symbol).then_some(())
    }
}

fn clear_branch(cx: &Ctx<'_>, stmt: &Statement<'_>, l: &Locals, found: &mut Found) -> Option<()> {
    let Statement::IfStatement(branch) = stmt else {
        return None;
    };
    if branch.alternate.is_some() {
        return None;
    }
    found.keys[CLEAR] = Some(compared(cx, &branch.test, l.flag)?);
    let (payload, span, value) = assignment(cx, single_expression(&branch.consequent)?)?;
    let Expression::ArrayExpression(array) = value.without_parentheses() else {
        return None;
    };
    if !array.elements.is_empty() {
        return None;
    }
    found.payload(payload, span)
}

fn wrapper(cx: &Ctx<'_>, expr: &Expression<'_>, l: &Locals, found: &mut Found) -> Option<()> {
    let Expression::FunctionExpression(function) = expr.without_parentheses() else {
        return None;
    };
    if function.id.is_some() || function.r#async || function.generator {
        return None;
    }
    let rest = function.params.rest.as_ref()?;
    let BindingPattern::BindingIdentifier(args) = &rest.rest.argument else {
        return None;
    };
    let args = args.symbol_id.get()?;
    let body = function.body.as_ref()?;
    if !function.params.items.is_empty() || !body.directives.is_empty() {
        return None;
    }
    let [first, Statement::ReturnStatement(ret)] = body.statements.as_slice() else {
        return None;
    };
    let (payload, span, value) = assignment(cx, expression_of(first)?)?;
    if !cx.is(value, args) {
        return None;
    }
    found.payload(payload, span)?;
    let Expression::CallExpression(call) = ret.argument.as_ref()?.without_parentheses() else {
        return None;
    };
    let (callee, Key::Str(apply)) = member(&call.callee)? else {
        return None;
    };
    let this_only = matches!(call.arguments.as_slice(), [Argument::ThisExpression(_)]);
    (apply == "apply" && this_only && !call.optional && indexed(cx, callee, l.fns, l.name))
        .then_some(())
}

fn unused_rest(cx: &Ctx<'_>, function: &Function<'_>) -> bool {
    match &function.params.rest {
        None => true,
        Some(_) => rest_symbol(function)
            .is_some_and(|rest| cx.scoping.get_resolved_reference_ids(rest).is_empty()),
    }
}

fn creator<'k, 'a>(
    cx: &Ctx<'_>,
    stmt: &'k Statement<'a>,
    lifted: bool,
) -> Option<(SymbolId, &'k Function<'a>)> {
    match stmt {
        Statement::FunctionDeclaration(function) if !lifted => {
            let symbol = function.id.as_ref()?.symbol_id.get()?;
            function.params.rest.is_none().then_some((symbol, function))
        }
        Statement::VariableDeclaration(declaration) if lifted => {
            let [declarator] = declaration.declarations.as_slice() else {
                return None;
            };
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return None;
            };
            let Some(Expression::FunctionExpression(function)) = &declarator.init else {
                return None;
            };
            let plain = function.id.is_none() && unused_rest(cx, function);
            plain.then_some((id.symbol_id.get()?, function))
        }
        _ => None,
    }
}

fn create_function(
    cx: &Ctx<'_>,
    stmt: &Statement<'_>,
    l: &Locals,
    found: &mut Found,
) -> Option<SymbolId> {
    let (symbol, function) = creator(cx, stmt, l.lifted)?;
    let body = function.body.as_ref()?;
    if function.r#async
        || function.generator
        || !function.params.items.is_empty()
        || !body.directives.is_empty()
    {
        return None;
    }
    let start = if l.lifted {
        lifted_head(&body.statements)
    } else {
        0
    };
    let (declared, used) = leading_vars(cx, &body.statements[start..], l.lifted)?;
    let [(fn_symbol, Some(fn_value)), (length, Some(length_value))] = declared.as_slice() else {
        return None;
    };
    wrapper(cx, fn_value, l, found)?;
    Found::same(&mut found.wrapper, *fn_symbol)?;
    if !indexed(cx, length_value, l.lengths, l.name) {
        return None;
    }
    let [Statement::IfStatement(check), Statement::ReturnStatement(ret)] =
        &body.statements[start + used..]
    else {
        return None;
    };
    if check.alternate.is_some() || !cx.is(&check.test, *length) {
        return None;
    }
    let Expression::CallExpression(set) =
        single_expression(&check.consequent)?.without_parentheses()
    else {
        return None;
    };
    let [Argument::Identifier(a), Argument::Identifier(b)] = set.arguments.as_slice() else {
        return None;
    };
    let resolve =
        |id: &IdentifierReference<'_>| cx.scoping.get_reference(id.reference_id.get()?).symbol_id();
    if resolve(a) != Some(*fn_symbol) || resolve(b) != Some(*length) || set.optional {
        return None;
    }
    Found::same(&mut found.setter, cx.symbol(&set.callee)?)?;
    cx.is(ret.argument.as_ref()?, *fn_symbol).then_some(symbol)
}

fn cached(
    cx: &Ctx<'_>,
    expr: &Expression<'_>,
    l: &Locals,
    create: SymbolId,
    found: &mut Found,
) -> Option<()> {
    let (output, _, value) = assignment(cx, expr)?;
    let Expression::LogicalExpression(logical) = value.without_parentheses() else {
        return None;
    };
    if output != l.output || logical.operator != LogicalOperator::Or {
        return None;
    }
    let (cache, Key::Expr(index)) = member(&logical.left)? else {
        return None;
    };
    found.cache(cache, cx)?;
    if !cx.is(index, l.name) {
        return None;
    }
    let Expression::AssignmentExpression(store) = logical.right.without_parentheses() else {
        return None;
    };
    let SimpleAssignmentTarget::ComputedMemberExpression(slot) =
        store.left.as_simple_assignment_target()?
    else {
        return None;
    };
    found.cache(&slot.object, cx)?;
    let Expression::CallExpression(call) = store.right.without_parentheses() else {
        return None;
    };
    (store.operator == AssignmentOperator::Assign
        && cx.is(&slot.expression, l.name)
        && call.arguments.is_empty()
        && !call.optional
        && cx.is(&call.callee, create))
    .then_some(())
}

fn non_call_branch(
    cx: &Ctx<'_>,
    stmt: &Statement<'_>,
    l: &Locals,
    found: &mut Found,
) -> Option<()> {
    let Statement::IfStatement(branch) = stmt else {
        return None;
    };
    found.keys[NON_CALL] = Some(compared(cx, &branch.test, l.flag)?);
    let [create, store] = body_of(&branch.consequent) else {
        return None;
    };
    let create = create_function(cx, create, l, found)?;
    cached(cx, expression_of(store)?, l, create, found)?;
    let (output, _, value) = assignment(cx, single_expression(branch.alternate.as_ref()?)?)?;
    let Expression::CallExpression(call) = value.without_parentheses() else {
        return None;
    };
    (output == l.output
        && call.arguments.is_empty()
        && !call.optional
        && indexed(cx, &call.callee, l.fns, l.name))
    .then_some(())
}

fn wrapped_output(cx: &Ctx<'_>, expr: &Expression<'_>, l: &Locals) -> Option<String> {
    let Expression::ObjectExpression(object) = expr.without_parentheses() else {
        return None;
    };
    let [ObjectPropertyKind::ObjectProperty(p)] = object.properties.as_slice() else {
        return None;
    };
    if p.kind != PropertyKind::Init || p.method || p.shorthand || !cx.is(&p.value, l.output) {
        return None;
    }
    property_key(&p.key, p.computed)
}

fn tail(cx: &Ctx<'_>, statements: &[Statement<'_>], l: &Locals, found: &mut Found) -> Option<()> {
    let (test, wrapped, plain) = match statements {
        [Statement::IfStatement(branch)] => (
            &branch.test,
            returned(&branch.consequent)?,
            returned(branch.alternate.as_ref()?)?,
        ),
        [Statement::ReturnStatement(ret)] => {
            let Expression::ConditionalExpression(choice) =
                ret.argument.as_ref()?.without_parentheses()
            else {
                return None;
            };
            (&choice.test, &choice.consequent, &choice.alternate)
        }
        _ => return None,
    };
    found.keys[AS_OBJECT] = Some(compared(cx, test, l.returns)?);
    found.keys[PROPERTY] = Some(wrapped_output(cx, wrapped, l)?);
    cx.is(plain, l.output).then_some(())
}

fn entry(
    cx: &Ctx<'_>,
    property: &ObjectPropertyKind<'_>,
    found: &mut Found,
    scope: ScopeId,
) -> Option<Entry> {
    let ObjectPropertyKind::ObjectProperty(p) = property else {
        return None;
    };
    if p.kind != PropertyKind::Init || p.method || p.shorthand {
        return None;
    }
    let key = property_key(&p.key, p.computed)?;
    let Expression::FunctionExpression(function) = &p.value else {
        return None;
    };
    let body = function.body.as_ref()?;
    if function.id.is_some()
        || function.r#async
        || function.generator
        || !function.params.items.is_empty()
        || function.params.rest.is_some()
        || !body.directives.is_empty()
        || super::hazards::hazardous(function, cx.scoping, scope)
    {
        return None;
    }
    let (rest, lifted) = match payload_head(cx, &body.statements, found)? {
        Some((used, lifted)) => (&body.statements[used..], lifted),
        None => (body.statements.as_slice(), false),
    };
    if let Some(Statement::ExpressionStatement(first)) = rest.first() {
        if matches!(first.expression, Expression::StringLiteral(_)) {
            return None;
        }
    }
    Some(Entry { key, lifted })
}

fn payload_head(
    cx: &Ctx<'_>,
    statements: &[Statement<'_>],
    found: &mut Found,
) -> Option<Option<(usize, bool)>> {
    if let Some(((_, defaults, source), used)) = unpacks_into_lets(cx, statements) {
        let Expression::Identifier(id) = source.without_parentheses() else {
            return Some(None);
        };
        if used < 2 || defaults.is_some() {
            return None;
        }
        found.payload(cx.symbol(source)?, id.reference_id.get()?)?;
        return Some(Some((used, true)));
    }
    let Some(Statement::VariableDeclaration(declaration)) = statements.first() else {
        return Some(None);
    };
    let (Some(declarator), VariableDeclarationKind::Var) =
        (declaration.declarations.first(), declaration.kind)
    else {
        return Some(None);
    };
    let (BindingPattern::ArrayPattern(pattern), Some(init)) = (&declarator.id, &declarator.init)
    else {
        return Some(None);
    };
    let Expression::Identifier(id) = init.without_parentheses() else {
        return None;
    };
    found.payload(cx.symbol(init)?, id.reference_id.get()?)?;
    if pattern.elements.iter().any(Option::is_none) || PatternParts::of(&declarator.id).defaults {
        return None;
    }
    Some(Some((1, false)))
}

fn compared(cx: &Ctx<'_>, expr: &Expression<'_>, symbol: SymbolId) -> Option<String> {
    let Expression::BinaryExpression(binary) = expr.without_parentheses() else {
        return None;
    };
    if binary.operator != BinaryOperator::StrictEquality {
        return None;
    }
    if cx.is(&binary.left, symbol) {
        return string(&binary.right);
    }
    if cx.is(&binary.right, symbol) {
        return string(&binary.left);
    }
    None
}

pub(super) type Params<'k, 'a> = ([SymbolId; 4], &'k ObjectExpression<'a>, usize);

fn declared_params<'k, 'a>(function: &'k Function<'a>) -> Option<Params<'k, 'a>> {
    let params = &function.params;
    let [name, flag, returns, lengths] = params.items.as_slice() else {
        return None;
    };
    if params.rest.is_some() {
        return None;
    }
    let (BindingPattern::BindingIdentifier(lengths_id), Some(defaults)) =
        (&lengths.pattern, &lengths.initializer)
    else {
        return None;
    };
    let Expression::ObjectExpression(defaults) = defaults.without_parentheses() else {
        return None;
    };
    let symbols = [
        plain_param(name)?,
        plain_param(flag)?,
        plain_param(returns)?,
        lengths_id.symbol_id.get()?,
    ];
    Some((symbols, defaults, 0))
}

fn undefined_or_none(cx: &Ctx<'_>, init: Option<&Expression<'_>>, lifted: bool) -> bool {
    let Some(init) = init else {
        return true;
    };
    let undefined =
        matches!(init.without_parentheses(), Expression::Identifier(id) if id.name == "undefined");
    lifted && undefined && cx.symbol(init).is_none()
}

type FoundLocals<'k, 'a> = (
    Locals,
    FxHashMap<String, f64>,
    &'k ObjectExpression<'a>,
    usize,
);

fn locals<'k, 'a>(
    cx: &Ctx<'_>,
    function: &'k Function<'a>,
    lifted: bool,
) -> Option<FoundLocals<'k, 'a>> {
    let (params, defaults, start) = match lifted {
        true => lifted_params(cx, function)?,
        false => declared_params(function)?,
    };
    let body = function.body.as_ref()?;
    if !body.directives.is_empty() {
        return None;
    }
    let (declared, used) = leading_vars(cx, &body.statements[start..], lifted)?;
    let [(output, output_init), (fns, Some(table))] = declared.as_slice() else {
        return None;
    };
    if !undefined_or_none(cx, *output_init, lifted) {
        return None;
    }
    let Expression::ObjectExpression(table) = table.without_parentheses() else {
        return None;
    };
    let [name, flag, returns, lengths] = params;
    let l = Locals {
        lifted,
        name,
        flag,
        returns,
        lengths,
        output: *output,
        fns: *fns,
    };
    let symbols = [l.name, l.flag, l.returns, l.lengths, l.output, l.fns];
    if (0..symbols.len()).any(|i| symbols[..i].contains(&symbols[i])) {
        return None;
    }
    Some((l, lengths_of(defaults)?, table, start + used))
}

fn anchored<'k, 'a>(
    cx: &Ctx<'_>,
    stmt: &'k Statement<'a>,
) -> Option<(SymbolId, Anchor, &'k Function<'a>, bool)> {
    match stmt {
        Statement::FunctionDeclaration(function) => Some((
            function.id.as_ref()?.symbol_id.get()?,
            Anchor::Declared,
            function,
            false,
        )),
        Statement::VariableDeclaration(declaration) => {
            let [declarator] = declaration.declarations.as_slice() else {
                return None;
            };
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return None;
            };
            let Some(Expression::FunctionExpression(function)) = &declarator.init else {
                return None;
            };
            let symbol = id.symbol_id.get()?;
            (declaration.kind == VariableDeclarationKind::Let).then_some((
                symbol,
                Anchor::Declared,
                function,
                true,
            ))
        }
        Statement::ExpressionStatement(statement) => {
            let (symbol, reference, value) = assignment(cx, &statement.expression)?;
            let Expression::FunctionExpression(function) = value else {
                return None;
            };
            Some((symbol, Anchor::Assigned(reference), function, true))
        }
        _ => None,
    }
}

pub(super) fn dispatcher(cx: &Ctx<'_>, stmt: &Statement<'_>) -> Option<Machine> {
    let (symbol, anchor, function, lifted) = anchored(cx, stmt)?;
    if function.r#async || function.generator {
        return None;
    }
    let found = locals(cx, function, lifted)?;
    machine(cx, (symbol, anchor, function), found)
}

#[inline(never)]
fn machine<'a>(
    cx: &Ctx<'_>,
    (symbol, anchor, function): (SymbolId, Anchor, &Function<'a>),
    (l, lengths, table, used): FoundLocals<'_, 'a>,
) -> Option<Machine> {
    let scope = function.scope_id.get()?;
    let statements = &function.body.as_ref()?.statements[used..];
    let [clear, non_call, rest @ ..] = statements else {
        return None;
    };
    let mut found = Found::default();
    clear_branch(cx, clear, &l, &mut found)?;
    non_call_branch(cx, non_call, &l, &mut found)?;
    tail(cx, rest, &l, &mut found)?;
    let entries: Vec<Entry> = table
        .properties
        .iter()
        .map(|property| entry(cx, property, &mut found, scope))
        .collect::<Option<_>>()?;
    let [Some(k0), Some(k1), Some(k2), Some(k3)] = found.keys else {
        return None;
    };
    let keys = [k0, k1, k2, k3];
    let distinct = (0..4).all(|i| (0..i).all(|j| keys[i] != keys[j]));
    let unique = (0..entries.len()).all(|i| (0..i).all(|j| entries[i].key != entries[j].key));
    if !distinct || !unique {
        return None;
    }
    Some(Machine {
        dispatcher: symbol,
        payload: found.payload?,
        cache: found.cache?,
        setter: found.setter?,
        wrapper: found.wrapper?,
        fns: l.fns,
        anchor,
        scope,
        lifted: l.lifted,
        keys,
        lengths,
        entries,
        payload_refs: found.payload_refs,
        cache_refs: found.cache_refs,
    })
}
