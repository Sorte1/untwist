use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;

use super::chain::resolves_to;

struct Mentions<'s> {
    symbol: SymbolId,
    scoping: &'s Scoping,
    count: usize,
}

impl<'a> Visit<'a> for Mentions<'_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if resolves_to(it, self.symbol, self.scoping) {
            self.count += 1;
        }
    }

    fn visit_function(&mut self, _it: &Function<'a>, _flags: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _it: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _it: &Class<'a>) {}
}

pub fn plain_mentions(statements: &[Statement<'_>], symbol: SymbolId, scoping: &Scoping) -> usize {
    let mut found = Mentions {
        symbol,
        scoping,
        count: 0,
    };
    for statement in statements {
        found.visit_statement(statement);
    }
    found.count
}
