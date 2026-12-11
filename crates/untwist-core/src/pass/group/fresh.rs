use std::cell::Cell;

use oxc_ast::ast::*;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_traverse::TraverseCtx;

#[inline(never)]
pub(super) fn assign(
    scope_id: &Cell<Option<ScopeId>>,
    ctx: &mut TraverseCtx<'_, ()>,
    flags: ScopeFlags,
) {
    scope_id.set(Some(ctx.create_child_scope_of_current(flags)));
}

#[inline(never)]
pub(super) fn assign_function(function: &Function<'_>, ctx: &mut TraverseCtx<'_, ()>) {
    let flags = strict_if(ScopeFlags::Function, function.has_use_strict_directive());
    assign(&function.scope_id, ctx, flags);
}

#[inline(never)]
pub(super) fn assign_arrow(arrow: &ArrowFunctionExpression<'_>, ctx: &mut TraverseCtx<'_, ()>) {
    let flags = strict_if(
        ScopeFlags::Function | ScopeFlags::Arrow,
        arrow.has_use_strict_directive(),
    );
    assign(&arrow.scope_id, ctx, flags);
}

fn strict_if(flags: ScopeFlags, strict: bool) -> ScopeFlags {
    if strict {
        flags | ScopeFlags::StrictMode
    } else {
        flags
    }
}

macro_rules! fresh_scopes {
    () => {
        $crate::pass::group::fresh::fresh_scopes! {
            enter_block_statement(BlockStatement<'a>) => oxc_syntax::scope::ScopeFlags::empty();
            enter_for_statement(ForStatement<'a>) => oxc_syntax::scope::ScopeFlags::empty();
            enter_for_in_statement(ForInStatement<'a>) => oxc_syntax::scope::ScopeFlags::empty();
            enter_for_of_statement(ForOfStatement<'a>) => oxc_syntax::scope::ScopeFlags::empty();
            enter_switch_statement(SwitchStatement<'a>) => oxc_syntax::scope::ScopeFlags::empty();
            enter_catch_clause(CatchClause<'a>) => oxc_syntax::scope::ScopeFlags::CatchClause;
            enter_class(Class<'a>) => oxc_syntax::scope::ScopeFlags::StrictMode;
            enter_static_block(StaticBlock<'a>) => oxc_syntax::scope::ScopeFlags::ClassStaticBlock;
            enter_with_statement(WithStatement<'a>) => oxc_syntax::scope::ScopeFlags::With;
        }

        #[inline]
        fn enter_function(&mut self, node: &mut Function<'a>, ctx: &mut oxc_traverse::TraverseCtx<'a, ()>) {
            if node.scope_id.get().is_none() {
                $crate::pass::group::fresh::assign_function(node, ctx);
            }
        }

        #[inline]
        fn enter_arrow_function_expression(
            &mut self,
            node: &mut ArrowFunctionExpression<'a>,
            ctx: &mut oxc_traverse::TraverseCtx<'a, ()>,
        ) {
            if node.scope_id.get().is_none() {
                $crate::pass::group::fresh::assign_arrow(node, ctx);
            }
        }
    };
    ($($hook:ident($node_ty:ty) => $flags:expr;)*) => {
        $(
            #[inline]
            fn $hook(&mut self, node: &mut $node_ty, ctx: &mut oxc_traverse::TraverseCtx<'a, ()>) {
                if node.scope_id.get().is_none() {
                    $crate::pass::group::fresh::assign(
                        &node.scope_id,
                        ctx,
                        $flags,
                    );
                }
            }
        )*
    };
}

pub(crate) use fresh_scopes;
