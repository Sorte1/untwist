use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::global::is_declared_reference;
use untwist_core::semantic::builtins::const_global_aliases;
use untwist_core::visit_js::{walk_js, VisitJs};

struct GlobalReads<'s> {
    names: FxHashSet<&'s str>,
    scoping: &'s Scoping,
    aliases: FxHashSet<SymbolId>,
    unknown_keys: bool,
    found: bool,
}

fn is_symbol_key(key: &Expression<'_>, scoping: &Scoping) -> bool {
    matches!(key, Expression::StaticMemberExpression(member)
        if matches!(member.object.without_parentheses(), Expression::Identifier(root)
            if root.name.as_str() == "Symbol" && !is_declared_reference(scoping, root)))
}

impl GlobalReads<'_> {
    fn is_alias(&self, id: &IdentifierReference<'_>) -> bool {
        id.reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| self.aliases.contains(&symbol))
    }

    fn may_be_global(&self, object: &Expression<'_>) -> bool {
        match object.without_parentheses() {
            Expression::Identifier(id) => {
                !is_declared_reference(self.scoping, id) || self.is_alias(id)
            }
            Expression::StaticMemberExpression(member) => self.may_be_global(&member.object),
            Expression::ComputedMemberExpression(member) => self.may_be_global(&member.object),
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

    fn names_key(&self, key: &Expression<'_>) -> bool {
        match key.without_parentheses() {
            Expression::NumericLiteral(_) => false,
            Expression::StringLiteral(name) => name
                .value
                .as_str()
                .is_none_or(|name| self.names.contains(name)),
            other => self.unknown_keys && !is_symbol_key(other, self.scoping),
        }
    }
}

impl<'a> VisitJs<'a> for GlobalReads<'_> {
    untwist_core::hooks!(
        visit_static_member_expression,
        visit_computed_member_expression
    );

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        self.found |=
            self.names.contains(it.property.name.as_str()) && self.may_be_global(&it.object);
        walk_js::walk_static_member_expression(self, it);
    }

    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        self.found |= self.names_key(&it.expression) && self.may_be_global(&it.object);
        walk_js::walk_computed_member_expression(self, it);
    }
}

fn reads(
    program: &Program<'_>,
    symbols: &FxHashSet<SymbolId>,
    recognised: &FxHashSet<Span>,
    (scoping, unknown_keys): (&Scoping, bool),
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
        aliases: const_global_aliases(program, scoping),
        unknown_keys,
        found: false,
    };
    for statement in &program.body {
        if !recognised.contains(&statement.span()) {
            reads.visit_statement(statement);
        }
    }
    reads.found
}

pub fn may_reach(
    program: &Program<'_>,
    symbols: &FxHashSet<SymbolId>,
    recognised: &FxHashSet<Span>,
    scoping: &Scoping,
) -> bool {
    reads(program, symbols, recognised, (scoping, true))
}

pub fn names(
    program: &Program<'_>,
    symbols: &FxHashSet<SymbolId>,
    recognised: &FxHashSet<Span>,
    scoping: &Scoping,
) -> bool {
    reads(program, symbols, recognised, (scoping, false))
}

struct Mentions<'n> {
    name: &'n str,
    found: bool,
}

impl<'a> VisitJs<'a> for Mentions<'_> {
    untwist_core::hooks!(visit_identifier_name, visit_string_literal);

    fn visit_identifier_name(&mut self, it: &IdentifierName<'a>) {
        self.found |= it.name.as_str() == self.name;
    }

    fn visit_string_literal(&mut self, it: &StringLiteral<'a>) {
        self.found |= it
            .value
            .as_str()
            .is_none_or(|value| value.contains(self.name));
    }
}

pub fn mentions(program: &Program<'_>, name: &str, recognised: &FxHashSet<Span>) -> bool {
    let mut mentions = Mentions { name, found: false };
    for statement in &program.body {
        if !recognised.contains(&statement.span()) {
            mentions.visit_statement(statement);
        }
    }
    mentions.found
}
