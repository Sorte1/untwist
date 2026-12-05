use oxc_ast::ast::*;
use oxc_ast::AstKind;
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use crate::facts::{Ctx, Source};

const ARGUMENTS: &str = "arguments";
const MAX_INDEX: f64 = 4_294_967_294.0;

#[derive(Clone, Copy)]
enum Through<'a> {
    Assign(&'a Expression<'a>),
    Compound(BinaryOperator, &'a Expression<'a>),
    Update,
    Top,
}

#[derive(Default)]
pub struct Uses<'a> {
    pub escapes: bool,
    writes: Vec<(usize, Through<'a>)>,
}

impl<'a> Uses<'a> {
    pub fn sources_at(&self, position: usize, symbol: SymbolId) -> Vec<Source<'a>> {
        self.writes
            .iter()
            .filter(|(index, _)| *index == position)
            .map(|(_, through)| match *through {
                Through::Assign(value) => Source::Expr(value),
                Through::Compound(operator, value) => Source::Compound(operator, symbol, value),
                Through::Update => Source::Update(symbol),
                Through::Top => Source::Top,
            })
            .collect()
    }
}

enum Role<'a> {
    Read,
    Callee,
    Written(Through<'a>),
}

fn owner_function(cx: &Ctx<'_, '_>, node: NodeId) -> Option<NodeId> {
    cx.nodes
        .ancestor_ids(node)
        .skip(1)
        .find(|id| matches!(cx.nodes.kind(*id), AstKind::Function(_)))
}

fn index_of(key: &Expression<'_>) -> Option<usize> {
    match key.without_parentheses() {
        Expression::NumericLiteral(literal)
            if literal.value.fract() == 0.0 && (0.0..=MAX_INDEX).contains(&literal.value) =>
        {
            Some(literal.value as usize)
        }
        _ => None,
    }
}

fn role<'a>(cx: &Ctx<'_, 'a>, member: NodeId) -> Role<'a> {
    let span = cx.nodes.kind(member).span();
    match cx.nodes.parent_kind(member) {
        AstKind::CallExpression(call) if call.callee.span() == span => Role::Callee,
        AstKind::TaggedTemplateExpression(tagged) if tagged.tag.span() == span => Role::Callee,
        AstKind::AssignmentExpression(assign) if assign.left.span() == span => {
            Role::Written(match assign.operator {
                AssignmentOperator::Assign
                | AssignmentOperator::LogicalAnd
                | AssignmentOperator::LogicalOr
                | AssignmentOperator::LogicalNullish => Through::Assign(&assign.right),
                operator => match operator.to_binary_operator() {
                    Some(binary) => Through::Compound(binary, &assign.right),
                    None => Through::Top,
                },
            })
        }
        AstKind::UpdateExpression(_) => Role::Written(Through::Update),
        AstKind::UnaryExpression(unary) if unary.operator == UnaryOperator::Delete => Role::Read,
        AstKind::ParenthesizedExpression(_) => Role::Callee,
        AstKind::ForInStatement(_)
        | AstKind::ForOfStatement(_)
        | AstKind::ArrayAssignmentTarget(_)
        | AstKind::ObjectAssignmentTarget(_)
        | AstKind::AssignmentTargetWithDefault(_)
        | AstKind::AssignmentTargetPropertyProperty(_)
        | AstKind::AssignmentTargetRest(_) => Role::Written(Through::Top),
        _ => Role::Read,
    }
}

fn record<'a>(cx: &Ctx<'_, 'a>, node: NodeId, uses: &mut Uses<'a>) {
    let at = cx.nodes.kind(node).span();
    let member = cx.nodes.parent_id(node);
    match cx.nodes.parent_kind(node) {
        AstKind::StaticMemberExpression(it) if it.object.span() == at => {
            let read = matches!(role(cx, member), Role::Read);
            uses.escapes |= !(read && it.property.name == "length");
        }
        AstKind::ComputedMemberExpression(it) if it.object.span() == at => {
            match (index_of(&it.expression), role(cx, member)) {
                (Some(_), Role::Read) => {}
                (Some(index), Role::Written(through)) => uses.writes.push((index, through)),
                _ => uses.escapes = true,
            }
        }
        _ => uses.escapes = true,
    }
}

pub fn uses<'a>(
    cx: &Ctx<'_, 'a>,
    functions: &FxHashMap<NodeId, usize>,
) -> FxHashMap<usize, Uses<'a>> {
    let mut found: FxHashMap<usize, Uses<'a>> = FxHashMap::default();
    let references = cx
        .scoping
        .root_unresolved_references()
        .iter()
        .filter(|(name, _)| name.as_str() == ARGUMENTS)
        .flat_map(|(_, ids)| ids.iter().copied());
    for reference in references {
        let reference = cx.scoping.get_reference(reference);
        let node = reference.node_id();
        let Some(index) = owner_function(cx, node).and_then(|owner| functions.get(&owner)) else {
            continue;
        };
        let uses = found.entry(*index).or_default();
        if reference.flags().is_write() {
            uses.escapes = true;
            continue;
        }
        record(cx, node, uses);
    }
    for symbol in cx.scoping.symbol_ids() {
        if cx.scoping.symbol_name(symbol) != ARGUMENTS {
            continue;
        }
        let declaration = cx.scoping.symbol_declaration(symbol);
        if matches!(
            cx.nodes.parent_kind(declaration),
            AstKind::FormalParameters(_)
        ) {
            continue;
        }
        if let Some(index) = owner_function(cx, declaration).and_then(|owner| functions.get(&owner))
        {
            found.entry(*index).or_default().escapes = true;
        }
    }
    found
}
