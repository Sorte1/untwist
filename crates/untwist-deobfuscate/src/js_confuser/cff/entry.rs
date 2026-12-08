use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use super::super::refs::Refs;
use super::super::resolution::Spans;
use super::build::{Context, Plan, Syms, Wrap};
use super::lifted::lifted_main;
use super::shape::{main, string_key, Helpers, Main};
use super::structure::structure;
use super::value::{sets_flag, symbol_of};
use super::walk::Walker;

struct WrapperShape {
    span: Span,
    rest: String,
    rest_symbol: SymbolId,
    vector: Vec<f64>,
    fresh: String,
}

struct Scan<'s> {
    pub(super) scoping: &'s Scoping,
    main: SymbolId,
    scope: SymbolId,
    runtime: SymbolId,
    pub(super) helpers: &'s Helpers,
    found: Vec<WrapperShape>,
}

fn entry_vector(array: &Expression<'_>, helpers: &Helpers, scoping: &Scoping) -> Option<Vec<f64>> {
    let Expression::ArrayExpression(array) = array.without_parentheses() else {
        return None;
    };
    let mut out = Vec::new();
    for element in &array.elements {
        match element {
            ArrayExpressionElement::SpreadElement(spread) => {
                let Expression::CallExpression(call) = &spread.argument else {
                    return None;
                };
                if helpers.slice.is_none() || symbol_of(&call.callee, scoping) != helpers.slice {
                    return None;
                }
                let bounds: Vec<f64> = call
                    .arguments
                    .iter()
                    .map(|a| match a.as_expression()? {
                        Expression::NumericLiteral(n) => Some(n.value),
                        _ => None,
                    })
                    .collect::<Option<_>>()?;
                let [start, end] = bounds.as_slice() else {
                    return None;
                };
                let whole = |v: f64| v.fract() == 0.0 && v >= 0.0;
                if !whole(*start) || !whole(*end) || start > end {
                    return None;
                }
                out.extend_from_slice(helpers.sequence.get(*start as usize..*end as usize)?);
            }
            other => {
                let value = match other.as_expression()? {
                    Expression::NumericLiteral(n) => n.value,
                    Expression::UnaryExpression(u)
                        if u.operator == oxc_syntax::operator::UnaryOperator::UnaryNegation =>
                    {
                        match &u.argument {
                            Expression::NumericLiteral(n) => -n.value,
                            _ => return None,
                        }
                    }
                    _ => return None,
                };
                out.push(value);
            }
        }
    }
    Some(out)
}

fn fresh_scope(object: &Expression<'_>, scope: SymbolId, scoping: &Scoping) -> Option<String> {
    let Expression::ObjectExpression(object) = object else {
        return None;
    };
    let mut fresh = None;
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(p) = property else {
            return None;
        };
        if p.kind != PropertyKind::Init || p.method {
            return None;
        }
        let key = string_key(&p.key, p.computed)?;
        match &p.value {
            Expression::ObjectExpression(o) if o.properties.is_empty() => {
                if fresh.replace(key).is_some() {
                    return None;
                }
            }
            value => {
                let passed = match value.without_parentheses() {
                    Expression::StaticMemberExpression(m) => {
                        symbol_of(&m.object, scoping) == Some(scope)
                            && m.property.name.as_str() == key
                    }
                    Expression::ComputedMemberExpression(m) => {
                        symbol_of(&m.object, scoping) == Some(scope)
                            && matches!(&m.expression, Expression::StringLiteral(s) if s.value.as_str() == Some(key.as_str()))
                    }
                    _ => false,
                };
                if !passed {
                    return None;
                }
            }
        }
    }
    fresh
}

impl Scan<'_> {
    fn wrapper(&self, function: &Function<'_>) -> Option<WrapperShape> {
        let rest = function.params.rest.as_ref()?;
        let BindingPattern::BindingIdentifier(rest_id) = &rest.rest.argument else {
            return None;
        };
        if !function.params.items.is_empty()
            || function.r#async
            || function.generator
            || function.id.is_some()
        {
            return None;
        }
        let body = function.body.as_ref()?;
        let [Statement::ReturnStatement(ret)] = body.statements.as_slice() else {
            return None;
        };
        let Some(Expression::CallExpression(call)) = &ret.argument else {
            return None;
        };
        if symbol_of(&call.callee, self.scoping) != Some(self.main) || !body.directives.is_empty() {
            return None;
        }
        let rest_symbol = rest_id.symbol_id.get()?;
        let [Argument::ArrayExpression(_), object, runtime, passed] = call.arguments.as_slice()
        else {
            return None;
        };
        let runtime_ok = runtime
            .as_expression()
            .and_then(|e| symbol_of(e, self.scoping))
            == Some(self.runtime);
        let passed_ok = passed
            .as_expression()
            .and_then(|e| symbol_of(e, self.scoping))
            == Some(rest_symbol);
        if !runtime_ok || !passed_ok {
            return None;
        }
        let array = call.arguments[0].as_expression()?;
        Some(WrapperShape {
            span: function.span,
            rest: rest_id.name.to_string(),
            rest_symbol,
            vector: entry_vector(array, self.helpers, self.scoping)?,
            fresh: fresh_scope(object.as_expression()?, self.scope, self.scoping)?,
        })
    }
}

impl<'a> VisitJs<'a> for Scan<'_> {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if !it.is_declaration() {
            if let Some(found) = self.wrapper(it) {
                self.found.push(found);
                return;
            }
        }
        walk_js::walk_function(self, it, flags);
    }
}

struct Entry {
    pub(super) spans: Vec<Span>,
    vector: Vec<f64>,
    context: Context,
    extra: Vec<SymbolId>,
}

fn call_of<'k, 'a>(
    expr: &'k Expression<'a>,
    main: SymbolId,
    scoping: &Scoping,
) -> Option<&'k Expression<'a>> {
    let Expression::CallExpression(call) = expr.without_parentheses() else {
        return None;
    };
    if symbol_of(&call.callee, scoping) != Some(main) || call.optional {
        return None;
    }
    match call.arguments.as_slice() {
        [Argument::ArrayExpression(_)] => call.arguments[0].as_expression(),
        _ => None,
    }
}

fn bare_var<'k, 'a>(
    statement: &'k Statement<'a>,
) -> Option<(SymbolId, Option<&'k Expression<'a>>)> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    let BindingPattern::BindingIdentifier(id) = &declarator.id else {
        return None;
    };
    (declaration.kind == VariableDeclarationKind::Var)
        .then_some((id.symbol_id.get()?, declarator.init.as_ref()))
}

fn declarators<'k, 'a>(
    statement: &'k Statement<'a>,
) -> Option<Vec<(SymbolId, Option<&'k Expression<'a>>)>> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    if declaration.kind != VariableDeclarationKind::Var {
        return None;
    }
    declaration
        .declarations
        .iter()
        .map(|declarator| match &declarator.id {
            BindingPattern::BindingIdentifier(id) => {
                Some((id.symbol_id.get()?, declarator.init.as_ref()))
            }
            _ => None,
        })
        .collect()
}

fn entry_head<'k, 'a>(
    rest: &'k [Statement<'a>],
) -> Option<(SymbolId, SymbolId, &'k Expression<'a>, &'k IfStatement<'a>)> {
    match rest {
        [flag_statement, result_statement, Statement::IfStatement(check)] => {
            let (flag, None) = bare_var(flag_statement)? else {
                return None;
            };
            let (result, Some(init)) = bare_var(result_statement)? else {
                return None;
            };
            Some((flag, result, init, check))
        }
        [both, Statement::IfStatement(check)] => match declarators(both)?.as_slice() {
            [(flag, None), (result, Some(init))] => Some((*flag, *result, *init, check)),
            _ => None,
        },
        _ => None,
    }
}

fn function_entry(
    rest: &[Statement<'_>],
    main: SymbolId,
    helpers: &Helpers,
    scoping: &Scoping,
) -> Option<Entry> {
    let (flag, result, init, check) = entry_head(rest)?;
    let entry = entry_from(flag, result, init, check, (main, helpers, scoping))?;
    Some(Entry {
        spans: rest.iter().map(GetSpan::span).collect(),
        ..entry
    })
}

fn entry_from(
    flag: SymbolId,
    result: SymbolId,
    init: &Expression<'_>,
    check: &IfStatement<'_>,
    (main, helpers, scoping): (SymbolId, &Helpers, &Scoping),
) -> Option<Entry> {
    let array = call_of(init, main, scoping)?;
    let returns = match &check.consequent {
        Statement::BlockStatement(block) => match block.body.as_slice() {
            [Statement::ReturnStatement(ret)] => ret.argument.as_ref(),
            _ => None,
        },
        Statement::ReturnStatement(ret) => ret.argument.as_ref(),
        _ => None,
    };
    let shaped = check.alternate.is_none()
        && symbol_of(&check.test, scoping) == Some(flag)
        && returns.and_then(|r| symbol_of(r, scoping)) == Some(result);
    shaped.then(|| Entry {
        spans: Vec::new(),
        vector: entry_vector(array, helpers, scoping).unwrap_or_default(),
        context: Context::Function(flag),
        extra: vec![flag, result],
    })
}

fn assigned<'k, 'a>(
    statement: &'k Statement<'a>,
    scoping: &Scoping,
) -> Option<(SymbolId, &'k Expression<'a>)> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = &statement.expression else {
        return None;
    };
    let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
        return None;
    };
    let symbol = scoping.get_reference(id.reference_id.get()?).symbol_id()?;
    (assign.operator == oxc_syntax::operator::AssignmentOperator::Assign)
        .then_some((symbol, &assign.right))
}

fn initialised<'k, 'a>(
    statement: &'k Statement<'a>,
    scoping: &Scoping,
) -> Option<(SymbolId, &'k Expression<'a>)> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return assigned(statement, scoping);
    };
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    match (&declarator.id, &declarator.init) {
        (BindingPattern::BindingIdentifier(id), Some(init)) => Some((id.symbol_id.get()?, init)),
        _ => None,
    }
}

fn inner_statements<'k, 'a>(statement: &'k Statement<'a>) -> Vec<&'k Statement<'a>> {
    match statement {
        Statement::BlockStatement(block) => block.body.iter().collect(),
        Statement::IfStatement(it) => std::iter::once(&it.consequent)
            .chain(it.alternate.as_ref())
            .collect(),
        Statement::ForStatement(it) => vec![&it.body],
        Statement::ForInStatement(it) => vec![&it.body],
        Statement::ForOfStatement(it) => vec![&it.body],
        Statement::WhileStatement(it) => vec![&it.body],
        Statement::DoWhileStatement(it) => vec![&it.body],
        Statement::LabeledStatement(it) => vec![&it.body],
        Statement::SwitchStatement(it) => it.cases.iter().flat_map(|c| &c.consequent).collect(),
        Statement::TryStatement(it) => it
            .block
            .body
            .iter()
            .chain(it.handler.iter().flat_map(|h| &h.body.body))
            .chain(it.finalizer.iter().flat_map(|f| &f.body))
            .collect(),
        _ => Vec::new(),
    }
}

fn flag_sets<'k, 'a>(
    statements: impl IntoIterator<Item = &'k Statement<'a>>,
    flag: SymbolId,
    scoping: &Scoping,
) -> usize
where
    'a: 'k,
{
    statements
        .into_iter()
        .map(|statement| match statement {
            Statement::ExpressionStatement(s) => {
                usize::from(sets_flag(&s.expression, flag, scoping))
            }
            Statement::ReturnStatement(r) => usize::from(
                r.argument
                    .as_ref()
                    .is_some_and(|a| sets_flag(a, flag, scoping)),
            ),
            other => flag_sets(inner_statements(other), flag, scoping),
        })
        .sum()
}

fn global_undefined(expr: &Expression<'_>, scoping: &Scoping) -> bool {
    let void_0 = matches!(
        super::super::refs::literal_value(expr),
        Some(untwist_eval::fold::Const::Undefined)
    );
    void_0
        || matches!(expr.without_parentheses(), Expression::Identifier(id)
            if id.name == "undefined"
                && id.reference_id.get().is_some_and(|r| scoping.get_reference(r).symbol_id().is_none()))
}

fn bare_pair(heads: &[Statement<'_>]) -> Option<Vec<SymbolId>> {
    let mut names = Vec::new();
    for head in heads {
        for (symbol, init) in declarators(head)? {
            if init.is_some() {
                return None;
            }
            names.push(symbol);
        }
    }
    (names.len() == 2).then_some(names)
}

fn moved_entry(
    statements: &[Statement<'_>],
    index: usize,
    main: SymbolId,
    (helpers, scoping): (&Helpers, &Scoping),
) -> Option<Entry> {
    let (heads, rest) = statements.split_at(index);
    let [_, reset, call, Statement::IfStatement(check)] = rest else {
        return None;
    };
    let declared = bare_pair(heads)?;
    let (flag, cleared) = assigned(reset, scoping)?;
    let (result, init) = assigned(call, scoping)?;
    if declared != [flag, result] || !global_undefined(cleared, scoping) {
        return None;
    }
    let entry = entry_from(flag, result, init, check, (main, helpers, scoping))?;
    let spans = heads.iter().map(GetSpan::span);
    Some(Entry {
        spans: spans
            .chain([reset.span(), call.span(), check.span])
            .collect(),
        ..entry
    })
}

fn program_entry(
    rest: &[Statement<'_>],
    main: SymbolId,
    helpers: &Helpers,
    scoping: &Scoping,
) -> Option<Entry> {
    let mut calls = rest
        .iter()
        .filter(|s| !matches!(s, Statement::FunctionDeclaration(_)));
    let (Some(statement), None) = (calls.next(), calls.next()) else {
        return None;
    };
    let call = match statement {
        Statement::ExpressionStatement(statement) => &statement.expression,
        Statement::ReturnStatement(statement) => statement.argument.as_ref()?,
        _ => return None,
    };
    let array = call_of(call, main, scoping)?;
    Some(Entry {
        spans: vec![statement.span()],
        vector: entry_vector(array, helpers, scoping)?,
        context: Context::Program,
        extra: Vec::new(),
    })
}

pub(super) struct Finder<'s> {
    pub(super) scoping: &'s Scoping,
    pub(super) spans: &'s Spans,
    pub(super) refs: &'s Refs<'s>,
    pub(super) helpers: &'s Helpers,
    pub(super) plans: Vec<Plan>,
    pub(super) mains: Vec<(Span, ScopeId)>,
    pub(super) notes: Vec<&'static str>,
    pub(super) extras: Vec<SymbolId>,
    pub(super) root: Span,
}

impl Finder<'_> {
    fn machine<'k, 'a>(&self, statement: &'k Statement<'a>) -> Option<Main<'k, 'a>> {
        match statement {
            Statement::FunctionDeclaration(function) => {
                main(function, self.scoping, self.helpers.sum)
            }
            other => lifted_main(other, self.scoping, self.helpers.sum),
        }
    }

    fn entry(
        &self,
        statements: &[Statement<'_>],
        (index, in_function): (usize, bool),
        found: &Main<'_, '_>,
    ) -> Option<Entry> {
        let rest = &statements[index + 1..];
        let (symbol, helpers, scoping) = (found.symbol, self.helpers, self.scoping);
        match (in_function, found.function.id.is_none()) {
            (true, true) => self.lifted_entry(rest, found),
            (false, true) => None,
            (true, false) if index == 0 => function_entry(rest, symbol, helpers, scoping),
            (true, false) if index <= 2 => {
                moved_entry(statements, index, symbol, (helpers, scoping))
            }
            (true, false) => None,
            (false, false) => program_entry(rest, symbol, helpers, scoping),
        }
    }

    fn lifted_entry(&self, rest: &[Statement<'_>], found: &Main<'_, '_>) -> Option<Entry> {
        let [reset, call, Statement::IfStatement(check)] = rest else {
            return None;
        };
        let (flag, cleared) = initialised(reset, self.scoping)?;
        let (result, init) = initialised(call, self.scoping)?;
        if !global_undefined(cleared, self.scoping) {
            return None;
        }
        let helpers = self.helpers;
        let entry = entry_from(
            flag,
            result,
            init,
            check,
            (found.symbol, helpers, self.scoping),
        )?;
        let sets = found
            .cases
            .iter()
            .map(|case| flag_sets(&case.consequent, flag, self.scoping))
            .sum::<usize>();
        let written =
            |s: &Statement<'_>| usize::from(!matches!(s, Statement::VariableDeclaration(_)));
        let only_entry = self.reads_writes(flag) == (1, written(reset) + sets)
            && self.reads_writes(result) == (1, written(call));
        only_entry.then(|| Entry {
            spans: vec![reset.span(), call.span(), check.span],
            ..entry
        })
    }

    fn wrappers(&self, found: &Main<'_, '_>) -> Vec<WrapperShape> {
        let mut scan = Scan {
            scoping: self.scoping,
            main: found.symbol,
            scope: found.scope,
            runtime: found.runtime,
            helpers: self.helpers,
            found: Vec::new(),
        };
        if let Some(body) = &found.function.body {
            scan.visit_function_body(body);
        }
        scan.found
    }

    fn reads_writes(&self, symbol: SymbolId) -> (usize, usize) {
        let refs = self.refs.of(symbol);
        let writes = refs.iter().filter(|r| r.write).count();
        (refs.len() - writes, writes)
    }

    fn consider(&mut self, statements: &[Statement<'_>], body: Span, in_function: bool) {
        for (index, statement) in statements.iter().enumerate() {
            let Some(found) = self.machine(statement) else {
                continue;
            };
            let Some(scope) = found.function.scope_id.get() else {
                continue;
            };
            self.mains.push((statement.span(), scope));
            let entry = self.entry(statements, (index, in_function), &found);
            let Some(entry) = entry.filter(|e| !e.vector.is_empty()) else {
                self.notes
                    .push("its entry is not the js-confuser call form");
                continue;
            };
            match self.plan(&found, statement.span(), body, entry) {
                Ok(plan) => self.plans.push(plan),
                Err(reason) => self.notes.push(reason),
            }
        }
    }

    fn plan(
        &mut self,
        found: &Main<'_, '_>,
        statement: Span,
        body: Span,
        entry: Entry,
    ) -> Result<Plan, &'static str> {
        let shapes = self.wrappers(found);
        let refs = self.refs.of(found.symbol);
        let writes = refs.iter().filter(|r| r.write).count();
        let stable = self.refs.declared_once(found.symbol, self.scoping)
            && writes == usize::from(found.assigned);
        if refs.len() - writes != shapes.len() + 1 || !stable {
            return Err(
                "its main function is used other than through its entry and function wrappers",
            );
        }
        let mut walker = Walker::new(
            found,
            (self.scoping, self.spans),
            (self.helpers.sum, &self.helpers.noops),
        );
        walker.flag = match entry.context {
            Context::Function(flag) => Some(flag),
            Context::Program => None,
        };
        let graph = walker
            .graph(entry.vector)
            .ok_or("a state of its machine could not be stepped")?;
        let out =
            structure(&graph).ok_or("its recovered blocks do not form nested if statements")?;
        let mut wrappers = FxHashMap::default();
        walker.wrapped = true;
        for shape in shapes {
            let graph = walker
                .graph(shape.vector)
                .ok_or("a state of a flattened function could not be stepped")?;
            let wrapped = structure(&graph).ok_or("a flattened function's blocks do not nest")?;
            self.extras.push(shape.rest_symbol);
            wrappers.insert(
                shape.span,
                Wrap {
                    rest: shape.rest,
                    rest_symbol: shape.rest_symbol,
                    fresh: shape.fresh,
                    out: wrapped,
                },
            );
        }
        if !walker.nested_reads.iter().all(|i| walker.invariant(*i)) {
            return Err("a nested function reads a state that changes");
        }
        self.extras.extend(entry.extra.iter().copied());
        Ok(Plan {
            scope: found
                .function
                .scope_id
                .get()
                .ok_or("its main function has no scope")?,
            body,
            main_statement: statement,
            entry: entry.spans,
            context: entry.context,
            roots: found.roots.clone(),
            out,
            wrappers,
            block_functions: walker.block_functions,
            vectors: walker.vectors,
            syms: Syms {
                main: found.symbol,
                states: found.states,
                scope: found.scope,
                runtime: found.runtime,
                arg: found.arg,
                sum: self.helpers.sum,
                slice: self.helpers.slice,
                xor: self.helpers.xor,
                entry: entry.extra,
                noops: self.helpers.noops.iter().copied().collect(),
            },
        })
    }
}

impl<'a> VisitJs<'a> for Finder<'_> {
    fn visit_program(&mut self, it: &Program<'a>) {
        self.consider(&it.body, it.span, false);
        walk_js::walk_program(self, it);
    }

    fn visit_function_body(&mut self, it: &FunctionBody<'a>) {
        self.consider(&it.statements, it.span, it.span != self.root);
        walk_js::walk_function_body(self, it);
    }
}
