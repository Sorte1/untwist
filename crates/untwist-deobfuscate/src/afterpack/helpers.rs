use oxc_allocator::{Allocator, CloneIn, TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk, walk_mut, Visit, VisitMut};
use oxc_span::SPAN;
use oxc_syntax::operator::{LogicalOperator, UnaryOperator};
use rustc_hash::FxHashMap;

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
struct Bindings {
    names: FxHashMap<String, usize>,
}

impl<'a> Visit<'a> for Bindings {
    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        *self.names.entry(it.name.to_string()).or_default() += 1;
    }
}

fn binding_counts(visit: impl FnOnce(&mut Bindings)) -> FxHashMap<String, usize> {
    let mut bindings = Bindings::default();
    visit(&mut bindings);
    bindings.names
}

#[derive(Default)]
struct Uses {
    written: bool,
    deleted: bool,
}

struct Watch<'n> {
    name: &'n str,
    uses: Uses,
}

impl<'a> Visit<'a> for Watch<'_> {
    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if matches!(it, SimpleAssignmentTarget::AssignmentTargetIdentifier(id) if id.name == self.name)
        {
            self.uses.written = true;
        }
        walk::walk_simple_assignment_target(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Delete
            && matches!(it.argument.without_parentheses(), Expression::Identifier(id) if id.name == self.name)
        {
            self.uses.deleted = true;
        }
        walk::walk_unary_expression(self, it);
    }
}

fn only_read(name: &str, body: &Expression<'_>) -> bool {
    let mut watch = Watch {
        name,
        uses: Uses::default(),
    };
    watch.visit_expression(body);
    let counts = binding_counts(|b| b.visit_expression(body));
    !watch.uses.written && !watch.uses.deleted && !counts.contains_key(name)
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

struct Substitute<'s, 'a> {
    name: &'s str,
    with: &'s Expression<'a>,
    alloc: &'a Allocator,
}

impl<'a> VisitMut<'a> for Substitute<'_, 'a> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if matches!(it, Expression::Identifier(id) if id.name == self.name) {
            *it = self.with.clone_in(self.alloc);
            return;
        }
        walk_mut::walk_expression(self, it);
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
    let mut substitute = Substitute {
        name: &name,
        with: &path,
        alloc,
    };
    substitute.visit_expression(&mut body);
    Some(body)
}

struct Inline<'a> {
    alloc: &'a Allocator,
    changed: bool,
}

impl<'a> VisitMut<'a> for Inline<'a> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        walk_mut::walk_expression(self, it);
        let Expression::CallExpression(call) = it else {
            return;
        };
        if let Some(body) = inlined(call, self.alloc) {
            *it = body;
            self.changed = true;
        }
    }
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

struct Forwarders<'a> {
    alloc: &'a Allocator,
    found: FxHashMap<String, Forwarder<'a>>,
}

impl<'a> Visit<'a> for Forwarders<'a> {
    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if it.kind == VariableDeclarationKind::Const {
            for declarator in &it.declarations {
                if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                {
                    if let Some(found) = forwarder(init, self.alloc) {
                        self.found.insert(id.name.to_string(), found);
                    }
                }
            }
        }
        walk::walk_variable_declaration(self, it);
    }
}

struct Forward<'s, 'a> {
    alloc: &'a Allocator,
    builder: AstBuilder<'a>,
    found: &'s FxHashMap<String, Forwarder<'a>>,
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

impl<'a> VisitMut<'a> for Forward<'_, 'a> {
    fn visit_call_expression(&mut self, it: &mut CallExpression<'a>) {
        walk_mut::walk_call_expression(self, it);
        let Expression::Identifier(callee) = &it.callee else {
            return;
        };
        let Some(found) = self.found.get(callee.name.as_str()) else {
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
            it.arguments.push(void_zero(&self.builder));
        }
        it.callee = found.target.clone_in(self.alloc);
    }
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

struct Construct<'a> {
    alloc: &'a Allocator,
    builder: AstBuilder<'a>,
}

impl<'a> VisitMut<'a> for Construct<'a> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        walk_mut::walk_expression(self, it);
        let Expression::CallExpression(call) = it else {
            return;
        };
        if let Some(replaced) = constructed(call, self.alloc, &self.builder) {
            *it = replaced;
        }
    }
}

pub(super) fn simplify<'a>(program: &mut Program<'a>, alloc: &'a Allocator) {
    let counts = binding_counts(|b| b.visit_program(program));
    if counts.contains_key(GLOBAL) {
        return;
    }
    for _ in 0..ROUNDS {
        let mut inline = Inline {
            alloc,
            changed: false,
        };
        inline.visit_program(program);
        if !inline.changed {
            break;
        }
    }
    let counts = binding_counts(|b| b.visit_program(program));
    let mut forwarders = Forwarders {
        alloc,
        found: FxHashMap::default(),
    };
    forwarders.visit_program(program);
    let found: FxHashMap<String, Forwarder<'a>> = forwarders
        .found
        .into_iter()
        .filter(|(name, _)| counts.get(name) == Some(&1))
        .collect();
    Forward {
        alloc,
        builder: AstBuilder::new(alloc),
        found: &found,
    }
    .visit_program(program);
    Construct {
        alloc,
        builder: AstBuilder::new(alloc),
    }
    .visit_program(program);
}
