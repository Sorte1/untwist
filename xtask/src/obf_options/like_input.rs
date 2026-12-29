use std::path::Path;

use anyhow::Result;

use super::lanes::{Behaviour, MACHINERY_LEFT};
use crate::obf_matrix::cell::{read_lossy, Runner, Seen};

fn error_name(error: &str) -> &str {
    let first = error.lines().next().unwrap_or("");
    first.split(':').next().unwrap_or("")
}

fn describe(seen: &Seen) -> String {
    let ended = match seen.exit {
        None => "timed out".to_string(),
        Some(code) => format!("exit {code}"),
    };
    format!(
        "{ended}, {} line(s), first {:?}, error {:?}",
        seen.stdout.lines().count(),
        seen.stdout.lines().next().unwrap_or(""),
        seen.error
            .lines()
            .find(|line| !line.is_empty())
            .unwrap_or("")
    )
}

fn compared(output: &Seen, input: &Seen) -> Behaviour {
    let differs = || {
        Behaviour::Differs(format!(
            "machinery left, node {} vs input {}",
            describe(output),
            describe(input)
        ))
    };
    if output.exit != input.exit || output.stdout != input.stdout {
        return differs();
    }
    match input.exit {
        None => Behaviour::NotComparable("input and output both timed out".to_string()),
        Some(0) => Behaviour::Skipped(MACHINERY_LEFT.to_string()),
        Some(_) if output.error == input.error => Behaviour::Skipped(MACHINERY_LEFT.to_string()),
        Some(_) if error_name(&output.error) == error_name(&input.error) => {
            Behaviour::NotComparable(format!(
                "input and output stop with a different message: {}",
                describe(output)
            ))
        }
        Some(_) => differs(),
    }
}

pub fn behaviour_with_machinery_left(
    runner: &Runner,
    input: &Path,
    output: &Path,
) -> Result<Behaviour> {
    if read_lossy(input).trim_end() == read_lossy(output).trim_end() {
        return Ok(Behaviour::Skipped(MACHINERY_LEFT.to_string()));
    }
    Ok(match (runner.see_node(output)?, runner.see_node(input)?) {
        (Some(output), Some(input)) => compared(&output, &input),
        _ => Behaviour::NotComparable("node is missing".to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAME: &str = "same";
    const DIFFERS: &str = "differs";
    const NOT_COMPARABLE: &str = "not comparable";

    fn judged(input: &str, output: &str) -> &'static str {
        let dir = tempfile::tempdir().expect("a work dir");
        let paths = [("in.js", input), ("out.js", output)].map(|(name, text)| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).expect("written");
            path
        });
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("a root")
            .to_path_buf();
        let runner = Runner {
            untwist: root.clone(),
            node: untwist_testing::node::node(),
            root,
            timeout: std::time::Duration::from_secs(5),
            env: Vec::new(),
        };
        match behaviour_with_machinery_left(&runner, &paths[0], &paths[1]).expect("node runs") {
            Behaviour::Skipped(_) => SAME,
            Behaviour::Differs(_) => DIFFERS,
            Behaviour::NotComparable(_) => NOT_COMPARABLE,
            Behaviour::Same => "checked",
        }
    }

    fn assert_judged(rows: &[(&str, &str, &str)]) {
        if untwist_testing::node::node().is_none() {
            return;
        }
        for (input, output, want) in rows {
            assert_eq!(judged(input, output), *want, "{input} -> {output}");
        }
    }

    #[test]
    fn an_output_with_machinery_left_must_print_and_exit_like_its_input() {
        let input = "console.log('a'); process.exitCode = 2;";
        assert_judged(&[
            (input, "process.exitCode = 2; console.log('a');", SAME),
            (input, "console.log('a');", DIFFERS),
            (input, "process.exitCode = 2;", DIFFERS),
        ]);
    }

    #[test]
    fn a_run_that_does_not_end_never_behaves_like_the_input() {
        assert_judged(&[
            ("for(;;){}", "for (;;) {}", NOT_COMPARABLE),
            ("console.log(1); for(;;){}", "for (;;) {}", DIFFERS),
            ("console.log(1);", "console.log(1); for (;;) {}", DIFFERS),
        ]);
    }

    #[test]
    fn a_crash_is_compared_by_its_error() {
        assert_judged(&[
            ("null.x;", "missing();", DIFFERS),
            ("null.x;", "\n\n  null.x;", SAME),
            ("null.x;", "null.y;", NOT_COMPARABLE),
            ("throw new Error('a');", "throw Error('a');", SAME),
            ("throw 'a';", "throw 'b';", NOT_COMPARABLE),
        ]);
    }
}
