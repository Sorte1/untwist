use oxc_allocator::{Box as ABox, TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_span::SPAN;
use oxc_str::Ident;
use oxc_syntax::scope::ScopeFlags;
use untwist_core::pass::Cx;

use super::super::class_members::property_key;
use super::super::values::into_inner;
use super::class_inlined::Forwarded;
use super::class_props;
use super::class_super::SuperPlan;
use super::classes::Plan;

fn method<'a>(
    key: PropertyKey<'a>,
    computed: bool,
    mut function: ABox<'a, Function<'a>>,
    kind: MethodDefinitionKind,
    is_static: bool,
    cx: &Cx<'a, '_>,
) -> ClassElement<'a> {
    function.id = None;
    function.r#type = FunctionType::FunctionExpression;
    ClassElement::new_method_definition(
        SPAN,
        MethodDefinitionType::MethodDefinition,
        AVec::new_in(cx),
        key,
        function,
        kind,
        computed,
        is_static,
        false,
        false,
        None,
        cx,
    )
}

fn function_of(expression: Expression<'_>) -> Option<ABox<'_, Function<'_>>> {
    match into_inner(expression) {
        Expression::FunctionExpression(function) => Some(function),
        _ => None,
    }
}

fn assigned<'a>(
    assign: AssignmentExpression<'a>,
    cx: &Cx<'a, '_>,
) -> Option<(PropertyKey<'a>, bool, bool, ABox<'a, Function<'a>>)> {
    let function = function_of(assign.right)?;
    match assign.left {
        AssignmentTarget::StaticMemberExpression(member) => {
            let member = member.unbox();
            let is_static = !matches!(member.object.without_parentheses(),
                Expression::StaticMemberExpression(object) if object.property.name.as_str() == "prototype");
            let key = PropertyKey::new_static_identifier(SPAN, member.property.name, cx);
            Some((key, false, is_static, function))
        }
        AssignmentTarget::ComputedMemberExpression(member) => {
            let member = member.unbox();
            let is_static = !matches!(member.object.without_parentheses(),
                Expression::StaticMemberExpression(object) if object.property.name.as_str() == "prototype");
            let (key, computed) = property_key(member.expression, cx);
            Some((key, computed, is_static, function))
        }
        _ => None,
    }
}

fn accessors<'a>(call: CallExpression<'a>, body: &mut AVec<'a, ClassElement<'a>>, cx: &Cx<'a, '_>) {
    let mut arguments = call.arguments.into_iter();
    let is_static = !matches!(arguments.next(),
        Some(Argument::StaticMemberExpression(object)) if object.property.name.as_str() == "prototype");
    let Some(Argument::ObjectExpression(map)) = arguments.next() else {
        return;
    };
    for property in map.unbox().properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            continue;
        };
        let property = property.unbox();
        let Expression::ObjectExpression(descriptor) = into_inner(property.value) else {
            continue;
        };
        for part in descriptor.unbox().properties {
            let ObjectPropertyKind::ObjectProperty(part) = part else {
                continue;
            };
            let part = part.unbox();
            let name = part.key.static_name();
            let kind = match name.as_ref().and_then(|name| name.as_str()) {
                Some("get") => MethodDefinitionKind::Get,
                Some("set") => MethodDefinitionKind::Set,
                _ => continue,
            };
            let Some(function) = function_of(part.value) else {
                continue;
            };
            let key = class_props::key_of(&property.key, cx);
            body.push(method(key, false, function, kind, is_static, cx));
        }
    }
}

fn member<'a>(
    statement: Statement<'a>,
    body: &mut AVec<'a, ClassElement<'a>>,
    heritage: &mut Option<Expression<'a>>,
    cx: &Cx<'a, '_>,
) {
    let Statement::ExpressionStatement(statement) = statement else {
        return;
    };
    match into_inner(statement.unbox().expression) {
        Expression::AssignmentExpression(assign) => {
            if let Some((key, computed, is_static, function)) = assigned(assign.unbox(), cx) {
                let kind = MethodDefinitionKind::Method;
                body.push(method(key, computed, function, kind, is_static, cx));
            }
        }
        Expression::CallExpression(call)
            if call.arguments.len() == 2 && heritage.is_none() && is_inherits(&call) =>
        {
            let mut arguments = call.unbox().arguments.into_iter();
            *heritage = arguments
                .nth(1)
                .and_then(|argument| Expression::try_from(argument).ok());
        }
        Expression::CallExpression(call) => accessors(call.unbox(), body, cx),
        _ => {}
    }
}

fn is_inherits(call: &CallExpression<'_>) -> bool {
    !matches!(call.arguments.get(1), Some(Argument::ObjectExpression(_)))
}

fn super_call<'a>(
    arguments: AVec<'a, Argument<'a>>,
    forwards: bool,
    cx: &Cx<'a, '_>,
) -> Statement<'a> {
    let arguments = if forwards {
        let spread = arguments
            .into_iter()
            .filter_map(|argument| Expression::try_from(argument).ok())
            .map(|expression| Argument::new_spread_element(SPAN, expression, cx));
        AVec::from_iter_in(spread, cx)
    } else {
        arguments
    };
    let callee = Expression::new_super(SPAN, cx);
    let call = Expression::new_call_expression(SPAN, callee, None, arguments, false, cx);
    Statement::new_expression_statement(SPAN, call, cx)
}

fn call_arguments<'a>(statement: &mut Statement<'a>, cx: &Cx<'a, '_>) -> AVec<'a, Argument<'a>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return AVec::new_in(cx);
    };
    let expression = match statement.expression.without_parentheses_mut() {
        Expression::AssignmentExpression(assign) => &mut assign.right,
        other => other,
    };
    let Expression::CallExpression(call) = expression.without_parentheses_mut() else {
        return AVec::new_in(cx);
    };
    let mut arguments = call.arguments.take_in(cx);
    if !arguments.is_empty() {
        arguments.remove(0);
    }
    arguments
}

fn forwarded_arguments<'a>(
    params: &FormalParameters<'a>,
    forwarded: Forwarded,
    cx: &Cx<'a, '_>,
) -> AVec<'a, Argument<'a>> {
    let named = |index: u8| {
        params
            .items
            .get(usize::from(index))
            .and_then(|param| param.pattern.get_binding_identifier())
            .map(|id| Expression::new_identifier(SPAN, id.name, cx))
    };
    let arguments = forwarded.args[..usize::from(forwarded.len)]
        .iter()
        .map(|index| {
            named(*index).unwrap_or_else(|| {
                let zero =
                    Expression::new_numeric_literal(SPAN, 0.0, None, NumberBase::Decimal, cx);
                Expression::new_unary_expression(SPAN, UnaryOperator::Void, zero, cx)
            })
        });
    AVec::from_iter_in(arguments.map(Argument::from), cx)
}

fn constructor<'a>(
    mut ctor: ABox<'a, Function<'a>>,
    plan: SuperPlan,
    cx: &Cx<'a, '_>,
) -> Option<ClassElement<'a>> {
    let no_params = ctor.params.items.is_empty() && ctor.params.rest.is_none();
    let mut inlined = match plan {
        SuperPlan::Inlined(forwarded) => Some(forwarded_arguments(&ctor.params, forwarded, cx)),
        _ => None,
    };
    let body = ctor.body.as_mut()?;
    let statements = &mut body.statements;
    let dropped = match plan {
        SuperPlan::Default => true,
        SuperPlan::Base => no_params && statements.is_empty(),
        SuperPlan::Call { at, forwards, .. } => {
            let arguments = call_arguments(&mut statements[at], cx);
            statements[at] = super_call(arguments, forwards, cx);
            no_params && forwards && statements.len() == 1
        }
        SuperPlan::Inlined(forwarded) => {
            statements.drain(..forwarded.count);
            statements.insert(0, super_call(inlined.take()?, false, cx));
            false
        }
        SuperPlan::ErrorCopy { at } => {
            let arguments = call_arguments(&mut statements[at], cx);
            statements[at] = super_call(arguments, false, cx);
            statements.drain(at + 1..at + 3);
            false
        }
    };
    if dropped {
        return None;
    }
    let key = PropertyKey::new_static_identifier(SPAN, Ident::from("constructor"), cx);
    Some(method(
        key,
        false,
        ctor,
        MethodDefinitionKind::Constructor,
        false,
        cx,
    ))
}

fn class_of<'a>(
    ctor: ABox<'a, Function<'a>>,
    members: Vec<Statement<'a>>,
    plan: &Plan,
    cx: &mut Cx<'a, '_>,
) -> Expression<'a> {
    let mut body = AVec::with_capacity_in(members.len() + 1, &*cx);
    let mut heritage = None;
    let mut elements = AVec::with_capacity_in(members.len(), &*cx);
    for statement in members {
        member(statement, &mut elements, &mut heritage, cx);
    }
    body.extend(constructor(ctor, plan.super_plan, cx));
    body.extend(elements);
    if plan.parent.is_some() {
        class_props::supers(&mut body, plan, &*cx);
    }
    let heritage = heritage.map(|parent| ClassHeritage::new(parent, None, &*cx));
    let scope = cx
        .tcx
        .create_child_scope(cx.current_scope_id(), ScopeFlags::StrictMode);
    let body = ClassBody::boxed(SPAN, body, &*cx);
    Expression::new_class_expression_with_scope_id(
        SPAN,
        ClassType::ClassExpression,
        AVec::new_in(&*cx),
        None,
        None,
        heritage,
        AVec::new_in(&*cx),
        body,
        false,
        false,
        scope,
        &*cx,
    )
}

fn declared_class<'a>(
    statement: Statement<'a>,
    members: Vec<Statement<'a>>,
    plan: &Plan,
    cx: &mut Cx<'a, '_>,
) -> Statement<'a> {
    let Statement::FunctionDeclaration(mut function) = statement else {
        return statement;
    };
    let Some(id) = function.id.take() else {
        return Statement::FunctionDeclaration(function);
    };
    let span = function.span;
    let class = class_of(function, members, plan, cx);
    let pattern = BindingPattern::BindingIdentifier(ABox::new_in(id, &*cx));
    let declarator = VariableDeclarator::new(span, pattern, None, Some(class), false, &*cx);
    let declarations = AVec::from_iter_in([declarator], &*cx);
    Statement::new_variable_declaration(
        span,
        VariableDeclarationKind::Var,
        declarations,
        false,
        &*cx,
    )
}

fn var_class<'a>(
    statement: &mut Statement<'a>,
    index: usize,
    members: Vec<Statement<'a>>,
    plan: &Plan,
    cx: &mut Cx<'a, '_>,
) -> bool {
    let Statement::VariableDeclaration(declaration) = statement else {
        return false;
    };
    let Some(declarator) = declaration.declarations.get_mut(index) else {
        return false;
    };
    let Some(Expression::FunctionExpression(function)) = declarator.init.take().map(into_inner)
    else {
        return false;
    };
    declarator.init = Some(class_of(function, members, plan, cx));
    true
}

pub fn apply<'a>(program: &mut Program<'a>, plans: &[Plan], cx: &mut Cx<'a, '_>) -> usize {
    if plans.is_empty() {
        return 0;
    }
    let old = program.body.take_in(&*cx);
    let mut slots: Vec<Option<Statement<'a>>> = old.into_iter().map(Some).collect();
    let mut changes = 0;
    for plan in plans {
        let members: Vec<Statement<'a>> = (plan.def.at + 1..plan.end)
            .filter_map(|at| slots.get_mut(at).and_then(Option::take))
            .collect();
        changes += 1 + members.len();
        match plan.def.declarator {
            None => {
                if let Some(statement) = slots[plan.def.at].take() {
                    slots[plan.def.at] = Some(declared_class(statement, members, plan, cx));
                }
            }
            Some(index) => {
                if let Some(statement) = slots[plan.def.at].as_mut() {
                    var_class(statement, index, members, plan, cx);
                }
            }
        }
    }
    program.body.extend(slots.into_iter().flatten());
    changes
}
