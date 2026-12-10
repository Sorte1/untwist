mod copied;
mod rewrite;
mod shape;
mod sites;

use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;
use untwist_core::semantic::builtins::Reliance;
use untwist_core::semantic::{build_scoping, has_module_syntax, may_call_eval};

use self::copied::uncopy_rests;
use self::rewrite::{fresh_names, Unmasker};
use self::shape::{masked, may_be_masked, Masked};
use self::sites::{site, Arg};
use super::ast::Ctx;
use super::cff::root_body;
use super::literals::root_literals;
use super::refs::scan;
use super::refs::{names_observed, shared_elsewhere, unpatched_outside};
use crate::calls::agnostic::{global_reach, ReachWatch};

const HINT: &str = "(...";

static RELIED_ON: Reliance = Reliance {
    roots: &["Array", "Object"],
    members: &[],
};

const KEPT_PATCHED: &str = "js-confuser variable masking kept: the program may give Array.prototype or Object.prototype an element that a masked parameter or local reads";

const KEPT_REACHED: &str = "js-confuser variable masking kept: code may reach a masked function through the global object or code text, and read its length";

struct Collect<'s> {
    cx: Ctx<'s>,
    literals: Option<(SymbolId, &'s [untwist_eval::fold::Const])>,
    found: Vec<Masked>,
    callees: FxHashMap<SymbolId, usize>,
    constructed: FxHashSet<SymbolId>,
    constructed_spans: FxHashSet<Span>,
    self_named: FxHashSet<Span>,
    sites: FxHashMap<SymbolId, Vec<Vec<Arg>>>,
    invoked_sites: FxHashMap<Span, Vec<Vec<Arg>>>,
    this_free: FxHashSet<SymbolId>,
    this_free_spans: FxHashSet<Span>,
    frames: Vec<bool>,
    lexical: bool,
    track: bool,
    bound: FxHashMap<Span, SymbolId>,
    invoked: FxHashSet<Span>,
}

impl Collect<'_> {
    fn constructee(&mut self, callee: &Expression<'_>) {
        match callee.without_parentheses() {
            Expression::FunctionExpression(f) => {
                self.constructed_spans.insert(f.span);
            }
            other => {
                if let Some(symbol) = self.cx.symbol(other) {
                    self.constructed.insert(symbol);
                }
            }
        }
    }

    fn reads_own_length(&self, masked: &Masked) -> bool {
        let constructed = self.constructed_spans.contains(&masked.span)
            || masked.name.is_some_and(|s| self.constructed.contains(&s));
        self.self_named.contains(&masked.span)
            || masked.reads_new_target
            || (constructed && masked.reads_this)
    }

    fn callee(&mut self, callee: &Expression<'_>, arguments: &[Argument<'_>]) {
        let site = self.track.then(|| site(arguments, &self.cx));
        match callee.without_parentheses() {
            Expression::FunctionExpression(f) => self.invoked_at(f.span, site),
            Expression::ArrowFunctionExpression(f) => self.invoked_at(f.span, site),
            other => {
                if let Some(symbol) = self.cx.symbol(other) {
                    *self.callees.entry(symbol).or_default() += 1;
                    self.sites.entry(symbol).or_default().extend(site);
                }
            }
        }
    }

    fn invoked_at(&mut self, span: Span, site: Option<Vec<Arg>>) {
        self.invoked.insert(span);
        self.invoked_sites.entry(span).or_default().extend(site);
    }

    fn unchanged(&self, symbol: SymbolId) -> bool {
        let scoping = self.cx.scoping;
        scoping.symbol_redeclarations(symbol).is_empty()
            && scoping
                .get_resolved_reference_ids(symbol)
                .iter()
                .all(|id| !scoping.get_reference(*id).is_write())
    }

    fn known_sites(&self, masked: &Masked) -> Option<&[Vec<Arg>]> {
        if self.self_named.contains(&masked.span) {
            return None;
        }
        if self.invoked.contains(&masked.span) {
            return self.invoked_sites.get(&masked.span).map(Vec::as_slice);
        }
        let symbol = masked.name?;
        let references = self.cx.scoping.get_resolved_reference_ids(symbol).len();
        let called = self.callees.get(&symbol).copied().unwrap_or(0);
        (self.unchanged(symbol) && references == called)
            .then(|| self.sites.get(&symbol).map_or(&[][..], Vec::as_slice))
    }

    fn passes_this_free(&self, arg: Option<&Arg>) -> bool {
        match arg {
            Some(Arg::Free) => true,
            Some(Arg::Function(span)) => self.this_free_spans.contains(span),
            Some(Arg::Named(symbol)) => self.this_free.contains(symbol) && self.unchanged(*symbol),
            _ => false,
        }
    }

    fn calls_ignore_this(&self, masked: &Masked) -> bool {
        if masked.called_slots.is_empty() {
            return true;
        }
        if masked
            .called_slots
            .iter()
            .any(|slot| *slot >= masked.params)
        {
            return false;
        }
        let Some(sites) = self.known_sites(masked) else {
            return false;
        };
        sites.iter().all(|site| {
            masked
                .called_slots
                .iter()
                .all(|slot| self.passes_this_free(site.get(*slot as usize)))
        })
    }

    fn names_itself(&self, function: &Function<'_>) -> bool {
        let scoping = self.cx.scoping;
        function
            .id
            .as_ref()
            .and_then(|id| id.symbol_id.get())
            .is_some_and(|symbol| !scoping.get_resolved_reference_ids(symbol).is_empty())
    }

    fn length_unread(&self, masked: &Masked) -> bool {
        if self.reads_own_length(masked) {
            return false;
        }
        if self.invoked.contains(&masked.span) {
            return true;
        }
        let Some(symbol) = masked.name else {
            return false;
        };
        let scoping = self.cx.scoping;
        let ids = scoping.get_resolved_reference_ids(symbol);
        let writes = ids
            .iter()
            .filter(|id| scoping.get_reference(**id).is_write())
            .count();
        writes == 0
            && scoping.symbol_redeclarations(symbol).is_empty()
            && ids.len() == self.callees.get(&symbol).copied().unwrap_or(0)
    }
}

impl Collect<'_> {
    fn mark_this(&mut self) {
        if let Some(top) = self.frames.last_mut() {
            *top = true;
        }
    }

    fn masked_function(&mut self, it: &Function<'_>) {
        if it.r#async || it.generator {
            return;
        }
        let Some(body) = &it.body else {
            return;
        };
        let mut found = masked((&self.cx, self.literals), (&it.params, body), it.span);
        if let Some(found) = found.as_mut() {
            if !it.is_declaration() && self.names_itself(it) {
                self.self_named.insert(it.span);
            }
            found.name = it
                .id
                .as_ref()
                .filter(|_| it.is_declaration())
                .and_then(|id| id.symbol_id.get());
        }
        self.found.extend(found);
    }

    fn bind(&mut self, it: &VariableDeclarator<'_>) {
        let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) else {
            return;
        };
        let Some(symbol) = id.symbol_id.get() else {
            return;
        };
        let (span, free) = match init.without_parentheses() {
            Expression::FunctionExpression(f) => (f.span, self.this_free_spans.contains(&f.span)),
            Expression::ArrowFunctionExpression(f) => (f.span, true),
            _ => return,
        };
        self.bound.insert(span, symbol);
        if free && self.lexical && self.track {
            self.this_free.insert(symbol);
        }
    }
}

impl<'a> VisitJs<'a> for Collect<'_> {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.masked_function(it);
        if !self.track {
            walk_js::walk_function(self, it, flags);
            return;
        }
        self.frames.push(false);
        walk_js::walk_function(self, it, flags);
        let reads_this = self.frames.pop().unwrap_or(true);
        if reads_this || it.body.is_none() {
            return;
        }
        self.this_free_spans.insert(it.span);
        if it.is_declaration() {
            self.this_free
                .extend(it.id.as_ref().and_then(|id| id.symbol_id.get()));
        }
    }

    fn visit_this_expression(&mut self, _: &ThisExpression) {
        self.mark_this();
    }

    fn visit_super(&mut self, _: &Super) {
        self.mark_this();
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        if !it.r#async {
            if let ArrowFunctionBody::FunctionBody(body) = &it.body {
                self.found.extend(masked(
                    (&self.cx, self.literals),
                    (&it.params, body),
                    it.span,
                ));
            }
        }
        walk_js::walk_arrow_function_expression(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        walk_js::walk_variable_declarator(self, it);
        self.bind(it);
    }

    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        let lexical = self.lexical;
        self.lexical = it.kind.is_lexical();
        walk_js::walk_variable_declaration(self, it);
        self.lexical = lexical;
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.callee(&it.callee, &it.arguments);
        walk_js::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        self.callee(&it.callee, &it.arguments);
        self.constructee(&it.callee);
        walk_js::walk_new_expression(self, it);
    }
}

struct Plan {
    masked: Vec<Masked>,
    note: Option<&'static str>,
}

fn collector<'s>(
    scoping: &'s Scoping,
    literals: Option<(SymbolId, &'s [untwist_eval::fold::Const])>,
    track: bool,
) -> Collect<'s> {
    Collect {
        cx: Ctx { scoping },
        literals,
        found: Vec::new(),
        callees: FxHashMap::default(),
        constructed: FxHashSet::default(),
        constructed_spans: FxHashSet::default(),
        self_named: FxHashSet::default(),
        sites: FxHashMap::default(),
        invoked_sites: FxHashMap::default(),
        this_free: FxHashSet::default(),
        this_free_spans: FxHashSet::default(),
        frames: Vec::new(),
        lexical: false,
        track,
        bound: FxHashMap::default(),
        invoked: FxHashSet::default(),
    }
}

struct Probe<'s> {
    cx: Ctx<'s>,
    found: bool,
}

impl<'a> VisitJs<'a> for Probe<'_> {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if self.found {
            return;
        }
        if let (false, Some(body)) = (it.r#async || it.generator, &it.body) {
            self.found = may_be_masked(&self.cx, (&it.params, body));
        }
        walk_js::walk_function(self, it, flags);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        if self.found {
            return;
        }
        if let (false, ArrowFunctionBody::FunctionBody(body)) = (it.r#async, &it.body) {
            self.found = may_be_masked(&self.cx, (&it.params, body));
        }
        walk_js::walk_arrow_function_expression(self, it);
    }
}

fn may_mask(program: &Program<'_>, scoping: &Scoping) -> bool {
    let mut probe = Probe {
        cx: Ctx { scoping },
        found: false,
    };
    probe.visit_program(program);
    probe.found
}

fn collect(program: &Program<'_>, scoping: &Scoping) -> Vec<Masked> {
    if !may_mask(program, scoping) {
        return Vec::new();
    }
    let refs = scan(program, scoping);
    let literals = root_literals(root_body(program), &refs, scoping);
    let literals = literals.as_ref().map(|(s, v)| (*s, v.as_slice()));
    let mut collect = collector(scoping, literals, false);
    collect.visit_program(program);
    if collect.found.iter().any(|m| !m.called_slots.is_empty()) {
        collect = collector(scoping, literals, true);
        collect.visit_program(program);
    }
    let mut found = std::mem::take(&mut collect.found);
    for masked in &mut found {
        if masked.name.is_none() {
            masked.name = collect.bound.get(&masked.span).copied();
        }
        masked.length_unread = collect.length_unread(masked);
    }
    found.retain(|masked| collect.calls_ignore_this(masked));
    found
}

fn reached(program: &Program<'_>, scoping: &Scoping, named: &[SymbolId]) -> bool {
    let watched: Vec<&str> = named.iter().map(|s| scoping.symbol_name(*s)).collect();
    let watch = ReachWatch {
        names: &watched,
        props: &watched,
        fns: named,
        observe: true,
    };
    let reach = global_reach(program, scoping, (None, &[]), watch);
    reach.reach.is_some() || reach.reach_by_code.is_some() || names_observed(&reach)
}

fn rest_function_hint(source: &str) -> bool {
    untwist_core::text::positions(source, HINT).any(|at| {
        let rest = &source[at + HINT.len()..];
        let name = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            .unwrap_or(rest.len());
        let after = rest[name..].trim_start();
        name > 0
            && after
                .strip_prefix(')')
                .is_some_and(|tail| tail.trim_start().starts_with('{'))
    })
}

fn analyse(
    program: &Program<'_>,
    scoping: &Scoping,
    (unsafe_lane, nested_root): (bool, bool),
) -> Plan {
    let mut plan = Plan {
        masked: Vec::new(),
        note: None,
    };
    if has_module_syntax(program)
        || may_call_eval(scoping)
        || !rest_function_hint(program.source_text)
    {
        return plan;
    }
    let mut found = collect(program, scoping);
    if !unsafe_lane {
        found.retain(|m| m.length_unread);
    }
    if found.is_empty() {
        return plan;
    }
    let root = scoping.root_scope_id();
    let named: Vec<SymbolId> = found
        .iter()
        .filter_map(|m| m.name)
        .filter(|s| scoping.symbol_scope_id(*s) == root)
        .collect();
    if shared_elsewhere(program, scoping, nested_root, &named) {
        return plan;
    }
    if !unsafe_lane {
        if !unpatched_outside(program, scoping, &RELIED_ON, &[]) {
            plan.note = Some(KEPT_PATCHED);
            return plan;
        }
        if !named.is_empty() && reached(program, scoping, &named) {
            plan.note = Some(KEPT_REACHED);
            return plan;
        }
    }
    plan.masked = found;
    plan
}

pub(in crate::js_confuser) fn unmask<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
    if rest_function_hint(program.source_text) {
        uncopy_rests(program, cx);
    }
    let plan = analyse(
        program,
        cx.scoping(),
        (cx.opts.unsafe_transforms, cx.opts.nested_root),
    );
    if let Some(note) = plan.note {
        cx.progress(note.to_string(), None);
    }
    if plan.masked.is_empty() {
        return;
    }
    let names = fresh_names(cx.scoping(), &plan.masked);
    let mut unmasker = Unmasker::new(&plan.masked, &names, cx.ast());
    oxc_ast_visit::VisitMut::visit_program(&mut unmasker, program);
    let applied = unmasker.applied();
    if applied == 0 {
        return;
    }
    *cx.scoping_mut() = build_scoping(program).scoping;
    cx.binding_moved();
    cx.changed_by(applied);
    cx.progress(
        format!("{applied} js-confuser masked function(s) given back their parameters and locals"),
        None,
    );
}

#[cfg(test)]
mod tests {
    use super::{may_mask, rest_function_hint};

    fn probed(source: &str) -> bool {
        let alloc = oxc_allocator::Allocator::default();
        let parsed = untwist_core::parse::parse_program(&alloc, source);
        let scoping = untwist_core::semantic::build_scoping(&parsed.program).scoping;
        may_mask(&parsed.program, &scoping)
    }

    #[test]
    fn the_probe_passes_a_rest_list_read_only_through_its_slots() {
        assert!(probed("function f(...a){a.length=2;return a[0]+a[1]}"));
        assert!(probed("var g=(...a)=>{return a[0]};"));
    }

    #[test]
    fn the_probe_passes_slots_whose_keys_need_the_literal_array() {
        assert!(probed(
            "var L=[0,1];function f(...a){return a[L[0]]+a[L[1]]}"
        ));
    }

    #[test]
    fn the_probe_skips_a_rest_list_that_is_passed_on_or_read_optionally() {
        assert!(!probed("function f(...a){return g(...a)}"));
        assert!(!probed("function f(...a){return a?.[0]}"));
        assert!(!probed("function f(...a){return a[g(1)+'e'](h)}"));
        assert!(!probed("function f(...a){return a[L[i]]}"));
        assert!(!probed("function f(b,...a){return a[0]}"));
        assert!(!probed("async function f(...a){return a[0]}"));
    }

    #[test]
    fn only_a_rest_parameter_list_before_a_body_hints_at_masking() {
        assert!(rest_function_hint("function f(...a){a.length=1}"));
        assert!(rest_function_hint("function f(...$_b ) {\n}"));
        assert!(!rest_function_hint("f(...a);g(...b)"));
        assert!(!rest_function_hint("[(...a)]"));
        assert!(!rest_function_hint("x(...)"));
    }
}
