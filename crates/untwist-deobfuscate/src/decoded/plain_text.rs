use oxc_ast::ast::*;
use oxc_ast::AstKind;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::visit_js::VisitJs;

const QUIET_FUNCTIONS: [&str; 7] = [
    "parseInt",
    "parseFloat",
    "String",
    "Number",
    "isNaN",
    "decodeURIComponent",
    "encodeURIComponent",
];
const QUIET_METHODS: [&str; 10] = [
    "charAt",
    "charCodeAt",
    "fromCharCode",
    "indexOf",
    "slice",
    "substring",
    "substr",
    "concat",
    "join",
    "toString",
];
const QUIET_VALUES: [&str; 4] = ["undefined", "NaN", "Infinity", "arguments"];

struct PlainText<'s> {
    scoping: &'s Scoping,
    scopes: &'s [ScopeId],
    functions: FxHashSet<SymbolId>,
    called: FxHashSet<Span>,
    plain: bool,
    loops: bool,
}

fn is_function(expr: &Expression<'_>) -> bool {
    matches!(
        expr.without_parentheses(),
        Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)
    )
}

impl PlainText<'_> {
    fn symbol(&self, id: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.scoping
            .get_reference(id.reference_id.get()?)
            .symbol_id()
    }

    fn is_own(&self, symbol: SymbolId) -> bool {
        self.functions.contains(&symbol)
            || self
                .scoping
                .scope_ancestors(self.scoping.symbol_scope_id(symbol))
                .any(|scope| self.scopes.contains(&scope))
    }

    fn reads(&self, id: &IdentifierReference<'_>) -> bool {
        match self.symbol(id) {
            Some(symbol) => self.is_own(symbol),
            None => self.called.contains(&id.span) || QUIET_VALUES.contains(&id.name.as_str()),
        }
    }

    fn assigns(&self, assign: &AssignmentExpression<'_>) -> bool {
        let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
            return false;
        };
        self.symbol(id).is_some_and(|symbol| {
            self.is_own(symbol) && (!self.functions.contains(&symbol) || is_function(&assign.right))
        })
    }

    fn updates(&self, update: &UpdateExpression<'_>) -> bool {
        let SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = &update.argument else {
            return false;
        };
        self.symbol(id)
            .is_some_and(|symbol| self.is_own(symbol) && !self.functions.contains(&symbol))
    }

    fn calls(&mut self, callee: &Expression<'_>) -> bool {
        match callee.without_parentheses() {
            Expression::Identifier(id) => match self.symbol(id) {
                Some(symbol) => self.functions.contains(&symbol),
                None => {
                    self.called.insert(id.span);
                    QUIET_FUNCTIONS.contains(&id.name.as_str())
                }
            },
            Expression::StaticMemberExpression(member) => {
                self.calls_method(&member.object, member.property.name.as_str())
            }
            Expression::ComputedMemberExpression(member) => match &member.expression {
                Expression::StringLiteral(key) => {
                    self.calls_method(&member.object, key.value.as_str().unwrap_or(""))
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn calls_method(&mut self, object: &Expression<'_>, name: &str) -> bool {
        if let (Expression::Identifier(id), "fromCharCode") = (object, name) {
            if id.name == "String" {
                self.called.insert(id.span);
            }
        }
        QUIET_METHODS.contains(&name)
    }

    fn allows(&mut self, kind: AstKind<'_>) -> bool {
        match kind {
            AstKind::IdentifierReference(id) => self.reads(id),
            AstKind::AssignmentExpression(assign) => self.assigns(assign),
            AstKind::UpdateExpression(update) => self.updates(update),
            AstKind::CallExpression(call) => self.calls(&call.callee),
            AstKind::UnaryExpression(unary) => unary.operator != UnaryOperator::Delete,
            AstKind::Function(function) => !function.r#async && !function.generator,
            AstKind::ArrowFunctionExpression(arrow) => !arrow.r#async,
            AstKind::IdentifierName(_)
            | AstKind::BindingIdentifier(_)
            | AstKind::ArrayExpression(_)
            | AstKind::Elision(_)
            | AstKind::TemplateLiteral(_)
            | AstKind::TemplateElement(_)
            | AstKind::ComputedMemberExpression(_)
            | AstKind::StaticMemberExpression(_)
            | AstKind::BinaryExpression(_)
            | AstKind::LogicalExpression(_)
            | AstKind::ConditionalExpression(_)
            | AstKind::SequenceExpression(_)
            | AstKind::ParenthesizedExpression(_)
            | AstKind::Directive(_)
            | AstKind::BlockStatement(_)
            | AstKind::VariableDeclaration(_)
            | AstKind::VariableDeclarator(_)
            | AstKind::EmptyStatement(_)
            | AstKind::ExpressionStatement(_)
            | AstKind::IfStatement(_)
            | AstKind::ForStatement(_)
            | AstKind::WhileStatement(_)
            | AstKind::DoWhileStatement(_)
            | AstKind::BreakStatement(_)
            | AstKind::ContinueStatement(_)
            | AstKind::ReturnStatement(_)
            | AstKind::FormalParameters(_)
            | AstKind::FormalParameter(_)
            | AstKind::FunctionBody(_)
            | AstKind::BooleanLiteral(_)
            | AstKind::NullLiteral(_)
            | AstKind::NumericLiteral(_)
            | AstKind::StringLiteral(_)
            | AstKind::RegExpLiteral(_) => true,
            _ => false,
        }
    }
}

impl<'a> VisitJs<'a> for PlainText<'_> {
    untwist_core::hooks!(enter_node);

    fn enter_node(&mut self, kind: AstKind<'a>) {
        self.plain = self.plain && self.allows(kind);
        self.loops |= matches!(
            kind,
            AstKind::ForStatement(_) | AstKind::WhileStatement(_) | AstKind::DoWhileStatement(_)
        );
    }
}

fn read(
    functions: &[&Function<'_>],
    names: FxHashSet<SymbolId>,
    scoping: &Scoping,
) -> (bool, bool) {
    let scopes: Vec<ScopeId> = functions
        .iter()
        .filter_map(|function| function.scope_id.get())
        .collect();
    let mut text = PlainText {
        scoping,
        scopes: &scopes,
        functions: names,
        called: FxHashSet::default(),
        plain: true,
        loops: false,
    };
    for function in functions {
        text.visit_function(function, ScopeFlags::Function);
    }
    (text.plain, text.loops)
}

fn declared_names(functions: &[&Function<'_>]) -> FxHashSet<SymbolId> {
    functions
        .iter()
        .filter_map(|function| function.id.as_ref()?.symbol_id.get())
        .collect()
}

pub(super) fn is_plain(functions: &[&Function<'_>], scoping: &Scoping) -> bool {
    read(functions, declared_names(functions), scoping).0
}

pub(crate) fn has_no_effect(
    functions: &[&Function<'_>],
    bound_names: FxHashSet<SymbolId>,
    scoping: &Scoping,
    assumed_to_end: bool,
) -> bool {
    let names = declared_names(functions)
        .union(&bound_names)
        .copied()
        .collect();
    let (is_plain, loops) = read(functions, names, scoping);
    is_plain && (assumed_to_end || !loops)
}

#[cfg(test)]
mod tests {
    use oxc_allocator::Allocator;
    use oxc_ast::ast::{Function, Statement};
    use oxc_semantic::Scoping;
    use rustc_hash::FxHashSet;
    use untwist_core::parse::parse_program;
    use untwist_core::semantic::build_scoping;

    use super::{has_no_effect, is_plain};

    fn judged(body: &str, judge: fn(&[&Function<'_>], &Scoping) -> bool) -> bool {
        let source = format!("var outer; function decoder(a, b) {{ {body} }}");
        let allocator = Allocator::default();
        let program = parse_program(&allocator, &source).program;
        let scoping = build_scoping(&program).scoping;
        let functions: Vec<&Function<'_>> = program
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::FunctionDeclaration(function) => Some(&**function),
                _ => None,
            })
            .collect();
        judge(&functions, &scoping)
    }

    fn is_plain_decoder(body: &str) -> bool {
        judged(body, is_plain)
    }

    #[test]
    fn a_loop_has_no_effect_only_where_it_is_assumed_to_end() {
        let loops = [
            "for (;;) {}",
            "while (a) { a = b; }",
            "do { a = b; } while (a);",
        ];
        for body in loops {
            assert!(is_plain_decoder(body), "{body}");
            assert!(
                judged(body, |all, scoping| has_no_effect(
                    all,
                    FxHashSet::default(),
                    scoping,
                    true
                )),
                "{body}"
            );
            assert!(
                !judged(body, |all, scoping| has_no_effect(
                    all,
                    FxHashSet::default(),
                    scoping,
                    false
                )),
                "{body}"
            );
        }
        assert!(judged("return a;", |all, scoping| has_no_effect(
            all,
            FxHashSet::default(),
            scoping,
            false
        )));
        assert!(!judged("a.b = 1;", |all, scoping| has_no_effect(
            all,
            FxHashSet::default(),
            scoping,
            true
        )));
    }

    #[test]
    fn only_listed_forms_are_plain() {
        let plain = [
            "a = a - 0; var c = [1, 'x']; return c[a];",
            "return parseInt('1') + 'x'.charCodeAt(0) + String.fromCharCode(a);",
            "decoder = function () { return undefined; }; return decoder(a);",
        ];
        let refused = [
            "return zed;",
            "return typeof zed;",
            "return outer;",
            "return this;",
            "return { a: 1 };",
            "return new decoder();",
            "return a`x`;",
            "try { a = 1; } catch (e) {}",
            "throw a;",
            "return [...a];",
            "return delete a.b;",
            "return zed(a);",
            "return a.push(1);",
            "a.b = 1;",
            "a.b++;",
            "[a.b] = [1];",
            "for (a of b);",
            "outer = 1;",
        ];
        for body in plain {
            assert!(is_plain_decoder(body), "{body}");
        }
        for body in refused {
            assert!(!is_plain_decoder(body), "{body}");
        }
    }
}
