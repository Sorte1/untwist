use oxc_allocator::Vec as AVec;
use oxc_ast::ast::*;
use oxc_ast_visit::{walk, walk_mut, Visit, VisitMut};
use oxc_syntax::scope::ScopeFlags;

type Seen<'h, T> = Option<&'h mut dyn FnMut(&T)>;
type Enter<'h, T> = Option<&'h mut dyn FnMut(&T) -> bool>;
type Edit<'h, T> = Option<&'h mut dyn FnMut(&mut T)>;
type Replace<'h, T> = Option<&'h mut dyn FnMut(&mut T) -> bool>;

#[derive(Default)]
pub(crate) struct Hooks<'h, 'a> {
    pub(crate) statement: Seen<'h, Statement<'a>>,
    pub(crate) expression: Seen<'h, Expression<'a>>,
    pub(crate) statements: Seen<'h, AVec<'a, Statement<'a>>>,
    pub(crate) declaration: Seen<'h, VariableDeclaration<'a>>,
    pub(crate) declarator: Enter<'h, VariableDeclarator<'a>>,
    pub(crate) reference: Seen<'h, IdentifierReference<'a>>,
    pub(crate) binding: Seen<'h, BindingIdentifier<'a>>,
    pub(crate) ret: Seen<'h, ReturnStatement<'a>>,
    pub(crate) function: Enter<'h, Function<'a>>,
    pub(crate) arrow: Enter<'h, ArrowFunctionExpression<'a>>,
    pub(crate) class: Enter<'h, Class<'a>>,
}

impl<'a> Visit<'a> for Hooks<'_, 'a> {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        if let Some(hook) = self.statement.as_mut() {
            hook(it);
        }
        walk::walk_statement(self, it);
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if let Some(hook) = self.expression.as_mut() {
            hook(it);
        }
        walk::walk_expression(self, it);
    }

    fn visit_statements(&mut self, it: &AVec<'a, Statement<'a>>) {
        if let Some(hook) = self.statements.as_mut() {
            hook(it);
        }
        walk::walk_statements(self, it);
    }

    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if let Some(hook) = self.declaration.as_mut() {
            hook(it);
        }
        walk::walk_variable_declaration(self, it);
    }

    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if self.declarator.as_mut().is_none_or(|hook| hook(it)) {
            walk::walk_variable_declarator(self, it);
        }
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if let Some(hook) = self.reference.as_mut() {
            hook(it);
        }
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        if let Some(hook) = self.binding.as_mut() {
            hook(it);
        }
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        if self.class.as_mut().is_none_or(|hook| hook(it)) {
            walk::walk_class(self, it);
        }
    }

    fn visit_return_statement(&mut self, it: &ReturnStatement<'a>) {
        if let Some(hook) = self.ret.as_mut() {
            hook(it);
        }
        walk::walk_return_statement(self, it);
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if self.function.as_mut().is_none_or(|hook| hook(it)) {
            walk::walk_function(self, it, flags);
        }
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        if self.arrow.as_mut().is_none_or(|hook| hook(it)) {
            walk::walk_arrow_function_expression(self, it);
        }
    }
}

#[derive(Default)]
pub(crate) struct HooksMut<'h, 'a> {
    pub(crate) statements: Edit<'h, AVec<'a, Statement<'a>>>,
    pub(crate) expression: Replace<'h, Expression<'a>>,
}

impl<'a> VisitMut<'a> for HooksMut<'_, 'a> {
    fn visit_statements(&mut self, it: &mut AVec<'a, Statement<'a>>) {
        if let Some(hook) = self.statements.as_mut() {
            hook(it);
        }
        walk_mut::walk_statements(self, it);
    }

    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if self.expression.as_mut().is_none_or(|hook| hook(it)) {
            walk_mut::walk_expression(self, it);
        }
    }
}
