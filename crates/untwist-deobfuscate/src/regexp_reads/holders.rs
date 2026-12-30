use rustc_hash::FxHashMap;

use super::*;

#[derive(Default)]
struct Passed {
    seeds: Vec<SymbolId>,
    onward: FxHashMap<SymbolId, Vec<SymbolId>>,
}

struct Collect<'s> {
    scoping: &'s Scoping,
    passed: Passed,
}

pub(super) fn is_member(expression: &Expression<'_>) -> bool {
    expression
        .without_parentheses()
        .as_member_expression()
        .and_then(member_name)
        .is_some_and(|name| [REGEXP, CONSTRUCTOR].contains(&name))
}

pub(super) fn of(program: &Program<'_>, scoping: &Scoping) -> FxHashSet<SymbolId> {
    let mut collect = Collect {
        scoping,
        passed: Passed::default(),
    };
    collect.visit_program(program);
    let Passed { mut seeds, onward } = collect.passed;
    let mut held = FxHashSet::default();
    while let Some(symbol) = seeds.pop() {
        if held.insert(symbol) {
            seeds.extend(onward.get(&symbol).into_iter().flatten().copied());
        }
    }
    held
}

impl Collect<'_> {
    fn hand(&mut self, target: Option<SymbolId>, value: &Expression<'_>) {
        let Some(target) = target else {
            return;
        };
        match value.without_parentheses() {
            Expression::Identifier(id) => match symbol_of(self.scoping, id) {
                Some(source) => self.passed.onward.entry(source).or_default().push(target),
                None if id.name == REGEXP => self.passed.seeds.push(target),
                None => {}
            },
            other if is_member(other) => self.passed.seeds.push(target),
            _ => {}
        }
    }
}

impl<'a> VisitJs<'a> for Collect<'_> {
    untwist_core::hooks!(enter_node, visit_expression);

    fn enter_node(&mut self, kind: AstKind<'a>) {
        match kind {
            AstKind::VariableDeclarator(declarator) => {
                if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                {
                    self.hand(id.symbol_id.get(), init);
                }
            }
            AstKind::AssignmentExpression(assign) => {
                if let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left {
                    self.hand(symbol_of(self.scoping, id), &assign.right);
                }
            }
            _ => {}
        }
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        untwist_eval::stack::maybe_grow(|| walk_js::walk_expression(self, it));
    }
}
