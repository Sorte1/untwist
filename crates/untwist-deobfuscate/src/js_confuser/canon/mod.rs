mod expr;

pub(super) use expr::string_constant;
mod lets;
mod stmt;

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_eval::fold::Const;

use super::slots::SlotKeys;
use super::tokens::{render, Token};

pub(super) const TABLE: &str = "%TABLE%";

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Id {
    Symbol(SymbolId),
    Named(u32),
    Slot(SymbolId, u32),
}

enum Piece {
    Tok(Token),
    Id(Id),
    Label(String),
    Vars(Vec<Id>),
}

#[derive(Clone, Copy)]
pub(super) struct Lens<'s> {
    pub(super) scoping: &'s Scoping,
    pub(super) literals: Option<(SymbolId, &'s [Const])>,
    pub(super) noops: &'s FxHashSet<SymbolId>,
    pub(super) template: bool,
}

struct Mask {
    params: u32,
    locals: Vec<u32>,
}

struct Frame {
    start: usize,
    scope: Option<oxc_syntax::scope::ScopeId>,
    params: std::ops::Range<usize>,
    hoists: bool,
    lets: FxHashSet<SymbolId>,
}

struct Canon<'s> {
    lens: Lens<'s>,
    out: Vec<Piece>,
    masks: FxHashMap<SymbolId, Mask>,
    vars: Vec<Vec<Id>>,
    skip: Vec<usize>,
    slot_keys: SlotKeys,
    frames: Vec<Frame>,
    params: Vec<SymbolId>,
    top: bool,
    failed: bool,
}

pub(super) fn statements(list: &[Statement<'_>], lens: Lens<'_>) -> Option<Vec<Token>> {
    let mut canon = Canon::new(lens);
    canon.vars.push(Vec::new());
    for statement in list {
        canon.statement(statement);
    }
    let top = canon.vars.pop().unwrap_or_default();
    canon.out.push(Piece::Vars(top));
    canon.finish()
}

pub(super) fn rendered_effect(expr: &Expression<'_>, lens: Lens<'_>) -> Option<String> {
    let mut canon = Canon::new(lens);
    canon.vars.push(Vec::new());
    canon.effect(expr);
    let top = canon.vars.pop().unwrap_or_default();
    canon.out.push(Piece::Vars(top));
    canon.finish().map(|tokens| render(&tokens))
}

pub(super) fn rendered_function(function: &Function<'_>, lens: Lens<'_>) -> Option<String> {
    let mut canon = Canon::new(lens);
    canon.vars.push(Vec::new());
    canon.function(function);
    let top = canon.vars.pop().unwrap_or_default();
    canon.out.push(Piece::Vars(top));
    canon.finish().map(|tokens| render(&tokens))
}

pub(super) fn rendered(list: &[Statement<'_>], lens: Lens<'_>) -> Option<String> {
    statements(list, lens).map(|tokens| render(&tokens))
}

fn named_index(name: &str) -> Option<u32> {
    let digits = name.strip_prefix('$')?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

fn ordered_vars(vars: Vec<Id>, numbers: &FxHashMap<Id, usize>) -> Vec<Id> {
    let mut seen: FxHashSet<Id> = FxHashSet::default();
    let mut unique: Vec<Id> = vars.into_iter().filter(|id| seen.insert(*id)).collect();
    unique.sort_by_key(|id| numbers.get(id).copied().unwrap_or(usize::MAX));
    unique
}

impl<'s> Canon<'s> {
    fn new(lens: Lens<'s>) -> Self {
        Canon {
            lens,
            out: Vec::new(),
            masks: FxHashMap::default(),
            vars: Vec::new(),
            skip: Vec::new(),
            slot_keys: SlotKeys::default(),
            frames: Vec::new(),
            params: Vec::new(),
            top: false,
            failed: false,
        }
    }

    fn fail(&mut self) {
        self.failed = true;
    }

    fn word(&mut self, word: &'static str) {
        self.out.push(Piece::Tok(Token::Word(word)));
    }

    fn punct(&mut self, punct: &str) {
        self.out.push(Piece::Tok(Token::Punct(punct.to_string())));
    }

    fn name(&mut self, name: &str) {
        self.out.push(Piece::Tok(Token::Name(name.to_string())));
    }

    fn id(&mut self, id: Id) {
        self.out.push(Piece::Id(id));
    }

    fn label(&mut self, name: &str) {
        self.out.push(Piece::Label(name.to_string()));
    }

    fn declare_var(&mut self, id: Id) {
        match self.vars.last_mut() {
            Some(frame) => frame.push(id),
            None => self.failed = true,
        }
    }

    fn finish(self) -> Option<Vec<Token>> {
        if self.failed {
            return None;
        }
        let mut numbers: FxHashMap<Id, usize> = FxHashMap::default();
        let mut labels: FxHashMap<String, usize> = FxHashMap::default();
        let mut tokens = Vec::with_capacity(self.out.len());
        let number = |id: Id, numbers: &mut FxHashMap<Id, usize>| {
            let next = numbers.len();
            Token::Name(format!("${}", numbers.entry(id).or_insert(next)))
        };
        for piece in self.out {
            match piece {
                Piece::Tok(token) => tokens.push(token),
                Piece::Id(id) => tokens.push(number(id, &mut numbers)),
                Piece::Label(name) => {
                    let next = labels.len();
                    tokens.push(Token::Name(format!(
                        "@{}",
                        labels.entry(name).or_insert(next)
                    )));
                }
                Piece::Vars(vars) if vars.is_empty() => {}
                Piece::Vars(vars) => {
                    tokens.push(Token::Word("var"));
                    for (index, id) in ordered_vars(vars, &numbers).into_iter().enumerate() {
                        if index > 0 {
                            tokens.push(Token::Punct(",".to_string()));
                        }
                        tokens.push(number(id, &mut numbers));
                    }
                    tokens.push(Token::Punct(";".to_string()));
                }
            }
        }
        Some(tokens)
    }

    fn reference(&mut self, id: &IdentifierReference<'_>) {
        let symbol = id
            .reference_id
            .get()
            .map(|r| self.lens.scoping.get_reference(r).symbol_id());
        match symbol {
            None => self.fail(),
            Some(Some(symbol)) if self.masks.contains_key(&symbol) => self.fail(),
            Some(Some(symbol)) => self.id(Id::Symbol(symbol)),
            Some(None) => self.free(&id.name),
        }
    }

    fn free(&mut self, name: &str) {
        if name == "arguments" && !self.masks.is_empty() {
            self.fail();
            return;
        }
        match named_index(name).filter(|_| self.lens.template) {
            Some(index) => self.id(Id::Named(index)),
            None => self.name(name),
        }
    }

    fn binding(&mut self, id: &BindingIdentifier<'_>) {
        match id.symbol_id.get() {
            Some(symbol) if !self.masks.contains_key(&symbol) => self.id(Id::Symbol(symbol)),
            _ => self.fail(),
        }
    }

    fn binding_id(&mut self, pattern: &BindingPattern<'_>) -> Option<Id> {
        match pattern {
            BindingPattern::BindingIdentifier(id) => id.symbol_id.get().map(Id::Symbol),
            _ => None,
        }
    }

    fn symbol_of(&self, expr: &Expression<'_>) -> Option<SymbolId> {
        match expr.without_parentheses() {
            Expression::Identifier(id) => self
                .lens
                .scoping
                .get_reference(id.reference_id.get()?)
                .symbol_id(),
            _ => None,
        }
    }

    fn constant(&mut self, value: &Const) {
        match value {
            Const::Num(n) if *n < 0.0 || (*n == 0.0 && n.is_sign_negative()) => {
                self.punct("(");
                self.punct("-");
                self.out.push(Piece::Tok(Token::Num((-n).to_bits())));
                self.punct(")");
            }
            Const::Num(n) => self.out.push(Piece::Tok(Token::Num(n.to_bits()))),
            Const::Str(text) => self
                .out
                .push(Piece::Tok(Token::Str(text.encode_utf16().collect()))),
            Const::Bool(true) => self.word("true"),
            Const::Bool(false) => self.word("false"),
            Const::Null => self.word("null"),
            Const::Undefined => {
                self.punct("(");
                self.word("void");
                self.out.push(Piece::Tok(Token::Num(0f64.to_bits())));
                self.punct(")");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use oxc_allocator::Allocator;
    use untwist_core::parse::parse_program;
    use untwist_core::semantic::build_scoping;

    use super::super::names::names;
    use super::rendered;

    fn canonical(source: &str) -> Option<String> {
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, source);
        let sem = build_scoping(&parsed.program);
        let names = names(&parsed.program, &sem.scoping);
        rendered(&parsed.program.body, names.lens())
    }

    fn same(a: &str, b: &str) {
        assert_eq!(canonical(a), canonical(b));
        assert!(canonical(a).is_some());
    }

    fn differ(a: &str, b: &str) {
        assert_ne!(canonical(a), canonical(b));
    }

    #[test]
    fn calls_of_a_proven_no_op_and_sequences_become_statements() {
        same(
            "function s(){} function f(a){ s(a = 1, a++); return a }",
            "function s(){} function f(a){ a = 1; a++; return a }",
        );
        same(
            "function s(){ s = function(){} } function f(a){ s(a = 1), a++; return a }",
            "function s(){ s = function(){} } function f(a){ a = 1; a++; return a }",
        );
    }

    #[test]
    fn calls_of_a_function_that_does_something_stay_calls() {
        differ(
            "function s(){ log() } function f(a){ s(a = 1); return a }",
            "function s(){ log() } function f(a){ a = 1; return a }",
        );
        differ(
            "function s(){} s = g; function f(a){ s(a = 1); return a }",
            "function s(){} s = g; function f(a){ a = 1; return a }",
        );
        differ(
            "{ function s(){} } function f(a){ s(a = 1); return a }",
            "{ function s(){} } function f(a){ a = 1; return a }",
        );
    }

    #[test]
    fn where_a_var_is_declared_does_not_change_the_normal_form() {
        same(
            "function f(){ var a = 1, b; for (var i = 0; i < 2; i++) b = i; return a + b }",
            "function f(){ var a, b, i; a = 1; i = 0; for (; i < 2; i++) { b = i } return a + b }",
        );
        same(
            "function f(o){ l: for (var k in o) { continue l } }",
            "function f(o){ var k; l: for (k in o) continue l; }",
        );
    }

    #[test]
    fn lexical_declarations_and_loop_heads_keep_their_meaning() {
        differ(
            "function f(){ for (let i = 0; i < 1; i++) {} }",
            "function f(){ var i; i = 0; for (; i < 1; i++) {} }",
        );
        differ(
            "function f(a, b){ for (a = 1, b = 2; ;) {} }",
            "function f(a, b){ for (a = 1; b = 2;) {} }",
        );
        differ(
            "function f(){ var a; return a }",
            "function f(){ return a }",
        );
    }

    #[test]
    fn a_masked_rest_array_reads_like_named_parameters_and_locals() {
        same(
            "function f(...r){ r.length = 2; r[3] = r[0] + r[1]; return r[3] }",
            "function f(a, b){ var c; c = a + b; return c }",
        );
        assert_eq!(
            canonical("function f(...r){ r.length = 1; return r }"),
            None
        );
        assert_eq!(
            canonical("function f(...r){ r.length = 1; return arguments[0] + r[0] }"),
            None
        );
        differ(
            "function f(...r){ return r[0] }",
            "function f(a){ return a }",
        );
    }

    #[test]
    fn minified_literals_read_as_the_values_they_are() {
        same(
            "function f(o){ o.a = !0; o.b = !1; o.c = void 0; o['d'] = 1 }",
            "function f(o){ o.a = true; o.b = false; o.c = void 0; o.d = 1 }",
        );
    }

    #[test]
    fn branches_written_as_expressions_read_as_if_statements() {
        same(
            "function f(c){ c ? a() : b(); c && a(); c || b(); return c ? 1 : 2 }",
            "function f(c){ if (c) a(); else b(); if (c) { a() } if (!c) b(); if (c) return 1; else return 2 }",
        );
        differ("function f(c){ c ?? a() }", "function f(c){ if (c) a() }");
    }

    #[test]
    fn the_global_undefined_reads_as_void_0_and_a_local_one_does_not() {
        same(
            "function f(o){ o.a = undefined }",
            "function f(o){ o.a = void 0 }",
        );
        differ(
            "function f(o, undefined){ o.a = undefined }",
            "function f(o, undefined){ o.a = void 0 }",
        );
    }

    #[test]
    fn masked_locals_may_be_named_or_negative_keys() {
        same(
            "function f(...r){ r.length = 1; r.a = r[0]; r[-4] = r.a + 1; return r[-4] }",
            "function f(p){ var a, b; a = p; b = a + 1; return b }",
        );
        assert_eq!(
            canonical("function f(...r){ r.length = 1; r.push(r[0]); return r }"),
            None
        );
    }

    #[test]
    fn leading_lets_of_a_function_body_read_like_vars() {
        same(
            "function f(a){ let i; let c = void 0; let n = a.length; i = 0; c = a[i]; return c + n }",
            "function f(a){ n = a.length; i = 0; c = a[i]; return c + n; var n, i, c }",
        );
        differ(
            "function f(a){ let n = a.length; let i = n; return i }",
            "function f(a){ n = a.length; i = n; return i; var n, i }",
        );
        differ(
            "function f(a){ g(); let n = a.length; return n }",
            "function f(a){ g(); n = a.length; return n; var n }",
        );
    }

    #[test]
    fn strings_split_into_a_sum_read_as_the_joined_string() {
        same(
            "function f(o){ return typeof o[\"constr\" + \"uctor\"] === \"undefi\" + \"ned\" }",
            "function f(o){ return typeof o.constructor === \"undefined\" }",
        );
        differ(
            "function f(o){ return o[\"a\" + 1] }",
            "function f(o){ return o.a1 }",
        );
    }

    #[test]
    fn a_logical_assignment_to_a_plain_target_reads_as_its_logical_form() {
        same(
            "function f(o, k, g){ return o[k] ||= g(k) }",
            "function f(o, k, g){ return o[k] || (o[k] = g(k)) }",
        );
        same(
            "function f(a, g){ return a &&= g() }",
            "function f(a, g){ return a && (a = g()) }",
        );
        same(
            "function f(o, g){ return o.a ??= g() }",
            "function f(o, g){ return o.a ?? (o.a = g()) }",
        );
        differ(
            "function f(o, g){ return o[g()] ||= 1 }",
            "function f(o, g){ return o[g()] || (o[g()] = 1) }",
        );
        differ(
            "function f(o, g){ return g().a ||= 1 }",
            "function f(o, g){ return g().a || (g().a = 1) }",
        );
    }

    #[test]
    fn an_undefined_store_to_a_local_whose_declaration_span_was_synthesised_is_dropped() {
        let source = "function f(){ var a, b; a = void 0; b = 2; return a }";
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, source);
        let mut scoping = build_scoping(&parsed.program).scoping;
        let a = scoping
            .symbol_ids()
            .find(|s| scoping.symbol_name(*s) == "a")
            .unwrap();
        scoping.set_symbol_span(a, oxc_span::Span::new(0, 0));
        let names = names(&parsed.program, &scoping);
        assert_eq!(
            rendered(&parsed.program.body, names.lens()),
            canonical("function f(){ var a, b; b = 2; return a }")
        );
    }

    #[test]
    fn an_undefined_store_to_an_untouched_local_at_the_top_is_dropped() {
        same(
            "function f(){ var a, b; a = void 0; b = 2; return a }",
            "function f(){ var a, b; b = 2; return a }",
        );
        differ(
            "function f(){ var a = 1; a = void 0; return a }",
            "function f(){ var a = 1; return a }",
        );
        differ(
            "function f(){ var a; g(); a = void 0; return a; function g(){ a = 1 } }",
            "function f(){ var a; g(); return a; function g(){ a = 1 } }",
        );
        differ(
            "function f(p){ p = void 0; return p }",
            "function f(p){ return p }",
        );
    }
}
