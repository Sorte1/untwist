use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;

use super::shape::{member, string, Ctx, Key, Machine, AS_OBJECT, CLEAR, NON_CALL, PROPERTY};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Call,
    Clear,
    NonCall,
}

pub(super) struct Site {
    pub(super) callee: ReferenceId,
    pub(super) member: bool,
    pub(super) key: String,
    pub(super) kind: Kind,
    pub(super) receiver: Option<String>,
}

pub(super) struct Pair {
    pub(super) store: ReferenceId,
    pub(super) key: String,
}

#[derive(Default)]
pub(super) struct Sites {
    pub(super) standalone: Vec<Site>,
    pub(super) pairs: Vec<Pair>,
    pub(super) dispatcher_refs: Vec<ReferenceId>,
    pub(super) payload_refs: Vec<ReferenceId>,
}

struct Scan<'s, 'm> {
    cx: Ctx<'s>,
    machine: &'m Machine,
    sites: Sites,
    callees: FxHashSet<ReferenceId>,
}

fn strings(arguments: &[Argument<'_>]) -> Option<Vec<String>> {
    arguments
        .iter()
        .map(|a| string(a.as_expression()?))
        .collect()
}

impl Scan<'_, '_> {
    fn flag(&self, value: &str) -> Kind {
        match value {
            v if v == self.machine.keys[CLEAR] => Kind::Clear,
            v if v == self.machine.keys[NON_CALL] => Kind::NonCall,
            _ => Kind::Call,
        }
    }

    fn callee(&self, callee: &Expression<'_>) -> Option<ReferenceId> {
        let Expression::Identifier(id) = callee.without_parentheses() else {
            return None;
        };
        self.cx
            .is(callee, self.machine.dispatcher)
            .then(|| id.reference_id.get())
            .flatten()
    }

    fn wrapped(&self, expr: &Expression<'_>) -> Option<(String, Kind, ReferenceId)> {
        let (arguments, callee) = match expr.without_parentheses() {
            Expression::CallExpression(call) if !call.optional => (&call.arguments, &call.callee),
            Expression::NewExpression(new) => (&new.arguments, &new.callee),
            _ => return None,
        };
        let callee = self.callee(callee)?;
        let [key, flag, returns] = strings(arguments)?.try_into().ok()?;
        (returns == self.machine.keys[AS_OBJECT]).then(|| (key, self.flag(&flag), callee))
    }

    fn receiver(&self, expr: &Expression<'_>, callee: ReferenceId) -> Option<String> {
        let (_, Key::Str(property)) = member(expr)? else {
            return None;
        };
        self.callees.contains(&callee).then_some(property)
    }

    fn site(&self, expr: &Expression<'_>) -> Option<(String, Kind, ReferenceId)> {
        if let Some((object, Key::Str(property))) = member(expr) {
            if property != self.machine.keys[PROPERTY] {
                return None;
            }
            return self.wrapped(object);
        }
        let Expression::CallExpression(call) = expr.without_parentheses() else {
            return None;
        };
        if call.optional {
            return None;
        }
        let callee = self.callee(&call.callee)?;
        match strings(&call.arguments)?.as_slice() {
            [key] => Some((key.clone(), Kind::Call, callee)),
            [key, flag] => match self.flag(flag) {
                Kind::Call => None,
                kind => Some((key.clone(), kind, callee)),
            },
            _ => None,
        }
    }

    fn payload_store(&self, expr: &Expression<'_>) -> Option<ReferenceId> {
        let Expression::AssignmentExpression(assign) = expr.without_parentheses() else {
            return None;
        };
        let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
            return None;
        };
        let Expression::ArrayExpression(array) = assign.right.without_parentheses() else {
            return None;
        };
        let symbol: Option<SymbolId> = self
            .cx
            .scoping
            .get_reference(id.reference_id.get()?)
            .symbol_id();
        let holes = array
            .elements
            .iter()
            .any(|e| matches!(e, ArrayExpressionElement::Elision(_)));
        (assign.operator == AssignmentOperator::Assign
            && symbol == Some(self.machine.payload)
            && !holes)
            .then(|| id.reference_id.get())
            .flatten()
    }

    fn pair(&mut self, store: &Expression<'_>, call: &Expression<'_>) -> bool {
        let (Some(store), Some((key, Kind::Call, callee))) =
            (self.payload_store(store), self.site(call))
        else {
            return false;
        };
        self.sites.payload_refs.push(store);
        self.sites.dispatcher_refs.push(callee);
        self.sites.pairs.push(Pair { store, key });
        true
    }

    fn statement_pairs(&mut self, statements: &[Statement<'_>]) {
        for window in statements.windows(2) {
            let (Statement::ExpressionStatement(store), Some(call)) =
                (&window[0], lead(&window[1]))
            else {
                continue;
            };
            self.pair(&store.expression, call);
        }
    }

    fn pairs(&mut self, sequence: &SequenceExpression<'_>) {
        let expressions = &sequence.expressions;
        let mut index = 0;
        while index + 1 < expressions.len() {
            match self.pair(&expressions[index], &expressions[index + 1]) {
                true => index += 2,
                false => index += 1,
            }
        }
    }
}

impl Scan<'_, '_> {
    fn used_as_callee(&mut self, callee: &Expression<'_>) {
        if let Some((_, _, reference)) = self.site(callee.without_parentheses()) {
            self.callees.insert(reference);
        }
    }
}

pub(super) fn lead<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k Expression<'a>> {
    let value = match statement {
        Statement::ExpressionStatement(statement) => &statement.expression,
        Statement::ReturnStatement(ret) => ret.argument.as_ref()?,
        Statement::VariableDeclaration(declaration) => match declaration.declarations.as_slice() {
            [declarator] if matches!(declarator.id, BindingPattern::BindingIdentifier(_)) => {
                declarator.init.as_ref()?
            }
            _ => return None,
        },
        _ => return None,
    };
    match value {
        Expression::AssignmentExpression(assign)
            if assign.operator == AssignmentOperator::Assign
                && matches!(assign.left, AssignmentTarget::AssignmentTargetIdentifier(_)) =>
        {
            Some(&assign.right)
        }
        other => Some(other),
    }
}

impl<'a> VisitJs<'a> for Scan<'_, '_> {
    fn visit_statements(&mut self, it: &oxc_allocator::Vec<'a, Statement<'a>>) {
        self.statement_pairs(it);
        walk_js::walk_statements(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.used_as_callee(&it.callee);
        walk_js::walk_call_expression(self, it);
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        self.used_as_callee(&it.tag);
        walk_js::walk_tagged_template_expression(self, it);
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if let Expression::SequenceExpression(sequence) = it {
            self.pairs(sequence);
        }
        if !matches!(it, Expression::ParenthesizedExpression(_)) {
            if let Some((key, kind, callee)) = self.site(it) {
                if kind != Kind::Call {
                    self.sites.dispatcher_refs.push(callee);
                    let receiver = self.receiver(it, callee);
                    self.sites.standalone.push(Site {
                        callee,
                        member: member(it).is_some(),
                        key,
                        kind,
                        receiver,
                    });
                }
            }
        }
        walk_js::walk_expression(self, it);
    }
}

pub(super) fn scan(program: &Program<'_>, cx: Ctx<'_>, machine: &Machine) -> Sites {
    let mut scan = Scan {
        cx,
        machine,
        sites: Sites::default(),
        callees: FxHashSet::default(),
    };
    scan.visit_program(program);
    scan.sites
}
