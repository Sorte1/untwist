use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use untwist_core::semantic::{is_foreign_global, scope_hazard};

use super::bootstrap::{key_text, Resolve};
use super::holds::Hold;
use super::sites::{span_key, Sites};

const LOADER: &str = "require";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Builtin {
    Path,
    Url,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Export {
    Primitive,
    PrimitiveCall,
    FreshCall,
}

const PATH_EXPORTS: [(&str, Export); 12] = [
    ("basename", Export::PrimitiveCall),
    ("delimiter", Export::Primitive),
    ("dirname", Export::PrimitiveCall),
    ("extname", Export::PrimitiveCall),
    ("format", Export::PrimitiveCall),
    ("isAbsolute", Export::PrimitiveCall),
    ("join", Export::PrimitiveCall),
    ("normalize", Export::PrimitiveCall),
    ("parse", Export::FreshCall),
    ("relative", Export::PrimitiveCall),
    ("resolve", Export::PrimitiveCall),
    ("sep", Export::Primitive),
];

const URL_EXPORTS: [(&str, Export); 6] = [
    ("domainToASCII", Export::PrimitiveCall),
    ("domainToUnicode", Export::PrimitiveCall),
    ("fileURLToPath", Export::PrimitiveCall),
    ("format", Export::PrimitiveCall),
    ("pathToFileURL", Export::FreshCall),
    ("resolve", Export::PrimitiveCall),
];

pub(super) fn builtin_named(specifier: &str) -> Option<Builtin> {
    match specifier {
        "path" | "node:path" => Some(Builtin::Path),
        "url" | "node:url" => Some(Builtin::Url),
        _ => None,
    }
}

impl Builtin {
    pub(super) fn export(self, key: &str) -> Option<Export> {
        let list: &[(&str, Export)] = match self {
            Builtin::Path => &PATH_EXPORTS,
            Builtin::Url => &URL_EXPORTS,
        };
        list.iter()
            .find(|(name, _)| *name == key)
            .map(|(_, export)| *export)
    }
}

pub(super) fn loader_is_real(scoping: &Scoping) -> bool {
    let written = scoping
        .root_unresolved_references()
        .get(LOADER)
        .is_some_and(|references| {
            references
                .iter()
                .any(|reference| scoping.get_reference(*reference).is_write())
        });
    !written && !is_foreign_global(LOADER) && scope_hazard(scoping).is_none()
}

fn unbound_loader(scoping: &Scoping, callee: &Expression<'_>) -> bool {
    let Expression::Identifier(id) = callee.without_parentheses() else {
        return false;
    };
    id.name == LOADER
        && id
            .reference_id
            .get()
            .is_some_and(|reference| scoping.get_reference(reference).symbol_id().is_none())
}

pub(super) fn loaded_builtin(
    scoping: &Scoping,
    resolve: Resolve<'_>,
    expr: &Expression<'_>,
) -> Option<Builtin> {
    match expr.without_parentheses() {
        Expression::CallExpression(call) => loaded_call(scoping, resolve, call),
        _ => None,
    }
}

pub(super) fn loaded_call(
    scoping: &Scoping,
    resolve: Resolve<'_>,
    call: &CallExpression<'_>,
) -> Option<Builtin> {
    if call.optional || !unbound_loader(scoping, &call.callee) {
        return None;
    }
    let [argument] = call.arguments.as_slice() else {
        return None;
    };
    builtin_named(&key_text(argument.as_expression()?, resolve)?)
}

impl<'a> Sites<'_, 'a> {
    fn required_builtin(&self, expr: &Expression<'a>) -> Option<Builtin> {
        let Expression::CallExpression(call) = expr.without_parentheses() else {
            return None;
        };
        let found = match self.fresh.bindings.bundled_builtin(span_key(call.span)) {
            Some(found) => found,
            None => loaded_builtin(self.fresh.scoping, self.resolve, expr)?,
        };
        self.fresh.bindings.trusts(found).then_some(found)
    }

    fn builtin_binding(&self, id: &IdentifierReference<'a>) -> Option<Builtin> {
        let init = self.fresh.literal_init(id)?;
        let symbol = self.fresh.symbol(id)?;
        let defs = self.fresh.bindings.defs.get(symbol)?;
        let sealed = !defs.escapes
            && !defs.fields_written
            && !defs.prototype_set
            && defs.writes.is_empty()
            && defs.callee_refs == 0
            && defs.new_refs == 0;
        if !sealed {
            return None;
        }
        let builtin = self.required_builtin(init)?;
        let listed = self
            .fresh
            .bindings
            .accessed
            .get(&symbol)
            .is_none_or(|members| {
                members
                    .iter()
                    .all(|member| self.listed_use(builtin, member))
            });
        listed.then_some(builtin)
    }

    fn listed_use(&self, builtin: Builtin, member: &MemberExpression<'a>) -> bool {
        let Some(key) = self.fresh.accessed_key(member) else {
            return false;
        };
        match builtin.export(&key) {
            Some(Export::Primitive) => true,
            Some(_) => self.fresh.bindings.calls_member(member),
            None => false,
        }
    }

    fn builtin_object(&self, expr: &Expression<'a>) -> Option<Builtin> {
        match expr.without_parentheses() {
            Expression::Identifier(id) => self.builtin_binding(id),
            other => self.required_builtin(other),
        }
    }

    fn builtin_export(&self, member: &MemberExpression<'a>) -> Option<Export> {
        let builtin = self.builtin_object(member.object())?;
        builtin.export(&self.fresh.accessed_key(member)?)
    }

    pub(super) fn builtin_result(&self, call: &CallExpression<'a>) -> Option<Export> {
        if call.optional {
            return None;
        }
        let member = call.callee.without_parentheses().as_member_expression()?;
        if member.optional() {
            return None;
        }
        self.builtin_export(member)
            .filter(|export| *export != Export::Primitive)
    }

    pub(super) fn builtin_primitive(&self, expr: &Expression<'a>) -> bool {
        expr.without_parentheses()
            .as_member_expression()
            .and_then(|member| self.builtin_export(member))
            == Some(Export::Primitive)
    }

    pub(super) fn builtin_module(&self, id: &IdentifierReference<'a>) -> bool {
        self.builtin_binding(id).is_some()
    }

    pub(super) fn builtin_hold(&self, call: &CallExpression<'a>) -> Option<Hold> {
        self.builtin_result(call).map(|export| match export {
            Export::FreshCall => Hold::Stored,
            Export::Primitive | Export::PrimitiveCall => Hold::No,
        })
    }

    pub(super) fn builtin_non_global(&self, expr: &Expression<'a>) -> bool {
        match expr.without_parentheses() {
            Expression::Identifier(id) => self.builtin_module(id),
            Expression::CallExpression(call) => self.builtin_result(call).is_some(),
            other => self.builtin_primitive(other),
        }
    }
}
