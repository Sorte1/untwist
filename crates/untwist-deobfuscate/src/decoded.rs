use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;

use oxc_allocator::GetAllocator;
use oxc_ast::ast::{Expression, IdentifierReference, Program, ThisExpression};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::edit::ExprEdits;
use untwist_core::pass::{Carried, CodeTextSeen, Cx, Facts, Interest, Pass, Watch};
use untwist_core::visit_js::VisitJs;
use untwist_eval::bail::{Bail, EvalResult};
use untwist_eval::decode::{is_decoded_string, Decoded as DecodedValue, InterpEvaluator};
use untwist_eval::object::PROTOTYPE_LINKS;
use untwist_eval::rotation::RotationMemo;
use untwist_eval::value::JsString;

use crate::bridge::{
    build_requests_in_lane, decoded_expression, primitive_value, DecodePlan, DecodeRequest,
};
use crate::calls::{group_ternaries, normalize_calls};
use crate::dead_guards::BranchGuard;
use crate::mutants::unsafe_names_trusted;
use crate::notes;
use crate::proof::{
    alias_refusal, alias_sites, build_escape_context, builtin_aliases, builtins_assumed_pristine,
    encode_names, names_machinery, points_to_sites, reachable_by_name, scan_pending, AliasSite,
    EscapeContext, PendingSite, PreScan, ProtoWrite, BUILTIN_ALIAS_BITS,
};
use crate::reprinted::{is_scrambled, ParsedReprint, Reprinted};
use crate::stamp::{
    is_unedited, unstamp_block_note, unstamp_blocked, unstamp_names, DynamicScopes, RefusedByDecode,
};
use crate::watched_units::{note_decoded, Watched};

mod budget;
mod conflict;
mod latent_keys;
mod layered;
mod mixed_names;
mod plain_text;
pub(crate) use plain_text::has_no_effect;
mod reach;
mod root_keys;
mod skip;
mod syntactic_reach;
pub(crate) use layered::settle as settle_layered;
pub use layered::settle_observations as settle_layered_observations;
pub(crate) use syntactic_reach::syntactic_global_reach;
pub(crate) use uncalled::{forget_quiet_rotations, quiet_rotations_digest, rotates_quietly};
mod uncalled;
mod values;

use budget::UnitFuel;
pub(crate) use budget::{forget_judged_steps, InputHeap, SharedHeap};
use conflict::{describe_write, prototype_conflict};
use values::{decoded_strings, judge_resolved_roots, value_map_for};

const MAX_DEFER_ROUNDS: u32 = 5;

pub const PASS: &str = "inline-decoded-strings";

struct Decoded {
    substitutions: Vec<(Span, Option<DecodedValue>)>,
    errors: Vec<Span>,
    notes: Vec<(String, Option<Span>)>,
    partial: Vec<(usize, usize)>,
    all_strings: bool,
    unstamp: Vec<Vec<(SymbolId, String)>>,
    refused: Vec<Span>,
    budget_spent: bool,
}

impl Default for Decoded {
    fn default() -> Self {
        Self {
            substitutions: Vec::new(),
            errors: Vec::new(),
            notes: Vec::new(),
            partial: Vec::new(),
            all_strings: true,
            unstamp: Vec::new(),
            refused: Vec::new(),
            budget_spent: false,
        }
    }
}

enum Outcome {
    Nothing,
    Refused,
    Decoded(Decoded),
}

fn drained(evaluator: &mut InterpEvaluator) -> Vec<(String, Option<Span>)> {
    std::mem::take(&mut evaluator.notes)
        .into_iter()
        .map(|note| (note, None))
        .collect()
}

fn all_root_names_set() -> &'static FxHashSet<&'static str> {
    static SET: OnceLock<FxHashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        untwist_core::budget::outlasting(|| {
            untwist_eval::builtins::all_root_names()
                .iter()
                .copied()
                .collect()
        })
    })
}

fn is_every_root(names: &FxHashSet<&'static str>) -> bool {
    !names.is_empty() && names.len() >= all_root_names_set().len()
}

const GLOBAL_OBJECT_NAMES: [&str; 4] = ["globalThis", "window", "self", "global"];

struct RootTouchPredictor<'s> {
    all_root_names: &'s FxHashSet<&'static str>,
    found: bool,
}

impl<'a> VisitJs<'a> for RootTouchPredictor<'_> {
    untwist_core::hooks!(visit_this_expression, visit_identifier_reference);

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        self.found = true;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let name = it.name.as_str();
        if self.all_root_names.contains(name) || GLOBAL_OBJECT_NAMES.contains(&name) {
            self.found = true;
        }
    }
}

fn request_could_touch_builtins(
    request: &DecodeRequest<'_>,
    all_root_names: &FxHashSet<&'static str>,
) -> bool {
    let mut predictor = RootTouchPredictor {
        all_root_names,
        found: false,
    };
    predictor.visit_function(request.program.string_array.function, ScopeFlags::empty());
    if !predictor.found {
        for decoder in &request.program.decoders {
            predictor.visit_function(decoder.function, ScopeFlags::empty());
            if predictor.found {
                break;
            }
        }
    }
    predictor.found
}

type UnitResult = EvalResult<Vec<Option<DecodedValue>>>;

struct UnitRun<'a, 'r> {
    request: &'r DecodeRequest<'a>,
    evaluator: InterpEvaluator,
    result: UnitResult,
}

fn record_decoded_name(
    decoded: &mut Decoded,
    request: &DecodeRequest<'_>,
    evaluator: &mut InterpEvaluator,
) {
    decoded.notes.extend(drained(evaluator));
    decoded.notes.push((notes::DECODED_NAME.to_string(), None));
    decoded.unstamp.push(
        request
            .guard
            .symbols
            .iter()
            .map(|(symbol, name)| (*symbol, (*name).to_string()))
            .collect(),
    );
    decoded
        .refused
        .extend(request.guard.statements.iter().copied());
}

fn record_builtin_patched(
    decoded: &mut Decoded,
    evaluator: &mut InterpEvaluator,
    span: Option<Span>,
    replaced: &str,
) {
    decoded.notes.extend(drained(evaluator));
    #[cfg(feature = "refusal-spans")]
    if let Some(span) = span {
        crate::refusal_spans::record(|| format!("BUILTIN_PATCHED: {replaced}"), span);
    }
    decoded
        .notes
        .push((format!("{}: {replaced}", notes::BUILTIN_PATCHED), span));
}

fn known_values<'v>(
    request: &DecodeRequest<'_>,
    values: &'v [Option<DecodedValue>],
) -> FxHashMap<Span, &'v DecodedValue> {
    request
        .calls
        .iter()
        .zip(values)
        .filter_map(|(call, value)| Some((call.span, value.as_ref()?)))
        .collect()
}

fn guarded_escapes_dead(request: &DecodeRequest<'_>, values: &[Option<DecodedValue>]) -> bool {
    let guards = &request.escape_guards;
    let stateful = || {
        !matches!(
            untwist_eval::state::shape(&request.program),
            untwist_eval::state::MachineryState::Stateless
        )
    };
    let dynamic = !guards.dynamic.is_empty() && stateful();
    if guards.values.is_empty() && !dynamic {
        return true;
    }
    let known = known_values(request, values);
    crate::dead_guards::all_dead(&guards.values, &known)
        && (!dynamic || crate::dead_guards::all_dead(&guards.dynamic, &known))
}

fn apply_decoded_values<'a>(
    decoded: &mut Decoded,
    (request, heap): (&DecodeRequest<'a>, &mut InputHeap),
    evaluator: &mut InterpEvaluator,
    values: Vec<Option<DecodedValue>>,
) -> bool {
    let guards_dead = guarded_escapes_dead(request, &values);
    if !guards_dead && request.escape_guards.fallback.is_empty() {
        decoded.notes.extend(drained(evaluator));
        decoded
            .notes
            .push((notes::GUARDED_ESCAPE_LIVE.to_string(), None));
        return false;
    }
    let returned = values.len();
    let thrown = evaluator.thrown_calls.len();
    let mut evaluated = 0;
    let mut inlined = true;
    for (call, value) in request.calls.iter().zip(values) {
        let Some(value) = value else {
            continue;
        };
        evaluated += 1;
        let is_string = is_decoded_string(&value);
        decoded.all_strings &= is_string;
        if !heap.inline(&value) {
            inlined = false;
            continue;
        }
        if !is_string {
            decoded.errors.push(call.span);
        }
        decoded
            .substitutions
            .push((call.span, primitive_value(value)));
    }
    decoded.budget_spent |= evaluated + thrown != returned || !inlined;
    decoded.notes.extend(drained(evaluator));
    if returned != request.calls.len() {
        decoded.partial.push((returned, request.calls.len()));
    }
    if evaluated > 0 {
        crate::legacy_reach::defer_escapes(&request.escape_guards.speculative);
        if !guards_dead {
            crate::legacy_reach::defer_escapes(&request.escape_guards.fallback);
        }
    }
    inlined && returned == request.calls.len() && evaluated == returned
}

fn reach_watch_covers(
    program: &Program<'_>,
    scoping: &Scoping,
    run: &UnitRun<'_, '_>,
    nested_root: bool,
) -> bool {
    let root = scoping.root_scope_id();
    let global = !nested_root && !untwist_core::semantic::has_module_syntax(program);
    let dynamic = DynamicScopes::of(scoping);
    run.request.guard.symbols.iter().all(|(symbol, _)| {
        let local = !global || scoping.symbol_scope_id(*symbol) != root;
        !reachable_by_name(scoping, *symbol) && !(local && dynamic.sees_with(scoping, *symbol))
    })
}

fn spelled_machinery(runs: &[UnitRun<'_, '_>]) -> Vec<bool> {
    let decoded: Vec<&[Option<DecodedValue>]> = runs
        .iter()
        .filter_map(|run| run.result.as_deref().ok())
        .collect();
    runs.iter()
        .map(|run| {
            let names = encode_names(&run.request.guard.names);
            decoded
                .iter()
                .any(|values| names_machinery(values.iter().flatten(), &names))
        })
        .collect()
}

type Judged<'j, 'p> = (
    &'j FxHashMap<Span, JsString>,
    &'j mut InputHeap,
    &'j [ProtoWrite<'p>],
);

fn judge_unit(
    decoded: &mut Decoded,
    run: UnitRun<'_, '_>,
    spelled: bool,
    resolved_roots: &FxHashSet<&'static str>,
    resolved_span: Option<Span>,
    (value_map, heap, late): Judged<'_, '_>,
    waiver: &mut dyn FnMut(layered::Waive<'_>, Option<Span>) -> bool,
) -> bool {
    let UnitRun {
        request,
        mut evaluator,
        result,
    } = run;
    let values = match result {
        Ok(values) => values,
        Err(Bail::Budget) => {
            decoded.notes.extend(drained(&mut evaluator));
            decoded.budget_spent = true;
            return false;
        }
        Err(bail) => {
            decoded.notes.extend(drained(&mut evaluator));
            decoded.notes.push((notes::decode_bailed(bail), None));
            crate::calls::request_constant_retry();
            return false;
        }
    };
    if spelled {
        record_decoded_name(decoded, request, &mut evaluator);
        return false;
    }
    let relies_on_prototypes = !evaluator.proto_reads.is_empty()
        && resolved_roots.contains(PROTOTYPE_LINKS)
        && !waiver(layered::Waive::Root(PROTOTYPE_LINKS), resolved_span);
    let replaced = if builtins_assumed_pristine() {
        None
    } else if relies_on_prototypes {
        Some("an object's prototype link".to_string())
    } else if let Some(name) = evaluator.builtin_roots.iter().find(|name| {
        resolved_roots.contains(*name) && !waiver(layered::Waive::Root(name), resolved_span)
    }) {
        Some((*name).to_string())
    } else {
        prototype_conflict(
            &evaluator.proto_reads,
            &request.guard.proto_writes,
            value_map,
        )
        .or_else(|| {
            prototype_conflict(&evaluator.proto_reads, late, value_map).filter(|write| {
                !waiver(
                    layered::Waive::Late(&evaluator.proto_reads),
                    Some(write.span),
                )
            })
        })
        .map(|write| {
            #[cfg(feature = "refusal-spans")]
            crate::refusal_spans::record(
                || {
                    let proof = &request.guard.proto_writes;
                    let kept = proof.iter().any(|own| std::ptr::eq(own, write));
                    let source = match (kept, write.key) {
                        (true, _) => "the patch proof",
                        (false, crate::proof::PatchKey::Whole) => {
                            "the agnostic check, standing for code from text or a saturated check"
                        }
                        (false, _) => "the agnostic check",
                    };
                    let what = describe_write(write, value_map);
                    format!("BUILTIN_PATCHED write: {what}, from {source}")
                },
                write.span,
            );
            describe_write(write, value_map)
        })
    };
    if let Some(replaced) = replaced {
        record_builtin_patched(decoded, &mut evaluator, resolved_span, &replaced);
        return false;
    }
    apply_decoded_values(decoded, (request, heap), &mut evaluator, values)
}

#[derive(Default)]
struct ScanCache {
    context: Option<EscapeContext>,
    prescan: Option<PreScan>,
    own_spans: Option<FxHashSet<Span>>,
}

fn own_call_spans(plan: &DecodePlan<'_>) -> FxHashSet<Span> {
    plan.requests
        .iter()
        .flat_map(|request| request.calls.iter().map(|call| call.span))
        .collect()
}

fn prescan_for<'c>(
    cache: &'c mut ScanCache,
    program: &Program<'_>,
    scoping: &Scoping,
    plan: &DecodePlan<'_>,
) -> (&'c EscapeContext, &'c PreScan) {
    let ScanCache {
        context,
        prescan,
        own_spans,
    } = cache;
    let context = &*context.get_or_insert_with(|| build_escape_context(program, scoping));
    let spans = own_spans.get_or_insert_with(|| own_call_spans(plan));
    let prescan = &*prescan.get_or_insert_with(|| {
        scan_pending(program, scoping, all_root_names_set(), context, spans)
    });
    (context, prescan)
}

fn should_defer(
    plan: &DecodePlan<'_>,
    program: &Program<'_>,
    scoping: &Scoping,
    defer_disabled: bool,
    defer_budget: &Cell<u32>,
    cache: &mut ScanCache,
) -> bool {
    let has_calls = plan
        .requests
        .iter()
        .any(|request| !request.calls.is_empty());
    let could_touch = has_calls
        && plan
            .requests
            .iter()
            .any(|request| request_could_touch_builtins(request, all_root_names_set()));
    if !has_calls || defer_disabled || defer_budget.get() == 0 || !could_touch {
        return false;
    }
    defer_budget.set(defer_budget.get() - 1);
    let (_, scan) = prescan_for(cache, program, scoping, plan);
    let has_forcing_pending = scan.pending.iter().any(|site| match site {
        PendingSite::Sink { forcing, .. }
        | PendingSite::GlobalKey { forcing, .. }
        | PendingSite::RootKey { forcing, .. } => *forcing,
        PendingSite::ProxyKey {
            strict_names,
            forcing,
            ..
        } => *forcing && !strict_names.is_empty(),
    });
    has_forcing_pending && !is_every_root(&scan.names)
}

const CODE_RUNNERS: [&str; 5] = ["eval", "Function", "setTimeout", "setInterval", "<unknown>"];

fn reached_code_runner(runs: &[UnitRun<'_, '_>]) -> bool {
    runs.iter().any(|run| {
        matches!(&run.result, Err(Bail::HostileGlobal(name)) if CODE_RUNNERS.contains(&name.0.as_str()))
    })
}

fn guards_of_single_calls(
    request: &DecodeRequest<'_>,
    main: &Program<'_>,
) -> FxHashMap<Span, Vec<BranchGuard>> {
    let mut counts: FxHashMap<Span, usize> = FxHashMap::default();
    for call in &request.calls {
        *counts.entry(call.span).or_default() += 1;
    }
    let spans: FxHashSet<Span> = counts.keys().copied().collect();
    let mut guards = crate::dead_guards::enclosing_guards(main, &spans);
    guards.retain(|span, found| !found.is_empty() && counts.get(span) == Some(&1));
    guards
}

fn without_dead_throws<'a>(
    (request, mixed_state): (&DecodeRequest<'a>, FxHashSet<usize>),
    main: &Program<'_>,
    (memo, heap): (&mut RotationMemo, &mut InputHeap),
    unit_fuel: u64,
) -> Option<(InterpEvaluator, UnitResult)> {
    let guards = guards_of_single_calls(request, main);
    let mut evaluator = heap.evaluator(unit_fuel);
    evaluator.mixed_state = mixed_state;
    evaluator.excusable_calls = request
        .calls
        .iter()
        .enumerate()
        .filter(|(_, call)| guards.contains_key(&call.span))
        .map(|(index, _)| index)
        .collect();
    if evaluator.excusable_calls.is_empty() {
        return None;
    }
    let result = evaluator.decode_partial_with_memo(
        &request.program,
        &request.calls,
        memo,
        &request.guard.escaped_decoders,
    );
    untwist_eval::stats::record(&evaluator.budget);
    heap.spend_fuel(evaluator.budget.steps_used());
    let are_dead = {
        let values = known_values(request, result.as_deref().ok()?);
        let excused = evaluator
            .excused_calls
            .iter()
            .filter_map(|index| Some(&request.calls.get(*index)?.span));
        crate::dead_guards::calls_in_dead_branches(excused, &guards, &values)
    };
    are_dead.then_some((evaluator, result))
}

fn run_decode_units<'a, 'r>(
    (plan, main, unsafe_lane): (&'r DecodePlan<'a>, (&Program<'_>, &Scoping), bool),
    fuel: UnitFuel,
    memo: &mut RotationMemo,
    defer_all: bool,
    heap: &mut InputHeap,
) -> (Vec<UnitRun<'a, 'r>>, (bool, bool)) {
    let (main, scoping) = main;
    let reprinted: OnceCell<Reprinted> = OnceCell::new();
    let parsed: OnceCell<Option<ParsedReprint<'_>>> = OnceCell::new();
    let mut runs = Vec::new();
    let mut deferred = false;
    let mut fuel_spent = false;
    for request in &plan.requests {
        if request.calls.is_empty() {
            continue;
        }
        if defer_all {
            deferred = true;
            continue;
        }
        let Some(unit_fuel) = heap.unit_fuel(fuel.for_unit(request)) else {
            fuel_spent = true;
            continue;
        };
        let mut evaluator = heap.evaluator(unit_fuel);
        let mut result = if heap.is_spent() {
            Err(Bail::Budget)
        } else {
            let decoded = evaluator.decode_partial_with_memo(
                &request.program,
                &request.calls,
                memo,
                &request.guard.escaped_decoders,
            );
            untwist_eval::stats::record(&evaluator.budget);
            heap.spend_fuel(evaluator.budget.steps_used());
            decoded
        };
        let retried = matches!(result, Err(Bail::Unsupported(_)))
            && unsafe_lane
            && !heap.is_spent()
            && is_scrambled(&request.program);
        let replaced = match retried {
            true => parsed
                .get_or_init(|| reprinted.get_or_init(|| Reprinted::of(main)).parsed())
                .as_ref()
                .and_then(|parsed| parsed.program(&request.program)),
            false => None,
        };
        if let Some(replaced) = &replaced {
            if let Some(unit_fuel) = heap.unit_fuel(fuel.for_unit(request)) {
                let mut again = heap.evaluator(unit_fuel);
                let decoded = again.decode_partial_with_memo(
                    replaced,
                    &request.calls,
                    memo,
                    &request.guard.escaped_decoders,
                );
                untwist_eval::stats::record(&again.budget);
                heap.spend_fuel(again.budget.steps_used());
                if decoded.is_ok() {
                    evaluator = again;
                    result = decoded;
                }
            }
        }
        if unsafe_lane
            && !heap.is_spent()
            && mixed_names::is_worth_trying(request, (main, scoping), &result)
        {
            let program = replaced.as_ref().unwrap_or(&request.program);
            let again = heap.unit_fuel(fuel.for_unit(request)).and_then(|fuel| {
                mixed_names::decoded(request, program, (main, scoping), (memo, heap), fuel)
            });
            if let Some(again) = again {
                (evaluator, result) = again;
            }
        }
        let threw = result
            .as_ref()
            .is_err_and(untwist_eval::decode::is_thrown_call);
        if unsafe_lane && threw && !heap.is_spent() {
            let again = heap.unit_fuel(fuel.for_unit(request)).and_then(|fuel| {
                let mixed = evaluator.mixed_state.clone();
                without_dead_throws((request, mixed), main, (memo, heap), fuel)
            });
            if let Some(again) = again {
                (evaluator, result) = again;
            }
        }
        heap.settle(&result, &evaluator.thrown_calls);
        runs.push(UnitRun {
            request,
            evaluator,
            result,
        });
    }
    (runs, (deferred, fuel_spent))
}

fn plan_notes(plan: &DecodePlan<'_>, decoded: &mut Decoded) {
    for (name, statement) in &plan.unattributed {
        decoded
            .notes
            .push((notes::unattributed_decoder(name), Some(*statement)));
    }
    for refusal in &plan.refusals {
        decoded.notes.push((refusal.message(), Some(refusal.span)));
    }
}

struct DecodeLimits<'d> {
    fuel: UnitFuel,
    defer_budget: &'d Cell<u32>,
    defer_disabled: bool,
    nested_root: bool,
    unsafe_lane: bool,
    alias_checks: bool,
    points_to: bool,
}

pub const BUILTIN_ALIAS_CHECKS: &str = "inline-decoded-strings/builtin-alias-checks";

fn reads_prototypes(runs: &[UnitRun<'_, '_>]) -> bool {
    runs.iter().any(|run| !run.evaluator.proto_reads.is_empty())
}

fn may_defer_aliased(limits: &DecodeLimits<'_>) -> bool {
    !limits.unsafe_lane
        && limits.alias_checks
        && !limits.defer_disabled
        && limits.defer_budget.get() > 0
}

fn decode_program(
    (program, unedited): (&Program<'_>, bool),
    scoping: &Scoping,
    limits: DecodeLimits<'_>,
    memo: &mut RotationMemo,
    heap: &mut InputHeap,
    published: &CodeTextSeen,
) -> (Outcome, bool) {
    let plan = build_requests_in_lane(program, scoping, unedited, limits.unsafe_lane);
    if plan.refused {
        return (Outcome::Refused, false);
    }
    let mut decoded = Decoded::default();
    plan_notes(&plan, &mut decoded);

    let mut cache = ScanCache::default();
    let defer_all = should_defer(
        &plan,
        program,
        scoping,
        limits.defer_disabled,
        limits.defer_budget,
        &mut cache,
    );
    memo.hold_units(may_defer_aliased(&limits));
    let (runs, (deferred, fuel_spent)) = run_decode_units(
        (&plan, (program, scoping), limits.unsafe_lane),
        limits.fuel,
        memo,
        defer_all,
        heap,
    );
    let unproven = uncalled::judge_uncalled(&plan, (program, scoping), limits.fuel, heap);
    decoded.notes.extend(unproven);
    if fuel_spent {
        decoded.notes.push((notes::DECODE_FUEL_SPENT.into(), None));
    }
    if reached_code_runner(&runs) {
        published.mark();
    }
    if runs.is_empty() && decoded.notes.is_empty() {
        return (Outcome::Nothing, deferred);
    }
    let alias_refused = if limits.unsafe_lane || !limits.alias_checks {
        FxHashMap::default()
    } else {
        alias_refusals((program, scoping), &runs, limits.points_to)
    };
    if crate::proof::points_to_gave_up() {
        decoded.notes.push((notes::POINTS_TO_GAVE_UP.into(), None));
    }
    let aliased_refusal = !alias_refused.is_empty();
    if aliased_refusal && may_defer_aliased(&limits) {
        limits.defer_budget.set(limits.defer_budget.get() - 1);
        memo.keep_held_units();
        return (Outcome::Nothing, true);
    }

    let code_text = judge_runs(
        &mut decoded,
        (runs, &alias_refused),
        &plan,
        (program, scoping, limits.nested_root),
        (&mut cache, heap),
        (limits.unsafe_lane, limits.points_to),
    );
    if code_text {
        published.mark();
    }
    (Outcome::Decoded(decoded), deferred)
}

fn refused_before_judging(
    run: &UnitRun<'_, '_>,
    reached: Option<&reach::Reached>,
    decoding: &[usize],
) -> Option<(&'static str, Span)> {
    let unheld = run
        .request
        .reliance
        .as_ref()
        .and_then(|reliance| reliance.unheld(decoding))
        .map(|span| (notes::CODE_BEFORE_ROTATOR, span));
    unheld.or_else(|| {
        reached
            .filter(|(units, _, _)| units.contains(&run.request.unit))
            .map(|(_, span, _)| (notes::STRING_ARRAY_GLOBAL_REACH, *span))
    })
}

type GuardedReach<'p> = (Option<reach::Reached>, Option<Vec<ProtoWrite<'p>>>);

fn guard_and_reach<'p>(
    runs: &[UnitRun<'p, '_>],
    plan: &DecodePlan<'p>,
    (program, scoping, nested_root): (&'p Program<'p>, &Scoping, bool),
    value_map: &mut FxHashMap<Span, JsString>,
) -> GuardedReach<'p> {
    let watched = (!nested_root)
        .then(|| reach::watched(program, scoping, runs))
        .flatten();
    if !reads_prototypes(runs) {
        let reached =
            watched.and_then(|watched| watched.globally_reached((program, scoping), plan, runs));
        return (reached, None);
    }
    let strings = decoded_strings(runs);
    let found = crate::calls::agnostic::guard_writes(
        program,
        scoping,
        (Some(&strings), &plan.machinery_spans()),
        watched.as_ref().map(reach::Watched::watch),
    );
    #[cfg(feature = "refusal-spans")]
    crate::refusal_spans::extend(&found.trail);
    for (span, text) in found.extra {
        value_map.insert(span, JsString::from(text.as_str()));
    }
    let reached = watched
        .zip(found.reach)
        .map(|(watched, span)| watched.reached_at(span, found.bootstrap));
    (reached, Some(found.writes))
}

fn unsafe_reach<'p>(
    runs: &[UnitRun<'p, '_>],
    plan: &DecodePlan<'p>,
    (program, scoping, nested_root): (&'p Program<'p>, &Scoping, bool),
) -> Option<reach::Reached> {
    if nested_root || unsafe_names_trusted() {
        return None;
    }
    reach::watched(program, scoping, runs)?.syntactically_reached((program, scoping), plan, runs)
}

fn decoded_texts(runs: &[UnitRun<'_, '_>]) -> Option<FxHashMap<Span, Rc<str>>> {
    let mut decoded: FxHashMap<Span, Rc<str>> = FxHashMap::default();
    let mut shared: FxHashMap<(usize, usize), Rc<str>> = FxHashMap::default();
    for run in runs.iter().filter(|run| run.request.reliance.is_none()) {
        let Ok(values) = &run.result else {
            continue;
        };
        for (call, value) in run.request.calls.iter().zip(values) {
            if let Some(DecodedValue::Str(text)) = value {
                if let Some(text) = shared_text(text, &mut shared) {
                    decoded.insert(call.span, text);
                }
            }
            if untwist_core::budget::tripped() {
                return None;
            }
        }
    }
    Some(decoded)
}

fn aliased_writes(
    (program, scoping): (&Program<'_>, &Scoping),
    decoded: &FxHashMap<Span, Rc<str>>,
    points_to: bool,
) -> Vec<AliasSite> {
    if points_to {
        return points_to_sites(program, scoping, decoded, &[]);
    }
    alias_sites(
        program,
        &builtin_aliases(program, scoping, decoded.clone()),
        &[],
    )
}

fn shared_text(
    text: &untwist_eval::value::JsString,
    shared: &mut FxHashMap<(usize, usize), Rc<str>>,
) -> Option<Rc<str>> {
    let units = text.units();
    let identity = (units.as_ptr() as usize, units.len());
    if let Some(known) = shared.get(&identity) {
        return Some(known.clone());
    }
    let text: Rc<str> = text.as_string()?.into();
    shared.insert(identity, text.clone());
    Some(text)
}

fn budget_refusal() -> String {
    let hit = untwist_core::budget::hit().unwrap_or(untwist_core::budget::Hit::Memory);
    format!("{}: the run reached its budget", hit.as_str())
}

type AliasKey = (usize, Span);

thread_local! {
    static ALIAS_REFUSED: std::cell::RefCell<FxHashMap<AliasKey, (String, Span)>> =
        std::cell::RefCell::new(FxHashMap::default());
}

pub(crate) fn forget_alias_refusals() {
    ALIAS_REFUSED.with(|refused| drop(std::mem::take(&mut *refused.borrow_mut())));
    crate::proof::forget_points_to_gave_up();
}

#[cfg(feature = "refusal-spans")]
fn recorded_spans() -> u64 {
    crate::refusal_spans::recorded() as u64
}

#[cfg(not(feature = "refusal-spans"))]
fn recorded_spans() -> u64 {
    0
}

fn alias_refusals_digest() -> u64 {
    use std::hash::BuildHasher;
    ALIAS_REFUSED.with(|refused| {
        let refused = refused.borrow();
        let folded = refused.iter().fold(0u64, |folded, entry| {
            folded ^ rustc_hash::FxBuildHasher.hash_one(entry)
        });
        rustc_hash::FxBuildHasher.hash_one((refused.len(), folded))
    })
}

fn verdicts_digest() -> u64 {
    use std::hash::BuildHasher;
    rustc_hash::FxBuildHasher.hash_one((alias_refusals_digest(), quiet_rotations_digest()))
}

fn alias_key(run: &UnitRun<'_, '_>) -> AliasKey {
    (
        run.request.unit,
        run.request.program.string_array.function.span,
    )
}

fn alias_refusals(
    (program, scoping): (&Program<'_>, &Scoping),
    runs: &[UnitRun<'_, '_>],
    points_to: bool,
) -> FxHashMap<usize, (String, Span)> {
    ALIAS_REFUSED.with(|cell| {
        let mut cached = cell.borrow_mut();
        let known = runs.iter().all(|run| cached.contains_key(&alias_key(run)));
        if !known {
            judge_aliases((program, scoping), runs, points_to, &mut cached);
        }
        runs.iter()
            .filter_map(|run| {
                let found = cached.get(&alias_key(run))?;
                Some((run.request.unit, found.clone()))
            })
            .collect()
    })
}

fn judge_aliases(
    (program, scoping): (&Program<'_>, &Scoping),
    runs: &[UnitRun<'_, '_>],
    points_to: bool,
    cached: &mut FxHashMap<AliasKey, (String, Span)>,
) {
    let mut open: Vec<&UnitRun<'_, '_>> = runs
        .iter()
        .filter(|run| !cached.contains_key(&alias_key(run)))
        .collect();
    let Some(decoded) = decoded_texts(runs) else {
        for run in open {
            cached.insert(alias_key(run), (budget_refusal(), Span::default()));
        }
        return;
    };
    let kinds: &[bool] = match (points_to, crate::mutants::alias_scan_dropped()) {
        (true, true) => &[true],
        (true, false) => &[false, true],
        (false, _) => &[false],
    };
    for kind in kinds {
        if open.is_empty() {
            return;
        }
        let sites = aliased_writes((program, scoping), &decoded, *kind);
        open.retain(|run| {
            let refusal = alias_refusal(&sites, &run.request.guard.used, program.source_text);
            let Some(refusal) = refusal else {
                return true;
            };
            cached.insert(alias_key(run), (refusal.message(), refusal.span));
            false
        });
    }
}

fn judge_runs<'p>(
    decoded: &mut Decoded,
    (runs, alias_refused): (Vec<UnitRun<'p, '_>>, &FxHashMap<usize, (String, Span)>),
    plan: &DecodePlan<'p>,
    (program, scoping, nested_root): (&'p Program<'p>, &Scoping, bool),
    (cache, heap): (&mut ScanCache, &mut InputHeap),
    (unsafe_lane, points_to): (bool, bool),
) -> bool {
    let (any_builtin_roots_touched, mut value_map) =
        value_map_for(&runs, plan, program, scoping, cache);
    let (reached, late_writes) =
        guard_and_reach(&runs, plan, (program, scoping, nested_root), &mut value_map);
    let reached = if unsafe_lane {
        unsafe_reach(&runs, plan, (program, scoping, nested_root))
    } else {
        reached
    };
    let late = late_writes.as_deref();
    let (resolved_roots, resolved_span, code_text) = if any_builtin_roots_touched {
        judge_resolved_roots(cache, (program, scoping), (plan, late), &runs, &value_map)
    } else {
        (FxHashSet::default(), None, false)
    };
    let spelled: Vec<bool> = spelled_machinery(&runs)
        .into_iter()
        .zip(&runs)
        .map(|(spelled, run)| spelled && !reach_watch_covers(program, scoping, run, nested_root))
        .collect();
    let (relying, independent): (Vec<_>, Vec<_>) = runs
        .into_iter()
        .zip(spelled)
        .partition(|(run, _)| run.request.reliance.is_some());
    let mut decoding: Vec<usize> = plan
        .requests
        .iter()
        .filter(|request| unsafe_lane && request.calls.is_empty())
        .map(|request| request.unit)
        .collect();
    let watched = !unsafe_lane && !nested_root;
    for (run, spelled) in independent.into_iter().chain(relying) {
        let unit = run.request.unit;
        let deferred = root_array_name(scoping, &run).filter(|_| watched && !spelled);
        let reached = reached.as_ref().filter(|_| !spelled);
        if !nested_root && reach::names_shared(program, scoping, &run) {
            let span = run.request.program.string_array.function.span;
            decoded
                .notes
                .push((notes::STRING_ARRAY_GLOBAL_REACH.to_string(), Some(span)));
            continue;
        }
        let refusal = refused_before_judging(&run, reached, &decoding);
        let speculated = refusal
            .filter(|(note, _)| watched && *note == notes::STRING_ARRAY_GLOBAL_REACH)
            .and_then(|(_, span)| {
                layered::speculate_reached(
                    (program, scoping),
                    run.request,
                    Some((span, latent_keys::Hidden::Unresolved)),
                )
            });
        if let Some((note, span)) = refusal.filter(|_| speculated.is_none()) {
            #[cfg(feature = "refusal-spans")]
            if note == notes::STRING_ARRAY_GLOBAL_REACH {
                crate::refusal_spans::record(|| "GLOBAL_REACH".to_string(), span);
            }
            decoded.notes.push((note.to_string(), Some(span)));
            if let Some((_, _, Some(reason))) =
                reached.filter(|_| note == notes::STRING_ARRAY_GLOBAL_REACH)
            {
                decoded.notes.push((
                    format!("{}: {reason}", notes::WEBPACK_BOOTSTRAP_UNPROVEN),
                    Some(span),
                ));
            }
            continue;
        }
        let alias_refusal = alias_refused.get(&run.request.unit);
        let speculated = match alias_refusal {
            Some(_) if watched => layered::speculate_aliases(
                (program, scoping),
                run.request,
                (speculated.clone(), points_to),
            ),
            _ => speculated,
        };
        if let Some((message, span)) = alias_refusal.filter(|_| speculated.is_none()) {
            decoded.notes.push((message.clone(), Some(*span)));
            continue;
        }
        let judged = (&value_map, &mut *heap, late.unwrap_or_default());
        let request = run.request;
        let mut speculated = speculated;
        let mut waiver = |waive: layered::Waive<'_>, at: Option<Span>| {
            watched
                && layered::speculate_waived(
                    (program, scoping),
                    request,
                    (&mut speculated, at),
                    waive,
                )
        };
        let substituted = decoded.substitutions.len();
        let decoded_unit = judge_unit(
            decoded,
            run,
            spelled,
            &resolved_roots,
            resolved_span,
            judged,
            &mut waiver,
        );
        let untouched = decoded.substitutions.len() == substituted;
        if request.may_run_a_regexp && (decoded_unit || !untouched) {
            note_decoded(Watched::Regexp, &[]);
        }
        if decoded_unit {
            uncalled::record_decoded(request);
            decoding.push(unit);
            if let Some(name) = deferred {
                crate::legacy_reach::verify(name);
            }
        } else if let Some(token) = speculated.as_ref().filter(|_| untouched) {
            crate::legacy_reach::drop_layered(token);
        }
    }
    code_text
}

fn root_array_name<'p>(scoping: &Scoping, run: &UnitRun<'p, '_>) -> Option<&'p str> {
    let (symbol, name) = run.request.guard.symbols.first()?;
    (scoping.symbol_scope_id(*symbol) == scoping.root_scope_id()).then_some(*name)
}

pub struct InlineDecodedStrings {
    memo: Rc<RefCell<RotationMemo>>,
    defer_budget: Cell<u32>,
    refused_by_decode: RefusedByDecode,
    heap: SharedHeap,
    run: skip::RunMark,
    applied: bool,
    spans_recorded: u64,
}

impl Default for InlineDecodedStrings {
    fn default() -> Self {
        Self::sharing(
            Rc::default(),
            RefusedByDecode::default(),
            SharedHeap::default(),
        )
    }
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(InlineDecodedStrings::default())
}

pub fn boxed_with<'a>(
    memo: Rc<RefCell<RotationMemo>>,
    refused_by_decode: RefusedByDecode,
) -> Box<dyn Pass<'a> + 'a> {
    Box::new(InlineDecodedStrings::sharing(
        memo,
        refused_by_decode,
        SharedHeap::default(),
    ))
}

pub(crate) fn boxed_sharing<'a>(
    memo: Rc<RefCell<RotationMemo>>,
    refused_by_decode: RefusedByDecode,
    heap: SharedHeap,
) -> Box<dyn Pass<'a> + 'a> {
    Box::new(InlineDecodedStrings::sharing(memo, refused_by_decode, heap))
}

impl InlineDecodedStrings {
    fn sharing(
        memo: Rc<RefCell<RotationMemo>>,
        refused_by_decode: RefusedByDecode,
        heap: SharedHeap,
    ) -> Self {
        Self {
            memo,
            defer_budget: Cell::new(MAX_DEFER_ROUNDS),
            refused_by_decode,
            heap,
            run: skip::RunMark::default(),
            applied: false,
            spans_recorded: 0,
        }
    }

    fn snapshot(&self) -> skip::Snapshot {
        skip::Snapshot {
            defer_budget: self.defer_budget.get(),
            heap: self.heap.borrow().mark(),
            run: self.run,
            verdicts: verdicts_digest(),
        }
    }

    fn report(decoded: &Decoded, cx: &mut Cx<'_, '_>) {
        for (note, span) in &decoded.notes {
            cx.note(note.clone(), *span);
        }
        if decoded.budget_spent {
            cx.note(notes::DECODE_BUDGET_SPENT, None);
        }
        for (got, want) in &decoded.partial {
            cx.note(notes::decode_partial(*got, *want), None);
        }
        for span in &decoded.errors {
            cx.progress(notes::decode_error(), Some(*span));
        }
        if !decoded.all_strings {
            cx.note(notes::NON_STRING_RESULTS, None);
        }
    }

    fn apply_substitutions<'p>(decoded: &Decoded, program: &mut Program<'p>, cx: &mut Cx<'p, '_>) {
        let wanted = decoded.substitutions.len();
        let mut built: FxHashMap<Span, Expression<'p>> = FxHashMap::default();
        let mut values: FxHashMap<Span, &DecodedValue> = FxHashMap::default();
        for (span, value) in &decoded.substitutions {
            let expression = value
                .as_ref()
                .and_then(|value| Some((value, decoded_expression(value, *span, &*cx)?)));
            let Some((value, expression)) = expression else {
                cx.note(notes::NON_PRIMITIVE_RESULT, Some(*span));
                continue;
            };
            if !built.contains_key(span) {
                built.insert(*span, expression);
                values.insert(*span, value);
            }
        }
        let grouped = {
            let view: &Program<'p> = program;
            group_ternaries(view, built, cx.allocator())
        };
        let mut edits = ExprEdits::new();
        let mut planned = 0usize;
        let mut inserted = 0usize;
        let mut planned_spans = Vec::new();
        for (span, expression) in grouped.built {
            if edits.insert(span, expression) {
                inserted += 1;
                planned_spans.push(span);
            }
        }
        for span in planned_spans.into_iter().chain(grouped.leaves) {
            let Some(value) = values.get(&span) else {
                continue;
            };
            planned += 1;
            crate::decoded_strings::record(span, || match value {
                DecodedValue::Str(text) => Some(text.to_lossy_string()),
                _ => None,
            });
        }
        let applied_edits = edits.apply(program, cx.allocator(), cx.scoping_mut());
        let applied = planned.saturating_sub(inserted - applied_edits);
        cx.changed_by(applied);
        if planned != wanted || applied != planned {
            cx.progress(notes::decoded_call_sites(planned, applied, wanted), None);
        }
    }

    fn apply_unstamp<'p>(&self, decoded: &Decoded, program: &mut Program<'p>, cx: &mut Cx<'p, '_>) {
        self.refused_by_decode
            .borrow_mut()
            .extend(decoded.refused.iter().copied());
        let blocked = unstamp_blocked(&decoded.unstamp, cx.scoping());
        for (symbols, is_blocked) in decoded.unstamp.iter().zip(blocked) {
            if is_blocked {
                cx.note(unstamp_block_note(symbols, cx.scoping()), None);
            } else {
                unstamp_names(program, cx, symbols);
            }
        }
    }
}

impl<'a> Pass<'a> for InlineDecodedStrings {
    fn name(&self) -> &'static str {
        PASS
    }

    fn watch(&self) -> Watch {
        Watch::Program(Facts::DEFER)
    }

    fn carried(&self) -> Carried {
        let fixed = [
            u64::from(untwist_core::budget::tripped()),
            u64::from(self.applied),
            self.spans_recorded,
        ];
        skip::carried(&self.snapshot(), &fixed)
    }

    fn replayed(&self, recorded: (&Carried, &Carried), now: &Carried) -> Option<Carried> {
        skip::replayed(recorded, now)
    }

    fn carry(&mut self, carried: &Carried) {
        let Some(snapshot) = skip::carry(carried) else {
            return;
        };
        self.defer_budget.set(snapshot.defer_budget);
        self.heap.borrow_mut().resume(snapshot.heap);
        untwist_eval::stats::add(snapshot.run.stats);
        self.run = snapshot.run;
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        let normalized = normalize_calls(program, cx);
        cx.changed_by(normalized);
        let unedited = is_unedited(cx);

        let limits = DecodeLimits {
            fuel: UnitFuel::of(cx.opts.fuel, cx.opts.unsafe_transforms),
            defer_budget: &self.defer_budget,
            defer_disabled: cx.defer_disabled(),
            nested_root: cx.opts.nested_root,
            unsafe_lane: cx.opts.unsafe_transforms,
            alias_checks: !cx.opts.rule_disabled(BUILTIN_ALIAS_CHECKS),
            points_to: cx.opts.rule_disabled(BUILTIN_ALIAS_BITS),
        };
        let earlier = untwist_eval::stats::take();
        let spans = recorded_spans();
        let mut heap = self.heap.borrow_mut();
        heap.start_fuel(program.source_text.len(), limits.fuel);
        heap.start(
            program.source_text.len(),
            cx.opts.heap_budget,
            cx.opts.room.as_ref(),
        );
        let started = heap.mark();
        heap.begin_run();
        let (outcome, deferred) = {
            let view: &Program<'_> = program;
            decode_program(
                (view, unedited),
                cx.scoping(),
                limits,
                &mut self.memo.borrow_mut(),
                &mut heap,
                &cx.opts.code_text,
            )
        };
        self.memo.borrow_mut().drop_held_units();
        let stats = untwist_eval::stats::take();
        untwist_eval::stats::add(earlier);
        untwist_eval::stats::add(stats);
        self.run = skip::RunMark {
            started,
            needed: heap.needed(),
            spent: started
                .fuel
                .zip(heap.mark().fuel)
                .map_or(0, |(from, left)| from.saturating_sub(left)),
            stats,
        };
        drop(heap);
        self.spans_recorded = recorded_spans().saturating_sub(spans);
        if deferred {
            cx.defer();
        }
        let decoded = match outcome {
            Outcome::Nothing => return,
            Outcome::Refused => {
                cx.note(notes::MACHINERY_INCOMPLETE, None);
                return;
            }
            Outcome::Decoded(decoded) => decoded,
        };

        self.applied = !decoded.substitutions.is_empty()
            || !decoded.unstamp.is_empty()
            || !decoded.refused.is_empty();
        Self::report(&decoded, cx);
        self.apply_unstamp(&decoded, program, cx);
        Self::apply_substitutions(&decoded, program, cx);
        if crate::write_only::take_sequenced_value() {
            crate::write_only::request_sweep();
        }
    }
}
