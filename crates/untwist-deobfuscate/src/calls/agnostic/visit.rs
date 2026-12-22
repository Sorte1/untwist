use oxc_ast::ast::*;
use oxc_ast_visit::{walk_js, VisitJs};
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{BinaryOperator, UnaryOperator};
use std::borrow::Cow;
use untwist_core::ast_util::prop::targeted_member;

use super::fresh::KeyedSource;
use super::keys::Keys;
use super::roles::*;
use super::sites::*;
use super::text::closed_runner_read;
use super::AKey;

const REST_DEPTH: u8 = 4;

impl<'s, 'a> Sites<'s, 'a> {
    fn stringified_runner(&self, call: &CallExpression<'a>) -> Option<Span> {
        if !call.arguments.is_empty() {
            return None;
        }
        let member = call.callee.without_parentheses().as_member_expression()?;
        if !self.keys_are(member, &["toString"]) {
            return None;
        }
        let mut base = member.object().without_parentheses();
        while let Some(inner) = base.as_member_expression() {
            if !self.keys_are(inner, &["prototype", "constructor", "toString"]) {
                return None;
            }
            base = inner.object().without_parentheses();
        }
        let Expression::Identifier(id) = base else {
            return None;
        };
        (RUNNERS.contains(&id.name.as_str()) && self.fresh.symbol(id).is_none()).then_some(id.span)
    }

    fn loads_a_module(&self, callee: &Expression<'a>) -> bool {
        match callee.without_parentheses() {
            Expression::Identifier(id) => id.name == "require" && self.fresh.symbol(id).is_none(),
            other => other.as_member_expression().is_some_and(|member| {
                matches!(self.member_keys(member).as_slice(), [AKey::Named(name)] if name == "require")
            }),
        }
    }

    fn keys_are(&self, member: &MemberExpression<'a>, allowed: &[&str]) -> bool {
        let keys = self.member_keys(member);
        !keys.is_empty()
            && keys
                .iter()
                .all(|key| matches!(key, AKey::Named(name) if allowed.contains(&name.as_ref())))
    }

    fn is_intrinsic_value(&self, expr: &Expression<'a>) -> bool {
        match expr.without_parentheses() {
            Expression::Identifier(id) => {
                RUNNERS.contains(&id.name.as_str()) && self.fresh.symbol(id).is_none()
            }
            other => other.as_member_expression().is_some_and(|member| {
                self.member_keys(member).iter().any(|key| match key {
                    AKey::Named(name) => {
                        is_definer_key(name)
                            || READERS.contains(&name.as_ref())
                            || key_roles(name).runner
                            || MARKUP_CALLS.contains(&name.as_ref())
                            || matches!(name.as_ref(), "call" | "apply" | "bind")
                    }
                    AKey::Index => false,
                    AKey::Pending(_) | AKey::Filtered(_) | AKey::Unknown => true,
                })
            }),
        }
    }

    pub(super) fn note_call_shape(&mut self, call: &CallExpression<'a>) {
        let callee = call.callee.without_parentheses();
        self.direct.insert(span_key(callee.span()));
        if let Some(runner) = self.stringified_runner(call) {
            self.direct.insert(span_key(runner));
        }
        let Some(member) = callee.as_member_expression() else {
            return;
        };
        let keys = self.call_keys(member);
        self.reach_call(call, member, &keys);
        self.note_construct(call, &keys);
        for (function, forward) in self
            .forwarded_functions(call, member, &keys)
            .into_iter()
            .flatten()
        {
            let function = function.without_parentheses();
            self.direct.insert(span_key(function.span()));
            if let Some(forwarded) = function.as_member_expression() {
                let keys = self.member_keys(forwarded);
                self.reach_reflective_read(forwarded, &keys);
            }
            self.note_forwarded_reader(function, call.span);
            self.check_forwarded_runner(call, function, forward);
        }
        self.note_reader_arguments(call, &keys);
    }

    fn note_construct(&mut self, call: &CallExpression<'a>, keys: &[AKey<'a>]) {
        let constructs = keys.iter().any(|key| match key {
            AKey::Named(name) if name == "parse" => call.arguments.len() >= 2,
            other => origin_of(other).construct,
        });
        if constructs && !self.in_machinery(call.span) {
            self.refute_fresh = true;
        }
    }

    fn forwarded_functions<'k>(
        &self,
        call: &'k CallExpression<'a>,
        member: &'k MemberExpression<'a>,
        keys: &[AKey<'a>],
    ) -> [Option<(&'k Expression<'a>, Forward)>; 2] {
        let named = |wanted: &[&str]| {
            keys.iter()
                .any(|key| matches!(key, AKey::Named(name) if wanted.contains(&name.as_ref())))
        };
        let forward = Forward {
            call: named(&["call"]),
            apply: named(&["apply"]),
            reflect: false,
        };
        let forwarded = (forward.call || forward.apply).then(|| (member.object(), forward));
        let reflect_apply = matches!(member.object().without_parentheses(), Expression::Identifier(obj)
            if obj.name == "Reflect" && self.fresh.symbol(obj).is_none())
            && named(&["apply"]);
        let reflected = reflect_apply
            .then(|| call.arguments.first().and_then(Argument::as_expression))
            .flatten()
            .map(|function| {
                let forward = Forward {
                    reflect: true,
                    ..Forward::default()
                };
                (function, forward)
            });
        [forwarded, reflected]
    }

    fn note_reader_arguments(&mut self, call: &CallExpression<'a>, keys: &[AKey<'a>]) {
        let Some(first_key) = keys
            .iter()
            .filter_map(|key| match key {
                AKey::Named(name) if READERS.contains(&name.as_ref()) => {
                    Some(first_key_argument(name))
                }
                _ => None,
            })
            .min()
        else {
            return;
        };
        for argument in call.arguments.iter().skip(first_key) {
            if let Some(expr) = argument.as_expression() {
                let keys = self.key_set(expr);
                for key in keys {
                    let origin = reflective_origin(&key);
                    if origin.definer || origin.runner {
                        self.mark_origin(origin, call.span, "reflective read");
                    }
                }
            }
        }
    }

    pub(super) fn note_forwarded_reader(&mut self, function: &Expression<'a>, span: Span) {
        let Some(member) = function.as_member_expression() else {
            return;
        };
        let reads = self
            .member_keys(member)
            .iter()
            .any(|key| matches!(key, AKey::Named(name) if READERS.contains(&name.as_ref())));
        if reads {
            let origin = Origin {
                definer: true,
                ..Origin::default()
            };
            self.mark_origin(origin, span, "forwarded reflective read");
        }
    }

    fn own_keys(&self, expr: &Expression<'a>, depth: u8) -> Option<Vec<AKey<'a>>> {
        match expr.without_parentheses() {
            Expression::ObjectExpression(object) => self.literal_keys(object, depth),
            Expression::Identifier(id) => self.source_keys(id, false, depth),
            _ => None,
        }
    }

    fn source_keys(
        &self,
        id: &IdentifierReference<'a>,
        aliased: bool,
        depth: u8,
    ) -> Option<Vec<AKey<'a>>> {
        let next = depth.checked_sub(1)?;
        match self.fresh.keyed_source(id, aliased)? {
            KeyedSource::Literal(object) => self.literal_keys(object, depth),
            KeyedSource::Built(names) => Some(names.into_iter().map(AKey::Named).collect()),
            KeyedSource::Alias(source) => self.source_keys(source, true, next),
        }
    }

    fn literal_keys(&self, object: &ObjectExpression<'a>, depth: u8) -> Option<Vec<AKey<'a>>> {
        let next = depth.checked_sub(1)?;
        let mut keys = Vec::new();
        for property in &object.properties {
            match property {
                ObjectPropertyKind::ObjectProperty(p) => match self.property_key(&p.key) {
                    AKey::Pending(_) | AKey::Unknown => return None,
                    key => keys.push(key),
                },
                ObjectPropertyKind::SpreadProperty(spread) => {
                    keys.extend(self.own_keys(&spread.argument, next)?);
                }
            }
        }
        Some(keys)
    }

    fn note_known_rest(&mut self, span: Span, base: &Expression<'a>) {
        match self.own_keys(base, REST_DEPTH).filter(|_| !span.is_empty()) {
            Some(keys) => self.known_rests.insert(span, keys),
            None => self.known_rests.remove(&span),
        };
    }

    fn mark_rest(&mut self, span: Span) {
        let Some(keys) = self.known_rests.remove(&span) else {
            self.mark_origin(origin_of(&AKey::Unknown), span, "rest pattern");
            return;
        };
        for key in keys {
            self.mark_origin(origin_of(&key), span, "rest pattern");
        }
    }

    pub(super) fn pattern_key(&mut self, key: &PropertyKey<'a>, span: Span) {
        let keys = match key {
            PropertyKey::StaticIdentifier(name) => {
                Keys::One(AKey::Named(Cow::Borrowed(name.name.as_str())))
            }
            PropertyKey::PrivateIdentifier(_) => Keys::Many(Vec::new()),
            other => other
                .as_expression()
                .map_or_else(|| Keys::Many(Vec::new()), |expr| self.key_set(expr)),
        };
        self.note_script_read(&keys);
        let listed = match &keys {
            Keys::One(key) => std::slice::from_ref(key),
            Keys::Many(list) => list.as_slice(),
        };
        self.reach_fixed_writer_read(listed, span);
        for key in keys {
            self.mark_origin(origin_of(&key), span, "destructured read");
        }
    }
}

impl<'s, 'a> VisitJs<'a> for Sites<'s, 'a> {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        if self.walks_on() {
            walk_js::walk_statement(self, it);
        }
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if self.walks_on() {
            walk_js::walk_expression(self, it);
        }
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        self.note_store(it);
        self.note_markup_store(it);
        self.note_script_store(it);
        if it.operator == AssignmentOperator::Assign {
            let held: &'a AssignmentExpression<'a> = self.alloc(it);
            if let Some(member) = held.left.as_member_expression() {
                self.identity = self
                    .identity_write(member, &held.right)
                    .then(|| span_key(member.span()));
            }
            if let AssignmentTarget::ObjectAssignmentTarget(target) = &held.left {
                if target.rest.is_some() {
                    self.note_known_rest(target.span, &held.right);
                }
                self.reach_assignment_target(target, &held.right);
            }
        }
        walk_js::walk_assignment_expression(self, it);
    }

    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
        if let Some(member) = it.as_member_expression() {
            self.direct.insert(span_key(member.span()));
            let kind = if self.identity.take() == Some(span_key(member.span())) {
                IDENTITY
            } else {
                "write"
            };
            self.write_site(member, kind);
            self.check_markup_target(member);
            self.check_script_target(member);
        } else if let SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = it {
            if self.fresh.symbol(id).is_none() {
                self.push(
                    id.span,
                    AKey::Named(Cow::Borrowed(id.name.as_str())),
                    "global",
                );
            }
        }
        walk_js::walk_simple_assignment_target(self, it);
    }

    fn visit_expression_statement(&mut self, it: &ExpressionStatement<'a>) {
        let discarded = match it.expression.without_parentheses() {
            Expression::CallExpression(call) => Some(call.span),
            _ => None,
        };
        let outer = std::mem::replace(&mut self.discarded_call, discarded);
        walk_js::walk_expression_statement(self, it);
        self.discarded_call = outer;
    }

    fn visit_object_expression(&mut self, it: &ObjectExpression<'a>) {
        self.reach_object(it);
        if self.in_machinery(it.span) {
            walk_js::walk_object_expression(self, it);
            return;
        }
        for property in &it.properties {
            match property {
                ObjectPropertyKind::ObjectProperty(p) => {
                    let key = self.property_key(&p.key);
                    self.check_markup_property(&key, p);
                    if matches!(&key, AKey::Named(name) if !FRESH_NATIVES.contains(&name.as_ref()))
                    {
                        self.induced.push(key);
                    } else {
                        self.defined.push(key);
                    }
                }
                ObjectPropertyKind::SpreadProperty(_) => self.defined.push(AKey::Unknown),
            }
        }
        walk_js::walk_object_expression(self, it);
    }

    fn visit_class_body(&mut self, it: &ClassBody<'a>) {
        if self.in_machinery(it.span) {
            walk_js::walk_class_body(self, it);
            return;
        }
        self.note_class_stores(it);
        for element in &it.body {
            let key = match element {
                ClassElement::MethodDefinition(method) => Some(&method.key),
                ClassElement::PropertyDefinition(property) => Some(&property.key),
                ClassElement::AccessorProperty(property) => Some(&property.key),
                _ => None,
            };
            if let Some(key) = key {
                let key = self.property_key(key);
                self.defined.push(key);
            }
        }
        walk_js::walk_class_body(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if it.operator == UnaryOperator::Delete {
            if let Some(member) = targeted_member(&it.argument) {
                self.direct.insert(span_key(member.span()));
                self.write_site(member, "delete");
            }
        }
        if matches!(
            it.operator,
            UnaryOperator::Typeof | UnaryOperator::LogicalNot | UnaryOperator::Void
        ) {
            self.mark_test(&it.argument);
        }
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_binary_expression(&mut self, it: &BinaryExpression<'a>) {
        self.observe_in(it);
        if it.operator.is_equality()
            || it.operator.is_compare()
            || it.operator == BinaryOperator::In
        {
            self.mark_test(&it.left);
            self.mark_test(&it.right);
        }
        walk_js::walk_binary_expression(self, it);
    }

    fn visit_if_statement(&mut self, it: &IfStatement<'a>) {
        match self.static_truth(&it.test) {
            Some(true) => return self.visit_statement(&it.consequent),
            Some(false) => {
                if let Some(alternate) = &it.alternate {
                    self.visit_statement(alternate);
                }
                return;
            }
            None => {}
        }
        self.mark_test(&it.test);
        self.visit_expression(&it.test);
        self.visit_statement(&it.consequent);
        if let Some(alternate) = &it.alternate {
            self.visit_statement(alternate);
        }
    }

    fn visit_conditional_expression(&mut self, it: &ConditionalExpression<'a>) {
        match self.static_truth(&it.test) {
            Some(true) => return self.visit_expression(&it.consequent),
            Some(false) => return self.visit_expression(&it.alternate),
            None => {}
        }
        self.mark_test(&it.test);
        walk_js::walk_conditional_expression(self, it);
    }

    fn visit_while_statement(&mut self, it: &WhileStatement<'a>) {
        self.mark_test(&it.test);
        walk_js::walk_while_statement(self, it);
    }

    fn visit_do_while_statement(&mut self, it: &DoWhileStatement<'a>) {
        self.mark_test(&it.test);
        walk_js::walk_do_while_statement(self, it);
    }

    fn visit_for_in_statement(&mut self, it: &ForInStatement<'a>) {
        if self.fresh.bindings.filters.filters_loop(it.span) {
            return walk_js::walk_for_in_statement(self, it);
        }
        if super::name_keys::names_only(self.fresh.scoping, &self.fresh.bindings.stable, it) {
            if super::name_keys::names_observed() {
                self.observe_enumerated(&it.right, it.span);
            }
        } else {
            self.reach_enumerated(&it.right, it.span);
        }
        walk_js::walk_for_in_statement(self, it);
    }

    fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
        if let Some(test) = &it.test {
            self.mark_test(test);
        }
        walk_js::walk_for_statement(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        if self.fresh.bindings.walks_in_place(it) {
            walk_js::walk_function(self, it, flags);
        }
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.observe_arguments(it.span, &it.callee, &it.arguments);
        if let Some((func, symbol)) = self.inline_target(it) {
            if !self.afford_inline(func) {
                self.inline_exhausted(it.span);
                return;
            }
            for argument in &it.arguments {
                if let Some(expr) = argument.as_expression() {
                    self.visit_expression(expr);
                }
            }
            self.inline_helper(func, symbol, it);
            return;
        }
        if let Some(func) = self.recursive_inline(it) {
            self.walk_unbound(func, it);
            return;
        }
        if self.fresh.is_user_function(&it.callee) {
            let forwarded = self.forwarded_runner_index(it);
            for (index, argument) in it.arguments.iter().enumerate() {
                if let Some(expr) = argument.as_expression() {
                    if self.is_intrinsic_value(expr) && forwarded != Some(index) {
                        #[cfg(feature = "refusal-spans")]
                        self.trail(it.span, || {
                            "an intrinsic passed to a user function".to_string()
                        });
                        self.mark_text_code(it.span);
                    }
                    self.direct
                        .insert(span_key(expr.without_parentheses().span()));
                }
            }
        }
        self.note_call_shape(it);
        self.proxied_runner(it);
        self.note_creation(it);
        self.note_script_creator(it);
        self.note_text_node_call(it);
        if let Some(kind) = self.runner_callee(&it.callee) {
            if !self.creation_only.contains(&span_key(it.span))
                && !self.fresh.bindings.contained_load(it.span)
            {
                let closed_read = closed_runner_read(it, self.fresh.scoping).is_some();
                let unused = self.tests.contains(&span_key(it.span))
                    || self.discarded_call == Some(it.span)
                    || closed_read;
                if self.loads_a_module(&it.callee) || (unused && !kind.function()) {
                    self.reach_unused_text(it.span, &it.arguments);
                } else {
                    self.reach_text(it.span, &it.arguments, kind.function());
                }
                if closed_read {
                    self.mark_closed_runner_read(it.span);
                } else {
                    self.check_text(it.span, &it.arguments, kind);
                }
            }
        }
        if !self.fresh.is_user_function(&it.callee) {
            let call = self.alloc(it);
            self.calls.push(call);
        }
        walk_js::walk_call_expression(self, it);
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        self.observe_template(it);
        if let Some(kind) = self.runner_callee(&it.tag) {
            self.check_template(it.span, &it.quasi, kind);
        } else if !self.fresh.is_user_function(&it.tag) {
            let tagged = self.alloc(it);
            self.tagged.push(tagged);
        }
        walk_js::walk_tagged_template_expression(self, it);
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        if !super::bind::imports_another_file(&it.source) {
            self.mark_code(it.span);
        }
        walk_js::walk_import_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        self.observe_arguments(it.span, &it.callee, &it.arguments);
        self.direct
            .insert(span_key(it.callee.without_parentheses().span()));
        let plain_global = matches!(it.callee.without_parentheses(), Expression::Identifier(id)
            if id.name != "Proxy" && self.fresh.symbol(id).is_none());
        if !plain_global && !self.fresh.is_user_function(&it.callee) && !self.in_machinery(it.span)
        {
            self.refute_fresh = true;
        }
        self.note_text_node_new(it);
        if let Some(kind) = self.runner_callee(&it.callee) {
            self.reach_text(it.span, &it.arguments, kind.function());
            self.check_text(it.span, &it.arguments, kind);
        } else if !self.fresh.is_user_function(&it.callee) {
            let new = self.alloc(it);
            self.news.push(new);
        }
        walk_js::walk_new_expression(self, it);
    }

    fn visit_member_expression(&mut self, it: &MemberExpression<'a>) {
        let parent_keys = self.member_keys(it);
        self.reach_member(it, &parent_keys);
        let transparent = !parent_keys.is_empty()
            && parent_keys.iter().all(|key| match key {
                AKey::Named(name) => !matches!(name.as_ref(), "call" | "apply" | "bind"),
                AKey::Index => true,
                AKey::Pending(_) | AKey::Filtered(_) | AKey::Unknown => false,
            });
        if transparent {
            self.read_objects(it.object());
        }
        let start = span_key(it.span());
        let escaped = !self.direct.contains(&start) && !self.tests.contains(&start);
        if escaped {
            self.note_script_read(&parent_keys);
            self.reach_reflective_read(it, &parent_keys);
        }
        if escaped
            && parent_keys.iter().any(|key| self.key_origin(key).any())
            && !self.holds_array(it.object())
            && !self.fresh.bindings.reads_a_proven_getter(it.span())
        {
            let has_sink = self.flow.sink_of(it.span()).is_some();
            self.named_runner_escaped |= has_sink
                && parent_keys
                    .iter()
                    .any(|key| matches!(key, AKey::Named(_)) && self.key_origin(key).runner);
            for key in parent_keys.iter() {
                self.mark_origin_sink(self.key_origin(key), it.span(), "escaped read", has_sink);
            }
        }
        walk_js::walk_member_expression(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if it.name == "Proxy" && self.fresh.symbol(it).is_none() && !self.in_machinery(it.span) {
            self.refute_fresh = true;
        }
        if RUNNERS.contains(&it.name.as_str())
            && self.fresh.symbol(it).is_none()
            && !self.direct.contains(&span_key(it.span))
            && !self.tests.contains(&span_key(it.span))
        {
            let origin = Origin {
                runner: true,
                ..Origin::default()
            };
            self.named_runner_escaped = true;
            self.mark_origin(origin, it.span, "escaped runner name");
        }
    }

    fn visit_binding_property(&mut self, it: &BindingProperty<'a>) {
        self.pattern_key(&it.key, it.span);
        walk_js::walk_binding_property(self, it);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        it: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        let key = AKey::Named(Cow::Borrowed(it.binding.name.as_str()));
        self.reach_fixed_writer_read(std::slice::from_ref(&key), it.span);
        let origin = origin_of(&key);
        self.mark_origin(origin, it.span, "destructured read");
        walk_js::walk_assignment_target_property_identifier(self, it);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        it: &AssignmentTargetPropertyProperty<'a>,
    ) {
        self.pattern_key(&it.name, it.span);
        walk_js::walk_assignment_target_property_property(self, it);
    }

    fn visit_object_pattern(&mut self, it: &ObjectPattern<'a>) {
        if it.rest.is_some() {
            self.mark_rest(it.span);
        }
        walk_js::walk_object_pattern(self, it);
    }

    fn visit_object_assignment_target(&mut self, it: &ObjectAssignmentTarget<'a>) {
        if it.rest.is_some() {
            self.mark_rest(it.span);
        }
        walk_js::walk_object_assignment_target(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let (BindingPattern::ObjectPattern(object), Some(init)) = (&it.id, &it.init) {
            if object.rest.is_some() {
                self.note_known_rest(object.span, init);
            }
        }
        if let Some(init) = &it.init {
            self.reach_binding(&it.id, init);
            self.note_forwarders(&it.id, init);
        }
        walk_js::walk_variable_declarator(self, it);
    }
}

fn first_key_argument(reader: &str) -> usize {
    usize::from(TARGETED_READERS.contains(&reader))
}
