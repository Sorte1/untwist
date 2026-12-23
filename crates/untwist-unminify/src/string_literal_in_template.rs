use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_span::Span;
use oxc_str::{JSStr, Str};
use oxc_traverse::Ancestor;
use untwist_core::pass::{Cx, ExpressionKind, ExpressionVariants, Interest, Locality, Pass};
use untwist_core::printed_slot::{quotes_chain, quotes_text};
use untwist_core::semantic::builtins::{Reliance, Unpatched};

use crate::template_literals::{convert_concat_call, is_ordered_concat_call};

static RELIED_ON: Reliance = Reliance {
    roots: &["String"],
    members: &[
        ("String", false, &["prototype"]),
        ("String", true, &["concat"]),
    ],
};

const ACTED_ON_EXPRESSIONS: ExpressionVariants =
    ExpressionVariants::of(&[ExpressionKind::CallExpression]);

pub struct StringLiteralInTemplate {
    unpatched: Unpatched,
    calls_retired: bool,
    rounds: u32,
    saw_candidate: bool,
}

impl Default for StringLiteralInTemplate {
    fn default() -> Self {
        Self {
            unpatched: Unpatched::new(&RELIED_ON),
            calls_retired: false,
            rounds: 0,
            saw_candidate: false,
        }
    }
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(StringLiteralInTemplate::default())
}

impl StringLiteralInTemplate {
    fn unpatched_concat(&mut self, cx: &mut Cx<'_, '_>) -> bool {
        if cx.opts.string_concat_refused.is_marked() {
            return false;
        }
        let holds = self.unpatched.holds(cx);
        if !holds && self.unpatched.decided() {
            cx.opts.string_concat_refused.mark();
            self.calls_retired = true;
        }
        holds
    }
}

fn converts_concat_calls(cx: &Cx<'_, '_>) -> bool {
    cx.opts.extended && !cx.opts.unsafe_transforms
}

fn constant(template: &TemplateLiteral<'_>) -> bool {
    template
        .expressions
        .iter()
        .all(|expr| matches!(expr, Expression::StringLiteral(_)))
}

pub(crate) fn escape_template(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '`' => out.push_str("\\`"),
            '$' => out.push_str("\\$"),
            '\0' => out.push_str("\\x00"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{b}' => out.push_str("\\v"),
            other => out.push(other),
        }
    }
    out
}

fn escaped_at(text: &str, index: usize) -> bool {
    text.as_bytes()[..index]
        .iter()
        .rev()
        .take_while(|&&byte| byte == b'\\')
        .count()
        % 2
        == 1
}

pub(crate) fn join_raw(head: &mut String, tail: &str) {
    let len = head.len();
    match tail.as_bytes().first() {
        Some(b'{') if head.ends_with('$') && !escaped_at(head, len - 1) => {
            head.truncate(len - 1);
            head.push_str("\\$");
        }
        Some(b'0'..=b'9') if head.ends_with("\\0") && escaped_at(head, len - 1) => {
            head.truncate(len - 2);
            head.push_str("\\x00");
        }
        Some(b'\n') if head.ends_with('\r') => {
            head.truncate(len - 1);
            head.push('\n');
        }
        _ => {}
    }
    head.push_str(tail);
}

struct Pending<'a> {
    span: Span,
    raw: String,
    cooked: Option<String>,
    tail: bool,
    lone: Option<JSStr<'a>>,
}

fn lone_cooked<'a>(element: &TemplateElement<'a>) -> Option<JSStr<'a>> {
    element
        .value
        .cooked
        .filter(|text| text.has_lone_surrogate())
}

impl<'a> Pending<'a> {
    fn start(element: &TemplateElement<'a>) -> Self {
        Self {
            span: element.span,
            raw: element.value.raw.as_str().to_string(),
            cooked: element
                .value
                .cooked
                .and_then(|text| text.as_str())
                .map(str::to_string),
            tail: element.tail,
            lone: lone_cooked(element),
        }
    }

    fn append_literal(&mut self, text: &str) {
        join_raw(&mut self.raw, &escape_template(text));
        if let Some(cooked) = &mut self.cooked {
            cooked.push_str(text);
        }
    }

    fn merge(&mut self, element: &TemplateElement<'a>) {
        join_raw(&mut self.raw, element.value.raw.as_str());
        match element.value.cooked.and_then(|text| text.as_str()) {
            Some(text) => {
                if let Some(cooked) = &mut self.cooked {
                    cooked.push_str(text);
                }
            }
            None => self.cooked = None,
        }
        self.span = Span::new(self.span.start, element.span.end);
        self.tail = element.tail;
        self.lone = self.lone.or(lone_cooked(element));
    }

    fn build(self, cx: &mut Cx<'a, '_>) -> TemplateElement<'a> {
        let cooked = match self.lone {
            Some(text) => Some(text),
            None => self.cooked.map(|text| Str::from_str_in(&text, cx).into()),
        };
        let value = TemplateElementValue {
            raw: Str::from_str_in(&self.raw, cx),
            cooked,
        };
        TemplateElement::new(self.span, value, self.tail, cx)
    }
}

impl<'a> Pass<'a> for StringLiteralInTemplate {
    fn name(&self) -> &'static str {
        "string-literal-in-template-literal"
    }

    fn locality(&self) -> Locality {
        Locality::Neutral
    }

    fn interest(&self) -> Interest {
        (Interest::ENTER_PROGRAM | Interest::EXIT_EXPRESSION).on_expressions(ACTED_ON_EXPRESSIONS)
            | Interest::EXIT_TEMPLATE_LITERAL
    }

    fn retired(&self) -> Interest {
        if self.calls_retired {
            Interest::EXIT_EXPRESSION
        } else {
            Interest::NONE
        }
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        let idle = self.rounds > 0 && !self.saw_candidate;
        self.rounds += 1;
        self.saw_candidate = false;
        self.calls_retired = self.calls_retired
            || idle
            || !converts_concat_calls(cx)
            || cx.opts.string_concat_refused.is_marked();
        if self.calls_retired {
            return;
        }
        self.unpatched.learn(program, cx);
        if self.unpatched.decided() {
            self.unpatched_concat(cx);
        }
    }

    fn exit_expression(&mut self, node: &mut Expression<'a>, cx: &mut Cx<'a, '_>) {
        if !converts_concat_calls(cx)
            || !is_ordered_concat_call(node)
            || quotes_chain(cx.tcx, "concat")
        {
            return;
        }
        self.saw_candidate = true;
        if !self.unpatched_concat(cx) {
            return;
        }
        if convert_concat_call(node, cx) {
            cx.changed();
        }
    }

    fn exit_template_literal(&mut self, node: &mut TemplateLiteral<'a>, cx: &mut Cx<'a, '_>) {
        if node.quasis.len() != node.expressions.len() + 1 {
            return;
        }
        if matches!(cx.tcx.parent(), Ancestor::TaggedTemplateExpressionQuasi(_)) {
            return;
        }
        if !node
            .expressions
            .iter()
            .any(|expr| matches!(expr, Expression::StringLiteral(_)))
            || quotes_text(cx.tcx, cx.opts.unsafe_transforms || constant(node))
        {
            return;
        }
        let quasis = std::mem::replace(&mut node.quasis, AVec::new_in(cx));
        let expressions = std::mem::replace(&mut node.expressions, AVec::new_in(cx));
        let mut quasis = quasis.into_iter();
        let Some(first) = quasis.next() else {
            return;
        };
        let mut pending = Pending::start(&first);
        let mut inlined = 0usize;
        for (expr, next) in expressions.into_iter().zip(quasis) {
            match expr {
                Expression::StringLiteral(literal)
                    if !literal.value.has_lone_surrogate()
                        && pending.lone.is_none()
                        && lone_cooked(&next).is_none() =>
                {
                    pending.append_literal(literal.value.as_str().unwrap_or_default());
                    pending.merge(&next);
                    inlined += 1;
                }
                other => {
                    let built = pending.build(cx);
                    node.quasis.push(built);
                    node.expressions.push(other);
                    pending = Pending::start(&next);
                }
            }
        }
        let built = pending.build(cx);
        node.quasis.push(built);
        cx.changed_by(inlined);
    }
}
