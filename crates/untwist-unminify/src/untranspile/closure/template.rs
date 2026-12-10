use oxc_allocator::{TakeIn, Vec as AVec};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_str::{JSStr, Str};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;

use super::global::{is_site, is_user};
use super::runtime::{Key, Role, Runtime};

pub struct TemplateGate<'r> {
    pub runtime: &'r Runtime,
    pub first: Option<Key>,
    pub raw: Option<Key>,
}

pub struct Strings {
    pub cooked: Vec<String>,
    pub raw: Vec<String>,
}

fn hex(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, count: usize) -> Option<u32> {
    let mut value = 0;
    for _ in 0..count {
        value = value * 16 + chars.next()?.to_digit(16)?;
    }
    Some(value)
}

fn unicode(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<char> {
    if chars.peek() != Some(&'{') {
        return char::from_u32(hex(chars, 4)?);
    }
    chars.next();
    let mut value: u32 = 0;
    loop {
        let next = chars.next()?;
        if next == '}' {
            break;
        }
        value = value.checked_mul(16)?.checked_add(next.to_digit(16)?)?;
    }
    char::from_u32(value)
}

fn escape(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, out: &mut String) -> Option<()> {
    let found = chars.next()?;
    let cooked = match found {
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        'b' => '\u{8}',
        'f' => '\u{c}',
        'v' => '\u{b}',
        '0' if !chars.peek().is_some_and(char::is_ascii_digit) => '\0',
        'x' => char::from_u32(hex(chars, 2)?)?,
        'u' => unicode(chars)?,
        '\n' | '\u{2028}' | '\u{2029}' => return Some(()),
        '\r' => return None,
        digit if digit.is_ascii_digit() => return None,
        other => other,
    };
    out.push(cooked);
    Some(())
}

pub fn cook(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(found) = chars.next() {
        match found {
            '`' | '\r' => return None,
            '$' if chars.peek() == Some(&'{') => return None,
            '\\' => escape(&mut chars, &mut out)?,
            other => out.push(other),
        }
    }
    Some(out)
}

fn texts(expression: &Expression<'_>) -> Option<Vec<String>> {
    let Expression::ArrayExpression(array) = expression.without_parentheses() else {
        return None;
    };
    array
        .elements
        .iter()
        .map(|element| match element {
            ArrayExpressionElement::StringLiteral(literal) => {
                literal.value.as_str().map(str::to_string)
            }
            _ => None,
        })
        .collect()
}

fn helper<'k, 'a>(
    expression: &'k Expression<'a>,
    key: Option<&Key>,
    gate: &TemplateGate<'_>,
    scoping: &Scoping,
) -> Option<&'k [Argument<'a>]> {
    let Expression::CallExpression(call) = expression.without_parentheses() else {
        return None;
    };
    let fits = !call.optional && is_site(&call.callee, key?, gate.runtime, scoping);
    fits.then_some(call.arguments.as_slice())
}

fn strings(
    expression: &Expression<'_>,
    gate: &TemplateGate<'_>,
    scoping: &Scoping,
) -> Option<Strings> {
    if let Some([cooked]) = helper(expression, gate.first.as_ref(), gate, scoping) {
        let cooked = texts(cooked.as_expression()?)?;
        let same = cooked
            .iter()
            .all(|text| cook(text).as_deref() == Some(text.as_str()));
        return same.then(|| Strings {
            raw: cooked.clone(),
            cooked,
        });
    }
    let [cooked, raw] = helper(expression, gate.raw.as_ref(), gate, scoping)? else {
        return None;
    };
    let cooked = texts(cooked.as_expression()?)?;
    let raw = texts(raw.as_expression()?)?;
    let agree = cooked.len() == raw.len()
        && cooked
            .iter()
            .zip(&raw)
            .all(|(cooked, raw)| cook(raw).as_deref() == Some(cooked.as_str()));
    agree.then_some(Strings { cooked, raw })
}

fn single_call(symbol: SymbolId, scoping: &Scoping) -> bool {
    let references = scoping.get_resolved_reference_ids(symbol);
    references.len() == 1
        && references
            .iter()
            .all(|reference| scoping.get_reference(*reference).is_read())
}

fn runs_code(statement: &Statement<'_>, gate: &TemplateGate<'_>, scoping: &Scoping) -> bool {
    if !is_user(statement, gate.runtime) {
        return false;
    }
    match statement {
        Statement::FunctionDeclaration(_) | Statement::EmptyStatement(_) => false,
        Statement::VariableDeclaration(declaration) => {
            !declaration.declarations.iter().all(|declarator| {
                declarator
                    .init
                    .as_ref()
                    .is_some_and(|init| strings(init, gate, scoping).is_some())
            })
        }
        _ => true,
    }
}

pub fn plan(
    program: &Program<'_>,
    gate: &TemplateGate<'_>,
    scoping: &Scoping,
) -> FxHashMap<SymbolId, Strings> {
    let mut out = FxHashMap::default();
    for statement in &program.body {
        if runs_code(statement, gate, scoping) {
            break;
        }
        let Statement::VariableDeclaration(declaration) = statement else {
            continue;
        };
        for declarator in &declaration.declarations {
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                continue;
            };
            let (Some(symbol), Some(init)) = (id.symbol_id.get(), declarator.init.as_ref()) else {
                continue;
            };
            if !single_call(symbol, scoping) {
                continue;
            }
            if let Some(found) = strings(init, gate, scoping) {
                out.insert(symbol, found);
            }
        }
    }
    out
}

fn element<'a>(cooked: &str, raw: &str, tail: bool, cx: &Cx<'a, '_>) -> TemplateElement<'a> {
    let value = TemplateElementValue {
        raw: Str::from_str_in(raw, cx),
        cooked: Some(JSStr::from_str_in(cooked, cx)),
    };
    TemplateElement::new(SPAN, value, tail, cx)
}

fn tag_fits(
    callee: &Expression<'_>,
    tags: Option<&FxHashSet<SymbolId>>,
    scoping: &Scoping,
) -> bool {
    let Some(tags) = tags else {
        return true;
    };
    let Expression::Identifier(id) = callee else {
        return false;
    };
    id.reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
        .is_some_and(|symbol| tags.contains(&symbol))
}

pub fn tagged<'a>(
    expression: &mut Expression<'a>,
    plans: &FxHashMap<SymbolId, Strings>,
    tags: Option<&FxHashSet<SymbolId>>,
    scoping: &Scoping,
    cx: &Cx<'a, '_>,
) -> Option<SymbolId> {
    let Expression::CallExpression(call) = expression else {
        return None;
    };
    if !tag_fits(&call.callee, tags, scoping) {
        return None;
    }
    let Some(Argument::Identifier(first)) = call.arguments.first() else {
        return None;
    };
    let symbol = scoping
        .get_reference(first.reference_id.get()?)
        .symbol_id()?;
    let found = plans.get(&symbol)?;
    let values = call.arguments.len() - 1;
    let plain = !call.optional
        && values + 1 == found.cooked.len()
        && call.arguments.iter().skip(1).all(Argument::is_expression);
    if !plain {
        return None;
    }
    let mut expressions = AVec::new_in(cx);
    for argument in call.arguments.iter_mut().skip(1) {
        expressions.push(argument.as_expression_mut()?.take_in(cx));
    }
    let last = found.cooked.len() - 1;
    let quasis = AVec::from_iter_in(
        found
            .cooked
            .iter()
            .zip(&found.raw)
            .enumerate()
            .map(|(at, (cooked, raw))| element(cooked, raw, at == last, cx)),
        cx,
    );
    let quasi = TemplateLiteral::new(SPAN, quasis, expressions, cx);
    let tag = call.callee.take_in(cx);
    *expression = Expression::new_tagged_template_expression(SPAN, tag, None, quasi, cx);
    Some(symbol)
}

fn ready_key(runtime: &Runtime, role: Role, at: usize) -> Option<Key> {
    let (key, ready) = runtime.role(role)?;
    (ready <= at).then(|| key.clone())
}

pub fn template_temps(
    statement: &Statement<'_>,
    at: usize,
    runtime: &Runtime,
    scoping: &Scoping,
) -> bool {
    let Statement::VariableDeclaration(declaration) = statement else {
        return false;
    };
    let gate = TemplateGate {
        runtime,
        first: ready_key(runtime, Role::TemplateFirst, at),
        raw: ready_key(runtime, Role::TemplateRaw, at),
    };
    declaration.kind == VariableDeclarationKind::Var
        && declaration.declarations.iter().all(|declarator| {
            matches!(declarator.id, BindingPattern::BindingIdentifier(_))
                && declarator
                    .init
                    .as_ref()
                    .is_some_and(|init| literal_strings(init, &gate, scoping))
        })
}

fn literal_strings(
    expression: &Expression<'_>,
    gate: &TemplateGate<'_>,
    scoping: &Scoping,
) -> bool {
    let first = helper(expression, gate.first.as_ref(), gate, scoping)
        .is_some_and(|arguments| arguments.len() == 1);
    let raw = helper(expression, gate.raw.as_ref(), gate, scoping)
        .is_some_and(|arguments| arguments.len() == 2);
    let Expression::CallExpression(call) = expression.without_parentheses() else {
        return false;
    };
    (first || raw)
        && call
            .arguments
            .iter()
            .all(|argument| argument.as_expression().and_then(texts).is_some())
}
