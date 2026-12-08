use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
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
    frames: Vec<Frame>,
    nested_declarations: FxHashSet<Span>,
    bad: bool,
}

pub fn strict_neutral(function: &Function<'_>, scoping: &Scoping) -> bool {
    let mut strict = Strict {
        scoping,
        frames: Vec::new(),
        nested_declarations: FxHashSet::default(),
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
            && matches!(it.argument.without_parentheses(), Expression::Identifier(_));
        self.bad |= deletes_name;
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let direct_eval = matches!(it.callee.without_parentheses(),
            Expression::Identifier(id) if id.name.as_str() == "eval");
        self.bad |= direct_eval;
        walk_js::walk_call_expression(self, it);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        let frame_read = matches!(it.property.name.as_str(), "callee" | "caller")
            && matches!(it.object.without_parentheses(),
                Expression::Identifier(id) if id.name.as_str() == "arguments");
        self.bad |= frame_read;
        walk_js::walk_static_member_expression(self, it);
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
