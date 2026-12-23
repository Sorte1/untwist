use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, Visit};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::ast_util::prop::through_chain;
use untwist_core::print::expression_text;
use untwist_core::semantic::{is_foreign_global, AnnexBWrites};
use untwist_eval::fold::Const;

use super::envelope::Envelope;
use super::sandbox::Sandbox;
use crate::bindings::resolved_symbol;
use crate::callable::{Callee, Lane as CalleeLane};
use crate::callable_globals::quiet_call;
use crate::class_this::{self, ClassThis};
use crate::error_text::ErrorText;
use crate::pure_calls::literal_data;

const GLOBAL: &str = "globalThis";

pub(super) struct Plan {
    pub(super) statement: usize,
    pub(super) wrappers: usize,
    pub(super) kept: usize,
    pub(super) layers: usize,
    pub(super) decoded: Vec<(Span, Const)>,
    pub(super) unwrap: bool,
    pub(super) globals: Vec<Span>,
}

struct Uses<'s, 'x> {
    scoping: &'s Scoping,
    sandbox: Option<&'s mut Sandbox<'x>>,
    decoders: &'s [SymbolId],
    outer: &'s [SymbolId],
    global: SymbolId,
    decoded: Vec<(Span, Const, SymbolId)>,
    keys: FxHashMap<SymbolId, KeyInit>,
    heads: FxHashSet<SymbolId>,
    block_functions: AnnexBWrites,
    outer_used: bool,
    globals: Vec<Span>,
    global_unbound: bool,
    strict: bool,
    this_global: bool,
    reach: Reach,
}

#[derive(Default)]
struct Reach {
    this_write: bool,
    called: bool,
    refs: usize,
    objects: usize,
}

impl Reach {
    fn strict_this_global(&self) -> bool {
        self.this_write && (self.called || self.refs > self.objects)
    }
}

pub(super) fn call_text(callee: &str, call: &CallExpression<'_>) -> String {
    let arguments: Vec<String> = call
        .arguments
        .iter()
        .filter_map(Argument::as_expression)
        .map(expression_text)
        .collect();
    format!("{callee}({})", arguments.join(", "))
}

pub(super) fn literal_call(call: &CallExpression<'_>) -> bool {
    !call.optional
        && call.arguments.iter().all(|argument| {
            argument
                .as_expression()
                .is_some_and(|expr| literal_data(expr, true))
        })
}

impl<'a> ClassThis<'a> for Uses<'_, '_> {
    fn in_class_body(&mut self, visit: &mut dyn FnMut(&mut Self)) {
        let outer = self.this_global;
        self.this_global = false;
        visit(self);
        self.this_global = outer;
    }
}

impl<'a> Visit<'a> for Uses<'_, '_> {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Expression::Identifier(callee) = &it.callee {
            let symbol = resolved_symbol(callee, self.scoping);
            if let Some(symbol) = symbol.filter(|s| self.decoders.contains(s)) {
                if literal_call(it) {
                    let key = call_text(callee.name.as_str(), it);
                    let sandbox = self.sandbox.as_deref_mut();
                    let value =
                        sandbox.and_then(|sandbox| sandbox.decode(callee.name.as_str(), it, &key));
                    if let Some(value) = value {
                        self.decoded.push((it.span, value, symbol));
                    }
                }
            }
        }
        self.member_called(&it.callee);
        walk::walk_call_expression(self, it);
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        self.member_called(&it.tag);
        walk::walk_tagged_template_expression(self, it);
    }

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        if let Expression::Identifier(id) = it.object().without_parentheses() {
            self.reach.objects += usize::from(self.global_value(id));
        }
        walk::walk_member_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Typeof {
            if let Expression::Identifier(id) = it.argument.without_parentheses() {
                self.reach.objects += usize::from(self.global_value(id));
            }
        }
        if it.operator == UnaryOperator::Delete {
            self.global_unbound |= match through_chain(&it.argument) {
                Expression::Identifier(id) => {
                    let symbol = resolved_symbol(id, self.scoping);
                    symbol == Some(self.global) || (symbol.is_none() && id.name == GLOBAL)
                }
                Expression::StaticMemberExpression(member) => {
                    self.global_key_write(&member.object, member.property.name == GLOBAL)
                }
                Expression::ComputedMemberExpression(member) => {
                    self.global_key_write(&member.object, self.may_name_global(&member.expression))
                }
                _ => false,
            };
        }
        walk::walk_unary_expression(self, it);
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        let outer = self.strict;
        self.strict = true;
        class_this::walk_class(self, it);
        self.strict = outer;
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        let outer = (self.strict, self.this_global);
        self.strict |= it.has_use_strict_directive();
        self.this_global = !self.strict;
        walk::walk_function(self, it, flags);
        (self.strict, self.this_global) = outer;
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        let outer = self.strict;
        self.strict |= it.has_use_strict_directive();
        walk::walk_arrow_function_expression(self, it);
        self.strict = outer;
    }

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        self.note_head(&it.left);
        walk::walk_for_in_statement(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        walk::walk_variable_declarator(self, it);
        self.note_key(it);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        self.global_unbound |= match it {
            SimpleAssignmentTarget::StaticMemberExpression(member) => {
                self.global_key_write(&member.object, member.property.name == GLOBAL)
            }
            SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                self.global_key_write(&member.object, self.may_name_global(&member.expression))
            }
            _ => false,
        };
        walk::walk_simple_assignment_target(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.reach.refs += usize::from(self.global_value(it));
        let Some(symbol) = resolved_symbol(it, self.scoping) else {
            return;
        };
        if self.outer.contains(&symbol) {
            self.outer_used = true;
        }
        if symbol == self.global {
            self.globals.push(it.span);
        }
    }
}

enum KeyInit {
    Text(String),
    Call(Span),
}

fn key_init(init: &Expression<'_>) -> Option<KeyInit> {
    match init.without_parentheses() {
        Expression::StringLiteral(literal) => literal
            .value
            .as_str()
            .map(|text| KeyInit::Text(text.to_string())),
        Expression::CallExpression(call) => Some(KeyInit::Call(call.span)),
        _ => None,
    }
}

impl Uses<'_, '_> {
    fn note_key(&mut self, it: &VariableDeclarator<'_>) {
        let BindingPattern::BindingIdentifier(id) = &it.id else {
            return;
        };
        let (Some(symbol), Some(init)) = (id.symbol_id.get(), it.init.as_ref()) else {
            return;
        };
        let rebound = self.heads.contains(&symbol)
            || self.block_functions.may_write(symbol)
            || !never_rebound(self.scoping, symbol);
        if rebound {
            return;
        }
        if let Some(key) = key_init(init) {
            self.keys.insert(symbol, key);
        }
    }

    fn note_head(&mut self, head: &ForStatementLeft<'_>) {
        let ForStatementLeft::VariableDeclaration(declaration) = head else {
            return;
        };
        for declarator in &declaration.declarations {
            if let BindingPattern::BindingIdentifier(id) = &declarator.id {
                self.heads.extend(id.symbol_id.get());
            }
        }
    }

    fn known_key(&self, id: &IdentifierReference<'_>) -> Option<String> {
        let span = match self.keys.get(&resolved_symbol(id, self.scoping)?)? {
            KeyInit::Text(text) => return Some(text.clone()),
            KeyInit::Call(span) => *span,
        };
        self.decoded
            .iter()
            .find(|(decoded, _, _)| *decoded == span)
            .and_then(|(_, value, _)| match value {
                Const::Str(text) => Some(text.clone()),
                _ => None,
            })
    }

    fn may_name_global(&self, key: &Expression<'_>) -> bool {
        match key.without_parentheses() {
            Expression::StringLiteral(literal) => literal.value == GLOBAL,
            Expression::NumericLiteral(_) => false,
            Expression::Identifier(id) => self.known_key(id).is_none_or(|text| text == GLOBAL),
            _ => true,
        }
    }

    fn global_value(&self, id: &IdentifierReference<'_>) -> bool {
        let symbol = resolved_symbol(id, self.scoping);
        symbol == Some(self.global) || (symbol.is_none() && id.name == GLOBAL)
    }

    fn global_object(&self, expr: &Expression<'_>) -> bool {
        match expr.without_parentheses() {
            Expression::ThisExpression(_) => self.this_global,
            Expression::Identifier(id) => self.global_value(id),
            _ => false,
        }
    }

    fn global_key_write(&mut self, object: &Expression<'_>, names_global: bool) -> bool {
        let strict_this = !self.this_global
            && matches!(object.without_parentheses(), Expression::ThisExpression(_));
        self.reach.this_write |= names_global && strict_this;
        names_global && self.global_object(object)
    }

    fn member_called(&mut self, callee: &Expression<'_>) {
        let Some(member) = callee.without_parentheses().as_member_expression() else {
            return;
        };
        let quiet = member
            .static_property_name()
            .and_then(|key| key.as_str())
            .is_some_and(|key| quiet_call(key, self.scoping));
        self.reach.called |= !quiet && self.global_object(member.object());
    }
}

fn never_rebound(scoping: &Scoping, symbol: SymbolId) -> bool {
    scoping.symbol_redeclarations(symbol).is_empty()
        && scoping
            .get_resolved_references(symbol)
            .all(|reference| reference.is_read() && !reference.is_write())
}

fn global_name_free(scoping: &Scoping) -> bool {
    let declared = scoping.symbol_names().any(|name| name == GLOBAL);
    let written = scoping
        .root_unresolved_references()
        .get(GLOBAL)
        .is_some_and(|ids| ids.iter().any(|id| scoping.get_reference(*id).is_write()));
    !declared && !written && !is_foreign_global(GLOBAL)
}

pub(super) fn unprinted(
    program: &Program<'_>,
    scoping: &Scoping,
    found: Vec<(Span, Const, SymbolId)>,
    unsafe_lane: bool,
) -> (Vec<(Span, Const)>, FxHashMap<SymbolId, usize>) {
    let strings: FxHashMap<Span, Const> = found
        .iter()
        .map(|(span, value, _)| (*span, value.clone()))
        .collect();
    let values = crate::afterpack_opaque::known_values(program, scoping, unsafe_lane);
    let lane = CalleeLane {
        built_ins_intact: true,
        unsafe_lane,
    };
    let callee = Callee::decoding(program, scoping, &values, &strings, lane);
    let printed = ErrorText::of(program, &callee);
    let mut counted: FxHashMap<SymbolId, usize> = FxHashMap::default();
    let decoded = found
        .into_iter()
        .filter(|(span, _, _)| !printed.prints(*span))
        .map(|(span, value, symbol)| {
            *counted.entry(symbol).or_default() += 1;
            (span, value)
        })
        .collect();
    (decoded, counted)
}

pub(super) struct Lane {
    pub(super) strict: bool,
    pub(super) unsafe_lane: bool,
}

pub(super) fn plan(
    program: &Program<'_>,
    envelope: &Envelope<'_, '_>,
    scoping: &Scoping,
    lane: Lane,
) -> Option<Plan> {
    let Lane {
        strict,
        unsafe_lane,
    } = lane;
    if !envelope
        .decoder_params
        .iter()
        .chain(&envelope.outer_params)
        .all(|symbol| never_rebound(scoping, *symbol))
    {
        return None;
    }
    let allocator = Allocator::default();
    let mut sandbox = match envelope.decoders {
        Some(_) => Some(Sandbox::new(envelope, scoping, strict, &allocator)?),
        None => None,
    };
    let mut uses = Uses {
        scoping,
        sandbox: sandbox.as_mut(),
        decoders: &envelope.decoder_params,
        outer: &envelope.outer_params,
        global: envelope.global_param,
        decoded: Vec::new(),
        keys: FxHashMap::default(),
        heads: FxHashSet::default(),
        block_functions: AnnexBWrites::of(program, scoping),
        outer_used: false,
        globals: Vec::new(),
        global_unbound: false,
        strict,
        this_global: true,
        reach: Reach::default(),
    };
    uses.visit_expression(&envelope.global.callee);
    let Uses {
        decoded,
        outer_used,
        globals,
        global_unbound,
        reach,
        ..
    } = uses;
    let global_unbound = global_unbound || reach.strict_this_global();
    let (decoded, counted) = unprinted(program, scoping, decoded, unsafe_lane);
    let every_use_decoded = envelope.decoder_params.iter().all(|symbol| {
        counted.get(symbol).copied().unwrap_or(0)
            == scoping.get_resolved_reference_ids(*symbol).len()
    });
    let unwrap = every_use_decoded && !outer_used;
    if decoded.is_empty() && !unwrap {
        return None;
    }
    let global_free = !global_unbound
        && never_rebound(scoping, envelope.global_param)
        && global_name_free(scoping);
    let globals = if unwrap && global_free {
        globals
    } else {
        Vec::new()
    };
    Some(Plan {
        statement: envelope.statement,
        wrappers: envelope.wrappers,
        kept: envelope.kept,
        layers: envelope.layers,
        decoded,
        unwrap,
        globals,
    })
}
