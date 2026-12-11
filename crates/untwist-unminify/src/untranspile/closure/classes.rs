use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;

use super::class_build;
use super::class_facts::{self, Facts, Ref};
use super::class_inlined;
use super::class_shape::{plain_function, Member, Names, Shapes};
use super::class_strict::strict_neutral;
use super::class_super::{self, parent_of, Parent, SuperPlan};
use super::class_unlink;
use super::global::is_site;
use super::runtime::{Role, Runtime};
use crate::notes::UNTRANSPILE_CLOSURE_CLASS_KEPT;

pub const SUPER_NAME: &str = "superClass_";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Def {
    pub at: usize,
    pub declarator: Option<usize>,
    pub last: bool,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub symbol: SymbolId,
    pub def: Def,
    pub end: usize,
    pub parent: Option<Parent>,
    pub super_plan: SuperPlan,
}

fn function_of<'k, 'a>(statement: &'k Statement<'a>, def: Def) -> Option<&'k Function<'a>> {
    match (statement, def.declarator) {
        (Statement::FunctionDeclaration(function), None) => {
            (!function.generator && !function.r#async && function.body.is_some())
                .then_some(function)
        }
        (Statement::VariableDeclaration(declaration), Some(index)) => {
            plain_function(declaration.declarations.get(index)?.init.as_ref()?)
        }
        _ => None,
    }
}

fn defs_in(statement: &Statement<'_>, at: usize) -> Vec<(SymbolId, Def)> {
    match statement {
        Statement::FunctionDeclaration(function) => function
            .id
            .as_ref()
            .and_then(|id| id.symbol_id.get())
            .map(|symbol| {
                (
                    symbol,
                    Def {
                        at,
                        declarator: None,
                        last: true,
                    },
                )
            })
            .into_iter()
            .collect(),
        Statement::VariableDeclaration(declaration)
            if declaration.kind == VariableDeclarationKind::Var =>
        {
            let count = declaration.declarations.len();
            declaration
                .declarations
                .iter()
                .enumerate()
                .filter_map(|(index, declarator)| match &declarator.id {
                    BindingPattern::BindingIdentifier(id) => id.symbol_id.get().map(|symbol| {
                        (
                            symbol,
                            Def {
                                at,
                                declarator: Some(index),
                                last: index + 1 == count,
                            },
                        )
                    }),
                    _ => None,
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

fn defs_of(program: &Program<'_>) -> FxHashMap<SymbolId, Def> {
    let mut defs = FxHashMap::default();
    for (at, statement) in program.body.iter().enumerate() {
        for (symbol, def) in defs_in(statement, at) {
            defs.entry(symbol).or_insert(def);
        }
    }
    defs
}

fn constant(symbol: SymbolId, scoping: &Scoping) -> bool {
    scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
        && scoping.symbol_redeclarations(symbol).is_empty()
        && !scoping
            .get_resolved_references(symbol)
            .any(|reference| reference.is_write())
}

fn member_functions<'k, 'a>(statement: &'k Statement<'a>) -> Vec<&'k Function<'a>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return Vec::new();
    };
    match statement.expression.without_parentheses() {
        Expression::AssignmentExpression(assign) => {
            plain_function(&assign.right).into_iter().collect()
        }
        Expression::CallExpression(call) => call
            .arguments
            .iter()
            .filter_map(|argument| match argument {
                Argument::ObjectExpression(map) => Some(map),
                _ => None,
            })
            .flat_map(|map| map.properties.iter())
            .filter_map(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) => Some(&property.value),
                ObjectPropertyKind::SpreadProperty(_) => None,
            })
            .filter_map(|value| match value.without_parentheses() {
                Expression::ObjectExpression(descriptor) => Some(descriptor),
                _ => None,
            })
            .flat_map(|descriptor| descriptor.properties.iter())
            .filter_map(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) => plain_function(&property.value),
                ObjectPropertyKind::SpreadProperty(_) => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

struct Planner<'p, 'a, 'r, 's> {
    program: &'p Program<'a>,
    shapes: Shapes<'r, 's>,
    parents: FxHashMap<SymbolId, Parent>,
    defs: FxHashMap<SymbolId, Def>,
}

impl Planner<'_, '_, '_, '_> {
    fn run_end(&self, symbol: SymbolId, def: Def) -> Option<usize> {
        if !def.last {
            return Some(def.at + 1);
        }
        let body = &self.program.body;
        let mut end = def.at + 1;
        let mut inherits = 0;
        while let Some(member) = body.get(end).and_then(|it| self.shapes.member(it, symbol)) {
            if member == Member::Inherits && end != def.at + 1 {
                return None;
            }
            inherits += usize::from(member == Member::Inherits);
            end += 1;
        }
        let wanted = usize::from(self.parents.contains_key(&symbol));
        (inherits == wanted).then_some(end)
    }

    fn names(&self, symbol: SymbolId) -> Option<Names> {
        let def = *self.defs.get(&symbol)?;
        let end = self.run_end(symbol, def)?;
        let mut names = Names::default();
        for statement in &self.program.body[def.at + 1..end] {
            if let Some(member) = self.shapes.member(statement, symbol) {
                self.shapes.note_names(statement, member, &mut names);
            }
        }
        Some(names)
    }

    fn names_fit(&self, symbol: SymbolId, parent: Option<&Parent>) -> bool {
        let Some(own) = self.names(symbol) else {
            return false;
        };
        if own.clash(&own.accessors) {
            return false;
        }
        match parent {
            Some(Parent::Symbol(parent)) => self
                .names(*parent)
                .is_none_or(|inherited| !own.clash(&inherited.accessors)),
            _ => true,
        }
    }

    fn parent_fits(&self, parent: Option<&Parent>, plan: SuperPlan, at: usize) -> bool {
        let Some(Parent::Symbol(parent)) = parent else {
            return true;
        };
        if !constant(*parent, self.shapes.scoping) {
            return false;
        }
        let Some(&def) = self.defs.get(parent) else {
            return false;
        };
        let Some(function) = function_of(&self.program.body[def.at], def) else {
            return false;
        };
        let returns =
            matches!(plan, SuperPlan::Call { .. }) && class_super::returns_value(function);
        def.at < at && !returns
    }

    fn inlined(&self, ctor: &Function<'_>, parent: Option<&Parent>) -> Option<SuperPlan> {
        let Some(Parent::Symbol(parent)) = parent else {
            return None;
        };
        let def = *self.defs.get(parent)?;
        let parent = function_of(&self.program.body[def.at], def)?;
        if class_super::returns_value(ctor) {
            return None;
        }
        class_inlined::forwarded(ctor, parent, self.shapes.scoping).map(SuperPlan::Inlined)
    }

    fn plan(&self, symbol: SymbolId, construct: Option<&super::runtime::Key>) -> Option<Plan> {
        let scoping = self.shapes.scoping;
        let def = *self.defs.get(&symbol)?;
        let ctor = function_of(&self.program.body[def.at], def)?;
        let runtime = self.shapes.runtime;
        let forwards = |callee: &Expression<'_>| {
            construct.is_some_and(|key| is_site(callee, key, runtime, scoping))
        };
        let renamed = def.declarator.is_some() && ctor.id.is_some();
        if renamed || !constant(symbol, scoping) || !strict_neutral(ctor, scoping, &forwards) {
            return None;
        }
        let end = self.run_end(symbol, def)?;
        let members_strict = self.program.body[def.at + 1..end]
            .iter()
            .flat_map(member_functions)
            .all(|function| strict_neutral(function, scoping, &forwards));
        let parent = self.parents.get(&symbol).cloned();
        let super_plan = class_super::plan(
            ctor,
            parent.as_ref(),
            construct,
            self.shapes.runtime,
            scoping,
        )
        .or_else(|| self.inlined(ctor, parent.as_ref()))?;
        let fits = members_strict
            && self.parent_fits(parent.as_ref(), super_plan, def.at)
            && self.names_fit(symbol, parent.as_ref());
        fits.then_some(Plan {
            symbol,
            def,
            end,
            parent,
            super_plan,
        })
    }
}

fn links(program: &Program<'_>, shapes: &Shapes<'_, '_>) -> FxHashMap<SymbolId, Parent> {
    let mut parents = FxHashMap::default();
    for statement in &program.body {
        let Some((child, parent)) = shapes.inherits_call(statement) else {
            continue;
        };
        let Some(Parent::Symbol(child)) = parent_of(child, shapes.scoping) else {
            continue;
        };
        if let Some(parent) = parent_of(parent, shapes.scoping) {
            parents.insert(child, parent);
        }
    }
    parents
}

struct Index<'f> {
    refs: FxHashMap<SymbolId, Vec<&'f Ref>>,
    readers: FxHashMap<SymbolId, Vec<SymbolId>>,
    calls: FxHashMap<SymbolId, Vec<Span>>,
    children: FxHashMap<SymbolId, Vec<usize>>,
    slots: FxHashMap<SymbolId, usize>,
}

impl<'f> Index<'f> {
    fn new(plans: &[Plan], facts: &'f Facts) -> Self {
        let mut index = Index {
            refs: FxHashMap::default(),
            readers: FxHashMap::default(),
            calls: FxHashMap::default(),
            children: FxHashMap::default(),
            slots: plans
                .iter()
                .enumerate()
                .map(|(slot, plan)| (plan.symbol, slot))
                .collect(),
        };
        for reference in &facts.refs {
            index
                .refs
                .entry(reference.symbol)
                .or_default()
                .push(reference);
            if let Some(inside) = reference
                .inside
                .filter(|inside| *inside != reference.symbol)
            {
                index
                    .readers
                    .entry(inside)
                    .or_default()
                    .push(reference.symbol);
            }
        }
        for (symbol, span) in &facts.call_sites {
            index.calls.entry(*symbol).or_default().push(*span);
        }
        for (slot, plan) in plans.iter().enumerate() {
            if let Some(Parent::Symbol(parent)) = &plan.parent {
                index.children.entry(*parent).or_default().push(slot);
            }
        }
        index
    }

    fn alive(&self, symbol: SymbolId, alive: &[bool]) -> Option<usize> {
        let slot = *self.slots.get(&symbol)?;
        (alive.get(slot) == Some(&true)).then_some(slot)
    }

    fn hoisting_ok(&self, plan: &Plan, plans: &[Plan], alive: &[bool]) -> bool {
        if plan.def.declarator.is_some() {
            return true;
        }
        let declared_class = |symbol: SymbolId| {
            self.alive(symbol, alive)
                .is_some_and(|slot| plans[slot].def.declarator.is_none())
        };
        self.refs.get(&plan.symbol).is_none_or(|refs| {
            refs.iter().all(|reference| {
                reference.at >= plan.def.at
                    && reference
                        .inside
                        .is_none_or(|inside| inside == plan.symbol || declared_class(inside))
            })
        })
    }

    fn calls_fit(&self, plan: &Plan, plans: &[Plan], alive: &[bool]) -> bool {
        let children = self
            .children
            .get(&plan.symbol)
            .map_or(&[][..], Vec::as_slice);
        self.calls.get(&plan.symbol).is_none_or(|spans| {
            spans.iter().all(|span| {
                children.iter().any(|slot| {
                    alive[*slot]
                        && matches!(plans[*slot].super_plan, SuperPlan::Call { call, .. } if call == *span)
                })
            })
        })
    }

    fn affected(&self, plan: &Plan) -> Vec<usize> {
        let readers = self.readers.get(&plan.symbol).into_iter().flatten();
        let parent = match &plan.parent {
            Some(Parent::Symbol(parent)) => Some(parent),
            _ => None,
        };
        readers
            .chain(parent)
            .filter_map(|symbol| self.slots.get(symbol).copied())
            .collect()
    }
}

fn keep_fitting(plans: Vec<Plan>, facts: &Facts) -> Vec<Plan> {
    let index = Index::new(&plans, facts);
    let mut alive: Vec<bool> = plans
        .iter()
        .map(|plan| {
            !facts.called.contains(&plan.symbol)
                && !facts.proto_written.contains(&plan.symbol)
                && !matches!(&plan.parent, Some(Parent::Symbol(parent)) if facts.proto_written.contains(parent))
                && !facts.listed.contains(&plan.symbol)
        })
        .collect();
    let mut work: Vec<usize> = (0..plans.len()).collect();
    while let Some(slot) = work.pop() {
        let plan = &plans[slot];
        let fits = !alive[slot]
            || index.hoisting_ok(plan, &plans, &alive) && index.calls_fit(plan, &plans, &alive);
        if !fits {
            alive[slot] = false;
            work.extend(index.affected(plan));
        }
    }
    let mut flags = alive.into_iter();
    plans
        .into_iter()
        .filter(|_| flags.next().unwrap_or(false))
        .collect()
}

pub fn convert<'a>(
    program: &mut Program<'a>,
    runtime: &Runtime,
    super_name: &str,
    cx: &mut Cx<'a, '_>,
) -> usize {
    let Some(inherits) = runtime.usable(Role::Inherits) else {
        return 0;
    };
    let (plans, links, candidates) = {
        let scoping = cx.scoping();
        let shapes = Shapes {
            runtime,
            inherits,
            global: runtime.usable(Role::Global),
            scoping,
        };
        let parents = links(program, &shapes);
        if parents.is_empty() {
            return 0;
        }
        let candidates: FxHashSet<SymbolId> = parents
            .iter()
            .flat_map(|(child, parent)| {
                let parent = match parent {
                    Parent::Symbol(symbol) => Some(*symbol),
                    Parent::Global(_) => None,
                };
                std::iter::once(*child).chain(parent)
            })
            .collect();
        let planner = Planner {
            program,
            shapes,
            parents,
            defs: defs_of(program),
        };
        let construct = runtime.usable(Role::Construct);
        let mut ordered: Vec<SymbolId> = candidates.iter().copied().collect();
        ordered.sort_unstable_by_key(|symbol| planner.defs.get(symbol).map(|def| def.at));
        let plans: Vec<Plan> = ordered
            .iter()
            .filter_map(|symbol| planner.plan(*symbol, construct))
            .collect();
        let skipped = runtime.trusted_spans().into_iter().collect();
        let facts = class_facts::gather(program, &candidates, &skipped, super_name, scoping);
        let plans = if facts.enumerates || facts.super_read {
            Vec::new()
        } else {
            keep_fitting(plans, &facts)
        };
        let converted = plans.iter().map(|plan| plan.symbol).collect();
        let links = class_unlink::kept_links(program, &planner.shapes, &converted, super_name);
        (plans, links, candidates.len())
    };
    if plans.len() < candidates {
        cx.note(UNTRANSPILE_CLOSURE_CLASS_KEPT, None);
    }
    class_build::apply(program, &plans, cx) + class_unlink::apply(program, &links, super_name, cx)
}
