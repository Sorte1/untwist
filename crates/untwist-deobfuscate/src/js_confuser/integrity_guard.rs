use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, LogicalOperator};
use oxc_syntax::symbol::SymbolId;

const SENSITIVE: [char; 11] = [' ', '\n', ';', ',', '{', '}', '(', ')', '.', '[', ']'];

pub(super) fn cyrb53(text: &str, seed: u32) -> f64 {
    let mut h1: u32 = 0xdead_beef ^ seed;
    let mut h2: u32 = 0x41c6_ce57 ^ seed;
    for unit in text.encode_utf16() {
        h1 = (h1 ^ u32::from(unit)).wrapping_mul(2_654_435_761);
        h2 = (h2 ^ u32::from(unit)).wrapping_mul(1_597_334_677);
    }
    h1 = (h1 ^ (h1 >> 16)).wrapping_mul(2_246_822_507)
        ^ (h2 ^ (h2 >> 13)).wrapping_mul(3_266_489_909);
    h2 = (h2 ^ (h2 >> 16)).wrapping_mul(2_246_822_507)
        ^ (h1 ^ (h1 >> 13)).wrapping_mul(3_266_489_909);
    4_294_967_296.0 * f64::from(h2 & 0x001f_ffff) + f64::from(h1)
}

pub(super) fn text_of(source: &str, span: Span) -> &str {
    source
        .get(span.start as usize..span.end as usize)
        .unwrap_or("")
}

pub(super) fn without_sensitive(text: &str) -> String {
    text.chars().filter(|c| !SENSITIVE.contains(c)).collect()
}

pub(super) fn hashed(source: &str, span: Span) -> String {
    without_sensitive(text_of(source, span))
}

pub(super) struct Guard {
    pub(super) owner: SymbolId,
    pub(super) hash: SymbolId,
    pub(super) key: String,
    pub(super) cache: Span,
    pub(super) test: Span,
    pub(super) target: SymbolId,
    pub(super) seed: f64,
    pub(super) expected: f64,
    pub(super) local: SymbolId,
}

impl Guard {
    pub(super) fn has_a_cyrb_seed(&self) -> bool {
        self.seed.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&self.seed)
    }

    pub(super) fn passes(&self, source: &str, target: Span) -> bool {
        self.has_a_cyrb_seed() && cyrb53(&hashed(source, target), self.seed as u32) == self.expected
    }
}

pub(super) fn symbol_of(expr: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    match expr.without_parentheses() {
        Expression::Identifier(id) => scoping.get_reference(id.reference_id.get()?).symbol_id(),
        _ => None,
    }
}

fn own_member<'k>(expr: &'k Expression<'_>, scoping: &Scoping) -> Option<(SymbolId, &'k str)> {
    match expr.without_parentheses() {
        Expression::StaticMemberExpression(member) => Some((
            symbol_of(&member.object, scoping)?,
            member.property.name.as_str(),
        )),
        _ => None,
    }
}

fn cached_hash<'k, 'a>(
    init: &'k Expression<'a>,
    scoping: &Scoping,
) -> Option<(SymbolId, &'k str, &'k CallExpression<'a>)> {
    let Expression::LogicalExpression(logical) = init.without_parentheses() else {
        return None;
    };
    if logical.operator != LogicalOperator::Or {
        return None;
    }
    let (owner, key) = own_member(&logical.left, scoping)?;
    let Expression::AssignmentExpression(assign) = logical.right.without_parentheses() else {
        return None;
    };
    let AssignmentTarget::StaticMemberExpression(target) = &assign.left else {
        return None;
    };
    let same_target =
        symbol_of(&target.object, scoping) == Some(owner) && target.property.name.as_str() == key;
    let Expression::CallExpression(call) = assign.right.without_parentheses() else {
        return None;
    };
    (assign.operator == AssignmentOperator::Assign && same_target).then_some((owner, key, call))
}

fn plain_params<'k>(function: &'k Function<'_>) -> Option<Vec<&'k str>> {
    if function.params.rest.is_some() {
        return None;
    }
    function
        .params
        .items
        .iter()
        .map(|param| match (&param.pattern, &param.initializer) {
            (BindingPattern::BindingIdentifier(id), None) => Some(id.name.as_str()),
            _ => None,
        })
        .collect()
}

pub(super) fn guard(function: &Function<'_>, scoping: &Scoping) -> Option<Guard> {
    let body = function.body.as_ref()?;
    let [Statement::VariableDeclaration(cache), Statement::IfStatement(check)] =
        body.statements.as_slice()
    else {
        return None;
    };
    let own = function.id.as_ref()?.symbol_id.get()?;
    let params = plain_params(function)?;
    let [declarator] = cache.declarations.as_slice() else {
        return None;
    };
    let BindingPattern::BindingIdentifier(local) = &declarator.id else {
        return None;
    };
    if params.contains(&local.name.as_str()) {
        return None;
    }
    let (owner, key, call) = cached_hash(declarator.init.as_ref()?, scoping)?;
    let [Argument::Identifier(target), Argument::NumericLiteral(seed)] = call.arguments.as_slice()
    else {
        return None;
    };
    let Expression::BinaryExpression(test) = check.test.without_parentheses() else {
        return None;
    };
    let Expression::NumericLiteral(expected) = &test.right else {
        return None;
    };
    let local = local.symbol_id.get()?;
    let linked = owner == own
        && test.operator == BinaryOperator::StrictEquality
        && symbol_of(&test.left, scoping) == Some(local);
    linked.then(|| {
        Some(Guard {
            owner,
            hash: symbol_of(&call.callee, scoping)?,
            key: key.to_string(),
            cache: cache.span,
            test: test.span,
            target: scoping
                .get_reference(target.reference_id.get()?)
                .symbol_id()?,
            seed: seed.value,
            expected: expected.value,
            local,
        })
    })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cyrb53_matches_js_confuser() {
        let source =
            "function __p_1lka(first,second){return function(value){return second(first(value))}}";
        let text = hashed(source, Span::new(0, source.len() as u32));
        assert_eq!(cyrb53(&text, 8_843_169), 1_724_188_293_286_704.0);
    }
}
