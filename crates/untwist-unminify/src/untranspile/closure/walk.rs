use oxc_ast::ast::*;
use oxc_ast_visit::VisitJs;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::prop::through_chain;

use super::super::fingerprint::Printer;
use super::chain::{member_path, path_of, resolves_to};
use super::global::is_site;
use super::iterate::{applied_helper, apply_site, helper_callees, spread_site, Roles};
use super::loops::{is_member, plan_at, Plan};
use super::runtime::{Key, Runtime};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Uses,
    Values,
    Collect,
    Symbols,
    Sites,
}

pub struct Walk<'r, 's> {
    mode: Mode,
    pub(crate) scoping: &'s Scoping,
    root: Option<SymbolId>,
    roles: Option<&'r Roles<'r>>,
    depth: u32,
    pub reads: Vec<String>,
    pub writes: Vec<String>,
    pub counted: usize,
    pub dirty: bool,
    pub values: Vec<Span>,
    pub other: usize,
    pub captured: bool,
    pub plans: Vec<Plan>,
    pub spreads: FxHashSet<Span>,
    pub found: FxHashSet<SymbolId>,
    pub removed: Vec<Span>,
    skip: Option<&'r FxHashSet<Span>>,
    site: Option<(&'r Key, &'r Runtime)>,
}

impl<'r, 's> Walk<'r, 's> {
    fn new(
        mode: Mode,
        scoping: &'s Scoping,
        root: Option<SymbolId>,
        roles: Option<&'r Roles<'r>>,
    ) -> Self {
        Self {
            mode,
            scoping,
            root,
            roles,
            depth: 0,
            reads: Vec::new(),
            writes: Vec::new(),
            counted: 0,
            dirty: false,
            values: Vec::new(),
            other: 0,
            captured: false,
            plans: Vec::new(),
            spreads: FxHashSet::default(),
            found: FxHashSet::default(),
            removed: Vec::new(),
            skip: None,
            site: None,
        }
    }

    pub fn sites(key: &'r Key, runtime: &'r Runtime, scoping: &'s Scoping) -> Self {
        let mut walk = Self::new(Mode::Sites, scoping, None, None);
        walk.site = Some((key, runtime));
        walk
    }

    pub fn skipping(mut self, skip: &'r FxHashSet<Span>) -> Self {
        self.skip = Some(skip);
        self
    }

    fn skipped(&self, span: Span) -> bool {
        self.skip.is_some_and(|skip| skip.contains(&span))
    }

    fn chain_skipped(&self, it: &Expression<'_>) -> bool {
        let mut current = it.without_parentheses();
        loop {
            if self.skipped(current.span()) {
                return true;
            }
            match current {
                Expression::StaticMemberExpression(member) => {
                    current = member.object.without_parentheses();
                }
                _ => return false,
            }
        }
    }

    pub fn uses(root: SymbolId, scoping: &'s Scoping) -> Self {
        Self::new(Mode::Uses, scoping, Some(root), None)
    }

    pub fn values(key: SymbolId, scoping: &'s Scoping) -> Self {
        Self::new(Mode::Values, scoping, Some(key), None)
    }

    pub fn collect(roles: &'r Roles<'r>, scoping: &'s Scoping) -> Self {
        Self::new(Mode::Collect, scoping, None, Some(roles))
    }

    pub fn symbols(scoping: &'s Scoping) -> Self {
        Self::new(Mode::Symbols, scoping, None, None)
    }

    pub fn visit_statement(&mut self, it: &Statement<'_>) {
        Printer::walker(self).visit_statement(it);
    }

    pub fn visit_expression(&mut self, it: &Expression<'_>) {
        Printer::walker(self).visit_expression(it);
    }

    pub fn visit_function(&mut self, it: &Function<'_>, flags: ScopeFlags) {
        Printer::walker(self).visit_function(it, flags);
    }

    pub fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'_>) {
        Printer::walker(self).visit_variable_declarator(it);
    }

    fn root(&self) -> SymbolId {
        self.root.unwrap_or(SymbolId::new(0))
    }

    fn target_path(&self, target: &SimpleAssignmentTarget<'_>) -> Option<String> {
        match target {
            SimpleAssignmentTarget::StaticMemberExpression(member) => {
                member_path(member, self.root(), self.scoping)
            }
            SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                let path = path_of(&member.object, self.root(), self.scoping)?;
                Some(format!("{path}.*"))
            }
            _ => None,
        }
    }

    fn written(&mut self, it: &AssignmentExpression<'_>) -> bool {
        let Some(target) = it.left.as_simple_assignment_target() else {
            return false;
        };
        let Some(path) = self.target_path(target) else {
            return false;
        };
        if it.operator != AssignmentOperator::Assign {
            self.dirty = true;
        }
        self.writes.push(path);
        self.counted += 1;
        true
    }

    fn list(&mut self, statements: &[Statement<'_>]) {
        let Some(roles) = self.roles else {
            return;
        };
        for at in 0..statements.len() {
            if let Some(plan) = plan_at(statements, at, roles, self.scoping) {
                self.plans.push(plan);
            }
        }
    }

    fn read_seen(&mut self, it: &Expression<'_>) -> bool {
        match self.mode {
            Mode::Uses => match path_of(it, self.root(), self.scoping) {
                Some(_) if self.chain_skipped(it) => true,
                Some(path) => {
                    self.reads.push(path);
                    self.counted += 1;
                    true
                }
                None => false,
            },
            Mode::Values if is_member(it, self.root(), "value", self.scoping) => {
                self.values.push(it.span());
                self.captured |= self.depth > 0;
                true
            }
            Mode::Sites => {
                let found = self
                    .site
                    .is_some_and(|(key, runtime)| is_site(it, key, runtime, self.scoping));
                if found {
                    self.values.push(it.span());
                }
                found
            }
            _ => false,
        }
    }
}

fn state<'p, 'r, 's>(printer: &'p mut Printer<'s, '_, 'r>) -> Option<&'p mut Walk<'r, 's>> {
    printer.walk.as_deref_mut()
}

pub(crate) fn expression(printer: &mut Printer<'_, '_, '_>, it: &Expression<'_>) -> bool {
    state(printer).is_some_and(|walk| walk.read_seen(it))
}

pub(crate) fn assignment(printer: &mut Printer<'_, '_, '_>, it: &AssignmentExpression<'_>) -> bool {
    let written = state(printer).is_some_and(|walk| walk.mode == Mode::Uses && walk.written(it));
    if !written {
        return false;
    }
    if let Some(SimpleAssignmentTarget::ComputedMemberExpression(member)) =
        it.left.as_simple_assignment_target()
    {
        printer.visit_expression(&member.expression);
    }
    printer.visit_expression(&it.right);
    true
}

fn deletes_in_path(argument: &Expression<'_>, walk: &Walk<'_, '_>) -> bool {
    let mut current = through_chain(argument);
    loop {
        if path_of(current, walk.root(), walk.scoping).is_some() {
            return true;
        }
        current = match current {
            Expression::StaticMemberExpression(member) => through_chain(&member.object),
            Expression::ComputedMemberExpression(member) => through_chain(&member.object),
            _ => return false,
        };
    }
}

pub(crate) fn unary(printer: &mut Printer<'_, '_, '_>, it: &UnaryExpression<'_>) {
    if let Some(walk) = state(printer) {
        if walk.mode == Mode::Uses
            && it.operator == UnaryOperator::Delete
            && deletes_in_path(&it.argument, walk)
        {
            walk.dirty = true;
        }
    }
}

pub(crate) fn update(printer: &mut Printer<'_, '_, '_>, it: &UpdateExpression<'_>) {
    if let Some(walk) = state(printer) {
        if let (Mode::Uses, SimpleAssignmentTarget::StaticMemberExpression(member)) =
            (walk.mode, &it.argument)
        {
            if member_path(member, walk.root(), walk.scoping).is_some() {
                walk.dirty = true;
            }
        }
    }
}

pub(crate) fn identifier(printer: &mut Printer<'_, '_, '_>, it: &IdentifierReference<'_>) {
    let Some(walk) = state(printer) else {
        return;
    };
    match walk.mode {
        Mode::Values if resolves_to(it, walk.root(), walk.scoping) => walk.other += 1,
        Mode::Symbols => {
            let symbol = it
                .reference_id
                .get()
                .and_then(|reference| walk.scoping.get_reference(reference).symbol_id());
            if let (Some(symbol), false) = (symbol, walk.skipped(it.span)) {
                walk.found.insert(symbol);
            }
        }
        _ => {}
    }
}

pub(crate) fn nest(printer: &mut Printer<'_, '_, '_>, by: i32) {
    if let Some(walk) = state(printer) {
        walk.depth = walk.depth.saturating_add_signed(by);
    }
}

pub(crate) fn statements(printer: &mut Printer<'_, '_, '_>, it: &[Statement<'_>]) {
    if let Some(walk) = state(printer) {
        if walk.mode == Mode::Collect {
            walk.list(it);
        }
    }
}

pub(crate) fn call(printer: &mut Printer<'_, '_, '_>, it: &CallExpression<'_>) {
    if let Some(walk) = state(printer) {
        if let Some(roles) = walk.roles {
            if spread_site(it, roles, walk.scoping) {
                walk.spreads.insert(it.span);
                walk.removed.extend(helper_callees(it));
            } else if apply_site(it, roles, walk.scoping) {
                walk.spreads.insert(it.span);
                walk.removed.extend(applied_helper(it));
            }
        }
    }
}
