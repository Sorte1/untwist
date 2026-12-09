use oxc_allocator::{Allocator, TakeIn};
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_str::Ident;
use rustc_hash::{FxHashMap, FxHashSet};

const OPAQUE: [&str; 4] = ["eval", "arguments", "await", "yield"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Value {
    Undefined,
    Real(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Local {
    Parameter,
    Lexical { constant: bool },
}

enum Shape<'a> {
    Sequence,
    Read(Ident<'a>),
    Copy(Ident<'a>),
    Real,
}

struct Names<'n, 'a> {
    locals: &'n FxHashMap<Ident<'a>, Local>,
    hit: bool,
}

impl<'a> Visit<'a> for Names<'_, 'a> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.hit |= self.locals.contains_key(&it.name) || OPAQUE.contains(&it.name.as_str());
        walk::walk_identifier_reference(self, it);
    }
}

pub(super) type NamesKept<'c, 'a> = &'c dyn Fn(&Expression<'a>) -> bool;

struct Chain<'c, 'a> {
    locals: FxHashMap<Ident<'a>, Local>,
    declared: FxHashSet<Ident<'a>>,
    values: FxHashMap<Ident<'a>, Value>,
    reals: usize,
    taken: Option<(&'a Allocator, Vec<Expression<'a>>)>,
    names_kept: NamesKept<'c, 'a>,
}

fn shape<'a>(expr: &Expression<'a>, locals: &FxHashMap<Ident<'a>, Local>) -> Shape<'a> {
    match expr.without_parentheses() {
        Expression::SequenceExpression(_) => Shape::Sequence,
        Expression::Identifier(id) if locals.contains_key(&id.name) => Shape::Read(id.name),
        Expression::AssignmentExpression(assignment) => match &assignment.left {
            AssignmentTarget::AssignmentTargetIdentifier(target)
                if locals.contains_key(&target.name) =>
            {
                Shape::Copy(target.name)
            }
            _ => Shape::Real,
        },
        _ => Shape::Real,
    }
}

impl<'a> Chain<'_, 'a> {
    fn reads_local(&self, expr: &Expression<'a>) -> bool {
        let mut names = Names {
            locals: &self.locals,
            hit: false,
        };
        names.visit_expression(expr);
        names.hit
    }

    fn live(&self, name: &Ident<'a>) -> Option<Local> {
        let local = *self.locals.get(name)?;
        (local == Local::Parameter || self.declared.contains(name)).then_some(local)
    }

    fn read(&self, name: &Ident<'a>) -> Option<Value> {
        self.live(name)?;
        Some(self.values.get(name).copied().unwrap_or(Value::Undefined))
    }

    fn real(&mut self, expr: &mut Expression<'a>) -> Option<Value> {
        if self.reads_local(expr) {
            return None;
        }
        let index = self.reals;
        self.reals += 1;
        if let Some((allocator, taken)) = &mut self.taken {
            taken.push(expr.take_in(&*allocator));
        }
        Some(Value::Real(index))
    }

    fn named(&mut self, value: &mut Expression<'a>) -> Option<Value> {
        if (self.names_kept)(value) {
            return None;
        }
        self.eval(value)
    }

    fn copy(&mut self, name: Ident<'a>, expr: &mut Expression<'a>) -> Option<Value> {
        let Expression::AssignmentExpression(assignment) = expr.without_parentheses_mut() else {
            return None;
        };
        if assignment.operator != AssignmentOperator::Assign
            || self.live(&name)? == (Local::Lexical { constant: true })
        {
            return None;
        }
        let value = self.named(&mut assignment.right)?;
        self.values.insert(name, value);
        Some(value)
    }

    fn sequence(&mut self, expr: &mut Expression<'a>) -> Option<Value> {
        let Expression::SequenceExpression(sequence) = expr.without_parentheses_mut() else {
            return None;
        };
        let mut last = Value::Undefined;
        for element in sequence.expressions.iter_mut() {
            last = self.eval(element)?;
        }
        Some(last)
    }

    fn eval(&mut self, expr: &mut Expression<'a>) -> Option<Value> {
        match shape(expr, &self.locals) {
            Shape::Sequence => self.sequence(expr),
            Shape::Read(name) => self.read(&name),
            Shape::Copy(name) => self.copy(name, expr),
            Shape::Real => self.real(expr),
        }
    }

    fn declare(&mut self, declaration: &mut VariableDeclaration<'a>) -> Option<()> {
        for declarator in declaration.declarations.iter_mut() {
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return None;
            };
            let name = id.name;
            let value = match &mut declarator.init {
                Some(init) => self.named(init)?,
                None => Value::Undefined,
            };
            self.declared.insert(name);
            self.values.insert(name, value);
        }
        Some(())
    }

    fn statement(&mut self, statement: &mut Statement<'a>) -> Option<Option<Value>> {
        match statement {
            Statement::ExpressionStatement(expression) => {
                self.eval(&mut expression.expression)?;
                Some(None)
            }
            Statement::VariableDeclaration(declaration) => {
                self.declare(declaration)?;
                Some(None)
            }
            Statement::ReturnStatement(ret) => match &mut ret.argument {
                Some(argument) => self.eval(argument).map(Some),
                None => Some(Some(Value::Undefined)),
            },
            _ => None,
        }
    }

    fn result(&mut self, arrow: &mut ArrowFunctionExpression<'a>) -> Option<Value> {
        if let Some(expression) = arrow.get_expression_mut() {
            return self.eval(expression);
        }
        let statements = &mut arrow.get_function_body_mut()?.statements;
        let last = statements.len().checked_sub(1)?;
        let mut result = Value::Undefined;
        for (index, statement) in statements.iter_mut().enumerate() {
            if let Some(value) = self.statement(statement)? {
                if index != last {
                    return None;
                }
                result = value;
            }
        }
        Some(result)
    }

    fn body(&mut self, arrow: &mut ArrowFunctionExpression<'a>) -> Option<()> {
        let result = self.result(arrow)?;
        (self.reals > 0 && result == Value::Real(self.reals - 1)).then_some(())
    }
}

fn lexical_locals<'a>(arrow: &ArrowFunctionExpression<'a>) -> Option<FxHashMap<Ident<'a>, Local>> {
    let mut locals = FxHashMap::default();
    for item in &arrow.params.items {
        let BindingPattern::BindingIdentifier(id) = &item.pattern else {
            return None;
        };
        if item.initializer.is_some() {
            return None;
        }
        locals.insert(id.name, Local::Parameter);
    }
    let statements = arrow
        .get_function_body()
        .map_or(&[][..], |body| &body.statements[..]);
    for statement in statements {
        let Statement::VariableDeclaration(declaration) = statement else {
            continue;
        };
        let constant = match declaration.kind {
            VariableDeclarationKind::Const => true,
            VariableDeclarationKind::Let => false,
            _ => return None,
        };
        for declarator in &declaration.declarations {
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                return None;
            };
            locals.insert(id.name, Local::Lexical { constant });
        }
    }
    Some(locals)
}

fn copy_arrow<'k, 'a>(
    call: &'k mut CallExpression<'a>,
) -> Option<&'k mut ArrowFunctionExpression<'a>> {
    if call.optional || !call.arguments.is_empty() {
        return None;
    }
    let Expression::ArrowFunctionExpression(arrow) = call.callee.without_parentheses_mut() else {
        return None;
    };
    let plain = !arrow.r#async
        && arrow.params.rest.is_none()
        && !arrow.params.items.is_empty()
        && arrow
            .get_function_body()
            .is_none_or(|body| body.directives.is_empty());
    plain.then_some(&mut **arrow)
}

fn chain<'c, 'a>(
    arrow: &ArrowFunctionExpression<'a>,
    taken: Option<&'a Allocator>,
    names_kept: NamesKept<'c, 'a>,
) -> Option<Chain<'c, 'a>> {
    Some(Chain {
        locals: lexical_locals(arrow)?,
        declared: FxHashSet::default(),
        values: FxHashMap::default(),
        reals: 0,
        taken: taken.map(|allocator| (allocator, Vec::new())),
        names_kept,
    })
}

pub(super) fn collapse<'a>(
    call: &mut CallExpression<'a>,
    allocator: &'a Allocator,
    names_kept: NamesKept<'_, 'a>,
) -> Option<Vec<Expression<'a>>> {
    let arrow = copy_arrow(call)?;
    let mut probe = chain(arrow, None, names_kept)?;
    probe.body(arrow)?;
    let mut taking = chain(arrow, Some(allocator), names_kept)?;
    taking.body(arrow)?;
    taking.taken.map(|(_, taken)| taken)
}
