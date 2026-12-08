use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;

use super::class_build;
use super::class_facts::{self, Facts};
use super::class_shape::{plain_function, Member, Shapes};
use super::class_strict::strict_neutral;
use super::class_super::{self, parent_of, Parent, SuperPlan};
use super::runtime::{Role, Runtime};
use crate::notes::UNTRANSPILE_CLOSURE_CLASS_KEPT;

const SUPER_NAME: &str = "superClass_";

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

fn declared(id: Option<&BindingIdentifier<'_>>, symbol: SymbolId) -> bool {
    id.and_then(|id| id.symbol_id.get()) == Some(symbol)
}

fn def_of(program: &Program<'_>, symbol: SymbolId) -> Option<Def> {
    program
        .body
        .iter()
        .enumerate()
        .find_map(|(at, statement)| match statement {
            Statement::FunctionDeclaration(function) if declared(function.id.as_ref(), symbol) => {
                Some(Def {
                    at,
                    declarator: None,
                    last: true,
                })
            }
            Statement::VariableDeclaration(declaration)
                if declaration.kind == VariableDeclarationKind::Var =>
            {
                let count = declaration.declarations.len();
                declaration
                    .declarations
                    .iter()
                    .position(|declarator| match &declarator.id {
                        BindingPattern::BindingIdentifier(id) => declared(Some(id), symbol),
                        _ => false,
                    })
                    .map(|index| Def {
                        at,
                        declarator: Some(index),
                        last: index + 1 == count,
                    })
            }
            _ => None,
        })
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
            inherits += usize::from(member == Member::Inherits);
            end += 1;
        }
        let wanted = usize::from(self.parents.contains_key(&symbol));
        (inherits == wanted).then_some(end)
    }

    fn parent_fits(&self, parent: Option<&Parent>, plan: SuperPlan, at: usize) -> bool {
        let Some(Parent::Symbol(parent)) = parent else {
            return true;
        };
        let Some(def) = def_of(self.program, *parent) else {
            return false;
        };
        let Some(function) = function_of(&self.program.body[def.at], def) else {
            return false;
        };
        let returns =
            matches!(plan, SuperPlan::Call { .. }) && class_super::returns_value(function);
        def.at < at && !returns
    }

    fn plan(&self, symbol: SymbolId, construct: Option<&super::runtime::Key>) -> Option<Plan> {
        let scoping = self.shapes.scoping;
        let def = def_of(self.program, symbol)?;
        let ctor = function_of(&self.program.body[def.at], def)?;
        if !constant(symbol, scoping) || !strict_neutral(ctor, scoping) {
            return None;
        }
        let end = self.run_end(symbol, def)?;
        let members_strict = self.program.body[def.at + 1..end]
            .iter()
            .flat_map(member_functions)
            .all(|function| strict_neutral(function, scoping));
        let parent = self.parents.get(&symbol).cloned();
        let super_plan = class_super::plan(
            ctor,
            parent.as_ref(),
            construct,
            self.shapes.runtime,
            scoping,
        )?;
        (members_strict && self.parent_fits(parent.as_ref(), super_plan, def.at)).then_some(Plan {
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

fn hoisting_ok(plan: &Plan, plans: &[Plan], facts: &Facts) -> bool {
    if plan.def.declarator.is_some() {
        return true;
    }
    let declared_class = |symbol: SymbolId| {
        plans
            .iter()
            .any(|other| other.symbol == symbol && other.def.declarator.is_none())
    };
    facts
        .refs
        .iter()
        .filter(|reference| reference.symbol == plan.symbol)
        .all(|reference| {
            reference.at >= plan.def.at
                && reference
                    .inside
                    .is_none_or(|inside| inside == plan.symbol || declared_class(inside))
        })
}

fn calls_fit(plan: &Plan, plans: &[Plan], facts: &Facts) -> bool {
    facts
        .call_sites
        .iter()
        .filter(|(symbol, _)| *symbol == plan.symbol)
        .all(|(_, span)| {
            plans.iter().any(|child| {
                child.parent == Some(Parent::Symbol(plan.symbol))
                    && matches!(child.super_plan, SuperPlan::Call { call, .. } if call == *span)
            })
        })
}

fn keep_fitting(mut plans: Vec<Plan>, facts: &Facts) -> Vec<Plan> {
    loop {
        let before = plans.len();
        let kept: Vec<bool> = plans
            .iter()
            .map(|plan| {
                !facts.called.contains(&plan.symbol)
                    && !facts.proto_written.contains(&plan.symbol)
                    && !facts.listed.contains(&plan.symbol)
                    && hoisting_ok(plan, &plans, facts)
                    && calls_fit(plan, &plans, facts)
            })
            .collect();
        let mut flags = kept.into_iter();
        plans.retain(|_| flags.next().unwrap_or(false));
        if plans.len() == before {
            return plans;
        }
    }
}

pub fn convert<'a>(program: &mut Program<'a>, runtime: &Runtime, cx: &mut Cx<'a, '_>) -> usize {
    let Some(inherits) = runtime.usable(Role::Inherits) else {
        return 0;
    };
    let plans = {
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
        };
        let construct = runtime.usable(Role::Construct);
        let mut ordered: Vec<SymbolId> = candidates.iter().copied().collect();
        ordered.sort_unstable_by_key(|symbol| def_of(program, *symbol).map(|def| def.at));
        let plans: Vec<Plan> = ordered
            .iter()
            .filter_map(|symbol| planner.plan(*symbol, construct))
            .collect();
        let skipped = runtime.trusted_spans().into_iter().collect();
        let facts = class_facts::gather(program, &candidates, &skipped, SUPER_NAME, scoping);
        let plans = if facts.enumerates || facts.super_read {
            Vec::new()
        } else {
            keep_fitting(plans, &facts)
        };
        if plans.len() < candidates.len() {
            cx.note(UNTRANSPILE_CLOSURE_CLASS_KEPT, None);
        }
        plans
    };
    class_build::apply(program, &plans, cx)
}
