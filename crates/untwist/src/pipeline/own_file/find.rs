use oxc_ast::ast::*;
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use untwist_core::visit_js::{walk_js, VisitJs};

use super::flow::{Flow, Key, Source};
use super::paths::Paths;

const CALLBACK_READS: [&str; 2] = ["arguments", "eval"];

fn hands_on<'a>(flow: &Flow<'a, '_>, call: &CallExpression<'a>) -> bool {
    let paths = Paths::new(flow, None);
    call.arguments
        .iter()
        .skip_while(|argument| !argument.as_expression().is_some_and(|path| paths.own(path)))
        .skip(1)
        .any(|argument| !keeps_bytes(argument))
}

fn keeps_bytes(argument: &Argument<'_>) -> bool {
    match argument
        .as_expression()
        .map(Expression::without_parentheses)
    {
        Some(Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_)) => {
            let mut names = Names::default();
            names.visit_argument(argument);
            !names.found
        }
        Some(value) => inert(value),
        None => false,
    }
}

fn inert(value: &Expression<'_>) -> bool {
    match value.without_parentheses() {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        Expression::ObjectExpression(object) => object.properties.iter().all(|property| {
            matches!(
                property,
                ObjectPropertyKind::ObjectProperty(property)
                    if !property.computed
                        && !property.method
                        && property.kind == PropertyKind::Init
                        && inert(&property.value)
            )
        }),
        _ => false,
    }
}

#[derive(Default)]
struct Names {
    found: bool,
}

impl<'a> VisitJs<'a> for Names {
    untwist_core::hooks!(visit_identifier_reference);

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.found |= CALLBACK_READS.contains(&it.name.as_str());
    }
}

fn hands_a_function<'a>(flow: &Flow<'a, '_>, call: &CallExpression<'a>) -> bool {
    let paths = Paths::new(flow, None);
    call.arguments
        .iter()
        .skip_while(|argument| !argument.as_expression().is_some_and(|path| paths.own(path)))
        .skip(1)
        .any(|argument| {
            matches!(
                argument
                    .as_expression()
                    .map(Expression::without_parentheses),
                Some(Expression::FunctionExpression(_) | Expression::ArrowFunctionExpression(_))
            )
        })
}

fn passes_a_path<'a>(flow: &Flow<'a, '_>, call: &CallExpression<'a>) -> Option<Key<'a>> {
    let Expression::Identifier(callee) = call.callee.without_parentheses() else {
        return None;
    };
    let paths = Paths::new(flow, None);
    call.arguments
        .iter()
        .filter_map(Argument::as_expression)
        .any(|argument| paths.own(argument))
        .then(|| flow.read(callee))
}

pub(super) struct Find<'k, 'a, 's> {
    flow: &'k Flow<'a, 's>,
    open: bool,
    cheap: bool,
    pub(super) found: bool,
    pub(super) unsure: bool,
    pub(super) passing: Vec<Key<'a>>,
    pub(super) aliases: bool,
}

impl<'k, 'a, 's> Find<'k, 'a, 's> {
    pub(super) fn new(flow: &'k Flow<'a, 's>, cheap: bool) -> Self {
        Self {
            flow,
            open: false,
            cheap,
            found: false,
            unsure: false,
            passing: Vec::new(),
            aliases: false,
        }
    }

    fn pass(&mut self, open: bool, expression: &Expression<'a>) {
        self.open = open;
        self.visit_expression(expression);
    }

    fn call(&mut self, it: &CallExpression<'a>, open: bool) {
        if let Some(read) = self.flow.runs_its_own_text(it) {
            self.visit_expression(&it.callee);
            self.visit_expression(&read.callee);
            return walk_js::walk_arguments(self, &read.arguments);
        }
        match self.flow.source(it, None) {
            Some(Source::Sealed) => self.found = true,
            Some(Source::Content) if !open || hands_on(self.flow, it) => self.found = true,
            Some(Source::Content) => {
                self.unsure |= self.cheap && hands_a_function(self.flow, it);
                walk_js::walk_call_expression(self, it)
            }
            None => {
                if self.aliases {
                    self.passing.extend(passes_a_path(self.flow, it));
                }
                walk_js::walk_call_expression(self, it)
            }
        }
    }

    fn sequence(&mut self, it: &SequenceExpression<'a>, open: bool) {
        if let Some((last, rest)) = it.expressions.split_last() {
            for expression in rest {
                self.pass(true, expression);
            }
            self.pass(open, last);
        }
    }

    fn passes_on(&mut self, it: &Expression<'a>, open: bool) -> bool {
        match it {
            Expression::Identifier(id) => self.found |= !open && self.flow.holds_content(id),
            Expression::ParenthesizedExpression(inner) => self.pass(open, &inner.expression),
            Expression::SequenceExpression(sequence) => self.sequence(sequence, open),
            Expression::ConditionalExpression(choice) => {
                self.visit_expression(&choice.test);
                self.pass(open, &choice.consequent);
                self.pass(open, &choice.alternate);
            }
            Expression::LogicalExpression(logical) => {
                self.visit_expression(&logical.left);
                self.pass(open, &logical.right);
            }
            Expression::AwaitExpression(wait) => self.pass(open, &wait.argument),
            Expression::UnaryExpression(unary)
                if matches!(unary.operator, UnaryOperator::Typeof | UnaryOperator::Void) =>
            {
                self.pass(true, &unary.argument)
            }
            Expression::AssignmentExpression(assignment)
                if assignment.operator == AssignmentOperator::Assign
                    && matches!(
                        assignment.left,
                        AssignmentTarget::AssignmentTargetIdentifier(_)
                    ) =>
            {
                self.pass(open, &assignment.right)
            }
            Expression::CallExpression(call) => self.call(call, open),
            _ => return false,
        }
        true
    }
}

impl<'a> VisitJs<'a> for Find<'_, 'a, '_> {
    untwist_core::hooks!(
        visit_expression,
        visit_expression_statement,
        visit_variable_declarator,
        visit_arrow_function_expression,
        visit_export_declaration,
        visit_export_specifier
    );

    fn visit_expression(&mut self, it: &Expression<'a>) {
        let open = std::mem::take(&mut self.open);
        if self.found || self.passes_on(it, open) {
            return;
        }
        walk_js::walk_expression(self, it);
    }

    fn visit_expression_statement(&mut self, it: &ExpressionStatement<'a>) {
        self.pass(true, &it.expression);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        self.visit_binding_pattern(&it.id);
        if let Some(init) = &it.init {
            self.pass(true, init);
        }
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        match it.get_expression() {
            Some(body) => {
                self.visit_formal_parameters(&it.params);
                self.pass(false, body);
            }
            None => walk_js::walk_arrow_function_expression(self, it),
        }
    }

    fn visit_export_declaration(&mut self, it: &ExportDeclaration<'a>) {
        if let Declaration::VariableDeclaration(declaration) = &it.declaration {
            self.found |= declaration
                .declarations
                .iter()
                .flat_map(|declarator| declarator.id.get_binding_identifiers())
                .any(|id| self.flow.content.contains(&self.flow.bound(id)));
        }
        walk_js::walk_export_declaration(self, it);
    }

    fn visit_export_specifier(&mut self, it: &ExportSpecifier<'a>) {
        if let ModuleExportName::IdentifierReference(id) = &it.local {
            self.found |= self.flow.holds_content(id);
        }
        walk_js::walk_export_specifier(self, it);
    }
}
