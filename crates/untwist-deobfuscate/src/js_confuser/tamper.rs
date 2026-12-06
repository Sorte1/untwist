use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::symbol::SymbolId;
use untwist_core::pass::Cx;
use untwist_core::semantic::builtins::Reliance;

use oxc_allocator::Vec as ArenaVec;
use oxc_ast_visit::{walk_js, walk_mut, VisitJs, VisitMut};

use super::refs::{judge_replaced, names_observed, scan, shared_elsewhere, Refs};

pub(super) const NATIVE_MARK: &str = "{ [native code] }";

static NOTHING: Reliance = Reliance {
    roots: &[],
    members: &[],
};

pub(super) struct Probe {
    pub(super) statement: Span,
    target: SymbolId,
}

fn resolved(expr: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    match expr.without_parentheses() {
        Expression::Identifier(id) => scoping.get_reference(id.reference_id.get()?).symbol_id(),
        _ => None,
    }
}

fn boolean(statement: &Statement<'_>, value: bool) -> bool {
    matches!(statement, Statement::ReturnStatement(ret)
        if matches!(&ret.argument, Some(Expression::BooleanLiteral(b)) if b.value == value))
}

fn plain(function: &Function<'_>) -> bool {
    !function.r#async
        && !function.generator
        && function.params.items.is_empty()
        && function.params.rest.is_none()
        && function
            .body
            .as_ref()
            .is_some_and(|b| b.directives.is_empty())
}

fn fresh_array(statement: &Statement<'_>) -> Option<SymbolId> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    let BindingPattern::BindingIdentifier(id) = &declarator.id else {
        return None;
    };
    match &declarator.init {
        Some(Expression::ArrayExpression(array)) if array.elements.is_empty() => id.symbol_id.get(),
        _ => None,
    }
}

fn deletes_length(statement: &Statement<'_>, array: SymbolId, scoping: &Scoping) -> bool {
    let Statement::ExpressionStatement(expression) = statement else {
        return false;
    };
    let Expression::UnaryExpression(unary) = &expression.expression else {
        return false;
    };
    if unary.operator != UnaryOperator::Delete {
        return false;
    }
    match unary.argument.without_parentheses() {
        Expression::StaticMemberExpression(member) => {
            member.property.name == "length" && resolved(&member.object, scoping) == Some(array)
        }
        Expression::ComputedMemberExpression(member) => {
            matches!(&member.expression, Expression::StringLiteral(key) if key.value == "length")
                && resolved(&member.object, scoping) == Some(array)
        }
        _ => false,
    }
}

fn strict_test(statement: &Statement<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Statement::FunctionDeclaration(function) = statement else {
        return None;
    };
    if !plain(function) {
        return None;
    }
    let [Statement::TryStatement(attempt), last] = function.body.as_ref()?.statements.as_slice()
    else {
        return None;
    };
    let [declared, deleted] = attempt.block.body.as_slice() else {
        return None;
    };
    let array = fresh_array(declared)?;
    let handler = attempt.handler.as_ref()?;
    let caught = matches!(handler.body.body.as_slice(), [only] if boolean(only, true));
    let shaped = attempt.finalizer.is_none()
        && caught
        && boolean(last, false)
        && deletes_length(deleted, array, scoping);
    shaped
        .then(|| function.id.as_ref()?.symbol_id.get())
        .flatten()
}

fn hangs_then_clears(statement: &Statement<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Statement::BlockStatement(block) = statement else {
        return None;
    };
    let [Statement::WhileStatement(looped), Statement::ExpressionStatement(cleared)] =
        block.body.as_slice()
    else {
        return None;
    };
    let forever = matches!(&looped.test, Expression::BooleanLiteral(b) if b.value)
        && matches!(&looped.body, Statement::BlockStatement(b) if b.body.is_empty());
    let Expression::AssignmentExpression(assign) = &cleared.expression else {
        return None;
    };
    let undefined = matches!(&assign.right, Expression::Identifier(id) if id.name == "undefined");
    if !forever || !undefined || assign.operator != AssignmentOperator::Assign {
        return None;
    }
    match &assign.left {
        AssignmentTarget::AssignmentTargetIdentifier(id) => {
            scoping.get_reference(id.reference_id.get()?).symbol_id()
        }
        _ => None,
    }
}

pub(super) fn probe(statement: &ExpressionStatement<'_>, scoping: &Scoping) -> Option<Probe> {
    let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
        return None;
    };
    let Expression::FunctionExpression(outer) = call.callee.without_parentheses() else {
        return None;
    };
    let sloppy = !scoping.scope_flags(outer.scope_id.get()?).is_strict_mode();
    if !sloppy || !call.arguments.is_empty() || !plain(outer) {
        return None;
    }
    let [declared, Statement::IfStatement(branch)] = outer.body.as_ref()?.statements.as_slice()
    else {
        return None;
    };
    let tester = strict_test(declared, scoping)?;
    let Expression::CallExpression(test) = &branch.test else {
        return None;
    };
    if branch.alternate.is_some()
        || !test.arguments.is_empty()
        || resolved(&test.callee, scoping) != Some(tester)
    {
        return None;
    }
    let target = hangs_then_clears(&branch.consequent, scoping)?;
    Some(Probe {
        statement: statement.span,
        target,
    })
}

fn checker_statement(program: &Program<'_>, symbol: SymbolId, scoping: &Scoping) -> Option<Span> {
    let root = scoping.root_scope_id();
    if scoping.symbol_scope_id(symbol) != root {
        return None;
    }
    let text = |span: Span| {
        program
            .source_text
            .get(span.start as usize..span.end as usize)
            .unwrap_or("")
    };
    program.body.iter().find_map(|statement| {
        let function = match statement {
            Statement::FunctionDeclaration(function) => {
                (function.id.as_ref()?.symbol_id.get()? == symbol).then_some(&**function)?
            }
            Statement::VariableDeclaration(declaration) => {
                let [declarator] = declaration.declarations.as_slice() else {
                    return None;
                };
                let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                    return None;
                };
                match (&declarator.init, id.symbol_id.get()? == symbol) {
                    (Some(Expression::FunctionExpression(function)), true) => &**function,
                    _ => return None,
                }
            }
            _ => return None,
        };
        text(function.span)
            .contains(NATIVE_MARK)
            .then(|| statement.span())
    })
}

fn unused_checker(
    program: &Program<'_>,
    (refs, scoping): (&Refs<'_>, &Scoping),
    probes: &[Probe],
) -> Vec<(SymbolId, Span)> {
    let mut found: Vec<(SymbolId, Span)> = Vec::new();
    for symbol in probes.iter().map(|p| p.target) {
        if found.iter().any(|(s, _)| *s == symbol) {
            continue;
        }
        let Some(statement) = checker_statement(program, symbol, scoping) else {
            continue;
        };
        let cleared = probes.iter().filter(|p| p.target == symbol).count();
        let uses = scoping.get_resolved_reference_ids(symbol).len();
        if uses == cleared && refs.declared_once(symbol, scoping) {
            found.push((symbol, statement));
        }
    }
    found
}

pub(super) fn removals<'a>(
    program: &Program<'a>,
    cx: &Cx<'a, '_>,
    refs: &Refs<'_>,
    probes: &[Probe],
) -> (Vec<Span>, usize) {
    let scoping = cx.scoping();
    let mut spans: Vec<Span> = probes.iter().map(|p| p.statement).collect();
    let checkers = unused_checker(program, (refs, scoping), probes);
    if checkers.is_empty() {
        return (spans, 0);
    }
    let symbols: Vec<SymbolId> = checkers.iter().map(|(s, _)| *s).collect();
    if shared_elsewhere(program, scoping, cx.opts.nested_root, &symbols) {
        return (spans, 0);
    }
    if cx.opts.unsafe_transforms {
        spans.extend(checkers.iter().map(|(_, s)| *s));
        return (spans, checkers.len());
    }
    let stripped: Vec<Span> = spans
        .iter()
        .copied()
        .chain(checkers.iter().map(|(_, s)| *s))
        .collect();
    let Some(judged) = judge_replaced(program, cx, Vec::new(), (&NOTHING, &stripped), &symbols)
    else {
        return (spans, 0);
    };
    let reached = judged.reach.reach.is_some() || judged.reach.reach_by_code.is_some();
    if reached || names_observed(&judged.reach) {
        return (spans, 0);
    }
    spans.extend(checkers.iter().map(|(_, s)| *s));
    (spans, checkers.len())
}

struct Probes<'s> {
    scoping: &'s Scoping,
    found: Vec<Probe>,
}

impl<'a> VisitJs<'a> for Probes<'_> {
    fn visit_expression_statement(&mut self, it: &ExpressionStatement<'a>) {
        match probe(it, self.scoping) {
            Some(found) => self.found.push(found),
            None => walk_js::walk_expression_statement(self, it),
        }
    }
}

struct Strip<'s> {
    scoping: &'s Scoping,
    checkers: &'s [SymbolId],
    removed: usize,
}

impl Strip<'_> {
    fn stripped(&self, statement: &Statement<'_>) -> bool {
        match statement {
            Statement::ExpressionStatement(it) => probe(it, self.scoping).is_some(),
            Statement::FunctionDeclaration(it) => it
                .id
                .as_ref()
                .and_then(|id| id.symbol_id.get())
                .is_some_and(|s| self.checkers.contains(&s)),
            Statement::VariableDeclaration(it) => match it.declarations.as_slice() {
                [declarator] => matches!(&declarator.id, BindingPattern::BindingIdentifier(id)
                    if id.symbol_id.get().is_some_and(|s| self.checkers.contains(&s))),
                _ => false,
            },
            _ => false,
        }
    }
}

impl<'a> VisitMut<'a> for Strip<'_> {
    fn visit_statements(&mut self, it: &mut ArenaVec<'a, Statement<'a>>) {
        let before = it.len();
        it.retain(|statement| !self.stripped(statement));
        self.removed += before - it.len();
        walk_mut::walk_statements(self, it);
    }
}

pub(super) fn strip_unused_lock(
    program: &mut Program<'_>,
    scoping: &Scoping,
    nested_root: bool,
) -> Option<(usize, Vec<String>)> {
    let mut probes = Probes {
        scoping,
        found: Vec::new(),
    };
    probes.visit_program(program);
    if probes.found.is_empty() {
        return Some((0, Vec::new()));
    }
    let refs = scan(program, scoping);
    let mut checkers: Vec<SymbolId> = unused_checker(program, (&refs, scoping), &probes.found)
        .into_iter()
        .map(|(symbol, _)| symbol)
        .collect();
    if shared_elsewhere(program, scoping, nested_root, &checkers) {
        checkers.clear();
    }
    let mut strip = Strip {
        scoping,
        checkers: &checkers,
        removed: 0,
    };
    strip.visit_program(program);
    let names = checkers.iter().map(|s| scoping.symbol_name(*s).to_string());
    let removed = strip.removed;
    (removed == probes.found.len() + checkers.len()).then(|| (removed, names.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use untwist_core::parse::parse_program;
    use untwist_core::semantic::build_scoping;

    const PROBE: &str = "var check = function(){};(function(){function isStrictMode(){try{var arr=[];delete arr[\"length\"]}catch(e){return true}return false}if(isStrictMode()){while(true){}check=undefined}})();";

    fn probes(source: &str) -> usize {
        let alloc = oxc_allocator::Allocator::default();
        let parsed = parse_program(&alloc, source);
        let scoping = build_scoping(&parsed.program).scoping;
        parsed
            .program
            .body
            .iter()
            .filter(|statement| match statement {
                Statement::ExpressionStatement(it) => probe(it, &scoping).is_some(),
                _ => false,
            })
            .count()
    }

    #[test]
    fn a_probe_is_found_only_in_sloppy_code() {
        assert_eq!(probes(PROBE), 1);
        assert_eq!(probes(&format!("\"use strict\";{PROBE}")), 0);
    }

    #[test]
    fn a_probe_that_deletes_another_key_or_returns_otherwise_is_not_found() {
        assert_eq!(probes(&PROBE.replace("\"length\"", "\"other\"")), 0);
        assert_eq!(probes(&PROBE.replace("return false", "return true")), 0);
        assert_eq!(probes(&PROBE.replace("while(true){}", "")), 0);
    }

    const LOCK: &str = "var check = function(){return \"{ [native code] }\"};(function(){function isStrictMode(){try{var arr=[];delete arr[\"length\"]}catch(e){return true}return false}if(isStrictMode()){while(true){}check=undefined}})();";

    fn stripped(source: &str) -> Option<(usize, Vec<String>, String)> {
        let alloc = oxc_allocator::Allocator::default();
        let mut parsed = parse_program(&alloc, source);
        let scoping = build_scoping(&parsed.program).scoping;
        let (removed, names) = strip_unused_lock(&mut parsed.program, &scoping, false)?;
        let code = untwist_core::print::pretty_codegen(&parsed.program);
        Some((removed, names, code))
    }

    #[test]
    fn an_unused_check_goes_with_its_probe() {
        let (removed, names, code) = stripped(&format!("{LOCK}console.log(1);")).unwrap();
        assert_eq!((removed, names), (2, vec!["check".to_string()]));
        assert!(
            !code.contains("check") && !code.contains("delete"),
            "{code}"
        );
    }

    #[test]
    fn a_called_check_stays_while_its_probe_goes() {
        let (removed, names, code) = stripped(&format!("{LOCK}check(Math.max);")).unwrap();
        assert_eq!((removed, names.len()), (1, 0));
        assert!(
            code.contains("native code") && !code.contains("delete"),
            "{code}"
        );
    }

    #[test]
    fn strict_code_keeps_its_lock() {
        let (removed, _, code) = stripped(&format!("\"use strict\";{LOCK}")).unwrap();
        assert_eq!(removed, 0);
        assert!(code.contains("delete"), "{code}");
    }
}
