use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_syntax::scope::ScopeFlags;

pub(crate) trait ClassThis<'a>: Visit<'a> {
    fn in_class_body(&mut self, visit: &mut dyn FnMut(&mut Self));
}

pub(crate) fn walk_class<'a, V: ClassThis<'a>>(visitor: &mut V, class: &Class<'a>) {
    for decorator in &class.decorators {
        visitor.visit_decorator(decorator);
    }
    if let Some(id) = &class.id {
        visitor.visit_binding_identifier(id);
    }
    if let Some(heritage) = &class.heritage {
        visitor.visit_class_heritage(heritage);
    }
    for element in &class.body.body {
        outer_parts(visitor, element);
        visitor.in_class_body(&mut |visitor| body_part(visitor, element));
    }
}

fn outer_parts<'a, V: Visit<'a>>(visitor: &mut V, element: &ClassElement<'a>) {
    let decorators = match element {
        ClassElement::MethodDefinition(method) => &method.decorators,
        ClassElement::PropertyDefinition(property) => &property.decorators,
        ClassElement::AccessorProperty(property) => &property.decorators,
        ClassElement::StaticBlock(_) | ClassElement::TSIndexSignature(_) => return,
    };
    for decorator in decorators {
        visitor.visit_decorator(decorator);
    }
    if let Some(key) = element.property_key().filter(|_| element.computed()) {
        visitor.visit_property_key(key);
    }
}

fn body_part<'a, V: Visit<'a>>(visitor: &mut V, element: &ClassElement<'a>) {
    match element {
        ClassElement::MethodDefinition(method) => {
            visitor.visit_function(&method.value, ScopeFlags::Function);
        }
        ClassElement::PropertyDefinition(property) => {
            if let Some(value) = &property.value {
                visitor.visit_expression(value);
            }
        }
        ClassElement::AccessorProperty(property) => {
            if let Some(value) = &property.value {
                visitor.visit_expression(value);
            }
        }
        ClassElement::StaticBlock(block) => visitor.visit_static_block(block),
        ClassElement::TSIndexSignature(_) => {}
    }
}
