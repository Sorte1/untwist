use oxc_allocator::{Allocator, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, walk_js_mut, VisitJs, VisitJsMut};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::semantic::build_scoping;

use crate::browserify::detect::BROWSERIFY_PARAMS;
use crate::browserify::detect::{
    browserify_factories, detect_browserify_with, is_browserify, rebound_require, unlinked_require,
    unproven_bundle,
};
use crate::browserify::host::host_object_use;
use crate::browserify::notes::{host_object, not_proven, unloaded};
use crate::browserify::prelude::Unproven;
use crate::browserify::requests::unloaded_module;
use crate::closed::{first_host_read, first_host_require_use, first_open};
use crate::frame::Frame;
use crate::links::Links;
use crate::matcher::Factory;
use crate::model::{body_key, Bodies, BodyKey, Bundle, BundleKind};
use crate::notes::{
    factory_not_closed, factory_this_unproven, module_object_used, require_not_shared,
};
use crate::strict::{first_sloppy_function, mark_strict_sources};
use crate::webpack::buildin::{polyfill_ids, Buildin};
use crate::webpack::chunk::{
    chunk_factories, detect_exports_chunk_noted, detect_webpack_chunk_noted,
    exports_chunk_factories, is_exports_chunk, is_webpack_chunk,
};
use crate::webpack::detect4::{
    detect_webpack4_noted, is_webpack4, webpack4_factories, webpack4_record,
};
use crate::webpack::detect5::{
    detect_webpack5_noted, is_webpack5, webpack5_factories, webpack5_record,
};
use crate::webpack::extract::WEBPACK_PARAMS;
use crate::webpack::injection_proof::reads_own_this;
use crate::webpack::module_object::{module_object_use, DynamicScopes};
use crate::webpack::proof::Proving;
use crate::webpack::require_form::Record;
use crate::UnpackOptions;

const MAPPED_PARAMS: usize = 3;

trait Finder<'a> {
    fn found(&self) -> bool;
    fn statements(&mut self, body: &[Statement<'a>]);
    fn expression(&mut self, expr: &Expression<'a>);
}

struct Extract<'a, 'p, 'b> {
    alloc: &'a Allocator,
    source: &'p Program<'a>,
    bodies: &'b mut Bodies<'a>,
    options: UnpackOptions,
    bundle: Option<Bundle<'a>>,
    scoping: Option<Scoping>,
    dynamic: DynamicScopes,
    unproven: &'b mut Option<String>,
    merged: bool,
    plain: Vec<String>,
    site: Option<Span>,
}

fn factory_buildins(factories: &[(String, Factory<'_, '_>)]) -> FxHashMap<String, Buildin> {
    polyfill_ids(factories.iter().filter_map(|(id, factory)| {
        if !factory.body.directives.is_empty() {
            return None;
        }
        let first = factory.params.items.first()?;
        let BindingPattern::BindingIdentifier(module) = &first.pattern else {
            return None;
        };
        Some((
            id.as_str(),
            factory.body.statements.as_slice(),
            module.name.as_str(),
        ))
    }))
}

impl<'a> Extract<'a, '_, '_> {
    fn closed(&mut self, factories: Option<Vec<(String, Factory<'_, 'a>)>>) -> bool {
        self.closed_as(factories, &WEBPACK_PARAMS)
    }

    fn closed_as(
        &mut self,
        factories: Option<Vec<(String, Factory<'_, 'a>)>>,
        targets: &[&str],
    ) -> bool {
        let Some(factories) = factories else {
            return false;
        };
        if self.options.conservative {
            return true;
        }
        let source = self.source;
        let scoping = self
            .scoping
            .get_or_insert_with(|| build_scoping(source).scoping);
        let webpack = targets == WEBPACK_PARAMS;
        let host_require = || match webpack {
            true => first_host_require_use(scoping, factories.iter().cloned()),
            false => None,
        };
        let open = first_host_read(scoping, factories.iter().cloned(), targets)
            .or_else(host_require)
            .or_else(|| first_open(scoping, factories, (MAPPED_PARAMS, webpack)));
        let Some((id, captured)) = open else {
            return true;
        };
        self.unproven
            .get_or_insert_with(|| factory_not_closed(id, captured.describe()));
        false
    }

    fn module_kept(
        &mut self,
        factories: Option<Vec<(String, Factory<'_, 'a>)>>,
        record: Record,
    ) -> bool {
        self.plain.clear();
        if self.options.conservative {
            return true;
        }
        let (Some(factories), Some(scoping)) = (factories, self.scoping.as_ref()) else {
            return true;
        };
        let this_unproven = record.exports_as_this == Some(false);
        let reads_this = factories
            .iter()
            .find(|(_, factory)| this_unproven && !factory.arrow && reads_own_this(factory.body));
        if let Some((id, _)) = reads_this {
            self.unproven
                .get_or_insert_with(|| factory_this_unproven(id));
            return false;
        }
        let buildins = factory_buildins(&factories);
        let lane = (&buildins, record, self.options.trust_builtins);
        let mut plain = Vec::new();
        for (id, factory) in &factories {
            match module_object_use((scoping, &self.dynamic), factory, lane) {
                Ok(uses) if !uses.record => plain.push(id.clone()),
                Ok(_) => {}
                Err(what) => {
                    self.unproven
                        .get_or_insert_with(|| module_object_used(id, what));
                    return false;
                }
            }
        }
        self.plain = plain;
        true
    }

    fn marked(&mut self, bundle: Option<Bundle<'a>>) -> Option<Bundle<'a>> {
        let mut bundle = bundle?;
        let plain = std::mem::take(&mut self.plain);
        if matches!(self.bodies, Bodies::Taken(_)) {
            return Some(bundle);
        }
        for id in plain {
            if let Some(module) = bundle.modules.get_mut(&id) {
                module.node_module = true;
            }
        }
        Some(bundle)
    }

    fn require_kept(&mut self, factories: Option<Vec<(String, Factory<'_, 'a>)>>) -> bool {
        let (Some(factories), Some(scoping)) = (factories, self.scoping.as_ref()) else {
            return true;
        };
        let Some(id) = rebound_require(scoping, factories) else {
            return true;
        };
        self.unproven.get_or_insert_with(|| {
            require_not_shared(id, "it declares or assigns its require parameter again")
        });
        false
    }
}

impl Extract<'_, '_, '_> {
    fn browserify_proven(&mut self, expr: &Expression<'_>) -> bool {
        if self.options.conservative {
            return true;
        }
        let unproven = match self.options.module_goal {
            true => Some(Unproven::ModuleGoal),
            false => unproven_bundle(self.source, expr),
        };
        let Some(unproven) = unproven else {
            return true;
        };
        self.unproven
            .get_or_insert_with(|| not_proven(unproven.describe()));
        false
    }

    fn host_objects_unseen<'k, 'a: 'k>(
        &mut self,
        factories: Option<Vec<(String, Factory<'k, 'a>)>>,
    ) -> bool {
        let Some(factories) = factories else {
            return true;
        };
        if self.options.conservative {
            return true;
        }
        let source = self.source;
        let scoping = self
            .scoping
            .get_or_insert_with(|| build_scoping(source).scoping);
        let Some((id, what)) = host_object_use((scoping, &self.dynamic), factories) else {
            return true;
        };
        self.unproven.get_or_insert_with(|| host_object(id, &what));
        false
    }

    fn requests_loaded(&mut self, expr: &Expression<'_>) -> bool {
        if self.options.conservative {
            return true;
        }
        let Some(scoping) = self.scoping.as_ref() else {
            return true;
        };
        let Some(found) = unloaded_module(scoping, expr) else {
            return true;
        };
        self.unproven
            .get_or_insert_with(|| unloaded(found.id, &found.what));
        false
    }

    fn requests_linked(&mut self, expr: &Expression<'_>) -> bool {
        let Some(note) = unlinked_require(expr) else {
            return true;
        };
        self.unproven.get_or_insert(note);
        false
    }
}

impl<'a> Finder<'a> for Extract<'a, '_, '_> {
    fn found(&self) -> bool {
        self.bundle.is_some()
    }

    fn statements(&mut self, body: &[Statement<'a>]) {
        self.find_statements(body);
        let whole = std::ptr::eq(body.as_ptr(), self.source.body.as_ptr());
        if self.bundle.is_some() && !whole {
            self.site = body
                .first()
                .zip(body.last())
                .map(|(first, last)| Span::new(first.span().start, last.span().end));
        }
    }

    fn expression(&mut self, expr: &Expression<'a>) {
        self.find_expression(expr);
        if self.bundle.is_some() {
            self.site = Some(expr.span());
        }
    }
}

impl<'a> Extract<'a, '_, '_> {
    fn find_statements(&mut self, body: &[Statement<'a>]) {
        let (alloc, source, options) = (self.alloc, self.source, self.options);
        if self.closed(webpack5_factories(body))
            && self.module_kept(webpack5_factories(body), webpack5_record(body))
        {
            let proving = Proving::new(self.scoping.as_ref(), self.unproven);
            let found = attempt(self.bodies, |bodies| {
                detect_webpack5_noted(alloc, source, body, bodies, options, proving)
            });
            self.bundle = self.marked(found);
        }
        if self.bundle.is_none()
            && self.closed(exports_chunk_factories(source, body))
            && self.module_kept(exports_chunk_factories(source, body), Record::default())
        {
            let proving =
                Proving::new(self.scoping.as_ref(), self.unproven).with_merged(self.merged);
            let found = attempt(self.bodies, |bodies| {
                detect_exports_chunk_noted(alloc, source, body, bodies, options, proving)
            });
            self.bundle = self.marked(found);
        }
    }

    fn find_expression(&mut self, expr: &Expression<'a>) {
        let (alloc, source, options) = (self.alloc, self.source, self.options);
        if self.closed(webpack4_factories(expr))
            && self.module_kept(webpack4_factories(expr), webpack4_record(expr))
        {
            let proving = Proving::new(self.scoping.as_ref(), self.unproven);
            let found = attempt(self.bodies, |bodies| {
                detect_webpack4_noted(alloc, source, expr, bodies, options, proving)
            });
            self.bundle = self.marked(found);
        }
        if self.bundle.is_none()
            && self.closed(chunk_factories(expr))
            && self.module_kept(chunk_factories(expr), Record::default())
        {
            let proving =
                Proving::new(self.scoping.as_ref(), self.unproven).with_merged(self.merged);
            let found = attempt(self.bodies, |bodies| {
                detect_webpack_chunk_noted(alloc, source, expr, bodies, options, proving)
            });
            self.bundle = self.marked(found);
        }
        if self.bundle.is_none()
            && is_browserify(expr)
            && self.browserify_proven(expr)
            && self.closed_as(browserify_factories(expr), &BROWSERIFY_PARAMS)
            && self.host_objects_unseen(browserify_factories(expr))
            && self.require_kept(browserify_factories(expr))
            && self.requests_loaded(expr)
            && self.requests_linked(expr)
        {
            self.bundle = attempt(self.bodies, |bodies| {
                detect_browserify_with(alloc, source, expr, bodies, options)
            });
            let standalone = matches!(
                crate::browserify::prelude::frame(source, expr),
                Ok(crate::browserify::prelude::Frame::Standalone { .. })
            );
            if let Some(bundle) = self.bundle.as_mut() {
                bundle.recorded_wrapper = standalone;
            }
        }
    }
}

fn attempt<'a>(
    bodies: &mut Bodies<'a>,
    detect: impl FnOnce(&mut Bodies<'a>) -> Option<Bundle<'a>>,
) -> Option<Bundle<'a>> {
    let planned = bodies.planned_len();
    let bundle = detect(bodies);
    if bundle.is_none() {
        bodies.forget_planned_after(planned);
    }
    bundle
}

#[derive(Default)]
struct Probe {
    found: bool,
}

impl<'a> Finder<'a> for Probe {
    fn found(&self) -> bool {
        self.found
    }

    fn statements(&mut self, body: &[Statement<'a>]) {
        self.found = is_webpack5(body) || is_exports_chunk(body);
    }

    fn expression(&mut self, expr: &Expression<'a>) {
        self.found = probed_call(expr) && probe_expression(expr);
        if crate::probe_audit::auditing() {
            crate::probe_audit::check(self.found, probe_expression(expr));
        }
    }
}

const PUSH: &str = "push";

fn probed_call(expr: &Expression<'_>) -> bool {
    let Expression::CallExpression(call) = expr else {
        return false;
    };
    match call.arguments.len() {
        1 => !call.optional && probed_callee(&call.callee),
        3 => !call.optional,
        _ => false,
    }
}

fn probed_callee(callee: &Expression<'_>) -> bool {
    match callee {
        Expression::FunctionExpression(_) | Expression::ComputedMemberExpression(_) => true,
        Expression::StaticMemberExpression(member) => member.property.name == PUSH,
        _ => false,
    }
}

fn probe_expression(expr: &Expression<'_>) -> bool {
    is_webpack4(expr) || is_webpack_chunk(expr) || is_browserify(expr)
}

struct Detector<F> {
    finder: F,
}

impl<F> Detector<F> {
    fn try_statements<'a>(&mut self, body: &[Statement<'a>]) -> bool
    where
        F: Finder<'a>,
    {
        if !self.finder.found() {
            self.finder.statements(body);
        }
        self.finder.found()
    }

    fn try_expression<'a>(&mut self, expr: &Expression<'a>) -> bool
    where
        F: Finder<'a>,
    {
        if !self.finder.found() {
            self.finder.expression(expr);
        }
        self.finder.found()
    }
}

impl<'a, F: Finder<'a>> VisitJs<'a> for Detector<F> {
    fn visit_program(&mut self, it: &Program<'a>) {
        if self.try_statements(&it.body) {
            return;
        }
        walk_js::walk_program(self, it);
    }

    fn visit_function_body(&mut self, it: &FunctionBody<'a>) {
        if self.try_statements(&it.statements) {
            return;
        }
        walk_js::walk_function_body(self, it);
    }

    fn visit_block_statement(&mut self, it: &BlockStatement<'a>) {
        if self.try_statements(&it.body) {
            return;
        }
        walk_js::walk_block_statement(self, it);
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if self.try_expression(it) {
            return;
        }
        walk_js::walk_expression(self, it);
    }
}

type KindProbe = fn(&Frame<'_, '_>) -> bool;
type KindDetect = for<'k, 'a> fn(
    &'a Allocator,
    &'k Program<'a>,
    &Frame<'k, 'a>,
    &mut Bodies<'a>,
    &Links,
) -> Option<Bundle<'a>>;
type Kind = (BundleKind, KindProbe, KindDetect);

macro_rules! unlinked {
    ($name:ident, $detect:path) => {
        fn $name<'k, 'a>(
            alloc: &'a Allocator,
            source: &'k Program<'a>,
            frame: &Frame<'k, 'a>,
            bodies: &mut Bodies<'a>,
            _links: &Links,
        ) -> Option<Bundle<'a>> {
            $detect(alloc, source, frame, bodies)
        }
    };
}

unlinked!(closure_detect, crate::closure::detect_with);
unlinked!(systemjs_detect, crate::systemjs::detect_with);
unlinked!(metro_detect, crate::metro::detect_with);
unlinked!(metro_trusting_detect, crate::metro::detect_trusting_with);
unlinked!(amd_detect, crate::amd::detect_with);
unlinked!(umd_detect, crate::umd::detect_with);
fn indexed_by<'k>(callee: &'k Expression<'_>, param: &str) -> Option<&'k str> {
    let callee = match callee.without_parentheses() {
        Expression::StaticMemberExpression(member) if member.property.name == "call" => {
            &member.object
        }
        other => other,
    };
    let Expression::ComputedMemberExpression(member) = callee.without_parentheses() else {
        return None;
    };
    let by_param = matches!(&member.expression, Expression::Identifier(id) if id.name == param);
    match &member.object {
        Expression::Identifier(container) if by_param => Some(container.name.as_str()),
        _ => None,
    }
}

fn dispatched_containers<'k>(statement: &'k Statement<'_>) -> Vec<&'k str> {
    let Statement::FunctionDeclaration(function) = statement else {
        return Vec::new();
    };
    let [param] = &function.params.items[..] else {
        return Vec::new();
    };
    let BindingPattern::BindingIdentifier(param) = &param.pattern else {
        return Vec::new();
    };
    let Some(body) = function.body.as_deref() else {
        return Vec::new();
    };
    let param = param.name.as_str();
    body.statements
        .iter()
        .filter_map(|statement| match statement {
            Statement::ExpressionStatement(statement) => Some(&statement.expression),
            Statement::ReturnStatement(statement) => {
                statement.argument.as_ref().filter(|argument| {
                    matches!(
                        argument.without_parentheses(),
                        Expression::SequenceExpression(_)
                    )
                })
            }
            _ => None,
        })
        .flat_map(|expression| match expression.without_parentheses() {
            Expression::SequenceExpression(sequence) => sequence.expressions.iter().collect(),
            other => vec![other],
        })
        .filter_map(|expression| match expression.without_parentheses() {
            Expression::CallExpression(call) => indexed_by(&call.callee, param),
            _ => None,
        })
        .collect()
}

fn declares(list: &[Statement<'_>], name: &str) -> bool {
    list.iter().any(|statement| match statement {
        Statement::VariableDeclaration(declaration) => declaration.declarations.iter().any(
            |declarator| matches!(&declarator.id, BindingPattern::BindingIdentifier(id) if id.name == name),
        ),
        _ => false,
    })
}

fn webpack_dispatcher(list: &[Statement<'_>]) -> bool {
    list.iter()
        .flat_map(dispatched_containers)
        .any(|container| declares(list, container))
}

fn foreign_runtime(frame: &Frame<'_, '_>) -> bool {
    frame.lists().any(webpack_dispatcher)
}

fn hoisted_probe(frame: &Frame<'_, '_>) -> bool {
    !foreign_runtime(frame) && crate::rollup::probe(frame)
}

fn hoisted_detect<'k, 'a>(
    alloc: &'a Allocator,
    source: &'k Program<'a>,
    frame: &Frame<'k, 'a>,
    bodies: &mut Bodies<'a>,
    _links: &Links,
) -> Option<Bundle<'a>> {
    if foreign_runtime(frame) {
        return None;
    }
    crate::rollup::detect_with(alloc, source, frame, bodies)
}

const KINDS: [Kind; 8] = [
    (BundleKind::Closure, crate::closure::probe, closure_detect),
    (
        BundleKind::SystemJs,
        crate::systemjs::probe,
        systemjs_detect,
    ),
    (
        BundleKind::Esbuild,
        crate::esbuild::probe,
        crate::esbuild::detect_with,
    ),
    (BundleKind::Metro, crate::metro::probe, metro_detect),
    (
        BundleKind::Parcel,
        crate::parcel::probe,
        crate::parcel::detect_with,
    ),
    (
        BundleKind::Turbopack,
        crate::turbopack::probe,
        crate::turbopack::detect_with,
    ),
    (BundleKind::Amd, crate::amd::probe, amd_detect),
    (BundleKind::Umd, crate::umd::probe, umd_detect),
];

const HOISTED: Kind = (BundleKind::Rollup, hoisted_probe, hoisted_detect);

fn assumed_probe(frame: &Frame<'_, '_>) -> bool {
    !foreign_runtime(frame) && crate::rollup::assumed_probe(frame)
}

fn assumed_detect<'k, 'a>(
    alloc: &'a Allocator,
    source: &'k Program<'a>,
    frame: &Frame<'k, 'a>,
    bodies: &mut Bodies<'a>,
    _links: &Links,
) -> Option<Bundle<'a>> {
    if foreign_runtime(frame) {
        return None;
    }
    crate::rollup::detect_assumed(alloc, source, frame, bodies)
}

const HOISTED_ASSUMED: Kind = (BundleKind::Rollup, assumed_probe, assumed_detect);

fn hoisted(options: UnpackOptions) -> Kind {
    match options.assume_modules {
        true => HOISTED_ASSUMED,
        false => HOISTED,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Top,
    Nested,
}

const METRO_TRUSTING: Kind = (
    BundleKind::Metro,
    crate::metro::probe,
    metro_trusting_detect,
);

fn chosen(kind: Kind, options: UnpackOptions) -> Kind {
    if options.trust_free_loader && kind.0 == BundleKind::Metro {
        METRO_TRUSTING
    } else {
        kind
    }
}

fn kinds(options: UnpackOptions, scope: Scope) -> impl Iterator<Item = Kind> {
    let nested = scope == Scope::Nested;
    KINDS
        .into_iter()
        .filter(move |(kind, _, _)| !nested || !matches!(kind, BundleKind::Amd | BundleKind::Umd))
        .map(move |kind| chosen(kind, options))
        .chain((options.split_hoisted && !nested).then_some(hoisted(options)))
}

fn extract_kinds<'a>(
    alloc: &'a Allocator,
    program: &Program<'a>,
    bodies: &mut Bodies<'a>,
    (options, links, scope): (UnpackOptions, &Links, Scope),
) -> Option<Bundle<'a>> {
    if sloppy_refused(program, options).is_some() {
        return None;
    }
    let mut bundle = kinds_of(alloc, program, bodies, (options, links, scope))?;
    mark_strict_sources(program, &mut bundle);
    Some(bundle)
}

fn kinds_of<'a>(
    alloc: &'a Allocator,
    program: &Program<'a>,
    bodies: &mut Bodies<'a>,
    (options, links, scope): (UnpackOptions, &Links, Scope),
) -> Option<Bundle<'a>> {
    let frame = Frame::of(program);
    kinds(options, scope).find_map(|(_, _, detect)| {
        attempt(bodies, |bodies| {
            detect(alloc, program, &frame, bodies, links)
        })
    })
}

fn extract_with<'a>(
    alloc: &'a Allocator,
    program: &Program<'a>,
    (bodies, unproven): (&mut Bodies<'a>, &mut Option<String>),
    (options, links, scope): (UnpackOptions, &Links, Scope),
) -> Option<Bundle<'a>> {
    if scope == Scope::Nested {
        return extract_kinds(alloc, program, bodies, (options, links, scope));
    }
    if !matches!(bodies, Bodies::Taken(_)) {
        if let Some(what) = sloppy_refused(program, options) {
            if holds_a_bundle_with(program, options) {
                unproven.get_or_insert_with(|| crate::notes::sloppy_bundle(what));
            }
            return None;
        }
    }
    let mut detector = Detector {
        finder: Extract {
            alloc,
            source: program,
            bodies,
            options,
            bundle: None,
            scoping: None,
            dynamic: DynamicScopes::default(),
            unproven,
            merged: links.merged,
            plain: Vec::new(),
            site: None,
        },
    };
    detector.visit_program(program);
    let Extract {
        bodies,
        bundle,
        scoping,
        site,
        ..
    } = detector.finder;
    if let Some(mut bundle) = bundle {
        if let Some(site) = site.filter(|_| !options.conservative) {
            let scoping = scoping.unwrap_or_else(|| build_scoping(program).scoping);
            bundle.around = crate::beside::around(
                alloc,
                program,
                (site, bundle.recorded_wrapper),
                &scoping,
                options.prove_frames,
            );
        }
        mark_strict_sources(program, &mut bundle);
        return Some(bundle);
    }
    let mut bundle = kinds_of(alloc, program, bodies, (options, links, scope))?;
    mark_strict_sources(program, &mut bundle);
    Some(bundle)
}

fn sloppy_refused(program: &Program<'_>, options: UnpackOptions) -> Option<String> {
    if !options.prove_frames || options.conservative {
        return None;
    }
    first_sloppy_function(program)
}

fn cloned<'a>(
    alloc: &'a Allocator,
    program: &Program<'a>,
    context: (UnpackOptions, &Links, Scope),
) -> Option<Bundle<'a>> {
    extract_with(alloc, program, (&mut Bodies::Cloned, &mut None), context)
}

fn refeedable(bundle: &Bundle<'_>) -> bool {
    let wrapper = matches!(
        bundle.kind,
        BundleKind::Umd | BundleKind::Amd | BundleKind::SystemJs
    );
    wrapper
        && bundle.modules.len() == 1
        && bundle.modules.values().all(|module| {
            module.dependencies.is_empty()
                && !module
                    .program()
                    .body
                    .iter()
                    .any(Statement::is_module_declaration)
        })
}

fn refeed<'a>(
    alloc: &'a Allocator,
    mut bundle: Bundle<'a>,
    options: UnpackOptions,
    taken: bool,
) -> Bundle<'a> {
    if !refeedable(&bundle) {
        return bundle;
    }
    let Some(module) = bundle.modules.values_mut().next() else {
        return bundle;
    };
    let none = Links::default();
    let context = (options, &none, Scope::Nested);
    let strict = module.strict_source;
    let program = module.program_mut();
    let nested = if taken {
        taking(alloc, program, context, &mut None)
    } else {
        cloned(alloc, program, context)
    };
    let Some(mut nested) = nested else {
        return bundle;
    };
    for module in nested.modules.values_mut() {
        module.strict_source |= strict;
    }
    nested
}

pub fn unpack_program<'a>(alloc: &'a Allocator, program: &Program<'a>) -> Option<Bundle<'a>> {
    unpack_program_with(alloc, program, UnpackOptions::default())
}

pub fn unpack_program_with<'a>(
    alloc: &'a Allocator,
    program: &Program<'a>,
    options: UnpackOptions,
) -> Option<Bundle<'a>> {
    let bundle = cloned(alloc, program, (options, &Links::default(), Scope::Top))?;
    Some(refeed(alloc, bundle, options, false))
}

pub fn refused_kind(program: &Program<'_>, options: UnpackOptions) -> Option<BundleKind> {
    let frame = Frame::of(program);
    kinds(options, Scope::Top)
        .find(|(_, probe, _)| probe(&frame))
        .map(|(kind, _, _)| kind)
}

struct Taker<'a> {
    alloc: &'a Allocator,
    wanted: FxHashSet<BodyKey>,
    taken: FxHashMap<BodyKey, AVec<'a, Statement<'a>>>,
}

impl<'a> VisitJsMut<'a> for Taker<'a> {
    fn visit_statement(&mut self, it: &mut Statement<'a>) {
        if !self.wanted.is_empty() {
            walk_js_mut::walk_statement(self, it);
        }
    }

    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if !self.wanted.is_empty() {
            walk_js_mut::walk_expression(self, it);
        }
    }

    fn visit_function_body(&mut self, it: &mut FunctionBody<'a>) {
        let key = body_key(it);
        if !self.wanted.remove(&key) {
            walk_js_mut::walk_function_body(self, it);
            return;
        }
        let statements = std::mem::replace(&mut it.statements, AVec::new_in(&self.alloc));
        self.taken.insert(key, statements);
    }
}

struct Restorer<'a> {
    pool: FxHashMap<BodyKey, AVec<'a, Statement<'a>>>,
}

impl<'a> VisitJsMut<'a> for Restorer<'a> {
    fn visit_statement(&mut self, it: &mut Statement<'a>) {
        if !self.pool.is_empty() {
            walk_js_mut::walk_statement(self, it);
        }
    }

    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if !self.pool.is_empty() {
            walk_js_mut::walk_expression(self, it);
        }
    }

    fn visit_function_body(&mut self, it: &mut FunctionBody<'a>) {
        match self.pool.remove(&body_key(it)) {
            Some(statements) => it.statements = statements,
            None => walk_js_mut::walk_function_body(self, it),
        }
    }
}

pub fn unpack_program_taking<'a>(
    alloc: &'a Allocator,
    program: &mut Program<'a>,
) -> Option<Bundle<'a>> {
    unpack_program_taking_with(alloc, program, UnpackOptions::default())
}

pub fn unpack_program_taking_with<'a>(
    alloc: &'a Allocator,
    program: &mut Program<'a>,
    options: UnpackOptions,
) -> Option<Bundle<'a>> {
    unpack_program_linked(alloc, program, options, &Links::default(), &mut None)
}

pub fn unpack_program_linked<'a>(
    alloc: &'a Allocator,
    program: &mut Program<'a>,
    options: UnpackOptions,
    links: &Links,
    unproven: &mut Option<String>,
) -> Option<Bundle<'a>> {
    let bundle = taking(alloc, program, (options, links, Scope::Top), unproven)?;
    Some(refeed(alloc, bundle, options, true))
}

fn taking<'a>(
    alloc: &'a Allocator,
    program: &mut Program<'a>,
    context: (UnpackOptions, &Links, Scope),
    unproven: &mut Option<String>,
) -> Option<Bundle<'a>> {
    let mut planned = Bodies::Planned(Vec::new());
    let plan = extract_with(alloc, program, (&mut planned, unproven), context)?;
    let Bodies::Planned(keys) = planned else {
        return None;
    };
    let mut taker = Taker {
        alloc,
        wanted: keys.into_iter().collect(),
        taken: FxHashMap::default(),
    };
    taker.visit_program(program);
    let held = taker.taken.len();
    let mut taken = Bodies::Taken(taker.taken);
    if let Some(mut bundle) = extract_with(alloc, program, (&mut taken, &mut None), context) {
        for (id, module) in bundle.modules.iter_mut() {
            module.node_module = plan
                .modules
                .get(id)
                .is_some_and(|planned| planned.node_module);
        }
        return Some(bundle);
    }
    let Bodies::Taken(pool) = taken else {
        return None;
    };
    if pool.len() != held {
        return None;
    }
    let mut restorer = Restorer { pool };
    restorer.visit_program(program);
    cloned(alloc, program, context)
}

pub fn splits_with<'a>(
    alloc: &'a Allocator,
    program: &Program<'a>,
    options: UnpackOptions,
) -> bool {
    if !holds_a_bundle_with(program, options) {
        return false;
    }
    let mut planned = Bodies::Planned(Vec::new());
    let context = (options, &Links::default(), Scope::Top);
    extract_with(alloc, program, (&mut planned, &mut None), context).is_some()
}

pub fn holds_a_bundle(program: &Program<'_>) -> bool {
    holds_a_bundle_with(program, UnpackOptions::default())
}

pub fn holds_a_bundle_with(program: &Program<'_>, options: UnpackOptions) -> bool {
    let frame = Frame::of(program);
    if kinds(options, Scope::Top).any(|(_, probe, _)| probe(&frame)) {
        return true;
    }
    let mut detector = Detector {
        finder: Probe::default(),
    };
    detector.visit_program(program);
    detector.finder.found
}

#[cfg(test)]
mod tests {
    use untwist_core::parse::parse_program;
    use untwist_core::print::pretty_codegen;

    use super::*;

    #[test]
    fn restoring_the_taken_bodies_gives_back_the_program() {
        let source = include_str!("../../../fixtures/reference/unpack/webpack-object.js");
        let alloc = Allocator::default();
        let mut parsed = parse_program(&alloc, source);
        let before = pretty_codegen(&parsed.program);
        let mut planned = Bodies::Planned(Vec::new());
        let none = Links::default();
        assert!(extract_with(
            &alloc,
            &parsed.program,
            (&mut planned, &mut None),
            (UnpackOptions::default(), &none, Scope::Top)
        )
        .is_some());
        let Bodies::Planned(keys) = planned else {
            panic!("the plan changed kind");
        };
        let mut taker = Taker {
            alloc: &alloc,
            wanted: keys.into_iter().collect(),
            taken: FxHashMap::default(),
        };
        taker.visit_program(&mut parsed.program);
        assert_ne!(pretty_codegen(&parsed.program), before);
        let mut restorer = Restorer { pool: taker.taken };
        restorer.visit_program(&mut parsed.program);
        assert!(restorer.pool.is_empty());
        assert_eq!(pretty_codegen(&parsed.program), before);
    }
}
