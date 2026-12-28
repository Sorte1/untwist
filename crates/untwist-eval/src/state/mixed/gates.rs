use oxc_ast::ast::{
    AssignmentExpression, AssignmentOperator, Expression, IfStatement, LogicalExpression,
    LogicalOperator, MemberExpression, Statement,
};
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::UnaryOperator;

use super::super::collect::{member_peel_from, FinalKey, MemberPeel, RecognizedGate};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Held {
    Function,
    Fresh,
    True,
}

pub(super) struct Write<'a> {
    pub(super) key: &'a str,
    pub(super) container: Span,
    pub(super) held: Held,
}

pub(super) struct Gate<'a> {
    pub(super) flag: &'a str,
    pub(super) nullish: bool,
    pub(super) region: Span,
    pub(super) only_writes: bool,
    pub(super) writes: Vec<Write<'a>>,
}

#[derive(Clone, Copy)]
pub(super) struct Own<'c, 'a> {
    pub(super) name: &'a str,
    pub(super) functions: &'c [&'a str],
    pub(super) gates: &'c [RecognizedGate<'a>],
}

type Item<'n, 'a> = Option<&'n Expression<'a>>;

fn push_items<'n, 'a>(expr: &'n Expression<'a>, items: &mut Vec<Item<'n, 'a>>) {
    match expr.without_parentheses() {
        Expression::SequenceExpression(node) => {
            for item in &node.expressions {
                push_items(item, items);
            }
        }
        other => items.push(Some(other)),
    }
}

fn items_of<'n, 'a>(statement: &'n Statement<'a>) -> Vec<Item<'n, 'a>> {
    let statements = match statement {
        Statement::BlockStatement(block) => &block.body[..],
        other => std::slice::from_ref(other),
    };
    let mut items = Vec::new();
    for statement in statements {
        match statement {
            Statement::ExpressionStatement(node) => push_items(&node.expression, &mut items),
            _ => items.push(None),
        }
    }
    items
}

fn truth(expr: &Expression<'_>) -> Option<bool> {
    match expr.without_parentheses() {
        Expression::BooleanLiteral(literal) => Some(literal.value),
        Expression::NumericLiteral(literal) => Some(literal.value != 0.0),
        Expression::ArrayExpression(array) if array.elements.is_empty() => Some(true),
        Expression::UnaryExpression(node) if node.operator == UnaryOperator::LogicalNot => {
            truth(&node.argument).map(|held| !held)
        }
        _ => None,
    }
}

fn is_true(expr: &Expression<'_>) -> bool {
    let is_boolean = matches!(
        expr.without_parentheses(),
        Expression::BooleanLiteral(_) | Expression::UnaryExpression(_)
    );
    is_boolean && truth(expr) == Some(true)
}

fn is_fresh(expr: &Expression<'_>) -> bool {
    matches!(expr.without_parentheses(), Expression::ObjectExpression(object) if object.properties.is_empty())
}

impl<'a> Own<'_, 'a> {
    pub(super) fn peel(&self, member: Option<&MemberExpression<'a>>) -> Option<MemberPeel<'a>> {
        member_peel_from(member?).filter(|peel| peel.root == self.name)
    }

    fn write(&self, node: &AssignmentExpression<'a>) -> Option<Write<'a>> {
        let peel = self.peel(node.left.as_member_expression())?;
        let (None, FinalKey::Static(key)) = (peel.segment, peel.final_key) else {
            return None;
        };
        if node.operator != AssignmentOperator::Assign {
            return None;
        }
        let held = if is_fresh(&node.right) {
            Held::Fresh
        } else if is_true(&node.right) {
            Held::True
        } else if self.functions.contains(&key) {
            Held::Function
        } else {
            return None;
        };
        Some(Write {
            key,
            container: peel.container_span,
            held,
        })
    }

    fn closing_writes(&self, items: &[Item<'_, 'a>]) -> Vec<Write<'a>> {
        items
            .iter()
            .rev()
            .map_while(|item| match item.as_ref()? {
                Expression::AssignmentExpression(node) => self.write(node),
                _ => None,
            })
            .collect()
    }

    fn gate(
        &self,
        test: &Expression<'a>,
        region: Span,
        items: &[Item<'_, 'a>],
    ) -> Option<Gate<'a>> {
        let recognized = self.gates.iter().find(|gate| gate.test == test.span())?;
        if recognized.root != self.name || recognized.segment.is_some() {
            return None;
        }
        let writes = self.closing_writes(items);
        Some(Gate {
            flag: recognized.flag_key,
            nullish: matches!(test.without_parentheses(), Expression::BinaryExpression(_)),
            region,
            only_writes: writes.len() == items.len(),
            writes,
        })
    }

    fn gate_of_if(&self, node: &IfStatement<'a>) -> Option<Gate<'a>> {
        if node.alternate.is_some() {
            return None;
        }
        self.gate(
            &node.test,
            node.consequent.span(),
            &items_of(&node.consequent),
        )
    }

    fn gate_of_and(&self, node: &LogicalExpression<'a>) -> Option<Gate<'a>> {
        if node.operator != LogicalOperator::And {
            return None;
        }
        let mut items = Vec::new();
        push_items(&node.right, &mut items);
        self.gate(&node.left, node.right.span(), &items)
    }

    pub(super) fn gate_of(&self, statement: &Statement<'a>) -> Option<Gate<'a>> {
        match statement {
            Statement::IfStatement(node) => self.gate_of_if(node),
            Statement::ExpressionStatement(node) => match node.expression.without_parentheses() {
                Expression::LogicalExpression(logical) => self.gate_of_and(logical),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn init_gate(&self, statements: &[Statement<'a>]) -> Option<Gate<'a>> {
        statements
            .iter()
            .find_map(|statement| self.gate_of(statement))
    }
}
