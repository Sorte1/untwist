use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::SymbolId;
use oxc_traverse::BoundIdentifier;
use rustc_hash::{FxHashMap, FxHashSet};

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
use super::async_wrap::AsyncRuntime;
use super::chain::{callee_path, resolves_to};
use super::destructure::{self, Gate};
use super::first_value;
use super::gen_canon::{self, Closure, CtxReads};
use super::gen_roles::{self, Roles};
use super::gen_spine::{self, Ctx};
use super::object_spread::{self, SpreadGate};
use super::rest::{self, RestGate};
use super::runtime::{Definition, Key, Role, Runtime, Trust};
use super::template::{self, Strings, TemplateGate};
use super::{
    async_wrap, for_await, for_await_shape, gen_graph, gen_layout, gen_normal, gen_trace,
    object_pattern, param_pattern, template_tag,
};
use crate::key_order::Comparisons;

const CREATE: &str = "generator.createGenerator";
const ASYNC: &str = "asyncExecutePromiseGeneratorProgram";
const GENERATOR_RUNTIME: &str = "generator.";
const ASYNC_RUNTIME: &str = "asyncExecutePromiseGenerator";
const WRAPPER_RUNTIME: &str = "AsyncGeneratorWrapper";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flavor {
    Generator,
    Async,
}

struct Trusted {
    generator: bool,
    async_fn: bool,
    async_generator: bool,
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
    root: Option<SymbolId>,
    trusted: &Trusted,
    scoping: &Scoping,
) -> Option<Flavor> {
    match callee_path(&call.callee, root?, scoping)?.as_str() {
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

fn plain_params(params: &FormalParameters<'_>) -> bool {
    params.items.iter().all(|item| {
        item.initializer.is_none() && matches!(item.pattern, BindingPattern::BindingIdentifier(_))
    }) && params
        .rest
        .as_ref()
        .is_none_or(|rest| matches!(rest.rest.argument, BindingPattern::BindingIdentifier(_)))
}

struct Site<'k, 'a> {
    flavor: Flavor,
    ctx: SymbolId,
    statements: &'k [Statement<'a>],
}

struct Callees<'r> {
    root: Option<SymbolId>,
    roles: Option<&'r Roles>,
}

fn plain_callee<'k, 'a>(callee: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    match callee.without_parentheses() {
        Expression::SequenceExpression(sequence) if sequence.expressions.len() == 2 => {
            let [first, last] = sequence.expressions.as_slice() else {
                return None;
            };
            matches!(first.without_parentheses(), Expression::NumericLiteral(_))
                .then(|| last.without_parentheses())
        }
        other => Some(other),
    }
}

fn own_symbol(function: &Function<'_>) -> Option<SymbolId> {
    function.id.as_ref().and_then(|id| id.symbol_id.get())
}

fn advanced_flavor(
    call: &CallExpression<'_>,
    function: &Function<'_>,
    roles: &Roles,
    trusted: &Trusted,
    scoping: &Scoping,
) -> Option<Flavor> {
    let Expression::Identifier(id) = plain_callee(&call.callee)? else {
        return None;
    };
    let symbol = scoping.get_reference(id.reference_id.get()?).symbol_id()?;
    let args = call.arguments.len();
    let created =
        roles.create == Some(symbol) && args == 2 && names_itself(function, call, scoping);
    let fixed = args == 1
        && roles.fixed.is_some_and(|(create, caller)| {
            create == symbol
                && own_symbol(function) == Some(caller)
                && never_written(caller, scoping)
        });
    if trusted.generator && (created || fixed) {
        return Some(Flavor::Generator);
    }
    (trusted.async_fn && roles.async_program == Some(symbol) && args == 1).then_some(Flavor::Async)
}

fn inline_program<'k, 'a>(
    call: &'k CallExpression<'a>,
    callees: &Callees<'_>,
    scoping: &Scoping,
) -> Option<&'k Expression<'a>> {
    callees.roles?.inline?.program(call, scoping)
}

fn flavor_at(
    call: &CallExpression<'_>,
    function: &Function<'_>,
    callees: &Callees<'_>,
    trusted: &Trusted,
    scoping: &Scoping,
) -> Option<Flavor> {
    if let Some(roles) = callees.roles {
        return advanced_flavor(call, function, roles, trusted, scoping);
    }
    let flavor = flavor_of(call, callees.root, trusted, scoping)?;
    if flavor == Flavor::Generator && !names_itself(function, call, scoping) {
        return None;
    }
    Some(flavor)
}

fn site<'k, 'a>(
    function: &'k Function<'a>,
    callees: &Callees<'_>,
    trusted: &Trusted,
    scoping: &Scoping,
) -> Option<Site<'k, 'a>> {
    if function.generator || function.r#async || !reserved_free(function, scoping) {
        return None;
    }
    let call = returned_call(function)?;
    let inlined = inline_program(call, callees, scoping).filter(|_| trusted.async_fn);
    let flavor = match inlined {
        Some(_) => Flavor::Async,
        None => flavor_at(call, function, callees, trusted, scoping)?,
    };
    if flavor != Flavor::Generator && !plain_params(&function.params) {
        return None;
    }
    let program = match inlined {
        Some(program) => program,
        None => call.arguments.last()?.as_expression()?,
    };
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

pub struct Lane {
    pub generators: bool,
    pub literal_only: bool,
}

struct Sites<'c, 'a, 'x, 'r> {
    cx: &'c mut Cx<'a, 'x>,
    root: Option<SymbolId>,
    roles: Option<&'r Roles>,
    trusted: Trusted,
    destructure: Option<Gate<'r>>,
    rest: Option<RestGate<'r>>,
    spread: Option<SpreadGate<'r>>,
    comparisons: Comparisons,
    templates: FxHashMap<SymbolId, Strings>,
    tags: Option<FxHashSet<SymbolId>>,
    tagged: Vec<SymbolId>,
    accessors: FxHashSet<Span>,
    lift_params: bool,
    unsafe_lane: bool,
    changes: usize,
    kept: usize,
}

impl<'a> Sites<'_, 'a, '_, '_> {
    fn async_runtime(&self) -> Option<AsyncRuntime> {
        match (self.roles.and_then(|roles| roles.wrapper), self.root) {
            (Some(wrapper), _) => Some(AsyncRuntime::Renamed(wrapper)),
            (None, Some(root)) => Some(AsyncRuntime::Paths(root)),
            (None, None) => None,
        }
    }

    fn async_generator(&mut self, function: &mut Function<'a>) {
        let Some(runtime) = self.async_runtime() else {
            return;
        };
        if async_wrap::rewrite(function, runtime, self.cx).is_some() {
            self.changes += 1;
        }
        self.changes += for_await::rewrite(function, runtime, self.cx);
    }

    fn rewrite(&mut self, function: &mut Function<'a>) -> Option<()> {
        if self.accessors.contains(&function.span) {
            return None;
        }
        let scoping = self.cx.scoping();
        let callees = Callees {
            root: self.root,
            roles: self.roles,
        };
        let found = site(function, &callees, &self.trusted, scoping)?;
        let flavor = found.flavor;
        let normal = match self.roles {
            Some(roles) => gen_normal::normalized(found.statements, found.ctx, roles, self.cx),
            None => None,
        };
        let found = match (&normal, self.roles) {
            (Some(statements), _) => Site {
                statements,
                ..found
            },
            (None, Some(_)) => {
                self.kept += 1;
                return None;
            }
            (None, None) => found,
        };
        let Some(statements) = emit(function, &found, self.cx) else {
            self.kept += 1;
            return None;
        };
        apply(function, flavor, statements, self.cx)?;
        if let (Some(gate), Some(body)) = (&self.destructure, function.body.as_mut()) {
            self.changes += nested_lists(&mut body.statements, gate, self.cx);
        }
        Some(())
    }
}

fn drop_temps(statements: &mut AVec<'_, Statement<'_>>, tagged: &[SymbolId]) {
    for statement in statements.iter_mut() {
        if let Statement::VariableDeclaration(declaration) = statement {
            declaration.declarations.retain(|declarator| {
                !matches!(&declarator.id, BindingPattern::BindingIdentifier(id)
                    if id.symbol_id.get().is_some_and(|symbol| tagged.contains(&symbol)))
            });
        }
    }
    statements.retain(|statement| {
        !matches!(statement, Statement::VariableDeclaration(declaration) if declaration.declarations.is_empty())
    });
}

fn nested_lists<'a>(
    statements: &mut AVec<'a, Statement<'a>>,
    gate: &Gate<'_>,
    cx: &Cx<'a, '_>,
) -> usize {
    let mut changes = 0;
    for statement in statements.iter_mut() {
        changes += nested_statement(statement, gate, cx);
    }
    changes += destructure::rewrite_list(statements, gate, cx);
    changes += first_value::rewrite_list(statements, gate, cx);
    changes + object_pattern::rewrite_list(statements, !gate.literal_only, cx)
}

fn nested_statement<'a>(statement: &mut Statement<'a>, gate: &Gate<'_>, cx: &Cx<'a, '_>) -> usize {
    match statement {
        Statement::BlockStatement(block) => nested_lists(&mut block.body, gate, cx),
        Statement::IfStatement(it) => {
            nested_statement(&mut it.consequent, gate, cx)
                + it.alternate
                    .as_mut()
                    .map_or(0, |alternate| nested_statement(alternate, gate, cx))
        }
        Statement::WhileStatement(it) => nested_statement(&mut it.body, gate, cx),
        Statement::DoWhileStatement(it) => nested_statement(&mut it.body, gate, cx),
        Statement::ForStatement(it) => nested_statement(&mut it.body, gate, cx),
        Statement::LabeledStatement(it) => nested_statement(&mut it.body, gate, cx),
        Statement::TryStatement(it) => {
            let mut changes = nested_lists(&mut it.block.body, gate, cx);
            if let Some(handler) = it.handler.as_mut() {
                changes += nested_lists(&mut handler.body.body, gate, cx);
            }
            if let Some(finalizer) = it.finalizer.as_mut() {
                changes += nested_lists(&mut finalizer.body, gate, cx);
            }
            changes
        }
        _ => 0,
    }
}

impl<'a> VisitMut<'a> for Sites<'_, 'a, '_, '_> {
    fn visit_function(&mut self, it: &mut Function<'a>, flags: ScopeFlags) {
        walk_mut::walk_function(self, it, flags);
        let accessor = self.accessors.contains(&it.span);
        if let Some(gate) = self.rest.as_ref().filter(|_| !accessor) {
            if rest::rewrite(it, gate, self.cx).is_some() {
                self.changes += 1;
            }
        }
        let trusted = self.trusted.generator || self.trusted.async_fn;
        if trusted && self.rewrite(it).is_some() {
            self.changes += 1;
        }
        if self.trusted.async_generator && !accessor {
            self.async_generator(it);
        }
        if self.lift_params && !accessor && param_pattern::lift(it, self.cx).is_some() {
            self.changes += 1;
        }
    }

    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        walk_mut::walk_expression(self, it);
        if let Some(gate) = &self.spread {
            if object_spread::rewrite(it, gate, &mut self.comparisons, self.cx).is_some() {
                self.changes += 1;
            }
        }
        if self.templates.is_empty() {
            return;
        }
        let tags = self.tags.as_ref();
        if let Some(symbol) =
            template::tagged(it, &self.templates, tags, self.cx.scoping(), self.cx)
        {
            self.tagged.push(symbol);
            self.changes += 1;
        }
    }

    fn visit_statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        walk_mut::walk_statements(self, it);
        if !self.tagged.is_empty() {
            drop_temps(it, &self.tagged);
        }
        if let Some(gate) = &self.destructure {
            self.changes += destructure::rewrite_list(it, gate, self.cx);
            self.changes += first_value::rewrite_list(it, gate, self.cx);
        }
        self.changes += object_pattern::rewrite_list(it, self.unsafe_lane, self.cx);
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

fn gate<'r>(runtime: &'r Runtime, literal_only: bool) -> Option<Gate<'r>> {
    Some(Gate {
        runtime,
        make: runtime.usable(Role::MakeIterator)?.clone(),
        from: runtime.usable(Role::ArrayFromIterator).cloned(),
        literal_only,
    })
}

fn trusted_in(runtime: &Runtime, lane: &Lane) -> Trusted {
    let generator = lane.generators && trusted_prefix(runtime, GENERATOR_RUNTIME);
    Trusted {
        generator,
        async_fn: generator && trusted_prefix(runtime, ASYNC_RUNTIME),
        async_generator: generator
            && trusted_prefix(runtime, WRAPPER_RUNTIME)
            && trusted_prefix(runtime, for_await_shape::MAKE),
    }
}

pub fn convert<'a>(
    program: &mut Program<'a>,
    runtime: &Runtime,
    lane: &Lane,
    registered: &mut Vec<Definition>,
    cx: &mut Cx<'a, '_>,
) -> usize {
    let root = runtime.namespace;
    let mut roles = (root.is_none() && lane.generators)
        .then(|| gen_roles::identify(program, runtime, cx.scoping()))
        .flatten();
    if let Some(roles) = roles.as_mut() {
        registered.append(&mut roles.definitions);
    }
    let trusted = match &roles {
        Some(roles) => Trusted {
            generator: roles.create.is_some() || roles.fixed.is_some(),
            async_fn: roles.async_program.is_some() || roles.inline.is_some(),
            async_generator: roles.wrapper.is_some(),
        },
        None => trusted_in(runtime, lane),
    };
    let destructure = gate(runtime, lane.literal_only);
    let rest = runtime.usable(Role::RestArguments).map(|key| RestGate {
        runtime,
        key: key.clone(),
    });
    let spread = runtime
        .usable(Role::Assign)
        .filter(|_| !lane.literal_only)
        .map(|key| SpreadGate {
            runtime,
            key: key.clone(),
        });
    let template_gate = TemplateGate {
        runtime,
        first: runtime.usable(Role::TemplateFirst).cloned(),
        raw: runtime.usable(Role::TemplateRaw).cloned(),
    };
    let templates = template::plan(program, &template_gate, cx.scoping());
    let tags = (lane.literal_only && !templates.is_empty())
        .then(|| template_tag::plain_tags(program, cx.scoping()));
    let mut sites = Sites {
        cx,
        root,
        roles: roles.as_ref(),
        trusted,
        destructure,
        rest,
        spread,
        comparisons: Comparisons::default(),
        templates,
        tags,
        tagged: Vec::new(),
        accessors: FxHashSet::default(),
        lift_params: !lane.literal_only,
        unsafe_lane: !lane.literal_only,
        changes: 0,
        kept: 0,
    };
    sites.visit_program(program);
    if sites.kept > 0 {
        sites.cx.note(UNTRANSPILE_CLOSURE_GENERATOR_KEPT, None);
    }
    sites.changes
}
