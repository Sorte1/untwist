use std::cell::Cell;

use oxc_ast::ast::*;
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use oxc_traverse::TraverseCtx;

#[inline]
pub(super) fn ensure(
    scope_id: &Cell<Option<ScopeId>>,
    ctx: &mut TraverseCtx<'_, ()>,
    flags: impl FnOnce() -> ScopeFlags,
) {
    if scope_id.get().is_none() {
        assign(scope_id, ctx, flags());
    }
}

#[inline(never)]
fn assign(scope_id: &Cell<Option<ScopeId>>, ctx: &mut TraverseCtx<'_, ()>, flags: ScopeFlags) {
    scope_id.set(Some(ctx.create_child_scope_of_current(flags)));
}

pub(super) fn function_flags(function: &Function<'_>) -> ScopeFlags {
    strict_if(ScopeFlags::Function, function.has_use_strict_directive())
}

pub(super) fn arrow_flags(arrow: &ArrowFunctionExpression<'_>) -> ScopeFlags {
    strict_if(
        ScopeFlags::Function | ScopeFlags::Arrow,
        arrow.has_use_strict_directive(),
    )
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
            enter_block_statement(BlockStatement<'a>) => |_node| oxc_syntax::scope::ScopeFlags::empty();
            enter_function(Function<'a>) => |node| $crate::pass::group::fresh::function_flags(node);
            enter_arrow_function_expression(ArrowFunctionExpression<'a>) => |node| $crate::pass::group::fresh::arrow_flags(node);
            enter_catch_clause(CatchClause<'a>) => |_node| oxc_syntax::scope::ScopeFlags::CatchClause;
            enter_for_statement(ForStatement<'a>) => |_node| oxc_syntax::scope::ScopeFlags::empty();
            enter_for_in_statement(ForInStatement<'a>) => |_node| oxc_syntax::scope::ScopeFlags::empty();
            enter_for_of_statement(ForOfStatement<'a>) => |_node| oxc_syntax::scope::ScopeFlags::empty();
            enter_switch_statement(SwitchStatement<'a>) => |_node| oxc_syntax::scope::ScopeFlags::empty();
            enter_class(Class<'a>) => |_node| oxc_syntax::scope::ScopeFlags::StrictMode;
            enter_static_block(StaticBlock<'a>) => |_node| oxc_syntax::scope::ScopeFlags::ClassStaticBlock;
            enter_with_statement(WithStatement<'a>) => |_node| oxc_syntax::scope::ScopeFlags::With;
        }
    };
    ($($hook:ident($node_ty:ty) => |$node:ident| $flags:expr;)*) => {
        $(
            #[inline]
            fn $hook(&mut self, node: &mut $node_ty, ctx: &mut oxc_traverse::TraverseCtx<'a, ()>) {
                let $node = &*node;
                $crate::pass::group::fresh::ensure(&$node.scope_id, ctx, || $flags);
            }
        )*
    };
}

pub(crate) use fresh_scopes;
