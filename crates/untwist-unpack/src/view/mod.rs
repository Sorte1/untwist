mod banner;
mod hoisted;
mod merge;
mod table;

use oxc_ast::ast::{Program, Statement};
use oxc_ast::CommentKind;
use rustc_hash::FxHashMap;

pub use banner::Library;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    ModuleTable,
    Statements,
}

impl Shape {
    pub fn as_str(self) -> &'static str {
        match self {
            Shape::ModuleTable => "module-table",
            Shape::Statements => "statements",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub start: u32,
    pub end: u32,
    pub id: Option<String>,
    pub name: Option<String>,
    pub group: Option<String>,
    pub library: Option<Library>,
    pub matched: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub shape: Shape,
    pub parts: Vec<Part>,
}

struct Leading {
    starts: FxHashMap<u32, u32>,
}

impl Leading {
    fn of(program: &Program<'_>) -> Self {
        let mut starts: FxHashMap<u32, u32> = FxHashMap::default();
        for comment in &program.comments {
            if !comment.is_leading() {
                continue;
            }
            let start = starts
                .entry(comment.attached_to)
                .or_insert(comment.span.start);
            *start = (*start).min(comment.span.start);
        }
        Self { starts }
    }

    fn start(&self, at: u32) -> u32 {
        self.starts.get(&at).copied().unwrap_or(at).min(at)
    }
}

fn statement_name(statement: &Statement<'_>) -> Option<String> {
    match statement {
        Statement::FunctionDeclaration(function) => {
            function.id.as_ref().map(|id| id.name.to_string())
        }
        Statement::ClassDeclaration(class) => class.id.as_ref().map(|id| id.name.to_string()),
        Statement::VariableDeclaration(declaration) => declaration
            .declarations
            .first()
            .and_then(|declarator| declarator.id.get_binding_identifier())
            .map(|id| id.name.to_string()),
        _ => None,
    }
}

fn line_banners(program: &Program<'_>) -> bool {
    program
        .comments
        .iter()
        .any(|comment| comment.kind == CommentKind::Line)
}

pub fn is_banner(comment: &str) -> bool {
    banner::is_banner(comment)
}

pub fn plan(program: &Program<'_>) -> Option<Plan> {
    plan_labelled(program, true)
}

pub fn plan_labelled(program: &Program<'_>, banners: bool) -> Option<Plan> {
    let leading = Leading::of(program);
    let mut plan = table::plan(program, &leading).or_else(|| hoisted::plan(program, &leading))?;
    let labelled = (banners && line_banners(program)).then(|| banner::Banners::of(program));
    if let Some(banners) = &labelled {
        banners.label(&mut plan.parts);
    }
    if plan.shape == Shape::Statements {
        plan.parts = merge::merged(program.source_text, plan.parts);
        if let Some(banners) = &labelled {
            banners.label(&mut plan.parts);
        }
    }
    (!plan.parts.is_empty()).then_some(plan)
}
