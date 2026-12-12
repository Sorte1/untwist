use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;

use crate::bindings::resolved_symbol;

const BUILTIN_PREFIX: &str = "node:";
const ARGUMENTS: &str = "arguments";

pub(super) struct Init {
    pub(super) function: usize,
    pub(super) call: usize,
    pub(super) flag: SymbolId,
    pub(super) block: bool,
    pub(super) guarded: Vec<usize>,
}

struct Guard<'k, 'a> {
    flag: &'k IdentifierReference<'a>,
    block: bool,
    body: &'k [Statement<'a>],
}

pub(super) fn builtin_request(statement: &Statement<'_>) -> bool {
    let source = match statement {
        Statement::ImportDeclaration(import) => Some(&import.source),
        Statement::ExportAllDeclaration(export) => Some(&export.source),
        Statement::ExportFromDeclaration(export) => Some(&export.source),
        _ => None,
    };
    source.is_none_or(|source| source.value.starts_with(BUILTIN_PREFIX))
}

fn truthy_literal(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::BooleanLiteral(literal) => literal.value,
        Expression::NumericLiteral(literal) => literal.value != 0.0 && !literal.value.is_nan(),
        Expression::UnaryExpression(unary) => {
            unary.operator == UnaryOperator::LogicalNot
                && matches!(unary.argument.without_parentheses(),
                    Expression::NumericLiteral(literal) if literal.value == 0.0)
        }
        _ => false,
    }
}

fn sets_flag<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k IdentifierReference<'a>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assignment) = &statement.expression else {
        return None;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
        return None;
    };
    (assignment.operator == AssignmentOperator::Assign && truthy_literal(&assignment.right))
        .then_some(target)
}

fn bare_return(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::ReturnStatement(ret) => ret.argument.is_none(),
        Statement::BlockStatement(block) => {
            matches!(block.body.as_slice(), [only] if bare_return(only))
        }
        _ => false,
    }
}

fn return_guard<'k, 'a>(statements: &'k [Statement<'a>]) -> Option<Guard<'k, 'a>> {
    let [Statement::IfStatement(guard), set, body @ ..] = statements else {
        return None;
    };
    let Expression::Identifier(flag) = guard.test.without_parentheses() else {
        return None;
    };
    let set = sets_flag(set)?;
    (guard.alternate.is_none() && bare_return(&guard.consequent) && set.name == flag.name)
        .then_some(Guard {
            flag,
            block: false,
            body,
        })
}

fn block_guard<'k, 'a>(statements: &'k [Statement<'a>]) -> Option<Guard<'k, 'a>> {
    let [Statement::IfStatement(guard)] = statements else {
        return None;
    };
    let Expression::UnaryExpression(test) = guard.test.without_parentheses() else {
        return None;
    };
    let Expression::Identifier(flag) = test.argument.without_parentheses() else {
        return None;
    };
    let Statement::BlockStatement(block) = &guard.consequent else {
        return None;
    };
    let [set, body @ ..] = block.body.as_slice() else {
        return None;
    };
    let set = sets_flag(set)?;
    (test.operator == UnaryOperator::LogicalNot
        && guard.alternate.is_none()
        && set.name == flag.name)
        .then_some(Guard {
            flag,
            block: true,
            body,
        })
}

fn guard<'k, 'a>(function: &'k Function<'a>) -> Option<Guard<'k, 'a>> {
    let body = function.body.as_ref()?;
    let plain = !function.r#async
        && !function.generator
        && function.params.items.is_empty()
        && function.params.rest.is_none()
        && body.directives.is_empty();
    if !plain {
        return None;
    }
    return_guard(&body.statements).or_else(|| block_guard(&body.statements))
}

fn bare_var(declaration: &VariableDeclaration<'_>) -> bool {
    declaration.kind == VariableDeclarationKind::Var
        && declaration.declarations.iter().all(|declarator| {
            declarator.init.is_none()
                && matches!(declarator.id, BindingPattern::BindingIdentifier(_))
        })
}

fn hoisting_only(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::VariableDeclaration(declaration) => bare_var(declaration),
        Statement::FunctionDeclaration(_)
        | Statement::ImportDeclaration(_)
        | Statement::EmptyStatement(_) => true,
        Statement::ExportNamedDeclaration(_) => true,
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::FunctionDeclaration(_) => true,
            Declaration::VariableDeclaration(declaration) => bare_var(declaration),
            _ => false,
        },
        Statement::ExportDefaultDeclaration(export) => matches!(
            export.declaration,
            ExportDefaultDeclarationKind::FunctionDeclaration(_)
        ),
        _ => false,
    }
}

pub(super) fn top_function<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k Function<'a>> {
    match statement {
        Statement::FunctionDeclaration(function) => Some(function),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::FunctionDeclaration(function) => Some(function),
            _ => None,
        },
        Statement::ExportDefaultDeclaration(export) => match &export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => Some(function),
            _ => None,
        },
        _ => None,
    }
}

fn calls(statement: &Statement<'_>, scoping: &Scoping, init: SymbolId) -> bool {
    let Statement::ExpressionStatement(statement) = statement else {
        return false;
    };
    let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
        return false;
    };
    let Expression::Identifier(callee) = call.callee.without_parentheses() else {
        return false;
    };
    !call.optional && call.arguments.is_empty() && resolved_symbol(callee, scoping) == Some(init)
}

fn starts_with_call(statement: &Statement<'_>, scoping: &Scoping, init: SymbolId) -> bool {
    top_function(statement)
        .and_then(|function| function.body.as_ref())
        .and_then(|body| body.statements.first())
        .is_some_and(|first| calls(first, scoping, init))
}

struct Sites {
    call: usize,
    guarded: Vec<usize>,
}

fn sites(program: &Program<'_>, scoping: &Scoping, init: SymbolId) -> Option<Sites> {
    let mut top = program
        .body
        .iter()
        .enumerate()
        .filter(|(_, statement)| calls(statement, scoping, init))
        .map(|(index, _)| index);
    let call = top.next()?;
    if top.next().is_some() {
        return None;
    }
    let guarded: Vec<usize> = program
        .body
        .iter()
        .enumerate()
        .filter(|(_, statement)| starts_with_call(statement, scoping, init))
        .map(|(index, _)| index)
        .collect();
    let references = scoping.get_resolved_reference_ids(init).len();
    (references == guarded.len() + 1).then_some(Sites { call, guarded })
}

fn declared_bare(program: &Program<'_>, scoping: &Scoping, flag: SymbolId) -> bool {
    program.body.iter().any(|statement| {
        matches!(statement, Statement::VariableDeclaration(declaration)
        if bare_var(declaration) && declaration.declarations.iter().any(|declarator| {
            declarator.id.get_binding_identifier().and_then(|id| id.symbol_id.get()) == Some(flag)
        }))
    }) && scoping.symbol_redeclarations(flag).is_empty()
}

struct Portable {
    nested: u32,
    portable: bool,
}

impl<'a> Visit<'a> for Portable {
    fn visit_function(&mut self, _it: &Function<'a>, _flags: ScopeFlags) {}

    fn visit_class(&mut self, _it: &Class<'a>) {
        self.portable = false;
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.nested += 1;
        walk::walk_arrow_function_expression(self, it);
        self.nested -= 1;
    }

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        self.portable &= self.nested > 0;
        walk::walk_return_statement(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.portable &= it.name != ARGUMENTS;
    }

    fn visit_new_target(&mut self, _it: &NewTarget) {
        self.portable = false;
    }
}

fn portable(body: &[Statement<'_>]) -> bool {
    let mut check = Portable {
        nested: 0,
        portable: true,
    };
    for statement in body {
        check.visit_statement(statement);
    }
    check.portable
}

fn candidate(
    program: &Program<'_>,
    scoping: &Scoping,
    index: usize,
    function: &Function<'_>,
) -> Option<Init> {
    let guard = guard(function)?;
    let init = function.id.as_ref()?.symbol_id.get()?;
    let flag = resolved_symbol(guard.flag, scoping)?;
    let root = scoping.root_scope_id();
    let scope = function.scope_id.get()?;
    let owned = scoping.symbol_scope_id(init) == root
        && scoping.symbol_redeclarations(init).is_empty()
        && scoping.symbol_scope_id(flag) == root
        && scoping.get_resolved_reference_ids(flag).len() == 2
        && declared_bare(program, scoping, flag)
        && scoping.get_bindings(scope).is_empty()
        && portable(guard.body);
    if !owned {
        return None;
    }
    let sites = sites(program, scoping, init)?;
    let prefix = program.body[..sites.call]
        .iter()
        .enumerate()
        .all(|(at, statement)| at == index || hoisting_only(statement));
    prefix.then_some(Init {
        function: index,
        call: sites.call,
        flag,
        block: guard.block,
        guarded: sites.guarded,
    })
}

pub(super) fn find(program: &Program<'_>, scoping: &Scoping) -> Option<Init> {
    if !program.source_type.is_module() || !program.body.iter().all(builtin_request) {
        return None;
    }
    program
        .body
        .iter()
        .enumerate()
        .find_map(|(index, statement)| match statement {
            Statement::FunctionDeclaration(function) => {
                candidate(program, scoping, index, function)
            }
            _ => None,
        })
}
