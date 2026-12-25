use oxc_ast::ast::*;
use oxc_syntax::operator::{BinaryOperator, UpdateOperator};

use super::state::{is_counters, this_assignment_value, STATE_HEAD, STATE_SLOTS, STATE_TAIL};
use super::{has_no_params, is_named, is_number, param_name, returned};
use crate::ast_util::prop::member_parts;

const EVAL: &str = "eval";
const REGEXP: &str = "RegExp";
const TEST: &str = "test";
const TO_STRING: &str = "toString";
const NOT_TEXT: &str = "\u{FFFD}";

pub(crate) struct Stored<'k, 'a> {
    pub(crate) word: &'k Function<'a>,
    pub(crate) slot: &'k str,
    pub(crate) param: &'k str,
}

struct Slots<'k> {
    seed: &'k str,
    counters: &'k str,
    word: &'k str,
    head: &'k str,
    tail: &'k str,
}

pub(crate) fn state_checker<'k, 'a>(
    constructor: &'k Function<'a>,
    check: &Function<'_>,
    decoder: &str,
) -> Option<Stored<'k, 'a>> {
    let param = param_name(constructor, 0)?;
    let (slots, word) = state_slots(constructor, &[param, decoder, EVAL])?;
    is_regex_check(check, &slots).then_some(Stored {
        word,
        slot: slots.seed,
        param,
    })
}

fn state_slots<'k, 'a>(
    constructor: &'k Function<'a>,
    refused: &[&str],
) -> Option<(Slots<'k>, &'k Function<'a>)> {
    let statements = &constructor.body.as_ref()?.statements;
    let state = statements.get(statements.len().checked_sub(STATE_SLOTS)?..)?;
    let set: Vec<_> = state.iter().filter_map(state_assignment).collect();
    let [(seed, param), (counters, counts), (word, spelled), (head, start), (tail, end)] =
        set.as_slice()
    else {
        return None;
    };
    let spelled = word_function(spelled, refused)?;
    let shaped = is_named(param, refused.first()?)
        && is_counters(counts)
        && may_spell(start, STATE_HEAD, refused)
        && may_spell(end, STATE_TAIL, refused);
    let slots = Slots {
        seed,
        counters,
        word,
        head,
        tail,
    };
    shaped.then_some((slots, spelled))
}

fn state_assignment<'k, 'a>(statement: &'k Statement<'a>) -> Option<(&'k str, &'k Expression<'a>)> {
    let Statement::ExpressionStatement(only) = statement else {
        return None;
    };
    let value = this_assignment_value(&only.expression)?;
    let Expression::AssignmentExpression(assign) = &only.expression else {
        return None;
    };
    let slot = assign
        .left
        .as_member_expression()?
        .static_property_name()?
        .as_str()?;
    Some((slot, value))
}

fn word_function<'k, 'a>(expr: &'k Expression<'a>, refused: &[&str]) -> Option<&'k Function<'a>> {
    let Expression::FunctionExpression(function) = expr else {
        return None;
    };
    let body = function.body.as_ref()?;
    let (last, aliases) = body.statements.split_last()?;
    let shaped = has_no_params(function)
        && !function.r#async
        && !function.generator
        && body.directives.is_empty()
        && aliases.iter().all(|alias| is_alias(alias, refused))
        && returned(last).is_some_and(|value| is_text(value, refused));
    shaped.then_some(function)
}

fn is_alias(statement: &Statement<'_>, refused: &[&str]) -> bool {
    let Statement::VariableDeclaration(declaration) = statement else {
        return false;
    };
    declaration.declarations.iter().all(|declarator| {
        matches!(declarator.id, BindingPattern::BindingIdentifier(_))
            && matches!(&declarator.init, Some(Expression::Identifier(id))
                if !refused.contains(&id.name.as_str()))
    })
}

fn may_spell(expr: &Expression<'_>, known: &str, refused: &[&str]) -> bool {
    is_text(expr, refused) && constant_text(expr).is_none_or(|text| text == known)
}

fn constant_text(expr: &Expression<'_>) -> Option<String> {
    let mut text = String::new();
    let mut open = vec![expr];
    while let Some(expr) = open.pop() {
        match expr.without_parentheses() {
            Expression::StringLiteral(part) => {
                text.push_str(part.value.as_str().unwrap_or(NOT_TEXT))
            }
            Expression::BinaryExpression(sum) => open.extend([&sum.right, &sum.left]),
            _ => return None,
        }
    }
    Some(text)
}

fn is_text(expr: &Expression<'_>, refused: &[&str]) -> bool {
    let mut open = vec![expr];
    while let Some(expr) = open.pop() {
        match expr.without_parentheses() {
            Expression::StringLiteral(_) => {}
            Expression::BinaryExpression(sum) if sum.operator == BinaryOperator::Addition => {
                open.extend([&sum.left, &sum.right]);
            }
            Expression::CallExpression(call) if calls_a_plain_name(call, refused) => {
                let texts = call.arguments.iter().filter_map(Argument::as_expression);
                open.extend(texts.filter(|text| !matches!(text, Expression::NumericLiteral(_))));
            }
            _ => return false,
        }
    }
    true
}

fn calls_a_plain_name(call: &CallExpression<'_>, refused: &[&str]) -> bool {
    !call.optional
        && call.arguments.iter().all(|argument| !argument.is_spread())
        && matches!(&call.callee, Expression::Identifier(id)
            if !refused.contains(&id.name.as_str()))
}

struct Constants<'k, 'a>(Vec<(&'k str, &'k Expression<'a>)>);

impl<'k, 'a> Constants<'k, 'a> {
    fn of(statements: &'k [Statement<'a>]) -> Option<Self> {
        let declared = statements.iter().map(|statement| match statement {
            Statement::VariableDeclaration(declaration) => Some(&declaration.declarations),
            _ => None,
        });
        let mut constants = Vec::new();
        for declarator in declared.collect::<Option<Vec<_>>>()?.into_iter().flatten() {
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return None;
            };
            constants.push((id.name.as_str(), declarator.init.as_ref()?));
        }
        Some(Self(constants))
    }

    fn value(&self, expr: &'k Expression<'a>) -> &'k Expression<'a> {
        let named = self.0.iter().find(|(name, _)| is_named(expr, name));
        named.map_or(expr, |(_, value)| value)
    }
}

fn is_regex_check(check: &Function<'_>, slots: &Slots<'_>) -> bool {
    let Some((last, declared)) = check
        .body
        .as_ref()
        .and_then(|body| body.statements.split_last())
    else {
        return false;
    };
    let (Some(constants), Some(Expression::CallExpression(run))) =
        (Constants::of(declared), returned(last))
    else {
        return false;
    };
    let [Argument::Identifier(_)] = run.arguments.as_slice() else {
        return false;
    };
    let on_this = member_parts(&run.callee)
        .is_some_and(|(holder, _)| matches!(holder, Expression::ThisExpression(_)));
    let counted = run.arguments[0]
        .as_expression()
        .map(|counted| constants.value(counted));
    on_this && counted.is_some_and(|counted| is_counted_test(counted, &constants, slots))
}

fn is_counted_test<'k, 'a>(
    expr: &'k Expression<'a>,
    constants: &Constants<'k, 'a>,
    slots: &Slots<'_>,
) -> bool {
    let Expression::ConditionalExpression(choice) = expr else {
        return false;
    };
    let Expression::CallExpression(test) = &choice.test else {
        return false;
    };
    let ([Argument::CallExpression(text)], Some((regex, TEST))) = (
        test.arguments.as_slice(),
        member_parts(&test.callee)
            .as_ref()
            .map(|(regex, key)| (*regex, key.as_ref())),
    ) else {
        return false;
    };
    let reads_the_word = text.arguments.is_empty()
        && member_parts(&text.callee)
            .is_some_and(|(word, key)| key == TO_STRING && is_slot(word, slots.word));
    reads_the_word
        && is_regex_of(constants.value(regex), slots)
        && counts_down(&choice.consequent, slots, 1.0)
        && counts_down(&choice.alternate, slots, 0.0)
}

fn is_regex_of(expr: &Expression<'_>, slots: &Slots<'_>) -> bool {
    let Expression::NewExpression(made) = expr else {
        return false;
    };
    let [Argument::BinaryExpression(sum)] = made.arguments.as_slice() else {
        return false;
    };
    is_named(&made.callee, REGEXP)
        && sum.operator == BinaryOperator::Addition
        && is_slot(&sum.left, slots.head)
        && is_slot(&sum.right, slots.tail)
}

fn counts_down(expr: &Expression<'_>, slots: &Slots<'_>, index: f64) -> bool {
    let Expression::UpdateExpression(update) = expr else {
        return false;
    };
    let SimpleAssignmentTarget::ComputedMemberExpression(counter) = &update.argument else {
        return false;
    };
    update.prefix
        && update.operator == UpdateOperator::Decrement
        && is_slot(&counter.object, slots.counters)
        && is_number(&counter.expression, index)
}

fn is_slot(expr: &Expression<'_>, slot: &str) -> bool {
    member_parts(expr)
        .is_some_and(|(holder, key)| matches!(holder, Expression::ThisExpression(_)) && key == slot)
}
