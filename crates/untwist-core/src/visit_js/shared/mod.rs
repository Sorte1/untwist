mod table;

pub use table::{walk_js, Dispatch, Erased, Kind, Node, VisitJs};

const HOOK_WORDS: usize = 4;

#[derive(Clone, Copy)]
pub struct Hooks([u64; HOOK_WORDS]);

impl Hooks {
    pub const ALL: Hooks = Hooks([u64::MAX; HOOK_WORDS]);

    pub const fn of(kinds: &[Kind]) -> Hooks {
        let mut words = [0; HOOK_WORDS];
        let mut at = 0;
        while at < kinds.len() {
            let bit = kinds[at] as usize;
            words[bit / 64] |= 1 << (bit % 64);
            at += 1;
        }
        Hooks(words)
    }

    #[inline(always)]
    pub const fn has(self, kind: Kind) -> bool {
        let bit = kind as usize;
        self.0[bit / 64] & (1 << (bit % 64)) != 0
    }
}

#[cold]
#[inline(never)]
pub(super) fn unhooked() {
    unreachable!("a node was dispatched to a visitor that does not hook it");
}

macro_rules! visits {
    ($a:lifetime; $($name:ident $walk:ident $ty:ty;)*) => {
        #[allow(non_camel_case_types)]
        #[derive(Clone, Copy)]
        #[repr(u8)]
        pub enum Kind {
            enter_node,
            leave_node,
            enter_scope,
            leave_scope,
            visit_function,
            $($name,)*
        }

        #[allow(non_camel_case_types)]
        pub enum Node<'n, $a> {
            enter_node(AstKind<$a>),
            leave_node(AstKind<$a>),
            enter_scope(ScopeFlags, &'n Cell<Option<ScopeId>>),
            leave_scope,
            visit_function(&'n Function<$a>, ScopeFlags),
            $($name(&'n $ty),)*
        }

        pub trait VisitJs<$a>: Sized {
            const HOOKS: $crate::visit_js::Hooks = $crate::visit_js::Hooks::ALL;

            #[inline]
            fn enter_node(&mut self, _kind: AstKind<$a>) {}

            #[inline]
            fn leave_node(&mut self, _kind: AstKind<$a>) {}

            #[inline]
            fn enter_scope(&mut self, _flags: ScopeFlags, _scope_id: &Cell<Option<ScopeId>>) {}

            #[inline]
            fn leave_scope(&mut self) {}

            #[inline]
            fn alloc<T>(&self, t: &T) -> &$a T {
                unsafe { std::mem::transmute(t) }
            }

            #[inline]
            fn visit_function(&mut self, it: &Function<$a>, flags: ScopeFlags) {
                walk_js::walk_function(self, it, flags);
            }

            $(
                #[inline]
                fn $name(&mut self, it: &$ty) {
                    walk_js::$walk(self, it);
                }
            )*
        }

        pub mod walk_js {
            use super::*;

            #[inline]
            pub fn walk_function<$a, V: VisitJs<$a>>(visitor: &mut V, it: &Function<$a>, flags: ScopeFlags) {
                oxc_ast_visit::walk_js::walk_function(&mut Erased::new(visitor), it, flags);
            }

            $(
                #[inline]
                pub fn $walk<$a, V: VisitJs<$a>>(visitor: &mut V, it: &$ty) {
                    oxc_ast_visit::walk_js::$walk(&mut Erased::new(visitor), it);
                }
            )*
        }

        pub trait Dispatch<$a> {
            fn dispatch(&mut self, node: Node<'_, $a>);
        }

        impl<$a, V: VisitJs<$a>> Dispatch<$a> for V {
            fn dispatch(&mut self, node: Node<'_, $a>) {
                match node {
                    Node::enter_node(kind) if V::HOOKS.has(Kind::enter_node) => self.enter_node(kind),
                    Node::leave_node(kind) if V::HOOKS.has(Kind::leave_node) => self.leave_node(kind),
                    Node::enter_scope(flags, scope_id) if V::HOOKS.has(Kind::enter_scope) => {
                        self.enter_scope(flags, scope_id);
                    }
                    Node::leave_scope if V::HOOKS.has(Kind::leave_scope) => self.leave_scope(),
                    Node::visit_function(it, flags) if V::HOOKS.has(Kind::visit_function) => {
                        self.visit_function(it, flags);
                    }
                    $(Node::$name(it) if V::HOOKS.has(Kind::$name) => self.$name(it),)*
                    _ => super::unhooked(),
                }
            }
        }

        pub struct Erased<'v, $a> {
            target: &'v mut dyn Dispatch<$a>,
            hooks: $crate::visit_js::Hooks,
        }

        impl<'v, $a> Erased<'v, $a> {
            #[inline]
            pub fn new<V: VisitJs<$a>>(visitor: &'v mut V) -> Self {
                Erased { target: visitor, hooks: V::HOOKS }
            }
        }

        impl<$a> oxc_ast_visit::VisitJs<$a> for Erased<'_, $a> {
            #[inline]
            fn enter_node(&mut self, kind: AstKind<$a>) {
                if self.hooks.has(Kind::enter_node) {
                    self.target.dispatch(Node::enter_node(kind));
                }
            }

            #[inline]
            fn leave_node(&mut self, kind: AstKind<$a>) {
                if self.hooks.has(Kind::leave_node) {
                    self.target.dispatch(Node::leave_node(kind));
                }
            }

            #[inline]
            fn enter_scope(&mut self, flags: ScopeFlags, scope_id: &Cell<Option<ScopeId>>) {
                if self.hooks.has(Kind::enter_scope) {
                    self.target.dispatch(Node::enter_scope(flags, scope_id));
                }
            }

            #[inline]
            fn leave_scope(&mut self) {
                if self.hooks.has(Kind::leave_scope) {
                    self.target.dispatch(Node::leave_scope);
                }
            }

            #[inline]
            fn visit_function(&mut self, it: &Function<$a>, flags: ScopeFlags) {
                if self.hooks.has(Kind::visit_function) {
                    self.target.dispatch(Node::visit_function(it, flags));
                } else {
                    oxc_ast_visit::walk_js::walk_function(self, it, flags);
                }
            }

            $(
                #[inline]
                fn $name(&mut self, it: &$ty) {
                    if self.hooks.has(Kind::$name) {
                        self.target.dispatch(Node::$name(it));
                    } else {
                        oxc_ast_visit::walk_js::$walk(self, it);
                    }
                }
            )*
        }
    };
}

pub(crate) use visits;
