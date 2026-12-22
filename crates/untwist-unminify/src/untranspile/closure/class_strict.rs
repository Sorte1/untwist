use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::prop::through_chain;
use untwist_core::visit_js::{walk_js, VisitJs};

const RESERVED: [&str; 11] = [
    "implements",
    "interface",
    "let",
    "package",
    "private",
    "protected",
    "public",
    "static",
    "yield",
    "eval",
    "arguments",
];

struct Frame {
    params: Vec<SymbolId>,
    reads_arguments: bool,
}

struct Strict<'s> {
    scoping: &'s Scoping,
    forwards: &'s dyn Fn(&Expression<'_>) -> bool,
    frames: Vec<Frame>,
    nested_declarations: FxHashSet<Span>,
    plain_arguments: FxHashSet<ReferenceId>,
    bad: bool,
}

fn arguments_reference(expression: &Expression<'_>, scoping: &Scoping) -> Option<ReferenceId> {
    let Expression::Identifier(id) = expression.without_parentheses() else {
        return None;
    };
    let reference = id.reference_id.get()?;
    (id.name.as_str() == "arguments" && scoping.get_reference(reference).symbol_id().is_none())
        .then_some(reference)
}

fn plain_index(expression: &Expression<'_>) -> bool {
    matches!(
        expression.without_parentheses(),
        Expression::NumericLiteral(_) | Expression::Identifier(_)
    )
}

pub fn strict_neutral(
    function: &Function<'_>,
    scoping: &Scoping,
    forwards: &dyn Fn(&Expression<'_>) -> bool,
) -> bool {
    let mut strict = Strict {
        scoping,
        forwards,
        frames: Vec::new(),
        nested_declarations: FxHashSet::default(),
        plain_arguments: FxHashSet::default(),
        bad: false,
    };
    strict.visit_function(function, ScopeFlags::Function);
    !strict.bad
}

fn param_symbols(params: &FormalParameters<'_>) -> Option<Vec<SymbolId>> {
    if params.rest.is_some() {
        return None;
    }
    params
        .items
        .iter()
        .map(|param| match &param.pattern {
            BindingPattern::BindingIdentifier(id) if param.initializer.is_none() => {
                id.symbol_id.get()
            }
            _ => None,
        })
        .collect()
}

fn distinct(params: &FormalParameters<'_>) -> bool {
    let mut seen = FxHashSet::default();
    params.items.iter().all(|param| match &param.pattern {
        BindingPattern::BindingIdentifier(id) => seen.insert(id.name.as_str()),
        _ => false,
    })
}

fn legacy_octal_number(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() > 1 && bytes[0] == b'0' && bytes[1].is_ascii_digit()
}

fn legacy_octal_escape(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let mut at = 0;
    while at + 1 < bytes.len() {
        if bytes[at] != b'\\' {
            at += 1;
            continue;
        }
        let next = bytes[at + 1];
        let after_zero = bytes.get(at + 2).is_some_and(u8::is_ascii_digit);
        if matches!(next, b'1'..=b'9') || (next == b'0' && after_zero) {
            return true;
        }
        at += 2;
    }
    false
}

impl Strict<'_> {
    fn written(&self, symbol: SymbolId) -> bool {
        self.scoping
            .get_resolved_references(symbol)
            .any(|reference| reference.is_write())
    }

    fn frame_ok(&self, frame: &Frame) -> bool {
        !frame.reads_arguments || !frame.params.iter().any(|param| self.written(*param))
    }
}

impl<'a> VisitJs<'a> for Strict<'_> {
    untwist_core::hooks!(
        visit_function,
        visit_function_body,
        visit_identifier_reference,
        visit_binding_identifier,
        visit_this_expression,
        visit_with_statement,
        visit_unary_expression,
        visit_call_expression,
        visit_static_member_expression,
        visit_computed_member_expression,
        visit_simple_assignment_target,
        visit_spread_element,
        visit_numeric_literal,
        visit_string_literal,
    );

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let nested_declaration = !self.frames.is_empty() && it.is_declaration();
        if nested_declaration && !self.nested_declarations.contains(&it.span) {
            self.bad = true;
            return;
        }
        let Some(params) = param_symbols(&it.params) else {
            self.bad = true;
            return;
        };
        if it.generator || it.r#async || !distinct(&it.params) {
            self.bad = true;
            return;
        }
        self.frames.push(Frame {
            params,
            reads_arguments: false,
        });
        walk_js::walk_function(self, it, flags);
        if let Some(frame) = self.frames.pop() {
            self.bad |= !self.frame_ok(&frame);
        }
    }

    fn visit_function_body(&mut self, it: &FunctionBody<'a>) {
        for statement in &it.statements {
            if let Statement::FunctionDeclaration(function) = statement {
                self.nested_declarations.insert(function.span);
            }
        }
        walk_js::walk_function_body(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let name = it.name.as_str();
        let reference = it
            .reference_id
            .get()
            .map(|reference| self.scoping.get_reference(reference));
        let resolved = reference.is_some_and(|reference| reference.symbol_id().is_some());
        if name == "arguments" && !resolved {
            let plain = it
                .reference_id
                .get()
                .is_some_and(|reference| self.plain_arguments.contains(&reference));
            self.bad |= !plain || reference.is_none_or(|reference| reference.is_write());
            if let Some(frame) = self.frames.last_mut() {
                frame.reads_arguments = true;
            }
            return;
        }
        let unresolved_write = reference.is_none_or(|reference| reference.is_write() && !resolved);
        if RESERVED.contains(&name) || unresolved_write {
            self.bad = true;
        }
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if RESERVED.contains(&it.name.as_str()) {
            self.bad = true;
        }
    }

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        if self.frames.len() > 1 {
            self.bad = true;
        }
    }

    fn visit_with_statement(&mut self, _it: &WithStatement<'a>) {
        self.bad = true;
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        let deletes_name = it.operator == UnaryOperator::Delete
            && match through_chain(&it.argument) {
                Expression::Identifier(_) => true,
                Expression::ComputedMemberExpression(member) => {
                    arguments_reference(&member.object, self.scoping).is_some()
                }
                Expression::StaticMemberExpression(member) => {
                    arguments_reference(&member.object, self.scoping).is_some()
                }
                _ => false,
            };
        self.bad |= deletes_name;
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let direct_eval = matches!(it.callee.without_parentheses(),
            Expression::Identifier(id) if id.name.as_str() == "eval");
        self.bad |= direct_eval;
        let applies = matches!(it.callee.without_parentheses(),
            Expression::StaticMemberExpression(member) if member.property.name.as_str() == "apply");
        if let (true, Some(Argument::Identifier(_))) = (applies, it.arguments.get(1)) {
            let forwarded = it.arguments[1]
                .as_expression()
                .and_then(|argument| arguments_reference(argument, self.scoping));
            self.plain_arguments.extend(forwarded);
        }
        if (self.forwards)(&it.callee) {
            let forwarded = it
                .arguments
                .iter()
                .filter_map(Argument::as_expression)
                .filter_map(|argument| arguments_reference(argument, self.scoping));
            self.plain_arguments.extend(forwarded);
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        let frame_read = matches!(it.property.name.as_str(), "callee" | "caller")
            && matches!(it.object.without_parentheses(),
                Expression::Identifier(id) if id.name.as_str() == "arguments");
        self.bad |= frame_read;
        if it.property.name.as_str() == "length" {
            let read = arguments_reference(&it.object, self.scoping);
            self.plain_arguments.extend(read);
        }
        walk_js::walk_static_member_expression(self, it);
    }

    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        if plain_index(&it.expression) {
            let read = arguments_reference(&it.object, self.scoping);
            self.plain_arguments.extend(read);
        }
        walk_js::walk_computed_member_expression(self, it);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        let object = match it {
            SimpleAssignmentTarget::ComputedMemberExpression(member) => Some(&member.object),
            SimpleAssignmentTarget::StaticMemberExpression(member) => Some(&member.object),
            _ => None,
        };
        self.bad |=
            object.is_some_and(|object| arguments_reference(object, self.scoping).is_some());
        walk_js::walk_simple_assignment_target(self, it);
    }

    fn visit_spread_element(&mut self, it: &SpreadElement<'a>) {
        let spread = arguments_reference(&it.argument, self.scoping);
        self.plain_arguments.extend(spread);
        walk_js::walk_spread_element(self, it);
    }

    fn visit_numeric_literal(&mut self, it: &NumericLiteral<'a>) {
        self.bad |= it.raw.is_some_and(|raw| legacy_octal_number(raw.as_str()));
    }

    fn visit_string_literal(&mut self, it: &StringLiteral<'a>) {
        self.bad |= it.raw.is_some_and(|raw| legacy_octal_escape(raw.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use super::{legacy_octal_escape, legacy_octal_number};

    #[test]
    fn legacy_octal_spellings_are_found() {
        assert!(legacy_octal_number("07"));
        assert!(!legacy_octal_number("0"));
        assert!(!legacy_octal_number("0.5"));
        assert!(legacy_octal_escape("'\\101'"));
        assert!(legacy_octal_escape("'\\08'"));
        assert!(!legacy_octal_escape("'\\0'"));
        assert!(!legacy_octal_escape("'\\\\1'"));
    }
}
