use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::{Span, SPAN};
use oxc_str::Ident;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::respan::fresh_span;

use super::shape::Masked;

pub(super) struct FunctionNames {
    params: Vec<String>,
    locals: FxHashMap<u32, String>,
}

struct Fresh {
    taken: FxHashSet<String>,
    next: usize,
}

impl Fresh {
    fn name(&mut self, prefix: &str) -> String {
        loop {
            let name = format!("{prefix}{}", self.next);
            self.next += 1;
            if self.taken.insert(name.clone()) {
                return name;
            }
        }
    }
}

pub(super) fn fresh_names(scoping: &Scoping, masked: &[Masked]) -> Vec<FunctionNames> {
    let taken: FxHashSet<String> = scoping
        .symbol_names()
        .map(str::to_string)
        .chain(
            scoping
                .root_unresolved_references()
                .keys()
                .map(|k| k.to_string()),
        )
        .collect();
    let mut fresh = Fresh { taken, next: 0 };
    masked
        .iter()
        .map(|m| FunctionNames {
            params: (0..m.params).map(|_| fresh.name("p")).collect(),
            locals: m.locals.iter().map(|i| (*i, fresh.name("v"))).collect(),
        })
        .collect()
}

pub(super) struct Unmasker<'k, 'a> {
    masked: &'k [Masked],
    names: &'k [FunctionNames],
    slots: FxHashMap<Span, &'k str>,
    functions: FxHashMap<Span, usize>,
    builder: &'k AstBuilder<'a>,
    applied: usize,
}

impl<'k, 'a> Unmasker<'k, 'a> {
    pub(super) fn new(
        masked: &'k [Masked],
        names: &'k [FunctionNames],
        builder: &'k AstBuilder<'a>,
    ) -> Self {
        let mut slots = FxHashMap::default();
        for (m, n) in masked.iter().zip(names) {
            for (span, index) in &m.slots {
                let name = match n.params.get(*index as usize) {
                    Some(name) => name.as_str(),
                    None => n.locals.get(index).map_or("", String::as_str),
                };
                slots.insert(*span, name);
            }
        }
        Unmasker {
            masked,
            names,
            slots,
            functions: masked
                .iter()
                .enumerate()
                .map(|(i, m)| (m.span, i))
                .collect(),
            builder,
            applied: 0,
        }
    }

    pub(super) fn applied(&self) -> usize {
        self.applied
    }

    fn ident(&self, name: &str) -> Ident<'a> {
        Ident::from_str_in(name, self.builder)
    }

    fn param(&self, name: &str) -> FormalParameter<'a> {
        FormalParameter::new(
            SPAN,
            AVec::new_in(self.builder),
            BindingPattern::new_binding_identifier(SPAN, self.ident(name), self.builder),
            None,
            None,
            false,
            None,
            false,
            false,
            self.builder,
        )
    }

    fn locals(&self, names: &FunctionNames) -> Option<Statement<'a>> {
        if names.locals.is_empty() {
            return None;
        }
        let mut sorted: Vec<(&u32, &String)> = names.locals.iter().collect();
        sorted.sort_unstable();
        let mut declarators = AVec::new_in(self.builder);
        for (_, name) in sorted {
            declarators.push(VariableDeclarator::new(
                SPAN,
                BindingPattern::new_binding_identifier(SPAN, self.ident(name), self.builder),
                None,
                None,
                false,
                self.builder,
            ));
        }
        Some(Statement::new_variable_declaration(
            fresh_span().unwrap_or(SPAN),
            VariableDeclarationKind::Var,
            declarators,
            false,
            self.builder,
        ))
    }

    fn head(
        &mut self,
        index: usize,
        params: &mut FormalParameters<'a>,
        body: &mut FunctionBody<'a>,
    ) {
        let names = &self.names[index];
        let mut items = AVec::new_in(self.builder);
        for name in &names.params {
            items.push(self.param(name));
        }
        params.items = items;
        params.rest = None;
        if let Some(length) = self.masked[index].length_statement {
            body.statements
                .retain(|s| oxc_span::GetSpan::span(s) != length);
        }
        if let Some(declaration) = self.locals(names) {
            body.statements.insert(0, declaration);
        }
        self.applied += 1;
    }
}

impl<'a> VisitMut<'a> for Unmasker<'_, 'a> {
    fn visit_function(&mut self, it: &mut Function<'a>, flags: ScopeFlags) {
        if let (Some(index), Some(body)) = (self.functions.get(&it.span).copied(), it.body.as_mut())
        {
            self.head(index, &mut it.params, body);
        }
        walk_mut::walk_function(self, it, flags);
    }

    fn visit_arrow_function_expression(&mut self, it: &mut ArrowFunctionExpression<'a>) {
        if let (Some(index), ArrowFunctionBody::FunctionBody(body)) =
            (self.functions.get(&it.span).copied(), &mut it.body)
        {
            self.head(index, &mut it.params, body);
        }
        walk_mut::walk_arrow_function_expression(self, it);
    }

    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        let span = match it {
            Expression::ComputedMemberExpression(member) => Some(member.span),
            Expression::StaticMemberExpression(member) => Some(member.span),
            _ => None,
        };
        if let Some(name) = span.and_then(|span| self.slots.get(&span).copied()) {
            let span = span.unwrap_or(SPAN);
            *it = Expression::new_identifier(span, self.ident(name), self.builder);
            return;
        }
        walk_mut::walk_expression(self, it);
    }

    fn visit_simple_assignment_target(&mut self, it: &mut SimpleAssignmentTarget<'a>) {
        let span = match it {
            SimpleAssignmentTarget::ComputedMemberExpression(member) => Some(member.span),
            SimpleAssignmentTarget::StaticMemberExpression(member) => Some(member.span),
            _ => None,
        };
        if let Some((span, name)) = span.and_then(|span| Some((span, *self.slots.get(&span)?))) {
            *it = SimpleAssignmentTarget::new_assignment_target_identifier(
                span,
                self.ident(name),
                self.builder,
            );
            return;
        }
        walk_mut::walk_simple_assignment_target(self, it);
    }
}
