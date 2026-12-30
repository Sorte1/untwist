use super::facts::Kind;
use super::*;

const DEEPEST_TEXT: usize = 4;
const TIMERS: [&str; 2] = ["setTimeout", "setInterval"];
const RUNNING_METHODS: [&str; 8] = [
    "eval",
    "Function",
    "execScript",
    "setTimeout",
    "setInterval",
    "runInThisContext",
    "_compile",
    "compileFunction",
];
const FORWARDERS: [&str; 3] = ["call", "apply", "bind"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Runner {
    Every,
    First,
}

impl Reads<'_> {
    fn runner(&self, callee: &Expression<'_>) -> Option<Runner> {
        let callee = callee.without_parentheses();
        if self.facts.runs_code(callee) {
            return Some(Runner::Every);
        }
        if self.facts.is_unbound(callee, &TIMERS) {
            return Some(Runner::First);
        }
        let member = callee.as_member_expression()?;
        let name = self.facts.member_name(member)?;
        match name.as_str() {
            CONSTRUCTOR => {
                (self.facts.kind(member.object()) != Kind::Data).then_some(Runner::Every)
            }
            name if TIMERS.contains(&name) => Some(Runner::First),
            name if RUNNING_METHODS.contains(&name) => Some(Runner::Every),
            name if FORWARDERS.contains(&name) => {
                self.runner(member.object()).map(|_| Runner::Every)
            }
            _ => None,
        }
    }

    pub(super) fn run_as_code(&mut self, callee: &Expression<'_>, arguments: &[Argument<'_>]) {
        let Some(runner) = self.runner(callee) else {
            return;
        };
        let taken = match runner {
            Runner::Every => arguments.len(),
            Runner::First => 1,
        };
        for argument in arguments.iter().take(taken) {
            match argument.as_expression() {
                Some(argument) => self.code(argument),
                None => self.found.reads = true,
            }
        }
    }

    fn code(&mut self, argument: &Expression<'_>) {
        if let Some(text) = self.facts.text(argument) {
            self.text_run(&text);
            return;
        }
        let harmless = match argument.without_parentheses() {
            Expression::BinaryExpression(binary) => binary.operator != BinaryOperator::Addition,
            Expression::TemplateLiteral(_) | Expression::ArrayExpression(_) => false,
            Expression::ThisExpression(_) => true,
            other => self.facts.kind(other) != Kind::Unknown,
        };
        self.found.reads |= !harmless;
    }

    fn text_run(&mut self, text: &str) {
        let wrapped = format!("(function(){{{text}\n}})");
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, &wrapped);
        let found = match has_error(&parsed.diagnostics) || self.depth >= DEEPEST_TEXT {
            true => named_in(text),
            false => reads_of(&parsed.program, self.depth + 1),
        };
        self.found = self.found.joined(found);
    }
}

fn named_in(text: &str) -> StaticsReads {
    let named = text.contains(REGEXP) || STATICS.iter().any(|name| text.contains(name));
    match named {
        true => StaticsReads::EVERY,
        false => StaticsReads::default(),
    }
}
