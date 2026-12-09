use oxc_ast::ast::*;
use oxc_syntax::operator::{AssignmentOperator, LogicalOperator};
use oxc_syntax::symbol::SymbolId;
use untwist_eval::fold::Const;

use super::{Canon, Id, Mask, Piece};
use crate::js_confuser::tokens::Token;

fn address(expr: &Expression<'_>) -> usize {
    std::ptr::from_ref(expr.without_parentheses()) as usize
}

fn lexical(list: &[Statement<'_>]) -> bool {
    list.iter().any(|statement| match statement {
        Statement::VariableDeclaration(d) => d.kind != VariableDeclarationKind::Var,
        Statement::FunctionDeclaration(_) | Statement::ClassDeclaration(_) => true,
        _ => false,
    })
}

struct Masked {
    symbol: SymbolId,
    params: u32,
    first: usize,
}

impl Canon<'_> {
    fn noop_call(&self, call: &CallExpression<'_>) -> bool {
        !call.optional
            && call.arguments.iter().all(|a| !a.is_spread())
            && self
                .symbol_of(&call.callee)
                .is_some_and(|s| self.lens.noops.contains(&s))
    }

    pub(super) fn effect(&mut self, expr: &Expression<'_>) {
        self.effect_at(expr, false);
    }

    fn push_params(&mut self, params: &FormalParameters<'_>) -> std::ops::Range<usize> {
        let start = self.params.len();
        let patterns = params
            .items
            .iter()
            .map(|item| &item.pattern)
            .chain(params.rest.as_ref().map(|rest| &rest.rest.argument));
        for pattern in patterns {
            match pattern {
                BindingPattern::BindingIdentifier(id) => self.params.extend(id.symbol_id.get()),
                other => self.params.extend(
                    other
                        .get_binding_identifiers()
                        .into_iter()
                        .filter_map(|id| id.symbol_id.get()),
                ),
            }
        }
        start..self.params.len()
    }

    fn local_var(&self, symbol: SymbolId) -> bool {
        let Some(frame) = self.frames.last() else {
            return false;
        };
        let scoping = self.lens.scoping;
        !frame.hoists
            && frame.scope == Some(scoping.symbol_scope_id(symbol))
            && scoping
                .symbol_flags(symbol)
                .contains(oxc_syntax::symbol::SymbolFlags::FunctionScopedVariable)
            && !self.params[frame.params.clone()].contains(&symbol)
    }

    fn leading_let(&self, kind: VariableDeclarationKind, id: Id) -> bool {
        let Id::Symbol(symbol) = id else {
            return false;
        };
        kind == VariableDeclarationKind::Let
            && self.frames.last().is_some_and(|f| f.lets.contains(&symbol))
    }

    fn unseen(&self, id: Id) -> bool {
        let start = self.frames.last().map_or(0, |f| f.start);
        !self.out[start..]
            .iter()
            .any(|piece| matches!(piece, Piece::Id(seen) if *seen == id))
    }

    fn local_slot(&mut self, object: &Expression<'_>, key: Option<Const>) -> Option<Id> {
        let symbol = self.symbol_of(object)?;
        let params = self.masks.get(&symbol)?.params;
        let key = self.slot_keys.key(&key?)?;
        (key >= params && !self.frames.last().is_some_and(|f| f.hoists))
            .then_some(Id::Slot(symbol, key))
    }

    fn undefined_local(&mut self, target: &AssignmentTarget<'_>) -> Option<Id> {
        match target {
            AssignmentTarget::AssignmentTargetIdentifier(id) => {
                let symbol = self
                    .lens
                    .scoping
                    .get_reference(id.reference_id.get()?)
                    .symbol_id()?;
                self.local_var(symbol).then_some(Id::Symbol(symbol))
            }
            AssignmentTarget::ComputedMemberExpression(m) if !m.optional => {
                let key = self.value_of(&m.expression);
                self.local_slot(&m.object, key)
            }
            AssignmentTarget::StaticMemberExpression(m) if !m.optional => {
                self.local_slot(&m.object, Some(Const::Str(m.property.name.to_string())))
            }
            _ => None,
        }
    }

    fn redundant(&mut self, expr: &Expression<'_>) -> bool {
        let Expression::AssignmentExpression(assign) = expr.without_parentheses() else {
            return false;
        };
        if assign.operator != AssignmentOperator::Assign
            || !matches!(self.value_of(&assign.right), Some(Const::Undefined))
        {
            return false;
        }
        self.undefined_local(&assign.left)
            .is_some_and(|id| self.unseen(id))
    }

    fn effect_at(&mut self, expr: &Expression<'_>, top: bool) {
        if self.skip.contains(&address(expr)) {
            return;
        }
        match expr.without_parentheses() {
            Expression::SequenceExpression(seq) => {
                for item in &seq.expressions {
                    self.effect_at(item, top);
                }
            }
            Expression::CallExpression(call) if self.noop_call(call) => {
                for argument in &call.arguments {
                    if let Some(argument) = argument.as_expression() {
                        self.effect_at(argument, top);
                    }
                }
            }
            _ if top && self.redundant(expr) => {}
            Expression::ConditionalExpression(choice) => {
                self.branch(&choice.test, false);
                self.braced(|c| c.effect(&choice.consequent));
                self.word("else");
                self.braced(|c| c.effect(&choice.alternate));
            }
            Expression::LogicalExpression(logical)
                if logical.operator != LogicalOperator::Coalesce =>
            {
                self.branch(&logical.left, logical.operator == LogicalOperator::Or);
                self.braced(|c| c.effect(&logical.right));
            }
            _ => {
                self.expr(expr);
                self.punct(";");
            }
        }
    }

    fn branch(&mut self, test: &Expression<'_>, negated: bool) {
        self.word("if");
        self.punct("(");
        if negated {
            self.punct("(");
            self.punct("!");
            self.expr(test);
            self.punct(")");
        } else {
            self.expr(test);
        }
        self.punct(")");
    }

    fn braced(&mut self, inner: impl FnOnce(&mut Self)) {
        self.punct("{");
        inner(self);
        self.punct("}");
    }

    fn returned(&mut self, expr: &Expression<'_>) {
        match expr.without_parentheses() {
            Expression::ConditionalExpression(choice) => {
                self.branch(&choice.test, false);
                self.braced(|c| c.returned(&choice.consequent));
                self.word("else");
                self.braced(|c| c.returned(&choice.alternate));
            }
            _ => {
                self.word("return");
                self.expr(expr);
                self.punct(";");
            }
        }
    }

    fn first_effect<'k, 'a>(&self, expr: &'k Expression<'a>) -> &'k Expression<'a> {
        match expr.without_parentheses() {
            Expression::SequenceExpression(seq) => match seq.expressions.first() {
                Some(first) => self.first_effect(first),
                None => expr,
            },
            Expression::CallExpression(call) if self.noop_call(call) => {
                match call.arguments.first().and_then(Argument::as_expression) {
                    Some(first) => self.first_effect(first),
                    None => expr,
                }
            }
            _ => expr,
        }
    }

    fn masked(&self, params: &FormalParameters<'_>, body: &[Statement<'_>]) -> Option<Masked> {
        let rest = params.rest.as_ref().filter(|_| params.items.is_empty())?;
        let BindingPattern::BindingIdentifier(id) = &rest.rest.argument else {
            return None;
        };
        let symbol = id.symbol_id.get()?;
        let Some(Statement::ExpressionStatement(first)) = body.first() else {
            return None;
        };
        let leaf = self.first_effect(&first.expression);
        let Expression::AssignmentExpression(assign) = leaf.without_parentheses() else {
            return None;
        };
        let length = match &assign.left {
            AssignmentTarget::StaticMemberExpression(m) => {
                m.property.name == "length" && self.symbol_of(&m.object) == Some(symbol)
            }
            AssignmentTarget::ComputedMemberExpression(m) => {
                matches!(self.value_of(&m.expression), Some(Const::Str(k)) if k == "length")
                    && self.symbol_of(&m.object) == Some(symbol)
            }
            _ => false,
        };
        let params = match self.value_of(&assign.right) {
            Some(Const::Num(n)) if n.fract() == 0.0 && (0.0..256.0).contains(&n) => n as u32,
            _ => return None,
        };
        (length && assign.operator == AssignmentOperator::Assign).then_some(Masked {
            symbol,
            params,
            first: address(leaf),
        })
    }

    fn params(&mut self, params: &FormalParameters<'_>) {
        for (index, param) in params.items.iter().enumerate() {
            if index > 0 {
                self.punct(",");
            }
            match &param.pattern {
                BindingPattern::BindingIdentifier(id) => self.binding(id),
                _ => self.fail(),
            }
            if let Some(init) = &param.initializer {
                self.punct("=");
                self.expr(init);
            }
        }
        if let Some(rest) = &params.rest {
            if !params.items.is_empty() {
                self.punct(",");
            }
            self.punct("...");
            match &rest.rest.argument {
                BindingPattern::BindingIdentifier(id) => self.binding(id),
                _ => self.fail(),
            }
        }
    }

    fn callable(
        &mut self,
        params: &FormalParameters<'_>,
        body: &FunctionBody<'_>,
        (arrow, scope): (bool, Option<oxc_syntax::scope::ScopeId>),
    ) {
        let masked = self.masked(params, &body.statements);
        self.vars.push(Vec::new());
        self.punct("(");
        match &masked {
            Some(m) => {
                self.masks.insert(
                    m.symbol,
                    Mask {
                        params: m.params,
                        locals: Vec::new(),
                    },
                );
                self.skip.push(m.first);
                for index in 0..m.params {
                    if index > 0 {
                        self.punct(",");
                    }
                    self.id(Id::Slot(m.symbol, index));
                }
            }
            None => self.params(params),
        }
        self.punct(")");
        if arrow {
            self.word("=>");
        }
        self.punct("{");
        for directive in &body.directives {
            self.out.push(Piece::Tok(Token::Str(
                directive.directive.encode_utf16().collect(),
            )));
            self.punct(";");
        }
        let hoists = body
            .statements
            .iter()
            .any(|s| matches!(s, Statement::FunctionDeclaration(_)));
        let lets = match hoists {
            true => Default::default(),
            false => super::lets::leading_lets(&body.statements, self.lens.scoping),
        };
        let own = self.push_params(params);
        self.frames.push(super::Frame {
            start: self.out.len(),
            scope,
            params: own,
            hoists,
            lets,
        });
        for statement in &body.statements {
            self.top = true;
            self.statement(statement);
        }
        self.top = false;
        if let Some(frame) = self.frames.pop() {
            self.params.truncate(frame.params.start);
        }
        if let Some(m) = masked {
            self.skip.pop();
            if let Some(mask) = self.masks.remove(&m.symbol) {
                for local in mask.locals {
                    self.declare_var(Id::Slot(m.symbol, local));
                }
            }
        }
        let vars = self.vars.pop().unwrap_or_default();
        self.out.push(Piece::Vars(vars));
        self.punct("}");
    }

    pub(super) fn function(&mut self, function: &Function<'_>) {
        if function.r#async || function.generator {
            self.fail();
            return;
        }
        self.word("function");
        if let Some(id) = &function.id {
            self.binding(id);
        }
        self.function_rest(function);
    }

    pub(super) fn function_rest(&mut self, function: &Function<'_>) {
        match &function.body {
            Some(body) => self.callable(&function.params, body, (false, function.scope_id.get())),
            None => self.fail(),
        }
    }

    pub(super) fn arrow(&mut self, arrow: &ArrowFunctionExpression<'_>) {
        if arrow.r#async {
            self.fail();
            return;
        }
        match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => {
                self.callable(&arrow.params, body, (true, arrow.scope_id.get()))
            }
            other => match other.as_expression() {
                Some(expr) => self.expression_arrow(&arrow.params, expr),
                None => self.fail(),
            },
        }
    }

    fn expression_arrow(&mut self, params: &FormalParameters<'_>, expr: &Expression<'_>) {
        self.vars.push(Vec::new());
        self.punct("(");
        self.params(params);
        self.punct(")");
        self.word("=>");
        self.punct("{");
        self.word("return");
        self.expr(expr);
        self.punct(";");
        let vars = self.vars.pop().unwrap_or_default();
        self.out.push(Piece::Vars(vars));
        self.punct("}");
    }

    fn body(&mut self, statement: &Statement<'_>) {
        self.punct("{");
        match statement {
            Statement::BlockStatement(block) if !lexical(&block.body) => {
                for inner in &block.body {
                    self.statement(inner);
                }
            }
            other => self.statement(other),
        }
        self.punct("}");
    }

    fn block(&mut self, list: &[Statement<'_>]) {
        self.punct("{");
        for statement in list {
            self.statement(statement);
        }
        self.punct("}");
    }

    fn declaration(&mut self, declaration: &VariableDeclaration<'_>, top: bool) {
        for declarator in &declaration.declarations {
            let Some(id) = self.binding_id(&declarator.id) else {
                self.fail();
                return;
            };
            let leading_let = top && self.leading_let(declaration.kind, id);
            if declaration.kind == VariableDeclarationKind::Var || leading_let {
                self.declare_var(id);
                let undefined = declarator.init.as_ref().map_or(leading_let, |init| {
                    matches!(self.value_of(init), Some(Const::Undefined))
                });
                let local = match id {
                    Id::Symbol(symbol) => leading_let || self.local_var(symbol),
                    _ => false,
                };
                if top && undefined && local && self.unseen(id) {
                    continue;
                }
                if let Some(init) = &declarator.init {
                    self.punct("(");
                    self.id(id);
                    self.punct("=");
                    self.expr(init);
                    self.punct(")");
                    self.punct(";");
                }
                continue;
            }
            self.lexical_head(declaration.kind, declarator);
            self.punct(";");
        }
    }

    fn lexical_head(&mut self, kind: VariableDeclarationKind, declarator: &VariableDeclarator<'_>) {
        self.word(match kind {
            VariableDeclarationKind::Const => "const",
            _ => "let",
        });
        match &declarator.id {
            BindingPattern::BindingIdentifier(id) => self.binding(id),
            _ => self.fail(),
        }
        if let Some(init) = &declarator.init {
            self.punct("=");
            self.expr(init);
        }
    }

    fn for_statement(&mut self, statement: &ForStatement<'_>, label: Option<&LabelIdentifier<'_>>) {
        let mut head: Option<&VariableDeclaration<'_>> = None;
        match &statement.init {
            None => {}
            Some(ForStatementInit::VariableDeclaration(d))
                if d.kind == VariableDeclarationKind::Var =>
            {
                self.declaration(d, false);
            }
            Some(ForStatementInit::VariableDeclaration(d)) => head = Some(d),
            Some(other) => match other.as_expression() {
                Some(expr) => self.effect(expr),
                None => self.fail(),
            },
        }
        if let Some(label) = label {
            self.label(&label.name);
            self.punct(":");
        }
        self.word("for");
        self.punct("(");
        if let Some(d) = head {
            for (index, declarator) in d.declarations.iter().enumerate() {
                if index > 0 {
                    self.punct(",");
                }
                self.lexical_head(d.kind, declarator);
            }
        }
        self.punct(";");
        if let Some(test) = &statement.test {
            self.expr(test);
        }
        self.punct(";");
        if let Some(update) = &statement.update {
            self.expr(update);
        }
        self.punct(")");
        self.body(&statement.body);
    }

    fn for_left(&mut self, left: &ForStatementLeft<'_>) {
        match left {
            ForStatementLeft::VariableDeclaration(d) => match d.declarations.as_slice() {
                [only] if only.init.is_none() => match self.binding_id(&only.id) {
                    Some(id) if d.kind == VariableDeclarationKind::Var => {
                        self.declare_var(id);
                        self.id(id);
                    }
                    Some(_) => self.lexical_head(d.kind, only),
                    None => self.fail(),
                },
                _ => self.fail(),
            },
            other => match other.as_assignment_target() {
                Some(target) => self.target(target),
                None => self.fail(),
            },
        }
    }

    fn jump(&mut self, word: &'static str, label: Option<&LabelIdentifier<'_>>) {
        self.word(word);
        if let Some(label) = label {
            self.label(&label.name);
        }
        self.punct(";");
    }

    pub(super) fn statement(&mut self, statement: &Statement<'_>) {
        if self.failed {
            return;
        }
        let top = std::mem::take(&mut self.top);
        match statement {
            Statement::BlockStatement(block) if lexical(&block.body) => self.block(&block.body),
            Statement::BlockStatement(block) => {
                for inner in &block.body {
                    self.statement(inner);
                }
            }
            Statement::EmptyStatement(_) => {}
            Statement::ExpressionStatement(e) => self.effect_at(&e.expression, top),
            Statement::VariableDeclaration(d) => self.declaration(d, top),
            Statement::FunctionDeclaration(f) => self.function(f),
            Statement::ReturnStatement(r) => match &r.argument {
                Some(argument) => self.returned(argument),
                None => {
                    self.word("return");
                    self.punct(";");
                }
            },
            Statement::ThrowStatement(t) => {
                self.word("throw");
                self.expr(&t.argument);
                self.punct(";");
            }
            Statement::IfStatement(i) => {
                self.word("if");
                self.punct("(");
                self.expr(&i.test);
                self.punct(")");
                self.body(&i.consequent);
                if let Some(alternate) = &i.alternate {
                    self.word("else");
                    self.body(alternate);
                }
            }
            Statement::ForStatement(f) => self.for_statement(f, None),
            Statement::ForInStatement(f) => self.for_each(&f.left, "in", &f.right, &f.body),
            Statement::ForOfStatement(f) if !f.r#await => {
                self.for_each(&f.left, "of", &f.right, &f.body);
            }
            Statement::WhileStatement(w) => {
                self.word("while");
                self.punct("(");
                self.expr(&w.test);
                self.punct(")");
                self.body(&w.body);
            }
            Statement::DoWhileStatement(d) => {
                self.word("do");
                self.body(&d.body);
                self.word("while");
                self.punct("(");
                self.expr(&d.test);
                self.punct(")");
                self.punct(";");
            }
            Statement::BreakStatement(b) => self.jump("break", b.label.as_ref()),
            Statement::ContinueStatement(c) => self.jump("continue", c.label.as_ref()),
            Statement::LabeledStatement(l) => match &l.body {
                Statement::ForStatement(f) => self.for_statement(f, Some(&l.label)),
                body => {
                    self.label(&l.label.name);
                    self.punct(":");
                    self.body(body);
                }
            },
            Statement::TryStatement(t) => self.try_statement(t),
            Statement::SwitchStatement(s) => self.switch(s),
            Statement::DebuggerStatement(_) => {
                self.word("debugger");
                self.punct(";");
            }
            _ => self.fail(),
        }
    }

    fn for_each(
        &mut self,
        left: &ForStatementLeft<'_>,
        word: &'static str,
        right: &Expression<'_>,
        body: &Statement<'_>,
    ) {
        self.word("for");
        self.punct("(");
        self.for_left(left);
        self.word(word);
        self.expr(right);
        self.punct(")");
        self.body(body);
    }

    fn try_statement(&mut self, statement: &TryStatement<'_>) {
        self.word("try");
        self.block(&statement.block.body);
        if let Some(handler) = &statement.handler {
            self.word("catch");
            if let Some(param) = &handler.param {
                self.punct("(");
                match &param.pattern {
                    BindingPattern::BindingIdentifier(id) => self.binding(id),
                    _ => self.fail(),
                }
                self.punct(")");
            }
            self.block(&handler.body.body);
        }
        if let Some(finalizer) = &statement.finalizer {
            self.word("finally");
            self.block(&finalizer.body);
        }
    }

    fn switch(&mut self, statement: &SwitchStatement<'_>) {
        self.word("switch");
        self.punct("(");
        self.expr(&statement.discriminant);
        self.punct(")");
        self.punct("{");
        for case in &statement.cases {
            match &case.test {
                Some(test) => {
                    self.word("case");
                    self.expr(test);
                }
                None => self.word("default"),
            }
            self.punct(":");
            for inner in &case.consequent {
                self.statement(inner);
            }
        }
        self.punct("}");
    }
}
