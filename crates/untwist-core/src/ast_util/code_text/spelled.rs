use oxc_ast::ast::{IdentifierName, Program, StringLiteral, TemplateElement};

use crate::visit_js::VisitJs;

struct Spelled<'n> {
    names: &'n [String],
    found: bool,
}

impl Spelled<'_> {
    fn text(&mut self, text: &str) {
        self.found |= self.names.iter().any(|name| name == text);
    }
}

impl<'a> VisitJs<'a> for Spelled<'_> {
    crate::hooks!(
        visit_identifier_name,
        visit_string_literal,
        visit_template_element
    );

    fn visit_identifier_name(&mut self, it: &IdentifierName<'a>) {
        self.text(it.name.as_str());
    }

    fn visit_string_literal(&mut self, it: &StringLiteral<'a>) {
        if let Some(text) = it.value.as_str() {
            self.text(text);
        }
    }

    fn visit_template_element(&mut self, it: &TemplateElement<'a>) {
        if let Some(text) = it.value.cooked.as_ref().and_then(|text| text.as_str()) {
            self.text(text);
        }
    }
}

pub(super) fn spells_one_of(program: &Program<'_>, names: &[String]) -> bool {
    let mut spelled = Spelled {
        names,
        found: false,
    };
    if !names.is_empty() {
        spelled.visit_program(program);
    }
    spelled.found
}
