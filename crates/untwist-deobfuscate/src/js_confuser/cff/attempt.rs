use oxc_allocator::{CloneIn, GetAllocator};
use oxc_ast::ast::*;
use oxc_ast_visit::VisitMut;
use oxc_semantic::Scoping;
use oxc_span::Span;
use rustc_hash::FxHashSet;
use untwist_core::pass::Cx;
use untwist_core::semantic::build_scoping;

use super::super::refs::{names_observed, unpatched_outside};
use super::super::resolution::{holds, Expected};
use super::super::tamper::strip_unused_lock;
use super::build::{Context, Lifted};
use super::install::Installer;
use super::{Analysis, RELIED_ON};
use crate::calls::agnostic::{global_reach, ReachWatch};

pub(super) enum Kept {
    Final(&'static str),
    Retry(&'static str),
}

const NOT_PLACED: &str = "the recovered code could not be put in place";

struct Installed<'a> {
    program: Program<'a>,
    scoping: Scoping,
    removed: Vec<String>,
}

fn removed_names(scoping: &Scoping, analysis: &Analysis, helpers_gone: bool) -> Vec<String> {
    let name = |s| scoping.symbol_name(s).to_string();
    let mut names: Vec<String> = analysis
        .plans
        .iter()
        .filter(|p| matches!(p.context, Context::Program))
        .map(|p| name(p.syms.main))
        .collect();
    if let (true, Some(helpers)) = (helpers_gone, &analysis.helpers) {
        names.extend(helpers.symbols.iter().map(|s| name(*s)));
    }
    names
}

fn watched_names(scoping: &Scoping, analysis: &Analysis, removed: &[String]) -> Vec<String> {
    let mut names = removed.to_vec();
    let hoisted = analysis
        .plans
        .iter()
        .filter(|p| matches!(p.context, Context::Program))
        .flat_map(|p| &p.block_functions);
    names.extend(hoisted.map(|s| scoping.symbol_name(*s).to_string()));
    if let Some(helpers) = &analysis.helpers {
        for symbol in helpers.symbols.iter().chain(&helpers.noops) {
            let name = scoping.symbol_name(*symbol);
            if !names.iter().any(|n| n == name) {
                names.push(name.to_string());
            }
        }
    }
    names
}

fn reached(trial: &Program<'_>, scoping: &Scoping, names: &[String]) -> bool {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let watch = ReachWatch {
        names: &names,
        props: &names,
        fns: &[],
        observe: true,
    };
    let reach = global_reach(trial, scoping, (None, &[]), watch);
    reach.reach.is_some() || reach.reach_by_code.is_some() || names_observed(&reach)
}

fn unresolved_leftovers(scoping: &Scoping, names: &[String]) -> bool {
    let unresolved = scoping.root_unresolved_references();
    names
        .iter()
        .any(|name| unresolved.contains_key(name.as_str()))
}

fn installer<'b, 'a>(
    (cx, scoping): (&'b Cx<'a, '_>, &'b Scoping),
    analysis: &'b Analysis,
    remove: bool,
    plain: Option<&'b FxHashSet<Span>>,
) -> Option<Installer<'b, 'a>> {
    let helpers = analysis.helpers.as_ref()?;
    Some(Installer {
        builder: cx.ast(),
        alloc: cx.allocator(),
        scoping,
        spans: &analysis.spans,
        plans: &analysis.plans,
        strings: &helpers.strings,
        helper_functions: &helpers.functions,
        helper_data: &helpers.data,
        root: analysis.root.0,
        remove_helpers: remove,
        lifted: match plain {
            Some(_) => Lifted::default(),
            None => Lifted::with_used(analysis.used.clone()),
        },
        expected: Expected::default(),
        skip: &analysis.skip,
        names_observed: !cx.opts.unsafe_transforms,
        failed: false,
        applied: 0,
        plain,
        helper_read: false,
    })
}

fn install<'a>(
    (program, source): Judged<'_, 'a>,
    cx: &Cx<'a, '_>,
    analysis: &Analysis,
    remove: bool,
) -> Result<Installed<'a>, Kept> {
    let mut trial = program.clone_in(cx.allocator());
    let mut installer =
        installer((cx, source), analysis, remove, None).ok_or(Kept::Final(NOT_PLACED))?;
    installer.visit_program(&mut trial);
    if installer.failed || installer.applied != analysis.plans.len() {
        return Err(Kept::Final(NOT_PLACED));
    }
    let gone = remove && !installer.helper_read;
    let mut expected = installer.expected;
    for (reference, declaration) in &installer.lifted.created {
        expected.insert(*reference, Some(*declaration));
    }
    let scoping = build_scoping(&trial).scoping;
    if !holds(&trial, &scoping, &expected) {
        return Err(Kept::Final(
            "a name in the recovered code would bind differently",
        ));
    }
    let removed = removed_names(source, analysis, gone);
    if unresolved_leftovers(&scoping, &removed) {
        return Err(Kept::Retry(
            "code outside the machine still names its helpers",
        ));
    }
    Ok(Installed {
        program: trial,
        scoping,
        removed,
    })
}

pub(super) fn attempt<'a>(
    program: &Program<'a>,
    cx: &Cx<'a, '_>,
    analysis: &Analysis,
    remove: bool,
) -> Result<(Program<'a>, Scoping), Kept> {
    let installed = install((program, cx.scoping()), cx, analysis, remove)?;
    let wrappers: FxHashSet<Span> = analysis
        .plans
        .iter()
        .flat_map(|p| p.wrappers.keys().copied())
        .collect();
    let mut variant = installed.program.clone_in(cx.allocator());
    if let Some(mut plain) = installer((cx, cx.scoping()), analysis, false, Some(&wrappers)) {
        plain.visit_program(&mut variant);
    }
    let variant_scoping = build_scoping(&variant).scoping;
    let trial = (&installed.program, &installed.scoping);
    judge(
        cx,
        analysis,
        (trial, (&variant, &variant_scoping)),
        &installed.removed,
    )?;
    Ok((installed.program, installed.scoping))
}

type Judged<'p, 'a> = (&'p Program<'a>, &'p Scoping);

fn judge(
    cx: &Cx<'_, '_>,
    analysis: &Analysis,
    (trial, variant): (Judged<'_, '_>, Judged<'_, '_>),
    removed: &[String],
) -> Result<(), Kept> {
    let intact = |(p, sc): Judged<'_, '_>| unpatched_outside(p, sc, &RELIED_ON, &[]);
    if !cx.opts.unsafe_transforms && !intact(trial) && !intact(variant) {
        return Err(Kept::Final("the program may replace a standard built-in the machine uses (Array, String, Symbol, Object)"));
    }
    if cx.opts.unsafe_transforms {
        return Ok(());
    }
    let watched = watched_names(cx.scoping(), analysis, removed);
    let reach = |(p, sc): Judged<'_, '_>| reached(p, sc, &watched);
    let packed = analysis.root.1;
    if !packed && !watched.is_empty() && reach(trial) && reach(variant) {
        return Err(Kept::Retry(
            "code may reach or observe its helpers through the global object or code text",
        ));
    }
    Ok(())
}

const NESTED_LEVELS: usize = 8;

fn next_level<'a>(
    cx: &Cx<'a, '_>,
    level: &Installed<'a>,
    watched: &mut Vec<String>,
) -> Option<Option<(Installed<'a>, usize)>> {
    let analysis = super::analyse(&level.program, &level.scoping, cx.opts.nested_root);
    if analysis.plans.is_empty() || analysis.helpers.is_none() || analysis.root.1 {
        return Some(None);
    }
    let judged = (&level.program, &level.scoping);
    let installed = match install(judged, cx, &analysis, analysis.remove_helpers) {
        Err(Kept::Retry(_)) if analysis.remove_helpers => install(judged, cx, &analysis, false),
        other => other,
    }
    .ok()?;
    watched.extend(watched_names(&level.scoping, &analysis, &installed.removed));
    Some(Some((installed, analysis.plans.len())))
}

pub(super) struct Nested<'a> {
    pub(super) program: Program<'a>,
    pub(super) scoping: Scoping,
    pub(super) undone: usize,
    pub(super) stripped: usize,
}

pub(super) fn nested<'a>(
    program: &Program<'a>,
    cx: &Cx<'a, '_>,
    analysis: &Analysis,
) -> Option<Nested<'a>> {
    if analysis.root.1 {
        return None;
    }
    let mut level = install((program, cx.scoping()), cx, analysis, false).ok()?;
    let mut watched = watched_names(cx.scoping(), analysis, &level.removed);
    let mut undone = analysis.plans.len();
    for _ in 0..NESTED_LEVELS {
        let Some((next, plans)) = next_level(cx, &level, &mut watched)? else {
            break;
        };
        undone += plans;
        level = next;
    }
    let mut program = level.program;
    let (stripped, checkers) =
        strip_unused_lock(&mut program, &level.scoping, cx.opts.nested_root)?;
    let scoping = match stripped == 0 {
        true => level.scoping,
        false => build_scoping(&program).scoping,
    };
    watched.extend(checkers);
    let intact = unpatched_outside(&program, &scoping, &RELIED_ON, &[]);
    let reach = !watched.is_empty() && reached(&program, &scoping, &watched);
    (intact && !reach).then_some(Nested {
        program,
        scoping,
        undone,
        stripped,
    })
}
