use super::Part;

const SMALL_LINES: usize = 40;
const RUN_LINES: usize = 400;

struct Run {
    part: Part,
    lines: usize,
    small: bool,
}

fn lines(text: &str, part: &Part) -> usize {
    text.get(part.start as usize..part.end as usize)
        .map_or(1, |slice| {
            slice.bytes().filter(|byte| *byte == b'\n').count() + 1
        })
}

fn package(part: &Part) -> Option<&str> {
    part.library
        .as_ref()
        .map(|library| library.package.as_str())
}

fn joins(run: &Run, next: &Part, next_lines: usize) -> bool {
    let last = &run.part;
    if last.group.is_some() || next.group.is_some() {
        return last.group == next.group;
    }
    match (package(last), package(next)) {
        (Some(left), Some(right)) => left == right,
        (None, None) => {
            run.small && next_lines < SMALL_LINES && run.lines + next_lines <= RUN_LINES
        }
        _ => false,
    }
}

pub(super) fn merged(text: &str, parts: Vec<Part>) -> Vec<Part> {
    let mut out: Vec<Run> = Vec::with_capacity(parts.len());
    for part in parts {
        let count = lines(text, &part);
        match out.last_mut() {
            Some(run) if joins(run, &part, count) => {
                run.part.end = part.end;
                run.part.matched += part.matched;
                run.lines += count;
                run.small &= count < SMALL_LINES;
                if run.part.name.is_none() {
                    run.part.name = part.name;
                }
            }
            _ => out.push(Run {
                small: count < SMALL_LINES,
                lines: count,
                part,
            }),
        }
    }
    out.into_iter().map(|run| run.part).collect()
}
