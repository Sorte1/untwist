use oxc_allocator::{Allocator, CloneIn};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, walk_mut, Visit, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use untwist_core::semantic::build_scoping;
use untwist_core::semantic::builtins::{unpatched_in_every_input, Reliance};

use crate::bindings::resolved_symbol;

const FIRST_INDEX: Reliance = Reliance {
    roots: &["Array", "Object"],
    members: &[("Array", true, &["0"]), ("Object", true, &["0"])],
};

struct Texts<'s> {
    texts: FxHashMap<SymbolId, &'s str>,
}

impl<'a> Visit<'a> for Texts<'a> {
    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if it.kind == VariableDeclarationKind::Const {
            for declarator in &it.declarations {
                if let (
                    BindingPattern::BindingIdentifier(id),
                    Some(Expression::StringLiteral(text)),
                ) = (&declarator.id, &declarator.init)
                {
                    if let (Some(symbol), Some(value)) = (id.symbol_id.get(), text.value.as_str()) {
                        self.texts.insert(symbol, value);
                    }
                }
            }
        }
        walk::walk_variable_declaration(self, it);
    }
}

struct Inline<'s, 'a> {
    scoping: &'s Scoping,
    texts: FxHashMap<SymbolId, String>,
    allocator: &'a Allocator,
}

impl<'a> VisitMut<'a> for Inline<'_, 'a> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if let Expression::Identifier(id) = it {
            let text = resolved_symbol(id, self.scoping).and_then(|symbol| self.texts.get(&symbol));
            if let Some(text) = text {
                let value = self.allocator.alloc_str(text);
                *it = Expression::new_string_literal(
                    SPAN,
                    value,
                    None,
                    &oxc_ast::builder::AstBuilder::new(self.allocator),
                );
                return;
            }
        }
        walk_mut::walk_expression(self, it);
    }
}

fn constant_texts(program: &Program<'_>) -> FxHashMap<SymbolId, String> {
    let mut texts = Texts {
        texts: FxHashMap::default(),
    };
    texts.visit_program(program);
    texts
        .texts
        .into_iter()
        .map(|(symbol, text)| (symbol, text.to_string()))
        .collect()
}

pub(super) fn first_index_intact(program: &Program<'_>, scoping: &Scoping) -> bool {
    if unpatched_in_every_input(program, scoping, &FIRST_INDEX) {
        return true;
    }
    let allocator = Allocator::default();
    let mut view = program.clone_in(&allocator);
    crate::afterpack::simplify_builtin_helpers(&mut view, &allocator);
    let view_scoping = build_scoping(&view).scoping;
    let mut inline = Inline {
        scoping: &view_scoping,
        texts: constant_texts(&view),
        allocator: &allocator,
    };
    inline.visit_program(&mut view);
    let view_scoping = build_scoping(&view).scoping;
    unpatched_in_every_input(&view, &view_scoping, &FIRST_INDEX)
}
