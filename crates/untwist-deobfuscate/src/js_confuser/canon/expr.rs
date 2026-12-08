use oxc_ast::ast::*;
use oxc_syntax::operator::AssignmentOperator;
use untwist_eval::fold::Const;

use super::super::refs::literal_value;
use super::{Canon, Id, Piece};
use crate::js_confuser::tokens::Token;

fn identifier_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn plain_operand(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::Identifier(_) | Expression::StringLiteral(_) | Expression::NumericLiteral(_)
    )
}

fn plain_target(target: &SimpleAssignmentTarget<'_>) -> bool {
    match target {
        SimpleAssignmentTarget::AssignmentTargetIdentifier(_) => true,
        SimpleAssignmentTarget::StaticMemberExpression(member) => {
            !member.optional
                && matches!(
                    member.object.without_parentheses(),
                    Expression::Identifier(_)
                )
        }
        SimpleAssignmentTarget::ComputedMemberExpression(member) => {
            !member.optional
                && matches!(
                    member.object.without_parentheses(),
                    Expression::Identifier(_)
                )
                && plain_operand(&member.expression)
        }
        _ => false,
    }
}

const JOINED_PARTS: usize = 32;

fn literal_text(expr: &Expression<'_>) -> Option<String> {
    match literal_value(expr)? {
        Const::Str(text) => Some(text),
        _ => None,
    }
}

pub(in crate::js_confuser) fn string_constant(expr: &Expression<'_>) -> Option<String> {
    match expr.without_parentheses() {
        Expression::BinaryExpression(binary) => joined(binary, JOINED_PARTS),
        other => literal_text(other),
    }
}

fn joined(binary: &BinaryExpression<'_>, parts: usize) -> Option<String> {
    if parts == 0 || binary.operator != oxc_syntax::operator::BinaryOperator::Addition {
        return None;
    }
    let right = literal_text(&binary.right)?;
    let left = match binary.left.without_parentheses() {
        Expression::BinaryExpression(inner) => joined(inner, parts - 1)?,
        other => literal_text(other)?,
    };
    Some(left + &right)
}

fn index_of(value: &Const) -> Option<u32> {
    match value {
        Const::Num(n) if n.fract() == 0.0 && *n >= 0.0 && *n < f64::from(u32::MAX) => {
            Some(*n as u32)
        }
        _ => None,
    }
}

impl Canon<'_> {
    pub(super) fn value_of(&self, expr: &Expression<'_>) -> Option<Const> {
        if let Some(value) = literal_value(expr) {
            return Some(value);
        }
        if let Expression::Identifier(id) = expr.without_parentheses() {
            let free = id
                .reference_id
                .get()
                .is_some_and(|r| self.lens.scoping.get_reference(r).symbol_id().is_none());
            return (free && id.name == "undefined").then_some(Const::Undefined);
        }
        if let Expression::BinaryExpression(binary) = expr.without_parentheses() {
            return joined(binary, JOINED_PARTS).map(Const::Str);
        }
        if let Expression::UnaryExpression(unary) = expr.without_parentheses() {
            if unary.operator == oxc_syntax::operator::UnaryOperator::UnaryNegation {
                if let Some(Const::Num(n)) = self.value_of(&unary.argument) {
                    return Some(Const::Num(-n));
                }
            }
            return None;
        }
        let Expression::ComputedMemberExpression(member) = expr.without_parentheses() else {
            return None;
        };
        let (array, values) = self.lens.literals?;
        if member.optional || self.symbol_of(&member.object) != Some(array) {
            return None;
        }
        let index = index_of(&literal_value(&member.expression)?)?;
        values.get(index as usize).cloned()
    }

    fn utf16(&mut self, units: Vec<u16>) {
        self.out.push(Piece::Tok(Token::Str(units)));
    }

    fn parenthesized(&mut self, inner: impl FnOnce(&mut Self)) {
        self.punct("(");
        inner(self);
        self.punct(")");
    }

    fn list<T>(&mut self, items: &[T], mut each: impl FnMut(&mut Self, &T)) {
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                self.punct(",");
            }
            each(self, item);
        }
    }

    pub(super) fn argument(&mut self, argument: &Argument<'_>) {
        match argument {
            Argument::SpreadElement(spread) => {
                self.punct("...");
                self.expr(&spread.argument);
            }
            other => self.expr(other.to_expression()),
        }
    }

    pub(super) fn expr(&mut self, expr: &Expression<'_>) {
        if self.failed {
            return;
        }
        if let Some(value) = self.value_of(expr) {
            self.constant(&value);
            return;
        }
        match expr {
            Expression::ParenthesizedExpression(inner) => self.expr(&inner.expression),
            Expression::Identifier(id) => self.reference(id),
            Expression::StringLiteral(s) => self.utf16(s.value.encode_utf16().collect()),
            Expression::ThisExpression(_) => self.word("this"),
            Expression::TemplateLiteral(t) if t.expressions.is_empty() => {
                match t.quasis.first().and_then(|q| q.value.cooked) {
                    Some(cooked) => self.utf16(cooked.encode_utf16().collect()),
                    None => self.fail(),
                }
            }
            Expression::RegExpLiteral(re) => {
                self.name(&format!("/{}/{}", re.regex.pattern.text, re.regex.flags));
            }
            Expression::ArrayExpression(array) => self.array(array),
            Expression::ObjectExpression(object) => self.object(object),
            Expression::FunctionExpression(function) => self.function(function),
            Expression::ArrowFunctionExpression(arrow) => self.arrow(arrow),
            Expression::UnaryExpression(unary) => self.parenthesized(|c| {
                c.punct(unary.operator.as_str());
                c.expr(&unary.argument);
            }),
            Expression::UpdateExpression(update) => self.update(update),
            Expression::BinaryExpression(binary) => self.parenthesized(|c| {
                c.expr(&binary.left);
                c.punct(binary.operator.as_str());
                c.expr(&binary.right);
            }),
            Expression::LogicalExpression(logical) => self.parenthesized(|c| {
                c.expr(&logical.left);
                c.punct(logical.operator.as_str());
                c.expr(&logical.right);
            }),
            Expression::AssignmentExpression(assign) if self.logical_assignment(assign) => {}
            Expression::AssignmentExpression(assign) => self.parenthesized(|c| {
                c.target(&assign.left);
                c.punct(assign.operator.as_str());
                c.expr(&assign.right);
            }),
            Expression::ConditionalExpression(cond) => self.parenthesized(|c| {
                c.expr(&cond.test);
                c.punct("?");
                c.expr(&cond.consequent);
                c.punct(":");
                c.expr(&cond.alternate);
            }),
            Expression::SequenceExpression(seq) => {
                self.parenthesized(|c| c.list(&seq.expressions, |c, e| c.expr(e)));
            }
            Expression::CallExpression(call) if !call.optional => self.parenthesized(|c| {
                c.expr(&call.callee);
                c.punct("(");
                c.list(&call.arguments, |c, a| c.argument(a));
                c.punct(")");
            }),
            Expression::NewExpression(new) => self.parenthesized(|c| {
                c.word("new");
                c.expr(&new.callee);
                c.punct("(");
                c.list(&new.arguments, |c, a| c.argument(a));
                c.punct(")");
            }),
            Expression::StaticMemberExpression(member) if !member.optional => {
                self.dotted(&member.object, &member.property.name);
            }
            Expression::ComputedMemberExpression(member) if !member.optional => {
                self.computed(&member.object, &member.expression);
            }
            _ => self.fail(),
        }
    }

    fn dotted(&mut self, object: &Expression<'_>, name: &str) {
        if self.masked_slot(object, Some(Const::Str(name.to_string()))) {
            return;
        }
        self.expr(object);
        self.punct(".");
        self.name(name);
    }

    fn logical_assignment(&mut self, assign: &AssignmentExpression<'_>) -> bool {
        let operator = match assign.operator {
            AssignmentOperator::LogicalOr => "||",
            AssignmentOperator::LogicalAnd => "&&",
            AssignmentOperator::LogicalNullish => "??",
            _ => return false,
        };
        let Some(target) = assign
            .left
            .as_simple_assignment_target()
            .filter(|target| plain_target(target))
        else {
            return false;
        };
        self.parenthesized(|c| {
            c.simple_target(target);
            c.punct(operator);
            c.parenthesized(|c| {
                c.simple_target(target);
                c.punct("=");
                c.expr(&assign.right);
            });
        });
        true
    }

    fn update(&mut self, update: &UpdateExpression<'_>) {
        self.parenthesized(|c| {
            if update.prefix {
                c.punct(update.operator.as_str());
            }
            c.simple_target(&update.argument);
            if !update.prefix {
                c.punct(update.operator.as_str());
            }
        });
    }

    fn masked_slot(&mut self, object: &Expression<'_>, key: Option<Const>) -> bool {
        let Some(symbol) = self.symbol_of(object) else {
            return false;
        };
        if !self.masks.contains_key(&symbol) {
            return false;
        }
        match key.as_ref().and_then(|k| self.slot_keys.key(k)) {
            Some(index) => {
                if let Some(mask) = self.masks.get_mut(&symbol) {
                    if index >= mask.params && !mask.locals.contains(&index) {
                        mask.locals.push(index);
                    }
                }
                self.id(Id::Slot(symbol, index));
            }
            None => self.fail(),
        }
        true
    }

    fn computed(&mut self, object: &Expression<'_>, key: &Expression<'_>) {
        if self.masked_slot(object, self.value_of(key)) {
            return;
        }
        self.expr(object);
        match self.value_of(key) {
            Some(Const::Str(name)) if identifier_name(&name) => {
                self.punct(".");
                self.name(&name);
            }
            _ => {
                self.punct("[");
                self.expr(key);
                self.punct("]");
            }
        }
    }

    fn simple_target(&mut self, target: &SimpleAssignmentTarget<'_>) {
        match target {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => self.reference(id),
            SimpleAssignmentTarget::StaticMemberExpression(member) if !member.optional => {
                self.dotted(&member.object, &member.property.name);
            }
            SimpleAssignmentTarget::ComputedMemberExpression(member) if !member.optional => {
                self.computed(&member.object, &member.expression);
            }
            _ => self.fail(),
        }
    }

    pub(super) fn target(&mut self, target: &AssignmentTarget<'_>) {
        match target.as_simple_assignment_target() {
            Some(simple) => self.simple_target(simple),
            None => self.fail(),
        }
    }

    fn array(&mut self, array: &ArrayExpression<'_>) {
        self.punct("[");
        self.list(&array.elements, |c, element| match element {
            ArrayExpressionElement::SpreadElement(spread) => {
                c.punct("...");
                c.expr(&spread.argument);
            }
            ArrayExpressionElement::Elision(_) => c.word("void"),
            other => c.expr(other.to_expression()),
        });
        self.punct("]");
    }

    fn property_key(&mut self, key: &PropertyKey<'_>, computed: bool) {
        match key {
            PropertyKey::StaticIdentifier(id) if !computed => {
                self.out
                    .push(Piece::Tok(Token::Str(id.name.encode_utf16().collect())));
            }
            PropertyKey::PrivateIdentifier(_) => self.fail(),
            other => match other.as_expression() {
                Some(expr) if !computed => self.expr(expr),
                Some(expr) => {
                    self.punct("[");
                    self.expr(expr);
                    self.punct("]");
                }
                None => self.fail(),
            },
        }
    }

    fn object(&mut self, object: &ObjectExpression<'_>) {
        self.punct("{");
        self.list(&object.properties, |c, property| match property {
            ObjectPropertyKind::SpreadProperty(spread) => {
                c.punct("...");
                c.expr(&spread.argument);
            }
            ObjectPropertyKind::ObjectProperty(p) => c.property(p),
        });
        self.punct("}");
    }

    fn property(&mut self, property: &ObjectProperty<'_>) {
        match property.kind {
            PropertyKind::Get => self.word("get"),
            PropertyKind::Set => self.word("set"),
            PropertyKind::Init => {}
        }
        self.property_key(&property.key, property.computed);
        match (&property.value, property.kind, property.method) {
            (Expression::FunctionExpression(f), kind, method)
                if method || kind != PropertyKind::Init =>
            {
                self.function_rest(f);
            }
            (value, _, _) => {
                self.punct(":");
                self.expr(value);
            }
        }
    }
}
