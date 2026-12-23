use oxc_allocator::{Address, GetAddress};
use oxc_ast::ast::*;
use oxc_ast::AstKind;
use oxc_traverse::Ancestor;

use super::{destructures, destructures_target, is_text};

pub(super) enum End<'k, 'a> {
    Called(&'k [Argument<'a>]),
    Tagged,
    Constructed,
    Printed,
    Plain,
}

pub(super) trait Above<'k, 'a: 'k> {
    fn transparent(&self) -> bool;
    fn wrapped(&self) -> bool;
    fn prints_operand(&self) -> bool;
    fn member_name(&self) -> Option<&'k str>;
    fn stays_text(&self) -> bool;
    fn holds_elements(&self) -> bool;
    fn spreads(&self) -> bool;
    fn alternate(&self) -> bool;
    fn iterated(&self) -> bool;
    fn holds_properties(&self) -> bool;
    fn adds(&self) -> bool;
    fn computed_key(&self) -> bool;
    fn end(&self) -> End<'k, 'a>;
}

fn printed_when<'k, 'a>(printed: bool) -> End<'k, 'a> {
    match printed {
        true => End::Printed,
        false => End::Plain,
    }
}

fn literal_key<'k>(key: &'k Expression<'_>) -> Option<&'k str> {
    match key {
        Expression::StringLiteral(key) => key.value.as_str(),
        _ => None,
    }
}

impl<'k, 'a: 'k, 't: 'k> Above<'k, 'a> for Ancestor<'a, 't> {
    fn transparent(&self) -> bool {
        self.wrapped() || matches!(self, Ancestor::ChainExpressionExpression(_))
    }

    fn wrapped(&self) -> bool {
        matches!(self, Ancestor::ParenthesizedExpressionExpression(_))
    }

    fn prints_operand(&self) -> bool {
        matches!(
            self,
            Ancestor::StaticMemberExpressionObject(_)
                | Ancestor::ComputedMemberExpressionObject(_)
                | Ancestor::ComputedMemberExpressionExpression(_)
                | Ancestor::PrivateFieldExpressionObject(_)
                | Ancestor::LogicalExpressionLeft(_)
                | Ancestor::LogicalExpressionRight(_)
                | Ancestor::BinaryExpressionLeft(_)
                | Ancestor::BinaryExpressionRight(_)
                | Ancestor::PrivateInExpressionRight(_)
                | Ancestor::UnaryExpressionArgument(_)
                | Ancestor::SequenceExpressionExpressions(_)
                | Ancestor::ArrayExpressionElements(_)
                | Ancestor::TemplateLiteralExpressions(_)
                | Ancestor::ImportExpressionSource(_)
                | Ancestor::ImportExpressionOptions(_)
                | Ancestor::UpdateExpressionArgument(_)
                | Ancestor::AssignmentExpressionLeft(_)
                | Ancestor::ArrayAssignmentTargetElements(_)
                | Ancestor::ArrayAssignmentTargetRest(_)
                | Ancestor::AssignmentTargetRestTarget(_)
                | Ancestor::AssignmentTargetWithDefaultBinding(_)
        )
    }

    fn member_name(&self) -> Option<&'k str> {
        match self {
            Ancestor::StaticMemberExpressionObject(parent) => Some(parent.property().name.as_str()),
            Ancestor::ComputedMemberExpressionObject(parent) => literal_key(parent.expression()),
            _ => None,
        }
    }

    fn stays_text(&self) -> bool {
        match self {
            Ancestor::BinaryExpressionLeft(_) | Ancestor::BinaryExpressionRight(_) => self.adds(),
            Ancestor::LogicalExpressionLeft(parent) => is_text(parent.right()),
            Ancestor::LogicalExpressionRight(parent) => is_text(parent.left()),
            _ => false,
        }
    }

    fn holds_elements(&self) -> bool {
        matches!(self, Ancestor::ArrayExpressionElements(_))
    }

    fn spreads(&self) -> bool {
        matches!(self, Ancestor::SpreadElementArgument(_))
    }

    fn alternate(&self) -> bool {
        matches!(self, Ancestor::ConditionalExpressionAlternate(_))
    }

    fn iterated(&self) -> bool {
        matches!(self, Ancestor::ForOfStatementRight(_))
    }

    fn holds_properties(&self) -> bool {
        matches!(self, Ancestor::ObjectExpressionProperties(_))
    }

    fn adds(&self) -> bool {
        match self {
            Ancestor::BinaryExpressionLeft(parent) => {
                *parent.operator() == BinaryOperator::Addition
            }
            Ancestor::BinaryExpressionRight(parent) => {
                *parent.operator() == BinaryOperator::Addition
            }
            _ => false,
        }
    }

    fn computed_key(&self) -> bool {
        matches!(self, Ancestor::ComputedMemberExpressionExpression(_))
    }

    fn end(&self) -> End<'k, 'a> {
        match self {
            Ancestor::CallExpressionCallee(call) => End::Called(call.arguments()),
            Ancestor::TaggedTemplateExpressionTag(_) => End::Tagged,
            Ancestor::NewExpressionCallee(_) => End::Constructed,
            Ancestor::SpreadElementArgument(_) | Ancestor::ForOfStatementRight(_) => End::Printed,
            Ancestor::YieldExpressionArgument(parent) => printed_when(*parent.delegate()),
            Ancestor::VariableDeclaratorInit(parent) => printed_when(destructures(parent.id())),
            Ancestor::AssignmentPatternRight(parent) => printed_when(destructures(parent.left())),
            Ancestor::FormalParameterInitializer(parent) => {
                printed_when(destructures(parent.pattern()))
            }
            Ancestor::AssignmentExpressionRight(parent) => {
                printed_when(destructures_target(parent.left()))
            }
            Ancestor::AssignmentTargetWithDefaultInit(parent) => {
                printed_when(destructures_target(parent.binding()))
            }
            _ => End::Plain,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Parent<'k> {
    pub(super) kind: AstKind<'k>,
    pub(super) child: Address,
}

impl Parent<'_> {
    fn is(&self, child: &Expression<'_>) -> bool {
        child.address() == self.child
    }
}

impl<'k> Above<'k, 'k> for Parent<'k> {
    fn transparent(&self) -> bool {
        self.wrapped() || matches!(self.kind, AstKind::ChainExpression(_))
    }

    fn wrapped(&self) -> bool {
        matches!(self.kind, AstKind::ParenthesizedExpression(_))
    }

    fn prints_operand(&self) -> bool {
        match self.kind {
            AstKind::StaticMemberExpression(_)
            | AstKind::ComputedMemberExpression(_)
            | AstKind::PrivateFieldExpression(_)
            | AstKind::LogicalExpression(_)
            | AstKind::BinaryExpression(_)
            | AstKind::PrivateInExpression(_)
            | AstKind::UnaryExpression(_)
            | AstKind::SequenceExpression(_)
            | AstKind::ArrayExpression(_)
            | AstKind::TemplateLiteral(_)
            | AstKind::ImportExpression(_)
            | AstKind::UpdateExpression(_)
            | AstKind::ArrayAssignmentTarget(_)
            | AstKind::AssignmentTargetRest(_) => true,
            AstKind::AssignmentExpression(parent) => !self.is(&parent.right),
            AstKind::AssignmentTargetWithDefault(parent) => !self.is(&parent.init),
            _ => false,
        }
    }

    fn member_name(&self) -> Option<&'k str> {
        match self.kind {
            AstKind::StaticMemberExpression(parent) => Some(parent.property.name.as_str()),
            AstKind::ComputedMemberExpression(parent) if self.is(&parent.object) => {
                literal_key(&parent.expression)
            }
            _ => None,
        }
    }

    fn stays_text(&self) -> bool {
        match self.kind {
            AstKind::BinaryExpression(_) => self.adds(),
            AstKind::LogicalExpression(parent) if self.is(&parent.left) => is_text(&parent.right),
            AstKind::LogicalExpression(parent) => is_text(&parent.left),
            _ => false,
        }
    }

    fn holds_elements(&self) -> bool {
        matches!(self.kind, AstKind::ArrayExpression(_))
    }

    fn spreads(&self) -> bool {
        matches!(self.kind, AstKind::SpreadElement(_))
    }

    fn alternate(&self) -> bool {
        matches!(self.kind, AstKind::ConditionalExpression(parent) if self.is(&parent.alternate))
    }

    fn iterated(&self) -> bool {
        matches!(self.kind, AstKind::ForOfStatement(parent) if self.is(&parent.right))
    }

    fn holds_properties(&self) -> bool {
        matches!(self.kind, AstKind::ObjectExpression(_))
    }

    fn adds(&self) -> bool {
        matches!(self.kind, AstKind::BinaryExpression(parent)
            if parent.operator == BinaryOperator::Addition)
    }

    fn computed_key(&self) -> bool {
        matches!(self.kind, AstKind::ComputedMemberExpression(parent) if self.is(&parent.expression))
    }

    fn end(&self) -> End<'k, 'k> {
        match self.kind {
            AstKind::CallExpression(call) if self.is(&call.callee) => End::Called(&call.arguments),
            AstKind::TaggedTemplateExpression(tagged) if self.is(&tagged.tag) => End::Tagged,
            AstKind::NewExpression(new) if self.is(&new.callee) => End::Constructed,
            AstKind::SpreadElement(_) => End::Printed,
            AstKind::ForOfStatement(parent) => printed_when(self.is(&parent.right)),
            AstKind::YieldExpression(parent) => printed_when(parent.delegate),
            AstKind::VariableDeclarator(parent) => printed_when(destructures(&parent.id)),
            AstKind::AssignmentPattern(parent) => printed_when(destructures(&parent.left)),
            AstKind::FormalParameter(parent) => printed_when(destructures(&parent.pattern)),
            AstKind::AssignmentExpression(parent) => {
                printed_when(destructures_target(&parent.left))
            }
            AstKind::AssignmentTargetWithDefault(parent) => {
                printed_when(destructures_target(&parent.binding))
            }
            _ => End::Plain,
        }
    }
}
