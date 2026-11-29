use oxc_allocator::{Allocator, Box as ABox, GetAllocator, Vec as AVec};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk_js, walk_mut, VisitJs, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::edit::StmtEdits;
use untwist_core::pass::Cx;
use untwist_core::semantic::hoist_blockers;

const ANONYMOUS: &str = "anonymous";
const ARGUMENTS: &str = "arguments";
const AWAIT: &str = "await";
const EVAL: &str = "eval";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellRefusal {
    RepeatedParameter,
    ParameterDeclared,
    ReadsReceiver,
    Returns,
    UsesAwait,
    ReferencesAnonymous,
}

impl ShellRefusal {
    pub fn reason(self) -> &'static str {
        match self {
            Self::RepeatedParameter => "a parameter name is repeated",
            Self::ParameterDeclared => {
                "a parameter name is declared again by a function, class, let or const in its body"
            }
            Self::ReadsReceiver => {
                "its own level reads this, arguments, new.target, super or import.meta"
            }
            Self::Returns => "its own level returns",
            Self::UsesAwait => "its own level uses the identifier await",
            Self::ReferencesAnonymous => "its body references its own name, anonymous",
        }
    }
}

#[derive(Debug)]
pub enum ShellStrip {
    Absent,
    Kept {
        span: Span,
        reason: ShellRefusal,
    },
    Stripped {
        hoisted: Vec<String>,
        dropped: Vec<String>,
    },
}

fn directive_text<'a>(statement: &Statement<'a>) -> Option<&'a str> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::StringLiteral(literal) = &statement.expression else {
        return None;
    };
    if literal.value.has_lone_surrogate() {
        return None;
    }
    let raw = literal.raw.as_ref()?.as_str();
    let quote = raw.chars().next()?;
    if (quote != '"' && quote != '\'') || raw.len() < 2 || !raw.ends_with(quote) {
        return None;
    }
    let inner = &raw[1..raw.len() - 1];
    (!inner.contains('\\') && !inner.contains(quote)).then_some(inner)
}

fn take_directive<'a>(
    statement: &mut Statement<'a>,
    builder: &AstBuilder<'a>,
) -> Option<Directive<'a>> {
    let text = directive_text(statement)?;
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let span = statement.span;
    let placeholder = Expression::new_null_literal(span, builder);
    match std::mem::replace(&mut statement.expression, placeholder) {
        Expression::StringLiteral(literal) => {
            Some(Directive::new(span, literal.unbox(), text, builder))
        }
        restored => {
            statement.expression = restored;
            None
        }
    }
}

fn promote<'a>(
    directives: &mut AVec<'a, Directive<'a>>,
    statements: &mut AVec<'a, Statement<'a>>,
    builder: &AstBuilder<'a>,
) {
    let mut promoted = 0usize;
    for statement in statements.iter_mut() {
        let Some(directive) = take_directive(statement, builder) else {
            break;
        };
        directives.push(directive);
        promoted += 1;
    }
    if promoted == 0 {
        return;
    }
    let taken: Vec<Statement<'a>> = statements.drain(..).collect();
    statements.extend(taken.into_iter().skip(promoted));
}

struct Heads {
    removed: FxHashSet<Span>,
    found: FxHashSet<Span>,
}

impl Heads {
    fn record(&mut self, container: Span, statements: &[Statement<'_>]) {
        if statements
            .first()
            .is_some_and(|statement| self.removed.contains(&statement.span()))
        {
            self.found.insert(container);
        }
    }
}

impl<'a> VisitJs<'a> for Heads {
    fn visit_program(&mut self, it: &Program<'a>) {
        self.record(it.span, &it.body);
        walk_js::walk_program(self, it);
    }

    fn visit_function_body(&mut self, it: &FunctionBody<'a>) {
        self.record(it.span, &it.statements);
        walk_js::walk_function_body(self, it);
    }
}

struct Restore<'a, 'b> {
    heads: &'b FxHashSet<Span>,
    builder: &'b AstBuilder<'a>,
}

const USE_STRICT: &str = "use strict";

fn simple_parameters(params: &FormalParameters<'_>) -> bool {
    params.rest.is_none()
        && params.items.iter().all(|param| {
            param.initializer.is_none()
                && matches!(param.pattern, BindingPattern::BindingIdentifier(_))
        })
}

fn asks_strict(statements: &[Statement<'_>]) -> bool {
    statements
        .iter()
        .map_while(directive_text)
        .any(|text| text == USE_STRICT)
}

#[derive(Default)]
struct WithScan {
    found: bool,
}

impl<'a> untwist_core::visit_js::VisitJs<'a> for WithScan {
    untwist_core::hooks!(visit_with_statement);

    fn visit_with_statement(&mut self, _it: &WithStatement<'a>) {
        self.found = true;
    }
}

fn holds_with(statements: &[Statement<'_>]) -> bool {
    let mut scan = WithScan::default();
    for statement in statements {
        untwist_core::visit_js::VisitJs::visit_statement(&mut scan, statement);
        if scan.found {
            return true;
        }
    }
    false
}

fn strict_allowed(params: Option<&FormalParameters<'_>>, statements: &[Statement<'_>]) -> bool {
    !asks_strict(statements) || (params.is_none_or(simple_parameters) && !holds_with(statements))
}

impl<'a> Restore<'a, '_> {
    fn restore_body(&self, params: &FormalParameters<'a>, body: &mut FunctionBody<'a>) {
        if self.heads.contains(&body.span) && strict_allowed(Some(params), &body.statements) {
            promote(&mut body.directives, &mut body.statements, self.builder);
        }
    }
}

impl<'a> VisitMut<'a> for Restore<'a, '_> {
    fn visit_program(&mut self, it: &mut Program<'a>) {
        if self.heads.contains(&it.span) && strict_allowed(None, &it.body) {
            promote(&mut it.directives, &mut it.body, self.builder);
        }
        walk_mut::walk_program(self, it);
    }

    fn visit_function(&mut self, it: &mut Function<'a>, flags: ScopeFlags) {
        if let Some(body) = it.body.as_mut() {
            self.restore_body(&it.params, body);
        }
        walk_mut::walk_function(self, it, flags);
    }

    fn visit_arrow_function_expression(&mut self, it: &mut ArrowFunctionExpression<'a>) {
        if let ArrowFunctionBody::FunctionBody(body) = &mut it.body {
            self.restore_body(&it.params, body);
        }
        walk_mut::walk_arrow_function_expression(self, it);
    }
}

fn emptied_heads(program: &Program<'_>, spans: &[Span]) -> FxHashSet<Span> {
    let mut heads = Heads {
        removed: spans.iter().copied().collect(),
        found: FxHashSet::default(),
    };
    heads.visit_program(program);
    heads.found
}

pub fn removes_what_an_eval_reads(scoping: &Scoping, spans: &[Span]) -> bool {
    scoping.symbol_ids().any(|symbol| {
        let declared = scoping.symbol_span(symbol);
        scoping
            .scope_flags(scoping.symbol_scope_id(symbol))
            .contains_direct_eval()
            && spans
                .iter()
                .any(|span| span.start <= declared.start && declared.end <= span.end)
    })
}

pub fn removes_hoist_blocker(scoping: &Scoping, spans: &[Span]) -> bool {
    hoist_blockers(scoping).into_iter().any(|blocker| {
        let declared = scoping.symbol_span(blocker);
        spans
            .iter()
            .any(|span| span.start <= declared.start && declared.end <= span.end)
    })
}

pub fn remove_protection_statements<'a>(
    program: &mut Program<'a>,
    spans: &[Span],
    cx: &mut Cx<'a, '_>,
) -> Result<(usize, usize), Span> {
    let mut removals = StmtEdits::new();
    for span in spans {
        if !removals.remove(*span) {
            return Err(*span);
        }
    }
    let wanted = removals.len();
    if cx.opts.extended && !cx.opts.unsafe_transforms {
        let applied = removals.apply(program, cx.allocator(), cx.scoping_mut());
        return Ok((wanted, applied));
    }
    let heads = emptied_heads(program, spans);
    let applied = removals.apply(program, cx.allocator(), cx.scoping_mut());
    let mut restore = Restore {
        heads: &heads,
        builder: cx.ast(),
    };
    restore.visit_program(program);
    Ok((wanted, applied))
}

fn shell_function<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k Function<'a>> {
    match statement {
        Statement::FunctionDeclaration(function) => Some(function),
        Statement::ExpressionStatement(statement) => {
            match statement.expression.without_parentheses() {
                Expression::FunctionExpression(function) => Some(function),
                _ => None,
            }
        }
        _ => None,
    }
}

fn shell_parts<'k, 'a>(
    program: &'k Program<'a>,
) -> Option<(&'k Function<'a>, &'k FunctionBody<'a>)> {
    let [statement] = program.body.as_slice() else {
        return None;
    };
    let function = shell_function(statement)?;
    if function.id.as_ref()?.name != ANONYMOUS
        || function.params.rest.is_some()
        || function.r#async
        || function.generator
    {
        return None;
    }
    let plain = function.params.items.iter().all(|param| {
        param.initializer.is_none() && matches!(param.pattern, BindingPattern::BindingIdentifier(_))
    });
    if !plain {
        return None;
    }
    Some((function, function.body.as_deref()?))
}

fn parameter_names<'k>(function: &'k Function<'_>) -> Vec<&'k str> {
    function
        .params
        .items
        .iter()
        .filter_map(|param| match &param.pattern {
            BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
            _ => None,
        })
        .collect()
}

fn has_repeated_name(names: &[&str]) -> bool {
    let mut seen = FxHashSet::default();
    names.iter().any(|name| !seen.insert(*name))
}

#[derive(Default)]
struct OwnLevel<'p> {
    parameters: &'p [&'p str],
    returns: bool,
    reads_receiver: bool,
    uses_await: bool,
    declares_parameter: bool,
}

impl<'a> untwist_core::visit_js::VisitJs<'a> for OwnLevel<'_> {
    untwist_core::hooks!(
        visit_function,
        visit_arrow_function_expression,
        visit_return_statement,
        visit_this_expression,
        visit_super,
        visit_new_target,
        visit_import_meta,
        visit_identifier_reference,
        visit_binding_identifier
    );

    fn visit_function(&mut self, it: &Function<'a>, _flags: ScopeFlags) {
        if it.r#type != FunctionType::FunctionDeclaration {
            return;
        }
        if it
            .id
            .as_ref()
            .is_some_and(|id| self.parameters.contains(&id.name.as_str()))
        {
            self.declares_parameter = true;
        }
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        let returns_before = self.returns;
        untwist_core::visit_js::walk_js::walk_arrow_function_expression(self, it);
        self.returns = returns_before;
    }

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        self.returns = true;
        untwist_core::visit_js::walk_js::walk_return_statement(self, it);
    }

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        self.reads_receiver = true;
    }

    fn visit_super(&mut self, _it: &Super) {
        self.reads_receiver = true;
    }

    fn visit_new_target(&mut self, _it: &NewTarget) {
        self.reads_receiver = true;
    }

    fn visit_import_meta(&mut self, _it: &ImportMeta) {
        self.reads_receiver = true;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if it.name == ARGUMENTS {
            self.reads_receiver = true;
        }
        if it.name == AWAIT {
            self.uses_await = true;
        }
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if it.name == AWAIT {
            self.uses_await = true;
        }
    }
}

fn scan_own_level<'p>(body: &FunctionBody<'_>, parameters: &'p [&'p str]) -> OwnLevel<'p> {
    let mut scan = OwnLevel {
        parameters,
        ..OwnLevel::default()
    };
    for statement in &body.statements {
        untwist_core::visit_js::VisitJs::visit_statement(&mut scan, statement);
    }
    scan
}

#[derive(Default)]
struct NamesShell {
    found: bool,
}

impl<'a> untwist_core::visit_js::VisitJs<'a> for NamesShell {
    untwist_core::hooks!(visit_identifier_reference);

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if it.name == ANONYMOUS {
            self.found = true;
        }
    }
}

fn references_anonymous(body: &FunctionBody<'_>) -> bool {
    let mut scan = NamesShell::default();
    for statement in &body.statements {
        untwist_core::visit_js::VisitJs::visit_statement(&mut scan, statement);
        if scan.found {
            return true;
        }
    }
    false
}

fn declares_lexically(statement: &Statement<'_>, name: &str) -> bool {
    match statement {
        Statement::ClassDeclaration(class) => class.id.as_ref().is_some_and(|id| id.name == name),
        Statement::VariableDeclaration(declaration) => {
            declaration.kind != VariableDeclarationKind::Var
                && declaration.declarations.iter().any(|declarator| {
                    declarator
                        .id
                        .get_binding_identifiers()
                        .iter()
                        .any(|id| id.name == name)
                })
        }
        _ => false,
    }
}

fn parameter_declared_again(
    body: &FunctionBody<'_>,
    parameters: &[&str],
    scan: &OwnLevel<'_>,
) -> bool {
    scan.declares_parameter
        || parameters.iter().any(|name| {
            body.statements
                .iter()
                .any(|statement| declares_lexically(statement, name))
        })
}

fn shell_refusal(function: &Function<'_>, body: &FunctionBody<'_>) -> Option<ShellRefusal> {
    let parameters = parameter_names(function);
    if has_repeated_name(&parameters) {
        return Some(ShellRefusal::RepeatedParameter);
    }
    let scan = scan_own_level(body, &parameters);
    if parameter_declared_again(body, &parameters, &scan) {
        return Some(ShellRefusal::ParameterDeclared);
    }
    if scan.reads_receiver {
        return Some(ShellRefusal::ReadsReceiver);
    }
    if scan.returns {
        return Some(ShellRefusal::Returns);
    }
    if scan.uses_await || parameters.contains(&AWAIT) {
        return Some(ShellRefusal::UsesAwait);
    }
    if references_anonymous(body) {
        return Some(ShellRefusal::ReferencesAnonymous);
    }
    None
}

fn restore_statement<'a>(
    program: &mut Program<'a>,
    span: Span,
    expression: Expression<'a>,
    alloc: &'a Allocator,
) {
    let builder = AstBuilder::new(alloc);
    let restored = ExpressionStatement::new(span, expression, &builder);
    program
        .body
        .push(Statement::ExpressionStatement(ABox::new_in(
            restored, &alloc,
        )));
}

#[derive(Default)]
struct ReadNames<'a> {
    names: FxHashSet<&'a str>,
    calls_eval: bool,
}

impl<'a> untwist_core::visit_js::VisitJs<'a> for ReadNames<'a> {
    untwist_core::hooks!(visit_identifier_reference, visit_call_expression);

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.names.insert(it.name.as_str());
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if matches!(it.callee.without_parentheses(), Expression::Identifier(id) if id.name == EVAL)
        {
            self.calls_eval = true;
        }
        untwist_core::visit_js::walk_js::walk_call_expression(self, it);
    }
}

fn read_names<'a>(body: &FunctionBody<'a>) -> ReadNames<'a> {
    let mut scan = ReadNames::default();
    for statement in &body.statements {
        untwist_core::visit_js::VisitJs::visit_statement(&mut scan, statement);
    }
    scan
}

struct Hoisted<'a> {
    declaration: Option<Statement<'a>>,
    hoisted: Vec<String>,
    dropped: Vec<String>,
}

fn hoisted_parameters<'a>(
    params: FormalParameters<'a>,
    read: &ReadNames<'_>,
    alloc: &'a Allocator,
) -> Hoisted<'a> {
    let builder = AstBuilder::new(alloc);
    let keeps_all = read.calls_eval;
    let mut hoisted = Vec::new();
    let mut dropped = Vec::new();
    let mut declarators = AVec::new_in(&builder);
    for param in params.items {
        let BindingPattern::BindingIdentifier(id) = &param.pattern else {
            continue;
        };
        let name = id.name.to_string();
        if !keeps_all && !read.names.contains(name.as_str()) {
            dropped.push(name);
            continue;
        }
        hoisted.push(name);
        declarators.push(VariableDeclarator::new(
            param.span,
            param.pattern,
            None,
            None,
            false,
            &builder,
        ));
    }
    let declaration = (!declarators.is_empty()).then(|| {
        Statement::new_variable_declaration(
            params.span,
            VariableDeclarationKind::Var,
            declarators,
            false,
            &builder,
        )
    });
    Hoisted {
        declaration,
        hoisted,
        dropped,
    }
}

fn take_shell<'a>(program: &mut Program<'a>, alloc: &'a Allocator) -> Option<(Span, Function<'a>)> {
    let statement = match program.body.pop() {
        Some(Statement::FunctionDeclaration(function)) => {
            let function = function.unbox();
            return Some((function.span, function));
        }
        Some(Statement::ExpressionStatement(statement)) => statement.unbox(),
        Some(other) => {
            program.body.push(other);
            return None;
        }
        None => return None,
    };
    match statement.expression {
        Expression::FunctionExpression(function) => Some((statement.span, function.unbox())),
        other => {
            restore_statement(program, statement.span, other, alloc);
            None
        }
    }
}

pub fn strip_anonymous_shell<'a>(program: &mut Program<'a>, alloc: &'a Allocator) -> ShellStrip {
    let refused = match shell_parts(program) {
        None => return ShellStrip::Absent,
        Some((function, body)) => {
            shell_refusal(function, body).map(|reason| (function.span, reason))
        }
    };
    if let Some((span, reason)) = refused {
        return ShellStrip::Kept { span, reason };
    }
    let Some((span, mut function)) = take_shell(program, alloc) else {
        return ShellStrip::Absent;
    };
    let Some(body) = function.body.take() else {
        let shell = Expression::FunctionExpression(ABox::new_in(function, &alloc));
        restore_statement(program, span, shell, alloc);
        return ShellStrip::Absent;
    };
    let body = body.unbox();
    let read = read_names(&body);
    let parameters = hoisted_parameters(function.params.unbox(), &read, alloc);
    program.body = body.statements;
    program.directives = body.directives;
    if let Some(declaration) = parameters.declaration {
        program.body.insert(0, declaration);
    }
    ShellStrip::Stripped {
        hoisted: parameters.hoisted,
        dropped: parameters.dropped,
    }
}
