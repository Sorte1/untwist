mod argv;
mod collect;
mod find;
mod flow;
mod modules;
mod paths;
mod pieces;
mod process;
mod scan;

use oxc_ast::ast::*;
use oxc_semantic::{Scoping, SemanticBuilder};
use untwist_core::parse::{has_error, parse_with, script_source_type};

use flow::Flow;
use paths::{callee_name, mentions_a_script, PROCESS_MODULES};

const OWN_MARKERS: [&str; 7] = [
    "__filename",
    "__dirname",
    "import.meta",
    "require.main",
    "module.filename",
    "process.argv",
    "mainModule",
];
const PROCESS: &str = "process";
const PATH_READS: [&str; 12] = [
    "readFileSync",
    "readFile",
    "openSync",
    "open",
    "createReadStream",
    "statSync",
    "stat",
    "lstatSync",
    "lstat",
    "watch",
    "watchFile",
    "fetch",
];
const COPIES: [&str; 3] = ["copyFileSync", "copyFile", "cpSync"];
const FORWARDS: [&str; 1] = ["call"];
const COMMANDS: [&str; 7] = [
    "exec",
    "execSync",
    "execFile",
    "execFileSync",
    "spawn",
    "spawnSync",
    "fork",
];
const RUN_IN_THIS_CONTEXT: &str = "runInThisContext";
const READ_FILE_SYNC: &str = "readFileSync";
const ROUNDS: usize = 16;

fn runs_its_own_text<'k, 'a>(call: &'k CallExpression<'a>) -> Option<&'k CallExpression<'a>> {
    if callee_name(&call.callee) != Some(RUN_IN_THIS_CONTEXT) {
        return None;
    }
    match call.arguments.as_slice() {
        [Argument::CallExpression(read)] if callee_name(&read.callee) == Some(READ_FILE_SYNC) => {
            Some(read)
        }
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum OwnRead {
    Clear,
    Reads,
    Unsure,
}

fn unsure_when(escapes: bool) -> OwnRead {
    match escapes {
        true => OwnRead::Unsure,
        false => OwnRead::Clear,
    }
}

fn reads_and_looks(program: &Program<'_>, scoping: Option<&Scoping>, commonjs: bool) -> OwnRead {
    let mut flow = Flow::new(scoping);
    flow.commonjs = commonjs;
    let mut settled = false;
    for _ in 0..ROUNDS {
        let added = flow.collect(program);
        let before = flow.size();
        flow.absorb(added);
        if flow.size() == before {
            settled = true;
            break;
        }
    }
    if !settled || flow.finds(program) || flow.uses_argv(program) {
        return OwnRead::Reads;
    }
    unsure_when(flow.process_escapes(program, false))
}

fn imports_process(program: &Program<'_>) -> bool {
    program.body.iter().any(|statement| {
        matches!(
            statement,
            Statement::ImportDeclaration(import)
                if import.source.value.as_str().is_some_and(|source| PROCESS_MODULES.contains(&source))
        )
    })
}

fn glances(program: &Program<'_>, scoping: Option<&Scoping>, commonjs: bool) -> OwnRead {
    let mut flow = Flow::new(scoping);
    flow.commonjs = commonjs;
    let escapes = flow.escapes(program, true);
    let find = flow.glance(program, escapes.has_readers());
    if find.found {
        return OwnRead::Reads;
    }
    if find.passing.iter().any(|key| escapes.reader(key)) {
        return OwnRead::Reads;
    }
    if find.unsure || imports_process(program) {
        return reads_and_looks(program, scoping, commonjs);
    }
    unsure_when(escapes.found())
}

type Look = fn(&Program<'_>, Option<&Scoping>, bool) -> OwnRead;

fn confirmed(program: &Program<'_>, commonjs: bool, look: Look) -> OwnRead {
    if look(program, None, commonjs) == OwnRead::Clear {
        return OwnRead::Clear;
    }
    let scoping = SemanticBuilder::new()
        .build(program)
        .semantic
        .into_scoping();
    look(program, Some(&scoping), commonjs)
}

#[derive(Clone, Copy)]
struct Spelled {
    read: bool,
    marked: bool,
    named: bool,
}

impl Spelled {
    fn of(text: &str) -> Self {
        Self {
            read: PATH_READS
                .iter()
                .chain(&COPIES)
                .chain(&COMMANDS)
                .any(|method| untwist_core::text::contains(text, method)),
            marked: OWN_MARKERS
                .iter()
                .any(|marker| untwist_core::text::contains(text, marker)),
            named: untwist_core::text::contains(text, PROCESS) || mentions_a_script(text),
        }
    }

    fn or(self, other: Self) -> Self {
        Self {
            read: self.read || other.read,
            marked: self.marked || other.marked,
            named: self.named || other.named,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Recheck {
    commonjs: bool,
    spelled: Spelled,
}

impl Recheck {
    pub(crate) fn new(commonjs: bool, input: &str) -> Self {
        Self {
            commonjs,
            spelled: Spelled::of(input),
        }
    }

    pub(crate) fn joined(self, earlier: Option<Self>) -> Self {
        match earlier {
            Some(earlier) => Self {
                commonjs: self.commonjs,
                spelled: self.spelled.or(earlier.spelled),
            },
            None => self,
        }
    }
}

fn judged(program: &Program<'_>, commonjs: bool, spelled: Spelled) -> OwnRead {
    if !spelled.read {
        return OwnRead::Clear;
    }
    if spelled.marked {
        return confirmed(program, commonjs, reads_and_looks);
    }
    if spelled.named {
        return confirmed(program, commonjs, glances);
    }
    OwnRead::Clear
}

pub(crate) fn may_read_own_file(program: &Program<'_>, commonjs: bool) -> OwnRead {
    judged(program, commonjs, Spelled::of(program.source_text))
}

pub(crate) fn goal_source_type(module: bool) -> oxc_span::SourceType {
    match module {
        true => oxc_span::SourceType::mjs(),
        false => script_source_type(),
    }
}

pub(crate) fn output_may_read_own_file(code: &str, module: bool, recheck: Recheck) -> bool {
    let alloc = oxc_allocator::Allocator::default();
    let parsed = parse_with(&alloc, code, goal_source_type(module));
    let spelled = recheck.spelled.or(Spelled::of(code));
    has_error(&parsed.diagnostics)
        || judged(&parsed.program, recheck.commonjs, spelled) != OwnRead::Clear
}

#[cfg(test)]
mod tests;
