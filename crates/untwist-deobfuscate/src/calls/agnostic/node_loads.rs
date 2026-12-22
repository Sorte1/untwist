use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_span::GetSpan;
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::prop::targeted_member;

use super::bind::Bindings;
use super::bootstrap::{key_name, Resolve};
use super::node_builtins::{loaded_call, Builtin, Export};
use super::sites::span_key;

const EXPORTS: &str = "exports";
const LOADER: &str = "require";

#[derive(Clone, Copy)]
enum LoadUse<'a> {
    Bound(SymbolId),
    Member(&'a MemberExpression<'a>, bool),
    Exported(&'a MemberExpression<'a>),
    Loose,
}

#[derive(Clone, Copy)]
struct Load<'a> {
    call: &'a CallExpression<'a>,
    used: LoadUse<'a>,
}

#[derive(Default)]
pub(super) struct Placement<'a> {
    placed: FxHashMap<u32, LoadUse<'a>>,
    loads: Vec<Load<'a>>,
}

fn call_of<'a>(expr: &'a Expression<'a>) -> Option<&'a CallExpression<'a>> {
    match expr.without_parentheses() {
        Expression::CallExpression(call) => Some(call),
        _ => None,
    }
}

impl<'a> Placement<'a> {
    fn place(
        &mut self,
        expr: &'a Expression<'a>,
        used: LoadUse<'a>,
        shaped: &impl Fn(&CallExpression<'a>) -> bool,
    ) {
        if let Some(call) = call_of(expr).filter(|call| shaped(call)) {
            self.placed.entry(call.span.start).or_insert(used);
        }
    }

    pub(super) fn declarator(
        &mut self,
        it: &'a VariableDeclarator<'a>,
        shaped: &impl Fn(&CallExpression<'a>) -> bool,
    ) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            if let Some(symbol) = id.symbol_id.get() {
                self.place(init, LoadUse::Bound(symbol), shaped);
            }
        }
    }

    pub(super) fn assignment(
        &mut self,
        it: &'a AssignmentExpression<'a>,
        shaped: &impl Fn(&CallExpression<'a>) -> bool,
    ) {
        if it.operator != AssignmentOperator::Assign {
            return;
        }
        if let Some(member) = it.left.as_member_expression() {
            self.place(&it.right, LoadUse::Exported(member), shaped);
        }
    }

    pub(super) fn target(
        &mut self,
        member: &'a MemberExpression<'a>,
        shaped: &impl Fn(&CallExpression<'a>) -> bool,
    ) {
        self.place(member.object(), LoadUse::Loose, shaped);
    }

    pub(super) fn deleted(
        &mut self,
        it: &'a UnaryExpression<'a>,
        shaped: &impl Fn(&CallExpression<'a>) -> bool,
    ) {
        if it.operator == UnaryOperator::Delete {
            if let Some(member) = targeted_member(&it.argument) {
                self.target(member, shaped);
            }
        }
    }

    pub(super) fn member(
        &mut self,
        it: &'a MemberExpression<'a>,
        shaped: &impl Fn(&CallExpression<'a>) -> bool,
    ) {
        self.place(it.object(), LoadUse::Member(it, false), shaped);
    }

    pub(super) fn call(
        &mut self,
        it: &'a CallExpression<'a>,
        shaped: &impl Fn(&CallExpression<'a>) -> bool,
    ) -> bool {
        if let Some(member) = it.callee.without_parentheses().as_member_expression() {
            let used = if it.optional || member.optional() {
                LoadUse::Loose
            } else {
                LoadUse::Member(member, true)
            };
            self.place(member.object(), used, shaped);
        }
        if !shaped(it) {
            return false;
        }
        let used = self.placed.remove(&it.span.start).unwrap_or(LoadUse::Loose);
        self.loads.push(Load { call: it, used });
        true
    }
}

pub(super) fn loader_shaped(call: &CallExpression<'_>, unbound: bool) -> bool {
    unbound
        && !call.optional
        && call.arguments.len() == 1
        && matches!(call.callee.without_parentheses(), Expression::Identifier(id) if id.name == LOADER)
}

struct BundledScan<'s, 'a> {
    bundled: &'s FxHashMap<u64, Builtin>,
    placement: Placement<'a>,
}

impl<'s, 'a> BundledScan<'s, 'a> {
    fn shaped(&self) -> impl Fn(&CallExpression<'a>) -> bool + 's {
        let bundled = self.bundled;
        move |call: &CallExpression<'a>| bundled.contains_key(&span_key(call.span))
    }
}

impl<'a> VisitJs<'a> for BundledScan<'_, 'a> {
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        let shaped = self.shaped();
        self.placement.declarator(self.alloc(it), &shaped);
        walk_js::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        let shaped = self.shaped();
        self.placement.assignment(self.alloc(it), &shaped);
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let Some(member) = self.alloc(it).as_member_expression() {
            let shaped = self.shaped();
            self.placement.target(member, &shaped);
        }
        walk_js::walk_simple_assignment_target(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        let shaped = self.shaped();
        self.placement.deleted(self.alloc(it), &shaped);
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        let shaped = self.shaped();
        self.placement.member(self.alloc(it), &shaped);
        walk_js::walk_member_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let shaped = self.shaped();
        self.placement.call(self.alloc(it), &shaped);
        walk_js::walk_call_expression(self, it);
    }
}

impl<'a> Bindings<'_, 'a> {
    fn listed_member(
        &self,
        builtin: Builtin,
        member: &MemberExpression<'_>,
        resolve: Resolve<'_>,
    ) -> bool {
        let Some(key) = key_name(member, resolve) else {
            return false;
        };
        match builtin.export(&key) {
            Some(Export::Primitive) => true,
            Some(_) => self.calls_member(member),
            None => false,
        }
    }

    fn sealed_module(&self, symbol: SymbolId, builtin: Builtin, resolve: Resolve<'_>) -> bool {
        let Some(defs) = self.defs.get(symbol) else {
            return false;
        };
        let sealed = !defs.opaque
            && !defs.mutated
            && !defs.escapes
            && !defs.fields_written
            && !defs.prototype_set
            && !defs.callable
            && defs.writes.is_empty()
            && defs.inits.len() == 1
            && defs.callee_refs == 0
            && defs.new_refs == 0
            && self.stable.holds(symbol);
        sealed
            && self.accessed.get(&symbol).is_none_or(|members| {
                members
                    .iter()
                    .all(|member| self.listed_member(builtin, member, resolve))
            })
    }

    fn load_contained(
        &self,
        load: &Load<'_>,
        builtin: Builtin,
        (resolve, bundled_ok): (Resolve<'_>, bool),
    ) -> bool {
        match load.used {
            LoadUse::Bound(symbol) => self.sealed_module(symbol, builtin, resolve),
            LoadUse::Member(member, called) => key_name(member, resolve)
                .and_then(|key| builtin.export(&key))
                .is_some_and(|export| called || export == Export::Primitive),
            LoadUse::Exported(member) => {
                bundled_ok
                    && key_name(member, resolve).as_deref() == Some(EXPORTS)
                    && self.is_external_load(load.call.span)
            }
            LoadUse::Loose => false,
        }
    }

    pub(super) fn settle_loads(&mut self, program: &'a Program<'a>, resolve: Resolve<'_>) {
        let loads = std::mem::take(&mut self.placement.loads);
        if loads.is_empty() {
            return;
        }
        let real = self.loader_is_real();
        let exported = loads
            .iter()
            .any(|load| matches!(load.used, LoadUse::Exported(_)));
        let bundled_ok = real && exported && self.bundled_contained(program, resolve);
        let judged: Vec<(&Load<'_>, Option<Builtin>, bool)> = loads
            .iter()
            .map(|load| {
                let builtin = loaded_call(self.scoping(), resolve, load.call).filter(|_| real);
                let kept = builtin.is_some_and(|builtin| {
                    self.load_contained(load, builtin, (resolve, bundled_ok))
                });
                (load, builtin, kept)
            })
            .collect();
        let leaky: Vec<Builtin> = judged
            .iter()
            .filter(|(_, _, kept)| !kept)
            .filter_map(|(_, builtin, _)| *builtin)
            .collect();
        let sealed =
            |builtin: Option<Builtin>| builtin.is_some_and(|found| !leaky.contains(&found));
        let mut contained = FxHashSet::default();
        for (load, builtin, kept) in &judged {
            if *kept && sealed(*builtin) {
                contained.insert(span_key(load.call.span));
            } else {
                self.sources.note(
                    load.call.callee.span(),
                    "a free name that may be a host global",
                );
            }
        }
        let trusted = if self.global_source() {
            Vec::new()
        } else {
            judged
                .iter()
                .filter_map(|(_, builtin, _)| *builtin)
                .filter(|builtin| !leaky.contains(builtin))
                .collect()
        };
        self.keep_contained_loads(contained, trusted);
    }

    fn bundled_contained(&self, program: &'a Program<'a>, resolve: Resolve<'_>) -> bool {
        let bundled = self.bundled_builtins();
        if bundled.is_empty() {
            return false;
        }
        let mut scan = BundledScan {
            bundled,
            placement: Placement::default(),
        };
        scan.visit_program(program);
        let loads = scan.placement.loads;
        let seen: FxHashSet<u64> = loads.iter().map(|load| span_key(load.call.span)).collect();
        seen.len() == bundled.len()
            && loads.iter().all(|load| {
                bundled
                    .get(&span_key(load.call.span))
                    .is_some_and(|builtin| self.load_contained(load, *builtin, (resolve, false)))
            })
    }
}
