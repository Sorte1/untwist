use std::cell::{Cell, RefCell};

use oxc_allocator::GetAllocator;
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use untwist_core::ast_util::edit::{ExprEdits, StmtEdits};
use untwist_core::parse::SourceType;
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::builtins::Reliance;
use untwist_core::semantic::{
    declared_in_block, has_module_syntax, is_foreign_global, may_call_eval,
};
use untwist_core::visit_js::{walk_js, VisitJs};
use untwist_eval::fold::{const_to_expression, Const};

use super::integrity_guard::{guard, hashed, symbol_of, text_of, Guard};
use super::integrity_texts::{decoded_texts_were_there, reads_the_same_texts, Functions};
use super::names::{names, Names};
use super::property_reach::HarmlessUses;
use super::refs::{
    inside, judge_replaced, names_observed, scan, shared_elsewhere, Refs, FUNCTION_KEYS,
};
use super::source_locks::{source_locks, SourceLock, SourceLocks, StoredHash};
use super::templates::{
    matches_integrity, matches_integrity_after_the_fallback, INTEGRITY_STATEMENTS,
};
use super::tokens::FIXED;
use crate::pure_calls::literal_data;

pub const PASS: &str = "remove-js-confuser-integrity";

const MARK: &str = "|\\\\{|\\\\}|\\\\(|\\\\)|";
const KEY_MENTIONS: usize = 2;

static HASHED: Reliance = Reliance {
    roots: &["Math", "Function", "Object", "String", "RegExp"],
    members: &[],
};

#[derive(Default)]
enum Look {
    #[default]
    First,
    Again,
    Settled,
}

#[derive(Default)]
pub struct RemoveIntegrity {
    look: Look,
    hidden: Vec<Span>,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(RemoveIntegrity::default())
}

struct Region {
    span: Span,
    statements: Vec<Span>,
    hash: SymbolId,
    last_index: usize,
    unmatched_fallback: Option<Span>,
}

fn function_symbol(statement: &Statement<'_>) -> Option<SymbolId> {
    match statement {
        Statement::FunctionDeclaration(function) => function.id.as_ref()?.symbol_id.get(),
        _ => None,
    }
}

fn unread_fallback(run: &[Statement<'_>], scoping: &Scoping) -> Option<Span> {
    let fallback = run.first()?;
    let symbol = function_symbol(fallback)?;
    let choice = run.iter().find_map(|statement| match statement {
        Statement::VariableDeclaration(choice) => choice.declarations.first(),
        _ => None,
    })?;
    let Expression::LogicalExpression(either) = choice.init.as_ref()?.without_parentheses() else {
        return None;
    };
    let only_the_choice_reads_it = symbol_of(&either.right, scoping) == Some(symbol)
        && scoping.get_resolved_references(symbol).count() == 1;
    only_the_choice_reads_it.then(|| fallback.span())
}

fn helpers_from<'k, 'a>(body: &'k [Statement<'a>], index: usize) -> Option<&'k [Statement<'a>]> {
    let rest = body.get(index..)?;
    let (last, _) = rest
        .iter()
        .enumerate()
        .filter(|(_, statement)| !matches!(statement, Statement::EmptyStatement(_)))
        .nth(INTEGRITY_STATEMENTS - 1)?;
    rest.get(..=last)
}

fn find_region(program: &Program<'_>, scoping: &Scoping, names: &Names) -> Option<Region> {
    let body = &program.body;
    for (index, statement) in body.iter().enumerate() {
        if !matches!(statement, Statement::FunctionDeclaration(_)) {
            continue;
        }
        let Some(run) = helpers_from(body, index) else {
            break;
        };
        let last = run.last()?;
        let unmatched_fallback = match matches_integrity(run, names) {
            true => None,
            false if matches_integrity_after_the_fallback(run, names) => {
                Some(unread_fallback(run, scoping)?)
            }
            false => continue,
        };
        return Some(Region {
            span: Span::new(run.first()?.span().start, last.span().end),
            statements: run.iter().map(GetSpan::span).collect(),
            hash: function_symbol(last)?,
            last_index: index + run.len() - 1,
            unmatched_fallback,
        });
    }
    None
}

struct Guards<'s> {
    scoping: &'s Scoping,
    hash: SymbolId,
    found: Vec<Guard>,
}

impl<'a> VisitJs<'a> for Guards<'_> {
    untwist_core::hooks!(visit_function);

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if it.is_declaration() {
            if let Some(found) = guard(it, self.scoping).filter(|found| found.hash == self.hash) {
                self.found.push(found);
            }
        }
        walk_js::walk_function(self, it, flags);
    }
}

fn closed(refs: &Refs<'_>, scoping: &Scoping, region: &Region) -> bool {
    let never_run = region.unmatched_fallback;
    let region = region.span;
    refs.all
        .iter()
        .filter(|(r, _)| inside(region, r.span))
        .filter(|(r, _)| never_run.is_none_or(|span| !inside(span, r.span)))
        .all(|(r, name)| match r.symbol {
            None => FIXED.contains(name) && !is_foreign_global(name),
            Some(symbol) => inside(region, scoping.symbol_span(symbol)),
        })
}

fn runs_no_code(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::FunctionDeclaration(_) | Statement::EmptyStatement(_) => true,
        Statement::VariableDeclaration(declaration) => declaration.declarations.iter().all(|d| {
            matches!(d.id, BindingPattern::BindingIdentifier(_))
                && d.init.as_ref().is_none_or(|init| literal_data(init, true))
        }),
        _ => false,
    }
}

#[derive(Default)]
struct Plan {
    tests: Vec<Span>,
    caches: Vec<Span>,
    region: Vec<Span>,
    symbols: Vec<SymbolId>,
    watched: Vec<SymbolId>,
}

fn function_spans(
    program: &Program<'_>,
    scoping: &Scoping,
) -> rustc_hash::FxHashMap<SymbolId, Span> {
    struct Spans<'s> {
        scoping: &'s Scoping,
        listed: rustc_hash::FxHashSet<Span>,
        out: rustc_hash::FxHashMap<SymbolId, Span>,
    }
    impl Spans<'_> {
        fn list(&mut self, statements: &[Statement<'_>]) {
            self.listed.extend(
                statements
                    .iter()
                    .filter(|s| matches!(s, Statement::FunctionDeclaration(_)))
                    .map(GetSpan::span),
            );
        }
    }
    impl<'a> VisitJs<'a> for Spans<'_> {
        untwist_core::hooks!(visit_program, visit_function_body, visit_function);

        fn visit_program(&mut self, it: &Program<'a>) {
            self.list(&it.body);
            walk_js::walk_program(self, it);
        }

        fn visit_function_body(&mut self, it: &FunctionBody<'a>) {
            self.list(&it.statements);
            walk_js::walk_function_body(self, it);
        }

        fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
            let direct = it.is_declaration()
                && self.listed.contains(&it.span)
                && !declared_in_block(self.scoping, it.scope_id.get());
            if let (true, Some(symbol)) = (direct, it.id.as_ref().and_then(|id| id.symbol_id.get()))
            {
                self.out.insert(symbol, it.span);
            }
            walk_js::walk_function(self, it, flags);
        }
    }
    let mut spans = Spans {
        scoping,
        listed: rustc_hash::FxHashSet::default(),
        out: rustc_hash::FxHashMap::default(),
    };
    spans.visit_program(program);
    spans.out
}

const NEVER_PRINTED: &str = " ";
const STRIPPING_READS: [&str; 2] = [
    r#""|\\n|;|,|\\{|\\}|\\(|\\)|\\.|\\[|\\]","g")"#,
    r#"'|\\n|;|,|\\{|\\}|\\(|\\)|\\.|\\[|\\]','g')"#,
];

pub(super) struct CheckedText {
    pub(super) test: Span,
    pub(super) text: String,
    pub(super) verbatim: bool,
    pub(super) decoded_from: Option<String>,
    pub(super) look: usize,
}

thread_local! {
    static KEPT_TEXTS: RefCell<Vec<CheckedText>> = const { RefCell::new(Vec::new()) };
    static HIDDEN_READ: Cell<bool> = const { Cell::new(false) };
}

pub fn integrity_text_changed(input: &str, output: &str, kind: SourceType) -> bool {
    KEPT_TEXTS.with(|kept| {
        let kept = kept.borrow();
        !kept.is_empty()
            && !(reads_the_same_texts(&kept, output, kind)
                && decoded_texts_were_there(&kept, input, kind))
    })
}

pub fn look_after_decoding(program: &Program<'_>, scoping: &Scoping) {
    if !HIDDEN_READ.with(Cell::take) {
        return;
    }
    let locks = source_locks(program, scoping).traced;
    if locks.is_empty() {
        return;
    }
    let names = Functions::of(program);
    let from: Vec<String> = locks
        .iter()
        .map(|lock| names.name_at(lock.checked).unwrap_or_default().to_string())
        .collect();
    let checked = traced_texts(program.source_text, locks)
        .into_iter()
        .zip(from)
        .map(|(checked, name)| CheckedText {
            decoded_from: Some(name),
            ..checked
        })
        .collect();
    keep_checked_texts(checked);
}

pub fn forget_kept_integrity() {
    HIDDEN_READ.with(|hidden| hidden.set(false));
    KEPT_TEXTS.with(|kept| drop(std::mem::take(&mut *kept.borrow_mut())));
}

fn keep_checked_texts(texts: Vec<CheckedText>) {
    KEPT_TEXTS.with(|kept| {
        let mut kept = kept.borrow_mut();
        let look = kept.last().map_or(0, |last| last.look + 1);
        kept.extend(texts.into_iter().map(|text| CheckedText { look, ..text }));
    });
}

fn forget_checked_texts(removed: &[Span]) {
    KEPT_TEXTS.with(|kept| {
        kept.borrow_mut()
            .retain(|checked| !removed.contains(&checked.test));
    });
}

fn unlisted_targets(program: &Program<'_>, scoping: &Scoping, found: &[Guard]) -> Vec<CheckedText> {
    let functions = function_spans(program, scoping);
    found
        .iter()
        .map(|guard| CheckedText {
            test: guard.test,
            text: match functions.get(&guard.target) {
                Some(span) => hashed(program.source_text, *span),
                None => NEVER_PRINTED.to_string(),
            },
            verbatim: false,
            decoded_from: None,
            look: 0,
        })
        .collect()
}

fn strips_sensitive(reader: &str) -> bool {
    let reader: String = reader.chars().filter(|c| !c.is_whitespace()).collect();
    STRIPPING_READS.iter().any(|read| reader.contains(read))
}

fn traced_texts(source: &str, locks: Vec<SourceLock>) -> Vec<CheckedText> {
    locks
        .into_iter()
        .map(|lock| {
            let strips = lock
                .reader
                .is_some_and(|reader| strips_sensitive(text_of(source, reader)));
            CheckedText {
                test: lock.test,
                text: match strips {
                    true => hashed(source, lock.checked),
                    false => text_of(source, lock.checked).to_string(),
                },
                verbatim: !strips,
                decoded_from: None,
                look: 0,
            }
        })
        .collect()
}

fn stored_texts(source: &str, stored: &[StoredHash]) -> Vec<CheckedText> {
    stored
        .iter()
        .map(|stored| CheckedText {
            test: stored.test,
            text: hashed(source, stored.checked),
            verbatim: false,
            decoded_from: None,
            look: 0,
        })
        .collect()
}

struct Analysed {
    plan: Result<Plan, &'static str>,
    unlisted: Vec<CheckedText>,
}

fn found_guards(program: &Program<'_>, scoping: &Scoping) -> Option<(Region, Vec<Guard>)> {
    if has_module_syntax(program) {
        return None;
    }
    let region = find_region(program, scoping, &names(program, scoping))?;
    let mut guards = Guards {
        scoping,
        hash: region.hash,
        found: Vec::new(),
    };
    guards.visit_program(program);
    Some((region, guards.found))
}

fn analyse(
    program: &Program<'_>,
    scoping: &Scoping,
    (nested_root, lane_trusts_the_cache): (bool, bool),
) -> Analysed {
    let Some((region, found)) = found_guards(program, scoping) else {
        return Analysed {
            plan: Ok(Plan::default()),
            unlisted: Vec::new(),
        };
    };
    Analysed {
        plan: judge(
            program,
            scoping,
            (nested_root, lane_trusts_the_cache),
            (&region, &found),
        ),
        unlisted: unlisted_targets(program, scoping, &found),
    }
}

pub(super) fn checks_of(program: &Program<'_>, scoping: &Scoping) -> Vec<(Span, Option<Span>)> {
    let SourceLocks { traced, stored, .. } = source_locks(program, scoping);
    let traced = traced.iter().map(|lock| (lock.test, Some(lock.checked)));
    let stored = stored.iter().map(|lock| (lock.test, Some(lock.checked)));
    let mut checks: Vec<(Span, Option<Span>)> = traced.chain(stored).collect();
    if let Some((_, guards)) = found_guards(program, scoping) {
        let functions = function_spans(program, scoping);
        checks.extend(
            guards
                .iter()
                .map(|guard| (guard.test, functions.get(&guard.target).copied())),
        );
    }
    checks
}

fn judge(
    program: &Program<'_>,
    scoping: &Scoping,
    (nested_root, lane_trusts_the_cache): (bool, bool),
    (region, found_guards): (&Region, &[Guard]),
) -> Result<Plan, &'static str> {
    let refs = scan(program, scoping);
    if refs.has_with || may_call_eval(scoping) {
        return Err("the program has a with statement or may call eval");
    }
    if !closed(&refs, scoping, region) {
        return Err("its hash functions read a name from outside");
    }
    let region_symbols: Vec<SymbolId> = scoping
        .symbol_ids()
        .filter(|s| scoping.symbol_scope_id(*s) == scoping.root_scope_id())
        .filter(|s| {
            region
                .statements
                .iter()
                .any(|span| inside(*span, scoping.symbol_span(*s)))
        })
        .collect();
    if !region_symbols.iter().all(|s| refs.stable(*s, scoping)) {
        return Err("a name of its hash functions is written elsewhere");
    }
    if !program.body[..region.last_index]
        .iter()
        .all(|s| runs_no_code(s) || region.statements.contains(&s.span()))
    {
        return Err("code before its hash functions may call a checked function");
    }
    let uses = (!lane_trusts_the_cache).then(|| HarmlessUses::of(program));
    let functions = function_spans(program, scoping);
    let mut plan = Plan::default();
    for found in found_guards {
        let Some(target) = functions.get(&found.target) else {
            return Err("a checked function is not a function declaration");
        };
        let Some(owner) = functions.get(&found.owner) else {
            return Err("a guard is not in a function declaration");
        };
        let target_uses_inside = refs.of(found.target).iter().all(|r| inside(*owner, r.span));
        let mentions = program.source_text.matches(found.key.as_str()).count();
        if FUNCTION_KEYS.contains(&found.key.as_str()) {
            return Err("a cache key is a property functions already have");
        }
        if !target_uses_inside
            || mentions != KEY_MENTIONS
            || !found.has_a_cyrb_seed()
            || refs.of(found.local).len() != 1
            || !refs.declared_once(found.local, scoping)
        {
            return Err("a checked function or its cache key is used elsewhere");
        }
        if !refs.stable(found.target, scoping) || !refs.stable(found.owner, scoping) {
            return Err("a checked function is reassigned");
        }
        if !found.passes(program.source_text, *target) {
            return Err("a checked function's source text does not hash to its expected value, so the check fails on the input");
        }
        if uses
            .as_ref()
            .is_some_and(|uses| !uses.only_call(&refs, found, *owner))
        {
            return Err(
                "code outside a guard may reach the property the guard caches its hash under",
            );
        }
        plan.tests.push(found.test);
        plan.caches.push(found.cache);
        plan.watched.extend([found.target, found.owner]);
    }
    let named: Vec<SymbolId> = region_symbols
        .iter()
        .chain(plan.watched.iter())
        .copied()
        .collect();
    if shared_elsewhere(program, scoping, nested_root, &named) {
        return Err("another input names its hash functions or a checked function");
    }
    let removed: Vec<Span> = region
        .statements
        .iter()
        .chain(plan.caches.iter())
        .copied()
        .collect();
    let unused_elsewhere = region_symbols.iter().all(|s| {
        refs.of(*s)
            .iter()
            .all(|r| removed.iter().any(|span| inside(*span, r.span)))
    });
    if unused_elsewhere {
        plan.region = region.statements.clone();
    }
    plan.symbols = region_symbols;
    Ok(plan)
}

impl<'a> Pass<'a> for RemoveIntegrity {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        match self.look {
            Look::First => self.look_first(program, cx),
            Look::Again => self.look_again(program, cx),
            Look::Settled => {}
        }
    }
}

impl RemoveIntegrity {
    fn look_first<'a>(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        let source = program.source_text;
        let SourceLocks {
            traced,
            stored,
            may_hide_a_read,
        } = source_locks(program, cx.scoping());
        if may_hide_a_read {
            HIDDEN_READ.with(|hidden| hidden.set(true));
        }
        let mut checked = traced_texts(source, traced);
        checked.extend(stored_texts(source, &stored));
        let removed = match !stored.is_empty() || untwist_core::text::contains(source, MARK) {
            true => {
                let Analysed { plan, unlisted } = analyse(
                    program,
                    cx.scoping(),
                    (cx.opts.nested_root, cx.opts.unsafe_transforms),
                );
                checked.extend(unlisted);
                remove_checks(plan, program, cx)
            }
            false => Vec::new(),
        };
        keep_checked_texts(checked);
        self.hidden = stored.into_iter().map(|stored| stored.test).collect();
        self.wait_for(&removed);
    }

    fn look_again<'a>(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        let Analysed { plan, .. } = analyse(
            program,
            cx.scoping(),
            (cx.opts.nested_root, cx.opts.unsafe_transforms),
        );
        let removed = remove_checks(plan, program, cx);
        self.wait_for(&removed);
    }

    fn wait_for(&mut self, removed: &[Span]) {
        forget_checked_texts(removed);
        self.hidden.retain(|test| !removed.contains(test));
        self.look = match self.hidden.is_empty() {
            true => Look::Settled,
            false => Look::Again,
        };
    }
}

fn remove_checks<'a>(
    plan: Result<Plan, &'static str>,
    program: &mut Program<'a>,
    cx: &mut Cx<'a, '_>,
) -> Vec<Span> {
    let plan = match plan {
        Ok(plan) if plan.tests.is_empty() && plan.region.is_empty() => {
            return Vec::new();
        }
        Ok(plan) => plan,
        Err(reason) => {
            cx.note(format!("js-confuser integrity checks kept: {reason}"), None);
            return Vec::new();
        }
    };
    let replacements: Vec<(Span, Expression<'a>)> = plan
        .tests
        .iter()
        .filter_map(|span| Some((*span, const_to_expression(&Const::Bool(true), *span, &*cx)?)))
        .collect();
    if replacements.len() != plan.tests.len() {
        return Vec::new();
    }
    let stripped: Vec<Span> = plan
        .region
        .iter()
        .chain(plan.caches.iter())
        .copied()
        .collect();
    let symbols: Vec<SymbolId> = plan
        .symbols
        .iter()
        .chain(plan.watched.iter())
        .copied()
        .collect();
    let Some(judged) = judge_replaced(program, cx, replacements, (&HASHED, &stripped), &symbols)
    else {
        return Vec::new();
    };
    if !cx.opts.unsafe_transforms && !judged.intact {
        cx.note("js-confuser integrity checks kept: the program may replace a built-in the hash reads (Math.imul, Function.prototype.toString, String.prototype.replace, RegExp)", None);
        return Vec::new();
    }
    if judged.reach.reach.is_some() || judged.reach.reach_by_code.is_some() {
        cx.note("js-confuser integrity checks kept: code may reach its hash functions or a checked function through the global object or code text", None);
        return Vec::new();
    }
    let mut folds = ExprEdits::new();
    for span in &plan.tests {
        let Some(value) = const_to_expression(&Const::Bool(true), *span, &*cx) else {
            return Vec::new();
        };
        folds.insert(*span, value);
    }
    let wanted = folds.len();
    let applied = folds.apply(program, cx.allocator(), cx.scoping_mut());
    cx.changed_by(applied);
    if applied != wanted {
        return Vec::new();
    }
    let mut removals = StmtEdits::new();
    for span in &plan.caches {
        removals.remove(*span);
    }
    if names_observed(&judged.reach) {
        cx.note("js-confuser integrity: code may observe the global object's names, so its hash functions are kept", None);
    } else {
        for span in &plan.region {
            removals.remove(*span);
        }
    }
    let removed = removals.apply(program, cx.allocator(), cx.scoping_mut());
    cx.changed_by(removed);
    if !plan.tests.is_empty() {
        cx.note(format!("{} js-confuser integrity check(s) removed: each checked function's source text hashes to its expected value, so the check passes on the input", plan.tests.len()), None);
    }
    plan.tests
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCK: &str = "function hash(s){var h=7;for(var i=0;i<s.length;i++)h=h*31+s.charCodeAt(i)|0;return h}if(hash(f.toString())!==5)throw 1;";
    const FIRST: &str = "function f(){return 16}";
    const SECOND: &str = "function f(){return 0x10}";

    fn changed(kept: &str, input: &str, output: &str, decoded_from: Option<&str>) -> bool {
        forget_kept_integrity();
        keep_checked_texts(vec![CheckedText {
            test: Span::new(0, 1),
            text: kept.to_string(),
            verbatim: true,
            decoded_from: decoded_from.map(str::to_string),
            look: 0,
        }]);
        let changed = integrity_text_changed(input, output, SourceType::cjs());
        forget_kept_integrity();
        changed
    }

    #[test]
    fn a_kept_check_must_read_the_same_function_text_in_the_output() {
        let locked = |function: &str| format!("{function}{LOCK}");
        assert!(!changed(FIRST, "", &locked(FIRST), None));
        assert!(changed(FIRST, "", &locked(SECOND), None));
        assert!(changed(FIRST, "", FIRST, None));
        let copies = [
            format!("var note='{FIRST}';"),
            format!("var note=`{FIRST}`;"),
            format!("/*{FIRST}*/"),
            format!("(function(){{{FIRST}return f}})();"),
        ];
        for copy in copies {
            assert!(
                changed(FIRST, "", &format!("{}{copy}", locked(SECOND)), None),
                "{copy}"
            );
        }
    }

    #[test]
    fn an_output_that_does_not_parse_counts_as_changed() {
        let output = format!("{FIRST}{LOCK}");
        assert!(!changed(FIRST, "", &output, None));
        assert!(changed(FIRST, "", &format!("{output}}}"), None));
    }

    #[test]
    fn a_check_of_the_output_that_reads_an_unknown_text_counts_as_changed() {
        let other = "function g(){return 1}if(hash(g.toString())!==5)throw 1;";
        assert!(changed(FIRST, "", &format!("{FIRST}{LOCK}{other}"), None));
    }

    #[test]
    fn a_check_seen_in_two_looks_counts_once_and_two_checks_of_one_look_count_twice() {
        let output = format!("{FIRST}{LOCK}");
        let at = |start| CheckedText {
            test: Span::new(start, start + 1),
            text: FIRST.to_string(),
            verbatim: true,
            decoded_from: None,
            look: 0,
        };
        let changed = |looks: Vec<Vec<CheckedText>>| {
            forget_kept_integrity();
            looks.into_iter().for_each(keep_checked_texts);
            let changed = integrity_text_changed("", &output, SourceType::cjs());
            forget_kept_integrity();
            changed
        };
        assert!(!changed(vec![vec![at(0)], vec![at(5)]]));
        assert!(changed(vec![vec![at(0), at(5)]]));
    }

    #[test]
    fn a_function_a_decoded_check_reads_must_have_that_text_in_the_input() {
        let output = format!("{FIRST}{LOCK}");
        assert!(!changed(FIRST, FIRST, &output, Some("f")));
        for input in [
            SECOND.to_string(),
            format!("{SECOND}var note='{FIRST}';"),
            format!("{SECOND}(function(){{{FIRST}}})();"),
            String::new(),
        ] {
            assert!(changed(FIRST, &input, &output, Some("f")), "{input}");
        }
        assert!(changed(FIRST, FIRST, &output, Some("")));
    }
}
