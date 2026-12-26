use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_syntax::scope::ScopeFlags;

pub fn is_direct_eval(call: &CallExpression<'_>) -> bool {
    !call.optional && call.callee.without_parentheses().is_specific_id("eval")
}

#[derive(Default)]
pub struct OwnEval {
    found: bool,
}

impl<'a> Visit<'a> for OwnEval {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.found |= is_direct_eval(it);
        if !self.found {
            walk::walk_call_expression(self, it);
        }
    }

    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}
}

#[derive(Clone, Copy)]
pub struct Reach {
    strict: bool,
    pub reached: bool,
}

impl Reach {
    pub fn everywhere() -> Self {
        Self {
            strict: false,
            reached: true,
        }
    }

    pub fn of_program(program: &Program<'_>) -> Self {
        let outside = Self {
            strict: crate::semantic::program_is_strict(program),
            reached: false,
        };
        outside.within(|own| own.visit_program(program))
    }

    pub fn strict_if(self, strict: bool) -> Self {
        Self {
            strict: self.strict || strict,
            ..self
        }
    }

    pub fn within(self, search: impl FnOnce(&mut OwnEval)) -> Self {
        if self.strict || self.reached {
            return self;
        }
        let mut own = OwnEval::default();
        search(&mut own);
        Self {
            reached: own.found,
            ..self
        }
    }
}
