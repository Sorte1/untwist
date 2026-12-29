use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashSet;
use untwist_core::parse::{has_error, parse_with, SourceType};
use untwist_core::semantic::build_scoping;
use untwist_core::visit_js::{walk_js, VisitJs};

use super::integrity::{checks_of, CheckedText};
use super::integrity_guard::{hashed, text_of};

impl CheckedText {
    fn is_text_at(&self, source: &str, span: Span) -> bool {
        match self.verbatim {
            true => text_of(source, span) == self.text,
            false => hashed(source, span) == self.text,
        }
    }
}

#[derive(Default)]
pub(super) struct Functions<'a> {
    named: Vec<(&'a str, Span)>,
}

impl<'a> Functions<'a> {
    pub(super) fn of(program: &Program<'a>) -> Self {
        let mut functions = Self::default();
        functions.visit_program(program);
        functions
    }

    pub(super) fn name_at(&self, span: Span) -> Option<&'a str> {
        self.named
            .iter()
            .find(|(_, found)| *found == span)
            .map(|(name, _)| *name)
    }

    fn all_read(&self, source: &str, name: &str, checked: &CheckedText) -> bool {
        let mut same_name = self
            .named
            .iter()
            .filter(|(found, _)| *found == name)
            .peekable();
        same_name.peek().is_some() && same_name.all(|(_, span)| checked.is_text_at(source, *span))
    }
}

impl<'a> VisitJs<'a> for Functions<'a> {
    untwist_core::hooks!(visit_function, visit_variable_declarator);

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if let Some(id) = &it.id {
            self.named.push((id.name.as_str(), it.span));
        }
        walk_js::walk_function(self, it, flags);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) = (&it.id, &it.init) {
            let value = init.without_parentheses();
            if matches!(
                value,
                Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)
            ) {
                self.named.push((id.name.as_str(), value.span()));
            }
        }
        walk_js::walk_variable_declarator(self, it);
    }
}

fn count(tests: impl Iterator<Item = Span>) -> usize {
    tests.collect::<FxHashSet<Span>>().len()
}

fn times_kept(kept: &[CheckedText], checked: &CheckedText) -> usize {
    let looks: FxHashSet<usize> = kept.iter().map(|other| other.look).collect();
    let in_look = |look: usize| {
        count(
            kept.iter()
                .filter(|other| other.look == look && other.text == checked.text)
                .map(|other| other.test),
        )
    };
    looks.into_iter().map(in_look).max().unwrap_or(0)
}

pub(super) fn reads_the_same_texts(kept: &[CheckedText], output: &str, kind: SourceType) -> bool {
    let allocator = Allocator::default();
    let parsed = parse_with(&allocator, output, kind);
    if has_error(&parsed.diagnostics) {
        return false;
    }
    let scoping = build_scoping(&parsed.program).scoping;
    let printed = checks_of(&parsed.program, &scoping);
    let reads = |checked: &CheckedText, span: Option<Span>| {
        span.is_some_and(|span| checked.is_text_at(output, span))
    };
    let all_known = printed
        .iter()
        .all(|(_, span)| kept.iter().any(|checked| reads(checked, *span)));
    all_known
        && kept.iter().all(|checked| {
            let same = printed.iter().filter(|(_, span)| reads(checked, *span));
            count(same.map(|(test, _)| *test)) >= times_kept(kept, checked)
        })
}

pub(super) fn decoded_texts_were_there(
    kept: &[CheckedText],
    input: &str,
    kind: SourceType,
) -> bool {
    if kept.iter().all(|checked| checked.decoded_from.is_none()) {
        return true;
    }
    let allocator = Allocator::default();
    let parsed = parse_with(&allocator, input, kind);
    let functions = Functions::of(&parsed.program);
    !has_error(&parsed.diagnostics)
        && kept.iter().all(|checked| match &checked.decoded_from {
            Some(name) => functions.all_read(input, name, checked),
            None => true,
        })
}
