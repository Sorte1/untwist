use oxc_ast::ast::*;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use untwist_core::visit_js::{walk_js, VisitJs};

fn sole_param<'k>(function: &'k Function<'_>) -> Option<&'k str> {
    let [param] = function.params.items.as_slice() else {
        return None;
    };
    match (&param.pattern, &param.initializer, &function.params.rest) {
        (BindingPattern::BindingIdentifier(id), None, None) => Some(id.name.as_str()),
        _ => None,
    }
}

struct HandedOut<'n> {
    checkers: &'n [&'n str],
    found: bool,
}

impl<'a> VisitJs<'a> for HandedOut<'_> {
    untwist_core::hooks!(
        visit_function,
        visit_arrow_function_expression,
        visit_class,
        visit_return_statement
    );

    fn visit_function(&mut self, _it: &Function<'a>, _flags: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _it: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _it: &Class<'a>) {}

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        self.found |= it
            .argument
            .as_ref()
            .is_some_and(|value| may_be_one_of(value, self.checkers));
    }
}

fn may_be_one_of(value: &Expression<'_>, names: &[&str]) -> bool {
    match value.without_parentheses() {
        Expression::Identifier(id) => names.contains(&id.name.as_str()),
        Expression::ConditionalExpression(choice) => {
            may_be_one_of(&choice.consequent, names) || may_be_one_of(&choice.alternate, names)
        }
        Expression::SequenceExpression(steps) => steps
            .expressions
            .last()
            .is_some_and(|last| may_be_one_of(last, names)),
        _ => false,
    }
}

fn checker_name<'k>(statement: &'k Statement<'_>) -> Option<&'k str> {
    let Statement::FunctionDeclaration(checker) = statement else {
        return None;
    };
    sole_param(checker)?;
    checker.id.as_ref().map(|id| id.name.as_str())
}

fn guarded_block<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k BlockStatement<'a>> {
    match statement {
        Statement::TryStatement(guarded) if guarded.handler.is_some() => Some(&guarded.block),
        _ => None,
    }
}

pub(crate) fn checks_its_own_text(function: &Function<'_>) -> bool {
    if sole_param(function).is_none() {
        return false;
    }
    let Some(body) = &function.body else {
        return false;
    };
    let mut attempts = body.statements.iter().filter_map(guarded_block).peekable();
    if attempts.peek().is_none() {
        return false;
    }
    let checkers: Vec<&str> = body.statements.iter().filter_map(checker_name).collect();
    if checkers.is_empty() {
        return false;
    }
    let mut handed = HandedOut {
        checkers: &checkers,
        found: false,
    };
    for block in attempts {
        handed.visit_block_statement(block);
    }
    handed.found
}

#[derive(Default)]
pub struct Matches {
    count: usize,
}

impl Matches {
    pub fn statement(mut self, statement: Option<&Statement<'_>>) -> Self {
        if let Some(statement) = statement {
            self.visit_statement(statement);
        }
        self
    }

    pub fn expression(mut self, expression: &Expression<'_>) -> Self {
        self.visit_expression(expression);
        self
    }

    pub fn itself(mut self, function: &Function<'_>) -> Self {
        self.count += usize::from(prints_as_a_match(function));
        self
    }

    fn function(mut self, function: &Function<'_>) -> Self {
        self.visit_function(function, ScopeFlags::Function);
        self
    }
}

fn prints_as_a_match(function: &Function<'_>) -> bool {
    function.id.is_none()
        && !function.generator
        && function.params.items.is_empty()
        && function.params.rest.is_none()
}

impl<'a> VisitJs<'a> for Matches {
    untwist_core::hooks!(visit_expression, visit_object_property);

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if let Expression::FunctionExpression(function) = it {
            self.count += usize::from(prints_as_a_match(function));
        }
        walk_js::walk_expression(self, it);
    }

    fn visit_object_property(&mut self, it: &ObjectProperty<'a>) {
        match &it.value {
            Expression::FunctionExpression(function)
                if it.method || it.kind != PropertyKind::Init =>
            {
                self.visit_property_key(&it.key);
                self.visit_function(function, ScopeFlags::Function);
            }
            _ => walk_js::walk_object_property(self, it),
        }
    }
}

#[derive(Default)]
pub struct CheckedTexts {
    declared: Vec<(ScopeId, usize)>,
    open: Vec<(ScopeId, usize)>,
}

impl CheckedTexts {
    pub fn enter(&mut self, function: &Function<'_>) {
        let Some(scope) = function.scope_id.get() else {
            return;
        };
        if let Some(at) = self.declared.iter().position(|(known, _)| *known == scope) {
            self.open.push(self.declared.swap_remove(at));
        }
        if !checks_its_own_text(function) {
            return;
        }
        let statements = function.body.iter().flat_map(|body| &body.statements);
        for statement in statements {
            let Statement::FunctionDeclaration(checker) = statement else {
                continue;
            };
            if let (Some(scope), Some(_)) = (checker.scope_id.get(), sole_param(checker)) {
                let matches = Matches::default().function(checker).count;
                self.declared.push((scope, matches));
            }
        }
    }

    pub fn exit(&mut self, function: &Function<'_>) {
        let scope = function.scope_id.get();
        if scope.is_some() && self.open.last().map(|(open, _)| *open) == scope {
            self.open.pop();
        }
    }

    pub fn is_open(&self) -> bool {
        !self.open.is_empty()
    }

    pub fn spares(&self, dropped: &Matches) -> bool {
        dropped.count == 0
            || self
                .open
                .iter()
                .all(|(_, matches)| *matches == 0 || *matches > dropped.count)
    }

    pub fn give_up(&mut self, dropped: Matches) -> bool {
        if !self.spares(&dropped) {
            return false;
        }
        let dropped = dropped.count;
        for (_, matches) in &mut self.open {
            *matches = matches.saturating_sub(dropped);
        }
        true
    }

    pub fn clear(&mut self) {
        self.declared.clear();
        self.open.clear();
    }
}
