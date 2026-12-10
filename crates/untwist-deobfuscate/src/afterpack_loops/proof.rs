use oxc_allocator::{Allocator, CloneIn};
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use untwist_core::semantic::build_scoping;
use untwist_core::semantic::builtins::{unpatched_in_every_input, Reliance};

use crate::bindings::resolved_symbol;
use crate::hooked::{Hooks, HooksMut};

const FIRST_INDEX: Reliance = Reliance {
    roots: &["Array", "Object"],
    members: &[("Array", true, &["0"]), ("Object", true, &["0"])],
};

struct Inline<'s, 'a> {
    scoping: &'s Scoping,
    texts: FxHashMap<SymbolId, String>,
    allocator: &'a Allocator,
}

impl<'a> Inline<'_, 'a> {
    fn replaced(&self, it: &mut Expression<'a>) -> bool {
        let Expression::Identifier(id) = it else {
            return false;
        };
        let text = resolved_symbol(id, self.scoping).and_then(|symbol| self.texts.get(&symbol));
        let Some(text) = text else {
            return false;
        };
        let value = self.allocator.alloc_str(text);
        *it = Expression::new_string_literal(
            SPAN,
            value,
            None,
            &oxc_ast::builder::AstBuilder::new(self.allocator),
        );
        true
    }

    fn run(&self, program: &mut Program<'a>) {
        let mut expression = |it: &mut Expression<'a>| !self.replaced(it);
        HooksMut {
            expression: Some(&mut expression),
            ..HooksMut::default()
        }
        .visit_program(program);
    }
}

fn constant_texts(program: &Program<'_>) -> FxHashMap<SymbolId, String> {
    let mut texts = FxHashMap::default();
    let mut declaration = |it: &VariableDeclaration<'_>| {
        if it.kind != VariableDeclarationKind::Const {
            return;
        }
        for declarator in &it.declarations {
            if let (BindingPattern::BindingIdentifier(id), Some(Expression::StringLiteral(text))) =
                (&declarator.id, &declarator.init)
            {
                if let (Some(symbol), Some(value)) = (id.symbol_id.get(), text.value.as_str()) {
                    texts.insert(symbol, value.to_string());
                }
            }
        }
    };
    Hooks {
        declaration: Some(&mut declaration),
        ..Hooks::default()
    }
    .visit_program(program);
    texts
}

pub(super) fn first_index_intact(program: &Program<'_>, scoping: &Scoping) -> bool {
    if unpatched_in_every_input(program, scoping, &FIRST_INDEX) {
        return true;
    }
    let allocator = Allocator::default();
    let mut view = program.clone_in(&allocator);
    crate::afterpack::simplify_builtin_helpers(&mut view, &allocator);
    let view_scoping = build_scoping(&view).scoping;
    Inline {
        scoping: &view_scoping,
        texts: constant_texts(&view),
        allocator: &allocator,
    }
    .run(&mut view);
    let view_scoping = build_scoping(&view).scoping;
    unpatched_in_every_input(&view, &view_scoping, &FIRST_INDEX)
}
