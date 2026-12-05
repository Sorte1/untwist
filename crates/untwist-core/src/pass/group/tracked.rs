use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_traverse::{Traverse, TraverseCtx};

use super::super::interest::{ExpressionKind, Interest, StatementKind};
use super::super::skip::{self, NodeKind};
use super::super::Cx;
use super::walk::program_hooks;
use super::{Dispatched, PassGroup};

#[derive(Default)]
pub(crate) struct KindTrack {
    pub(super) tracking: bool,
    attributing: bool,
    pending: bool,
    pub(super) unattributed: bool,
    open: Vec<NodeKind>,
}

impl KindTrack {
    #[inline]
    pub(crate) fn changed(&mut self) {
        if !self.tracking {
            return;
        }
        if self.attributing {
            self.pending = true;
        } else {
            self.unattributed = true;
        }
    }

    fn settle(&mut self, before: NodeKind, after: NodeKind) {
        self.attributing = false;
        if let Some(top) = self.open.last_mut() {
            *top = after;
        }
        if std::mem::take(&mut self.pending) {
            let open = self.open.iter().copied();
            skip::bump_kinds([before, after].into_iter().chain(open));
        }
    }
}

trait Tracked: Dispatched {
    fn kind(&self) -> NodeKind;
}

impl Tracked for Expression<'_> {
    fn kind(&self) -> NodeKind {
        NodeKind::Expression(ExpressionKind::of(self))
    }
}

impl Tracked for Statement<'_> {
    fn kind(&self) -> NodeKind {
        NodeKind::Statement(StatementKind::of(self))
    }
}

macro_rules! tracked {
    ($($name:ident / $hook:ident($node_ty:ty) => $bit:ident, $entering:literal;)*) => {
        $(
            pub(super) fn $name(&mut self, node: &mut $node_ty, ctx: &mut TraverseCtx<'a, ()>) {
                let before = node.kind();
                let PassGroup {
                    passes,
                    names,
                    counts,
                    hooks,
                    opts,
                    notes,
                    scratch,
                    ..
                } = self;
                if $entering {
                    scratch.kinds.open.push(before);
                }
                scratch.kinds.attributing = true;
                let mut kind = node.kind_index();
                for &index in &hooks[Interest::$bit.slot()] {
                    let (Some(pass), Some(count), Some(name)) =
                        (passes.get_mut(index), counts.get_mut(index), names.get(index))
                    else {
                        continue;
                    };
                    if !<$node_ty as Dispatched>::includes(&pass.interest(), kind) {
                        continue;
                    }
                    let mut cx = Cx {
                        tcx: ctx,
                        changes: count,
                        opts,
                        notes,
                        pass_name: name,
                        scratch,
                    };
                    pass.$hook(node, &mut cx);
                    kind = node.kind_index();
                }
                scratch.kinds.settle(before, node.kind());
                if !$entering {
                    scratch.kinds.open.pop();
                }
            }
        )*
    };
}

impl<'a> PassGroup<'a> {
    tracked! {
        tracked_enter_statement / enter_statement(Statement<'a>) => ENTER_STATEMENT, true;
        tracked_exit_statement / exit_statement(Statement<'a>) => EXIT_STATEMENT, false;
        tracked_enter_expression / enter_expression(Expression<'a>) => ENTER_EXPRESSION, true;
        tracked_exit_expression / exit_expression(Expression<'a>) => EXIT_EXPRESSION, false;
    }

    pub(crate) fn tracks_every_edit(&self) -> bool {
        self.scratch.kinds.tracking && !self.scratch.kinds.unattributed
    }
}

pub(super) struct Tracking<'g, 'a>(pub(super) &'g mut PassGroup<'a>);

fn tracking<'s, 'a>(tracking: &'s mut Tracking<'_, 'a>) -> &'s mut PassGroup<'a> {
    tracking.0
}

macro_rules! forwarded {
    ($($hook:ident / $dispatch:ident($node_ty:ty);)*) => {
        $(
            fn $hook(&mut self, node: &mut $node_ty, ctx: &mut TraverseCtx<'a, ()>) {
                self.0.$dispatch(node, ctx)
            }
        )*
    };
}

macro_rules! listed {
    ($($hook:ident / $dispatch:ident($node_ty:ty);)*) => {
        $(
            fn $hook(&mut self, node: &mut $node_ty, ctx: &mut TraverseCtx<'a, ()>) {
                self.0.$dispatch::<false>(node, ctx)
            }
        )*
    };
}

impl<'a> Traverse<'a, ()> for Tracking<'_, 'a> {
    program_hooks!(tracking);

    forwarded! {
        enter_expression / tracked_enter_expression(Expression<'a>);
        exit_expression / tracked_exit_expression(Expression<'a>);
        enter_statement / tracked_enter_statement(Statement<'a>);
        exit_statement / tracked_exit_statement(Statement<'a>);
    }

    listed! {
        enter_statements / dispatch_enter_statements(AVec<'a, Statement<'a>>);
        exit_statements / dispatch_exit_statements(AVec<'a, Statement<'a>>);
        exit_function / dispatch_exit_function(Function<'a>);
        exit_arrow_function_expression / dispatch_exit_arrow_function_expression(ArrowFunctionExpression<'a>);
        exit_variable_declaration / dispatch_exit_variable_declaration(VariableDeclaration<'a>);
        exit_object_property / dispatch_exit_object_property(ObjectProperty<'a>);
        exit_method_definition / dispatch_exit_method_definition(MethodDefinition<'a>);
        exit_property_definition / dispatch_exit_property_definition(PropertyDefinition<'a>);
        exit_template_literal / dispatch_exit_template_literal(TemplateLiteral<'a>);
        exit_assignment_target / dispatch_exit_assignment_target(AssignmentTarget<'a>);
    }
}
