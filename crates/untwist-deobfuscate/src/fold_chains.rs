use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashMap;
use untwist_core::ast_util::global::references_are_global;
use untwist_core::ast_util::matcher::call_parts;
use untwist_core::ast_util::prop::member_parts;
use untwist_core::pass::{Cx, ExpressionKind, ExpressionVariants, Interest, Pass};
use untwist_core::printed_slot::quotes_constant;
use untwist_core::semantic::builtins::{self, Reliance};
use untwist_core::semantic::other_inputs_given;
use untwist_eval::fold::{const_to_expression, fold_literal_chain, fold_literal_chain_expression};

use crate::calls::agnostic::{aroot_of, fold_record, ARoot, FoldRecord};
use crate::proof::has_with_statement;
use crate::proof::ProtoRoot;
use crate::string_array::bare_template_text;

pub const PASS: &str = "fold-literal-chains";

const IMPLICIT_KEYS: &[&str] = &[
    "toString",
    "valueOf",
    "@@toPrimitive",
    "constructor",
    "@@isConcatSpreadable",
    "@@iterator",
    "@@split",
    "@@replace",
    "@@match",
    "@@matchAll",
    "@@search",
    "join",
    "length",
    "exec",
    "flags",
    "lastIndex",
];

static RELIED_ON: Reliance = Reliance {
    roots: &["String", "Array", "Object", "Symbol", "Function"],
    members: &[],
};

thread_local! {
    static REFUSED_FOR_BUILTINS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CODE_TEXT: std::cell::RefCell<Option<(ProgramKey, FoldRecord)>> =
        const { std::cell::RefCell::new(None) };
    static OBJECT_MERGES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static STALE: std::cell::RefCell<Option<FoldRecord>> = const { std::cell::RefCell::new(None) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ProgramKey {
    program: usize,
    text: usize,
    len: usize,
    merges: u64,
}

impl ProgramKey {
    fn of(program: &Program<'_>) -> Self {
        Self {
            program: std::ptr::from_ref(program).addr(),
            text: program.source_text.as_ptr().addr(),
            len: program.source_text.len(),
            merges: OBJECT_MERGES.with(std::cell::Cell::get),
        }
    }
}

pub fn note_object_merges(merged: usize) {
    if merged > 0 {
        OBJECT_MERGES.with(|merges| merges.set(merges.get().wrapping_add(1)));
    }
}

pub fn forget_code_text_record() {
    CODE_TEXT.with(|held| held.borrow_mut().take());
}

fn held_code_text(key: ProgramKey) -> Option<FoldRecord> {
    CODE_TEXT.with(|held| {
        held.borrow()
            .as_ref()
            .filter(|(held, _)| *held == key)
            .map(|(_, record)| record.clone())
    })
}

fn record_for(program: &Program<'_>, scoping: &Scoping) -> FoldRecord {
    STALE.with(|held| held.borrow_mut().take());
    let key = ProgramKey::of(program);
    if let Some(held) = held_code_text(key) {
        audit_reuse(program, scoping);
        return held;
    }
    let fresh = fold_record(program, scoping);
    counted::fresh();
    let kept = fresh.code_text.then(|| (key, fresh.clone()));
    CODE_TEXT.with(|held| *held.borrow_mut() = kept);
    fresh
}

fn audit_reuse(program: &Program<'_>, scoping: &Scoping) {
    if !untwist_core::pass::skip::auditing() {
        return;
    }
    let fresh = fold_record(program, scoping);
    let stale = (!fresh.code_text).then_some(fresh);
    STALE.with(|held| *held.borrow_mut() = stale);
}

fn stale_allows(allows: impl Fn(&FoldRecord) -> bool) -> bool {
    STALE.with(|held| held.borrow().as_ref().is_some_and(allows))
}

fn refused_by_reuse(what: &str) {
    untwist_core::pass::skip::violation(format!(
        "skip audit: {PASS} refused {what} under a reused code-text fold record that a fresh record allows"
    ));
}

pub fn take_refused_for_builtins() -> bool {
    REFUSED_FOR_BUILTINS.with(|refused| refused.replace(false))
}

const BUDGET_STRIDE: usize = 1 << 10;

const SPECIES_CREATING: &[&str] = &[
    "concat", "slice", "splice", "map", "filter", "flat", "flatMap",
];

fn chain_root<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    let (callee, _) = call_parts(expr)?;
    let (object, _) = member_parts(callee)?;
    match chain_root(object) {
        Some(root) => Some(root),
        None => Some(object),
    }
}

fn chain_link<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    let (callee, _) = call_parts(expr)?;
    member_parts(callee).map(|(object, _)| object)
}

fn link_key(expr: &Expression<'_>) -> usize {
    match expr {
        Expression::CallExpression(call) => std::ptr::from_ref::<CallExpression<'_>>(call) as usize,
        _ => 0,
    }
}

fn literal_rooted(expr: &Expression<'_>, rooted: &mut FxHashMap<usize, bool>) -> Option<bool> {
    let mut object = chain_link(expr)?;
    let mut links = vec![link_key(expr)];
    let literal = loop {
        if let Some(&known) = rooted.get(links.last()?) {
            break known;
        }
        let Some(next) = chain_link(object) else {
            break is_literal_root(object);
        };
        if links.len().is_multiple_of(BUDGET_STRIDE) && untwist_core::budget::check().is_err() {
            return None;
        }
        links.push(link_key(object));
        object = next;
    };
    for link in links {
        rooted.insert(link, literal);
    }
    Some(literal)
}

fn is_literal_element(expr: &Expression<'_>) -> bool {
    matches!(
        expr,
        Expression::StringLiteral(_) | Expression::NumericLiteral(_)
    ) || bare_template_text(expr).is_some()
}

fn is_literal_root(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::StringLiteral(_) => true,
        Expression::ArrayExpression(array) => array
            .elements
            .iter()
            .all(|element| element.as_expression().is_some_and(is_literal_element)),
        other => bare_template_text(other).is_some(),
    }
}

struct ChainKeys<'k> {
    methods: Vec<std::borrow::Cow<'k, str>>,
    plain: bool,
}

fn chain_keys<'k>(expr: &'k Expression<'_>) -> ChainKeys<'k> {
    let mut keys = ChainKeys {
        methods: Vec::new(),
        plain: true,
    };
    let mut current = expr;
    while let Some((callee, arguments)) = call_parts(current) {
        let Some((object, key)) = member_parts(callee) else {
            break;
        };
        keys.methods.push(key);
        keys.plain &= arguments
            .iter()
            .all(|argument| argument.as_expression().is_some_and(is_literal_element));
        current = object;
    }
    keys
}

const STRING_PROTOTYPE_OWN: [&str; 53] = [
    "length",
    "constructor",
    "anchor",
    "at",
    "big",
    "blink",
    "bold",
    "charAt",
    "charCodeAt",
    "codePointAt",
    "concat",
    "endsWith",
    "fontcolor",
    "fontsize",
    "fixed",
    "includes",
    "indexOf",
    "isWellFormed",
    "italics",
    "lastIndexOf",
    "link",
    "localeCompare",
    "match",
    "matchAll",
    "normalize",
    "padEnd",
    "padStart",
    "repeat",
    "replace",
    "replaceAll",
    "search",
    "slice",
    "small",
    "split",
    "strike",
    "sub",
    "substr",
    "substring",
    "sup",
    "startsWith",
    "toString",
    "toWellFormed",
    "trim",
    "trimStart",
    "trimLeft",
    "trimEnd",
    "trimRight",
    "toLocaleLowerCase",
    "toLocaleUpperCase",
    "toLowerCase",
    "toUpperCase",
    "valueOf",
    "@@iterator",
];

const ARRAY_PROTOTYPE_OWN: [&str; 42] = [
    "length",
    "constructor",
    "at",
    "concat",
    "copyWithin",
    "fill",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "lastIndexOf",
    "pop",
    "push",
    "reverse",
    "shift",
    "unshift",
    "slice",
    "sort",
    "splice",
    "includes",
    "indexOf",
    "join",
    "keys",
    "entries",
    "values",
    "forEach",
    "filter",
    "flat",
    "flatMap",
    "map",
    "every",
    "some",
    "reduce",
    "reduceRight",
    "toReversed",
    "toSorted",
    "toSpliced",
    "with",
    "toLocaleString",
    "toString",
    "@@iterator",
    "@@unscopables",
];

fn any_demanded(keys: &ChainKeys<'_>, written: impl FnMut(&str) -> bool) -> bool {
    let species = keys
        .methods
        .iter()
        .any(|key| SPECIES_CREATING.contains(&key.as_ref()));
    keys.methods
        .iter()
        .map(|key| key.as_ref())
        .chain(IMPLICIT_KEYS.iter().copied())
        .chain(species.then_some("@@species"))
        .any(written)
}

const SYMBOL_ARGUMENT_METHODS: [(&str, &str); 6] = [
    ("split", "@@split"),
    ("replace", "@@replace"),
    ("replaceAll", "@@replace"),
    ("match", "@@match"),
    ("matchAll", "@@matchAll"),
    ("search", "@@search"),
];

fn root_hits(root: ProtoRoot, marker: &str, own: bool) -> bool {
    match aroot_of(root) {
        ARoot::Any => true,
        ARoot::Str => marker == "s",
        ARoot::Arr => marker == "a",
        ARoot::Obj => !own,
        ARoot::Other => false,
    }
}

fn a_hits(record: &FoldRecord, marker: &str, key: &str, own: bool) -> bool {
    record.keys.iter().any(|(name, root)| {
        root_hits(*root, marker, own)
            && match name.as_deref() {
                None => true,
                Some("__proto__") => !own,
                Some(name) => name == key,
            }
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Str,
    Arr,
    Done,
}

const STRING_RETURNS_STRING: [&str; 27] = [
    "at",
    "charAt",
    "concat",
    "padEnd",
    "padStart",
    "repeat",
    "slice",
    "substr",
    "substring",
    "toLowerCase",
    "toUpperCase",
    "toLocaleLowerCase",
    "toLocaleUpperCase",
    "trim",
    "trimStart",
    "trimEnd",
    "trimLeft",
    "trimRight",
    "toString",
    "valueOf",
    "normalize",
    "toWellFormed",
    "replace",
    "replaceAll",
    "anchor",
    "big",
    "bold",
];

fn step_demand(
    kind: Kind,
    method: &str,
    demand: &mut Vec<(&'static str, String, bool)>,
) -> Option<Kind> {
    match kind {
        Kind::Str => {
            if !STRING_PROTOTYPE_OWN.contains(&method)
                || matches!(method, "match" | "matchAll" | "search")
            {
                return None;
            }
            demand.push(("s", method.to_string(), true));
            if let Some((_, symbol)) = SYMBOL_ARGUMENT_METHODS
                .iter()
                .find(|(name, _)| *name == method)
            {
                demand.push(("s", (*symbol).to_string(), false));
            }
            Some(if method == "split" {
                Kind::Arr
            } else if STRING_RETURNS_STRING.contains(&method) {
                Kind::Str
            } else {
                Kind::Done
            })
        }
        Kind::Arr => {
            if !ARRAY_PROTOTYPE_OWN.contains(&method) {
                return None;
            }
            demand.push(("a", method.to_string(), true));
            match method {
                "join" => Some(Kind::Str),
                "toString" => {
                    demand.push(("a", "join".to_string(), true));
                    Some(Kind::Str)
                }
                "indexOf" | "lastIndexOf" | "includes" => Some(Kind::Done),
                "reverse" => Some(Kind::Arr),
                "slice" | "concat" => {
                    demand.push(("a", "constructor".to_string(), true));
                    demand.push(("a", "@@species".to_string(), false));
                    if method == "concat" {
                        demand.push(("a", "@@isConcatSpreadable".to_string(), false));
                    }
                    Some(Kind::Arr)
                }
                _ => None,
            }
        }
        Kind::Done => None,
    }
}

fn chain_demand(
    keys: &ChainKeys<'_>,
    root: &Expression<'_>,
) -> Option<Vec<(&'static str, String, bool)>> {
    let mut kind = match root {
        Expression::ArrayExpression(_) => Kind::Arr,
        _ => Kind::Str,
    };
    let mut demand = Vec::new();
    for method in keys.methods.iter().rev() {
        kind = step_demand(kind, method.as_ref(), &mut demand)?;
    }
    Some(demand)
}

fn a_patched(record: &FoldRecord, expr: &Expression<'_>, root: &Expression<'_>) -> bool {
    if record.code_text {
        return true;
    }
    let keys = chain_keys(expr);
    if !keys.plain {
        return true;
    }
    let Some(demand) = chain_demand(&keys, root) else {
        return any_demanded(&keys, |key| {
            record.keys.iter().any(|(name, _)| {
                name.as_deref()
                    .is_none_or(|name| name == key || name == "__proto__")
            })
        });
    };
    demand
        .iter()
        .any(|(marker, key, own)| a_hits(record, marker, key, *own))
}

#[cold]
#[inline(never)]
fn may_be_patched(
    expr: &Expression<'_>,
    root: &Expression<'_>,
    cx: &Cx<'_, '_>,
    a: Option<&FoldRecord>,
) -> bool {
    let code_text = cx.opts.code_text.is_marked();
    code_text || a.is_none_or(|record| a_patched(record, expr, root))
}

#[inline(never)]
fn fold_call<'a>(
    expr: &mut Expression<'a>,
    cx: &mut Cx<'a, '_>,
    (a, intact): (Option<&FoldRecord>, bool),
    rooted: &mut FxHashMap<usize, bool>,
) {
    if literal_rooted(expr, rooted) != Some(true) {
        return;
    }
    let Some(root) = chain_root(expr) else {
        return;
    };
    let Some(folded) = fold_literal_chain(expr) else {
        return;
    };
    if !references_are_global(expr, cx.scoping()) {
        return;
    }
    if may_be_patched(expr, root, cx, a) {
        if stale_allows(|fresh| !may_be_patched(expr, root, cx, Some(fresh))) {
            refused_by_reuse("a chain fold");
        }
        return;
    }
    if !intact {
        REFUSED_FOR_BUILTINS.with(|refused| refused.set(true));
        return;
    }
    let span = expr.span();
    let Some(replacement) = const_to_expression(&folded, span, &*cx) else {
        return;
    };
    if quotes_constant(cx.tcx, &replacement) {
        return;
    }
    *expr = replacement;
    cx.changed();
}

fn char_code_argument(argument: &Argument<'_>) -> bool {
    match argument
        .as_expression()
        .map(Expression::without_parentheses)
    {
        Some(Expression::NumericLiteral(_) | Expression::StringLiteral(_)) => true,
        Some(Expression::UnaryExpression(unary)) => {
            unary.operator == UnaryOperator::UnaryNegation
                && matches!(
                    unary.argument.without_parentheses(),
                    Expression::NumericLiteral(_)
                )
        }
        Some(Expression::Identifier(id)) => matches!(id.name.as_str(), "NaN" | "Infinity"),
        _ => false,
    }
}

fn is_char_code_call(expr: &Expression<'_>) -> bool {
    let Expression::CallExpression(call) = expr else {
        return false;
    };
    let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
        return false;
    };
    !call.optional
        && !member.optional
        && member.property.name == "fromCharCode"
        && matches!(member.object.without_parentheses(), Expression::Identifier(id) if id.name == "String")
        && call.arguments.iter().all(char_code_argument)
}

const CHAR_CODE_KEYS: [&str; 3] = ["String", "fromCharCode", "__proto__"];

fn char_code_patched(cx: &Cx<'_, '_>, a: Option<&FoldRecord>) -> bool {
    cx.opts.code_text.is_marked()
        || a.is_none_or(|record| {
            record.code_text
                || record.keys.iter().any(|(name, _)| {
                    name.as_deref()
                        .is_none_or(|name| CHAR_CODE_KEYS.contains(&name))
                })
        })
}

#[inline(never)]
fn fold_char_code<'a>(
    expr: &mut Expression<'a>,
    cx: &mut Cx<'a, '_>,
    (a, intact): (Option<&FoldRecord>, bool),
) {
    if !is_char_code_call(expr) || !references_are_global(expr, cx.scoping()) {
        return;
    }
    if !cx.opts.unsafe_transforms && char_code_patched(cx, a) {
        if stale_allows(|fresh| !char_code_patched(cx, Some(fresh))) {
            refused_by_reuse("a char-code fold");
        }
        return;
    }
    if !intact {
        REFUSED_FOR_BUILTINS.with(|refused| refused.set(true));
        return;
    }
    let Some(replacement) = fold_literal_chain_expression(expr, expr.span(), &*cx) else {
        return;
    };
    if quotes_constant(cx.tcx, &replacement) {
        return;
    }
    *expr = replacement;
    cx.changed();
}

pub struct FoldLiteralChains {
    eval_checked: bool,
    a: Option<FoldRecord>,
    rooted: FxHashMap<usize, bool>,
    intact: bool,
}

impl Default for FoldLiteralChains {
    fn default() -> Self {
        Self {
            eval_checked: false,
            a: None,
            rooted: FxHashMap::default(),
            intact: true,
        }
    }
}

fn builtins_intact(program: &Program<'_>, cx: &Cx<'_, '_>) -> bool {
    cx.opts.unsafe_transforms
        || !other_inputs_given()
        || builtins::unpatched_in_every_input(program, cx.scoping(), &RELIED_ON)
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(FoldLiteralChains::default())
}

fn has_direct_eval(scoping: &Scoping) -> bool {
    scoping
        .scope_descendants_from_root()
        .any(|scope| scoping.scope_flags(scope).contains(ScopeFlags::DirectEval))
}

const ACTED_ON_EXPRESSIONS: ExpressionVariants =
    ExpressionVariants::of(&[ExpressionKind::CallExpression]);

impl<'a> Pass<'a> for FoldLiteralChains {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        (Interest::ENTER_PROGRAM | Interest::EXIT_EXPRESSION).on_expressions(ACTED_ON_EXPRESSIONS)
    }

    fn requires_extended(&self) -> bool {
        true
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        self.rooted.clear();
        if !self.eval_checked {
            self.eval_checked = true;
            if has_direct_eval(cx.scoping()) || has_with_statement(cx.scoping()) {
                cx.opts.code_text.mark();
                return;
            }
        }
        let was_intact = std::mem::replace(&mut self.intact, builtins_intact(program, cx));
        if self.intact && !was_intact {
            cx.walk_whole_round();
        }
        self.a = Some(record_for(program, cx.scoping()));
    }

    fn exit_expression(&mut self, expr: &mut Expression<'a>, cx: &mut Cx<'a, '_>) {
        if !matches!(expr, Expression::CallExpression(_)) {
            return;
        }
        fold_char_code(expr, cx, (self.a.as_ref(), self.intact));
        if matches!(expr, Expression::CallExpression(_)) {
            let a = (self.a.as_ref(), self.intact);
            fold_call(expr, cx, a, &mut self.rooted);
        }
    }
}

#[cfg(not(feature = "test-hooks"))]
mod counted {
    pub(super) fn fresh() {}
}

#[cfg(feature = "test-hooks")]
pub mod counted {
    use std::cell::Cell;

    thread_local! {
        static FRESH: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn fresh() {
        FRESH.with(|fresh| fresh.set(fresh.get() + 1));
    }

    #[doc(hidden)]
    pub fn fresh_records_for_tests() -> usize {
        FRESH.with(Cell::get)
    }
}
