use oxc_allocator::{GetAllocator, Vec as AVec};
use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::SPAN;
use oxc_str::Ident;
use oxc_syntax::number::NumberBase;
use oxc_syntax::scope::ScopeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use untwist_core::visit_js::{walk_js, VisitJs};

use untwist_core::pass::Cx;

use super::super::machine::{Loc, Part as SlotPart, Slot, Target, Term, TryRegion};
use super::super::machine_check::Reads;
use super::super::machine_read::{Machinery, Parsed, Read};
use super::gen_graph::{Edge, Graph, Ix, Lead, Tail};
use super::gen_layout::{jump, Layout, Spot};
use super::gen_spine::{number, Exit, Op, Spine};

const CTX: &str = "$jscomp$ctx";

fn is_synthetic(expression: &Expression<'_>) -> bool {
    matches!(expression.without_parentheses(), Expression::Identifier(id)
        if id.name.as_str() == CTX && id.reference_id.get().is_none())
}

fn synthetic_call<'k, 'a>(expression: &'k Expression<'a>) -> Option<(&'k str, &'k [Argument<'a>])> {
    let Expression::CallExpression(call) = expression.without_parentheses() else {
        return None;
    };
    let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
        return None;
    };
    is_synthetic(&member.object).then(|| (member.property.name.as_str(), call.arguments.as_slice()))
}

pub struct CtxReads<'s> {
    pub symbol: SymbolId,
    pub scoping: &'s Scoping,
}

impl Reads for CtxReads<'_> {
    fn is_read(&self, expression: &Expression<'_>) -> bool {
        let Expression::CallExpression(call) = expression else {
            return false;
        };
        let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
            return false;
        };
        let own =
            super::super::identify::resolved(&member.object, self.scoping) == Some(self.symbol);
        let name = member.property.name.as_str();
        own && !call.optional
            && ((name == "getYieldResultJsc" && call.arguments.is_empty())
                || (name == "enterCatchBlock" && call.arguments.len() <= 1))
    }
}

pub struct OwnedReads {
    references: Vec<oxc_syntax::reference::ReferenceId>,
}

impl OwnedReads {
    pub fn of(symbol: SymbolId, scoping: &Scoping) -> Self {
        Self {
            references: scoping.get_resolved_reference_ids(symbol).to_vec(),
        }
    }
}

impl Reads for OwnedReads {
    fn is_read(&self, expression: &Expression<'_>) -> bool {
        let Expression::CallExpression(call) = expression else {
            return false;
        };
        let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
            return false;
        };
        let Expression::Identifier(object) = member.object.without_parentheses() else {
            return false;
        };
        let own = object
            .reference_id
            .get()
            .is_some_and(|reference| self.references.contains(&reference));
        let name = member.property.name.as_str();
        own && !call.optional
            && ((name == "getYieldResultJsc" && call.arguments.is_empty())
                || (name == "enterCatchBlock" && call.arguments.len() <= 1))
    }
}

pub struct Closure<'s> {
    pub reads: CtxReads<'s>,
    pub home: Option<ScopeId>,
}

fn label_of(args: &[Argument<'_>], index: usize) -> Option<u32> {
    number(args.get(index)?.as_expression()?)
}

fn optional_label(args: &[Argument<'_>], index: usize) -> Option<Option<u32>> {
    let label = label_of(args, index)?;
    Some((label != 0).then_some(label))
}

fn term(name: &str, args: &[Argument<'_>], loc: Loc) -> Option<Term> {
    let value = Slot {
        at: loc,
        part: SlotPart::ReturnedArgument(0),
    };
    Some(match (name, args.len()) {
        ("yield" | "yieldAll", 2) => Term::Yield {
            value: Some(value),
            delegate: name == "yieldAll",
            resume: label_of(args, 1)?,
        },
        ("jumpTo", 1) => Term::Goto(Target::Label(label_of(args, 0)?)),
        ("return", 1) => Term::Return(Some(value)),
        ("return", 0) => Term::Return(None),
        ("leaveFinallyBlock", 0) => Term::EndFinally,
        _ => return None,
    })
}

impl<'a> Machinery<'a> for Closure<'_> {
    fn reads(&self) -> &dyn Reads {
        &self.reads
    }

    fn scoping(&self) -> &Scoping {
        self.reads.scoping
    }

    fn home(&self) -> Option<ScopeId> {
        self.home
    }

    fn falls_through(&self) -> bool {
        false
    }

    fn needs_received(&self) -> bool {
        false
    }

    fn statement<'k>(
        &self,
        statement: &'k Statement<'a>,
        _next: Option<&'k Statement<'a>>,
        loc: Loc,
        _next_loc: Option<Loc>,
        _label: u32,
    ) -> Option<Parsed> {
        let parsed = |read| Parsed {
            read,
            consumed: 1,
            uses: 0,
        };
        match statement {
            Statement::ReturnStatement(it) => {
                if let Some((name, args)) = it.argument.as_ref().and_then(synthetic_call) {
                    return Some(parsed(Read::Term(term(name, args, loc)?)));
                }
            }
            Statement::ExpressionStatement(it) => match synthetic_call(&it.expression) {
                Some(("trys", args)) if args.len() == 4 => {
                    let region = TryRegion {
                        start: label_of(args, 0)?,
                        catch: optional_label(args, 1)?,
                        finally: optional_label(args, 2)?,
                        end: label_of(args, 3)?,
                    };
                    return Some(parsed(Read::Try(region)));
                }
                Some(("enterFinallyBlock", [])) => return Some(parsed(Read::Skip)),
                Some(_) => return None,
                None => {}
            },
            _ => {}
        }
        Some(parsed(Read::Other))
    }
}

struct Builder<'b, 'a, 'c> {
    graph: &'b Graph,
    layout: &'b Layout,
    labels: FxHashMap<Spot, u32>,
    spine: &'b mut Spine<'a>,
    cx: &'b Cx<'a, 'c>,
}

impl<'a> Builder<'_, 'a, '_> {
    fn number(&self, value: u32) -> Argument<'a> {
        Argument::from(Expression::new_numeric_literal(
            SPAN,
            f64::from(value),
            None,
            NumberBase::Decimal,
            self.cx,
        ))
    }

    fn call(&self, name: &str, args: Vec<Argument<'a>>) -> Expression<'a> {
        let object = Expression::new_identifier(SPAN, Ident::from(CTX), self.cx);
        let text: &'a str = GetAllocator::allocator(self.cx).alloc_str(name);
        let property = IdentifierName::new(SPAN, text, self.cx);
        let callee = Expression::StaticMemberExpression(StaticMemberExpression::boxed(
            SPAN, object, property, false, self.cx,
        ));
        let arguments = AVec::from_iter_in(args, self.cx);
        Expression::new_call_expression(SPAN, callee, None, arguments, false, self.cx)
    }

    fn returned(&self, name: &str, args: Vec<Argument<'a>>) -> Statement<'a> {
        Statement::new_return_statement(SPAN, Some(self.call(name, args)), self.cx)
    }

    fn label(&self, ix: Ix) -> Option<u32> {
        self.labels.get(&Spot::Node(ix)).copied()
    }

    fn end_label(&self, index: usize) -> Option<u32> {
        match self.labels.get(&Spot::Landing(index)) {
            Some(label) => Some(*label),
            None => self.label(self.layout.regions.get(index)?.end),
        }
    }

    fn arrival(&self, from: Ix, edge: Edge) -> Option<u32> {
        let target = jump(self.layout, from, edge)?;
        match self.layout.completes(from, edge) {
            Some(index) => self.end_label(index),
            None => self.label(target),
        }
    }

    fn goto(&self, from: Ix, edge: Edge) -> Option<Statement<'a>> {
        let label = self.arrival(from, edge)?;
        Some(self.returned("jumpTo", vec![self.number(label)]))
    }

    fn landing(&self, index: usize) -> Option<AVec<'a, Statement<'a>>> {
        let end = self.label(self.layout.regions.get(index)?.end)?;
        let jump = self.returned("jumpTo", vec![self.number(end)]);
        Some(AVec::from_iter_in([jump], self.cx))
    }

    fn leaf(&mut self, id: usize) -> Option<Statement<'a>> {
        self.spine.leaves.get_mut(id)?.take()
    }

    fn expr(&mut self, id: usize) -> Option<Expression<'a>> {
        self.spine.exprs.get_mut(id)?.take()
    }

    fn lead(&mut self, ix: Ix, lead: Lead, out: &mut AVec<'a, Statement<'a>>) -> Option<()> {
        match lead {
            Lead::Plain => {}
            Lead::Op(Op::EnterFinally { .. }) => {
                out.push(Statement::new_expression_statement(
                    SPAN,
                    self.call("enterFinallyBlock", Vec::new()),
                    self.cx,
                ));
            }
            Lead::Op(_) => {
                let index = self.layout.region_started_by(ix)?;
                let region = self.layout.regions.get(index)?;
                let part = |found: Option<(Ix, u32)>| match found {
                    Some((node, _)) => self.label(node),
                    None => Some(0),
                };
                let args = vec![
                    self.number(self.label(region.start)?),
                    self.number(part(region.catch)?),
                    self.number(part(region.finally)?),
                    self.number(self.end_label(index)?),
                ];
                let marker = self.call("trys", args);
                out.push(Statement::new_expression_statement(SPAN, marker, self.cx));
            }
            Lead::Catch(leaf, _) => out.push(self.leaf(leaf)?),
        }
        Some(())
    }

    fn exit(&mut self, ix: Ix, exit: Exit) -> Option<Statement<'a>> {
        Some(match exit {
            Exit::Yield {
                value,
                resume,
                delegate,
            } => {
                let resume = self.arrival(ix, Edge::Plain(self.graph.node_of(resume)?))?;
                let value = Argument::from(self.expr(value)?);
                let name = if delegate { "yieldAll" } else { "yield" };
                self.returned(name, vec![value, self.number(resume)])
            }
            Exit::Goto(next) => self.goto(ix, Edge::Plain(self.graph.node_of(next)?))?,
            Exit::LeaveTry { next, catch } => {
                self.goto(ix, Edge::LeaveTry(self.graph.node_of(next)?, catch))?
            }
            Exit::LeaveFinally(next, _) => {
                jump(
                    self.layout,
                    ix,
                    Edge::LeaveFinally(self.graph.node_of(next)?),
                )?;
                self.returned("leaveFinallyBlock", Vec::new())
            }
            Exit::Through(next) => self.goto(ix, Edge::Through(self.graph.node_of(next)?, next))?,
            Exit::Return(None) => self.returned("return", Vec::new()),
            Exit::Return(Some(value)) => {
                let value = Argument::from(self.expr(value)?);
                self.returned("return", vec![value])
            }
        })
    }

    fn tail(&mut self, ix: Ix, tail: Tail, out: &mut AVec<'a, Statement<'a>>) -> Option<()> {
        match tail {
            Tail::Goto(target) => out.push(self.goto(ix, Edge::Plain(target))?),
            Tail::Branch(test, then, otherwise) => {
                let test = self.expr(test)?;
                let then = self.goto(ix, Edge::Plain(then))?;
                let otherwise = self.goto(ix, Edge::Plain(otherwise))?;
                out.push(Statement::new_if_statement(
                    SPAN,
                    test,
                    then,
                    Some(otherwise),
                    self.cx,
                ));
            }
            Tail::Exit(exit) => out.push(self.exit(ix, exit)?),
            Tail::Stop => {}
            Tail::Finish => out.push(self.returned("return", Vec::new())),
        }
        Some(())
    }

    fn case(&mut self, ix: Ix) -> Option<AVec<'a, Statement<'a>>> {
        let mut out = AVec::new_in(self.cx);
        if ix == self.graph.end {
            out.push(self.returned("return", Vec::new()));
            return Some(out);
        }
        let node = self.graph.nodes.get(ix)?;
        let (lead, tail, leaves) = (node.lead, node.tail, node.leaves.clone());
        self.lead(ix, lead, &mut out)?;
        for leaf in leaves {
            out.push(self.leaf(leaf)?);
        }
        self.tail(ix, tail, &mut out)?;
        Some(out)
    }
}

fn labels(spots: &[Spot]) -> FxHashMap<Spot, u32> {
    spots.iter().copied().zip(0..).collect()
}

pub fn cases<'a>(
    graph: &Graph,
    layout: &Layout,
    spine: &mut Spine<'a>,
    cx: &Cx<'a, '_>,
) -> Option<Vec<AVec<'a, Statement<'a>>>> {
    let spots = layout.spots()?;
    let mut builder = Builder {
        graph,
        layout,
        labels: labels(&spots),
        spine,
        cx,
    };
    spots
        .iter()
        .map(|spot| match spot {
            Spot::Node(ix) => builder.case(*ix),
            Spot::Landing(index) => builder.landing(*index),
        })
        .collect()
}

struct Leftover<'s> {
    symbol: SymbolId,
    scoping: &'s Scoping,
    found: bool,
}

impl<'a> VisitJs<'a> for Leftover<'_> {
    untwist_core::hooks!(visit_identifier_reference, visit_expression);

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        let own = it
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            == Some(self.symbol);
        self.found |= own || (it.name.as_str() == CTX && it.reference_id.get().is_none());
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        if !self.found {
            walk_js::walk_expression(self, it);
        }
    }
}

pub fn leftover(statements: &[Statement<'_>], symbol: SymbolId, scoping: &Scoping) -> bool {
    let mut leftover = Leftover {
        symbol,
        scoping,
        found: false,
    };
    for statement in statements {
        leftover.visit_statement(statement);
    }
    leftover.found
}
