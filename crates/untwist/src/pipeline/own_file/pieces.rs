use oxc_ast::ast::*;
use oxc_syntax::operator::BinaryOperator;

use super::paths::{callee_name, member, text_of, Paths, PROCESS};

const DIRNAME: &str = "__dirname";
const MODULE: &str = "module";
const MODULE_DIR: &str = "path";
const META_DIR: &str = "dirname";
const CWD: &str = "cwd";
const CONCAT: &str = "concat";
const JOIN: &str = "join";
const FORMAT: &str = "format";
const SEP: &str = "sep";
const SEPARATOR: &str = "/";
const LIST_SEPARATOR: &str = ",";
const FORMAT_HEADS: [&str; 2] = ["dir", "root"];
const FORMAT_DIR: &str = "dir";
const FORMAT_TAILS: [&str; 3] = ["base", "name", "ext"];

pub(super) enum Piece<'e, 'a> {
    Text(String),
    Dir,
    Value(&'e Expression<'a>),
}

#[derive(Default)]
pub(super) struct Pieces<'e, 'a> {
    pub(super) list: Vec<Piece<'e, 'a>>,
}

impl<'e, 'a> Pieces<'e, 'a> {
    fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        match self.list.last_mut() {
            Some(Piece::Text(last)) => last.push_str(text),
            _ => self.list.push(Piece::Text(text.to_string())),
        }
    }

    fn value(&mut self, expression: &'e Expression<'a>) {
        self.list.push(Piece::Value(expression));
    }

    pub(super) fn has_dir(&self) -> bool {
        self.list.iter().any(|piece| matches!(piece, Piece::Dir))
    }
}

fn joined_parts<'e, 'a>(call: &'e CallExpression<'a>) -> Option<(Vec<&'e Expression<'a>>, String)> {
    let (object, JOIN) = member(&call.callee)? else {
        return None;
    };
    let Expression::ArrayExpression(array) = object.without_parentheses() else {
        return None;
    };
    let separator = match call.arguments.as_slice() {
        [] => LIST_SEPARATOR.to_string(),
        [only] => only.as_expression().and_then(separator_text)?,
        _ => return None,
    };
    let parts = array
        .elements
        .iter()
        .map(ArrayExpressionElement::as_expression)
        .collect::<Option<Vec<_>>>()?;
    Some((parts, separator))
}

fn separator_text(expression: &Expression<'_>) -> Option<String> {
    match member(expression) {
        Some((_, SEP)) => Some(SEPARATOR.to_string()),
        _ => text_of(expression),
    }
}

fn concatenated<'e, 'a>(
    call: &'e CallExpression<'a>,
    joins: impl Fn(&Expression<'a>) -> bool,
) -> Option<(&'e Expression<'a>, Vec<&'e Expression<'a>>)> {
    let (object, CONCAT) = member(&call.callee)? else {
        return None;
    };
    let text = matches!(
        object.without_parentheses(),
        Expression::StringLiteral(_) | Expression::TemplateLiteral(_)
    );
    if !text && !joins(object) {
        return None;
    }
    let parts = call
        .arguments
        .iter()
        .map(Argument::as_expression)
        .collect::<Option<Vec<_>>>()?;
    Some((object, parts))
}

fn format_fields<'e, 'a>(
    call: &'e CallExpression<'a>,
) -> Option<Vec<(&'e str, &'e Expression<'a>)>> {
    if callee_name(&call.callee) != Some(FORMAT) {
        return None;
    }
    let [only] = call.arguments.as_slice() else {
        return None;
    };
    let Some(Expression::ObjectExpression(object)) =
        only.as_expression().map(Expression::without_parentheses)
    else {
        return None;
    };
    object
        .properties
        .iter()
        .map(|property| match property {
            ObjectPropertyKind::ObjectProperty(property)
                if !property.computed && property.kind == PropertyKind::Init =>
            {
                let key = property.key.static_name()?;
                let key = key.as_js_str().as_str()?;
                let key = FORMAT_HEADS
                    .iter()
                    .chain(&FORMAT_TAILS)
                    .find(|field| **field == key)?;
                Some((*key, &property.value))
            }
            _ => None,
        })
        .collect()
}

fn field<'e, 'a>(fields: &[(&str, &'e Expression<'a>)], name: &str) -> Option<&'e Expression<'a>> {
    fields
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| *value)
}

impl<'a> Paths<'_, 'a, '_> {
    pub(super) fn pieces<'e>(&self, expression: &'e Expression<'a>) -> Option<Pieces<'e, 'a>> {
        let folds = match expression.without_parentheses() {
            Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => true,
            Expression::BinaryExpression(binary) => binary.operator == BinaryOperator::Addition,
            Expression::CallExpression(call) => self.folds_call(call),
            _ => false,
        };
        if !folds {
            return None;
        }
        let mut pieces = Pieces::default();
        self.fold(expression, &mut pieces);
        Some(pieces)
    }

    fn folds_call(&self, call: &CallExpression<'a>) -> bool {
        joined_parts(call).is_some()
            || concatenated(call, |object| self.dir(object)).is_some()
            || format_fields(call).is_some()
    }

    fn fold<'e>(&self, expression: &'e Expression<'a>, pieces: &mut Pieces<'e, 'a>) {
        let mut rights = Vec::new();
        let mut head = expression.without_parentheses();
        while let Expression::BinaryExpression(binary) = head {
            if binary.operator != BinaryOperator::Addition {
                break;
            }
            rights.push(&binary.right);
            head = binary.left.without_parentheses();
        }
        self.fold_one(head, pieces);
        for right in rights.into_iter().rev() {
            self.fold(right, pieces);
        }
    }

    fn fold_one<'e>(&self, expression: &'e Expression<'a>, pieces: &mut Pieces<'e, 'a>) {
        match expression {
            Expression::StringLiteral(text) => match text.value.as_str() {
                Some(text) => pieces.text(text),
                None => pieces.value(expression),
            },
            Expression::TemplateLiteral(template) => self.fold_template(template, pieces),
            Expression::CallExpression(call) if self.folds_call(call) => {
                self.fold_call(call, pieces)
            }
            other if self.dir(other) => pieces.list.push(Piece::Dir),
            other if member(other).is_some_and(|(_, key)| key == SEP) => pieces.text(SEPARATOR),
            _ => pieces.value(expression),
        }
    }

    fn fold_template<'e>(&self, template: &'e TemplateLiteral<'a>, pieces: &mut Pieces<'e, 'a>) {
        for (index, quasi) in template.quasis.iter().enumerate() {
            if let Some(text) = quasi.value.cooked.and_then(|cooked| cooked.as_str()) {
                pieces.text(text);
            }
            if let Some(expression) = template.expressions.get(index) {
                self.fold(expression, pieces);
            }
        }
    }

    fn fold_call<'e>(&self, call: &'e CallExpression<'a>, pieces: &mut Pieces<'e, 'a>) {
        if let Some((parts, separator)) = joined_parts(call) {
            for (index, part) in parts.into_iter().enumerate() {
                if index > 0 {
                    pieces.text(&separator);
                }
                self.fold(part, pieces);
            }
            return;
        }
        if let Some((head, parts)) = concatenated(call, |object| self.dir(object)) {
            self.fold(head, pieces);
            for part in parts {
                self.fold(part, pieces);
            }
            return;
        }
        if let Some(fields) = format_fields(call) {
            self.fold_format(&fields, pieces);
        }
    }

    fn fold_format<'e>(&self, fields: &[(&str, &'e Expression<'a>)], pieces: &mut Pieces<'e, 'a>) {
        let head = FORMAT_HEADS.iter().find_map(|name| field(fields, name));
        if let Some(head) = head {
            self.fold(head, pieces);
        }
        if field(fields, FORMAT_DIR).is_some() {
            pieces.text(SEPARATOR);
        }
        let tails = match field(fields, FORMAT_TAILS[0]) {
            Some(base) => vec![base],
            None => FORMAT_TAILS[1..]
                .iter()
                .filter_map(|name| field(fields, name))
                .collect(),
        };
        for tail in tails {
            self.fold(tail, pieces);
        }
    }

    fn dir(&self, expression: &Expression<'a>) -> bool {
        if self.global(expression, DIRNAME) {
            return true;
        }
        if let Expression::CallExpression(call) = expression {
            return call.arguments.is_empty()
                && matches!(member(&call.callee), Some((object, CWD)) if self.global(object, PROCESS));
        }
        match member(expression) {
            Some((Expression::ImportMeta(_), META_DIR)) => true,
            Some((object, MODULE_DIR)) => self.global(object, MODULE),
            _ => false,
        }
    }
}
