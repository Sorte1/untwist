use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolFlags;

use crate::semantic::AnnexBWrites;

use super::allow::{Root, BUILTIN_ROOTS};
use super::modules::LOADERS;
use super::reach::{
    call_of, key_of, member_of, Key, FORWARDING_KEYS, PROTOTYPE_READER_NAMES, RECEIVER_METHODS,
};
use super::{Scan, DEFINERS, LEGACY_DEFINERS, PRIMITIVE_GLOBALS, REFLECT};

const GLOBAL_THIS: &str = "globalThis";

const CONSOLE: &str = "console";

const REQUIRE: &str = "require";

const QUIET_MODULES: [&str; 4] = ["path", "node:path", "url", "node:url"];

const REFLECT_GET: &str = "get";

const OBJECT: &str = "Object";

const GET_PROTOTYPE_OF: &str = "getPrototypeOf";

const PROTOTYPE: &str = "prototype";

const PRINTERS: [&str; 5] = ["log", "info", "warn", "error", "debug"];

const MORE_BUILTINS: [&str; 10] = [
    "RangeError",
    "ReferenceError",
    "SyntaxError",
    "EvalError",
    "URIError",
    "AggregateError",
    "parseInt",
    "parseFloat",
    "isNaN",
    "isFinite",
];

fn is_language_name(name: &str) -> bool {
    BUILTIN_ROOTS.contains(&name)
        || PRIMITIVE_GLOBALS.contains(&name)
        || MORE_BUILTINS.contains(&name)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Question {
    Receivers,
    Names,
}

struct Closed<'c, 's> {
    scan: &'c Scan<'s>,
    question: Question,
    copied: Option<Span>,
    strict: bool,
    own_receiver: bool,
    open: bool,
}

pub(super) fn never_hands_out_the_global_object(scan: &Scan<'_>) -> bool {
    !scan.module
        && !crate::semantic::other_inputs_given()
        && only_language_names(scan, Question::Receivers)
        && !declares_a_script_global(scan)
        && opens_nowhere(scan, Question::Receivers)
}

pub(super) fn never_writes_a_global_by_another_name(scan: &Scan<'_>) -> bool {
    scan.local_top
        || (only_language_names(scan, Question::Names) && opens_nowhere(scan, Question::Names))
}

fn opens_nowhere(scan: &Scan<'_>, question: Question) -> bool {
    let mut closed = Closed {
        scan,
        question,
        copied: None,
        strict: crate::semantic::program_is_strict(scan.program),
        own_receiver: false,
        open: false,
    };
    closed.visit_program(scan.program);
    !closed.open
}

fn declares_a_script_global(scan: &Scan<'_>) -> bool {
    let root = scan.scoping.root_scope_id();
    let declared = scan.scoping.get_bindings(root).iter().any(|(_, symbol)| {
        scan.scoping
            .symbol_flags(*symbol)
            .intersects(SymbolFlags::FunctionScopedVariable | SymbolFlags::Function)
    });
    declared
        || AnnexBWrites::of(scan.program, scan.scoping)
            .functions()
            .iter()
            .any(|function| function.var_scope == root)
}

fn only_language_names(scan: &Scan<'_>, question: Question) -> bool {
    scan.scoping
        .root_unresolved_references()
        .iter()
        .all(|(name, references)| {
            let name = name.as_str();
            let known = name == GLOBAL_THIS
                || name == CONSOLE
                || (name == REQUIRE && question == Question::Names)
                || is_language_name(name);
            known
                && !references
                    .iter()
                    .any(|reference| scan.scoping.get_reference(*reference).is_write())
        })
}

impl Closed<'_, '_> {
    fn is_global_name(&self, expression: &Expression<'_>, name: &str) -> bool {
        matches!(
            expression.without_parentheses(),
            Expression::Identifier(id) if self.scan.global_named(id, &[name])
        )
    }

    fn key_name(&self, key: Key<'_>) -> Option<String> {
        match key {
            Key::Name(name) => Some(name.to_string()),
            Key::Unknown(expression) => self.scan.known_key(expression),
            Key::Other => None,
        }
    }

    fn is_console(&self, expression: &Expression<'_>) -> bool {
        if self.is_global_name(expression, CONSOLE) {
            return true;
        }
        member_of(expression).is_some_and(|(object, key)| {
            self.is_global_name(object, GLOBAL_THIS)
                && self.key_name(key).is_some_and(|name| name == CONSOLE)
        })
    }

    fn reads_the_language(&self, object: &Expression<'_>, key: Key<'_>) -> bool {
        self.is_global_name(object, GLOBAL_THIS)
            && self
                .key_name(key)
                .is_some_and(|name| is_language_name(&name))
    }

    fn reads_a_printer(&self, object: &Expression<'_>, key: Key<'_>) -> bool {
        self.is_console(object)
            && self
                .key_name(key)
                .is_some_and(|name| PRINTERS.contains(&name.as_str()))
    }

    fn reads_a_global(&self, object: &Expression<'_>, key: Key<'_>) -> bool {
        self.reads_the_language(object, key) || self.reads_a_printer(object, key)
    }

    fn is_primitive_name(&self, key: Key<'_>) -> bool {
        self.key_name(key)
            .is_some_and(|name| PRIMITIVE_GLOBALS.contains(&name.as_str()))
    }

    fn is_primitive_slot(&self, member: &MemberExpression<'_>) -> bool {
        match member {
            MemberExpression::StaticMemberExpression(member) => {
                self.is_primitive_name(Key::Name(member.property.name.as_str()))
            }
            MemberExpression::ComputedMemberExpression(member) => {
                self.is_primitive_name(key_of(&member.expression))
            }
            MemberExpression::PrivateFieldExpression(_) => false,
        }
    }

    fn visit_primitive_owner(&mut self, object: &Expression<'_>) {
        match object.without_parentheses() {
            Expression::ConditionalExpression(choice) => {
                self.visit_expression(&choice.test);
                self.visit_primitive_owner(&choice.consequent);
                self.visit_primitive_owner(&choice.alternate);
            }
            Expression::LogicalExpression(logical) => {
                self.visit_primitive_owner(&logical.left);
                self.visit_primitive_owner(&logical.right);
            }
            owner if self.is_global_name(owner, GLOBAL_THIS) => {}
            owner => self.visit_expression(owner),
        }
    }

    fn copies_a_binding(&self, assignment: &AssignmentExpression<'_>) -> Option<Span> {
        let member = assignment
            .left
            .as_simple_assignment_target()?
            .as_member_expression()?;
        let MemberExpression::StaticMemberExpression(target) = member else {
            return None;
        };
        let Expression::Identifier(value) = assignment.right.without_parentheses() else {
            return None;
        };
        let scoping = self.scan.scoping;
        let own = value
            .reference_id
            .get()
            .and_then(|reference| scoping.get_reference(reference).symbol_id())
            .is_some_and(|symbol| scoping.symbol_scope_id(symbol) == scoping.root_scope_id());
        let same = self.question == Question::Names
            && assignment.operator == AssignmentOperator::Assign
            && own
            && value.name == target.property.name
            && self.is_global_name(&target.object, GLOBAL_THIS);
        same.then_some(target.span)
    }

    fn receives_the_global_object(&self) -> bool {
        self.question == Question::Names || !self.own_receiver
    }

    fn touches_a_global(&self, member: &MemberExpression<'_>) -> bool {
        self.is_global_name(member.object(), GLOBAL_THIS) || self.is_console(member.object())
    }
}

impl<'a> VisitJs<'a> for Closed<'_, '_> {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.open |= self.scan.global_named(it, &[GLOBAL_THIS, CONSOLE, REQUIRE]);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let quiet = self.is_global_name(&it.callee, REQUIRE)
            && matches!(it.arguments.as_slice(), [Argument::StringLiteral(name)]
                if name.value.as_str().is_some_and(|name| QUIET_MODULES.contains(&name)));
        if !quiet {
            walk_js::walk_call_expression(self, it);
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        let outer = self.copied.take();
        self.copied = self.copies_a_binding(it);
        self.visit_assignment_target(&it.left);
        self.copied = outer;
        self.visit_expression(&it.right);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        let key = Key::Name(it.property.name.as_str());
        if self.reads_a_global(&it.object, key) {
            return;
        }
        match self.is_primitive_name(key) {
            true => self.visit_primitive_owner(&it.object),
            false => walk_js::walk_static_member_expression(self, it),
        }
    }

    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        if self.reads_a_global(&it.object, key_of(&it.expression)) {
            self.visit_expression(&it.expression);
        } else {
            walk_js::walk_computed_member_expression(self, it);
        }
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let Some(member) = it.as_member_expression() {
            if self.copied == Some(member.span()) {
                return;
            }
            self.open |= self.touches_a_global(member) || self.is_primitive_slot(member);
        }
        walk_js::walk_simple_assignment_target(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        let deletes = it.operator == UnaryOperator::Delete;
        self.open |= deletes
            && member_of(&it.argument).is_some_and(|(object, _)| {
                self.is_global_name(object, GLOBAL_THIS) || self.is_console(object)
            });
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        self.open |= self.receives_the_global_object();
    }

    fn visit_super(&mut self, _it: &Super) {
        self.open |= self.receives_the_global_object();
    }

    fn visit_import_expression(&mut self, _it: &ImportExpression<'a>) {
        self.open = true;
    }

    fn visit_with_statement(&mut self, _it: &WithStatement<'a>) {
        self.open = true;
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let outer = (self.strict, self.own_receiver);
        self.strict |= it.has_use_strict_directive();
        self.own_receiver = self.strict;
        walk_js::walk_function(self, it, flags);
        (self.strict, self.own_receiver) = outer;
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        let outer = self.strict;
        self.strict |= it.has_use_strict_directive();
        walk_js::walk_arrow_function_expression(self, it);
        self.strict = outer;
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        let outer = std::mem::replace(&mut self.strict, true);
        walk_js::walk_class(self, it);
        self.strict = outer;
    }
}

impl Scan<'_> {
    pub(super) fn is_closed(&self) -> bool {
        *self
            .closed
            .get_or_init(|| never_hands_out_the_global_object(self))
    }

    fn is_ordinary_name(&self, name: &str) -> bool {
        name != PROTOTYPE
            && !self.pattern_name_reaches(name)
            && !self.is_window_slot(name)
            && !LEGACY_DEFINERS.contains(&name)
            && !LOADERS.contains(&name)
            && !FORWARDING_KEYS.contains(&name)
            && !PROTOTYPE_READER_NAMES.contains(&name)
            && !RECEIVER_METHODS.contains(&name)
            && !DEFINERS.iter().any(|(_, method)| *method == name)
    }

    pub(super) fn prototype_subject<'e, 'a>(
        &self,
        object: &'e Expression<'a>,
    ) -> Option<&'e Argument<'a>> {
        let call = call_of(object)?;
        let (owner, Key::Name(GET_PROTOTYPE_OF)) = member_of(&call.callee)? else {
            return None;
        };
        let reads = matches!(
            self.allow_root(owner),
            Some(Root::Builtin(OBJECT | REFLECT))
        );
        match call.arguments.as_slice() {
            [subject] if reads => Some(subject),
            _ => None,
        }
    }

    pub(super) fn reflected_read<'e, 'a>(
        &self,
        call: &'e CallExpression<'a>,
    ) -> Option<(&'e Expression<'a>, &'e [Argument<'a>])> {
        let (owner, Key::Name(REFLECT_GET)) = member_of(&call.callee)? else {
            return None;
        };
        let (object, rest) = call.arguments.split_first()?;
        let object = object.as_expression()?;
        let name = self.known_key(rest.first()?.as_expression()?)?;
        let ordinary = self.allow_root(owner) == Some(Root::Builtin(REFLECT))
            && self.is_ordinary_name(&name)
            && self.allow_root(object).is_none();
        (ordinary && self.is_closed()).then_some((object, rest))
    }
}
