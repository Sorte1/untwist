use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_span::{GetSpan, Span};
use rustc_hash::FxHashSet;
use untwist_core::pass::Cx;

pub(super) struct Remove<'c, 'a, 'x> {
    cx: &'c Cx<'a, 'x>,
    spans: &'c FxHashSet<Span>,
    pub(super) changes: usize,
}

impl<'c, 'a, 'x> Remove<'c, 'a, 'x> {
    pub(super) fn new(cx: &'c Cx<'a, 'x>, spans: &'c FxHashSet<Span>) -> Self {
        Remove {
            cx,
            spans,
            changes: 0,
        }
    }

    fn touches(&self, statement: &Statement<'a>) -> bool {
        match statement {
            Statement::VariableDeclaration(declaration) => declaration
                .declarations
                .iter()
                .any(|declarator| self.spans.contains(&declarator.span)),
            other => self.spans.contains(&other.span()),
        }
    }

    fn kept(&mut self, mut statement: Statement<'a>) -> Option<Statement<'a>> {
        if let Statement::VariableDeclaration(declaration) = &mut statement {
            let before = declaration.declarations.len();
            let spans = self.spans;
            declaration
                .declarations
                .retain(|declarator| !spans.contains(&declarator.span));
            self.changes += before - declaration.declarations.len();
            return (!declaration.declarations.is_empty()).then_some(statement);
        }
        if self.spans.contains(&statement.span()) {
            self.changes += 1;
            return None;
        }
        Some(statement)
    }
}

impl<'a> VisitMut<'a> for Remove<'_, 'a, '_> {
    fn visit_statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        if it.iter().any(|statement| self.touches(statement)) {
            let taken = it.take_in(self.cx);
            for statement in taken {
                if let Some(statement) = self.kept(statement) {
                    it.push(statement);
                }
            }
        }
        walk_mut::walk_statements(self, it);
    }
}
