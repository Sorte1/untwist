use oxc_ast::ast::*;
use oxc_ast::CommentKind;
use oxc_ast_visit::{walk, Visit};
use oxc_span::GetSpan;
use rustc_hash::{FxHashMap, FxHashSet};

use super::Part;

const LINE_START: &str = "//";
const MODULES_START: &str = ": ";
const ALTERNATIVE: &str = " | ";
const SAME_CODE: &str = ", same code in ";
const LIBRARY_PERCENT: u64 = 60;
const MIN_FUNCTIONS: u32 = 8;
const FUNCTIONS_PERCENT: u32 = 90;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    pub package: String,
    pub range: String,
    pub file: Option<String>,
    pub coverage: u32,
    pub functions: u32,
}

struct Banner {
    from: u32,
    at: u32,
    package: String,
    range: String,
    file: Option<String>,
}

fn package_name(label: &str) -> bool {
    let mut parts = label.splitn(2, '/');
    let first = parts.next().unwrap_or_default();
    let plain = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-._".contains(&byte)
            })
    };
    match (first.strip_prefix('@'), parts.next()) {
        (Some(scope), Some(rest)) => plain(scope) && plain(rest),
        (None, None) => plain(first),
        _ => false,
    }
}

fn parse((from, at): (u32, u32), comment: &str) -> Option<Banner> {
    let text = comment.strip_prefix(LINE_START)?.trim();
    let (head, modules) = text.split_once(MODULES_START)?;
    let (package, range) = head.split_once(' ')?;
    if !range.starts_with(|ch: char| ch.is_ascii_digit()) || !package_name(package) {
        return None;
    }
    let own = modules.split(SAME_CODE).next()?;
    let file = (!own.contains(ALTERNATIVE) && !own.is_empty()).then(|| own.to_string());
    Some(Banner {
        from,
        at,
        package: package.to_string(),
        range: range.to_string(),
        file,
    })
}

pub(super) fn is_banner(comment: &str) -> bool {
    parse((0, 0), comment).is_some()
}

fn banners(program: &Program<'_>) -> Vec<Banner> {
    let mut found: Vec<Banner> = program
        .comments
        .iter()
        .filter(|comment| comment.kind == CommentKind::Line && comment.is_leading())
        .filter_map(|comment| {
            parse(
                (comment.span.start, comment.attached_to),
                comment.span.source_text(program.source_text),
            )
        })
        .collect();
    found.sort_by_key(|banner| banner.at);
    found
}

struct Ends {
    wanted: FxHashSet<u32>,
    ends: FxHashMap<u32, u32>,
}

impl Ends {
    fn note(&mut self, start: u32, end: u32) {
        if self.wanted.contains(&start) {
            let known = self.ends.entry(start).or_insert(end);
            *known = (*known).max(end);
        }
    }
}

impl<'a> Visit<'a> for Ends {
    fn visit_statement(&mut self, it: &Statement<'a>) {
        let span = it.span();
        self.note(span.start, span.end);
        walk::walk_statement(self, it);
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        let span = it.span();
        self.note(span.start, span.end);
        walk::walk_expression(self, it);
    }

    fn visit_object_property(&mut self, it: &ObjectProperty<'a>) {
        self.note(it.span.start, it.span.end);
        walk::walk_object_property(self, it);
    }

    fn visit_class_element(&mut self, it: &ClassElement<'a>) {
        let span = it.span();
        self.note(span.start, span.end);
        walk::walk_class_element(self, it);
    }
}

#[derive(Default)]
struct Tally {
    bytes: u64,
    functions: u32,
    best: u64,
    range: String,
    file: Option<String>,
}

fn dominant(tallies: FxHashMap<&str, Tally>, size: u64, total: u32) -> Option<Library> {
    let (package, tally) = tallies
        .into_iter()
        .max_by(|a, b| a.1.bytes.cmp(&b.1.bytes).then_with(|| b.0.cmp(a.0)))?;
    let coverage = tally.bytes.min(size) * 100 / size;
    let covered = coverage >= LIBRARY_PERCENT;
    let many =
        tally.functions >= MIN_FUNCTIONS && tally.functions * 100 >= total * FUNCTIONS_PERCENT;
    (covered || many).then(|| Library {
        package: package.to_string(),
        range: tally.range,
        file: tally.file,
        coverage: coverage as u32,
        functions: tally.functions,
    })
}

fn label_part(part: &mut Part, banners: &[Banner], ends: &FxHashMap<u32, u32>) {
    let from = banners.partition_point(|banner| banner.at < part.start);
    let to = banners.partition_point(|banner| banner.at < part.end);
    let inside = &banners[from..to];
    part.matched = inside.len() as u32;
    let mut tallies: FxHashMap<&str, Tally> = FxHashMap::default();
    let mut covered_to = part.start;
    for banner in inside {
        let end = ends
            .get(&banner.at)
            .copied()
            .unwrap_or(banner.at)
            .min(part.end);
        let start = banner.from.max(covered_to);
        let bytes = u64::from(end.saturating_sub(start));
        covered_to = covered_to.max(end);
        let tally = tallies.entry(banner.package.as_str()).or_default();
        tally.bytes += bytes;
        tally.functions += 1;
        if bytes > tally.best || tally.range.is_empty() {
            tally.best = bytes;
            tally.range = banner.range.clone();
            tally.file = banner.file.clone();
        }
    }
    let size = u64::from(part.end.saturating_sub(part.start)).max(1);
    part.library = dominant(tallies, size, part.matched);
}

pub(super) struct Banners {
    found: Vec<Banner>,
    ends: FxHashMap<u32, u32>,
}

impl Banners {
    pub(super) fn of(program: &Program<'_>) -> Self {
        let found = banners(program);
        let mut ends = Ends {
            wanted: found.iter().map(|banner| banner.at).collect(),
            ends: FxHashMap::default(),
        };
        if !found.is_empty() {
            ends.visit_program(program);
        }
        Banners {
            found,
            ends: ends.ends,
        }
    }

    pub(super) fn label(&self, parts: &mut [Part]) {
        if self.found.is_empty() {
            return;
        }
        for part in parts {
            label_part(part, &self.found, &self.ends);
        }
    }
}
