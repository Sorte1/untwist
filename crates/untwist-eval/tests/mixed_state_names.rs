mod common;

use oxc_ast::ast::{Argument, Expression, Program, Statement};
use oxc_span::GetSpan;
use untwist_eval::budget::Budget;
use untwist_eval::decode::{Call, Decoded, Evaluator, InterpEvaluator};

const ROWS: &str = include_str!("../../untwist/tests/data/decoder_state_name_rows.txt");

struct Real {
    label: &'static str,
    source: &'static str,
    array: &'static str,
    decoders: &'static [&'static str],
}

const REAL: [Real; 4] = [
    Real {
        label: "one-name",
        source: include_str!("data/mixed_names_one_name.js"),
        array: "obfe",
        decoders: &["obff", "obfg"],
    },
    Real {
        label: "two-decoders",
        source: include_str!("data/mixed_names_two_decoders.js"),
        array: "L",
        decoders: &["H", "J"],
    },
    Real {
        label: "every-call",
        source: include_str!("data/mixed_names_every_call.js"),
        array: "obf_0x2fe9c4",
        decoders: &["obf_0x139622"],
    },
    Real {
        label: "no-rotator",
        source: include_str!("data/mixed_names_no_rotator.js"),
        array: "daken",
        decoders: &["raron"],
    },
];

fn rotator(program: &Program<'_>, array: &str) -> Option<usize> {
    program
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::ExpressionStatement(node) => Some(&node.expression),
            _ => None,
        })
        .position(|expression| is_handed(expression, array))
}

fn is_handed(expression: &Expression<'_>, array: &str) -> bool {
    let Expression::CallExpression(call) = expression else {
        return false;
    };
    let first = call.arguments.first().and_then(Argument::as_expression);
    matches!(first, Some(Expression::Identifier(id)) if id.name.as_str() == array)
}

fn shuffled(count: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by_key(|index| (index * 7919 + 13) % 101);
    order
}

fn orders(count: usize) -> [Vec<usize>; 3] {
    [
        (0..count).collect(),
        (0..count).rev().collect(),
        shuffled(count),
    ]
}

type Values = Result<Vec<(u32, String)>, String>;

fn decoded(source: &str, array: &str, decoders: &[&str], pick: usize) -> Values {
    common::with_program(source, |program| {
        let rotator = rotator(program, array);
        let unit = common::decoder_program(program, array, decoders, rotator);
        let found = common::decoder_calls_anywhere(program, decoders);
        let inside = |call: &Call<'_>| {
            unit.rotator.is_some_and(|rotator| {
                let span = rotator.span();
                span.start <= call.span.start && call.span.end <= span.end
            })
        };
        let mut calls: Vec<Option<Call<'_>>> = found
            .into_iter()
            .filter(|call| !inside(call))
            .map(Some)
            .collect();
        let order = orders(calls.len())[pick].clone();
        let calls: Vec<Call<'_>> = order
            .into_iter()
            .filter_map(|index| calls[index].take())
            .collect();
        assert!(calls.len() > 1, "too few calls to order: {decoders:?}");
        let mut evaluator = InterpEvaluator::new(Budget::default());
        evaluator.mixed_state = (0..decoders.len()).collect();
        let values = evaluator
            .decode(&unit, &calls)
            .map_err(|bail| bail.to_string())?;
        Ok(by_place(&calls, &values))
    })
}

fn by_place(calls: &[Call<'_>], values: &[Decoded]) -> Vec<(u32, String)> {
    let mut placed: Vec<(u32, String)> = calls
        .iter()
        .zip(values)
        .map(|(call, value)| (call.span.start, common::render_decoded(value)))
        .collect();
    placed.sort();
    placed
}

fn assert_order_free(label: &str, source: &str, array: &str, decoders: &[&str]) {
    let first = decoded(source, array, decoders, 0);
    let strings = first
        .as_ref()
        .is_ok_and(|values| values.iter().all(|(_, value)| value.starts_with("string:")));
    assert!(strings, "{label}: {first:?}");
    for pick in 1..3 {
        assert_eq!(
            decoded(source, array, decoders, pick),
            first,
            "{label}, order {pick}"
        );
    }
}

fn decoders_of(program: &str) -> Vec<&'static str> {
    ["L", "N"]
        .into_iter()
        .filter(|name| program.contains(&format!("function {name}(")))
        .collect()
}

#[test]
fn a_decoder_with_mixed_state_names_gives_the_same_strings_in_any_order() {
    let rows: Vec<_> = ROWS
        .lines()
        .filter_map(|line| line.split_once('|'))
        .filter(|(label, _)| label.starts_with("decodes-"))
        .collect();
    assert!(!rows.is_empty());
    for (label, program) in rows {
        assert_order_free(label, program, "A", &decoders_of(program));
    }
}

#[test]
fn obfuscated_decoders_with_mixed_state_names_give_the_same_strings_in_any_order() {
    for real in &REAL {
        assert_order_free(real.label, real.source, real.array, real.decoders);
    }
}

#[test]
fn mixed_state_names_are_refused_unless_the_decoder_is_named() {
    for real in &REAL {
        let refused = common::with_program(real.source, |program| {
            let rotator = rotator(program, real.array);
            let unit = common::decoder_program(program, real.array, real.decoders, rotator);
            let calls = common::decoder_calls_anywhere(program, real.decoders);
            let mut evaluator = InterpEvaluator::new(Budget::default());
            evaluator.decode(&unit, &calls).is_err()
        });
        assert!(refused, "{}", real.label);
    }
}
