use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;

pub fn resolves_to(id: &IdentifierReference<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    id.reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
        == Some(symbol)
}

pub fn path_of(expression: &Expression<'_>, root: SymbolId, scoping: &Scoping) -> Option<String> {
    let Expression::StaticMemberExpression(member) = expression.without_parentheses() else {
        return None;
    };
    member_path(member, root, scoping)
}

pub fn member_path(
    member: &StaticMemberExpression<'_>,
    root: SymbolId,
    scoping: &Scoping,
) -> Option<String> {
    if member.optional {
        return None;
    }
    let property = member.property.name.as_str();
    match member.object.without_parentheses() {
        Expression::Identifier(id) if resolves_to(id, root, scoping) => Some(property.to_string()),
        Expression::StaticMemberExpression(inner) => {
            let mut path = member_path(inner, root, scoping)?;
            path.push('.');
            path.push_str(property);
            Some(path)
        }
        _ => None,
    }
}

pub fn callee_path(callee: &Expression<'_>, root: SymbolId, scoping: &Scoping) -> Option<String> {
    match callee.without_parentheses() {
        Expression::SequenceExpression(sequence) if sequence.expressions.len() == 2 => {
            let first = sequence.expressions.first()?;
            if !matches!(first.without_parentheses(), Expression::NumericLiteral(_)) {
                return None;
            }
            path_of(sequence.expressions.last()?, root, scoping)
        }
        other => path_of(other, root, scoping),
    }
}

pub struct Uses<'s> {
    pub root: SymbolId,
    pub scoping: &'s Scoping,
    pub reads: Vec<String>,
    pub writes: Vec<String>,
    pub counted: usize,
    pub dirty: bool,
}

impl<'s> Uses<'s> {
    pub fn new(root: SymbolId, scoping: &'s Scoping) -> Self {
        Self {
            root,
            scoping,
            reads: Vec::new(),
            writes: Vec::new(),
            counted: 0,
            dirty: false,
        }
    }

    fn target_path(&self, target: &SimpleAssignmentTarget<'_>) -> Option<String> {
        match target {
            SimpleAssignmentTarget::StaticMemberExpression(member) => {
                member_path(member, self.root, self.scoping)
            }
            SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                let path = path_of(&member.object, self.root, self.scoping)?;
                Some(format!("{path}.*"))
            }
            _ => None,
        }
    }

    fn assigned(&mut self, it: &AssignmentExpression<'_>) -> bool {
        let Some(target) = it.left.as_simple_assignment_target() else {
            return false;
        };
        let Some(path) = self.target_path(target) else {
            return false;
        };
        if it.operator != AssignmentOperator::Assign {
            self.dirty = true;
        }
        self.writes.push(path);
        self.counted += 1;
        if let SimpleAssignmentTarget::ComputedMemberExpression(member) = target {
            self.visit_expression(&member.expression);
        }
        true
    }
}

impl<'a> Visit<'a> for Uses<'_> {
    fn visit_expression(&mut self, it: &Expression<'a>) {
        if let Some(path) = path_of(it, self.root, self.scoping) {
            self.reads.push(path);
            self.counted += 1;
            return;
        }
        walk::walk_expression(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        if self.assigned(it) {
            self.visit_expression(&it.right);
            return;
        }
        walk::walk_assignment_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Delete
            && path_of(&it.argument, self.root, self.scoping).is_some()
        {
            self.dirty = true;
        }
        walk::walk_unary_expression(self, it);
    }

    fn visit_update_expression(&mut self, it: &UpdateExpression<'a>) {
        if let SimpleAssignmentTarget::StaticMemberExpression(member) = &it.argument {
            if member_path(member, self.root, self.scoping).is_some() {
                self.dirty = true;
            }
        }
        walk::walk_update_expression(self, it);
    }
}
