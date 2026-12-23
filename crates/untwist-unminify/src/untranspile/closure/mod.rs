use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::pass::{Cx, ExpressionKind, ExpressionVariants, Interest, Pass, PassCtor};
use untwist_core::semantic::builtins::{
    declares_a_builtin, patched_by_another_input, scan_outside, Builtins, Reliance,
};
use untwist_core::semantic::{
    first_input_naming, first_input_writing, has_module_syntax, is_shared_global, scope_hazard,
    top_level_is_local,
};

mod advanced;
mod agen_roles;
mod agen_shapes;
mod async_wrap;
mod chain;
mod class_build;
mod class_facts;
mod class_inlined;
mod class_props;
mod class_roles;
mod class_shape;
mod class_strict;
mod class_super;
mod class_unlink;
mod classes;
mod destructure;
mod escapes;
mod first_value;
mod for_await;
mod for_await_shape;
mod gen_canon;
mod gen_graph;
mod gen_layout;
mod gen_normal;
mod gen_pieces;
mod gen_probe;
mod gen_register;
mod gen_roles;
mod gen_shapes;
mod gen_spine;
mod gen_trace;
mod generators;
mod global;
mod global_reads;
mod inline_make;
mod iterate;
mod leading;
mod loop_body;
mod loop_facts;
mod loop_objects;
mod loop_shape;
mod loops;
mod mentions;
mod namespace;
mod object_pattern;
mod object_rest;
mod object_spread;
mod orphans;
mod param_pattern;
mod polyfill;
pub mod prints;
mod prototypes;
mod quiet;
mod rest;
mod rest_loop;
mod runtime;
mod sweep;
mod symbol_members;
mod template;
mod template_tag;
pub(crate) mod walk;

use crate::notes::{UNTRANSPILE_CLOSURE_KEPT, UNTRANSPILE_CLOSURE_SHARED};
use polyfill::{Call, Factory};
use runtime::Runtime;

pub const PASS: &str = "untranspile-closure";

const RELIED_ON: Reliance = Reliance {
    roots: &[
        "Object", "Array", "String", "Symbol", "Reflect", "Map", "Set", "WeakMap", "WeakSet",
        "Promise", "Math", "Number", "Iterator", "Function", "Proxy",
    ],
    members: &[],
};

const MEMBER_RELIED_ON: Reliance = Reliance {
    roots: &["Object", "Symbol"],
    members: &[],
};

const LOOP_RELIED_ON: Reliance = Reliance {
    roots: &["Object"],
    members: &[],
};

#[derive(Default)]
pub struct ClosureRuntime {
    done: bool,
    pending: Option<iterate::Pending>,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(ClosureRuntime::default())
}

pub fn closure_ctors<'a>() -> Vec<PassCtor<'a>> {
    vec![boxed]
}

fn calls_own_function(init: &Expression<'_>, scoping: &Scoping) -> bool {
    let Expression::CallExpression(call) = init.without_parentheses() else {
        return false;
    };
    let this_only = matches!(call.arguments.as_slice(), [Argument::ThisExpression(_)]);
    let Expression::Identifier(callee) = call.callee.without_parentheses() else {
        return false;
    };
    let top_function = callee
        .reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
        .is_some_and(|symbol| {
            scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
                && scoping.symbol_flags(symbol).is_function()
        });
    this_only && top_function
}

fn may_hold_renamed(program: &Program<'_>, scoping: &Scoping) -> bool {
    program.body.iter().any(|statement| match statement {
        Statement::VariableDeclaration(declaration) => declaration
            .declarations
            .iter()
            .filter_map(|declarator| declarator.init.as_ref())
            .any(|init| calls_own_function(init, scoping)),
        _ => false,
    })
}

fn may_hold_namespace(program: &Program<'_>) -> bool {
    program.body.iter().any(|statement| match statement {
        Statement::VariableDeclaration(declaration) => {
            declaration.declarations.iter().any(|declarator| {
                matches!(&declarator.id, BindingPattern::BindingIdentifier(id)
                    if id.name.as_str() == "$jscomp")
            })
        }
        _ => false,
    })
}

fn identify(program: &Program<'_>, scoping: &Scoping) -> Option<Runtime> {
    if may_hold_namespace(program) {
        return namespace::identify(program, scoping);
    }
    if may_hold_renamed(program, scoping) {
        return advanced::identify(program, scoping);
    }
    None
}

fn input_naming(program: &Program<'_>, runtime: &Runtime, scoping: &Scoping) -> Option<usize> {
    if top_level_is_local(program) {
        return None;
    }
    let symbols = runtime_symbols(runtime);
    first_input_naming(symbols.iter().map(|symbol| scoping.symbol_name(*symbol)))
}

fn shared_note(input: Option<usize>) -> String {
    match input {
        Some(input) => {
            format!("{UNTRANSPILE_CLOSURE_SHARED}; the first such input is input {input}")
        }
        None => UNTRANSPILE_CLOSURE_SHARED.to_string(),
    }
}

fn runtime_symbols(runtime: &Runtime) -> FxHashSet<SymbolId> {
    runtime
        .definitions
        .iter()
        .filter(|definition| definition.recognised)
        .filter_map(|definition| match definition.key {
            runtime::Key::Symbol(symbol) => Some(symbol),
            runtime::Key::Path(_) => None,
        })
        .chain(runtime.namespace)
        .collect()
}

fn inert(
    statement: &Statement<'_>,
    at: usize,
    runtime: &Runtime,
    calls: &[Call],
    scoping: &Scoping,
) -> bool {
    if matches!(
        statement,
        Statement::FunctionDeclaration(_) | Statement::EmptyStatement(_)
    ) {
        return true;
    }
    if let Some(call) = calls.iter().find(|call| call.at == at) {
        return call.inert();
    }
    if template::template_temps(statement, at, runtime, scoping)
        || renames_itself(statement, at, runtime, scoping)
    {
        return true;
    }
    match statement {
        Statement::VariableDeclaration(declaration) => {
            declaration.kind == VariableDeclarationKind::Var
                && declaration
                    .declarations
                    .iter()
                    .all(|declarator| inert_declarator(declarator, at, runtime))
        }
        _ => {
            runtime.is_definition_at(at)
                && runtime
                    .definitions
                    .iter()
                    .filter(|definition| definition.at == at)
                    .all(|definition| definition.recognised)
        }
    }
}

fn inert_declarator(declarator: &VariableDeclarator<'_>, at: usize, runtime: &Runtime) -> bool {
    let BindingPattern::BindingIdentifier(id) = &declarator.id else {
        return false;
    };
    let Some(init) = &declarator.init else {
        return true;
    };
    let recognised = || {
        id.symbol_id.get().is_some_and(|symbol| {
            runtime.definitions.iter().any(|definition| {
                definition.at == at
                    && definition.recognised
                    && definition.key == runtime::Key::Symbol(symbol)
            })
        })
    };
    namespace::is_function(init)
        || orphans::is_literal(init)
        || is_namespace_init(declarator, runtime)
        || recognised()
}

fn renames_itself(
    statement: &Statement<'_>,
    at: usize,
    runtime: &Runtime,
    scoping: &Scoping,
) -> bool {
    let (Some(root), Statement::ExpressionStatement(statement)) = (runtime.namespace, statement)
    else {
        return false;
    };
    let Expression::AssignmentExpression(assign) = statement.expression.without_parentheses()
    else {
        return false;
    };
    let AssignmentTarget::ComputedMemberExpression(member) = &assign.left else {
        return false;
    };
    let Expression::StringLiteral(key) = member.expression.without_parentheses() else {
        return false;
    };
    let Some(object) = chain::path_of(&member.object, root, scoping) else {
        return false;
    };
    let Some(name) = key.value.as_str() else {
        return false;
    };
    let path = format!("{object}.{name}");
    assign.operator == AssignmentOperator::Assign
        && !member.optional
        && chain::path_of(&assign.right, root, scoping).as_ref() == Some(&path)
        && runtime.definitions.iter().any(|definition| {
            definition.at < at
                && definition.recognised
                && definition.key == runtime::Key::Path(path.clone())
        })
}

fn is_namespace_init(declarator: &VariableDeclarator<'_>, runtime: &Runtime) -> bool {
    matches!(&declarator.id, BindingPattern::BindingIdentifier(id)
        if id.symbol_id.get().is_some() && id.symbol_id.get() == runtime.namespace)
}

fn namespace_shared(runtime: &Runtime, scoping: &Scoping) -> bool {
    runtime
        .namespace
        .is_some_and(|root| is_shared_global(scoping.symbol_name(root)))
}

fn has_with(scoping: &Scoping) -> bool {
    scoping
        .scope_descendants_from_root()
        .any(|scope| scoping.scope_flags(scope).contains(ScopeFlags::With))
}

fn opaque_at(program: &Program<'_>, runtime: &Runtime, calls: &[Call], scoping: &Scoping) -> usize {
    if declares_a_builtin(program, scoping, &RELIED_ON) || patched_by_another_input(&RELIED_ON) {
        return 0;
    }
    let prototypes = prototypes::Prototypes::new(scoping);
    program
        .body
        .iter()
        .enumerate()
        .find(|(at, statement)| {
            !inert(statement, *at, runtime, calls, scoping)
                && (runtime.namespace.is_some() || !prototypes.known_statement(statement))
        })
        .map_or(program.body.len(), |(at, _)| at)
}

const SYMBOL_RELIED_ON: Reliance = Reliance {
    roots: &["Symbol", "String", "Error"],
    members: &[],
};

fn inline_makes<'a>(program: &mut Program<'a>, cx: &Cx<'a, '_>) -> usize {
    if !cx.opts.unsafe_transforms
        || !inline_make::may_hold(program.source_text)
        || has_with(cx.scoping())
    {
        return 0;
    }
    let verdict = scan_outside(
        program,
        cx.scoping(),
        has_module_syntax(program),
        &SYMBOL_RELIED_ON,
        &FxHashSet::default(),
    );
    if !verdict.allows_unsafe() {
        return 0;
    }
    inline_make::convert(program, cx)
}

fn class_roles(runtime: &mut Runtime, program: &Program<'_>, scoping: &Scoping) -> String {
    match class_roles::identify(program, runtime, scoping) {
        Some(found) => {
            for definition in found.definitions {
                match runtime.find(&definition.key) {
                    Some(at) => runtime.definitions[at] = definition,
                    None => runtime.definitions.push(definition),
                }
            }
            found.super_name
        }
        None => classes::SUPER_NAME.to_string(),
    }
}

fn replaced_through_global(program: &Program<'_>, runtime: &Runtime, scoping: &Scoping) -> bool {
    let names = runtime_symbols(runtime);
    let recognised = runtime.trusted_spans().into_iter().collect();
    !top_level_is_local(program) && global_reads::names(program, &names, &recognised, scoping)
}

fn removable(runtime: &Runtime, calls: &[Call]) -> FxHashSet<Span> {
    let Some((_, polyfill_ready)) = runtime.role(runtime::Role::Polyfill) else {
        return FxHashSet::default();
    };
    let mut spans = FxHashSet::default();
    for call in calls {
        let ready = match call.factory {
            Factory::GuardFirst => Some(polyfill_ready),
            Factory::Known(deps) => deps.map(|deps| deps.max(polyfill_ready)),
            Factory::Opaque => None,
        };
        if !call.span.is_unspanned() && call.native() && ready.is_some_and(|ready| ready <= call.at)
        {
            spans.insert(call.span);
        }
    }
    let native_kept = calls
        .iter()
        .any(|call| call.native() && !spans.contains(&call.span));
    if native_kept {
        spans.retain(|span| {
            calls
                .iter()
                .any(|call| call.span == *span && call.factory == Factory::GuardFirst)
        });
    }
    spans
}

fn builtins_verdict(
    program: &Program<'_>,
    scoping: &Scoping,
    skipped: &FxHashSet<Span>,
    reliance: &Reliance,
) -> Builtins {
    if patched_by_another_input(reliance) {
        return Builtins::Written;
    }
    scan_outside(
        program,
        scoping,
        has_module_syntax(program),
        reliance,
        skipped,
    )
}

fn runtime_spans(
    program: &Program<'_>,
    runtime: &Runtime,
    removed: &FxHashSet<Span>,
    cx: &Cx<'_, '_>,
) -> FxHashSet<Span> {
    let mut skipped: FxHashSet<Span> = runtime.trusted_spans().into_iter().collect();
    skipped.extend(removed.iter().copied());
    if !cx.opts.unsafe_transforms {
        skipped.extend(quiet::spans(program, runtime, removed, cx.scoping()));
    }
    skipped.retain(|span| !span.is_unspanned());
    skipped
}

struct Removal {
    spans: FxHashSet<Span>,
    skipped: FxHashSet<Span>,
    verdict: Builtins,
}

impl Removal {
    fn of(
        program: &Program<'_>,
        runtime: &Runtime,
        spans: FxHashSet<Span>,
        cx: &Cx<'_, '_>,
    ) -> Self {
        let skipped = runtime_spans(program, runtime, &spans, cx);
        let verdict = builtins_verdict(program, cx.scoping(), &skipped, &RELIED_ON);
        Self {
            spans,
            skipped,
            verdict,
        }
    }

    fn decide(
        program: &Program<'_>,
        runtime: &Runtime,
        calls: &[Call],
        (planned, replaced): (&FxHashSet<Span>, bool),
        cx: &Cx<'_, '_>,
    ) -> Self {
        let whole = Self::of(program, runtime, planned.clone(), cx);
        if !replaced && whole.verdict.allows_safe(cx.opts.unsafe_transforms) {
            return whole;
        }
        let early: FxHashSet<Span> = calls
            .iter()
            .filter(|call| call.at < runtime.opaque_at && planned.contains(&call.span))
            .map(|call| call.span)
            .collect();
        match early.len() == planned.len() {
            true => whole,
            false => Self::of(program, runtime, early, cx),
        }
    }
}

fn global_holds<'a>(
    program: &Program<'a>,
    runtime: &Runtime,
    calls: &[Call],
    (planned, replaced): (&FxHashSet<Span>, bool),
    cx: &Cx<'a, '_>,
) -> bool {
    if cx.opts.unsafe_transforms {
        return true;
    }
    if replaced || !global::still_named(program, runtime, cx.scoping()) {
        return false;
    }
    let Some(trial) = global::rewritten_copy(program, runtime, cx) else {
        return false;
    };
    Removal::decide(&trial, runtime, calls, (planned, replaced), cx)
        .verdict
        .allows_safe(false)
}

fn sweeps_locals(program: &Program<'_>, runtime: &Runtime, scoping: &Scoping) -> bool {
    top_level_is_local(program)
        && scope_hazard(scoping).is_none()
        && runtime
            .definitions
            .iter()
            .filter(|definition| runtime.trusted(definition))
            .filter(|definition| {
                definition.eager || matches!(definition.key, runtime::Key::Path(_))
            })
            .all(|definition| definition.at < runtime.opaque_at)
}

fn known_end(program: &Program<'_>, opaque_at: usize, removed: &FxHashSet<Span>) -> usize {
    program
        .body
        .iter()
        .take(opaque_at)
        .filter(|statement| !removed.contains(&oxc_span::GetSpan::span(*statement)))
        .count()
}

fn remove_calls<'a>(program: &mut Program<'a>, spans: &FxHashSet<Span>, cx: &Cx<'a, '_>) -> usize {
    let old = std::mem::replace(&mut program.body, AVec::new_in(cx));
    let before = old.len();
    for statement in old {
        if !spans.contains(&oxc_span::GetSpan::span(&statement)) {
            program.body.push(statement);
        }
    }
    before - program.body.len()
}

impl ClosureRuntime {
    fn run<'a>(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        let changes = self.with_runtime(program, cx) + inline_makes(program, cx);
        if changes > 0 {
            cx.changed_by(changes);
        }
    }

    fn with_runtime<'a>(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) -> usize {
        let Some(mut runtime) = identify(program, cx.scoping()) else {
            return 0;
        };
        let named = input_naming(program, &runtime, cx.scoping());
        if named.is_some() {
            cx.note(shared_note(named), None);
            return 0;
        }
        let shared = patched_by_another_input(&RELIED_ON);
        if shared {
            let patching = first_input_writing(RELIED_ON.roots.iter().copied());
            cx.note(shared_note(patching), None);
        }
        let replaced =
            !cx.opts.unsafe_transforms && replaced_through_global(program, &runtime, cx.scoping());
        let calls = polyfill::calls(program, &runtime, cx.scoping());
        runtime.opaque_at = opaque_at(program, &runtime, &calls, cx.scoping());
        runtime.known_end = runtime.opaque_at;
        runtime.user = program
            .body
            .iter()
            .enumerate()
            .filter(|(at, statement)| global::user_statement(statement, *at, &runtime))
            .map(|(_, statement)| oxc_span::GetSpan::span(statement))
            .filter(|span| !span.is_unspanned())
            .collect();
        let planned = removable(&runtime, &calls);
        let mut changes = match global_holds(program, &runtime, &calls, (&planned, replaced), cx) {
            true => global::rewrite(program, &runtime, cx),
            false => 0,
        };
        let Removal {
            spans,
            skipped,
            verdict,
        } = Removal::decide(program, &runtime, &calls, (&planned, replaced), cx);
        let unsafe_transforms = cx.opts.unsafe_transforms;
        let scanned_ok = verdict.allows_safe(unsafe_transforms);
        let loops_scanned = builtins_verdict(program, cx.scoping(), &skipped, &LOOP_RELIED_ON);
        if !shared && spans.len() < planned.len() {
            cx.note(UNTRANSPILE_CLOSURE_KEPT, None);
        }
        let sweeps_locals = !unsafe_transforms && sweeps_locals(program, &runtime, cx.scoping());
        let mut orphaned = match unsafe_transforms || sweeps_locals {
            true => orphans::definitions(program, &runtime, &spans, cx.scoping()),
            false => Vec::new(),
        };
        runtime.known_end = known_end(program, runtime.opaque_at, &spans);
        changes += remove_calls(program, &spans, cx);
        if !unsafe_transforms && scanned_ok && !replaced {
            let lane = generators::Lane {
                generators: false,
                literal_only: true,
            };
            changes += generators::convert(program, &runtime, &lane, &mut Vec::new(), cx);
        }
        if !unsafe_transforms
            && scope_hazard(cx.scoping()).is_none()
            && builtins_verdict(program, cx.scoping(), &skipped, &MEMBER_RELIED_ON)
                .allows_safe(false)
        {
            changes += symbol_members::merge(program, cx);
        }
        if !unsafe_transforms && loops_scanned.allows_safe(false) {
            changes += loop_objects::convert(program, cx);
        }
        if unsafe_transforms && verdict.allows_unsafe() && !has_with(cx.scoping()) {
            if calls.iter().all(|call| call.factory != Factory::Opaque)
                && !namespace_shared(&runtime, cx.scoping())
            {
                let lane = generators::Lane {
                    generators: true,
                    literal_only: false,
                };
                let mut registered = Vec::new();
                changes += generators::convert(program, &runtime, &lane, &mut registered, cx);
                let super_name = class_roles(&mut runtime, program, cx.scoping());
                changes += classes::convert(program, &runtime, &super_name, cx);
                runtime.definitions.extend(registered);
            }
            changes += loop_objects::convert(program, cx);
            runtime.definitions.append(&mut orphaned);
            self.pending = iterate::prepare(program, &runtime, cx);
            let none = FxHashSet::default();
            let removed = self
                .pending
                .as_ref()
                .map_or(&none, |pending| &pending.removed);
            changes += sweep::sweep(program, &runtime, removed, cx);
        }
        if sweeps_locals {
            runtime.definitions.append(&mut orphaned);
            changes += sweep::sweep(program, &runtime, &FxHashSet::default(), cx);
        }
        changes
    }
}

fn edited() -> Interest {
    Interest::ENTER_STATEMENTS
        .union(Interest::ENTER_EXPRESSION)
        .union(Interest::EXIT_PROGRAM)
}

impl<'a> Pass<'a> for ClosureRuntime {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
            .union(Interest::ENTER_STATEMENTS)
            .union(Interest::ENTER_EXPRESSION)
            .union(Interest::EXIT_PROGRAM)
            .on_expressions(ExpressionVariants::of(&[
                ExpressionKind::StaticMemberExpression,
                ExpressionKind::CallExpression,
            ]))
    }

    fn retired(&self) -> Interest {
        match (self.done, self.pending.is_some()) {
            (false, _) => Interest::NONE,
            (true, true) => Interest::ENTER_PROGRAM,
            (true, false) => Interest::ENTER_PROGRAM.union(edited()),
        }
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if std::mem::replace(&mut self.done, true) {
            return;
        }
        self.run(program, cx);
    }

    fn enter_statements(&mut self, node: &mut AVec<'a, Statement<'a>>, cx: &mut Cx<'a, '_>) {
        if let Some(pending) = &self.pending {
            let changed = iterate::enter_statements(pending, node, cx);
            if changed > 0 {
                cx.changed_by(changed);
            }
        }
    }

    fn enter_expression(&mut self, node: &mut Expression<'a>, cx: &mut Cx<'a, '_>) {
        if let Some(pending) = &self.pending {
            let changed = iterate::enter_expression(pending, node, cx);
            if changed > 0 {
                cx.changed_by(changed);
            }
        }
    }

    fn exit_program(&mut self, _node: &mut Program<'a>, _cx: &mut Cx<'a, '_>) {
        self.pending = None;
    }
}
