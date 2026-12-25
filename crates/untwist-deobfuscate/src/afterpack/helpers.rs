use oxc_allocator::{Allocator, CloneIn, TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk, walk_mut, Visit, VisitMut};
use oxc_span::{Span, SPAN};
use oxc_syntax::operator::{BinaryOperator, LogicalOperator, UnaryOperator};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_eval::coerce::to_int32;
use untwist_eval::fold::{const_to_expression, Const};

const GLOBAL: &str = "globalThis";
const ROUNDS: usize = 4;
const CONSTRUCT: [&str; 3] = [GLOBAL, "Reflect", "construct"];
const REGEXP: [&str; 2] = [GLOBAL, "RegExp"];

fn path_of<'k>(expr: &'k Expression<'_>) -> Option<Vec<&'k str>> {
    match expr.without_parentheses() {
        Expression::Identifier(id) if id.name == GLOBAL => Some(vec![GLOBAL]),
        Expression::StaticMemberExpression(member) if !member.optional => {
            let mut path = path_of(&member.object)?;
            path.push(member.property.name.as_str());
            Some(path)
        }
        Expression::ComputedMemberExpression(member) if !member.optional => {
            let Expression::StringLiteral(key) = &member.expression else {
                return None;
            };
            let mut path = path_of(&member.object)?;
            path.push(key.value.as_str()?);
            Some(path)
        }
        _ => None,
    }
}

fn guarded_path<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    if path_of(expr).is_some() {
        return Some(expr);
    }
    let Expression::LogicalExpression(logical) = expr.without_parentheses() else {
        return None;
    };
    let (base, member) = (path_of(&logical.left)?, path_of(&logical.right)?);
    let extends = member.len() == base.len() + 1 && member.starts_with(&base);
    (logical.operator == LogicalOperator::And && extends).then_some(&logical.right)
}

#[derive(Default)]
struct Scan<'n, 'a> {
    names: FxHashMap<String, usize>,
    watch: Option<&'n str>,
    touched: bool,
    read: Option<FxHashSet<String>>,
    forwarders: Option<(&'a Allocator, FxHashMap<String, Forwarder<'a>>)>,
}

impl<'a> Visit<'a> for Scan<'_, 'a> {
    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        *self.names.entry(it.name.to_string()).or_default() += 1;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if let Some(read) = self.read.as_mut() {
            read.insert(it.name.to_string());
        }
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if matches!(it, SimpleAssignmentTarget::AssignmentTargetIdentifier(id) if Some(id.name.as_str()) == self.watch)
        {
            self.touched = true;
        }
        walk::walk_simple_assignment_target(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Delete
            && matches!(it.argument.without_parentheses(), Expression::Identifier(id) if Some(id.name.as_str()) == self.watch)
        {
            self.touched = true;
        }
        walk::walk_unary_expression(self, it);
    }

    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if let Some((alloc, found)) = self.forwarders.as_mut() {
            if it.kind == VariableDeclarationKind::Const {
                for declarator in &it.declarations {
                    if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                        (&declarator.id, &declarator.init)
                    {
                        if let Some(forward) = forwarder(init, alloc) {
                            found.insert(id.name.to_string(), forward);
                        }
                    }
                }
            }
        }
        walk::walk_variable_declaration(self, it);
    }
}

fn binding_counts(program: &Program<'_>) -> FxHashMap<String, usize> {
    let mut scan = Scan::default();
    scan.visit_program(program);
    scan.names
}

fn only_read(name: &str, body: &Expression<'_>) -> bool {
    let mut scan = Scan {
        watch: Some(name),
        ..Scan::default()
    };
    scan.visit_expression(body);
    !scan.touched && !scan.names.contains_key(name)
}

fn arrow_expression<'k, 'a>(arrow: &'k ArrowFunctionExpression<'a>) -> Option<&'k Expression<'a>> {
    if arrow.r#async {
        return None;
    }
    match &arrow.body {
        ArrowFunctionBody::FunctionBody(body) => match body.statements.as_slice() {
            [Statement::ReturnStatement(ret)] if body.directives.is_empty() => {
                ret.argument.as_ref()
            }
            _ => None,
        },
        other => other.as_expression(),
    }
}

fn single_param<'k>(arrow: &'k ArrowFunctionExpression<'_>) -> Option<&'k str> {
    let [item] = arrow.params.items.as_slice() else {
        return None;
    };
    match &item.pattern {
        BindingPattern::BindingIdentifier(id)
            if item.initializer.is_none() && arrow.params.rest.is_none() =>
        {
            Some(id.name.as_str())
        }
        _ => None,
    }
}

fn inlined<'a>(call: &mut CallExpression<'a>, alloc: &'a Allocator) -> Option<Expression<'a>> {
    let Expression::ArrowFunctionExpression(arrow) = call.callee.without_parentheses() else {
        return None;
    };
    let name = single_param(arrow)?.to_string();
    let [argument] = call.arguments.as_slice() else {
        return None;
    };
    let path = guarded_path(argument.as_expression()?)?.clone_in(alloc);
    if !only_read(&name, arrow_expression(arrow)?) {
        return None;
    }
    let Expression::ArrowFunctionExpression(arrow) = call.callee.without_parentheses_mut() else {
        return None;
    };
    let mut body = match &mut arrow.body {
        ArrowFunctionBody::FunctionBody(body) => match body.statements.as_mut_slice() {
            [Statement::ReturnStatement(ret)] => ret.argument.as_mut()?.take_in(&alloc),
            _ => return None,
        },
        other => other.as_expression_mut()?.take_in(&alloc),
    };
    Rewrite {
        alloc,
        builder: AstBuilder::new(alloc),
        mode: Mode::Substitute(&name, &path),
        changed: false,
    }
    .visit_expression(&mut body);
    Some(body)
}

struct Forwarder<'a> {
    target: Expression<'a>,
    arity: usize,
}

fn forwarder<'a>(init: &Expression<'a>, alloc: &'a Allocator) -> Option<Forwarder<'a>> {
    let Expression::ArrowFunctionExpression(arrow) = init.without_parentheses() else {
        return None;
    };
    let Expression::CallExpression(call) = arrow_expression(arrow)?.without_parentheses() else {
        return None;
    };
    path_of(&call.callee)?;
    if arrow.params.rest.is_some() || call.arguments.len() != arrow.params.items.len() {
        return None;
    }
    let forwards = arrow.params.items.iter().zip(&call.arguments).all(|(param, argument)| {
        matches!((&param.pattern, argument), (BindingPattern::BindingIdentifier(p), Argument::Identifier(a)) if param.initializer.is_none() && p.name == a.name)
    });
    forwards.then(|| Forwarder {
        target: call.callee.clone_in(alloc),
        arity: arrow.params.items.len(),
    })
}

fn void_zero<'a>(builder: &AstBuilder<'a>) -> Argument<'a> {
    let zero = Expression::new_numeric_literal(SPAN, 0.0, None, NumberBase::Decimal, builder);
    Argument::from(Expression::new_unary_expression(
        SPAN,
        UnaryOperator::Void,
        zero,
        builder,
    ))
}

fn forwarded<'a>(
    it: &mut CallExpression<'a>,
    found: &FxHashMap<String, Forwarder<'a>>,
    alloc: &'a Allocator,
    builder: &AstBuilder<'a>,
) {
    let Expression::Identifier(callee) = &it.callee else {
        return;
    };
    let Some(found) = found.get(callee.name.as_str()) else {
        return;
    };
    let spread = it
        .arguments
        .iter()
        .any(|a| matches!(a, Argument::SpreadElement(_)));
    if spread || it.arguments.len() > found.arity {
        return;
    }
    while it.arguments.len() < found.arity {
        it.arguments.push(void_zero(builder));
    }
    it.callee = found.target.clone_in(alloc);
}

fn constructed<'a>(
    call: &mut CallExpression<'a>,
    alloc: &'a Allocator,
    builder: &AstBuilder<'a>,
) -> Option<Expression<'a>> {
    let path = path_of(&call.callee)?;
    let (regexp, construct) = (path == REGEXP, path == CONSTRUCT);
    if regexp {
        let literal = call
            .arguments
            .iter()
            .all(|a| matches!(a, Argument::StringLiteral(_)));
        if !literal || call.arguments.is_empty() || call.arguments.len() > 2 {
            return None;
        }
        let callee = call.callee.take_in(builder);
        let arguments = call.arguments.take_in(builder);
        return Some(Expression::new_new_expression(
            call.span, callee, None, arguments, builder,
        ));
    }
    if !construct {
        return None;
    }
    let [target, Argument::ArrayExpression(array)] = call.arguments.as_mut_slice() else {
        return None;
    };
    let plain = array.elements.iter().all(|e| {
        !matches!(
            e,
            ArrayExpressionElement::SpreadElement(_) | ArrayExpressionElement::Elision(_)
        )
    });
    if !plain || matches!(target, Argument::SpreadElement(_)) {
        return None;
    }
    let target = target.as_expression_mut()?.take_in(builder);
    let mut arguments = AVec::new_in(&alloc);
    for element in array.elements.iter_mut() {
        arguments.push(Argument::from(
            element.as_expression_mut()?.take_in(builder),
        ));
    }
    Some(Expression::new_new_expression(
        call.span, target, None, arguments, builder,
    ))
}

enum Mode<'s, 'a> {
    Substitute(&'s str, &'s Expression<'a>),
    Select,
    Unbox,
    Inline,
    Forward(&'s FxHashMap<String, Forwarder<'a>>),
    Construct,
    DropUnread(&'s FxHashSet<String>),
    Pin(&'s FxHashMap<Span, Const>),
}

struct Rewrite<'s, 'a> {
    alloc: &'a Allocator,
    builder: AstBuilder<'a>,
    mode: Mode<'s, 'a>,
    changed: bool,
}

fn falsy(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::BooleanLiteral(literal) => !literal.value,
        Expression::NumericLiteral(literal) => literal.value == 0.0 || literal.value.is_nan(),
        Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
            falsy(&logical.left)
        }
        _ => false,
    }
}

fn boxed<'k, 'a>(object: &'k mut Expression<'a>) -> Option<&'k mut ArrayExpression<'a>> {
    match object.without_parentheses_mut() {
        Expression::ArrayExpression(array) => Some(array),
        Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::Or => {
            if falsy(&logical.left) {
                return boxed(&mut logical.right);
            }
            match logical.left.without_parentheses_mut() {
                Expression::ArrayExpression(array) => Some(array),
                _ => None,
            }
        }
        _ => None,
    }
}

fn number(expr: &Expression<'_>) -> Option<f64> {
    match expr.without_parentheses() {
        Expression::NumericLiteral(literal) => Some(literal.value),
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::UnaryNegation => {
            number(&unary.argument).map(|value| -value)
        }
        _ => None,
    }
}

fn truth(expr: &Expression<'_>) -> Option<bool> {
    match expr.without_parentheses() {
        Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::BitwiseXOR => {
            let (left, right) = (number(&binary.left)?, number(&binary.right)?);
            Some(to_int32(left) != to_int32(right))
        }
        Expression::BooleanLiteral(literal) => Some(literal.value),
        Expression::NumericLiteral(literal) => {
            Some(literal.value != 0.0 && !literal.value.is_nan())
        }
        _ => None,
    }
}

fn selected<'a>(it: &mut Expression<'a>, builder: &AstBuilder<'a>) -> Option<Expression<'a>> {
    match it.without_parentheses_mut() {
        Expression::ConditionalExpression(conditional) => {
            let taken = match truth(&conditional.test)? {
                true => &mut conditional.consequent,
                false => &mut conditional.alternate,
            };
            Some(taken.take_in(builder))
        }
        Expression::LogicalExpression(logical) => {
            let left = truth(&logical.left)?;
            let keeps_left = match logical.operator {
                LogicalOperator::Or => left,
                LogicalOperator::And => !left,
                LogicalOperator::Coalesce => true,
            };
            let kept = match keeps_left {
                true => &mut logical.left,
                false => &mut logical.right,
            };
            Some(kept.take_in(builder))
        }
        _ => None,
    }
}

fn unboxed<'a>(it: &mut Expression<'a>, builder: &AstBuilder<'a>) -> Option<Expression<'a>> {
    let Expression::ComputedMemberExpression(member) = it else {
        return None;
    };
    let zero = matches!(&member.expression, Expression::NumericLiteral(n) if n.value == 0.0);
    if member.optional || !zero {
        return None;
    }
    let array = boxed(&mut member.object)?;
    let [element] = array.elements.as_mut_slice() else {
        return None;
    };
    Some(element.as_expression_mut()?.take_in(builder))
}

fn pinned<'a>(
    it: &Expression<'a>,
    known: &FxHashMap<Span, Const>,
    builder: &AstBuilder<'a>,
) -> Option<Expression<'a>> {
    let Expression::Identifier(id) = it else {
        return None;
    };
    const_to_expression(known.get(&id.span)?, id.span, builder)
}

impl<'a> VisitMut<'a> for Rewrite<'_, 'a> {
    fn visit_function_body(&mut self, it: &mut FunctionBody<'a>) {
        walk_mut::walk_function_body(self, it);
        let Mode::DropUnread(read) = self.mode else {
            return;
        };
        let before = it.statements.len();
        it.statements.retain(|statement| {
            !matches!(statement, Statement::VariableDeclaration(declaration)
                if declaration.kind == VariableDeclarationKind::Const
                    && declaration.declarations.iter().all(|it| never_runs(it, read)))
        });
        self.changed |= it.statements.len() != before;
    }

    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if let Mode::Substitute(name, with) = self.mode {
            if matches!(it, Expression::Identifier(id) if id.name == name) {
                *it = with.clone_in(self.alloc);
                return;
            }
        }
        if let Mode::Pin(known) = self.mode {
            if let Some(literal) = pinned(it, known, &self.builder) {
                *it = literal;
                return;
            }
        }
        walk_mut::walk_expression(self, it);
        if matches!(self.mode, Mode::Select) {
            if let Some(kept) = selected(it, &self.builder) {
                *it = kept;
                self.changed = true;
            }
            return;
        }
        if matches!(self.mode, Mode::Unbox) {
            if let Some(element) = unboxed(it, &self.builder) {
                *it = element;
                self.changed = true;
            }
            return;
        }
        let Expression::CallExpression(call) = it else {
            return;
        };
        let replaced = match &self.mode {
            Mode::Substitute(..)
            | Mode::Select
            | Mode::Unbox
            | Mode::DropUnread(_)
            | Mode::Pin(_) => None,
            Mode::Inline => inlined(call, self.alloc),
            Mode::Forward(found) => {
                forwarded(call, found, self.alloc, &self.builder);
                None
            }
            Mode::Construct => constructed(call, self.alloc, &self.builder),
        };
        if let Some(replaced) = replaced {
            *it = replaced;
            self.changed = true;
        }
    }
}

fn rewrite<'s, 'a>(program: &mut Program<'a>, alloc: &'a Allocator, mode: Mode<'s, 'a>) -> bool {
    let mut rewrite = Rewrite {
        alloc,
        builder: AstBuilder::new(alloc),
        mode,
        changed: false,
    };
    rewrite.visit_program(program);
    rewrite.changed
}

fn never_runs(declarator: &VariableDeclarator<'_>, read: &FxHashSet<String>) -> bool {
    let BindingPattern::BindingIdentifier(id) = &declarator.id else {
        return false;
    };
    let function = matches!(
        declarator.init.as_ref().map(last_value),
        Some(Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_))
    );
    function && !read.contains(id.name.as_str())
}

fn last_value<'k, 'a>(expr: &'k Expression<'a>) -> &'k Expression<'a> {
    let expr = expr.without_parentheses();
    let Expression::SequenceExpression(sequence) = expr else {
        return expr;
    };
    match sequence.expressions.as_slice() {
        [Expression::NumericLiteral(_), value] => value.without_parentheses(),
        _ => expr,
    }
}

fn names_read(program: &Program<'_>) -> FxHashSet<String> {
    let mut scan = Scan {
        read: Some(FxHashSet::default()),
        ..Scan::default()
    };
    scan.visit_program(program);
    scan.read.unwrap_or_default()
}

fn drop_unread_functions<'a>(program: &mut Program<'a>, alloc: &'a Allocator) {
    for _ in 0..ROUNDS {
        let read = names_read(program);
        if !rewrite(program, alloc, Mode::DropUnread(&read)) {
            return;
        }
    }
}

pub(super) fn pin<'a>(
    program: &mut Program<'a>,
    alloc: &'a Allocator,
    known: &FxHashMap<Span, Const>,
) {
    rewrite(program, alloc, Mode::Pin(known));
}

pub(crate) fn simplify<'a>(program: &mut Program<'a>, alloc: &'a Allocator) {
    if binding_counts(program).contains_key(GLOBAL) {
        return;
    }
    rewrite(program, alloc, Mode::Select);
    rewrite(program, alloc, Mode::Unbox);
    for _ in 0..ROUNDS {
        if !rewrite(program, alloc, Mode::Inline) {
            break;
        }
    }
    let counts = binding_counts(program);
    let mut scan = Scan {
        forwarders: Some((alloc, FxHashMap::default())),
        ..Scan::default()
    };
    scan.visit_program(program);
    let found: FxHashMap<String, Forwarder<'a>> = scan
        .forwarders
        .map(|(_, found)| found)
        .unwrap_or_default()
        .into_iter()
        .filter(|(name, _)| counts.get(name) == Some(&1))
        .collect();
    rewrite(program, alloc, Mode::Forward(&found));
    rewrite(program, alloc, Mode::Construct);
    drop_unread_functions(program, alloc);
}
