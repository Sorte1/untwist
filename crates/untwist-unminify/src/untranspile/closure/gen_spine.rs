use oxc_allocator::{Allocator, CloneIn};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_syntax::operator::{BinaryOperator, LogicalOperator, UnaryOperator};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use untwist_core::visit_js::{walk_js, VisitJs};

use untwist_core::pass::Cx;

use super::super::machine_check::Plain;

pub type LeafId = usize;
pub type ExprId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    TryStart {
        catch: u32,
        finally: Option<u32>,
    },
    FinallyOnly(u32),
    EnterFinally {
        catch: u32,
        finally: u32,
        depth: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Exit {
    Yield {
        value: ExprId,
        resume: u32,
        delegate: bool,
    },
    Goto(u32),
    Return(Option<ExprId>),
    LeaveTry {
        next: u32,
        catch: u32,
    },
    LeaveFinally(u32, u32),
    Through(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddrTest {
    pub value: u32,
    pub equal: bool,
}

impl AddrTest {
    pub fn holds(self, address: u32) -> bool {
        (address == self.value) == self.equal
    }

    fn negated(self) -> Self {
        Self {
            value: self.value,
            equal: !self.equal,
        }
    }
}

pub enum Sp {
    Leaf(LeafId),
    CatchLeaf(LeafId, u32),
    Op(Op),
    Exit(Exit),
    Settle(Exit),
    Break,
    AddrIf {
        test: AddrTest,
        then: Vec<Sp>,
        otherwise: Vec<Sp>,
    },
    If {
        test: ExprId,
        then: Vec<Sp>,
        otherwise: Vec<Sp>,
    },
    Switch(Vec<(Option<u32>, Vec<Sp>)>),
}

pub struct Spine<'a> {
    pub body: Vec<Sp>,
    pub leaves: Vec<Option<Statement<'a>>>,
    pub thrown: Vec<bool>,
    pub exprs: Vec<Option<Expression<'a>>>,
}

pub struct Ctx<'s> {
    pub symbol: SymbolId,
    pub scoping: &'s Scoping,
}

impl Ctx<'_> {
    pub fn is_ctx(&self, expression: &Expression<'_>) -> bool {
        super::super::identify::resolved(expression, self.scoping) == Some(self.symbol)
    }

    pub fn call<'k, 'a>(
        &self,
        expression: &'k Expression<'a>,
    ) -> Option<(&'k str, &'k [Argument<'a>])> {
        let Expression::CallExpression(call) = expression.without_parentheses() else {
            return None;
        };
        let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
            return None;
        };
        let plain = !call.optional && !member.optional && self.is_ctx(&member.object);
        plain.then(|| (member.property.name.as_str(), call.arguments.as_slice()))
    }

    fn address_test(&self, expression: &Expression<'_>) -> Option<AddrTest> {
        let Expression::BinaryExpression(binary) = expression.without_parentheses() else {
            return None;
        };
        let equal = match binary.operator {
            BinaryOperator::Equality | BinaryOperator::StrictEquality => true,
            BinaryOperator::Inequality | BinaryOperator::StrictInequality => false,
            _ => return None,
        };
        let reads = |side: &Expression<'_>| {
            self.call(side)
                .is_some_and(|(name, args)| name == "getNextAddressJsc" && args.is_empty())
        };
        let value = if reads(&binary.left) {
            number(&binary.right)?
        } else if reads(&binary.right) {
            number(&binary.left)?
        } else {
            return None;
        };
        Some(AddrTest { value, equal })
    }

    fn is_address_read(&self, expression: &Expression<'_>) -> bool {
        self.call(expression)
            .is_some_and(|(name, args)| name == "getNextAddressJsc" && args.is_empty())
    }
}

fn through(target: u32) -> Exit {
    match target {
        0 => Exit::Return(None),
        target => Exit::Through(target),
    }
}

pub fn number(expression: &Expression<'_>) -> Option<u32> {
    match expression.without_parentheses() {
        Expression::NumericLiteral(literal)
            if literal.value.fract() == 0.0
                && (0.0..=f64::from(u16::MAX)).contains(&literal.value) =>
        {
            Some(literal.value as u32)
        }
        _ => None,
    }
}

fn argument_number(args: &[Argument<'_>], index: usize) -> Option<Option<u32>> {
    match args.get(index) {
        None => Some(None),
        Some(argument) => number(argument.as_expression()?).map(Some),
    }
}

struct Mentions<'c, 's> {
    ctx: &'c Ctx<'s>,
    found: bool,
}

impl<'a> VisitJs<'a> for Mentions<'_, '_> {
    untwist_core::hooks!(visit_identifier_reference);

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let symbol = it
            .reference_id
            .get()
            .and_then(|reference| self.ctx.scoping.get_reference(reference).symbol_id());
        self.found |= symbol == Some(self.ctx.symbol);
    }
}

pub fn mentions_statement(statement: &Statement<'_>, ctx: &Ctx<'_>) -> bool {
    let mut mentions = Mentions { ctx, found: false };
    mentions.visit_statement(statement);
    mentions.found
}

pub fn mentions(expression: &Expression<'_>, ctx: &Ctx<'_>) -> bool {
    let mut mentions = Mentions { ctx, found: false };
    mentions.visit_expression(expression);
    mentions.found
}

struct Reads<'c, 's> {
    ctx: &'c Ctx<'s>,
    catch: Option<Option<u32>>,
    bad: bool,
}

impl<'a> VisitJs<'a> for Reads<'_, '_> {
    untwist_core::hooks!(visit_expression, visit_identifier_reference);

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if let Some((name, args)) = self.ctx.call(it) {
            match name {
                "getYieldResultJsc" if args.is_empty() => return,
                "enterCatchBlock" if self.catch.is_none() && args.len() <= 1 => {
                    match argument_number(args, 0) {
                        Some(catch) => self.catch = Some(catch),
                        None => self.bad = true,
                    }
                    return;
                }
                _ => {
                    self.bad = true;
                    return;
                }
            }
        }
        if self.ctx.is_ctx(it) {
            self.bad = true;
            return;
        }
        walk_js::walk_expression(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let symbol = it
            .reference_id
            .get()
            .and_then(|reference| self.ctx.scoping.get_reference(reference).symbol_id());
        self.bad |= symbol == Some(self.ctx.symbol);
    }
}

fn controls(statement: &Statement<'_>, ctx: &Ctx<'_>) -> bool {
    let mut plain = Plain::default();
    plain.check(statement);
    plain.bad || mentions_statement(statement, ctx)
}

struct Builder<'c, 's, 'a, 'x> {
    ctx: &'c Ctx<'s>,
    allocator: &'a Allocator,
    cx: &'c Cx<'a, 'x>,
    spine: Spine<'a>,
}

impl<'a> Builder<'_, '_, 'a, '_> {
    fn leaf(&mut self, statement: Statement<'a>) -> LeafId {
        self.spine
            .thrown
            .push(matches!(statement, Statement::ThrowStatement(_)));
        self.spine.leaves.push(Some(statement));
        self.spine.leaves.len() - 1
    }

    fn expr(&mut self, expression: &Expression<'a>) -> ExprId {
        self.spine
            .exprs
            .push(Some(expression.clone_in_with_semantic_ids(self.allocator)));
        self.spine.exprs.len() - 1
    }

    fn negated_expr(&mut self, expression: &Expression<'a>) -> ExprId {
        let copy = expression.clone_in_with_semantic_ids(self.allocator);
        let negated =
            Expression::new_unary_expression(SPAN, UnaryOperator::LogicalNot, copy, self.cx);
        self.spine.exprs.push(Some(negated));
        self.spine.exprs.len() - 1
    }

    fn reads_only(&self, expression: &Expression<'_>) -> bool {
        let mut reads = Reads {
            ctx: self.ctx,
            catch: None,
            bad: false,
        };
        reads.visit_expression(expression);
        !reads.bad && reads.catch.is_none()
    }

    fn read_leaf(&mut self, statement: Statement<'a>) -> Option<Sp> {
        let mut reads = Reads {
            ctx: self.ctx,
            catch: None,
            bad: false,
        };
        reads.visit_statement(&statement);
        if reads.bad {
            return None;
        }
        let id = self.leaf(statement);
        Some(match reads.catch {
            Some(catch) => Sp::CatchLeaf(id, catch.unwrap_or(0)),
            None => Sp::Leaf(id),
        })
    }

    fn expression_leaf(&mut self, expression: &Expression<'a>) -> Option<Sp> {
        let copy = expression.clone_in_with_semantic_ids(self.allocator);
        let statement = Statement::new_expression_statement(SPAN, copy, self.cx);
        self.read_leaf(statement)
    }

    fn statements(&mut self, list: &[Statement<'a>]) -> Option<Vec<Sp>> {
        let mut out = Vec::new();
        for statement in list {
            out.extend(self.statement(statement)?);
        }
        Some(out)
    }

    fn arm(&mut self, statement: Option<&Statement<'a>>) -> Option<Vec<Sp>> {
        match statement {
            None => Some(Vec::new()),
            Some(Statement::BlockStatement(block)) if self.block_free(block) => {
                self.statements(&block.body)
            }
            Some(other) => self.statement(other),
        }
    }

    fn block_free(&self, block: &BlockStatement<'_>) -> bool {
        block
            .scope_id
            .get()
            .is_some_and(|scope| self.ctx.scoping.get_bindings(scope).is_empty())
    }

    fn statement(&mut self, statement: &Statement<'a>) -> Option<Vec<Sp>> {
        match statement {
            Statement::EmptyStatement(_) => Some(Vec::new()),
            Statement::ExpressionStatement(it) => self.expression_statement(&it.expression),
            Statement::ReturnStatement(it) => self.returned(it.argument.as_ref()?),
            Statement::BreakStatement(it) if it.label.is_none() => Some(vec![Sp::Break]),
            Statement::IfStatement(it) => self.if_statement(statement, it),
            Statement::SwitchStatement(it) if self.ctx.is_address_read(&it.discriminant) => {
                self.switch(it)
            }
            Statement::BlockStatement(block) if controls(statement, self.ctx) => {
                self.block_free(block).then_some(())?;
                self.statements(&block.body)
            }
            other if controls(other, self.ctx) => None,
            other => {
                let copy = other.clone_in_with_semantic_ids(self.allocator);
                Some(vec![Sp::Leaf(self.leaf(copy))])
            }
        }
    }

    fn if_statement(&mut self, statement: &Statement<'a>, it: &IfStatement<'a>) -> Option<Vec<Sp>> {
        if let Some(test) = self.ctx.address_test(&it.test) {
            let then = self.arm(Some(&it.consequent))?;
            let otherwise = self.arm(it.alternate.as_ref())?;
            return Some(vec![Sp::AddrIf {
                test,
                then,
                otherwise,
            }]);
        }
        if !self.reads_only(&it.test) {
            return None;
        }
        if !controls(statement, self.ctx) {
            let copy = statement.clone_in_with_semantic_ids(self.allocator);
            return Some(vec![Sp::Leaf(self.leaf(copy))]);
        }
        let test = self.expr(&it.test);
        let then = self.arm(Some(&it.consequent))?;
        let otherwise = self.arm(it.alternate.as_ref())?;
        Some(vec![Sp::If {
            test,
            then,
            otherwise,
        }])
    }

    fn switch(&mut self, it: &SwitchStatement<'a>) -> Option<Vec<Sp>> {
        let scope_free = it
            .scope_id
            .get()
            .is_some_and(|scope| self.ctx.scoping.get_bindings(scope).is_empty());
        scope_free.then_some(())?;
        let mut cases = Vec::with_capacity(it.cases.len());
        for case in &it.cases {
            let test = match &case.test {
                None => None,
                Some(test) => Some(number(test)?),
            };
            cases.push((test, self.statements(&case.consequent)?));
        }
        Some(vec![Sp::Switch(cases)])
    }

    fn branch(
        &mut self,
        test: &Expression<'a>,
        negate: bool,
        then: Vec<Sp>,
        otherwise: Vec<Sp>,
    ) -> Option<Vec<Sp>> {
        if let Some(address) = self.ctx.address_test(test) {
            let test = if negate { address.negated() } else { address };
            return Some(vec![Sp::AddrIf {
                test,
                then,
                otherwise,
            }]);
        }
        if !self.reads_only(test) {
            return None;
        }
        let test = if negate {
            self.negated_expr(test)
        } else {
            self.expr(test)
        };
        Some(vec![Sp::If {
            test,
            then,
            otherwise,
        }])
    }

    fn expression_statement(&mut self, expression: &Expression<'a>) -> Option<Vec<Sp>> {
        match expression.without_parentheses() {
            Expression::SequenceExpression(sequence) => {
                let mut out = Vec::new();
                for part in &sequence.expressions {
                    out.extend(self.expression_statement(part)?);
                }
                Some(out)
            }
            Expression::LogicalExpression(logical)
                if logical.operator != LogicalOperator::Coalesce
                    && (mentions(&logical.right, self.ctx)
                        || self.ctx.address_test(&logical.left).is_some()) =>
            {
                let then = self.expression_statement(&logical.right)?;
                let negate = logical.operator == LogicalOperator::Or;
                self.branch(&logical.left, negate, then, Vec::new())
            }
            Expression::ConditionalExpression(conditional)
                if mentions(&conditional.consequent, self.ctx)
                    || mentions(&conditional.alternate, self.ctx) =>
            {
                let then = self.expression_statement(&conditional.consequent)?;
                let otherwise = self.expression_statement(&conditional.alternate)?;
                self.branch(&conditional.test, false, then, otherwise)
            }
            other => match self.ctx.call(other) {
                Some((name, args)) => self.ctx_statement(other, name, args),
                None => Some(vec![self.expression_leaf(other)?]),
            },
        }
    }

    fn ctx_statement(
        &mut self,
        expression: &Expression<'a>,
        name: &str,
        args: &[Argument<'a>],
    ) -> Option<Vec<Sp>> {
        let arg = |index| argument_number(args, index);
        let sp = match name {
            "setCatchFinallyBlocks" if (1..=2).contains(&args.len()) => Sp::Op(Op::TryStart {
                catch: arg(0)??,
                finally: arg(1)?,
            }),
            "setFinallyBlock" if args.len() == 1 => Sp::Op(Op::FinallyOnly(arg(0)??)),
            "enterFinallyBlock" if args.len() <= 3 => Sp::Op(Op::EnterFinally {
                catch: arg(0)?.unwrap_or(0),
                finally: arg(1)?.unwrap_or(0),
                depth: arg(2)?.unwrap_or(0),
            }),
            "enterCatchBlock" => return Some(vec![self.expression_leaf(expression)?]),
            "jumpTo" if args.len() == 1 => Sp::Settle(Exit::Goto(arg(0)??)),
            "jumpToEnd" if args.is_empty() => Sp::Settle(Exit::Goto(0)),
            "jumpThroughFinallyBlocks" if args.len() == 1 => Sp::Settle(through(arg(0)??)),
            "leaveTryBlock" if (1..=2).contains(&args.len()) => Sp::Settle(Exit::LeaveTry {
                next: arg(0)??,
                catch: arg(1)?.unwrap_or(0),
            }),
            "leaveFinallyBlock" if (1..=2).contains(&args.len()) => {
                Sp::Settle(Exit::LeaveFinally(arg(0)??, arg(1)?.unwrap_or(0)))
            }
            _ => return None,
        };
        Some(vec![sp])
    }

    fn returned(&mut self, expression: &Expression<'a>) -> Option<Vec<Sp>> {
        match expression.without_parentheses() {
            Expression::SequenceExpression(sequence) => {
                let (last, rest) = sequence.expressions.split_last()?;
                let mut out = Vec::new();
                for part in rest {
                    out.extend(self.expression_statement(part)?);
                }
                out.extend(self.returned(last)?);
                Some(out)
            }
            Expression::ConditionalExpression(conditional) => {
                let then = self.returned(&conditional.consequent)?;
                let otherwise = self.returned(&conditional.alternate)?;
                self.branch(&conditional.test, false, then, otherwise)
            }
            other => {
                let (name, args) = self.ctx.call(other)?;
                Some(vec![Sp::Exit(self.exit(name, args)?)])
            }
        }
    }

    fn value(&mut self, args: &[Argument<'a>], index: usize) -> Option<ExprId> {
        let expression = args.get(index)?.as_expression()?;
        if !self.reads_only(expression) {
            return None;
        }
        Some(self.expr(expression))
    }

    fn exit(&mut self, name: &str, args: &[Argument<'a>]) -> Option<Exit> {
        let arg = |index| argument_number(args, index);
        Some(match name {
            "yield" | "yieldAll" if args.len() == 2 => Exit::Yield {
                value: self.value(args, 0)?,
                resume: arg(1)??,
                delegate: name == "yieldAll",
            },
            "jumpTo" if args.len() == 1 => Exit::Goto(arg(0)??),
            "jumpToEnd" if args.is_empty() => Exit::Goto(0),
            "jumpThroughFinallyBlocks" if args.len() == 1 => through(arg(0)??),
            "return" if args.is_empty() => Exit::Return(None),
            "return" if args.len() == 1 => Exit::Return(Some(self.value(args, 0)?)),
            "leaveTryBlock" if (1..=2).contains(&args.len()) => Exit::LeaveTry {
                next: arg(0)??,
                catch: arg(1)?.unwrap_or(0),
            },
            "leaveFinallyBlock" if (1..=2).contains(&args.len()) => {
                Exit::LeaveFinally(arg(0)??, arg(1)?.unwrap_or(0))
            }
            _ => return None,
        })
    }
}

struct Stray<'c, 's> {
    ctx: &'c Ctx<'s>,
    functions: u32,
    closures: u32,
    bad: bool,
}

impl<'a> VisitJs<'a> for Stray<'_, '_> {
    untwist_core::hooks!(
        visit_function,
        visit_arrow_function_expression,
        visit_this_expression,
        visit_identifier_reference
    );

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        self.functions += 1;
        self.closures += 1;
        walk_js::walk_function(self, it, flags);
        self.closures -= 1;
        self.functions -= 1;
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.closures += 1;
        walk_js::walk_arrow_function_expression(self, it);
        self.closures -= 1;
    }

    fn visit_this_expression(&mut self, _it: &ThisExpression) {
        self.bad |= self.functions == 0;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if self.functions == 0 && matches!(it.name.as_str(), "arguments" | "yield" | "await") {
            self.bad = true;
        }
        let symbol = it
            .reference_id
            .get()
            .and_then(|reference| self.ctx.scoping.get_reference(reference).symbol_id());
        self.bad |= self.closures > 0 && symbol == Some(self.ctx.symbol);
    }
}

pub fn stray(body: &[Statement<'_>], ctx: &Ctx<'_>) -> bool {
    let mut stray = Stray {
        ctx,
        functions: 0,
        closures: 0,
        bad: false,
    };
    for statement in body {
        stray.visit_statement(statement);
    }
    stray.bad
}

pub fn build<'a>(body: &[Statement<'a>], ctx: &Ctx<'_>, cx: &Cx<'a, '_>) -> Option<Spine<'a>> {
    let allocator = oxc_allocator::GetAllocator::allocator(cx);
    if stray(body, ctx) {
        return None;
    }
    let mut builder = Builder {
        ctx,
        allocator,
        cx,
        spine: Spine {
            body: Vec::new(),
            leaves: Vec::new(),
            thrown: Vec::new(),
            exprs: Vec::new(),
        },
    };
    builder.spine.body = builder.statements(body)?;
    Some(builder.spine)
}
