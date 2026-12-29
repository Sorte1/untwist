mod hazards;
mod lifted;
mod rewrite;
mod shape;
mod sites;

use oxc_allocator::{CloneIn, GetAllocator};
use oxc_ast::ast::*;
use oxc_ast_visit::{VisitJs, VisitMut};
use oxc_semantic::Scoping;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::memo::{self, Recall};
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::builtins::Reliance;
use untwist_core::semantic::{
    build_scoping, has_module_syntax, is_foreign_global, is_shared_global, may_call_eval,
};

use self::rewrite::{Restore, Rewrite, StmtKey};
use self::shape::{member, Anchor, Ctx, Key, Machine};
use self::sites::{Kind, Sites};
use super::refs::{names_observed, scan, shared_elsewhere, unpatched_outside, Refs, FUNCTION_KEYS};
use super::scan::Scan;
use crate::calls::agnostic::{global_reach, ReachWatch};

pub const PASS: &str = "inline-js-confuser-dispatcher";

const HINT: &str = "apply";
const NONE_MEMO: &str = "js-confuser-no-dispatcher";

static RELIED_ON: Reliance = Reliance {
    roots: &["Object", "Array", "Function", "Symbol"],
    members: &[],
};

#[derive(Default)]
pub struct InlineDispatcher {
    settled: bool,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(InlineDispatcher::default())
}

struct Candidate {
    machine: Machine,
    top: bool,
    declarations: Vec<StmtKey>,
    extra: Extra,
}

#[derive(Default)]
pub(super) struct Extra {
    pub(super) dispatcher: Vec<ReferenceId>,
    pub(super) cache: Vec<ReferenceId>,
    pub(super) payload: Vec<ReferenceId>,
}

pub(super) struct Lists<'s> {
    cx: Ctx<'s>,
    found: Vec<Candidate>,
    stubs: FxHashSet<SymbolId>,
}

pub(super) fn creates_null_object(cx: &Ctx<'_>, init: Option<&Expression<'_>>) -> bool {
    let Some(Expression::CallExpression(call)) = init.map(Expression::without_parentheses) else {
        return false;
    };
    let Some((object, Key::Str(create))) = member(&call.callee) else {
        return false;
    };
    let global_object = matches!(object.without_parentheses(), Expression::Identifier(id) if id.name == "Object")
        && cx.symbol(object).is_none();
    global_object
        && create == "create"
        && !call.optional
        && matches!(call.arguments.as_slice(), [Argument::NullLiteral(_)])
}

#[inline(never)]
fn declarations(
    cx: &Ctx<'_>,
    statements: &[Statement<'_>],
    machine: &Machine,
) -> Option<(Vec<StmtKey>, Extra)> {
    if machine.lifted {
        return lifted::lifted_declarations(cx, statements, machine);
    }
    let mut keys = Vec::new();
    let (mut cache, mut payload) = (false, false);
    for (at, statement) in statements.iter().enumerate() {
        let Statement::VariableDeclaration(declaration) = statement else {
            continue;
        };
        let symbols = declared_symbols(declaration);
        let ours = |s: &Option<SymbolId>| *s == Some(machine.cache) || *s == Some(machine.payload);
        if !symbols.iter().any(ours) {
            continue;
        }
        if declaration.kind != VariableDeclarationKind::Var || !symbols.iter().all(ours) {
            return None;
        }
        for (declarator, symbol) in declaration.declarations.iter().zip(&symbols) {
            match *symbol == Some(machine.cache) {
                true if !cache
                    && creates_null_object(cx, declarator.init.as_ref())
                    && statements[..at].iter().all(runs_no_code) =>
                {
                    cache = true
                }
                false if !payload && declarator.init.is_none() => payload = true,
                _ => return None,
            }
        }
        keys.push(StmtKey::Declares(symbols[0]?));
    }
    (cache && payload).then_some((keys, Extra::default()))
}

pub(super) fn declared_symbols(declaration: &VariableDeclaration<'_>) -> Vec<Option<SymbolId>> {
    declaration
        .declarations
        .iter()
        .map(|d| match &d.id {
            BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
            _ => None,
        })
        .collect()
}

fn runs_no_code(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::FunctionDeclaration(_) | Statement::EmptyStatement(_) => true,
        Statement::VariableDeclaration(declaration) => {
            declaration.kind == VariableDeclarationKind::Var
                && declaration.declarations.iter().all(|d| d.init.is_none())
        }
        _ => false,
    }
}

impl<'s> Lists<'s> {
    pub(super) fn new(scoping: &'s Scoping) -> Self {
        Self {
            cx: Ctx { scoping },
            found: Vec::new(),
            stubs: FxHashSet::default(),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.found.is_empty()
    }

    pub(super) fn list(&mut self, statements: &[Statement<'_>], top: bool) {
        self.stubs.extend(statements.iter().filter_map(stub_symbol));
        for statement in statements {
            let Some(machine) = shape::dispatcher(&self.cx, statement) else {
                continue;
            };
            if let Some((declarations, extra)) = declarations(&self.cx, statements, &machine) {
                self.found.push(Candidate {
                    machine,
                    top,
                    declarations,
                    extra,
                });
            }
        }
    }
}

fn empty_function(function: &Function<'_>) -> bool {
    function.params.items.is_empty()
        && !function.r#async
        && !function.generator
        && function
            .body
            .as_ref()
            .is_some_and(|b| b.statements.is_empty() && b.directives.is_empty())
}

fn stub_symbol(statement: &Statement<'_>) -> Option<SymbolId> {
    match statement {
        Statement::FunctionDeclaration(it) => (empty_function(it) && it.params.rest.is_none())
            .then(|| it.id.as_ref()?.symbol_id.get())
            .flatten(),
        Statement::VariableDeclaration(declaration) => {
            let [declarator] = declaration.declarations.as_slice() else {
                return None;
            };
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return None;
            };
            match &declarator.init {
                Some(Expression::FunctionExpression(it))
                    if empty_function(it) && it.id.is_none() =>
                {
                    id.symbol_id.get()
                }
                _ => None,
            }
        }
        _ => None,
    }
}

struct Planned {
    candidate: Candidate,
    sites: Sites,
    non_call: FxHashSet<String>,
}

fn accounted(scoping: &Scoping, symbol: SymbolId, parts: &[&Vec<ReferenceId>]) -> bool {
    let mut found: Vec<ReferenceId> = scoping.get_resolved_reference_ids(symbol).to_vec();
    let mut expected: Vec<ReferenceId> = parts.iter().flat_map(|p| p.iter().copied()).collect();
    found.sort_unstable();
    expected.sort_unstable();
    found == expected
}

fn wrapper_name<'s>(scoping: &'s Scoping, machine: &Machine) -> &'s str {
    scoping.symbol_name(machine.wrapper)
}

fn within(scoping: &Scoping, scope: ScopeId, outer: ScopeId) -> bool {
    scoping.scope_ancestors(scope).any(|s| s == outer)
}

fn fn_name_free(scoping: &Scoping, machine: &Machine) -> bool {
    let name = wrapper_name(scoping, machine);
    !scoping.root_unresolved_references().contains_key(name)
        && scoping.symbol_ids().all(|symbol| {
            scoping.symbol_name(symbol) != name
                || within(scoping, scoping.symbol_scope_id(symbol), machine.scope)
        })
}

fn length_unset(machine: &Machine, key: &str) -> bool {
    match machine.lengths.get(key) {
        Some(length) => *length == 0.0,
        None => !FUNCTION_KEYS.contains(&key),
    }
}

fn non_call_kept(
    machine: &Machine,
    non_call: &FxHashSet<String>,
    stub: bool,
    scoping: &Scoping,
) -> bool {
    if non_call.is_empty() {
        return false;
    }
    let lengths_hold = machine
        .entries
        .iter()
        .filter(|e| non_call.contains(&e.key))
        .all(|e| stub || length_unset(machine, &e.key));
    non_call.len() > 1 || !lengths_hold || !fn_name_free(scoping, machine)
}

fn check(
    program: &Program<'_>,
    scoping: &Scoping,
    refs: &Refs<'_>,
    candidate: Candidate,
    stubs: &FxHashSet<SymbolId>,
) -> Result<Planned, &'static str> {
    let machine = &candidate.machine;
    let sites = sites::scan(program, Ctx { scoping }, machine);
    let symbols = [machine.dispatcher, machine.payload, machine.cache];
    if !symbols.iter().all(|s| refs.declared_once(*s, scoping)) {
        return Err("its names are declared twice");
    }
    let extra = &candidate.extra;
    let dispatcher = [&sites.dispatcher_refs, &extra.dispatcher];
    if !accounted(scoping, machine.dispatcher, &dispatcher) {
        return Err("the dispatcher is used other than through its call forms");
    }
    let payload = [&machine.payload_refs, &sites.payload_refs, &extra.payload];
    if !accounted(scoping, machine.payload, &payload) {
        return Err("the payload variable is used other than to pass arguments");
    }
    let cache = [&machine.cache_refs, &extra.cache];
    if !accounted(scoping, machine.cache, &cache) {
        return Err("the function cache is used outside the dispatcher");
    }
    let keys: FxHashSet<&str> = machine.entries.iter().map(|e| e.key.as_str()).collect();
    let used = sites
        .standalone
        .iter()
        .map(|s| s.key.as_str())
        .chain(sites.pairs.iter().map(|p| p.key.as_str()));
    if used.clone().any(|key| !keys.contains(key)) {
        return Err("a call names a function the dispatcher does not hold");
    }
    let non_call: FxHashSet<String> = sites
        .standalone
        .iter()
        .filter(|s| s.kind == Kind::NonCall)
        .map(|s| s.key.clone())
        .collect();
    let stub = stubs.contains(&machine.setter) && refs.stable(machine.setter, scoping);
    if non_call_kept(machine, &non_call, stub, scoping) {
        return Err("a function it hands out as a value has a different name or length than the function it would become");
    }
    Ok(Planned {
        candidate,
        sites,
        non_call,
    })
}

struct Analysis {
    planned: Vec<Planned>,
    notes: Vec<String>,
}

pub(super) fn is_hinted(program: &Program<'_>) -> bool {
    !has_module_syntax(program) && untwist_core::text::contains(program.source_text, HINT)
}

pub(super) fn remember_none(program: &Program<'_>) {
    if let Some(key) = memo::current(program) {
        memo::keep(NONE_MEMO, key, program, ());
    }
}

fn is_known_to_have_none(program: &Program<'_>) -> bool {
    matches!(memo::recall::<()>(NONE_MEMO, program), Recall::Hit(()))
}

fn analyse(program: &Program<'_>, scoping: &Scoping) -> Analysis {
    let mut analysis = Analysis {
        planned: Vec::new(),
        notes: Vec::new(),
    };
    if !is_hinted(program) || is_known_to_have_none(program) {
        return analysis;
    }
    let mut listing = Scan {
        facts: None,
        lists: Some(Lists::new(scoping)),
    };
    listing.visit_program(program);
    let Some(lists) = listing.lists else {
        return analysis;
    };
    if lists.found.is_empty() {
        return analysis;
    }
    let note = |reason: &str| format!("js-confuser dispatcher kept: {reason}");
    let refs = scan(program, scoping);
    if refs.has_with || may_call_eval(scoping) {
        analysis
            .notes
            .push(note("the program has a with statement or may call eval"));
        return analysis;
    }
    let scopes: Vec<ScopeId> = lists.found.iter().map(|c| c.machine.scope).collect();
    for candidate in lists.found {
        let scope = candidate.machine.scope;
        if scopes
            .iter()
            .any(|outer| *outer != scope && within(scoping, scope, *outer))
        {
            continue;
        }
        match check(program, scoping, &refs, candidate, &lists.stubs) {
            Ok(planned) => analysis.planned.push(planned),
            Err(reason) => analysis.notes.push(note(reason)),
        }
    }
    analysis
}

fn base_name(key: &str) -> String {
    match key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        && !key.is_empty()
    {
        true => format!("fn_{key}"),
        false => "dispatched".to_string(),
    }
}

fn names<'a>(planned: &Planned, cx: &mut Cx<'a, '_>) -> Option<Vec<String>> {
    planned
        .candidate
        .machine
        .entries
        .iter()
        .map(|entry| match planned.non_call.contains(&entry.key) {
            true => Some(wrapper_name(cx.scoping(), &planned.candidate.machine).to_string()),
            false => cx.invent_name(&base_name(&entry.key)),
        })
        .collect()
}

fn shared(
    program: &Program<'_>,
    scoping: &Scoping,
    nested_root: bool,
    (planned, fresh): (&Planned, &[String]),
) -> bool {
    let machine = &planned.candidate.machine;
    shared_elsewhere(
        program,
        scoping,
        nested_root,
        &[machine.dispatcher, machine.payload, machine.cache],
    ) || fresh
        .iter()
        .any(|name| is_shared_global(name) || is_foreign_global(name))
}

fn reached(trial: &Program<'_>, scoping: &Scoping, removed: &[String], fresh: &[String]) -> bool {
    let names: Vec<&str> = removed.iter().chain(fresh).map(String::as_str).collect();
    let watch = ReachWatch {
        names: &names,
        props: &names,
        fns: &[],
        observe: true,
    };
    let reach = global_reach(trial, scoping, (None, &[]), watch);
    reach.reach.is_some() || reach.reach_by_code.is_some() || names_observed(&reach)
}

fn removed_names(scoping: &Scoping, planned: &Planned) -> Vec<String> {
    let machine = &planned.candidate.machine;
    [machine.dispatcher, machine.payload, machine.cache]
        .iter()
        .map(|s| scoping.symbol_name(*s).to_string())
        .collect()
}

fn restore_of(planned: &Planned, names: &[String]) -> (StmtKey, Restore) {
    let machine = &planned.candidate.machine;
    let anchor = match machine.anchor {
        Anchor::Declared => StmtKey::Declares(machine.dispatcher),
        Anchor::Assigned(reference) => StmtKey::Assigns(reference),
    };
    let restore = Restore {
        fns: machine.fns,
        names: names.to_vec(),
        exact: machine
            .entries
            .iter()
            .map(|e| planned.non_call.contains(&e.key))
            .collect(),
        lifted: machine.entries.iter().map(|e| e.lifted).collect(),
    };
    (anchor, restore)
}

fn rewrite<'b, 'a>(
    builder: &'b oxc_ast::builder::AstBuilder<'a>,
    accepted: &[(&Planned, Vec<String>)],
) -> (Rewrite<'b, 'a>, usize) {
    let mut rewrite = Rewrite {
        builder,
        standalone: FxHashMap::default(),
        pairs: FxHashMap::default(),
        machines: FxHashMap::default(),
        removals: FxHashSet::default(),
        applied: 0,
        failed: false,
    };
    let mut expected = 0;
    for (planned, names) in accepted {
        let machine = &planned.candidate.machine;
        let name_of = |key: &str| {
            machine
                .entries
                .iter()
                .position(|e| e.key == key)
                .map(|at| names[at].clone())
                .unwrap_or_default()
        };
        for site in &planned.sites.standalone {
            let value = (name_of(&site.key), site.kind, site.receiver.clone());
            rewrite.failed |= rewrite
                .standalone
                .insert((site.callee, site.member), value)
                .is_some();
            expected += 1;
        }
        for pair in &planned.sites.pairs {
            let name = name_of(&pair.key);
            rewrite.failed |= rewrite.pairs.insert(pair.store, name).is_some();
            expected += 1;
        }
        for key in &planned.candidate.declarations {
            rewrite.failed |= !rewrite.removals.insert(*key);
            expected += 1;
        }
        let (anchor, restore) = restore_of(planned, names);
        rewrite.failed |= rewrite.machines.insert(anchor, restore).is_some();
        expected += 1;
    }
    (rewrite, expected)
}

fn apply<'a>(
    program: &mut Program<'a>,
    cx: &Cx<'a, '_>,
    accepted: &[(&Planned, Vec<String>)],
) -> Option<usize> {
    let (mut rewrite, expected) = rewrite(cx.ast(), accepted);
    rewrite.visit_program(program);
    let complete = !rewrite.failed
        && rewrite.applied == expected
        && rewrite.standalone.is_empty()
        && rewrite.pairs.is_empty()
        && rewrite.machines.is_empty()
        && rewrite.removals.is_empty();
    complete.then_some(expected)
}

fn judged_names(
    scoping: &Scoping,
    index: usize,
    planned: &Planned,
    taken: &FxHashSet<&str>,
) -> Option<Vec<String>> {
    planned
        .candidate
        .machine
        .entries
        .iter()
        .enumerate()
        .map(|(at, entry)| match planned.non_call.contains(&entry.key) {
            true => Some(wrapper_name(scoping, &planned.candidate.machine).to_string()),
            false => {
                let name = format!("__jsc_judged_{index}_{at}");
                (!taken.contains(name.as_str())).then_some(name)
            }
        })
        .collect()
}

fn removed_and_fresh(
    scoping: &Scoping,
    accepted: &[(&Planned, Vec<String>)],
) -> (Vec<String>, Vec<String>) {
    accepted
        .iter()
        .filter(|(planned, _)| planned.candidate.top)
        .fold(
            (Vec::new(), Vec::new()),
            |(mut removed, mut fresh), (planned, names)| {
                removed.extend(removed_names(scoping, planned));
                fresh.extend(names.iter().cloned());
                (removed, fresh)
            },
        )
}

pub(in crate::js_confuser) fn undone<'a>(
    program: &Program<'a>,
    scoping: &Scoping,
    cx: &Cx<'a, '_>,
) -> Option<(Program<'a>, Scoping)> {
    let analysis = analyse(program, scoping);
    if analysis.planned.is_empty() {
        return None;
    }
    let unresolved = scoping.root_unresolved_references();
    let taken: FxHashSet<&str> = scoping
        .symbol_names()
        .chain(unresolved.keys().map(|k| k.as_str()))
        .collect();
    let mut accepted = Vec::new();
    for (index, planned) in analysis.planned.iter().enumerate() {
        let names = judged_names(scoping, index, planned, &taken)?;
        if planned.candidate.top && shared(program, scoping, cx.opts.nested_root, (planned, &names))
        {
            return None;
        }
        accepted.push((planned, names));
    }
    let mut trial = program.clone_in_with_semantic_ids(cx.allocator());
    apply(&mut trial, cx, &accepted)?;
    let restored = build_scoping(&trial).scoping;
    if !cx.opts.unsafe_transforms && !unpatched_outside(&trial, &restored, &RELIED_ON, &[]) {
        return None;
    }
    let (removed, fresh) = removed_and_fresh(scoping, &accepted);
    if !removed.is_empty() && reached(&trial, &restored, &removed, &fresh) {
        return None;
    }
    Some((trial, restored))
}

impl<'a> Pass<'a> for InlineDispatcher {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
    }

    fn reset(&mut self) {
        self.settled = false;
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if self.settled {
            return;
        }
        self.settled = true;
        let analysis = analyse(program, cx.scoping());
        for note in &analysis.notes {
            cx.note(note.clone(), None);
        }
        let mut accepted = Vec::new();
        for planned in &analysis.planned {
            let Some(fresh) = names(planned, cx) else {
                cx.note(
                    "js-confuser dispatcher kept: no free name for a restored function",
                    None,
                );
                continue;
            };
            if planned.candidate.top
                && shared(
                    program,
                    cx.scoping(),
                    cx.opts.nested_root,
                    (planned, &fresh),
                )
            {
                cx.note("js-confuser dispatcher kept: another input names its machinery or a name it would add", None);
                continue;
            }
            accepted.push((planned, fresh));
        }
        if accepted.is_empty() {
            return;
        }
        let mut trial = program.clone_in_with_semantic_ids(cx.allocator());
        if apply(&mut trial, cx, &accepted).is_none() {
            cx.note(
                "js-confuser dispatcher kept: the restored functions could not be put in place",
                None,
            );
            return;
        }
        let restored = build_scoping(&trial).scoping;
        if !cx.opts.unsafe_transforms && !unpatched_outside(&trial, &restored, &RELIED_ON, &[]) {
            cx.note("js-confuser dispatcher kept: the program may replace a standard built-in the dispatcher uses (Object, Array, Function, Symbol)", None);
            return;
        }
        let (removed, fresh) = removed_and_fresh(cx.scoping(), &accepted);
        if !removed.is_empty() && reached(&trial, &restored, &removed, &fresh) {
            cx.note("js-confuser dispatcher kept: code may reach or observe its names through the global object or code text", None);
            return;
        }
        let Some(applied) = apply(program, cx, &accepted) else {
            return;
        };
        *cx.scoping_mut() = build_scoping(program).scoping;
        cx.binding_moved();
        cx.changed_by(applied);
        cx.note(
            format!(
                "{} js-confuser dispatcher(s) inlined back into functions",
                accepted.len()
            ),
            None,
        );
    }
}
