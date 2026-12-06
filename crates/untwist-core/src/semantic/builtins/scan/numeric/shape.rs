use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use super::super::reach::{key_of, Key};
use super::{assigned_symbol, is_numeric_compound, reference_symbol, NumericBindings};

#[derive(Clone, Copy)]
enum Set {
    Numeric,
    Led,
}

#[derive(Clone, Copy)]
enum Node {
    Known(bool),
    Holds(Set, SymbolId),
    All(u32, u32),
    Any(u32, u32),
}

#[derive(Clone, Copy)]
pub(super) struct Shaped {
    numeric: u32,
    led: u32,
}

pub(super) struct Shapes<'s> {
    scoping: &'s Scoping,
    nodes: Vec<Node>,
    numeric_of: FxHashMap<usize, u32>,
    led_of: FxHashMap<usize, u32>,
}

fn address(expression: &Expression<'_>) -> usize {
    std::ptr::from_ref(expression) as usize
}

impl<'s> Shapes<'s> {
    pub(super) fn new(scoping: &'s Scoping) -> Self {
        Self {
            scoping,
            nodes: Vec::new(),
            numeric_of: FxHashMap::default(),
            led_of: FxHashMap::default(),
        }
    }

    pub(super) fn shape(&mut self, expression: &Expression<'_>) -> Shaped {
        Shaped {
            numeric: self.numeric(expression),
            led: self.led(expression),
        }
    }

    fn node(&mut self, node: Node) -> u32 {
        let id = u32::try_from(self.nodes.len()).unwrap_or(u32::MAX);
        self.nodes.push(node);
        id
    }

    fn known(&mut self, value: bool) -> u32 {
        self.node(Node::Known(value))
    }

    fn holds(&mut self, set: Set, symbol: Option<SymbolId>) -> u32 {
        match symbol {
            Some(symbol) => self.node(Node::Holds(set, symbol)),
            None => self.known(false),
        }
    }

    fn numeric(&mut self, expression: &Expression<'_>) -> u32 {
        let at = address(expression);
        if let Some(&id) = self.numeric_of.get(&at) {
            return id;
        }
        let id = self.numeric_fresh(expression);
        self.numeric_of.insert(at, id);
        id
    }

    fn numeric_fresh(&mut self, expression: &Expression<'_>) -> u32 {
        let expression = expression.without_parentheses();
        if matches!(key_of(expression), Key::Other) {
            return self.known(true);
        }
        match expression {
            Expression::UnaryExpression(unary) => {
                self.known(unary.operator == UnaryOperator::LogicalNot)
            }
            Expression::BinaryExpression(binary) => {
                if binary.operator != BinaryOperator::Addition {
                    return self.known(false);
                }
                let left = self.numeric(&binary.left);
                let right = self.numeric(&binary.right);
                self.node(Node::All(left, right))
            }
            Expression::Identifier(id) => {
                let symbol = reference_symbol(id, self.scoping);
                self.holds(Set::Numeric, symbol)
            }
            Expression::AssignmentExpression(assignment) => match assignment.operator {
                AssignmentOperator::Assign => self.numeric(&assignment.right),
                AssignmentOperator::Addition => {
                    let symbol = assigned_symbol(&assignment.left, self.scoping);
                    let target = self.holds(Set::Numeric, symbol);
                    let right = self.numeric(&assignment.right);
                    self.node(Node::All(target, right))
                }
                operator => self.known(is_numeric_compound(operator)),
            },
            Expression::SequenceExpression(sequence) => match sequence.expressions.last() {
                Some(last) => self.numeric(last),
                None => self.known(false),
            },
            Expression::ConditionalExpression(conditional) => {
                let consequent = self.numeric(&conditional.consequent);
                let alternate = self.numeric(&conditional.alternate);
                self.node(Node::All(consequent, alternate))
            }
            _ => self.known(false),
        }
    }

    fn led(&mut self, expression: &Expression<'_>) -> u32 {
        let at = address(expression);
        if let Some(&id) = self.led_of.get(&at) {
            return id;
        }
        let numeric = self.numeric(expression);
        let rest = self.led_rest(expression);
        let id = self.node(Node::Any(numeric, rest));
        self.led_of.insert(at, id);
        id
    }

    fn led_rest(&mut self, expression: &Expression<'_>) -> u32 {
        match expression.without_parentheses() {
            Expression::BinaryExpression(binary) => {
                if binary.operator != BinaryOperator::Addition {
                    return self.known(false);
                }
                self.led(&binary.left)
            }
            Expression::Identifier(id) => {
                let symbol = reference_symbol(id, self.scoping);
                self.holds(Set::Led, symbol)
            }
            Expression::AssignmentExpression(assignment) => match assignment.operator {
                AssignmentOperator::Assign => self.led(&assignment.right),
                AssignmentOperator::Addition => {
                    let symbol = assigned_symbol(&assignment.left, self.scoping);
                    self.holds(Set::Led, symbol)
                }
                _ => self.known(false),
            },
            Expression::SequenceExpression(sequence) => match sequence.expressions.last() {
                Some(last) => self.led(last),
                None => self.known(false),
            },
            Expression::ConditionalExpression(conditional) => {
                let consequent = self.led(&conditional.consequent);
                let alternate = self.led(&conditional.alternate);
                self.node(Node::All(consequent, alternate))
            }
            _ => self.known(false),
        }
    }

    pub(super) fn holds_now(&self, shaped: Shaped, sets: Sets<'_>) -> bool {
        match sets.fixed {
            Some(numeric) => self.eval(shaped.led, numeric, sets.current),
            None => self.eval(shaped.numeric, sets.current, sets.current),
        }
    }

    fn eval(&self, id: u32, numeric: &NumericBindings, led: &NumericBindings) -> bool {
        let Some(&node) = self.nodes.get(id as usize) else {
            return false;
        };
        match node {
            Node::Known(value) => value,
            Node::Holds(Set::Numeric, symbol) => numeric.contains(&symbol),
            Node::Holds(Set::Led, symbol) => led.contains(&symbol),
            Node::All(left, right) => {
                self.eval(left, numeric, led) && self.eval(right, numeric, led)
            }
            Node::Any(left, right) => {
                self.eval(left, numeric, led) || self.eval(right, numeric, led)
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Sets<'n> {
    pub(super) fixed: Option<&'n NumericBindings>,
    pub(super) current: &'n NumericBindings,
}
