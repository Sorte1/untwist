use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::SymbolId;
use oxc_traverse::BoundIdentifier;
use rustc_hash::FxHashSet;

use untwist_core::pass::Cx;

use crate::notes::UNTRANSPILE_CLOSURE_GENERATOR_KEPT;

use super::super::async_fn::{binds_name, Awaits};
use super::super::generator::{
    aliases_arguments, body_of, drop_final_return, returned_call, scopes_free, unbind,
};
use super::super::machine_emit::Emitter;
use super::super::machine_read;
use super::super::structure;
use super::super::structure_tidy::tidy;
use super::chain::{callee_path, resolves_to};
use super::gen_canon::{self, Closure, CtxReads};
use super::gen_spine::{self, Ctx};
use super::runtime::{Definition, Key, Runtime, Trust};
use super::{gen_graph, gen_layout, gen_trace};

const CREATE: &str = "generator.createGenerator";
const ASYNC: &str = "asyncExecutePromiseGeneratorProgram";
const GENERATOR_RUNTIME: &str = "generator.";
const ASYNC_RUNTIME: &str = "asyncExecutePromiseGenerator";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flavor {
    Generator,
    Async,
}

struct Trusted {
    generator: bool,
    async_fn: bool,
}

fn ready(runtime: &Runtime, definition: &Definition) -> bool {
    matches!(definition.trust, Trust::Ready(at) if at <= runtime.opaque_at)
}

fn trusted_prefix(runtime: &Runtime, prefix: &str) -> bool {
    let mut found = false;
    for definition in &runtime.definitions {
        let Key::Path(path) = &definition.key else {
            continue;
        };
        if path.starts_with(prefix) {
            found = true;
            if !ready(runtime, definition) {
                return false;
            }
        }
    }
    found
}

fn flavor_of(
    call: &CallExpression<'_>,
    root: SymbolId,
    trusted: &Trusted,
    scoping: &Scoping,
) -> Option<Flavor> {
    match callee_path(&call.callee, root, scoping)?.as_str() {
        CREATE if trusted.generator && call.arguments.len() == 2 => Some(Flavor::Generator),
        ASYNC if trusted.async_fn && call.arguments.len() == 1 => Some(Flavor::Async),
        _ => None,
    }
}

fn never_written(symbol: SymbolId, scoping: &Scoping) -> bool {
    scoping
        .get_resolved_references(symbol)
        .all(|reference| !reference.is_write())
}

fn names_itself(function: &Function<'_>, call: &CallExpression<'_>, scoping: &Scoping) -> bool {
    let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get()) else {
        return false;
    };
    matches!(call.arguments.first().and_then(Argument::as_expression).map(Expression::without_parentheses),
        Some(Expression::Identifier(id)) if resolves_to(id, symbol, scoping))
        && never_written(symbol, scoping)
}

fn reserved_free(function: &Function<'_>, scoping: &Scoping) -> bool {
    let named = function
        .id
        .as_ref()
        .is_some_and(|id| matches!(id.name.as_str(), "yield" | "await"));
    let scope = function.scope_id.get();
    !named
        && scope.is_some_and(|scope| {
            !binds_name(scope, "yield", scoping) && !binds_name(scope, "await", scoping)
        })
}

struct Site<'k, 'a> {
    flavor: Flavor,
    ctx: SymbolId,
    statements: &'k [Statement<'a>],
}

fn site<'k, 'a>(
    function: &'k Function<'a>,
    root: SymbolId,
    trusted: &Trusted,
    scoping: &Scoping,
) -> Option<Site<'k, 'a>> {
    if function.generator || function.r#async || !reserved_free(function, scoping) {
        return None;
    }
    let call = returned_call(function)?;
    let flavor = flavor_of(call, root, trusted, scoping)?;
    if flavor == Flavor::Generator && !names_itself(function, call, scoping) {
        return None;
    }
    let program = call.arguments.last()?.as_expression()?;
    if !matches!(
        program.without_parentheses(),
        Expression::FunctionExpression(_)
    ) {
        return None;
    }
    let body = body_of(program)?;
    scopes_free(&body, scoping).then_some(())?;
    Some(Site {
        flavor,
        ctx: body.state,
        statements: body.statements,
    })
}

fn home(function: &Function<'_>) -> Option<ScopeId> {
    let prefix = function.body.as_ref()?.statements.split_last()?.1;
    if prefix.iter().any(aliases_arguments) {
        return None;
    }
    function.scope_id.get()
}

fn emit<'a>(
    function: &Function<'a>,
    site: &Site<'_, 'a>,
    cx: &mut Cx<'a, '_>,
) -> Option<AVec<'a, Statement<'a>>> {
    let scope = function.scope_id.get()?;
    let ctx = Ctx {
        symbol: site.ctx,
        scoping: cx.scoping(),
    };
    let mut spine = gen_spine::build(site.statements, &ctx, cx)?;
    let trace = gen_trace::trace(&spine)?;
    let graph = gen_graph::graph(&trace)?;
    let layout = gen_layout::layout(&graph)?;
    gen_layout::validate(&graph, &layout).then_some(())?;
    let cases = gen_canon::cases(&graph, &layout, &mut spine, cx)?;
    let reads = CtxReads {
        symbol: site.ctx,
        scoping: cx.scoping(),
    };
    let machinery = Closure {
        reads,
        home: home(function),
    };
    let views: Vec<&[Statement<'a>]> = cases.iter().map(|case| case.as_slice()).collect();
    let out = machine_read::read(&views, &machinery, 0)?;
    drop(views);
    let machine = out.machine;
    let mut structured = structure::structure(&machine)?;
    let delegates = structured.yields.iter().any(|spec| spec.delegate);
    if site.flavor == Flavor::Async && delegates {
        return None;
    }
    tidy(&mut structured.code, &machine);
    let emit_reads = gen_canon::OwnedReads::of(site.ctx, cx.scoping());
    let mut emitter = Emitter::new(
        cases,
        (&machine, &structured.yields),
        &emit_reads,
        scope,
        cx,
    );
    emitter.name_labels(&structured.code, &out.labels);
    let statements = emitter.sequence(std::mem::take(&mut structured.code));
    let generated: Vec<BoundIdentifier<'a>> = emitter.generated().cloned().collect();
    if emitter.failed() || gen_canon::leftover(&statements, site.ctx, cx.scoping()) {
        unbind(&generated, cx);
        return None;
    }
    Some(statements)
}

fn apply<'a>(
    function: &mut Function<'a>,
    flavor: Flavor,
    mut statements: AVec<'a, Statement<'a>>,
    cx: &Cx<'a, '_>,
) -> Option<()> {
    if flavor == Flavor::Async {
        let mut awaits = Awaits { functions: 0, cx };
        for statement in statements.iter_mut() {
            awaits.visit_statement(statement);
        }
    }
    drop_final_return(&mut statements);
    let body = function.body.as_mut()?;
    body.statements.pop();
    body.statements.extend(statements.drain(..));
    match flavor {
        Flavor::Generator => function.generator = true,
        Flavor::Async => function.r#async = true,
    }
    Some(())
}

struct Sites<'c, 'a, 'x> {
    cx: &'c mut Cx<'a, 'x>,
    root: SymbolId,
    trusted: Trusted,
    accessors: FxHashSet<Span>,
    changes: usize,
    kept: usize,
}

impl<'a> Sites<'_, 'a, '_> {
    fn rewrite(&mut self, function: &mut Function<'a>) -> Option<()> {
        if self.accessors.contains(&function.span) {
            return None;
        }
        let scoping = self.cx.scoping();
        let found = site(function, self.root, &self.trusted, scoping)?;
        let flavor = found.flavor;
        let Some(statements) = emit(function, &found, self.cx) else {
            self.kept += 1;
            return None;
        };
        apply(function, flavor, statements, self.cx)
    }
}

impl<'a> VisitMut<'a> for Sites<'_, 'a, '_> {
    fn visit_function(&mut self, it: &mut Function<'a>, flags: ScopeFlags) {
        walk_mut::walk_function(self, it, flags);
        if self.rewrite(it).is_some() {
            self.changes += 1;
        }
    }

    fn visit_object_property(&mut self, it: &mut ObjectProperty<'a>) {
        if it.kind != PropertyKind::Init {
            self.accessors.insert(it.value.span());
        }
        walk_mut::walk_object_property(self, it);
    }

    fn visit_method_definition(&mut self, it: &mut MethodDefinition<'a>) {
        if it.kind != MethodDefinitionKind::Method {
            self.accessors.insert(it.value.span);
        }
        walk_mut::walk_method_definition(self, it);
    }
}

pub fn convert<'a>(program: &mut Program<'a>, runtime: &Runtime, cx: &mut Cx<'a, '_>) -> usize {
    let Some(root) = runtime.namespace else {
        return 0;
    };
    let generator = trusted_prefix(runtime, GENERATOR_RUNTIME);
    let trusted = Trusted {
        generator,
        async_fn: generator && trusted_prefix(runtime, ASYNC_RUNTIME),
    };
    if !trusted.generator {
        return 0;
    }
    let mut sites = Sites {
        cx,
        root,
        trusted,
        accessors: FxHashSet::default(),
        changes: 0,
        kept: 0,
    };
    sites.visit_program(program);
    if sites.kept > 0 {
        sites.cx.note(UNTRANSPILE_CLOSURE_GENERATOR_KEPT, None);
    }
    sites.changes
}
