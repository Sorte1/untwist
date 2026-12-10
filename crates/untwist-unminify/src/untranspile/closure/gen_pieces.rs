use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_syntax::operator::AssignmentOperator;
use oxc_syntax::symbol::SymbolId;

use super::super::fingerprint::{self, Print};
use super::prints::{self, CAP};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holder {
    Top(SymbolId),
    Member(SymbolId, String),
}

pub struct Piece {
    pub at: usize,
    pub holder: Holder,
    pub print: Print,
    pub names: Vec<String>,
}

pub struct Alias {
    pub at: usize,
    pub owner: SymbolId,
    pub name: String,
    pub from: String,
}

pub struct Pieces {
    pub pieces: Vec<Piece>,
    pub aliases: Vec<Alias>,
}

fn top_symbol(expression: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Expression::Identifier(id) = expression.without_parentheses() else {
        return None;
    };
    let symbol = scoping.get_reference(id.reference_id.get()?).symbol_id()?;
    (scoping.symbol_scope_id(symbol) == scoping.root_scope_id()).then_some(symbol)
}

fn prototype_of(expression: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let Expression::StaticMemberExpression(member) = expression.without_parentheses() else {
        return None;
    };
    (!member.optional && member.property.name.as_str() == "prototype")
        .then(|| top_symbol(&member.object, scoping))
        .flatten()
}

fn member_of(expression: &Expression<'_>, scoping: &Scoping) -> Option<(SymbolId, String)> {
    match expression.without_parentheses() {
        Expression::StaticMemberExpression(member) if !member.optional => Some((
            prototype_of(&member.object, scoping)?,
            member.property.name.to_string(),
        )),
        Expression::ComputedMemberExpression(member) if !member.optional => {
            let Expression::StringLiteral(key) = &member.expression else {
                return None;
            };
            Some((
                prototype_of(&member.object, scoping)?,
                key.value.as_str()?.to_string(),
            ))
        }
        _ => None,
    }
}

fn target_of(target: &AssignmentTarget<'_>, scoping: &Scoping) -> Option<(SymbolId, String)> {
    match target {
        AssignmentTarget::StaticMemberExpression(member) if !member.optional => Some((
            prototype_of(&member.object, scoping)?,
            member.property.name.to_string(),
        )),
        AssignmentTarget::ComputedMemberExpression(member) if !member.optional => {
            let Expression::StringLiteral(key) = &member.expression else {
                return None;
            };
            Some((
                prototype_of(&member.object, scoping)?,
                key.value.as_str()?.to_string(),
            ))
        }
        _ => None,
    }
}

fn function_piece(
    at: usize,
    holder: Holder,
    function: &Function<'_>,
    own: Option<SymbolId>,
    scoping: &Scoping,
) -> Option<Piece> {
    let (print, names) =
        fingerprint::of_function_renamed(function, own, scoping.root_scope_id(), scoping, CAP)?;
    prints::record(|| {
        let external: Vec<String> = print
            .external
            .iter()
            .map(|(symbol, _)| scoping.symbol_name(symbol).to_string())
            .collect();
        let holder = match &holder {
            Holder::Top(symbol) => scoping.symbol_name(*symbol).to_string(),
            Holder::Member(owner, name) => format!("{}#{name}", scoping.symbol_name(*owner)),
        };
        format!(
            "piece {holder} {:#034x} names {names:?} external {external:?}",
            print.hash
        )
    });
    Some(Piece {
        at,
        holder,
        print,
        names,
    })
}

fn assignment<'k, 'a>(statement: &'k Statement<'a>) -> Option<&'k AssignmentExpression<'a>> {
    let Statement::ExpressionStatement(statement) = statement else {
        return None;
    };
    match statement.expression.without_parentheses() {
        Expression::AssignmentExpression(assign)
            if assign.operator == AssignmentOperator::Assign =>
        {
            Some(assign)
        }
        _ => None,
    }
}

impl Pieces {
    fn statement(&mut self, at: usize, statement: &Statement<'_>, scoping: &Scoping) {
        match statement {
            Statement::FunctionDeclaration(function) => {
                if let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get()) {
                    self.pieces.extend(function_piece(
                        at,
                        Holder::Top(symbol),
                        function,
                        Some(symbol),
                        scoping,
                    ));
                }
            }
            Statement::VariableDeclaration(declaration)
                if declaration.kind == VariableDeclarationKind::Var =>
            {
                for declarator in &declaration.declarations {
                    self.declarator(at, declarator, scoping);
                }
            }
            _ => self.member(at, statement, scoping),
        }
    }

    fn declarator(&mut self, at: usize, declarator: &VariableDeclarator<'_>, scoping: &Scoping) {
        let BindingPattern::BindingIdentifier(id) = &declarator.id else {
            return;
        };
        let Some(symbol) = id.symbol_id.get() else {
            return;
        };
        if let Some(Expression::FunctionExpression(function)) = declarator
            .init
            .as_ref()
            .map(Expression::without_parentheses)
        {
            self.pieces.extend(function_piece(
                at,
                Holder::Top(symbol),
                function,
                Some(symbol),
                scoping,
            ));
        }
    }

    fn member(&mut self, at: usize, statement: &Statement<'_>, scoping: &Scoping) {
        let Some(assign) = assignment(statement) else {
            return;
        };
        let Some((owner, name)) = target_of(&assign.left, scoping) else {
            return;
        };
        match assign.right.without_parentheses() {
            Expression::FunctionExpression(function) => {
                self.pieces.extend(function_piece(
                    at,
                    Holder::Member(owner, name),
                    function,
                    None,
                    scoping,
                ));
            }
            right => {
                if let Some((from_owner, from)) = member_of(right, scoping) {
                    if from_owner == owner {
                        self.aliases.push(Alias {
                            at,
                            owner,
                            name,
                            from,
                        });
                    }
                }
            }
        }
    }
}

pub fn collect(program: &Program<'_>, end: usize, scoping: &Scoping) -> Pieces {
    let mut pieces = Pieces {
        pieces: Vec::new(),
        aliases: Vec::new(),
    };
    for (at, statement) in program.body.iter().enumerate().take(end) {
        pieces.statement(at, statement, scoping);
    }
    pieces
}
