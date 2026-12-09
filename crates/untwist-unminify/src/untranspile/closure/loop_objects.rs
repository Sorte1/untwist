use oxc_allocator::{GetAllocator, TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_span::{Span, SPAN};
use oxc_str::Ident;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;

use crate::notes::UNTRANSPILE_CLOSURE_LOOP_KEPT;

use super::loop_body::declare_body;
use super::loop_facts::{gather, Facts};

struct Rewrite<'f, 'c, 'a, 'x> {
    facts: &'f Facts,
    names: Vec<FxHashMap<String, String>>,
    iifes: FxHashSet<Span>,
    cx: &'c Cx<'a, 'x>,
    changes: usize,
    listed: bool,
    hoisted: Option<Statement<'a>>,
}

fn ident<'a>(name: &str, cx: &Cx<'a, '_>) -> Ident<'a> {
    let text: &'a str = GetAllocator::allocator(cx).alloc_str(name);
    Ident::from(text)
}

fn unparenthesized<'k, 'a>(expression: &'k mut Expression<'a>) -> &'k mut Expression<'a> {
    match expression {
        Expression::ParenthesizedExpression(inner) => unparenthesized(&mut inner.expression),
        other => other,
    }
}

fn returned_function<'a>(call: &mut CallExpression<'a>) -> Option<Expression<'a>> {
    let Expression::FunctionExpression(function) = unparenthesized(&mut call.callee) else {
        return None;
    };
    let body = function.body.as_mut()?;
    let Some(Statement::ReturnStatement(ret)) = body.statements.first_mut() else {
        return None;
    };
    ret.argument.take()
}

impl<'a> Rewrite<'_, '_, 'a, '_> {
    fn renamed(&self, span: Span) -> Option<Ident<'a>> {
        let (index, prop) = self.facts.members.get(&span)?;
        if !self.facts.ok[*index] {
            return None;
        }
        let name = self.names[*index].get(prop)?;
        Some(ident(name, self.cx))
    }

    fn declarator(&self, name: &str, init: Option<Expression<'a>>) -> VariableDeclarator<'a> {
        let id = BindingPattern::new_binding_identifier(SPAN, ident(name, self.cx), self.cx);
        VariableDeclarator::new(SPAN, id, None, init, false, self.cx)
    }

    fn declaration(
        &self,
        kind: VariableDeclarationKind,
        declarators: impl IntoIterator<Item = VariableDeclarator<'a>>,
    ) -> oxc_allocator::Box<'a, VariableDeclaration<'a>> {
        let list = AVec::from_iter_in(declarators, self.cx);
        VariableDeclaration::boxed(SPAN, kind, list, false, self.cx)
    }

    fn head_values(&self, object: Expression<'a>) -> Vec<(String, Expression<'a>)> {
        let Expression::ObjectExpression(object) = object.into_inner_expression() else {
            return Vec::new();
        };
        object
            .unbox()
            .properties
            .into_iter()
            .filter_map(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    let property = property.unbox();
                    let name = property.key.static_name()?.as_str()?.to_string();
                    Some((name, property.value))
                }
                ObjectPropertyKind::SpreadProperty(_) => None,
            })
            .collect()
    }

    fn rebuild_init(&self, it: &mut ForStatement<'a>, index: usize) -> Option<Statement<'a>> {
        let shape = &self.facts.loops[index].shape;
        let names = &self.names[index];
        let Some(ForStatementInit::VariableDeclaration(declaration)) = it.init.take() else {
            return None;
        };
        let mut declarators: Vec<VariableDeclarator<'a>> =
            declaration.unbox().declarations.into_iter().collect();
        let after = declarators.split_off(shape.before + 1);
        let object = declarators.pop().and_then(|declarator| declarator.init);
        let before = declarators;
        if shape.heads.is_empty() {
            let kept: Vec<_> = before.into_iter().chain(after).collect();
            it.init = (!kept.is_empty()).then(|| {
                ForStatementInit::VariableDeclaration(
                    self.declaration(VariableDeclarationKind::Var, kept),
                )
            });
            return None;
        }
        let heads = object
            .map(|object| self.head_values(object))
            .unwrap_or_default();
        let lets = heads
            .into_iter()
            .map(|(prop, value)| {
                let name = names.get(&prop).map_or(prop.as_str(), String::as_str);
                self.declarator(name, Some(value))
            })
            .collect::<Vec<_>>()
            .into_iter()
            .chain(after);
        it.init = Some(ForStatementInit::VariableDeclaration(
            self.declaration(VariableDeclarationKind::Let, lets),
        ));
        (!before.is_empty()).then(|| {
            Statement::VariableDeclaration(self.declaration(VariableDeclarationKind::Var, before))
        })
    }

    fn drop_reset(&self, it: &mut ForStatement<'a>) {
        let Some(update) = it.update.take() else {
            return;
        };
        let Expression::SequenceExpression(sequence) = update else {
            return;
        };
        let mut rest: Vec<Expression<'a>> =
            sequence.unbox().expressions.into_iter().skip(1).collect();
        it.update = match rest.len() {
            0 => None,
            1 => rest.pop(),
            _ => Some(Expression::new_sequence_expression(
                SPAN,
                AVec::from_iter_in(rest, self.cx),
                self.cx,
            )),
        };
    }

    fn restructure(&mut self, statement: &mut Statement<'a>, listed: bool) {
        let Statement::ForStatement(it) = statement else {
            return;
        };
        let Some(index) = self.facts.loop_at(it.span) else {
            return;
        };
        let hoisted = self.rebuild_init(it, index);
        self.drop_reset(it);
        let shape = &self.facts.loops[index].shape;
        if !shape.bodies.is_empty() {
            let names: Vec<String> = shape
                .bodies
                .iter()
                .map(|prop| {
                    self.names[index]
                        .get(prop)
                        .cloned()
                        .unwrap_or_else(|| prop.clone())
                })
                .collect();
            declare_body(&mut it.body, &names, self.cx);
        }
        self.changes += 1;
        if listed {
            self.hoisted = hoisted;
        } else if let Some(hoisted) = hoisted {
            let looped = statement.take_in(self.cx);
            let body = AVec::from_iter_in([hoisted, looped], self.cx);
            *statement = Statement::new_block_statement(SPAN, body, self.cx);
        }
    }
}

impl<'a> VisitMut<'a> for Rewrite<'_, '_, 'a, '_> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        walk_mut::walk_expression(self, it);
        match it {
            Expression::StaticMemberExpression(member) => {
                if let Some(name) = self.renamed(member.span) {
                    *it = Expression::new_identifier(member.span, name, self.cx);
                }
            }
            Expression::CallExpression(call) if self.iifes.contains(&call.span) => {
                if let Some(inner) = returned_function(call) {
                    *it = inner;
                }
            }
            _ => {}
        }
    }

    fn visit_simple_assignment_target(&mut self, it: &mut SimpleAssignmentTarget<'a>) {
        walk_mut::walk_simple_assignment_target(self, it);
        if let SimpleAssignmentTarget::StaticMemberExpression(member) = it {
            if let Some(name) = self.renamed(member.span) {
                *it = SimpleAssignmentTarget::new_assignment_target_identifier(
                    member.span,
                    name,
                    self.cx,
                );
            }
        }
    }

    fn visit_statement(&mut self, it: &mut Statement<'a>) {
        let listed = std::mem::replace(&mut self.listed, false);
        walk_mut::walk_statement(self, it);
        self.restructure(it, listed);
    }

    fn visit_statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        let mut at = 0;
        while at < it.len() {
            self.listed = true;
            self.visit_statement(&mut it[at]);
            self.listed = false;
            if let Some(hoisted) = self.hoisted.take() {
                it.insert(at, hoisted);
                at += 1;
            }
            at += 1;
        }
    }
}

fn invent_all(facts: &Facts, cx: &mut Cx<'_, '_>) -> Option<Vec<FxHashMap<String, String>>> {
    let mut all = Vec::with_capacity(facts.loops.len());
    for (index, found) in facts.loops.iter().enumerate() {
        let mut names = FxHashMap::default();
        if facts.ok[index] {
            for prop in found.shape.heads.iter().chain(&found.shape.bodies) {
                names.insert(prop.clone(), cx.invent_name(prop)?);
            }
        }
        all.push(names);
    }
    Some(all)
}

pub fn convert<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>) -> usize {
    let facts = gather(program, cx.scoping());
    if facts.loops.is_empty() {
        return 0;
    }
    if facts.kept() > 0 {
        cx.note(UNTRANSPILE_CLOSURE_LOOP_KEPT, None);
    }
    if facts.kept() == facts.loops.len() {
        return 0;
    }
    let Some(names) = invent_all(&facts, cx) else {
        return 0;
    };
    let iifes = facts.iife_spans();
    let mut rewrite = Rewrite {
        facts: &facts,
        names,
        iifes,
        cx,
        changes: 0,
        listed: false,
        hoisted: None,
    };
    rewrite.visit_program(program);
    rewrite.changes
}
