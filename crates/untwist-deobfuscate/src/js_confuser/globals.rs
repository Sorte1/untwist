use oxc_allocator::GetAllocator;
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use untwist_core::ast_util::edit::{ExprEdits, StmtEdits};
use untwist_core::pass::{Cx, Interest, Pass};
use untwist_core::semantic::builtins::Reliance;
use untwist_core::semantic::{has_module_syntax, is_foreign_global, may_call_eval};
use untwist_eval::fold::Const;

use super::canon::string_constant;
use super::names::{names, Names};
use super::refs::{
    inside, judge_replaced, names_observed, no_op_helpers, scan, shared_elsewhere, Refs,
};
use super::strings::drop_declarators;
use super::strings::moved::{declared_bare, written_once};
use super::templates::matches_get_global;
use super::tokens::FIXED;
use crate::pure_calls::literal_data;

pub const PASS: &str = "inline-js-confuser-globals";

const GETTER_MARK: &str = "return globalThis";

const STANDARD_GLOBALS: [&str; 40] = [
    "console",
    "Math",
    "JSON",
    "Object",
    "Array",
    "String",
    "Number",
    "Boolean",
    "Symbol",
    "Date",
    "RegExp",
    "Error",
    "TypeError",
    "RangeError",
    "SyntaxError",
    "ReferenceError",
    "Promise",
    "Map",
    "Set",
    "WeakMap",
    "WeakSet",
    "Reflect",
    "Proxy",
    "BigInt",
    "Function",
    "parseInt",
    "parseFloat",
    "isNaN",
    "isFinite",
    "encodeURIComponent",
    "decodeURIComponent",
    "encodeURI",
    "decodeURI",
    "escape",
    "unescape",
    "setTimeout",
    "clearTimeout",
    "setInterval",
    "clearInterval",
    "globalThis",
];

static GLOBAL_OBJECT: Reliance = Reliance {
    roots: &["globalThis", "Object", "String"],
    members: &[],
};

#[derive(Default)]
pub struct InlineGlobals {
    settled: bool,
    retry: bool,
}

pub fn boxed<'a>() -> Box<dyn Pass<'a> + 'a> {
    Box::new(InlineGlobals::default())
}

fn declared_function<'k, 'a>(statement: &'k Statement<'a>) -> Option<(SymbolId, &'k Function<'a>)> {
    let Statement::FunctionDeclaration(function) = statement else {
        return None;
    };
    if function.r#async || function.generator {
        return None;
    }
    Some((function.id.as_ref()?.symbol_id.get()?, function))
}

fn symbol_of(expr: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    match expr.without_parentheses() {
        Expression::Identifier(id) => scoping.get_reference(id.reference_id.get()?).symbol_id(),
        _ => None,
    }
}

struct Getter {
    symbol: SymbolId,
    statement: Span,
}

fn getters(
    program: &Program<'_>,
    (refs, scoping): (&Refs<'_>, &Scoping),
    names: &Names,
    helpers: &FxHashSet<SymbolId>,
) -> Vec<Getter> {
    super::root::body(program)
        .iter()
        .filter(|statement| declared_function(statement).is_some())
        .filter(|statement| matches_get_global(statement, names))
        .filter_map(declared_function)
        .filter(|(symbol, function)| {
            refs.stable(*symbol, scoping)
                && refs
                    .all
                    .iter()
                    .filter(|(r, _)| inside(function.span, r.span))
                    .all(|(r, name)| match r.symbol {
                        None => FIXED.contains(name) && !is_foreign_global(name),
                        Some(s) => declared_within(function, s, scoping) || helpers.contains(&s),
                    })
        })
        .map(|(symbol, function)| Getter {
            symbol,
            statement: function.span,
        })
        .collect()
}

fn declared_within(function: &Function<'_>, symbol: SymbolId, scoping: &Scoping) -> bool {
    function.scope_id.get().is_some_and(|own| {
        scoping
            .scope_ancestors(scoping.symbol_scope_id(symbol))
            .any(|scope| scope == own)
    })
}

struct Holder {
    symbol: SymbolId,
    statement: Span,
    index: usize,
    moved: bool,
}

fn holder(
    program: &Program<'_>,
    getter: &Getter,
    refs: &Refs<'_>,
    scoping: &Scoping,
) -> Option<Holder> {
    let calls = refs.calls_of(getter.symbol);
    let [call] = calls else {
        return None;
    };
    if refs.of(getter.symbol).len() != 1 || !call.args.is_empty() {
        return None;
    }
    let declared = super::root::body(program)
        .iter()
        .enumerate()
        .find_map(|(index, statement)| {
            let Statement::VariableDeclaration(declaration) = statement else {
                return None;
            };
            let [declarator] = declaration.declarations.as_slice() else {
                return None;
            };
            let (BindingPattern::BindingIdentifier(id), Some(Expression::CallExpression(init))) =
                (&declarator.id, &declarator.init)
            else {
                return None;
            };
            let symbol = id.symbol_id.get()?;
            (init.span == call.span
                && init.arguments.is_empty()
                && declaration.kind == VariableDeclarationKind::Var
                && refs.stable(symbol, scoping))
            .then_some(Holder {
                symbol,
                statement: statement.span(),
                index,
                moved: false,
            })
        });
    declared.or_else(|| moved_holder(program, call.span, (refs, scoping)))
}

fn moved_holder(
    program: &Program<'_>,
    call: Span,
    (refs, scoping): (&Refs<'_>, &Scoping),
) -> Option<Holder> {
    let root = super::root::scope(program, scoping);
    super::root::body(program)
        .iter()
        .enumerate()
        .find_map(|(index, statement)| {
            let Statement::ExpressionStatement(expression) = statement else {
                return None;
            };
            let Expression::AssignmentExpression(assign) = &expression.expression else {
                return None;
            };
            let (
                AssignmentTarget::AssignmentTargetIdentifier(target),
                Expression::CallExpression(init),
            ) = (&assign.left, &assign.right)
            else {
                return None;
            };
            if init.span != call || assign.operator != AssignmentOperator::Assign {
                return None;
            }
            let symbol = scoping
                .get_reference(target.reference_id.get()?)
                .symbol_id()?;
            let once = written_once(symbol, (refs, scoping), root) == Some(target.span);
            (once && declared_bare(program, symbol)).then_some(Holder {
                symbol,
                statement: statement.span(),
                index,
                moved: true,
            })
        })
}

struct Mapper {
    symbol: SymbolId,
    statement: Span,
    cases: Vec<(String, String)>,
}

fn plain_param<'k, 'a>(function: &'k Function<'a>) -> Option<(SymbolId, &'k [Statement<'a>])> {
    let body = function.body.as_ref()?;
    if function.params.rest.is_some() || !body.directives.is_empty() {
        return None;
    }
    let [param] = function.params.items.as_slice() else {
        return None;
    };
    let (BindingPattern::BindingIdentifier(param), None) = (&param.pattern, &param.initializer)
    else {
        return None;
    };
    Some((param.symbol_id.get()?, &body.statements))
}

fn computed_key(key: &Expression<'_>) -> Option<String> {
    match key {
        Expression::StringLiteral(s) => s.value.as_str().map(str::to_string),
        Expression::NumericLiteral(n) => Some(n.value.to_string()),
        _ => None,
    }
}

fn is_rest_slot(expr: &Expression<'_>, rest: SymbolId, key: &str, scoping: &Scoping) -> bool {
    let (object, found) = match expr.without_parentheses() {
        Expression::ComputedMemberExpression(m) if !m.optional => {
            (&m.object, computed_key(&m.expression))
        }
        Expression::StaticMemberExpression(m) if !m.optional => {
            (&m.object, Some(m.property.name.to_string()))
        }
        _ => return false,
    };
    found.as_deref() == Some(key) && symbol_of(object, scoping) == Some(rest)
}

fn is_rest_length(target: &AssignmentTarget<'_>, rest: SymbolId, scoping: &Scoping) -> bool {
    let (object, found) = match target {
        AssignmentTarget::ComputedMemberExpression(m) => (&m.object, computed_key(&m.expression)),
        AssignmentTarget::StaticMemberExpression(m) => {
            (&m.object, Some(m.property.name.to_string()))
        }
        _ => return false,
    };
    found.as_deref() == Some("length") && symbol_of(object, scoping) == Some(rest)
}

fn masked_param<'k, 'a>(
    function: &'k Function<'a>,
    scoping: &Scoping,
) -> Option<(SymbolId, &'k [Statement<'a>])> {
    let body = function.body.as_ref()?;
    let rest = function.params.rest.as_ref()?;
    let BindingPattern::BindingIdentifier(rest) = &rest.rest.argument else {
        return None;
    };
    if !function.params.items.is_empty() || !body.directives.is_empty() {
        return None;
    }
    let rest = rest.symbol_id.get()?;
    let [Statement::ExpressionStatement(length), switch @ Statement::SwitchStatement(_)] =
        body.statements.as_slice()
    else {
        return None;
    };
    let Expression::AssignmentExpression(assign) = &length.expression else {
        return None;
    };
    let one = matches!(&assign.right, Expression::NumericLiteral(n) if n.value == 1.0);
    let target = is_rest_length(&assign.left, rest, scoping);
    (assign.operator == AssignmentOperator::Assign && one && target)
        .then(|| (rest, std::slice::from_ref(switch)))
}

fn mapper_cases(
    function: &Function<'_>,
    holder: SymbolId,
    scoping: &Scoping,
) -> Option<Vec<(String, String)>> {
    let (param, masked, statements) = match plain_param(function) {
        Some((param, statements)) => (param, false, statements),
        None => {
            let (rest, statements) = masked_param(function, scoping)?;
            (rest, true, statements)
        }
    };
    let [Statement::SwitchStatement(switch)] = statements else {
        return None;
    };
    let reads_param = match masked {
        false => symbol_of(&switch.discriminant, scoping) == Some(param),
        true => is_rest_slot(&switch.discriminant, param, "0", scoping),
    };
    if !reads_param {
        return None;
    }
    switch
        .cases
        .iter()
        .map(|case| {
            let key = string_constant(case.test.as_ref()?)?;
            let [Statement::ReturnStatement(ret)] = case.consequent.as_slice() else {
                return None;
            };
            let (object, name) = match ret.argument.as_ref()? {
                Expression::ComputedMemberExpression(member) => {
                    (&member.object, string_constant(&member.expression)?)
                }
                Expression::StaticMemberExpression(member) => {
                    (&member.object, member.property.name.to_string())
                }
                _ => return None,
            };
            (symbol_of(object, scoping) == Some(holder)).then_some((key, name))
        })
        .collect()
}

fn mappers(
    program: &Program<'_>,
    holder: &Holder,
    refs: &Refs<'_>,
    scoping: &Scoping,
) -> Vec<Mapper> {
    super::root::body(program)
        .iter()
        .filter_map(declared_function)
        .filter_map(|(symbol, function)| {
            let cases = mapper_cases(function, holder.symbol, scoping)?;
            refs.stable(symbol, scoping).then_some(Mapper {
                symbol,
                statement: function.span,
                cases,
            })
        })
        .collect()
}

fn reshaped_confuser(source: &str) -> bool {
    untwist_core::text::contains(source, GETTER_MARK)
        && (untwist_core::text::contains(source, "TextDecoder")
            || super::cff::HINTS
                .iter()
                .any(|hint| untwist_core::text::contains(source, hint)))
}

fn runs_no_code(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::FunctionDeclaration(_) => true,
        Statement::VariableDeclaration(declaration) => declaration.declarations.iter().all(|d| {
            matches!(d.id, BindingPattern::BindingIdentifier(_))
                && d.init.as_ref().is_none_or(|init| literal_data(init, true))
        }),
        _ => false,
    }
}

struct Plan {
    folds: Vec<(Span, String)>,
    removals: Vec<Span>,
    dead_var: Option<SymbolId>,
    note: Option<&'static str>,
    checked: Vec<Span>,
    symbols: Vec<SymbolId>,
}

fn bound_names(scoping: &Scoping) -> FxHashSet<&str> {
    scoping.symbol_names().collect()
}

fn analyse(program: &Program<'_>, scoping: &Scoping, nested_root: bool) -> Option<Plan> {
    if has_module_syntax(program) || !untwist_core::text::contains(program.source_text, GETTER_MARK)
    {
        return None;
    }
    let refs = scan(program, scoping);
    let names = names(program, scoping);
    let helpers = no_op_helpers(super::root::body(program), &refs, scoping);
    let found = getters(program, (&refs, scoping), &names, &helpers);
    let (getter, holder) = found
        .iter()
        .find_map(|g| Some((g, holder(program, g, &refs, scoping)?)))?;
    let mappers = mappers(program, &holder, &refs, scoping);
    if mappers.is_empty() {
        return None;
    }
    let refuse = |note| {
        Some(Plan {
            folds: Vec::new(),
            removals: Vec::new(),
            dead_var: None,
            note: Some(note),
            checked: Vec::new(),
            symbols: Vec::new(),
        })
    };
    if refs.has_with || may_call_eval(scoping) {
        return refuse("the program has a with statement or may call eval");
    }
    if !super::root::body(program)[..holder.index]
        .iter()
        .all(runs_no_code)
    {
        return refuse("code before the global object is fetched may call a mapper");
    }
    let skipped: Vec<Span> = [getter.statement, holder.statement]
        .into_iter()
        .chain(mappers.iter().map(|m| m.statement))
        .collect();
    let bound = bound_names(scoping);
    let machinery: Vec<SymbolId> = [getter.symbol, holder.symbol]
        .into_iter()
        .chain(mappers.iter().map(|m| m.symbol))
        .collect();
    if shared_elsewhere(program, scoping, nested_root, &machinery) {
        return refuse("another input names its machinery");
    }
    let mut folds = Vec::new();
    let mut complete = true;
    for mapper in &mappers {
        let calls = refs.calls_of(mapper.symbol);
        if calls.len() != refs.of(mapper.symbol).len() {
            complete = false;
        }
        for call in calls {
            let name = match call.args.as_slice() {
                [Some(Const::Str(key))] if !call.spread => mapper
                    .cases
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, n)| n.as_str()),
                _ => None,
            };
            match name {
                Some(name)
                    if STANDARD_GLOBALS.contains(&name)
                        && !bound.contains(name)
                        && !is_foreign_global(name) =>
                {
                    folds.push((call.span, name.to_string()))
                }
                _ => complete = false,
            }
        }
    }
    let holder_uses = refs
        .of(holder.symbol)
        .iter()
        .filter(|r| !inside(holder.statement, r.span))
        .all(|r| mappers.iter().any(|m| inside(m.statement, r.span)));
    let removals = if complete && holder_uses {
        skipped.clone()
    } else {
        Vec::new()
    };
    let note = (!folds.is_empty() && removals.is_empty())
        .then_some("its getter, holder or mapper is still used, so they are kept");
    let dead_var = (holder.moved && !removals.is_empty()).then_some(holder.symbol);
    Some(Plan {
        folds,
        removals,
        dead_var,
        note,
        checked: skipped,
        symbols: machinery,
    })
}

fn apply<'a>(plan: Plan, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
    let mut folds = ExprEdits::new();
    for (span, name) in &plan.folds {
        let Some(name) = STANDARD_GLOBALS
            .iter()
            .find(|global| **global == name.as_str())
        else {
            return;
        };
        let replacement = Expression::new_identifier(*span, *name, &*cx);
        if !folds.insert(*span, replacement) {
            return;
        }
    }
    let wanted = folds.len();
    let applied = folds.apply(program, cx.allocator(), cx.scoping_mut());
    cx.changed_by(applied);
    if applied != wanted {
        return;
    }
    let mut removals = StmtEdits::new();
    for span in &plan.removals {
        removals.remove(*span);
    }
    let removed = removals.apply(program, cx.allocator(), cx.scoping_mut());
    cx.changed_by(removed);
    let complete = !plan.removals.is_empty() && removed == plan.removals.len();
    let Some(dead) = plan.dead_var.filter(|_| complete) else {
        return;
    };
    if drop_declarators(program, &[dead]) > 0 {
        *cx.scoping_mut() = untwist_core::semantic::build_scoping(program).scoping;
        cx.binding_moved();
        cx.changed_by(1);
    }
}

impl<'a> Pass<'a> for InlineGlobals {
    fn name(&self) -> &'static str {
        PASS
    }

    fn interest(&self) -> Interest {
        Interest::ENTER_PROGRAM
    }

    fn reset(&mut self) {
        self.settled &= !self.retry;
    }

    fn enter_program(&mut self, program: &mut Program<'a>, cx: &mut Cx<'a, '_>) {
        if self.settled {
            return;
        }
        self.settled = true;
        let Some(plan) = analyse(program, cx.scoping(), cx.opts.nested_root) else {
            self.retry = !has_module_syntax(program) && reshaped_confuser(program.source_text);
            return;
        };
        self.retry = false;
        if plan.folds.is_empty() {
            if let Some(note) = plan.note {
                cx.note(format!("js-confuser global concealing kept: {note}"), None);
            }
            return;
        }
        let replacements = plan
            .folds
            .iter()
            .filter_map(|(span, name)| {
                let name = STANDARD_GLOBALS
                    .iter()
                    .find(|global| **global == name.as_str())?;
                Some((*span, Expression::new_identifier(*span, *name, &*cx)))
            })
            .collect();
        let Some(judged) = judge_replaced(
            program,
            cx,
            replacements,
            (&GLOBAL_OBJECT, &plan.checked),
            &plan.symbols,
        ) else {
            return;
        };
        if !cx.opts.unsafe_transforms && !judged.intact {
            cx.note("js-confuser global concealing kept: the program may replace globalThis, Object or String, which its global getter reads", None);
            return;
        }
        let judges_reach = !cx.opts.unsafe_transforms;
        if judges_reach && (judged.reach.reach.is_some() || judged.reach.reach_by_code.is_some()) {
            cx.note("js-confuser global concealing kept: code may reach its machinery through the global object or code text", None);
            return;
        }
        let mut plan = plan;
        if judges_reach && !plan.removals.is_empty() && names_observed(&judged.reach) {
            plan.removals.clear();
            cx.note("js-confuser global concealing: code may observe the global object's names, so its machinery is kept", None);
        } else if !plan.removals.is_empty() && judged.reach.outside_premise.is_some() {
            cx.note("js-confuser global concealing: the machinery was dropped under the outside-code premise", None);
        }
        if let Some(note) = plan.note {
            cx.note(format!("js-confuser global concealing: {note}"), None);
        }
        apply(plan, program, cx);
    }
}
