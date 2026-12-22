use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::global::is_declared_reference;
use untwist_core::visit_js::{walk_js, VisitJs};

struct GlobalReads<'s> {
    names: FxHashSet<&'s str>,
    scoping: &'s Scoping,
    found: bool,
}

fn may_be_global(object: &Expression<'_>, scoping: &Scoping) -> bool {
    match object.without_parentheses() {
        Expression::Identifier(id) => !is_declared_reference(scoping, id),
        Expression::StaticMemberExpression(member) => may_be_global(&member.object, scoping),
        Expression::ComputedMemberExpression(member) => may_be_global(&member.object, scoping),
        Expression::CallExpression(_)
        | Expression::NewExpression(_)
        | Expression::ArrayExpression(_)
        | Expression::ObjectExpression(_)
        | Expression::StringLiteral(_)
        | Expression::TemplateLiteral(_)
        | Expression::RegExpLiteral(_)
        | Expression::Super(_) => false,
        _ => true,
    }
}

fn is_symbol_key(key: &Expression<'_>, scoping: &Scoping) -> bool {
    matches!(key, Expression::StaticMemberExpression(member)
        if matches!(member.object.without_parentheses(), Expression::Identifier(root)
            if root.name.as_str() == "Symbol" && !is_declared_reference(scoping, root)))
}

impl GlobalReads<'_> {
    fn names_key(&self, key: &Expression<'_>) -> bool {
        match key.without_parentheses() {
            Expression::NumericLiteral(_) => false,
            Expression::StringLiteral(name) => name
                .value
                .as_str()
                .is_none_or(|name| self.names.contains(name)),
            other => !is_symbol_key(other, self.scoping),
        }
    }
}

impl<'a> VisitJs<'a> for GlobalReads<'_> {
    untwist_core::hooks!(
        visit_static_member_expression,
        visit_computed_member_expression
    );

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        self.found |= self.names.contains(it.property.name.as_str())
            && may_be_global(&it.object, self.scoping);
        walk_js::walk_static_member_expression(self, it);
    }

    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        self.found |= self.names_key(&it.expression) && may_be_global(&it.object, self.scoping);
        walk_js::walk_computed_member_expression(self, it);
    }
}

pub fn may_reach(
    program: &Program<'_>,
    symbols: &FxHashSet<SymbolId>,
    recognised: &FxHashSet<Span>,
    scoping: &Scoping,
) -> bool {
    if symbols.is_empty() {
        return false;
    }
    let mut reads = GlobalReads {
        names: symbols
            .iter()
            .map(|symbol| scoping.symbol_name(*symbol))
            .collect(),
        scoping,
        found: false,
    };
    for statement in &program.body {
        if !recognised.contains(&statement.span()) {
            reads.visit_statement(statement);
        }
    }
    reads.found
}
