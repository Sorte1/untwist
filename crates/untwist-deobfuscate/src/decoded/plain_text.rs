use oxc_ast::ast::*;
use oxc_ast::AstKind;
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::scope::ScopeFlags;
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
    spans: &'s [Span],
    functions: FxHashSet<SymbolId>,
    called: FxHashSet<Span>,
    plain: bool,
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
        let declared = self.scoping.symbol_span(symbol);
        self.functions.contains(&symbol)
            || self
                .spans
                .iter()
                .any(|span| span.start <= declared.start && declared.end <= span.end)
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
    }
}

pub(super) fn is_plain(functions: &[&Function<'_>], scoping: &Scoping) -> bool {
    let spans: Vec<Span> = functions.iter().map(|function| function.span).collect();
    let named = functions
        .iter()
        .filter_map(|function| function.id.as_ref()?.symbol_id.get())
        .collect();
    let mut text = PlainText {
        scoping,
        spans: &spans,
        functions: named,
        called: FxHashSet::default(),
        plain: true,
    };
    for function in functions {
        text.visit_function(function, ScopeFlags::Function);
    }
    text.plain
}
