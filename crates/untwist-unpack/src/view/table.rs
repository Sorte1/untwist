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
const CHUNK_PUSH: &str = "push";
const MODULES_PROPERTY: &str = "m";

struct Entry {
    span: Span,
    id: String,
    paired: bool,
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

fn factory(expr: &Expression<'_>) -> Option<bool> {
    if factory_function(expr) {
        return Some(false);
    }
    let Expression::ArrayExpression(pair) = expr.without_parentheses() else {
        return None;
    };
    let paired = pair.elements.len() == 2
        && pair.elements[0]
            .as_expression()
            .is_some_and(factory_function);
    paired.then_some(true)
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
        if let Some(paired) = factory(value) {
            entries.push(Entry {
                span: value.span(),
                id: index.to_string(),
                paired,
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
        let paired = (property.kind == PropertyKind::Init)
            .then(|| factory(&property.value))
            .flatten();
        if let Some(paired) = paired {
            entries.push(Entry {
                span: property.span,
                id,
                paired,
            });
        }
    }
    accepted(entries, object.properties.len())
}

fn accepted(entries: Vec<Entry>, present: usize) -> Option<Vec<Entry>> {
    let enough = entries.len() >= MIN_MODULES && entries.len() * 100 >= present * FACTORY_PERCENT;
    enough.then_some(entries)
}

struct Table {
    span: Span,
    entries: Vec<Entry>,
    chunk: bool,
}

impl Table {
    fn shaped(&self) -> bool {
        self.chunk || self.entries.iter().all(|entry| entry.paired)
    }
}

#[derive(Default)]
struct Finder {
    best: Option<Table>,
    declared: Vec<(String, Table)>,
    indexed: FxHashSet<String>,
    loader: bool,
}

impl Finder {
    fn offer(&mut self, span: Span, entries: Option<Vec<Entry>>) {
        let Some(entries) = entries else {
            return;
        };
        let bigger = self
            .best
            .as_ref()
            .is_none_or(|best| span.size() > best.span.size());
        if bigger {
            self.best = Some(Table {
                span,
                entries,
                chunk: false,
            });
        }
    }

    fn declared_table(self) -> Option<Table> {
        let indexed = self.indexed;
        self.declared
            .into_iter()
            .filter(|(name, _)| indexed.contains(name))
            .max_by_key(|(_, table)| table.span.size())
            .map(|(_, table)| table)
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

fn indexed_loader(call: &CallExpression<'_>) -> bool {
    call.arguments.len() >= LOADER_ARGUMENTS && indexed_name(&call.callee).is_some()
}

fn pushes_chunk(call: &CallExpression<'_>) -> bool {
    let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
        return false;
    };
    let Some(Argument::ArrayExpression(chunk)) = call.arguments.first() else {
        return false;
    };
    member.property.name == CHUNK_PUSH
        && matches!(
            chunk
                .elements
                .first()
                .and_then(ArrayExpressionElement::as_expression),
            Some(Expression::ArrayExpression(_))
        )
}

fn hands_out_modules(assign: &AssignmentExpression<'_>) -> bool {
    matches!(&assign.left, AssignmentTarget::StaticMemberExpression(member)
        if member.property.name == MODULES_PROPERTY)
        && matches!(
            assign.right.without_parentheses(),
            Expression::Identifier(_)
        )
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
        if let (Some(name), Some(table)) = (name, it.init.as_ref().and_then(table_of)) {
            self.declared.push((name, table));
        }
        walk::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        self.loader |= hands_out_modules(it);
        walk::walk_assignment_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.loader |= indexed_loader(it) || pushes_chunk(it);
        if loads_a_module(it) {
            self.loader = true;
            if let Some(name) = indexed_name(&it.callee) {
                self.indexed.insert(name);
            }
        }
        walk::walk_call_expression(self, it);
    }
}

fn table_of(expr: &Expression<'_>) -> Option<Table> {
    match expr.without_parentheses() {
        Expression::ArrayExpression(array) => array_entries(array)
            .map(|entries| Table {
                span: array.span,
                entries,
                chunk: false,
            })
            .or_else(|| {
                let chunk = array.elements.get(1)?.as_expression()?;
                let object = matches!(chunk.without_parentheses(), Expression::ObjectExpression(_));
                let ids = matches!(
                    array
                        .elements
                        .first()
                        .and_then(ArrayExpressionElement::as_expression),
                    Some(Expression::ArrayExpression(_))
                );
                let table = object.then(|| table_of(chunk))??;
                Some(Table {
                    chunk: ids,
                    ..table
                })
            }),
        Expression::ObjectExpression(object) => object_entries(object).map(|entries| Table {
            span: object.span,
            entries,
            chunk: false,
        }),
        _ => None,
    }
}

fn discarded<'k, 'a>(expr: &'k Expression<'a>) -> &'k Expression<'a> {
    match expr.without_parentheses() {
        Expression::UnaryExpression(unary) => discarded(&unary.argument),
        other => other,
    }
}

fn called(program: &Program<'_>) -> Option<Table> {
    let mut best: Option<Table> = None;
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
                .is_none_or(|known| found.span.size() > known.span.size())
            {
                best = Some(found);
            }
        }
    }
    best
}

fn found(program: &Program<'_>) -> Option<Table> {
    let mut finder = Finder::default();
    finder.visit_program(program);
    let loader = finder.loader;
    let evident = |table: &Table| loader || table.shaped();
    if let Some(found) = called(program).filter(evident) {
        return Some(found);
    }
    let whole = u64::from(program.span.size()).max(1);
    let shared = finder
        .best
        .take()
        .filter(|table| u64::from(table.span.size()) * 100 >= whole * TABLE_PERCENT)
        .filter(evident);
    shared.or_else(|| finder.declared_table())
}

pub(super) fn plan(program: &Program<'_>, leading: &Leading) -> Option<Plan> {
    let parts = found(program)?
        .entries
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
