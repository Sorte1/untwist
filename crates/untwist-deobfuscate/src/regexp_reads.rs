use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast::AstKind;
use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::parse::{has_error, parse_program};
use untwist_core::semantic::build_scoping;
use untwist_core::semantic::builtins::{scan_outside_with_regexp_statics, Builtins, Reliance};
use untwist_core::semantic::has_module_syntax;
use untwist_core::visit_js::{walk_js, VisitJs};

mod holders;

const REGEXP: &str = "RegExp";
const CONSTRUCTOR: &str = "constructor";
const REFLECTORS: [&str; 2] = ["Object", "Reflect"];
const STATICS: [&str; 19] = [
    "$1",
    "$2",
    "$3",
    "$4",
    "$5",
    "$6",
    "$7",
    "$8",
    "$9",
    "$_",
    "$&",
    "$+",
    "$`",
    "$'",
    "input",
    "lastMatch",
    "lastParen",
    "leftContext",
    "rightContext",
];
static RELIANCE: Reliance = Reliance {
    roots: &[REGEXP],
    members: &[],
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StaticsReads {
    is_reachable: bool,
    is_named: bool,
    is_direct: bool,
}

impl StaticsReads {
    const EVERY: Self = Self {
        is_reachable: true,
        is_named: true,
        is_direct: true,
    };

    pub fn of(code: &str) -> Self {
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, code);
        if has_error(&parsed.diagnostics) {
            return Self::EVERY;
        }
        let program = &parsed.program;
        let scoping = build_scoping(program).scoping;
        let mut reads = Reads {
            scoping: &scoping,
            holders: holders::of(program, &scoping),
            is_named: false,
            is_direct: false,
        };
        reads.visit_program(program);
        Self {
            is_reachable: is_reachable(program, &scoping),
            is_named: reads.is_named,
            is_direct: reads.is_direct,
        }
    }

    pub fn joined(self, other: Self) -> Self {
        Self {
            is_reachable: self.is_reachable || other.is_reachable,
            is_named: self.is_named || other.is_named,
            is_direct: self.is_direct || other.is_direct,
        }
    }

    pub fn possible(self) -> bool {
        self.is_direct || (self.is_reachable && self.is_named)
    }
}

fn is_reachable(program: &Program<'_>, scoping: &Scoping) -> bool {
    let is_module = has_module_syntax(program) || program.source_type.is_module();
    let skipped = FxHashSet::default();
    scan_outside_with_regexp_statics(program, scoping, is_module, &RELIANCE, (&skipped, None))
        != Builtins::Intact
}

struct Reads<'s> {
    scoping: &'s Scoping,
    holders: FxHashSet<SymbolId>,
    is_named: bool,
    is_direct: bool,
}

fn symbol_of(scoping: &Scoping, id: &IdentifierReference<'_>) -> Option<SymbolId> {
    scoping.get_reference(id.reference_id.get()?).symbol_id()
}

fn member_name<'e>(member: &'e MemberExpression<'_>) -> Option<&'e str> {
    match member {
        MemberExpression::StaticMemberExpression(named) => Some(named.property.name.as_str()),
        MemberExpression::ComputedMemberExpression(computed) => match &computed.expression {
            Expression::StringLiteral(key) => key.value.as_str(),
            _ => None,
        },
        MemberExpression::PrivateFieldExpression(_) => None,
    }
}

fn is_unknown_key(key: &Expression<'_>) -> bool {
    !matches!(
        key.without_parentheses(),
        Expression::StringLiteral(_) | Expression::NumericLiteral(_)
    )
}

fn is_named_in(text: &str) -> bool {
    text.contains(REGEXP)
        || (text.contains('\\') && text.contains(CONSTRUCTOR))
        || STATICS.iter().any(|name| text.contains(name))
}

impl Reads<'_> {
    fn is_regexp(&self, expression: &Expression<'_>) -> bool {
        match expression.without_parentheses() {
            Expression::Identifier(id) => match symbol_of(self.scoping, id) {
                Some(symbol) => self.holders.contains(&symbol),
                None => id.name == REGEXP,
            },
            other => holders::is_member(other),
        }
    }

    fn call(&mut self, call: &CallExpression<'_>) {
        let reflects = call
            .callee
            .without_parentheses()
            .as_member_expression()
            .is_some_and(|member| {
                matches!(
                    member.object().without_parentheses(),
                    Expression::Identifier(id) if REFLECTORS.contains(&id.name.as_str())
                )
            });
        self.is_direct |= reflects
            && call
                .arguments
                .iter()
                .filter_map(Argument::as_expression)
                .any(|argument| self.is_regexp(argument));
    }

    fn judge(&mut self, kind: AstKind<'_>) {
        match kind {
            AstKind::IdentifierName(name) => self.name(name.name.as_str()),
            AstKind::IdentifierReference(id) => self.name(id.name.as_str()),
            AstKind::BindingIdentifier(id) => self.name(id.name.as_str()),
            AstKind::PrivateIdentifier(id) => self.name(id.name.as_str()),
            AstKind::RegExpLiteral(regexp) => {
                self.text(Some(regexp.regex.pattern.text.as_str()));
            }
            AstKind::StringLiteral(text) => self.text(text.value.as_str()),
            AstKind::TemplateElement(text) => {
                self.text(text.value.cooked.as_ref().and_then(|text| text.as_str()));
            }
            AstKind::ComputedMemberExpression(member) => {
                self.is_direct |=
                    is_unknown_key(&member.expression) && self.is_regexp(&member.object);
            }
            AstKind::VariableDeclarator(declarator) => {
                self.is_direct |= !matches!(declarator.id, BindingPattern::BindingIdentifier(_))
                    && declarator
                        .init
                        .as_ref()
                        .is_some_and(|init| self.is_regexp(init));
            }
            AstKind::AssignmentExpression(assign) => {
                self.is_direct |=
                    matches!(assign.left, AssignmentTarget::ObjectAssignmentTarget(_))
                        && self.is_regexp(&assign.right);
            }
            AstKind::SpreadElement(spread) => self.is_direct |= self.is_regexp(&spread.argument),
            AstKind::ForInStatement(each) => self.is_direct |= self.is_regexp(&each.right),
            AstKind::CallExpression(call) => self.call(call),
            _ => {}
        }
    }

    fn name(&mut self, name: &str) {
        self.is_named |= STATICS.contains(&name);
    }

    fn text(&mut self, text: Option<&str>) {
        self.is_named |= text.is_none_or(is_named_in);
    }
}

impl<'a> VisitJs<'a> for Reads<'_> {
    untwist_core::hooks!(enter_node, visit_expression);

    fn enter_node(&mut self, kind: AstKind<'a>) {
        self.judge(kind);
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        untwist_eval::stack::maybe_grow(|| walk_js::walk_expression(self, it));
    }
}

#[cfg(test)]
mod tests;
