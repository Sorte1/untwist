use super::positions::{CalleeKey, Consumed};
use super::*;
use oxc_semantic::SemanticBuilder;
use untwist_core::semantic::builtins::{unpatched_in_every_input, Reliance};

const STRING_METHODS: [&str; 30] = [
    "at",
    "charAt",
    "charCodeAt",
    "codePointAt",
    "concat",
    "endsWith",
    "includes",
    "indexOf",
    "lastIndexOf",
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
    "split",
    "startsWith",
    "substr",
    "substring",
    "toLowerCase",
    "toString",
    "toUpperCase",
    "trim",
    "trimEnd",
    "trimStart",
];

static STRING_PROTOTYPE: Reliance = Reliance {
    roots: &["String"],
    members: &[("String", true, &STRING_METHODS)],
};

pub(super) type Elements<'p> = oxc_allocator::Vec<'p, ArrayExpressionElement<'p>>;

fn element_text<'k>(elements: Option<&&'k Elements<'k>>, index: usize) -> Option<&'k str> {
    match elements?.get(index)? {
        ArrayExpressionElement::StringLiteral(text) => text.value.as_str(),
        _ => None,
    }
}

pub(super) struct Bases<'c, 'p> {
    pub(super) program: &'p Program<'p>,
    pub(super) consumed: &'c Consumed,
    pub(super) elements: FxHashMap<Span, &'p Elements<'p>>,
    pub(super) intact: Option<bool>,
}

pub(super) fn key_texts(
    checked: &[(Span, &[(Span, usize)])],
    consumed: &Consumed,
    elements: &FxHashMap<Span, &Elements<'_>>,
) -> Vec<(Span, String)> {
    if consumed.method_bases.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (statement, indices) in checked {
        let strings = elements.get(statement);
        for (span, index) in *indices {
            if let Some(text) = element_text(strings, *index) {
                out.push((*span, text.to_string()));
            }
        }
    }
    out
}

fn intact_with_keys<'a>(program: &Program<'_>, keys: &[(Span, String)], cx: &Cx<'a, '_>) -> bool {
    let mut clone = program.clone_in(cx.allocator());
    let mut scoping = SemanticBuilder::new().build(&clone).semantic.into_scoping();
    let mut edits = ExprEdits::new();
    for (span, text) in keys {
        let value = Str::from_str_in(text, cx);
        edits.insert(
            *span,
            Expression::new_string_literal(*span, value, None, cx),
        );
    }
    if edits.apply(&mut clone, cx.allocator(), &mut scoping) != keys.len() {
        return false;
    }
    let scoping = SemanticBuilder::new().build(&clone).semantic.into_scoping();
    unpatched_in_every_input(&clone, &scoping, &STRING_PROTOTYPE)
}

impl<'p> Bases<'_, 'p> {
    fn method<'k>(
        &self,
        key: &'k CalleeKey,
        indices: &[(Span, usize)],
        strings: Option<&&'p Elements<'p>>,
    ) -> Option<&'k str>
    where
        'p: 'k,
    {
        match key {
            CalleeKey::Name(name) => Some(name.as_str()),
            CalleeKey::Read(span) => {
                let (_, index) = indices.iter().find(|(read, _)| read == span)?;
                element_text(strings, *index)
            }
            CalleeKey::Unknown => None,
        }
    }

    fn string_methods_intact(&mut self, keys: &[(Span, String)], cx: &Cx<'_, '_>) -> bool {
        if cx.opts.unsafe_transforms {
            return true;
        }
        let program = self.program;
        *self.intact.get_or_insert_with(|| {
            unpatched_in_every_input(program, cx.scoping(), &STRING_PROTOTYPE)
                || (!keys.is_empty() && intact_with_keys(program, keys, cx))
        })
    }

    fn keeps(
        &mut self,
        (span, index): (Span, usize),
        (statement, indices): (Span, &[(Span, usize)]),
        (keys, cx): (&[(Span, String)], &Cx<'_, '_>),
    ) -> bool {
        if !self.consumed.any.contains(&span) {
            return false;
        }
        let strings = self.elements.get(&statement).copied();
        let strings = strings.as_ref();
        if self.consumed.called.contains(&span) || element_text(strings, index).is_none() {
            return true;
        }
        let Some(key) = self.consumed.method_bases.get(&span) else {
            return false;
        };
        let known = self
            .method(key, indices, strings)
            .is_some_and(|name| STRING_METHODS.contains(&name));
        !known || !self.string_methods_intact(keys, cx)
    }

    pub(super) fn kept_read(
        &mut self,
        (statement, indices): (Span, &[(Span, usize)]),
        (keys, cx): (&[(Span, String)], &Cx<'_, '_>),
    ) -> Option<Span> {
        indices
            .iter()
            .find(|read| self.keeps(**read, (statement, indices), (keys, cx)))
            .map(|(span, _)| *span)
    }
}
