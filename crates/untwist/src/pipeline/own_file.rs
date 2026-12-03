mod argv;
mod collect;
mod find;
mod flow;
mod paths;
mod process;
mod scan;

use oxc_ast::ast::*;
use oxc_semantic::{Scoping, SemanticBuilder};

use flow::Flow;
use paths::{callee_name, mentions_a_script};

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

fn reads_and_looks(program: &Program<'_>, scoping: Option<&Scoping>, commonjs: bool) -> bool {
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
    !settled || flow.finds(program) || flow.uses_argv(program) || flow.process_escapes(program)
}

fn glances(program: &Program<'_>, scoping: Option<&Scoping>, commonjs: bool) -> bool {
    let mut flow = Flow::new(scoping);
    flow.commonjs = commonjs;
    flow.finds(program) || flow.process_escapes(program)
}

type Look = fn(&Program<'_>, Option<&Scoping>, bool) -> bool;

fn confirmed(program: &Program<'_>, commonjs: bool, look: Look) -> bool {
    if !look(program, None, commonjs) {
        return false;
    }
    let scoping = SemanticBuilder::new()
        .build(program)
        .semantic
        .into_scoping();
    look(program, Some(&scoping), commonjs)
}

pub(super) fn may_read_own_file(program: &Program<'_>, commonjs: bool) -> bool {
    let text = program.source_text;
    let named_read = PATH_READS
        .iter()
        .chain(&COPIES)
        .chain(&COMMANDS)
        .any(|method| text.contains(method));
    if !named_read {
        return false;
    }
    if OWN_MARKERS.iter().any(|marker| text.contains(marker)) {
        return confirmed(program, commonjs, reads_and_looks);
    }
    if text.contains(PROCESS) || mentions_a_script(text) {
        return confirmed(program, commonjs, glances);
    }
    false
}

#[cfg(test)]
mod tests;
