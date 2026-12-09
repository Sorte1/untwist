use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, walk_mut, VisitJs, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_str::Ident;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use untwist_core::pass::Cx;
use untwist_core::semantic::{build_scoping, may_call_eval};

struct Copy {
    name: String,
    statement: Span,
}

fn bare_lets<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k VariableDeclaration<'a>> {
    let Statement::VariableDeclaration(declaration) = statement else {
        return None;
    };
    let bare = declaration.kind == VariableDeclarationKind::Let
        && declaration
            .declarations
            .iter()
            .all(|d| d.init.is_none() && matches!(d.id, BindingPattern::BindingIdentifier(_)));
    bare.then_some(declaration)
}

fn copied_into(statement: &Statement<'_>, rest: SymbolId, scoping: &Scoping) -> Option<SymbolId> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = &statement.expression else {
        return None;
    };
    let AssignmentTarget::ArrayAssignmentTarget(array) = &assign.left else {
        return None;
    };
    let Expression::Identifier(source) = &assign.right else {
        return None;
    };
    let from_rest = scoping
        .get_reference(source.reference_id.get()?)
        .symbol_id()
        == Some(rest);
    if assign.operator != AssignmentOperator::Assign || !array.elements.is_empty() || !from_rest {
        return None;
    }
    let AssignmentTarget::AssignmentTargetIdentifier(target) = &array.rest.as_ref()?.target else {
        return None;
    };
    scoping
        .get_reference(target.reference_id.get()?)
        .symbol_id()
}

fn copy_of(function: &Function<'_>, scoping: &Scoping) -> Option<Copy> {
    let rest = function.params.rest.as_ref()?;
    let BindingPattern::BindingIdentifier(rest_id) = &rest.rest.argument else {
        return None;
    };
    let rest_symbol = rest_id.symbol_id.get()?;
    let statements = &function.body.as_ref()?.statements;
    let lets = statements
        .iter()
        .take_while(|s| bare_lets(s).is_some())
        .count();
    let copy = statements.get(lets)?;
    let target = copied_into(copy, rest_symbol, scoping)?;
    let declared_here = statements[..lets]
        .iter()
        .filter_map(bare_lets)
        .flat_map(|d| &d.declarations)
        .any(|d| matches!(&d.id, BindingPattern::BindingIdentifier(id) if id.symbol_id.get() == Some(target)));
    let sole = function.params.items.is_empty()
        && scoping.get_resolved_reference_ids(rest_symbol).len() == 1
        && scoping.symbol_redeclarations(target).is_empty();
    (declared_here && sole).then(|| Copy {
        name: scoping.symbol_name(target).to_string(),
        statement: copy.span(),
    })
}

struct Find<'s> {
    scoping: &'s Scoping,
    found: FxHashMap<Span, Copy>,
}

impl<'a> VisitJs<'a> for Find<'_> {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if let Some(copy) = copy_of(it, self.scoping) {
            self.found.insert(it.span, copy);
        }
        walk_js::walk_function(self, it, flags);
    }
}

struct Restore<'k, 'a> {
    found: &'k FxHashMap<Span, Copy>,
    ast: &'k oxc_ast::builder::AstBuilder<'a>,
    applied: usize,
}

fn drop_declarator(statements: &mut oxc_allocator::Vec<'_, Statement<'_>>, name: &str) {
    for statement in statements.iter_mut() {
        if let Statement::VariableDeclaration(declaration) = statement {
            declaration.declarations.retain(
                |d| !matches!(&d.id, BindingPattern::BindingIdentifier(id) if id.name == name),
            );
        }
    }
    statements
        .retain(|s| !matches!(s, Statement::VariableDeclaration(d) if d.declarations.is_empty()));
}

impl<'a> VisitMut<'a> for Restore<'_, 'a> {
    fn visit_function(&mut self, it: &mut Function<'a>, flags: ScopeFlags) {
        walk_mut::walk_function(self, it, flags);
        let Some(copy) = self.found.get(&it.span) else {
            return;
        };
        let (Some(rest), Some(body)) = (it.params.rest.as_mut(), it.body.as_mut()) else {
            return;
        };
        let BindingPattern::BindingIdentifier(id) = &mut rest.rest.argument else {
            return;
        };
        id.name = Ident::from_str_in(&copy.name, self.ast);
        body.statements.retain(|s| s.span() != copy.statement);
        drop_declarator(&mut body.statements, &copy.name);
        self.applied += 1;
    }
}

fn copies(program: &Program<'_>, scoping: &Scoping) -> FxHashMap<Span, Copy> {
    if may_call_eval(scoping) {
        return FxHashMap::default();
    }
    let mut find = Find {
        scoping,
        found: FxHashMap::default(),
    };
    find.visit_program(program);
    find.found
}

fn rest_copy_hint(source: &str) -> bool {
    untwist_core::text::positions(source, "[...").any(|at| {
        let rest = &source[at + 4..];
        let name = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            .unwrap_or(rest.len());
        let after = rest[name..].trim_start();
        name > 0
            && after.strip_prefix(']').is_some_and(|tail| {
                let tail = tail.trim_start();
                tail.starts_with('=') && !tail.starts_with("==")
            })
    })
}

pub(super) fn uncopy_rests<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
    let source = program.source_text;
    let hinted = rest_copy_hint(source)
        || super::super::cff::HINTS
            .iter()
            .any(|hint| untwist_core::text::contains(source, hint));
    if !cx.opts.unsafe_transforms || !hinted {
        return;
    }
    let found = copies(program, cx.scoping());
    if found.is_empty() {
        return;
    }
    let mut restore = Restore {
        found: &found,
        ast: cx.ast(),
        applied: 0,
    };
    restore.visit_program(program);
    let applied = restore.applied;
    if applied == 0 {
        return;
    }
    *cx.scoping_mut() = build_scoping(program).scoping;
    cx.binding_moved();
    cx.changed_by(applied);
}
