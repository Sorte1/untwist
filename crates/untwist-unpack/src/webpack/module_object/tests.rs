use oxc_allocator::Allocator;
use oxc_ast::ast::{ArrayExpression, Expression, Statement};
use rustc_hash::FxHashMap;
use untwist_core::parse::parse_program;
use untwist_core::semantic::build_scoping;

use super::{module_object_use, module_param_use, DynamicScopes, KEPT_MEMBERS, MODULE_PARAM};
use crate::matcher::Factory;
use crate::webpack::require_form::Record;

const ROUNDS: u64 = 400;
const MOST_MODULES: u64 = 6;
const QUIET: [&str; 5] = [
    "exports.a = 1;",
    "var unread = module;",
    "var unread = 1; exports.b = 2;",
    "function inner() { var unread = module; } inner();",
    "var read = module; exports.c = read;",
];
const DYNAMIC: [&str; 4] = [
    "eval(\"1\");",
    "with (exports) { a = 1; }",
    "function inner() { return eval(\"module\"); } inner();",
    "var unread = module; with (exports) { a = 1; }",
];

struct Random(u64);

impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % limit
    }

    fn pick(&mut self, bodies: &[&'static str]) -> &'static str {
        bodies[self.below(bodies.len() as u64) as usize]
    }

    fn modules(&mut self) -> Vec<&'static str> {
        let dynamic = self.below(2) == 0;
        (0..=self.below(MOST_MODULES))
            .map(|_| match dynamic && self.below(3) == 0 {
                true => self.pick(&DYNAMIC),
                false => self.pick(&QUIET),
            })
            .collect()
    }
}

fn factories<'k, 'a>(modules: &'k ArrayExpression<'a>) -> Vec<Factory<'k, 'a>> {
    modules
        .elements
        .iter()
        .filter_map(|element| match element.as_expression()? {
            Expression::FunctionExpression(function) => Some(Factory {
                params: &function.params,
                body: function.body.as_deref()?,
                arrow: false,
                plain: true,
            }),
            _ => None,
        })
        .collect()
}

fn answers(bodies: &[&str], shared: bool) -> Vec<(Result<bool, String>, Option<String>)> {
    let listed: Vec<String> = bodies
        .iter()
        .map(|body| format!("function (module, exports, require) {{ {body} }}"))
        .collect();
    let source = format!("[{}];", listed.join(", "));
    let alloc = Allocator::default();
    let program = parse_program(&alloc, &source).program;
    let scoping = build_scoping(&program).scoping;
    let Some(Statement::ExpressionStatement(statement)) = program.body.first() else {
        panic!("no list in {source}");
    };
    let Expression::ArrayExpression(modules) = &statement.expression else {
        panic!("no list in {source}");
    };
    let buildins = FxHashMap::default();
    let once = DynamicScopes::default();
    let found: Vec<_> = factories(modules)
        .iter()
        .map(|factory| {
            let fresh = DynamicScopes::default();
            let dynamic = if shared { &once } else { &fresh };
            let scopes = (&scoping, dynamic);
            let symbol = super::param_symbol(factory, MODULE_PARAM).expect("a module parameter");
            (
                module_object_use(scopes, factory, (&buildins, Record::default(), false))
                    .map(|uses| uses.record),
                module_param_use(scopes, factory.body, symbol, &KEPT_MEMBERS),
            )
        })
        .collect();
    assert_eq!(found.len(), bodies.len());
    found
}

#[test]
fn one_answer_per_program_judges_modules_like_one_answer_per_name() {
    let mut refused = 0;
    let mut kept = 0;
    for seed in 1..=ROUNDS {
        let bodies = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15)).modules();
        let shared = answers(&bodies, true);
        assert_eq!(shared, answers(&bodies, false), "seed {seed}: {bodies:?}");
        refused += shared.iter().filter(|(uses, _)| uses.is_err()).count();
        kept += shared.iter().filter(|(uses, _)| uses.is_ok()).count();
    }
    assert!(
        refused > 100 && kept > 100,
        "{refused} refused, {kept} kept"
    );
}

#[test]
fn an_unread_name_for_module_is_refused_beside_an_eval_or_a_with_in_any_module() {
    let unread = "var unread = module;";
    assert!(answers(&[unread, "exports.a = 1;"], true)[0].0.is_ok());
    for dynamic in ["eval(\"1\");", "with (exports) { a = 1; }"] {
        for bodies in [[unread, dynamic], [dynamic, unread]] {
            let at = usize::from(bodies[1] == unread);
            assert!(answers(&bodies, true)[at].0.is_err(), "{bodies:?}");
        }
    }
}
