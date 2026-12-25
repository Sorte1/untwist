use oxc_allocator::{Allocator, TakeIn, Vec as ArenaVec};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk, walk_mut, Visit, VisitMut};
use oxc_span::GetSpan;
use oxc_syntax::operator::BinaryOperator;
use oxc_syntax::precedence::{GetPrecedence, Precedence};
use oxc_syntax::scope::ScopeFlags;

#[derive(Default)]
struct Scan {
    found: bool,
}

impl<'a> Visit<'a> for Scan {
    fn visit_expression(&mut self, it: &Expression<'a>) {
        if !self.found {
            walk::walk_expression(self, it);
        }
    }

    fn visit_statement(&mut self, it: &Statement<'a>) {
        if !self.found {
            walk::walk_statement(self, it);
        }
    }

    fn visit_jsx_element(&mut self, _: &JSXElement<'a>) {
        self.found = true;
    }

    fn visit_jsx_fragment(&mut self, _: &JSXFragment<'a>) {
        self.found = true;
    }
}

fn may_hold_a_tag(code: &str) -> bool {
    ["/>", "</"]
        .iter()
        .any(|end| memchr::memmem::find(code.as_bytes(), end.as_bytes()).is_some())
}

pub fn in_program(code: &str, program: &Program<'_>) -> bool {
    let mut scan = Scan::default();
    if may_hold_a_tag(code) {
        scan.visit_program(program);
    }
    scan.found
}

pub fn in_function(code: &str, function: &Function<'_>) -> bool {
    let mut scan = Scan::default();
    if may_hold_a_tag(code) {
        walk::walk_function(&mut scan, function, ScopeFlags::Function);
    }
    scan.found
}

fn is_jsx(it: &Expression<'_>) -> bool {
    matches!(it, Expression::JSXElement(_) | Expression::JSXFragment(_))
}

fn operand_floor(operator: BinaryOperator) -> Precedence {
    if operator == BinaryOperator::Exponential {
        Precedence::Multiply
    } else {
        operator.precedence()
    }
}

fn last_jsx<'b, 'a>(
    it: &'b mut Expression<'a>,
    floor: Precedence,
) -> Option<&'b mut Expression<'a>> {
    if is_jsx(it) {
        return Some(it);
    }
    match it {
        Expression::ParenthesizedExpression(inner) => last_jsx(&mut inner.expression, floor),
        Expression::UnaryExpression(unary) => last_jsx(&mut unary.argument, Precedence::Prefix),
        Expression::AwaitExpression(wait) => last_jsx(&mut wait.argument, Precedence::Prefix),
        Expression::BinaryExpression(binary) if binary.operator.precedence() > floor => {
            let inner = operand_floor(binary.operator);
            last_jsx(&mut binary.right, inner)
        }
        Expression::PrivateInExpression(check) if Precedence::Compare > floor => {
            last_jsx(&mut check.right, Precedence::Compare)
        }
        _ => None,
    }
}

fn first_jsx<'b, 'a>(
    it: &'b mut Expression<'a>,
    floor: Precedence,
) -> Option<&'b mut Expression<'a>> {
    if is_jsx(it) {
        return Some(it);
    }
    match it {
        Expression::ParenthesizedExpression(inner) => first_jsx(&mut inner.expression, floor),
        Expression::BinaryExpression(binary) if binary.operator.precedence() > floor => {
            first_jsx(&mut binary.left, floor)
        }
        _ => None,
    }
}

fn without_parens<'b, 'a>(it: &'b mut Expression<'a>) -> &'b mut Expression<'a> {
    match it {
        Expression::ParenthesizedExpression(inner) => without_parens(&mut inner.expression),
        other => other,
    }
}

struct Parens<'a> {
    builder: AstBuilder<'a>,
    minify: bool,
    added: bool,
}

impl<'a> Parens<'a> {
    fn around(&mut self, it: &mut Expression<'a>) {
        let span = it.span();
        let inner = it.take_in(&self.builder);
        let parts = ArenaVec::from_array_in([inner], &self.builder);
        *it = Expression::new_sequence_expression(span, parts, &self.builder);
        self.added = true;
    }

    fn around_head(&mut self, it: &mut Expression<'a>) {
        let head = without_parens(it);
        if is_jsx(head) {
            self.around(head);
        }
    }

    fn around_commas(&mut self, it: &mut Expression<'a>) {
        let commas = without_parens(it);
        let Expression::SequenceExpression(sequence) = commas else {
            return;
        };
        let span = sequence.span;
        let parts = sequence.expressions.take_in(&self.builder);
        let arguments =
            ArenaVec::from_iter_in(parts.into_iter().map(Argument::from), &self.builder);
        let nameless = Expression::new_identifier(span, "", &self.builder);
        *commas =
            Expression::new_call_expression(span, nameless, None, arguments, false, &self.builder);
        self.added = true;
    }
}

impl<'a> VisitMut<'a> for Parens<'a> {
    fn visit_binary_expression(&mut self, it: &mut BinaryExpression<'a>) {
        walk_mut::walk_binary_expression(self, it);
        if it.operator == BinaryOperator::LessThan {
            if let Some(tag) = last_jsx(&mut it.left, Precedence::Equals) {
                self.around(tag);
            }
        }
        let opens = matches!(
            it.operator,
            BinaryOperator::LessThan | BinaryOperator::ShiftLeft
        );
        if self.minify && opens {
            if let Some(tag) = first_jsx(&mut it.right, it.operator.precedence()) {
                self.around(tag);
            }
        }
    }

    fn visit_static_member_expression(&mut self, it: &mut StaticMemberExpression<'a>) {
        walk_mut::walk_static_member_expression(self, it);
        self.around_head(&mut it.object);
    }

    fn visit_computed_member_expression(&mut self, it: &mut ComputedMemberExpression<'a>) {
        walk_mut::walk_computed_member_expression(self, it);
        self.around_head(&mut it.object);
    }

    fn visit_private_field_expression(&mut self, it: &mut PrivateFieldExpression<'a>) {
        walk_mut::walk_private_field_expression(self, it);
        self.around_head(&mut it.object);
    }

    fn visit_call_expression(&mut self, it: &mut CallExpression<'a>) {
        walk_mut::walk_call_expression(self, it);
        self.around_head(&mut it.callee);
    }

    fn visit_new_expression(&mut self, it: &mut NewExpression<'a>) {
        walk_mut::walk_new_expression(self, it);
        self.around_head(&mut it.callee);
    }

    fn visit_tagged_template_expression(&mut self, it: &mut TaggedTemplateExpression<'a>) {
        walk_mut::walk_tagged_template_expression(self, it);
        self.around_head(&mut it.tag);
    }

    fn visit_ts_non_null_expression(&mut self, it: &mut TSNonNullExpression<'a>) {
        walk_mut::walk_ts_non_null_expression(self, it);
        self.around_head(&mut it.expression);
    }

    fn visit_class(&mut self, it: &mut Class<'a>) {
        walk_mut::walk_class(self, it);
        if let Some(heritage) = &mut it.heritage {
            self.around_head(&mut heritage.expression);
        }
    }

    fn visit_jsx_expression_container(&mut self, it: &mut JSXExpressionContainer<'a>) {
        walk_mut::walk_jsx_expression_container(self, it);
        if let Some(expression) = it.expression.as_expression_mut() {
            self.around_commas(expression);
        }
    }

    fn visit_jsx_spread_child(&mut self, it: &mut JSXSpreadChild<'a>) {
        walk_mut::walk_jsx_spread_child(self, it);
        self.around_commas(&mut it.expression);
    }
}

fn parens(alloc: &Allocator, minify: bool) -> Parens<'_> {
    Parens {
        builder: AstBuilder::new(alloc),
        minify,
        added: false,
    }
}

pub fn add_to_program<'a>(program: &mut Program<'a>, alloc: &'a Allocator, minify: bool) -> bool {
    let mut parens = parens(alloc, minify);
    parens.visit_program(program);
    parens.added
}

pub fn add_to_function<'a>(
    function: &mut Function<'a>,
    alloc: &'a Allocator,
    minify: bool,
) -> bool {
    let mut parens = parens(alloc, minify);
    walk_mut::walk_function(&mut parens, function, ScopeFlags::Function);
    parens.added
}
