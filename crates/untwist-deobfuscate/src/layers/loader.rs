use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Argument, ArrowFunctionExpression, AssignmentExpression, AssignmentTarget,
    AssignmentTargetPropertyIdentifier, AssignmentTargetPropertyProperty, BindingIdentifier,
    BindingPattern, BindingProperty, CallExpression, Class, ComputedMemberExpression, Expression,
    ForInStatement, ForOfStatement, ForStatementLeft, Function, IdentifierReference,
    ImportExpression, ObjectProperty, Program, PropertyKey, SimpleAssignmentTarget, Statement,
    StaticMemberExpression, StringLiteral, TemplateElement, ThisExpression, UnaryExpression,
    UpdateExpression, VariableDeclarator, WithStatement,
};
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::{Scoping, Semantic, SemanticBuilder};
use oxc_span::GetSpan;
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, UnaryOperator};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::js_text::js_text;
use untwist_core::host_globals::is_host_global_property;
use untwist_core::parse::{has_error, parse_with, SourceType};
use untwist_core::semantic::{
    is_foreign_global, observing_open, other_inputs_given, program_is_strict,
};
use untwist_eval::fold::{fold_binary, fold_literal_chain, Const};
use untwist_eval::{function_text, run_sink, SinkCallee, SinkOutcome, SinkScript};

use crate::calls::agnostic::names_reached_from;

use super::decode::sloppy_script;
use super::eval::{declared_names, declares_a_module_name, var_names_in, verdict};
use super::function::{joined, pooled};
use super::model::{DecodeCx, Decoded, Layer, LayerForm, Refusal, Refused};
use super::scope::{declared_by, is_direct_eval, reaches_module_scope, Runs, MODULE_NAMES};

const POOL_CAP: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Called,
    Evaluated,
}

impl Shape {
    fn form(self) -> LayerForm {
        match self {
            Shape::Called => LayerForm::LoaderFunction,
            Shape::Evaluated => LayerForm::LoaderEval,
        }
    }

    fn callee(self) -> SinkCallee {
        match self {
            Shape::Called => SinkCallee::Function,
            Shape::Evaluated => SinkCallee::Eval,
        }
    }
}

struct Site<'p, 'a> {
    source: &'a str,
    start: u32,
    prefix: &'p [Statement<'a>],
    call: &'p CallExpression<'a>,
}

struct Parts<'p, 'a> {
    shape: Shape,
    callee: &'p Expression<'a>,
    args: Vec<&'p Expression<'a>>,
    kept: &'p [Argument<'a>],
}

enum Probed {
    Peeled(Layer),
    Refused(Refusal),
    Abandoned,
    Missed,
}

struct Spent {
    steps: u64,
    heap: u64,
    clean: bool,
    bailed: bool,
}

pub fn decode(program: &Program<'_>, cx: &DecodeCx) -> Decoded {
    let site = site(program)?;
    let mut abandoned = None;
    for shape in [Shape::Called, Shape::Evaluated] {
        let Some(parts) = parts(site.call, shape) else {
            continue;
        };
        match probed(&site, &parts, cx) {
            Probed::Peeled(layer) => return Some(Ok(layer)),
            Probed::Refused(reason) => {
                return Some(Err(Refused {
                    form: shape.form(),
                    reason,
                }))
            }
            Probed::Abandoned => abandoned = abandoned.or(Some(shape.form())),
            Probed::Missed => {}
        }
    }
    abandoned.map(|form| {
        Err(Refused {
            form,
            reason: Refusal::Bailed,
        })
    })
}

fn site<'p, 'a>(program: &'p Program<'a>) -> Option<Site<'p, 'a>> {
    if program.source_type.is_module() || !sloppy_script(program) {
        return None;
    }
    let (index, last) = program
        .body
        .iter()
        .enumerate()
        .rev()
        .find(|(_, statement)| !matches!(statement, Statement::EmptyStatement(_)))?;
    let Statement::ExpressionStatement(last) = last else {
        return None;
    };
    let Expression::CallExpression(call) = last.expression.without_parentheses() else {
        return None;
    };
    let prefix = &program.body[..index];
    if call.optional
        || prefix
            .iter()
            .any(|statement| Syntax::of_statement(statement, false).functions)
    {
        return None;
    }
    Some(Site {
        source: program.source_text,
        start: last.span.start,
        prefix,
        call,
    })
}

fn parts<'p, 'a>(call: &'p CallExpression<'a>, shape: Shape) -> Option<Parts<'p, 'a>> {
    let (callee, args, kept) = match shape {
        Shape::Called => {
            let (callee, args) = match call.callee.without_parentheses() {
                Expression::CallExpression(inner) if !inner.optional => {
                    (&inner.callee, &inner.arguments)
                }
                Expression::NewExpression(inner) => (&inner.callee, &inner.arguments),
                _ => return None,
            };
            (callee, plain(args)?, call.arguments.as_slice())
        }
        Shape::Evaluated => {
            let args = plain(&call.arguments)?;
            if args.len() != 1 {
                return None;
            }
            (&call.callee, args, &[][..])
        }
    };
    plain(kept)?;
    let mut callee_syntax = Syntax::default();
    callee_syntax.visit_expression(callee);
    if callee_syntax.functions {
        return None;
    }
    Some(Parts {
        shape,
        callee,
        args,
        kept,
    })
}

fn plain<'p, 'a>(arguments: &'p [Argument<'a>]) -> Option<Vec<&'p Expression<'a>>> {
    arguments.iter().map(Argument::as_expression).collect()
}

fn probed(site: &Site<'_, '_>, parts: &Parts<'_, '_>, cx: &DecodeCx) -> Probed {
    let prefix = &site.source[..site.start as usize];
    let region = region_text(site.source, parts);
    let mut pool: Vec<Vec<String>> = Vec::new();
    let mut spent = Spent {
        steps: 0,
        heap: 0,
        clean: false,
        bailed: false,
    };
    let declared = declared_by(site.prefix);
    loop {
        let left = cx.fuel.saturating_sub(spent.steps);
        if left == 0 {
            return Probed::Refused(Refusal::Fuel);
        }
        let outcome = match oracle(prefix, &region, &pool, (left, cx.heap), &mut spent) {
            Some(outcome) => outcome,
            None => return Probed::Missed,
        };
        match outcome {
            SinkOutcome::Unknown(texts) => {
                if pool.len() >= POOL_CAP || pool.contains(&texts) {
                    return Probed::Refused(Refusal::Cap);
                }
                let Some(function) = pooled(&texts) else {
                    return Probed::Refused(Refusal::Injection);
                };
                if reaches_module_scope(&function, &declared, Runs::InFunction) {
                    return Probed::Refused(Refusal::Scope);
                }
                pool.push(texts);
            }
            SinkOutcome::Reached { callee, texts } if callee == parts.shape.callee() => {
                if !cx.unsafe_transforms && other_inputs_given() {
                    return Probed::Refused(Refusal::NeedsUnsafe);
                }
                if prefix_var_is_a_global(site) {
                    return Probed::Refused(Refusal::Scope);
                }
                if let Some(reason) = scope_refusal(site, parts, &declared, &texts) {
                    return Probed::Refused(reason);
                }
                let prefix = match spent.clean && cx.unsafe_transforms {
                    true => kept_prefix(site, prefix, parts, &texts),
                    false => prefix,
                };
                return match peeled_text((site, parts), prefix, &texts, cx) {
                    Ok(text) => Probed::Peeled(Layer {
                        form: parts.shape.form(),
                        text,
                        steps: spent.steps,
                        heap: spent.heap,
                    }),
                    Err(reason) => Probed::Refused(reason),
                };
            }
            SinkOutcome::Refused if spent.bailed && !pool.is_empty() => return Probed::Abandoned,
            SinkOutcome::Reached { .. } | SinkOutcome::Refused => return Probed::Missed,
        }
    }
}

fn prefix_var_is_a_global(site: &Site<'_, '_>) -> bool {
    var_names_in(site.prefix)
        .iter()
        .map(String::as_str)
        .any(names_a_bound_global)
}

pub(super) fn names_a_bound_global(name: &str) -> bool {
    is_host_global_property(name)
        || is_foreign_global(name)
        || name == "arguments"
        || MODULE_NAMES.contains(&name)
}

fn scope_refusal(
    site: &Site<'_, '_>,
    parts: &Parts<'_, '_>,
    declared: &[String],
    texts: &[String],
) -> Option<Refusal> {
    let reaches = match parts.shape {
        Shape::Called => pooled(texts)
            .is_none_or(|function| reaches_module_scope(&function, declared, Runs::InFunction)),
        Shape::Evaluated => {
            let [text] = texts else {
                return Some(Refusal::Shape);
            };
            let indirect = !is_direct_eval(parts.callee)
                && reaches_module_scope(text, declared, Runs::IndirectEval);
            indirect || hoists_over_prefix(site, parts, text)
        }
    };
    reaches.then_some(Refusal::Scope)
}

fn hoists_over_prefix(site: &Site<'_, '_>, parts: &Parts<'_, '_>, text: &str) -> bool {
    let alloc = Allocator::default();
    let parsed = parse_with(&alloc, text, SourceType::script());
    if has_error(&parsed.diagnostics) {
        return true;
    }
    if program_is_strict(&parsed.program) {
        return false;
    }
    let declared = declared_names(&parsed.program);
    if declared.is_empty() {
        return false;
    }
    let mut named = Syntax {
        names: Some(Vec::new()),
        ..Syntax::default()
    };
    for statement in site.prefix {
        named.visit_statement(statement);
    }
    named.visit_expression(parts.callee);
    for arg in &parts.args {
        named.visit_expression(arg);
    }
    let named = named.names.unwrap_or_default();
    declared.iter().any(|name| named.contains(name))
}

fn region_text(source: &str, parts: &Parts<'_, '_>) -> String {
    let pieces: Vec<&str> = std::iter::once(parts.callee)
        .chain(parts.args.iter().copied())
        .map(|expr| span_text(source, expr.span()))
        .collect();
    format!("[({})]", pieces.join("),("))
}

fn span_text(source: &str, span: oxc_span::Span) -> &str {
    source
        .get(span.start as usize..span.end as usize)
        .unwrap_or("")
}

fn oracle(
    prefix: &str,
    region: &str,
    pool: &[Vec<String>],
    (fuel, heap): (u64, u64),
    spent: &mut Spent,
) -> Option<SinkOutcome> {
    let mut script = format!("{prefix}\n;{region};\nif (0) {{\n");
    let region_start = u32::try_from(prefix.len() + 2).ok()?;
    for texts in pool {
        script.push_str(&pooled(texts)?);
        script.push_str(";\n");
    }
    script.push_str("}\n");
    let alloc = Allocator::default();
    let parsed = parse_with(&alloc, &script, SourceType::script());
    if has_error(&parsed.diagnostics) {
        return None;
    }
    let program = &parsed.program;
    let sink = program
        .body
        .iter()
        .position(|statement| statement.span().start == region_start)?;
    let functions = pool_functions(program.body.last()?)?;
    if functions.len() != pool.len() || !stays_inside(program, region_start) {
        return None;
    }
    let pool = pool
        .iter()
        .map(|texts| function_text(texts))
        .zip(functions)
        .collect();
    let run = run_sink(
        SinkScript {
            program,
            sink,
            region: region_start,
            pool,
        },
        fuel,
        heap,
    );
    spent.steps = spent.steps.saturating_add(run.steps);
    spent.heap = spent.heap.max(run.heap);
    spent.clean = run.prefix_clean;
    spent.bailed = run.bailed;
    Some(run.outcome)
}

fn pool_functions<'p, 'a>(last: &'p Statement<'a>) -> Option<Vec<&'p Function<'a>>> {
    let Statement::IfStatement(pool) = last else {
        return None;
    };
    let Statement::BlockStatement(block) = &pool.consequent else {
        return None;
    };
    block
        .body
        .iter()
        .map(|statement| match statement {
            Statement::ExpressionStatement(only) => match &only.expression {
                Expression::FunctionExpression(function) => Some(&**function),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn stays_inside(program: &Program<'_>, region: u32) -> bool {
    let mut writes = Syntax::default();
    for statement in &program.body {
        if statement.span().start >= region {
            writes.visit_statement(statement);
        }
    }
    if writes.writes_out {
        return false;
    }
    let built = SemanticBuilder::new().with_build_nodes(true).build(program);
    bindings_stay_inside(&built.semantic, region)
}

fn bindings_stay_inside(semantic: &Semantic<'_>, region: u32) -> bool {
    let scoping = semantic.scoping();
    let nodes = semantic.nodes();
    let written_in_region = |id: &oxc_syntax::reference::ReferenceId| {
        let reference = scoping.get_reference(*id);
        reference.is_write() && nodes.get_node(reference.node_id()).span().start >= region
    };
    let unresolved = scoping
        .root_unresolved_references()
        .values()
        .flatten()
        .any(written_in_region);
    if unresolved {
        return false;
    }
    scoping.symbol_ids().all(|symbol| {
        scoping.symbol_span(symbol).start >= region
            || !scoping
                .get_resolved_reference_ids(symbol)
                .iter()
                .any(written_in_region)
    })
}

#[derive(Default)]
pub(super) struct Syntax {
    functions: bool,
    writes_out: bool,
    unwatched: bool,
    names: Option<Vec<String>>,
    pub(super) bindings: Vec<String>,
    depth: usize,
    pub(super) this: bool,
    pub(super) arguments: bool,
    pub(super) direct_eval: bool,
    pub(super) reach: bool,
    pub(super) deleted: Vec<String>,
    keys: Vec<String>,
    loose: Vec<String>,
    quiet: bool,
    looped: bool,
    payload: bool,
    reflective: bool,
}

impl Syntax {
    fn of_statement(statement: &Statement<'_>, named: bool) -> Self {
        let mut syntax = Syntax {
            names: named.then(Vec::new),
            ..Syntax::default()
        };
        syntax.visit_statement(statement);
        syntax
    }

    fn name(&mut self, name: &str) {
        if let Some(names) = self.names.as_mut() {
            names.push(name.to_string());
        }
    }

    pub(super) fn reaches_globals(&self) -> bool {
        if self.reach {
            return true;
        }
        let loose: FxHashSet<&str> = self.loose.iter().map(String::as_str).collect();
        let bound: FxHashSet<&str> = self.bindings.iter().map(String::as_str).collect();
        self.keys
            .iter()
            .any(|key| loose.contains(key.as_str()) || !bound.contains(key.as_str()))
    }

    fn spell_key(&mut self, key: &PropertyKey<'_>) {
        match key {
            PropertyKey::StaticIdentifier(key) => self.spell(&key.name),
            PropertyKey::PrivateIdentifier(_) => {}
            key => self.reach |= !key.as_expression().is_some_and(|key| is_literal(key)),
        }
    }

    fn folded_key(key: &Expression<'_>) -> Option<String> {
        if !is_literal_arithmetic(key) {
            return None;
        }
        let folded = fold_literal_chain(key)?;
        match fold_binary(
            BinaryOperator::Addition,
            &Const::Str(String::new()),
            &folded,
        )? {
            Const::Str(text) => Some(text),
            _ => None,
        }
    }

    fn written_head<'a>(&mut self, left: &ForStatementLeft<'a>) {
        let start = self.bindings.len();
        self.visit_for_statement_left(left);
        let written = self.bindings[start..].to_vec();
        self.loose.extend(written);
    }

    fn quietly(&mut self, quiet: bool, visit: impl FnOnce(&mut Self)) {
        let was = std::mem::replace(&mut self.quiet, quiet);
        visit(self);
        self.quiet = was;
    }

    fn spell(&mut self, text: &str) {
        let whole = REFLECTIVE.contains(&text);
        self.reach |= whole;
        self.reflective |= whole
            || self.payload
                && text
                    .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
                    .any(|word| REFLECTIVE.contains(&word));
    }
}

impl<'a> Visit<'a> for Syntax {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.functions = true;
        self.depth += 1;
        walk::walk_function(self, it, flags);
        self.depth -= 1;
    }

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        self.this |= self.depth == 0;
        self.reach = true;
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.direct_eval |= !it.optional && is_direct_eval(&it.callee);
        walk::walk_call_expression(self, it);
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        self.reach = true;
        walk::walk_import_expression(self, it);
    }

    fn visit_binding_property(&mut self, it: &BindingProperty<'a>) {
        self.spell_key(&it.key);
        walk::walk_binding_property(self, it);
    }

    fn visit_object_property(&mut self, it: &ObjectProperty<'a>) {
        self.spell_key(&it.key);
        walk::walk_object_property(self, it);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        it: &AssignmentTargetPropertyProperty<'a>,
    ) {
        self.spell_key(&it.name);
        walk::walk_assignment_target_property_property(self, it);
    }

    fn visit_string_literal(&mut self, it: &StringLiteral<'a>) {
        self.spell(&js_text(it.value));
    }

    fn visit_template_element(&mut self, it: &TemplateElement<'a>) {
        self.spell(it.value.raw.as_str());
        if let Some(cooked) = &it.value.cooked {
            self.spell(&js_text(*cooked));
        }
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        self.spell(&it.property.name);
        walk::walk_static_member_expression(self, it);
    }

    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        let named = matches!(
            it.expression.without_parentheses(),
            Expression::Identifier(_)
                | Expression::NumericLiteral(_)
                | Expression::StringLiteral(_)
        );
        if !named {
            let key = Self::folded_key(&it.expression);
            self.spell(key.as_deref().unwrap_or("constructor"));
        }
        if let Expression::Identifier(key) = it.expression.without_parentheses() {
            self.keys.push(key.name.to_string());
        }
        walk::walk_computed_member_expression(self, it);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.functions = true;
        walk::walk_arrow_function_expression(self, it);
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.functions = true;
        self.writes_out = true;
        walk::walk_class(self, it);
    }

    fn visit_assignment_target(&mut self, it: &AssignmentTarget<'a>) {
        self.writes_out |= it.as_member_expression().is_some();
        walk::walk_assignment_target(self, it);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = it {
            if !self.quiet {
                self.loose.push(id.name.to_string());
            }
        }
        self.writes_out |= it.as_member_expression().is_some();
        walk::walk_simple_assignment_target(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        let deletes = it.operator == UnaryOperator::Delete;
        if deletes {
            self.deleted.extend(deleted_name(&it.argument));
        }
        self.writes_out |= deletes;
        self.unwatched |= deletes;
        walk::walk_unary_expression(self, it);
    }

    fn visit_update_expression(&mut self, it: &UpdateExpression<'a>) {
        self.quietly(true, |syntax| walk::walk_update_expression(syntax, it));
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        let quiet = it.operator == AssignmentOperator::Assign
            && it.left.is_simple_assignment_target()
            && is_literal(&it.right);
        self.quietly(quiet, |syntax| syntax.visit_assignment_target(&it.left));
        self.quietly(false, |syntax| syntax.visit_expression(&it.right));
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        let quiet = matches!(it.id, BindingPattern::BindingIdentifier(_))
            && it.init.as_ref().is_none_or(is_literal);
        self.quietly(quiet, |syntax| syntax.visit_binding_pattern(&it.id));
        if let Some(init) = &it.init {
            self.quietly(false, |syntax| syntax.visit_expression(init));
        }
    }

    fn visit_with_statement(&mut self, it: &WithStatement<'a>) {
        self.writes_out = true;
        self.unwatched = true;
        self.reach = true;
        walk::walk_with_statement(self, it);
    }

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        self.looped = true;
        self.written_head(&it.left);
        self.visit_expression(&it.right);
        self.visit_statement(&it.body);
    }

    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'a>) {
        self.looped = true;
        self.written_head(&it.left);
        self.visit_expression(&it.right);
        self.visit_statement(&it.body);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        it: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        if !self.quiet {
            self.loose.push(it.binding.name.to_string());
        }
        walk::walk_assignment_target_property_identifier(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.arguments |= self.depth == 0 && it.name == "arguments";
        self.reach |= REFLECTIVE.contains(&it.name.as_str());
        self.name(&it.name);
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if !self.quiet {
            self.loose.push(it.name.to_string());
        }
        self.bindings.push(it.name.to_string());
        self.name(&it.name);
    }
}

fn is_literal(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::NumericLiteral(_) | Expression::StringLiteral(_)
    )
}

fn is_literal_arithmetic(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::NumericLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => true,
        Expression::UnaryExpression(unary) => {
            unary.operator != UnaryOperator::Delete && is_literal_arithmetic(&unary.argument)
        }
        Expression::BinaryExpression(binary) => {
            is_literal_arithmetic(&binary.left) && is_literal_arithmetic(&binary.right)
        }
        _ => false,
    }
}

fn deleted_name(argument: &Expression<'_>) -> Option<String> {
    let argument = argument.without_parentheses();
    if let Expression::Identifier(id) = argument {
        return Some(id.name.to_string());
    }
    let member = match argument {
        Expression::ChainExpression(chain) => chain.expression.as_member_expression(),
        other => other.as_member_expression(),
    };
    let object = member?.object().without_parentheses();
    match object {
        Expression::ThisExpression(_) => Some(String::new()),
        Expression::Identifier(id) if REFLECTIVE.contains(&id.name.as_str()) => Some(String::new()),
        _ => None,
    }
}

fn peeled_text(
    (site, parts): (&Site<'_, '_>, &Parts<'_, '_>),
    prefix: &str,
    texts: &[String],
    cx: &DecodeCx,
) -> Result<String, Refusal> {
    let opened = prefix.trim().is_empty();
    let body = match parts.shape {
        Shape::Called => {
            let kept = kept_text(site.source, parts.kept);
            joined(texts, kept, parts.kept.len()).ok_or(Refusal::Injection)?
        }
        Shape::Evaluated => {
            let [text] = texts else {
                return Err(Refusal::Shape);
            };
            evaluated(text, cx)?
        }
    };
    Ok(match opened {
        true => body,
        false => format!("{prefix}\n;{body}"),
    })
}

fn kept_prefix<'s>(
    site: &Site<'_, '_>,
    prefix: &'s str,
    parts: &Parts<'_, '_>,
    texts: &[String],
) -> &'s str {
    let mut written = Syntax {
        names: Some(Vec::new()),
        ..Syntax::default()
    };
    for statement in site.prefix {
        written.visit_statement(statement);
    }
    if other_inputs_given() || written.unwatched || written.looped {
        return prefix;
    }
    let mut read = Syntax {
        names: Some(Vec::new()),
        ..Syntax::default()
    };
    for kept in parts.kept {
        read.visit_argument(kept);
    }
    if read.reach {
        return prefix;
    }
    let written = written.names.unwrap_or_default();
    let mut read = read.names.unwrap_or_default();
    let decoded = match parts.shape {
        Shape::Called => texts
            .split_last()
            .map(|(body, params)| format!("(function ({}) {{\n{body}\n}})", params.join(","))),
        Shape::Evaluated => texts.first().cloned(),
    };
    let Some(names) = decoded
        .as_deref()
        .and_then(|text| outside_names(text, &written))
    else {
        return prefix;
    };
    read.extend(names);
    let touches = read
        .iter()
        .any(|name| written.contains(name) || REFLECTIVE.contains(&name.as_str()));
    match touches {
        true => prefix,
        false => "",
    }
}

const REFLECTIVE: [&str; 17] = [
    "eval",
    "constructor",
    "Function",
    "Reflect",
    "process",
    "getOwnPropertyDescriptor",
    "getOwnPropertyDescriptors",
    "prepareStackTrace",
    "globalThis",
    "window",
    "self",
    "global",
    "frames",
    "top",
    "parent",
    "setTimeout",
    "setInterval",
];

fn outside_names(text: &str, written: &[String]) -> Option<Vec<String>> {
    let alloc = Allocator::default();
    let parsed = parse_with(&alloc, text, SourceType::script());
    if has_error(&parsed.diagnostics) {
        return None;
    }
    let mut with = Syntax {
        payload: true,
        ..Syntax::default()
    };
    with.visit_program(&parsed.program);
    if with.unwatched || with.reflective {
        return None;
    }
    let built = SemanticBuilder::new().build(&parsed.program);
    let scoping = built.semantic.scoping();
    if written_names_reached(&parsed.program, scoping, written) {
        return None;
    }
    let root = scoping.root_scope_id();
    let mut names: Vec<String> = scoping
        .root_unresolved_references()
        .keys()
        .map(|name| name.to_string())
        .collect();
    names.extend(
        scoping
            .get_bindings(root)
            .iter()
            .map(|(name, _)| name.to_string()),
    );
    Some(names)
}

fn written_names_reached(program: &Program<'_>, scoping: &Scoping, written: &[String]) -> bool {
    let names: Vec<&str> = written.iter().map(String::as_str).collect();
    let found = observing_open(|| names_reached_from(program, scoping, &names));
    found.reached || found.observed
}

fn kept_text<'s>(source: &'s str, kept: &[Argument<'_>]) -> &'s str {
    match (kept.first(), kept.last()) {
        (Some(first), Some(last)) => source
            .get(first.span().start as usize..last.span().end as usize)
            .unwrap_or(""),
        _ => "",
    }
}

fn evaluated(text: &str, cx: &DecodeCx) -> Result<String, Refusal> {
    let alloc = Allocator::default();
    let parsed = parse_with(&alloc, text, SourceType::script());
    if has_error(&parsed.diagnostics) {
        return Err(Refusal::Unparsable);
    }
    let program = &parsed.program;
    if program_is_strict(program) {
        return Ok(format!("(() => {{\n{text}\n}})();"));
    }
    if declares_a_module_name(program) {
        return Err(Refusal::Scope);
    }
    match verdict(program, cx.unsafe_transforms, other_inputs_given())? {
        true => Ok(format!("{{\n{text}\n}}")),
        false => Ok(text.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::decode;
    use crate::layers::model::{DecodeCx, LayerForm, Refusal};
    use oxc_allocator::Allocator;
    use untwist_core::parse::parse_program;

    const CX: DecodeCx = DecodeCx {
        unsafe_transforms: false,
        fuel: 2_000_000,
        heap: 1 << 24,
    };

    fn peeled(source: &str) -> Option<Result<(LayerForm, String), Refusal>> {
        peeled_with(source, &CX)
    }

    fn peeled_with(source: &str, cx: &DecodeCx) -> Option<Result<(LayerForm, String), Refusal>> {
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, source);
        decode(&parsed.program, cx).map(|decoded| {
            decoded
                .map(|layer| (layer.form, layer.text))
                .map_err(|refused| refused.reason)
        })
    }

    #[test]
    fn a_function_text_built_by_an_inner_function_is_peeled() {
        let source = "var F = [].constructor.constructor;\nF(F('return \"f(\" + 1 + \")\"')())();";
        let text = "var F = [].constructor.constructor;\n\n;(function anonymous(\n) {\nf(1)\n})();";
        assert_eq!(
            peeled(source),
            Some(Ok((LayerForm::LoaderFunction, text.to_string())))
        );
    }

    #[test]
    fn an_eval_text_from_a_callback_is_peeled_in_place() {
        let source = "var k = 1;\neval([103, 41, 42].map(function (c) { return String.fromCharCode(c - k); }).join(''));";
        let text = "var k = 1;\n\n;f()";
        assert_eq!(
            peeled(source),
            Some(Ok((LayerForm::LoaderEval, text.to_string())))
        );
    }

    #[test]
    fn a_strict_eval_text_keeps_its_own_scope() {
        let source =
            "(0, [].constructor.constructor('return eval')())('\"use strict\"; var a = 1;');";
        let text = "(() => {\n\"use strict\"; var a = 1;\n})();";
        assert_eq!(
            peeled(source),
            Some(Ok((LayerForm::LoaderEval, text.to_string())))
        );
    }

    #[test]
    fn a_region_that_writes_outside_itself_is_not_peeled() {
        let rows = [
            "var o = {};\neval((o.x = 1, 'f()'));",
            "var n = 0;\neval((n = 1, 'f()'));",
            "eval((m = 1, 'f()'));",
            "var a = ['f()'];\neval(a.reverse()[0]);",
            "var o = { a: 'f()' };\neval((delete o.b, o.a));",
        ];
        for source in rows {
            assert_eq!(peeled(source), None, "{source}");
        }
    }

    #[test]
    fn a_prefix_with_a_function_is_not_tried() {
        let rows = [
            "function g() { return 'f()'; }\neval(g());",
            "var g = () => 'f()';\neval(g());",
            "eval((function () { return 'f()'; }));",
        ];
        for source in rows {
            assert_eq!(peeled(source), None, "{source}");
        }
    }

    const UNSAFE: DecodeCx = DecodeCx {
        unsafe_transforms: true,
        ..CX
    };

    #[test]
    fn the_setup_goes_when_the_text_reads_none_of_its_names() {
        let rows = [
            ("o = \"say(\\\"o\\\")\";\neval(o + \"\");", "say(\"o\")"),
            (
                "o = \"for (var x of [1]) say(x)\";\neval(o + \"\");",
                "for (var x of [1]) say(x)",
            ),
            (
                "o = \"for (var k in { a: 1 }) say(k)\";\neval(o + \"\");",
                "for (var k in { a: 1 }) say(k)",
            ),
            (
                "o = \"say([3][1 - 1])\";\neval(o + \"\");",
                "say([3][1 - 1])",
            ),
            (
                "o = \"say((function () { return typeof this; })())\";\neval(o + \"\");",
                "say((function () { return typeof this; })())",
            ),
        ];
        for (source, text) in rows {
            assert_eq!(
                peeled_with(source, &UNSAFE),
                Some(Ok((LayerForm::LoaderEval, text.to_string()))),
                "{source}"
            );
        }
    }

    #[test]
    fn the_setup_stays_when_the_text_may_read_its_names() {
        let rows = [
            "o = \"say(o)\";\neval(o + \"\");",
            "o = \"say((function () { return this.o; })())\";\neval(o + \"\");",
            "o = \"say((function () { return this['o']; })())\";\neval(o + \"\");",
            "o = \"say(globalThis.x)\";\neval(o + \"\");",
            "o = \"say(require('vm').runInThisContext('o'))\";\neval(o + \"\");",
            "o = \"say(document.defaultView['o'])\";\neval(o + \"\");",
            "o = \"say([]['constr' + 'uctor'])\";\neval(o + \"\");",
            "o = \"say([3][k + 1])\";\neval(o + \"\");",
            "o = \"say([3][Math.PI + 1])\";\neval(o + \"\");",
            "o = \"say([3][('' + 1).length])\";\neval(o + \"\");",
            "o = \"say('x', 'a top b')\";\neval(o + \"\");",
        ];
        for source in rows {
            let peeled = peeled_with(source, &UNSAFE);
            let dropped = matches!(&peeled, Some(Ok((_, text))) if !text.starts_with("o = "));
            assert!(!dropped, "{source}: {peeled:?}");
        }
    }

    #[test]
    fn a_var_text_with_a_constant_computed_key_is_peeled() {
        let source =
            "(0, [].constructor.constructor('return eval')())('var t = [3][1 - 1]; f(t);');";
        assert_eq!(
            peeled(source),
            Some(Ok((
                LayerForm::LoaderEval,
                "var t = [3][1 - 1]; f(t);".to_string()
            )))
        );
    }

    #[test]
    fn a_function_text_run_before_an_unmodelled_form_is_noted() {
        let source = "[].constructor.constructor('return eval')()([] + [].constructor.constructor('return Date')()());";
        assert_eq!(peeled(source), Some(Err(Refusal::Bailed)));
    }

    #[test]
    fn a_function_text_that_names_itself_is_refused() {
        let source = "var F = [].constructor.constructor;\nF(F('return anonymous')())();";
        assert_eq!(peeled(source), Some(Err(Refusal::Injection)));
    }

    #[test]
    fn a_callee_that_runs_no_code_is_no_layer() {
        let rows = [
            "console.log('x');",
            "var s = 'x';\nString(s);",
            "[].concat('a')('b');",
        ];
        for source in rows {
            assert_eq!(peeled(source), None, "{source}");
        }
    }

    #[test]
    fn a_text_that_declares_a_module_name_lexically_is_refused() {
        let cx = DecodeCx {
            unsafe_transforms: true,
            ..CX
        };
        let rows = [
            "var p = [\"let require = 1; console.log(\", \"require)\"];\neval(p.join(\"\"));",
            "var p = [\"const module = { exports: {} }; console.log(\", \"module)\"];\neval(p.join(\"\"));",
            "var p = [\"class exports {} console.log(typeof \", \"exports)\"];\neval(p.join(\"\"));",
            "var E = [].constructor.constructor(\"return eval\")();\nE(\"const __filename = 5; console.log(__filename)\");",
            "var p = [\"let __dirname = 2; console.log(\", \"__dirname)\"];\neval(p.join(\"\"));",
        ];
        for source in rows {
            assert_eq!(
                peeled_with(source, &cx),
                Some(Err(Refusal::Scope)),
                "{source}"
            );
        }
    }
}
