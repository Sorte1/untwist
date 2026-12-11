use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::ContentEq;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use untwist_core::visit_js::VisitJs;

pub const MAX_PARAMS: usize = 8;
pub const UNUSED: u8 = u8::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Forwarded {
    pub count: usize,
    pub args: [u8; MAX_PARAMS],
    pub len: u8,
}

#[derive(Default)]
struct Reads {
    refs: Vec<Option<SymbolId>>,
    unresolved: Vec<bool>,
    refused: bool,
}

impl Reads {
    fn of(statements: &[Statement<'_>], scoping: &Scoping) -> Self {
        let mut reads = Reads::default();
        let mut walk = ReadWalk {
            reads: &mut reads,
            scoping,
        };
        for statement in statements {
            walk.visit_statement(statement);
        }
        reads
    }
}

struct ReadWalk<'r, 's> {
    reads: &'r mut Reads,
    scoping: &'s Scoping,
}

impl<'a> VisitJs<'a> for ReadWalk<'_, '_> {
    untwist_core::hooks!(
        visit_identifier_reference,
        visit_binding_identifier,
        visit_function,
        visit_arrow_function_expression,
        visit_class,
        visit_super,
        visit_new_target,
        visit_return_statement,
        visit_yield_expression,
        visit_await_expression,
    );

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let symbol = it
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
        self.reads.refs.push(symbol);
        self.reads
            .unresolved
            .push(symbol.is_none() && it.name.as_str() == "arguments");
    }

    fn visit_binding_identifier(&mut self, _it: &BindingIdentifier<'a>) {
        self.reads.refused = true;
    }

    fn visit_function(&mut self, _it: &Function<'a>, _flags: ScopeFlags) {
        self.reads.refused = true;
    }

    fn visit_arrow_function_expression(&mut self, _it: &ArrowFunctionExpression<'a>) {
        self.reads.refused = true;
    }

    fn visit_class(&mut self, _it: &Class<'a>) {
        self.reads.refused = true;
    }

    fn visit_super(&mut self, _it: &Super) {
        self.reads.refused = true;
    }

    fn visit_new_target(&mut self, _it: &NewTarget) {
        self.reads.refused = true;
    }

    fn visit_return_statement(&mut self, _it: &ReturnStatement<'a>) {
        self.reads.refused = true;
    }

    fn visit_yield_expression(&mut self, _it: &YieldExpression<'a>) {
        self.reads.refused = true;
    }

    fn visit_await_expression(&mut self, _it: &AwaitExpression<'a>) {
        self.reads.refused = true;
    }
}

fn simple_params(function: &Function<'_>) -> Option<Vec<SymbolId>> {
    if function.params.rest.is_some() || function.params.items.len() > MAX_PARAMS {
        return None;
    }
    function
        .params
        .items
        .iter()
        .map(|param| match &param.pattern {
            BindingPattern::BindingIdentifier(id) if param.initializer.is_none() => {
                id.symbol_id.get()
            }
            _ => None,
        })
        .collect()
}

fn unwritten(symbol: SymbolId, scoping: &Scoping) -> bool {
    scoping.symbol_redeclarations(symbol).is_empty()
        && !scoping
            .get_resolved_references(symbol)
            .any(|reference| reference.is_write())
}

fn pair(
    parent: Option<SymbolId>,
    child: Option<SymbolId>,
    (parent_params, child_params): (&[SymbolId], &[SymbolId]),
    args: &mut [u8; MAX_PARAMS],
) -> bool {
    let Some(parent) = parent else {
        return child.is_none();
    };
    let Some(slot) = parent_params.iter().position(|param| *param == parent) else {
        return child == Some(parent);
    };
    let Some(index) = child
        .and_then(|child| child_params.iter().position(|param| *param == child))
        .and_then(|index| u8::try_from(index).ok())
    else {
        return false;
    };
    match args[slot] {
        UNUSED => {
            args[slot] = index;
            true
        }
        seen => seen == index,
    }
}

fn mapped(
    parent: &Reads,
    child: &Reads,
    params: (&[SymbolId], &[SymbolId]),
) -> Option<[u8; MAX_PARAMS]> {
    if parent.refused || child.refused || parent.refs.len() != child.refs.len() {
        return None;
    }
    if parent
        .unresolved
        .iter()
        .chain(&child.unresolved)
        .any(|named| *named)
    {
        return None;
    }
    let mut args = [UNUSED; MAX_PARAMS];
    parent
        .refs
        .iter()
        .zip(&child.refs)
        .all(|(parent, child)| pair(*parent, *child, params, &mut args))
        .then_some(args)
}

fn trimmed(args: &[u8; MAX_PARAMS], params: usize) -> u8 {
    let used = args[..params]
        .iter()
        .rposition(|arg| *arg != UNUSED)
        .map_or(0, |last| last + 1);
    u8::try_from(used).unwrap_or(0)
}

pub fn forwarded(
    ctor: &Function<'_>,
    parent: &Function<'_>,
    scoping: &Scoping,
) -> Option<Forwarded> {
    let parent_body = &parent.body.as_ref()?.statements;
    let child_body = &ctor.body.as_ref()?.statements;
    let count = parent_body.len();
    if count == 0 || child_body.len() < count {
        return None;
    }
    let prefix = &child_body[..count];
    let same = parent_body
        .iter()
        .zip(prefix)
        .all(|(parent, child)| parent.content_eq(child));
    if !same {
        return None;
    }
    let parent_params = simple_params(parent)?;
    let child_params = simple_params(ctor)?;
    let all_unwritten = parent_params
        .iter()
        .chain(&child_params)
        .all(|param| unwritten(*param, scoping));
    if !all_unwritten {
        return None;
    }
    let args = mapped(
        &Reads::of(parent_body, scoping),
        &Reads::of(prefix, scoping),
        (&parent_params, &child_params),
    )?;
    Some(Forwarded {
        count,
        args,
        len: trimmed(&args, parent_params.len()),
    })
}
