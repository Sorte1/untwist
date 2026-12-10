use std::cell::RefCell;

use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::semantic::is_shared_global;

use crate::bindings::resolved_symbol;
use crate::hooked::Hooks;

const GLOBAL_OBJECTS: [&str; 4] = ["globalThis", "window", "self", "global"];

#[derive(Default)]
pub(crate) struct Facts {
    pub(crate) texts: FxHashMap<SymbolId, String>,
    pub(crate) assigned: FxHashSet<SymbolId>,
}

#[derive(Default)]
struct Seen {
    texts: FxHashMap<SymbolId, String>,
    writes: FxHashMap<SymbolId, (Span, u32)>,
    twice: FxHashSet<SymbolId>,
    reads: FxHashMap<SymbolId, Vec<Span>>,
    functions: Vec<Span>,
    global_refs: usize,
    global_members: usize,
    global_keys: FxHashSet<String>,
    global_unknown: bool,
}

fn is_function(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)
    )
}

fn global_identifier(expr: &Expression<'_>, scoping: &Scoping) -> bool {
    matches!(expr.without_parentheses(), Expression::Identifier(id)
        if GLOBAL_OBJECTS.contains(&id.name.as_str()) && resolved_symbol(id, scoping).is_none())
}

fn global_object(expr: &Expression<'_>, scoping: &Scoping) -> bool {
    match expr.without_parentheses() {
        Expression::Identifier(id) => {
            GLOBAL_OBJECTS.contains(&id.name.as_str()) && resolved_symbol(id, scoping).is_none()
        }
        Expression::ThisExpression(_) => true,
        _ => false,
    }
}

fn member_key<'k>(member: &'k MemberExpression<'_>) -> Option<&'k str> {
    match member {
        MemberExpression::StaticMemberExpression(member) => Some(member.property.name.as_str()),
        MemberExpression::ComputedMemberExpression(member) => match &member.expression {
            Expression::StringLiteral(key) => key.value.as_str(),
            _ => None,
        },
        MemberExpression::PrivateFieldExpression(_) => None,
    }
}

fn member_target<'k, 'a>(
    target: &'k SimpleAssignmentTarget<'a>,
) -> Option<&'k MemberExpression<'a>> {
    target.as_member_expression()
}

impl Seen {
    fn assigned(&mut self, statements: &AVec<'_, Statement<'_>>, scoping: &Scoping) {
        let Some(end) = statements.last().map(|last| last.span().end) else {
            return;
        };
        for statement in statements {
            let Statement::ExpressionStatement(statement) = statement else {
                continue;
            };
            let Expression::AssignmentExpression(assignment) =
                statement.expression.without_parentheses()
            else {
                continue;
            };
            let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
                continue;
            };
            let Some(symbol) = resolved_symbol(target, scoping) else {
                continue;
            };
            if assignment.operator != AssignmentOperator::Assign || !is_function(&assignment.right)
            {
                continue;
            }
            if self.writes.insert(symbol, (statement.span, end)).is_some() {
                self.twice.insert(symbol);
            }
        }
    }

    fn global_write(
        &mut self,
        member: &MemberExpression<'_>,
        same: Option<&str>,
        scoping: &Scoping,
    ) {
        if global_identifier(member.object(), scoping) {
            self.global_members += 1;
        }
        if !global_object(member.object(), scoping) {
            return;
        }
        match member_key(member) {
            None => self.global_unknown = true,
            Some(key) if same != Some(key) => {
                self.global_keys.insert(key.to_string());
            }
            Some(_) => {}
        }
    }

    fn expression(&mut self, expr: &Expression<'_>, scoping: &Scoping) {
        match expr {
            Expression::StaticMemberExpression(member)
                if global_identifier(&member.object, scoping) =>
            {
                self.global_members += 1;
            }
            Expression::ComputedMemberExpression(member)
                if global_identifier(&member.object, scoping) =>
            {
                self.global_members += 1;
            }
            Expression::AssignmentExpression(assignment) => {
                let Some(target) = assignment.left.as_simple_assignment_target() else {
                    return;
                };
                let Some(member) = member_target(target) else {
                    return;
                };
                let same = match (&assignment.operator, assignment.right.without_parentheses()) {
                    (AssignmentOperator::Assign, Expression::Identifier(id)) => {
                        Some(id.name.as_str())
                    }
                    _ => None,
                };
                self.global_write(member, same, scoping);
            }
            Expression::UpdateExpression(update) => {
                if let Some(member) = member_target(&update.argument) {
                    self.global_write(member, None, scoping);
                }
            }
            _ => {}
        }
    }

    fn reference(&mut self, it: &IdentifierReference<'_>, scoping: &Scoping) {
        let Some(symbol) = resolved_symbol(it, scoping) else {
            if GLOBAL_OBJECTS.contains(&it.name.as_str()) {
                self.global_refs += 1;
            }
            return;
        };
        let read = it
            .reference_id
            .get()
            .is_none_or(|id| scoping.get_reference(id).is_read());
        if read {
            self.reads.entry(symbol).or_default().push(it.span);
        }
    }

    fn innermost(&self, at: u32) -> Option<Span> {
        self.functions
            .iter()
            .filter(|span| span.start <= at && at < span.end)
            .min_by_key(|span| span.size())
            .copied()
    }

    fn root_safe(&self, symbol: SymbolId, scoping: &Scoping, unsafe_lane: bool) -> bool {
        if scoping.symbol_scope_id(symbol) != scoping.root_scope_id() {
            return true;
        }
        let name = scoping.symbol_name(symbol);
        unsafe_lane
            && !is_shared_global(name)
            && !self.global_unknown
            && !self.global_keys.contains(name)
            && self.global_refs == self.global_members
    }

    fn settles(&self, symbol: SymbolId, scoping: &Scoping, unsafe_lane: bool) -> bool {
        let Some(&(write, end)) = self.writes.get(&symbol) else {
            return false;
        };
        let writes = scoping
            .get_resolved_references(symbol)
            .filter(|reference| reference.is_write())
            .count();
        let level = self.innermost(write.start);
        let reads_after = self.reads.get(&symbol).is_none_or(|reads| {
            reads.iter().all(|read| {
                write.end <= read.start && read.end <= end && self.innermost(read.start) == level
            })
        });
        writes == 1
            && !self.twice.contains(&symbol)
            && scoping.symbol_redeclarations(symbol).is_empty()
            && reads_after
            && self.root_safe(symbol, scoping, unsafe_lane)
    }
}

pub(crate) fn facts(program: &Program<'_>, scoping: &Scoping, unsafe_lane: bool) -> Facts {
    let seen = RefCell::new(Seen::default());
    {
        let mut declaration = |it: &VariableDeclaration<'_>| {
            if it.kind != VariableDeclarationKind::Const {
                return;
            }
            for declarator in &it.declarations {
                if let (
                    BindingPattern::BindingIdentifier(id),
                    Some(Expression::StringLiteral(text)),
                ) = (&declarator.id, &declarator.init)
                {
                    if let (Some(symbol), Some(value)) = (id.symbol_id.get(), text.value.as_str()) {
                        seen.borrow_mut().texts.insert(symbol, value.to_string());
                    }
                }
            }
        };
        let mut statements = |it: &AVec<'_, Statement<'_>>| seen.borrow_mut().assigned(it, scoping);
        let mut expression = |it: &Expression<'_>| seen.borrow_mut().expression(it, scoping);
        let mut reference = |it: &IdentifierReference<'_>| seen.borrow_mut().reference(it, scoping);
        let mut function = |it: &Function<'_>| {
            seen.borrow_mut().functions.push(it.span);
            true
        };
        let mut arrow = |it: &ArrowFunctionExpression<'_>| {
            seen.borrow_mut().functions.push(it.span);
            true
        };
        let mut class = |it: &Class<'_>| {
            seen.borrow_mut().functions.push(it.span);
            true
        };
        Hooks {
            declaration: Some(&mut declaration),
            statements: Some(&mut statements),
            expression: Some(&mut expression),
            reference: Some(&mut reference),
            function: Some(&mut function),
            arrow: Some(&mut arrow),
            class: Some(&mut class),
            ..Hooks::default()
        }
        .visit_program(program);
    }
    let seen = seen.into_inner();
    let assigned = seen
        .writes
        .keys()
        .copied()
        .filter(|symbol| seen.settles(*symbol, scoping, unsafe_lane))
        .collect();
    Facts {
        texts: seen.texts,
        assigned,
    }
}
