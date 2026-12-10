use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::bindings::resolved_symbol;

const GLOBAL_OBJECTS: [&str; 4] = ["globalThis", "window", "self", "global"];
const ALIAS_KEYS: [&str; 7] = [
    "globalThis",
    "window",
    "self",
    "global",
    "frames",
    "parent",
    "top",
];

pub(crate) struct GlobalWrites {
    refs: usize,
    members: usize,
    keys: FxHashSet<String>,
    key_symbols: Vec<SymbolId>,
    unknown: bool,
}

impl GlobalWrites {
    pub(crate) fn of(program: &Program<'_>, scoping: &Scoping) -> Self {
        let mut scan = Scan {
            scoping,
            this_global: true,
            same: None,
            found: GlobalWrites {
                refs: 0,
                members: 0,
                keys: FxHashSet::default(),
                key_symbols: Vec::new(),
                unknown: false,
            },
        };
        scan.visit_program(program);
        scan.found
    }

    pub(crate) fn leave(&self, name: &str, texts: &FxHashMap<SymbolId, String>) -> bool {
        let keys_plain = self.key_symbols.iter().all(|symbol| {
            texts
                .get(symbol)
                .is_some_and(|text| !ALIAS_KEYS.contains(&text.as_str()))
        });
        !self.unknown && !self.keys.contains(name) && self.refs == self.members && keys_plain
    }
}

struct Scan<'s> {
    scoping: &'s Scoping,
    this_global: bool,
    same: Option<(Span, &'s str)>,
    found: GlobalWrites,
}

enum Key<'k> {
    Named(&'k str),
    Symbol(SymbolId),
    Unknown,
}

impl<'s> Scan<'s> {
    fn global_object(&self, expr: &Expression<'_>) -> bool {
        match expr.without_parentheses() {
            Expression::Identifier(id) => {
                GLOBAL_OBJECTS.contains(&id.name.as_str())
                    && resolved_symbol(id, self.scoping).is_none()
            }
            Expression::ThisExpression(_) => self.this_global,
            _ => false,
        }
    }

    fn key<'k>(&self, member: &'k MemberExpression<'_>) -> Key<'k> {
        match member {
            MemberExpression::StaticMemberExpression(member) => {
                Key::Named(member.property.name.as_str())
            }
            MemberExpression::ComputedMemberExpression(member) => {
                match member.expression.without_parentheses() {
                    Expression::StringLiteral(key) => {
                        key.value.as_str().map_or(Key::Unknown, Key::Named)
                    }
                    Expression::Identifier(id) => {
                        resolved_symbol(id, self.scoping).map_or(Key::Unknown, Key::Symbol)
                    }
                    _ => Key::Unknown,
                }
            }
            MemberExpression::PrivateFieldExpression(_) => Key::Unknown,
        }
    }

    fn root_name(&self, expr: &Expression<'_>) -> Option<&'s str> {
        let Expression::Identifier(id) = expr.without_parentheses() else {
            return None;
        };
        let symbol = resolved_symbol(id, self.scoping)?;
        (self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id())
            .then(|| self.scoping.symbol_name(symbol))
    }

    fn written(&mut self, member: &MemberExpression<'_>) {
        if !self.global_object(member.object()) {
            return;
        }
        let same = self
            .same
            .filter(|(span, _)| *span == member.span())
            .map(|(_, name)| name);
        match self.key(member) {
            Key::Named(key) if same == Some(key) => {}
            Key::Named(key) => {
                self.found.keys.insert(key.to_string());
            }
            Key::Symbol(_) | Key::Unknown => self.found.unknown = true,
        }
    }

    fn read(&mut self, member: &MemberExpression<'_>) {
        if !self.global_object(member.object()) {
            return;
        }
        match self.key(member) {
            Key::Named(key) if ALIAS_KEYS.contains(&key) => {}
            Key::Named(_) => self.found.members += 1,
            Key::Symbol(symbol) => {
                self.found.key_symbols.push(symbol);
                self.found.members += 1;
            }
            Key::Unknown => {}
        }
    }

    fn with_this<T>(&mut self, this_global: bool, visit: impl FnOnce(&mut Self) -> T) -> T {
        let outer = std::mem::replace(&mut self.this_global, this_global);
        let result = visit(self);
        self.this_global = outer;
        result
    }
}

impl<'a> Visit<'a> for Scan<'_> {
    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let strict = it
            .scope_id
            .get()
            .is_none_or(|scope| self.scoping.scope_flags(scope).is_strict_mode());
        self.with_this(!strict, |scan| walk::walk_function(scan, it, flags));
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        self.with_this(false, |scan| walk::walk_class(scan, it));
    }

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        if self.this_global {
            self.found.refs += 1;
        }
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if GLOBAL_OBJECTS.contains(&it.name.as_str()) && resolved_symbol(it, self.scoping).is_none()
        {
            self.found.refs += 1;
        }
    }

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        self.read(it);
        walk::walk_member_expression(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        let outer = self.same.take();
        if it.operator == AssignmentOperator::Assign {
            if let (Some(member), Some(name)) = (
                it.left
                    .as_simple_assignment_target()
                    .and_then(SimpleAssignmentTarget::as_member_expression),
                self.root_name(&it.right),
            ) {
                self.same = Some((member.span(), name));
            }
        }
        self.visit_assignment_target(&it.left);
        self.same = outer;
        self.visit_expression(&it.right);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let Some(member) = it.as_member_expression() {
            self.written(member);
        }
        walk::walk_simple_assignment_target(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Delete {
            if let Some(member) = it.argument.without_parentheses().as_member_expression() {
                self.written(member);
            }
        }
        walk::walk_unary_expression(self, it);
    }
}
