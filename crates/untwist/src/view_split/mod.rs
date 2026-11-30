mod files;
mod lines;

use oxc_allocator::Allocator;
use serde::Serialize;
use untwist_core::parse::{has_error, parse_program};
use untwist_unpack::view::{self, Part, Shape};

use crate::pipeline::admits_reparse;
use lines::Lines;

pub use files::{banner, INDEX_JSON, INDEX_MD, UNITS_DIR};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitKind {
    Runtime,
    Prelude,
    Module,
    Segment,
    Epilogue,
}

impl UnitKind {
    fn as_str(self) -> &'static str {
        match self {
            UnitKind::Runtime => "runtime",
            UnitKind::Prelude => "prelude",
            UnitKind::Module => "module",
            UnitKind::Segment => "segment",
            UnitKind::Epilogue => "epilogue",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Bundler,
    Library,
    Unmatched,
}

impl Origin {
    fn as_str(self) -> &'static str {
        match self {
            Origin::Bundler => "bundler",
            Origin::Library => "library",
            Origin::Unmatched => "unmatched",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UnitLibrary {
    pub package: String,
    pub range: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    pub coverage_percent: u32,
    pub functions: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ViewUnit {
    pub index: usize,
    pub kind: UnitKind,
    pub origin: Origin,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library: Option<UnitLibrary>,
    #[serde(skip_serializing_if = "is_zero")]
    pub matched_functions: u32,
    pub start_line: usize,
    pub end_line: usize,
    pub start_byte: usize,
    pub end_byte: usize,
    pub file: String,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ViewSplit {
    pub output: String,
    pub shape: &'static str,
    pub lines: usize,
    pub bytes: usize,
    pub library_units: usize,
    pub unmatched_units: usize,
    pub units: Vec<ViewUnit>,
}

struct Draft {
    kind: UnitKind,
    origin: Origin,
    id: Option<String>,
    name: Option<String>,
    library: Option<UnitLibrary>,
    matched: u32,
    start: usize,
    end: usize,
}

impl Draft {
    fn edge(kind: UnitKind, start: usize, end: usize) -> Self {
        Draft {
            kind,
            origin: Origin::Bundler,
            id: None,
            name: None,
            library: None,
            matched: 0,
            start,
            end,
        }
    }

    fn of(part: Part, kind: UnitKind, start: usize, end: usize) -> Self {
        let library = part.library.map(|library| UnitLibrary {
            package: library.package,
            range: library.range,
            file: library.file,
            coverage_percent: library.coverage,
            functions: library.functions,
        });
        Draft {
            kind: match part.group {
                Some(_) => UnitKind::Module,
                None => kind,
            },
            origin: match library {
                Some(_) => Origin::Library,
                None => Origin::Unmatched,
            },
            id: part.id,
            name: part.name,
            library,
            matched: part.matched,
            start,
            end,
        }
    }
}

fn part_kind(shape: Shape) -> (UnitKind, UnitKind, UnitKind) {
    match shape {
        Shape::ModuleTable => (UnitKind::Runtime, UnitKind::Module, UnitKind::Runtime),
        Shape::Statements => (UnitKind::Prelude, UnitKind::Segment, UnitKind::Epilogue),
    }
}

fn drafts(plan: view::Plan, lines: &Lines) -> Vec<Draft> {
    let (head, body, tail) = part_kind(plan.shape);
    let mut starts: Vec<(usize, Part)> = Vec::new();
    let mut last_end = 0;
    for part in plan.parts {
        let line = lines.line_of(part.start as usize);
        last_end = last_end.max(lines.line_of((part.end as usize).saturating_sub(1)) + 1);
        if starts.last().is_none_or(|(known, _)| line > *known) {
            starts.push((line, part));
        }
    }
    let Some(&(first, _)) = starts.first() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if first > 0 {
        out.push(Draft::edge(head, 0, first));
    }
    let ends: Vec<usize> = starts
        .iter()
        .skip(1)
        .map(|(line, _)| *line)
        .chain(std::iter::once(last_end.max(first + 1)))
        .collect();
    for ((start, part), end) in starts.into_iter().zip(ends) {
        out.push(Draft::of(part, body, start, end));
    }
    let covered = out.last().map_or(0, |draft| draft.end);
    if covered < lines.count() {
        out.push(Draft::edge(tail, covered, lines.count()));
    }
    out
}

fn units(drafts: Vec<Draft>, lines: &Lines) -> Vec<ViewUnit> {
    let count = drafts.len();
    drafts
        .into_iter()
        .enumerate()
        .map(|(at, draft)| {
            let index = at + 1;
            let file = files::unit_file(index, count, &draft);
            ViewUnit {
                index,
                kind: draft.kind,
                origin: draft.origin,
                id: draft.id,
                name: draft.name,
                library: draft.library,
                matched_functions: draft.matched,
                start_line: draft.start + 1,
                end_line: draft.end,
                start_byte: lines.byte_of(draft.start),
                end_byte: lines.byte_of(draft.end),
                file,
            }
        })
        .collect()
}

impl ViewSplit {
    pub fn of(code: &str, output: &str, banners: bool) -> Option<ViewSplit> {
        if code.is_empty() || !admits_reparse(code) {
            return None;
        }
        let alloc = Allocator::default();
        let parsed = parse_program(&alloc, code);
        if has_error(&parsed.diagnostics) {
            return None;
        }
        let plan = view::plan_labelled(&parsed.program, banners)?;
        let shape = plan.shape;
        let lines = Lines::of(code);
        let units = units(drafts(plan, &lines), &lines);
        let count = |origin: Origin| units.iter().filter(|unit| unit.origin == origin).count();
        Some(ViewSplit {
            output: output.to_string(),
            shape: shape.as_str(),
            lines: lines.count(),
            bytes: code.len(),
            library_units: count(Origin::Library),
            unmatched_units: count(Origin::Unmatched),
            units,
        })
    }

    pub fn files(&self, code: &str) -> Vec<(String, String)> {
        files::all(self, code)
    }
}
