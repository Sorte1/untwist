use rustc_hash::FxHashMap;
use untwist_core::semantic::builtins::const_global_aliases;
use untwist_core::semantic::never_rebound;

use super::*;

const GLOBAL_OBJECTS: [&str; 7] = [
    "globalThis",
    "window",
    "self",
    "global",
    "top",
    "parent",
    "frames",
];
const CODE_RUNNERS: [&str; 3] = ["eval", "Function", "execScript"];
const PRIMITIVE_METHODS: [&str; 7] = [
    "toString", "search", "indexOf", "join", "charAt", "test", "replace",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Key {
    Static,
    Other,
    Unknown,
}

impl Key {
    pub(super) fn named(name: &str) -> Self {
        match names_a_static(name) {
            true => Key::Static,
            false => Key::Other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Function,
    Data,
    Unknown,
}

pub(super) struct Facts<'s> {
    scoping: &'s Scoping,
    texts: FxHashMap<SymbolId, String>,
    functions: FxHashSet<SymbolId>,
    globals: FxHashSet<SymbolId>,
    held: FxHashSet<SymbolId>,
}

struct Collect<'f, 's> {
    facts: &'f mut Facts<'s>,
}

impl<'s> Facts<'s> {
    pub(super) fn of(program: &Program<'_>, scoping: &'s Scoping) -> Self {
        let mut facts = Self {
            scoping,
            texts: FxHashMap::default(),
            functions: FxHashSet::default(),
            globals: const_global_aliases(program, scoping),
            held: FxHashSet::default(),
        };
        loop {
            let known = (facts.held.len(), facts.texts.len());
            Collect { facts: &mut facts }.visit_program(program);
            if known == (facts.held.len(), facts.texts.len()) {
                return facts;
            }
        }
    }

    pub(super) fn symbol(&self, id: &IdentifierReference<'_>) -> Option<SymbolId> {
        let reference = id.reference_id.get()?;
        self.scoping.get_reference(reference).symbol_id()
    }

    pub(super) fn is_unbound(&self, expression: &Expression<'_>, names: &[&str]) -> bool {
        matches!(
            expression.without_parentheses(),
            Expression::Identifier(id)
                if names.contains(&id.name.as_str()) && self.symbol(id).is_none()
        )
    }

    fn bound(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        match expression.without_parentheses() {
            Expression::Identifier(id) => self.symbol(id),
            _ => None,
        }
    }

    pub(super) fn text(&self, expression: &Expression<'_>) -> Option<String> {
        match expression.without_parentheses() {
            Expression::StringLiteral(literal) => literal.value.as_str().map(str::to_string),
            Expression::TemplateLiteral(template) => template
                .single_quasi()
                .and_then(|cooked| cooked.as_str().map(str::to_string)),
            Expression::BinaryExpression(binary) if binary.operator == BinaryOperator::Addition => {
                Some(self.text(&binary.left)? + &self.text(&binary.right)?)
            }
            other => self.texts.get(&self.bound(other)?).cloned(),
        }
    }

    pub(super) fn key(&self, expression: &Expression<'_>) -> Key {
        if let Some(name) = self.text(expression) {
            return Key::named(&name);
        }
        match expression.without_parentheses() {
            Expression::NumericLiteral(_) | Expression::UpdateExpression(_) => Key::Other,
            Expression::BinaryExpression(binary) if binary.operator != BinaryOperator::Addition => {
                Key::Other
            }
            Expression::ConditionalExpression(choice) => {
                match (self.key(&choice.consequent), self.key(&choice.alternate)) {
                    (Key::Other, Key::Other) => Key::Other,
                    _ => Key::Unknown,
                }
            }
            _ => Key::Unknown,
        }
    }

    pub(super) fn property_name(&self, key: &PropertyKey<'_>) -> Option<String> {
        match key {
            PropertyKey::StaticIdentifier(id) => Some(id.name.to_string()),
            PropertyKey::PrivateIdentifier(_) => Some(String::new()),
            other => {
                let expression = other.as_expression()?;
                self.text(expression)
                    .or_else(|| (self.key(expression) == Key::Other).then(String::new))
            }
        }
    }

    pub(super) fn member_name(&self, member: &MemberExpression<'_>) -> Option<String> {
        match member {
            MemberExpression::ComputedMemberExpression(computed) => self.text(&computed.expression),
            MemberExpression::StaticMemberExpression(named) => {
                Some(named.property.name.to_string())
            }
            MemberExpression::PrivateFieldExpression(_) => Some(String::new()),
        }
    }

    pub(super) fn kind(&self, expression: &Expression<'_>) -> Kind {
        match expression.without_parentheses() {
            Expression::FunctionExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::ClassExpression(_) => Kind::Function,
            Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::ArrayExpression(_)
            | Expression::ObjectExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::UpdateExpression(_) => Kind::Data,
            Expression::CallExpression(call) => {
                let primitive = call
                    .callee
                    .without_parentheses()
                    .as_member_expression()
                    .and_then(|member| self.member_name(member))
                    .is_some_and(|name| PRIMITIVE_METHODS.contains(&name.as_str()));
                match primitive {
                    true => Kind::Data,
                    false => Kind::Unknown,
                }
            }
            other => match self.bound(other) {
                Some(symbol) if self.functions.contains(&symbol) => Kind::Function,
                Some(symbol) if self.texts.contains_key(&symbol) => Kind::Data,
                _ => Kind::Unknown,
            },
        }
    }

    fn is_global_object(&self, expression: &Expression<'_>) -> bool {
        self.is_unbound(expression, &GLOBAL_OBJECTS)
            || self
                .bound(expression)
                .is_some_and(|symbol| self.globals.contains(&symbol))
    }

    pub(super) fn may_be_regexp(&self, expression: &Expression<'_>) -> bool {
        let expression = expression.without_parentheses();
        if let Some(member) = expression.as_member_expression() {
            return match self.member_name(member).as_deref() {
                Some(REGEXP) => true,
                Some(CONSTRUCTOR) => self.kind(member.object()) == Kind::Unknown,
                Some(_) => false,
                None => self.is_global_object(member.object()) && self.unknown_key(member),
            };
        }
        self.is_unbound(expression, &[REGEXP])
            || self
                .bound(expression)
                .is_some_and(|symbol| self.held.contains(&symbol))
    }

    fn unknown_key(&self, member: &MemberExpression<'_>) -> bool {
        matches!(
            member,
            MemberExpression::ComputedMemberExpression(computed)
                if self.key(&computed.expression) == Key::Unknown
        )
    }

    pub(super) fn runs_code(&self, expression: &Expression<'_>) -> bool {
        self.is_unbound(expression, &CODE_RUNNERS)
    }

    fn learn(&mut self, symbol: Option<SymbolId>, init: &Expression<'_>) {
        let Some(symbol) = symbol else {
            return;
        };
        if self.may_be_regexp(init) {
            self.held.insert(symbol);
        }
        if !never_rebound(self.scoping, symbol) {
            return;
        }
        if let Some(text) = self.text(init) {
            self.texts.insert(symbol, text);
        }
        if self.kind(init) == Kind::Function {
            self.functions.insert(symbol);
        }
    }
}

impl<'a> VisitJs<'a> for Collect<'_, '_> {
    untwist_core::hooks!(enter_node);

    fn enter_node(&mut self, kind: AstKind<'a>) {
        match kind {
            AstKind::VariableDeclarator(declarator) => {
                if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                {
                    self.facts.learn(id.symbol_id.get(), init);
                }
            }
            AstKind::AssignmentExpression(assign) => {
                if let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left {
                    let symbol = self.facts.symbol(id);
                    self.facts.learn(symbol, &assign.right);
                }
            }
            AstKind::Function(function) if function.is_declaration() => {
                let symbol = function.id.as_ref().and_then(|id| id.symbol_id.get());
                if let Some(symbol) = symbol {
                    if never_rebound(self.facts.scoping, symbol) {
                        self.facts.functions.insert(symbol);
                    }
                }
            }
            _ => {}
        }
    }
}
