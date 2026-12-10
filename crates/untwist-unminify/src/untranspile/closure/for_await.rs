use oxc_allocator::{GetAllocator, TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk_mut, VisitMut};
use oxc_span::SPAN;
use oxc_str::Ident;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashMap;
use untwist_core::pass::Cx;
use untwist_core::visit_js::VisitJs;

use super::async_wrap::{AsyncRuntime, Paths};
use super::for_await_shape::{found, Names};

#[derive(Default)]
struct Uses {
    names: FxHashMap<String, usize>,
    labels: Vec<String>,
}

impl<'a> VisitJs<'a> for Uses {
    untwist_core::hooks!(
        visit_identifier_reference,
        visit_break_statement,
        visit_continue_statement
    );

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        *self.names.entry(it.name.as_str().to_string()).or_default() += 1;
    }

    fn visit_break_statement(&mut self, it: &BreakStatement<'a>) {
        if let Some(label) = &it.label {
            self.labels.push(label.name.as_str().to_string());
        }
    }

    fn visit_continue_statement(&mut self, it: &ContinueStatement<'a>) {
        if let Some(label) = &it.label {
            self.labels.push(label.name.as_str().to_string());
        }
    }
}

fn uses_of(statements: &[Statement<'_>]) -> Uses {
    let mut uses = Uses::default();
    for statement in statements {
        uses.visit_statement(statement);
    }
    uses
}

fn expected(names: &Names) -> Vec<(&str, usize)> {
    let mut out = vec![
        (names.step.as_str(), 6),
        (names.iterator.as_str(), 4),
        (names.closer.as_str(), 2),
        (names.error.as_str(), 3),
    ];
    if let Some(caught) = &names.caught {
        out.push((caught.as_str(), 2));
    }
    out
}

fn distinct(names: &Names) -> bool {
    let mut all: Vec<&str> = expected(names).into_iter().map(|(name, _)| name).collect();
    all.push(names.value.as_str());
    let count = all.len();
    all.sort_unstable();
    all.dedup();
    all.len() == count
}

fn accounted(names: &Names, inside: &Uses, whole: &Uses) -> bool {
    expected(names).into_iter().all(|(name, count)| {
        inside.names.get(name).copied().unwrap_or(0) == count
            && whole.names.get(name).copied().unwrap_or(0) == count
    })
}

struct Plan {
    labels: Vec<String>,
    temporaries: Vec<String>,
}

struct Rewrite<'w, 'c, 'a, 'x> {
    runtime: AsyncRuntime,
    whole: &'w Uses,
    cx: &'c Cx<'a, 'x>,
    changes: usize,
    dead: Vec<String>,
    loops: u32,
}

impl<'a> Rewrite<'_, '_, 'a, '_> {
    fn looped(&mut self, walk: impl FnOnce(&mut Self)) {
        self.loops += 1;
        walk(self);
        self.loops -= 1;
    }

    fn plan(&self, statement: &Statement<'a>) -> Option<Plan> {
        let paths = Paths::new(self.runtime, self.cx.scoping());
        let shape = found(statement, &paths)?;
        let inside = uses_of(std::slice::from_ref(statement));
        (distinct(&shape.names) && accounted(&shape.names, &inside, self.whole)).then_some(())?;
        let body = uses_of(shape.body);
        let labels = [Some(shape.label), shape.inner]
            .into_iter()
            .flatten()
            .filter(|label| body.labels.iter().any(|used| used == label))
            .map(str::to_string)
            .collect();
        let temporaries = expected(&shape.names)
            .into_iter()
            .map(|(name, _)| name.to_string())
            .collect();
        Some(Plan {
            labels,
            temporaries,
        })
    }

    fn build(&self, statement: &mut Statement<'a>, plan: &Plan) -> Option<Statement<'a>> {
        let Statement::LabeledStatement(labeled) = statement else {
            return None;
        };
        let Statement::TryStatement(attempt) = &mut labeled.body else {
            return None;
        };
        let mut block = attempt.block.body.take_in(self.cx);
        let looped = block.pop()?;
        let made = block.pop()?;
        let source = source_of(made)?;
        let looped = match looped {
            Statement::LabeledStatement(inner) => inner.unbox().body,
            other => other,
        };
        let Statement::WhileStatement(endless) = looped else {
            return None;
        };
        let Statement::BlockStatement(body) = endless.unbox().body else {
            return None;
        };
        let mut statements: Vec<Statement<'a>> = body.unbox().body.into_iter().collect();
        let rest = statements.split_off(4);
        let left = left_of(statements.pop()?)?;
        let body = Statement::new_block_statement(SPAN, AVec::from_iter_in(rest, self.cx), self.cx);
        let mut out = Statement::new_for_of_statement(SPAN, true, left, source, body, self.cx);
        for label in plan.labels.iter().rev() {
            let text: &'a str = GetAllocator::allocator(self.cx).alloc_str(label);
            let label = LabelIdentifier::new(SPAN, Ident::from(text), self.cx);
            out = Statement::new_labeled_statement(SPAN, label, out, self.cx);
        }
        Some(out)
    }
}

fn source_of(made: Statement<'_>) -> Option<Expression<'_>> {
    let Statement::ExpressionStatement(made) = made else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = made.unbox().expression.into_inner_expression()
    else {
        return None;
    };
    let Expression::CallExpression(call) = assign.unbox().right.into_inner_expression() else {
        return None;
    };
    let argument = call.unbox().arguments.into_iter().next()?;
    Expression::try_from(argument).ok()
}

fn left_of(valued: Statement<'_>) -> Option<ForStatementLeft<'_>> {
    let Statement::ExpressionStatement(valued) = valued else {
        return None;
    };
    let Expression::AssignmentExpression(assign) =
        valued.unbox().expression.into_inner_expression()
    else {
        return None;
    };
    match assign.unbox().left {
        AssignmentTarget::AssignmentTargetIdentifier(id) => {
            Some(ForStatementLeft::AssignmentTargetIdentifier(id))
        }
        _ => None,
    }
}

impl<'a> VisitMut<'a> for Rewrite<'_, '_, 'a, '_> {
    fn visit_function(&mut self, _it: &mut Function<'a>, _flags: ScopeFlags) {}

    fn visit_for_statement(&mut self, it: &mut ForStatement<'a>) {
        self.looped(|this| walk_mut::walk_for_statement(this, it));
    }

    fn visit_for_in_statement(&mut self, it: &mut ForInStatement<'a>) {
        self.looped(|this| walk_mut::walk_for_in_statement(this, it));
    }

    fn visit_for_of_statement(&mut self, it: &mut ForOfStatement<'a>) {
        self.looped(|this| walk_mut::walk_for_of_statement(this, it));
    }

    fn visit_while_statement(&mut self, it: &mut WhileStatement<'a>) {
        self.looped(|this| walk_mut::walk_while_statement(this, it));
    }

    fn visit_do_while_statement(&mut self, it: &mut DoWhileStatement<'a>) {
        self.looped(|this| walk_mut::walk_do_while_statement(this, it));
    }

    fn visit_statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        walk_mut::walk_statements(self, it);
        if self.loops > 0 {
            return;
        }
        for statement in it.iter_mut() {
            let Some(plan) = self.plan(statement) else {
                continue;
            };
            if let Some(replaced) = self.build(statement, &plan) {
                *statement = replaced;
                self.changes += 1;
                self.dead.extend(plan.temporaries);
            }
        }
    }
}

pub fn rewrite<'a>(function: &mut Function<'a>, runtime: AsyncRuntime, cx: &Cx<'a, '_>) -> usize {
    if !function.r#async {
        return 0;
    }
    let Some(body) = function.body.as_mut() else {
        return 0;
    };
    let whole = uses_of(&body.statements);
    let mut rewrite = Rewrite {
        runtime,
        whole: &whole,
        cx,
        changes: 0,
        dead: Vec::new(),
        loops: 0,
    };
    rewrite.visit_statements(&mut body.statements);
    let dead = std::mem::take(&mut rewrite.dead);
    let changes = rewrite.changes;
    drop_declared(&mut body.statements, &dead);
    changes
}

fn unused_declarator(declarator: &VariableDeclarator<'_>, dead: &[String]) -> bool {
    declarator.init.is_none()
        && matches!(&declarator.id, BindingPattern::BindingIdentifier(id)
            if dead.iter().any(|name| name == id.name.as_str()))
}

fn drop_declared(statements: &mut AVec<'_, Statement<'_>>, dead: &[String]) {
    if dead.is_empty() {
        return;
    }
    for statement in statements.iter_mut() {
        if let Statement::VariableDeclaration(declaration) = statement {
            declaration
                .declarations
                .retain(|declarator| !unused_declarator(declarator, dead));
        }
    }
    statements.retain(|statement| {
        !matches!(statement, Statement::VariableDeclaration(declaration)
            if declaration.declarations.is_empty())
    });
}
