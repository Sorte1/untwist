use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{walk_js, walk_mut, VisitJs, VisitMut};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_str::Ident;
use oxc_syntax::operator::UnaryOperator;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use untwist_core::pass::Cx;
use untwist_core::semantic::{build_scoping, has_module_syntax, may_call_eval};

use super::ast::{member, property_key, Ctx, Key};

struct Wrapper<'k, 'a> {
    function: &'k Function<'a>,
    object: &'k ObjectExpression<'a>,
    param: SymbolId,
}

fn wrapper<'k, 'a>(program: &'k Program<'a>) -> Option<Wrapper<'k, 'a>> {
    let [Statement::ExpressionStatement(statement)] = program.body.as_slice() else {
        return None;
    };
    let Expression::CallExpression(call) = statement.expression.without_parentheses() else {
        return None;
    };
    let Expression::FunctionExpression(function) = call.callee.without_parentheses() else {
        return None;
    };
    let [Argument::ObjectExpression(object)] = call.arguments.as_slice() else {
        return None;
    };
    let [param] = function.params.items.as_slice() else {
        return None;
    };
    let plain = !call.optional
        && !function.r#async
        && !function.generator
        && function.params.rest.is_none()
        && param.initializer.is_none();
    let BindingPattern::BindingIdentifier(id) = &param.pattern else {
        return None;
    };
    plain.then_some(Wrapper {
        function,
        object,
        param: id.symbol_id.get()?,
    })
}

fn returned_global(function: &Function<'_>, scoping: &Scoping) -> Option<String> {
    let body = function.body.as_ref()?;
    let [Statement::ReturnStatement(ret)] = body.statements.as_slice() else {
        return None;
    };
    let Some(Expression::Identifier(id)) = &ret.argument else {
        return None;
    };
    let free = scoping
        .get_reference(id.reference_id.get()?)
        .symbol_id()
        .is_none();
    let plain = function.params.items.is_empty()
        && function.params.rest.is_none()
        && body.directives.is_empty();
    (free && plain && id.name != "arguments").then(|| id.name.to_string())
}

fn getters(object: &ObjectExpression<'_>, scoping: &Scoping) -> Option<FxHashMap<String, String>> {
    let mut found = FxHashMap::default();
    let mut keys = FxHashSet::default();
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return None;
        };
        let key = property_key(&property.key, property.computed)?;
        if !keys.insert((key.clone(), property.kind == PropertyKind::Get)) {
            return None;
        }
        let Expression::FunctionExpression(function) = &property.value else {
            return None;
        };
        match property.kind {
            PropertyKind::Get => {
                found.insert(key, returned_global(function, scoping)?);
            }
            PropertyKind::Set => {}
            PropertyKind::Init => return None,
        }
    }
    Some(found)
}

struct Reads<'s> {
    ctx: Ctx<'s>,
    param: SymbolId,
    reads: Vec<(Span, String)>,
    guarded: FxHashSet<Span>,
}

impl Reads<'_> {
    fn guard(&mut self, expr: &Expression<'_>) {
        let expr = expr.without_parentheses();
        if member(expr).is_some() {
            self.guarded.insert(expr.span());
        }
    }
}

impl<'a> VisitJs<'a> for Reads<'_> {
    fn visit_expression(&mut self, it: &Expression<'a>) {
        if let Some((object, Key::Str(key))) = member(it) {
            if self.ctx.is(object, self.param) {
                self.reads.push((it.span(), key));
            }
        }
        walk_js::walk_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        if matches!(it.operator, UnaryOperator::Typeof | UnaryOperator::Delete) {
            self.guard(&it.argument);
        }
        walk_js::walk_unary_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        self.guard(&it.callee);
        walk_js::walk_call_expression(self, it);
    }

    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        self.guard(&it.tag);
        walk_js::walk_tagged_template_expression(self, it);
    }
}

struct Plan {
    reads: Vec<(Span, String)>,
    whole: bool,
}

#[derive(Default)]
struct Arguments {
    found: bool,
}

impl<'a> VisitJs<'a> for Arguments {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.found |= it.name == "arguments";
    }
}

fn reads_arguments(function: &Function<'_>, scoping: &Scoping) -> bool {
    let mut arguments = Arguments::default();
    arguments.visit_function(function, ScopeFlags::Function);
    arguments.found || may_call_eval(scoping)
}

fn names_itself(function: &Function<'_>, scoping: &Scoping) -> bool {
    function
        .id
        .as_ref()
        .and_then(|id| id.symbol_id.get())
        .is_some_and(|symbol| !scoping.get_resolved_reference_ids(symbol).is_empty())
}

fn has_with(scoping: &Scoping) -> bool {
    scoping
        .scope_descendants_from_root()
        .any(|scope| scoping.scope_flags(scope).contains(ScopeFlags::With))
}

fn reenterable(function: &Function<'_>, scoping: &Scoping) -> bool {
    names_itself(function, scoping) || reads_arguments(function, scoping) || has_with(scoping)
}

fn plan(program: &Program<'_>, scoping: &Scoping) -> Option<Plan> {
    if has_module_syntax(program) {
        return None;
    }
    let found = wrapper(program)?;
    if reenterable(found.function, scoping) {
        return None;
    }
    let globals = getters(found.object, scoping)?;
    let mut reads = Reads {
        ctx: Ctx { scoping },
        param: found.param,
        reads: Vec::new(),
        guarded: FxHashSet::default(),
    };
    reads.visit_function(found.function, ScopeFlags::Function);
    let total = reads.reads.len();
    if total != scoping.get_resolved_reference_ids(found.param).len() {
        return None;
    }
    let bound: FxHashSet<&str> = scoping.symbol_names().collect();
    let replaced: Vec<(Span, String)> = reads
        .reads
        .into_iter()
        .filter(|(span, _)| !reads.guarded.contains(span))
        .filter_map(|(span, key)| {
            let name = globals.get(&key)?;
            (!bound.contains(name.as_str())).then(|| (span, name.clone()))
        })
        .collect();
    let whole = replaced.len() == total;
    (!replaced.is_empty()).then_some(Plan {
        reads: replaced,
        whole,
    })
}

fn drop_pack_object(program: &mut Program<'_>) -> bool {
    let Some(Statement::ExpressionStatement(statement)) = program.body.first_mut() else {
        return false;
    };
    let Expression::CallExpression(call) = statement.expression.without_parentheses_mut() else {
        return false;
    };
    let Expression::FunctionExpression(function) = call.callee.without_parentheses_mut() else {
        return false;
    };
    function.params.items.clear();
    call.arguments.clear();
    true
}

struct Replace<'k, 'a> {
    reads: FxHashMap<Span, String>,
    builder: &'k AstBuilder<'a>,
    replaced: usize,
}

impl<'a> VisitMut<'a> for Replace<'_, 'a> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        let span = match it {
            Expression::StaticMemberExpression(m) => Some(m.span),
            Expression::ComputedMemberExpression(m) => Some(m.span),
            _ => None,
        };
        if let Some((span, name)) = span.and_then(|s| Some((s, self.reads.get(&s)?))) {
            let ident = Ident::from_str_in(name, self.builder);
            *it = Expression::new_identifier(span, ident, self.builder);
            self.replaced += 1;
            return;
        }
        walk_mut::walk_expression(self, it);
    }
}

pub(in crate::js_confuser) fn unpack_globals<'a>(program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
    let Some(plan) = plan(program, cx.scoping()) else {
        return;
    };
    let mut replace = Replace {
        reads: plan.reads.into_iter().collect(),
        builder: cx.ast(),
        replaced: 0,
    };
    replace.visit_program(program);
    let replaced = replace.replaced;
    let dropped = plan.whole && drop_pack_object(program);
    *cx.scoping_mut() = build_scoping(program).scoping;
    cx.binding_moved();
    cx.changed_by(replaced + usize::from(dropped));
}

#[cfg(test)]
mod tests {
    use super::plan;
    use untwist_core::parse::parse_program;
    use untwist_core::semantic::build_scoping;

    fn replaced(source: &str) -> Vec<String> {
        let alloc = oxc_allocator::Allocator::default();
        let parsed = parse_program(&alloc, source);
        let scoping = build_scoping(&parsed.program).scoping;
        plan(&parsed.program, &scoping)
            .map(|plan| plan.reads.into_iter().map(|(_, name)| name).collect())
            .unwrap_or_default()
    }

    fn whole(source: &str) -> bool {
        let alloc = oxc_allocator::Allocator::default();
        let parsed = parse_program(&alloc, source);
        let scoping = build_scoping(&parsed.program).scoping;
        plan(&parsed.program, &scoping).is_some_and(|plan| plan.whole)
    }

    #[test]
    fn the_pack_object_goes_only_when_every_read_is_replaced_and_arguments_is_unread() {
        assert!(whole(
            "(function(P){return P.w})({get w(){return window}});"
        ));
        assert!(!whole(
            "(function(P){return typeof P.w+P.w})({get w(){return window}});"
        ));
        assert!(!whole(
            "(function(P){return arguments[0]&&P.w})({get w(){return window}});"
        ));
    }

    #[test]
    fn a_wrapper_that_can_run_again_or_sits_beside_with_keeps_its_reads() {
        assert!(replaced("(function F(P){F.x;return P.w})({get w(){return window}});").is_empty());
        assert!(
            replaced("(function(P){arguments.callee;return P.w})({get w(){return window}});")
                .is_empty()
        );
        assert!(
            replaced("(function(P){with({}){}return P.w})({get w(){return window}});").is_empty()
        );
        assert_eq!(
            replaced("(function anonymous(P){return P.w})({get w(){return window}});"),
            ["window"]
        );
    }

    #[test]
    fn pack_getter_reads_become_the_globals_they_return() {
        let source = "(function anonymous(P){var g=P[\"w\"];return typeof P.w+P.c.log(1)+P.c})({get\"w\"(){return window},get c(){return console}});";
        assert_eq!(replaced(source), ["window", "console", "console"]);
    }

    #[test]
    fn a_pack_object_that_escapes_or_a_shadowed_global_is_kept() {
        assert!(replaced("(function(P){f(P);return P.w})({get w(){return window}});").is_empty());
        assert!(
            replaced("(function(P){var window;return P.w})({get w(){return window}});").is_empty()
        );
        assert!(replaced("(function(P){return P.w})({w:1});").is_empty());
    }
}
