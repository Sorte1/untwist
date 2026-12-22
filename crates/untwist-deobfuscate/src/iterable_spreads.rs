use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::semantic::builtins::global_object_keeps_its_names;
use untwist_core::semantic::{is_shared_global, AnnexBWrites};

use crate::bindings::resolved_symbol;

const GLOBAL: &str = "globalThis";
const ITERATION_KEYS: [&str; 2] = ["prototype", "next"];
const COLLECTIONS: [&str; 2] = ["Set", "Map"];
const DEFINERS: [&str; 8] = [
    "defineProperty",
    "defineProperties",
    "assign",
    "setPrototypeOf",
    "deleteProperty",
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
];
const ARGUMENTS: &str = "arguments";
const REFLECT: &str = "Reflect";
const REFLECT_SET: &str = "set";
const DEFINING_ROOTS: [&str; 2] = ["Object", REFLECT];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Made {
    Generator,
    Iterable,
}

pub(crate) fn spreads_a_copy_chain(program: &Program<'_>) -> bool {
    facts(program, None).chained
}

pub(crate) fn iterable_spreads(program: &Program<'_>, scoping: &Scoping) -> FxHashSet<Span> {
    let names = Names {
        scoping,
        texts: facts(program, None).texts,
    };
    let shapes = facts(program, Some(&names));
    if shapes.changed {
        return FxHashSet::default();
    }
    let mut spreads = Spreads {
        scoping,
        names: &names,
        root_kept: global_object_keeps_its_names(program, scoping),
        annex_b: AnnexBWrites::of(program, scoping),
        bare: shapes.bare.difference(&shapes.looped).copied().collect(),
        made: FxHashMap::default(),
        found: FxHashMap::default(),
    };
    spreads.visit_program(program);
    spreads
        .found
        .into_iter()
        .filter_map(|(span, proven)| proven.then_some(span))
        .collect()
}

#[derive(Default)]
struct Facts<'s> {
    names: Option<&'s Names<'s>>,
    texts: FxHashMap<SymbolId, String>,
    chained: bool,
    changed: bool,
    bare: FxHashSet<SymbolId>,
    looped: FxHashSet<SymbolId>,
}

fn facts<'s>(program: &Program<'_>, names: Option<&'s Names<'s>>) -> Facts<'s> {
    let mut facts = Facts {
        names,
        ..Facts::default()
    };
    facts.visit_program(program);
    facts
}

impl Facts<'_> {
    fn name(&mut self, name: &str) {
        self.changed |= DEFINERS.contains(&name);
    }

    fn defines(&self, member: &MemberExpression<'_>) -> bool {
        let Some((names, root)) = self
            .names
            .and_then(|names| Some((names, names.global(member.object())?)))
        else {
            return false;
        };
        DEFINING_ROOTS.contains(&root)
            && names
                .key(member)
                .is_none_or(|key| root == REFLECT && key == REFLECT_SET)
    }

    fn writes(&mut self, member: &MemberExpression<'_>) {
        if let Some(names) = self.names {
            self.changed |= names
                .key(member)
                .is_none_or(|key| ITERATION_KEYS.contains(&key));
        }
    }

    fn constant(&mut self, declarator: &VariableDeclarator<'_>) {
        let (BindingPattern::BindingIdentifier(id), Some(Expression::StringLiteral(text))) =
            (&declarator.id, &declarator.init)
        else {
            return;
        };
        if let (Some(symbol), Some(text)) = (id.symbol_id.get(), text.value.as_str()) {
            self.texts.insert(symbol, text.to_string());
        }
    }

    fn field(&mut self, key: &PropertyKey<'_>) {
        let Some(names) = self.names else {
            return;
        };
        let known = match key {
            PropertyKey::StaticIdentifier(name) => Some(name.name.as_str()),
            PropertyKey::PrivateIdentifier(_) => return,
            _ => key.as_expression().and_then(|key| names.text(key)),
        };
        self.changed |= known.is_none_or(|key| ITERATION_KEYS.contains(&key));
    }
}

impl<'a> Visit<'a> for Facts<'_> {
    fn visit_spread_element(&mut self, it: &SpreadElement<'a>) {
        self.chained |= chain_arrow(&it.argument).is_some();
        walk::walk_spread_element(self, it);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let Some(member) = it.as_member_expression() {
            self.writes(member);
        }
        walk::walk_simple_assignment_target(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        self.changed |= it.operator == UnaryOperator::Delete;
        walk::walk_unary_expression(self, it);
    }

    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if it.kind == VariableDeclarationKind::Const {
            it.declarations.iter().for_each(|it| self.constant(it));
        }
        walk::walk_variable_declaration(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), None) = (&it.id, &it.init) {
            self.bare.extend(id.symbol_id.get());
        }
        walk::walk_variable_declarator(self, it);
    }

    fn visit_for_statement_left(&mut self, it: &ForStatementLeft<'a>) {
        if let ForStatementLeft::VariableDeclaration(declaration) = it {
            for declarator in &declaration.declarations {
                if let BindingPattern::BindingIdentifier(id) = &declarator.id {
                    self.looped.extend(id.symbol_id.get());
                }
            }
        }
        walk::walk_for_statement_left(self, it);
    }

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        self.changed |= self.defines(it);
        walk::walk_member_expression(self, it);
    }

    fn visit_property_definition(&mut self, it: &PropertyDefinition<'a>) {
        self.field(&it.key);
        walk::walk_property_definition(self, it);
    }

    fn visit_accessor_property(&mut self, it: &AccessorProperty<'a>) {
        self.field(&it.key);
        walk::walk_accessor_property(self, it);
    }

    fn visit_template_literal(&mut self, it: &TemplateLiteral<'a>) {
        if let Some(text) = plain_template(it) {
            self.name(text);
        }
        walk::walk_template_literal(self, it);
    }

    fn visit_identifier_name(&mut self, it: &IdentifierName<'a>) {
        self.name(it.name.as_str());
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.name(it.name.as_str());
    }

    fn visit_string_literal(&mut self, it: &StringLiteral<'a>) {
        match it.value.as_str() {
            Some(text) => self.name(text),
            None => self.changed = true,
        }
    }
}

fn plain_template<'k>(template: &'k TemplateLiteral<'_>) -> Option<&'k str> {
    match template.quasis.as_slice() {
        [only] if template.expressions.is_empty() => only.value.cooked.as_ref()?.as_str(),
        _ => None,
    }
}

struct Names<'s> {
    scoping: &'s Scoping,
    texts: FxHashMap<SymbolId, String>,
}

impl Names<'_> {
    fn text<'k>(&'k self, key: &'k Expression<'_>) -> Option<&'k str> {
        match key.without_parentheses() {
            Expression::StringLiteral(key) => key.value.as_str(),
            Expression::TemplateLiteral(key) => plain_template(key),
            Expression::Identifier(id) => self
                .texts
                .get(&resolved_symbol(id, self.scoping)?)
                .map(String::as_str),
            _ => None,
        }
    }

    fn key<'k>(&'k self, member: &'k MemberExpression<'_>) -> Option<&'k str> {
        match member {
            MemberExpression::StaticMemberExpression(member) => Some(member.property.name.as_str()),
            MemberExpression::ComputedMemberExpression(member) => self.text(&member.expression),
            MemberExpression::PrivateFieldExpression(member) => Some(member.field.name.as_str()),
        }
    }

    fn global<'k>(&'k self, expr: &'k Expression<'_>) -> Option<&'k str> {
        let unbound = |id: &IdentifierReference<'_>| resolved_symbol(id, self.scoping).is_none();
        match expr.without_parentheses() {
            Expression::Identifier(id) if unbound(id) => Some(id.name.as_str()),
            other => {
                let member = other.as_member_expression()?;
                let Expression::Identifier(object) = member.object().without_parentheses() else {
                    return None;
                };
                (object.name == GLOBAL && unbound(object))
                    .then(|| self.key(member))
                    .flatten()
            }
        }
    }
}

fn chain_arrow<'k, 'a>(expr: &'k Expression<'a>) -> Option<&'k Expression<'a>> {
    let Expression::CallExpression(call) = expr.without_parentheses() else {
        return None;
    };
    let Expression::ArrowFunctionExpression(arrow) = call.callee.without_parentheses() else {
        return None;
    };
    let plain = !call.optional
        && call.arguments.is_empty()
        && !arrow.r#async
        && arrow.params.rest.is_none()
        && arrow.params.items.iter().all(|item| {
            item.initializer.is_none()
                && matches!(item.pattern, BindingPattern::BindingIdentifier(_))
        });
    plain.then(|| arrow.get_expression()).flatten()
}

struct Copies<'s, 'k, 'a> {
    scoping: &'s Scoping,
    values: FxHashMap<SymbolId, &'k Expression<'a>>,
}

impl<'k, 'a> Copies<'_, 'k, 'a> {
    fn result(&mut self, expr: &'k Expression<'a>) -> &'k Expression<'a> {
        match expr.without_parentheses() {
            Expression::SequenceExpression(sequence) => {
                let mut last = expr;
                for part in &sequence.expressions {
                    last = self.result(part);
                }
                last
            }
            Expression::AssignmentExpression(assignment)
                if assignment.operator == AssignmentOperator::Assign =>
            {
                let value = self.result(&assignment.right);
                if let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left {
                    if let Some(symbol) = resolved_symbol(target, self.scoping) {
                        self.values.insert(symbol, value);
                    }
                }
                value
            }
            Expression::Identifier(id) => resolved_symbol(id, self.scoping)
                .filter(|symbol| write_count(self.scoping, *symbol) == 1)
                .and_then(|symbol| self.values.get(&symbol).copied())
                .unwrap_or(expr),
            _ => expr,
        }
    }
}

fn write_count(scoping: &Scoping, symbol: SymbolId) -> usize {
    scoping
        .get_resolved_references(symbol)
        .filter(|reference| reference.is_write())
        .count()
}

struct Spreads<'s> {
    scoping: &'s Scoping,
    names: &'s Names<'s>,
    root_kept: bool,
    annex_b: AnnexBWrites,
    bare: FxHashSet<SymbolId>,
    made: FxHashMap<SymbolId, Made>,
    found: FxHashMap<Span, bool>,
}

impl Spreads<'_> {
    fn made_by(&self, expr: &Expression<'_>) -> Option<Made> {
        match expr.without_parentheses() {
            Expression::FunctionExpression(function) if function.generator && !function.r#async => {
                Some(Made::Generator)
            }
            Expression::ArrayExpression(_) | Expression::StringLiteral(_) => Some(Made::Iterable),
            Expression::NewExpression(new) => {
                let class = self.names.global(&new.callee)?;
                COLLECTIONS.contains(&class).then_some(Made::Iterable)
            }
            Expression::CallExpression(call) if !call.optional => {
                let Expression::Identifier(callee) = call.callee.without_parentheses() else {
                    return None;
                };
                let maker = self.made.get(&resolved_symbol(callee, self.scoping)?)?;
                (*maker == Made::Generator).then_some(Made::Iterable)
            }
            Expression::Identifier(id) => {
                self.made.get(&resolved_symbol(id, self.scoping)?).copied()
            }
            _ => None,
        }
    }

    fn kept(&self, symbol: SymbolId) -> bool {
        if self.scoping.symbol_scope_id(symbol) != self.scoping.root_scope_id() {
            return true;
        }
        let on_global = self
            .scoping
            .symbol_flags(symbol)
            .intersects(SymbolFlags::FunctionScopedVariable | SymbolFlags::Function);
        !is_shared_global(self.scoping.symbol_name(symbol)) && (self.root_kept || !on_global)
    }

    fn settle(&mut self, symbol: SymbolId, value: &Expression<'_>, writes: usize) {
        let once = write_count(self.scoping, symbol) == writes
            && self.scoping.symbol_redeclarations(symbol).is_empty()
            && self.scoping.symbol_name(symbol) != ARGUMENTS
            && !self.annex_b.may_write(symbol)
            && self.kept(symbol);
        if let Some(made) = once.then(|| self.made_by(value)).flatten() {
            self.made.insert(symbol, made);
        }
    }

    fn assigned(&mut self, statement: &ExpressionStatement<'_>) {
        let Expression::AssignmentExpression(assignment) =
            statement.expression.without_parentheses()
        else {
            return;
        };
        let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
            return;
        };
        if assignment.operator != AssignmentOperator::Assign {
            return;
        }
        if let Some(symbol) =
            resolved_symbol(target, self.scoping).filter(|symbol| self.bare.contains(symbol))
        {
            self.settle(symbol, &assignment.right, 1);
        }
    }

    fn after(&mut self, statement: &Statement<'_>) {
        match statement {
            Statement::ExpressionStatement(expression) => self.assigned(expression),
            Statement::VariableDeclaration(declaration)
                if declaration.kind == VariableDeclarationKind::Const =>
            {
                for declarator in &declaration.declarations {
                    if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                        (&declarator.id, &declarator.init)
                    {
                        if let Some(symbol) = id.symbol_id.get() {
                            self.settle(symbol, init, 0);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

impl<'a> Visit<'a> for Spreads<'_> {
    fn visit_statements(&mut self, it: &AVec<'a, Statement<'a>>) {
        let outer = self.made.clone();
        for statement in it {
            self.visit_statement(statement);
            self.after(statement);
        }
        self.made = outer;
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if !it.is_declaration() {
            walk::walk_function(self, it, flags);
            return;
        }
        let outer = std::mem::take(&mut self.made);
        walk::walk_function(self, it, flags);
        self.made = outer;
    }

    fn visit_spread_element(&mut self, it: &SpreadElement<'a>) {
        let source = chain_arrow(&it.argument).unwrap_or(&it.argument);
        let mut copies = Copies {
            scoping: self.scoping,
            values: FxHashMap::default(),
        };
        let proven =
            !it.span.is_empty() && self.made_by(copies.result(source)) == Some(Made::Iterable);
        self.found
            .entry(it.span)
            .and_modify(|known| *known &= proven)
            .or_insert(proven);
        walk::walk_spread_element(self, it);
    }
}
