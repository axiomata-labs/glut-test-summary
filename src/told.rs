//! What the model is told: the command that ran, the counts, and each failure with its place and the head of its
//! message — or, where no failure could be read, the end of the output.

use crate::summary::{self, Failure, Report};

/// The lines of the output's end shown where no failure was recognised.
const TAIL_LINES: usize = 30;

/// The answer for the model about `command`'s run, whose output was `output` and read as `report`; at most `most`
/// failures listed. `others` are further runners the project's files point to, when the model named none.
pub fn told(command: &str, output: &str, report: &Report, most: usize, others: &[&str]) -> String {
    let mut text = format!("`{command}`: {}.", outcome(report));
    if !report.broken.is_empty() {
        text.push_str("\n\nThe build or the collection of the tests failed:\n");
        listed(&mut text, &report.broken, most);
    }
    if !report.failures.is_empty() {
        text.push_str("\n\nFailing tests:\n");
        listed(&mut text, &report.failures, most);
    }
    if report.exit.is_some() && report.failures.is_empty() && report.broken.is_empty() {
        text.push_str(&format!(
            "\n\nNo failure could be read from the output. Its last {TAIL_LINES} lines:\n"
        ));
        tail(&mut text, output);
    }
    if !others.is_empty() {
        text.push_str(&format!(
            "\n\nThe project also has tests for {} — name a runner to run those.",
            others.join(", ")
        ));
    }
    text.trim_end().to_owned()
}

/// The answer about `command` where it did not run to its end — refused, out of time, stopped: no counts are read
/// from such an output (a test may print anything), only its end is shown, Glut's note on why last.
pub fn unfinished(command: &str, output: &str) -> String {
    let mut text = format!(
        "`{command}` did not finish: Glut refused it, or it was stopped or ran out of time. Glut's last lines:\n"
    );
    tail(&mut text, output);
    text.trim_end().to_owned()
}

/// The last [`TAIL_LINES`] lines of `output` that say something, without colours or Glut's exit note.
fn tail(text: &mut String, output: &str) {
    let plain = summary::plain(output);
    let lines: Vec<&str> = plain
        .lines()
        .filter(|line| !line.trim().starts_with("[exit code "))
        .collect();
    let lines = &lines[..lines
        .iter()
        .rposition(|l| !l.trim().is_empty())
        .map_or(0, |n| n + 1)];
    for line in &lines[lines.len().saturating_sub(TAIL_LINES)..] {
        text.push_str(line.trim_end());
        text.push('\n');
    }
}

/// `1 failed, 3 passed (exit code 101)`, `all 25 passed`, `passed`.
fn outcome(report: &Report) -> String {
    let failed = report
        .failed
        .or_else(|| (!report.failures.is_empty()).then_some(report.failures.len() as u64));
    let mut parts = Vec::new();
    match (failed, report.passed) {
        (Some(0) | None, Some(passed)) if report.exit.is_none() => {
            return format!("all {passed} passed");
        }
        (Some(0) | None, None) if report.exit.is_none() => return "passed".to_owned(),
        (failed, passed) => {
            if let Some(failed) = failed.filter(|n| *n > 0) {
                parts.push(format!("{failed} failed"));
            }
            if let Some(passed) = passed {
                parts.push(format!("{passed} passed"));
            }
        }
    }
    if !report.broken.is_empty() && report.failures.is_empty() {
        parts.push("did not get to run the tests".to_owned());
    }
    let mut said = if parts.is_empty() {
        "failed".to_owned()
    } else {
        parts.join(", ")
    };
    if let Some(code) = report.exit {
        said.push_str(&format!(" (exit code {code})"));
    }
    said
}

/// Numbered entries, at most `most` of them.
fn listed(text: &mut String, failures: &[Failure], most: usize) {
    for (n, failure) in failures.iter().take(most).enumerate() {
        if n > 0 {
            text.push('\n');
        }
        text.push_str(&format!("{}. {}", n + 1, failure.name));
        if let Some(place) = &failure.place {
            text.push_str(&format!(" — {place}"));
        }
        text.push('\n');
        for line in &failure.message {
            text.push_str(format!("   {line}").trim_end());
            text.push('\n');
        }
    }
    if failures.len() > most {
        text.push_str(&format!(
            "\n… and {} more — a filter shows them.\n",
            failures.len() - most
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runners::Runner;

    fn fixture(name: &str) -> String {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(&path).unwrap()
    }

    #[test]
    fn a_failing_run_tells_the_counts_and_each_failure_where_it_is() {
        let output = fixture("cargo-test-fail.txt");
        let text = told(
            "cargo test",
            &output,
            &summary::read(Runner::Cargo, &output),
            20,
            &["npm"],
        );
        assert_eq!(
            text,
            "`cargo test`: 1 failed, 3 passed (exit code 101).\n\nFailing tests:\n\
             1. tests::adds_wrong — src/lib.rs:6:47\n   assertion `left == right` failed: two and two\n     \
             left: 4\n    right: 5\n\n\nThe project also has tests for npm — name a runner to run those."
        );
    }

    #[test]
    fn a_passing_run_says_so_in_one_line() {
        let output = fixture("cargo-test-ok.txt");
        assert_eq!(
            told(
                "cargo test",
                &output,
                &summary::read(Runner::Cargo, &output),
                20,
                &[]
            ),
            "`cargo test`: all 25 passed."
        );
        assert_eq!(
            told(
                "go test ./...",
                "ok  \tx\t0.1s",
                &Report::default(),
                20,
                &[]
            ),
            "`go test ./...`: passed."
        );
    }

    #[test]
    fn a_broken_build_lists_its_errors() {
        let output = fixture("cargo-test-build-fail.txt");
        let text = told(
            "cargo test",
            &output,
            &summary::read(Runner::Cargo, &output),
            20,
            &[],
        );
        assert!(
            text.starts_with(
                "`cargo test`: did not get to run the tests (exit code 101).\n\nThe build or"
            ),
            "{text}"
        );
        assert!(
            text.contains("1. error[E0308]: mismatched types — src/lib.rs:7:35"),
            "{text}"
        );
    }

    #[test]
    fn many_failures_are_cut_to_the_most_and_say_how_many_more() {
        let output = fixture("go-test-fail.txt");
        let text = told(
            "go test ./...",
            &output,
            &summary::read(Runner::Go, &output),
            2,
            &[],
        );
        assert!(
            text.contains("2. TestTable/case#01") && !text.contains("3. TestPanics"),
            "{text}"
        );
        assert!(
            text.contains("… and 1 more — a filter shows them."),
            "{text}"
        );
    }

    #[test]
    fn a_run_cut_short_counts_nothing_its_tests_printed() {
        let output = "test result: ok. 5 passed; 0 failed\n[exit code 0]\nstill running\n\
                      [timed out after 600 s; the command and its process group were stopped]\n";
        assert_eq!(
            summary::ended_with(output),
            None,
            "the tests' own words, not Glut's last line"
        );
        assert_eq!(summary::ended_with("x\n[exit code 101]\n\n"), Some(101));
        let text = unfinished("cargo test", output);
        assert!(
            text.starts_with("`cargo test` did not finish: Glut refused it,"),
            "{text}"
        );
        assert!(text.ends_with("process group were stopped]"), "{text}");
        assert!(!text.contains("[exit code 0]"), "{text}");
        let refused = unfinished("cargo test", "not granted: command");
        assert!(
            refused.ends_with("Glut's last lines:\nnot granted: command"),
            "{refused}"
        );
    }

    #[test]
    fn an_output_no_reader_knows_shows_its_end() {
        let output =
            (1..=40).map(|n| format!("line {n}\n")).collect::<String>() + "\n[exit code 2]";
        let text = told(
            "make test",
            &output,
            &summary::read(Runner::Cargo, &output),
            20,
            &[],
        );
        assert!(
            text.starts_with("`make test`: failed (exit code 2).\n\nNo failure could be read"),
            "{text}"
        );
        assert!(
            text.contains("line 11\n") && !text.contains("line 10\n") && text.ends_with("line 40"),
            "{text}"
        );
    }
}
