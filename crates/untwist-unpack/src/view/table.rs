use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};
use rustc_hash::FxHashSet;

use super::{Leading, Part, Plan, Shape};

const MIN_MODULES: usize = 2;
const FACTORY_PERCENT: usize = 90;
const TABLE_PERCENT: u64 = 40;
const MAX_FACTORY_PARAMS: usize = 3;
const LOADER_ARGUMENTS: usize = 3;
const EXPORTS: &str = "exports";

struct Entry {
    span: Span,
    id: String,
}

fn factory_function(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::FunctionExpression(function) => {
            function.params.items.len() <= MAX_FACTORY_PARAMS
                && !function.generator
                && !function.r#async
        }
        Expression::ArrowFunctionExpression(arrow) => {
            arrow.params.items.len() <= MAX_FACTORY_PARAMS && !arrow.r#async
        }
        _ => false,
    }
}

fn factory(expr: &Expression<'_>) -> bool {
    if factory_function(expr) {
        return true;
    }
    let Expression::ArrayExpression(pair) = expr.without_parentheses() else {
        return false;
    };
    pair.elements.len() == 2
        && pair.elements[0]
            .as_expression()
            .is_some_and(factory_function)
}

fn array_entries(array: &ArrayExpression<'_>) -> Option<Vec<Entry>> {
    let mut entries = Vec::new();
    let mut present = 0;
    for (index, element) in array.elements.iter().enumerate() {
        let Some(value) = element.as_expression() else {
            if !matches!(element, ArrayExpressionElement::Elision(_)) {
                return None;
            }
            continue;
        };
        present += 1;
        if factory(value) {
            entries.push(Entry {
                span: value.span(),
                id: index.to_string(),
            });
        }
    }
    accepted(entries, present)
}

fn key_text(property: &ObjectProperty<'_>) -> Option<String> {
    if property.computed {
        return None;
    }
    match &property.key {
        PropertyKey::StaticIdentifier(id) => Some(id.name.to_string()),
        PropertyKey::StringLiteral(text) => text.value.as_str().map(str::to_string),
        PropertyKey::NumericLiteral(number) => Some(number.value.to_string()),
        _ => None,
    }
}

fn object_entries(object: &ObjectExpression<'_>) -> Option<Vec<Entry>> {
    let mut entries = Vec::new();
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return None;
        };
        let Some(id) = key_text(property) else {
            continue;
        };
        if property.kind == PropertyKind::Init && factory(&property.value) {
            entries.push(Entry {
                span: property.span,
                id,
            });
        }
    }
    accepted(entries, object.properties.len())
}

fn accepted(entries: Vec<Entry>, present: usize) -> Option<Vec<Entry>> {
    let enough = entries.len() >= MIN_MODULES && entries.len() * 100 >= present * FACTORY_PERCENT;
    enough.then_some(entries)
}

#[derive(Default)]
struct Finder {
    best: Option<(Span, Vec<Entry>)>,
    declared: Vec<(String, Span, Vec<Entry>)>,
    indexed: FxHashSet<String>,
}

impl Finder {
    fn offer(&mut self, span: Span, entries: Option<Vec<Entry>>) {
        let Some(entries) = entries else {
            return;
        };
        let bigger = self
            .best
            .as_ref()
            .is_none_or(|(best, _)| span.size() > best.size());
        if bigger {
            self.best = Some((span, entries));
        }
    }

    fn declared_table(self) -> Option<(Span, Vec<Entry>)> {
        let indexed = self.indexed;
        self.declared
            .into_iter()
            .filter(|(name, _, _)| indexed.contains(name))
            .max_by_key(|(_, span, _)| span.size())
            .map(|(_, span, entries)| (span, entries))
    }
}

fn indexed_name(callee: &Expression<'_>) -> Option<String> {
    match callee.without_parentheses() {
        Expression::ComputedMemberExpression(member) => {
            match (&member.object, &member.expression) {
                (
                    Expression::Identifier(_),
                    Expression::StringLiteral(_) | Expression::NumericLiteral(_),
                ) => None,
                (Expression::Identifier(id), _) => Some(id.name.to_string()),
                _ => None,
            }
        }
        Expression::StaticMemberExpression(member)
            if matches!(member.property.name.as_str(), "call" | "apply") =>
        {
            indexed_name(&member.object)
        }
        _ => None,
    }
}

fn loads_a_module(call: &CallExpression<'_>) -> bool {
    call.arguments.len() >= LOADER_ARGUMENTS
        && call.arguments.iter().any(|argument| {
            matches!(
                argument,
                Argument::StaticMemberExpression(member) if member.property.name == EXPORTS
            )
        })
}

impl<'a> Visit<'a> for Finder {
    fn visit_array_expression(&mut self, it: &ArrayExpression<'a>) {
        self.offer(it.span, array_entries(it));
        walk::walk_array_expression(self, it);
    }

    fn visit_object_expression(&mut self, it: &ObjectExpression<'a>) {
        self.offer(it.span, object_entries(it));
        walk::walk_object_expression(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        let name = it.id.get_binding_identifier().map(|id| id.name.to_string());
        if let (Some(name), Some((span, entries))) = (name, it.init.as_ref().and_then(table_of)) {
            self.declared.push((name, span, entries));
        }
        walk::walk_variable_declarator(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if loads_a_module(it) {
            if let Some(name) = indexed_name(&it.callee) {
                self.indexed.insert(name);
            }
        }
        walk::walk_call_expression(self, it);
    }
}

fn table_of(expr: &Expression<'_>) -> Option<(Span, Vec<Entry>)> {
    match expr.without_parentheses() {
        Expression::ArrayExpression(array) => array_entries(array)
            .map(|entries| (array.span, entries))
            .or_else(|| {
                let chunk = array.elements.get(1)?.as_expression()?;
                matches!(chunk.without_parentheses(), Expression::ObjectExpression(_))
                    .then(|| table_of(chunk))?
            }),
        Expression::ObjectExpression(object) => {
            object_entries(object).map(|entries| (object.span, entries))
        }
        _ => None,
    }
}

fn discarded<'k, 'a>(expr: &'k Expression<'a>) -> &'k Expression<'a> {
    match expr.without_parentheses() {
        Expression::UnaryExpression(unary) => discarded(&unary.argument),
        other => other,
    }
}

fn called(program: &Program<'_>) -> Option<(Span, Vec<Entry>)> {
    let mut best: Option<(Span, Vec<Entry>)> = None;
    for statement in &program.body {
        let Statement::ExpressionStatement(statement) = statement else {
            continue;
        };
        let Expression::CallExpression(call) = discarded(&statement.expression) else {
            continue;
        };
        for argument in &call.arguments {
            let Some(found) = argument.as_expression().and_then(table_of) else {
                continue;
            };
            if best
                .as_ref()
                .is_none_or(|(span, _)| found.0.size() > span.size())
            {
                best = Some(found);
            }
        }
    }
    best
}

fn found(program: &Program<'_>) -> Option<(Span, Vec<Entry>)> {
    if let Some(found) = called(program) {
        return Some(found);
    }
    let mut finder = Finder::default();
    finder.visit_program(program);
    let whole = u64::from(program.span.size()).max(1);
    let shared = finder
        .best
        .take()
        .filter(|(span, _)| u64::from(span.size()) * 100 >= whole * TABLE_PERCENT);
    shared.or_else(|| finder.declared_table())
}

pub(super) fn plan(program: &Program<'_>, leading: &Leading) -> Option<Plan> {
    let (_, entries) = found(program)?;
    let parts = entries
        .into_iter()
        .map(|entry| Part {
            start: leading.start(entry.span.start),
            end: entry.span.end,
            id: Some(entry.id),
            name: None,
            group: None,
            library: None,
            matched: 0,
        })
        .collect();
    Some(Plan {
        shape: Shape::ModuleTable,
        parts,
    })
}
