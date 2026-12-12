//! Reading a test run's output — as Glut hands it over: its compact form of a known runner's output, ending in
//! `[exit code N]` where the run failed — into the failures alone, each with its place and the first lines of what
//! it said. Every reader works line by line on text a project's tests printed, so nothing here trusts its shape: an
//! output it does not know yields no failure, and the caller shows the output's end instead.

use crate::runners::Runner;

/// The most lines of a failure's message kept: the head says what went wrong, the rest is in the output.
pub const MESSAGE_LINES: usize = 8;
/// The most characters of one kept line.
const LINE_CHARS: usize = 300;

/// One failing test, or one error that stopped the build before the tests ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The test's name, or the error's headline.
    pub name: String,
    /// Where it failed: `file:line[:column]` as the runner printed it.
    pub place: Option<String>,
    /// The first lines of what it said.
    pub message: Vec<String>,
}

/// What a run's output says.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The failing tests.
    pub failures: Vec<Failure>,
    /// Errors that stopped the build or the collection of the tests.
    pub broken: Vec<Failure>,
    /// How many passed and failed, where the runner says it.
    pub passed: Option<u64>,
    pub failed: Option<u64>,
    /// The exit status Glut noted; none where the command succeeded.
    pub exit: Option<i32>,
}

/// Reads `output` of a run by `runner`.
pub fn read(runner: Runner, output: &str) -> Report {
    let text = plain(output);
    let lines: Vec<&str> = text.lines().collect();
    let mut report = match runner {
        Runner::Cargo => cargo(&lines),
        Runner::Pytest => pytest(&lines),
        // npm runs what the project's script names: vitest says so in its summary.
        Runner::Npm
            if lines
                .iter()
                .any(|l| l.trim_start().starts_with("Test Files ")) =>
        {
            vitest(&lines)
        }
        Runner::Npm => jest(&lines),
        Runner::Go => go(&lines),
        Runner::Swift => swift(&lines),
    };
    report.exit = exit_code(&lines);
    report
}

/// The status of Glut's note `[exit code N]`, the last one.
fn exit_code(lines: &[&str]) -> Option<i32> {
    exit_note(lines.iter().rev().find(|line| !line.trim().is_empty())?)
}

/// The exit code Glut noted for a command that ran to its end: only on the output's last line, which is Glut's —
/// the same words further up are the tests' own and say nothing.
pub fn ended_with(output: &str) -> Option<i32> {
    exit_note(output.lines().rev().find(|line| !line.trim().is_empty())?)
}

fn exit_note(line: &str) -> Option<i32> {
    line.trim()
        .strip_prefix("[exit code ")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

/// `text` without terminal colours: every ANSI sequence, and any other escape character.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let escaped = c == '\u{1b}';
        if escaped && chars.peek() == Some(&'[') {
            chars.next();
            // Parameters and intermediates, then one final letter.
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if !escaped {
            out.push(c);
        }
    }
    out
}

/// A kept line: trimmed at its end, at most [`LINE_CHARS`] characters.
fn kept(line: &str) -> String {
    let line = line.trim_end();
    match line.char_indices().nth(LINE_CHARS) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_owned(),
    }
}

/// Up to [`MESSAGE_LINES`] of `lines`, their common indentation taken off, blank ones at either end dropped and
/// runs of them kept as one.
fn message<'a>(given: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut lines: Vec<&str> = Vec::new();
    for line in given {
        let blank = line.trim().is_empty();
        if !(blank && lines.last().is_none_or(|l| l.trim().is_empty())) {
            lines.push(line);
        }
    }
    lines.truncate(MESSAGE_LINES);
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let indent = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|l| kept(l.get(indent..).unwrap_or(l.trim_start())))
        .collect()
}

/// The number written right before `word` in `line` (`3 passed`), if any.
fn count_before(line: &str, word: &str) -> Option<u64> {
    let words: Vec<&str> = line
        .split(|c: char| {
            c.is_whitespace() || c == ',' || c == ';' || c == '|' || c == '(' || c == ')'
        })
        .filter(|w| !w.is_empty())
        .collect();
    words
        .windows(2)
        .find(|pair| pair[1].trim_end_matches('.') == word)
        .and_then(|pair| pair[0].parse().ok())
}

/// Adds `more` to a count that may not be there yet.
fn add(count: &mut Option<u64>, more: Option<u64>) {
    if let Some(more) = more {
        *count = Some(count.unwrap_or(0) + more);
    }
}

/// Whether `text` looks like a place: `file:line` or `file:line:column`, the file having an extension.
fn is_place(text: &str) -> bool {
    let mut parts = text.rsplitn(3, ':');
    let (Some(last), Some(middle)) = (parts.next(), parts.next()) else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let file = match parts.next() {
        Some(file) if digits(middle) && digits(last) => file,
        _ if digits(last) => text.rsplit_once(':').map_or("", |(file, _)| file),
        _ => return false,
    };
    let name = file.rsplit('/').next().unwrap_or(file);
    !file.contains(' ') && name.contains('.') && !name.starts_with('.') || name.ends_with(".rs")
}

// --- cargo ---------------------------------------------------------------------------------------------------------

fn cargo(lines: &[&str]) -> Report {
    let mut report = Report::default();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        if let Some(name) = line.strip_prefix("---- ").and_then(|rest| {
            rest.strip_suffix(" stdout ----")
                .or_else(|| rest.strip_suffix(" stderr ----"))
        }) {
            let end = (at + 1..lines.len())
                .find(|&n| lines[n].starts_with("---- ") || lines[n] == "failures:")
                .unwrap_or(lines.len());
            report
                .failures
                .push(cargo_failure(name, &lines[at + 1..end]));
            at = end;
            continue;
        }
        if line.starts_with("test result: ") {
            add(&mut report.passed, count_before(line, "passed"));
            add(&mut report.failed, count_before(line, "failed"));
        }
        if let Some(error) = rustc_error(lines, at) {
            report.broken.push(error);
        }
        at += 1;
    }
    // A run whose failures printed nothing of their own still names them in its list.
    if report.failures.is_empty() {
        report.failures = lines
            .iter()
            .filter_map(|l| l.strip_prefix("test ")?.strip_suffix(" ... FAILED"))
            .map(|name| Failure {
                name: name.to_owned(),
                place: None,
                message: Vec::new(),
            })
            .collect();
    }
    report
}

/// A test's block: its place from the panic, its message after it.
fn cargo_failure(name: &str, block: &[&str]) -> Failure {
    let mut place = None;
    let mut said = Vec::new();
    for (n, line) in block.iter().enumerate() {
        let Some(at) = line.find(" panicked at ") else {
            continue;
        };
        let rest = &line[at + " panicked at ".len()..];
        if let Some(spot) = rest.strip_suffix(':').filter(|spot| is_place(spot)) {
            // Since Rust 1.73: the place ends the line, the message follows.
            place = Some(spot.to_owned());
            said = block[n + 1..]
                .iter()
                .take_while(|l| !l.starts_with("note: ") && !l.starts_with("stack backtrace"))
                .copied()
                .collect();
        } else if let Some((text, spot)) = rest.rsplit_once(", ").filter(|(_, spot)| is_place(spot))
        {
            // Before: `panicked at 'message', src/lib.rs:6:5`.
            place = Some(spot.to_owned());
            said = vec![text.trim_matches('\'')];
        }
        break;
    }
    if place.is_none() {
        said = block.to_vec();
    }
    Failure {
        name: name.to_owned(),
        place,
        message: message(said),
    }
}

/// An error of rustc starting at `lines[at]` (`error[E0308]: …` then ` --> place`), with its code lines.
fn rustc_error(lines: &[&str], at: usize) -> Option<Failure> {
    let line = lines[at];
    let headline = line.strip_prefix("error")?;
    if !(headline.starts_with('[') || headline.starts_with(": ")) {
        return None;
    }
    let spot = lines.get(at + 1)?.trim_start().strip_prefix("--> ")?;
    // The code lines and their labels, up to another span's note; a gutter alone (`  |`) says nothing.
    let body = lines[at + 2..]
        .iter()
        .take_while(|l| {
            let t = l.trim_start();
            !t.is_empty()
                && !t.starts_with("note:")
                && !t.starts_with("--> ")
                && !t.starts_with("::: ")
        })
        .filter(|l| l.trim() != "|")
        .copied();
    Some(Failure {
        name: line.to_owned(),
        place: Some(spot.trim().to_owned()),
        message: message(body),
    })
}

// --- pytest --------------------------------------------------------------------------------------------------------

fn pytest(lines: &[&str]) -> Report {
    let mut report = Report::default();
    let mut section = "";
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        if let Some(title) = banner(line, '=') {
            section = if title == "FAILURES" || title == "ERRORS" {
                title
            } else {
                ""
            };
            if title.contains(" in ") {
                // The last line: `1 failed, 2 passed in 0.01s`.
                report.passed = count_before(title, "passed");
                let failed = count_before(title, "failed");
                let errors = count_before(title, "error").or(count_before(title, "errors"));
                report.failed = failed.or(errors.map(|_| 0));
            }
            at += 1;
            continue;
        }
        if let (Some(name), false) = (banner(line, '_'), section.is_empty()) {
            let end = (at + 1..lines.len())
                .find(|&n| banner(lines[n], '_').is_some() || banner(lines[n], '=').is_some())
                .unwrap_or(lines.len());
            let failure = pytest_failure(name, &lines[at + 1..end]);
            if section == "ERRORS" {
                report.broken.push(failure);
            } else {
                report.failures.push(failure);
            }
            at = end;
            continue;
        }
        at += 1;
    }
    if report.failures.is_empty() && report.broken.is_empty() {
        // Without its sections (`-q --tb=no`), the short summary still names each.
        for line in lines {
            if let Some(rest) = line.strip_prefix("FAILED ") {
                let (name, said) = rest.split_once(" - ").unwrap_or((rest, ""));
                report.failures.push(Failure {
                    name: name.to_owned(),
                    place: None,
                    message: message([said]),
                });
            }
        }
    }
    report
}

/// The title of a line like `===== FAILURES =====` drawn with `fill`.
fn banner(line: &str, fill: char) -> Option<&str> {
    // A long title leaves a single fill character on either side; a frame of fill alone (`_ _ _`) is no title.
    let edge = |s: &str| !s.is_empty() && s.chars().all(|c| c == fill);
    let (left, rest) = line.split_once(' ')?;
    let (title, right) = rest.rsplit_once(' ')?;
    let title = title.trim();
    let framed = !title.is_empty() && !title.chars().all(|c| c == fill || c == ' ');
    (edge(left) && edge(right) && framed).then_some(title)
}

/// A test's section: the `E` lines say what failed, the last `file:line: Error` line where.
fn pytest_failure(name: &str, block: &[&str]) -> Failure {
    let place = block.iter().rev().find_map(|line| {
        let (spot, kind) = line.split_once(": ")?;
        (is_place(spot) && !kind.is_empty()).then(|| spot.to_owned())
    });
    let errors: Vec<&str> = block
        .iter()
        .filter_map(|l| {
            l.strip_prefix('E')
                .filter(|rest| rest.starts_with(' ') || rest.is_empty())
        })
        .collect();
    let said = if errors.is_empty() {
        block
            .iter()
            .rev()
            .take(MESSAGE_LINES)
            .rev()
            .copied()
            .collect()
    } else {
        errors
    };
    Failure {
        name: name.to_owned(),
        place,
        message: message(said),
    }
}

// --- vitest and jest -----------------------------------------------------------------------------------------------

fn vitest(lines: &[&str]) -> Report {
    let mut report = Report::default();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at].trim_start();
        if let Some(rest) = line
            .strip_prefix("FAIL ")
            .map(str::trim_start)
            .filter(|_| lines[at].starts_with(' '))
        {
            // ` FAIL  src/a.test.js > suite > name`, or ` FAIL  src/a.test.js [ src/a.test.js ]` for the file.
            let end = (at + 1..lines.len())
                .find(|&n| lines[n].trim_start().starts_with("FAIL ") || lines[n].starts_with("⎯"))
                .unwrap_or(lines.len());
            let block = &lines[at + 1..end];
            let place = block.iter().find_map(|l| {
                let spot = l.trim_start().strip_prefix("❯ ")?;
                is_place(spot.trim()).then(|| spot.trim().to_owned())
            });
            let said = block
                .iter()
                .take_while(|l| !l.trim_start().starts_with("❯ "))
                .copied();
            let failure = Failure {
                name: rest.to_owned(),
                place,
                message: message(said),
            };
            if rest.ends_with(']') {
                report.broken.push(failure);
            } else {
                report.failures.push(failure);
            }
            at = end;
            continue;
        }
        if let Some(rest) = line.strip_prefix("Tests ") {
            report.passed = count_before(rest, "passed");
            report.failed = count_before(rest, "failed");
        }
        at += 1;
    }
    report
}

fn jest(lines: &[&str]) -> Report {
    let mut report = Report::default();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at].trim_start();
        // `● Console` (older jest) holds what a test logged, not a failure.
        if let Some(name) = line.strip_prefix("● ").filter(|name| *name != "Console") {
            let end = (at + 1..lines.len())
                .find(|&n| {
                    let next = lines[n].trim_start();
                    ["● ", "Test Suites:", "Tests:", "FAIL ", "PASS ", "console."]
                        .iter()
                        .any(|start| next.starts_with(start))
                })
                .unwrap_or(lines.len());
            let block = &lines[at + 1..end];
            // The first stack line in a file of the project: `at Object.toBe (calc.test.js:5:48)`.
            let place = block.iter().find_map(|l| {
                let rest = l.trim_start().strip_prefix("at ")?;
                let spot = rest
                    .rsplit_once('(')
                    .map_or(rest, |(_, s)| s)
                    .trim_end_matches(')');
                (is_place(spot) && !spot.contains("node_modules") && !spot.starts_with("node:"))
                    .then(|| spot.to_owned())
            });
            // What it said ends where the code frame (`  3 | …`, `> 5 | …`) or the stack begins.
            let said = block
                .iter()
                .take_while(|l| {
                    let t = l.trim_start();
                    !t.starts_with("at ") && !t.starts_with("> ") && !frame_line(t)
                })
                .copied();
            let failure = Failure {
                name: name.to_owned(),
                place,
                message: message(said),
            };
            if name == "Test suite failed to run" {
                report.broken.push(failure);
            } else {
                report.failures.push(failure);
            }
            at = end;
            continue;
        }
        if let Some(rest) = line.strip_prefix("Tests:") {
            report.passed = count_before(rest, "passed");
            report.failed = count_before(rest, "failed");
        }
        at += 1;
    }
    report
}

/// A line of a code frame: a number, then ` |`.
fn frame_line(line: &str) -> bool {
    line.split_once(" |")
        .is_some_and(|(number, _)| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

// --- go ------------------------------------------------------------------------------------------------------------

fn go(lines: &[&str]) -> Report {
    let mut report = Report::default();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        if let Some(rest) = line.trim_start().strip_prefix("--- FAIL: ") {
            let name = rest.split(" (").next().unwrap_or(rest);
            // Its lines, a panic and its stack included, end at the next test's or the package's line.
            let end = (at + 1..lines.len())
                .find(|&n| {
                    let next = lines[n];
                    next.trim_start().starts_with("--- ")
                        || next.trim_start().starts_with("=== ")
                        || ["FAIL", "ok ", "PASS", "# "]
                            .iter()
                            .any(|start| next.starts_with(start))
                })
                .unwrap_or(lines.len());
            let block = &lines[at + 1..end];
            if let Some(failure) = go_failure(name, block) {
                report.failures.push(failure);
            }
            at = end;
            continue;
        }
        // A build that failed: `./calc_test.go:5:2: undefined: x` under `# example.com/calc`.
        let spot_and_said = line
            .split_once(": ")
            .filter(|(spot, _)| spot.ends_with(".go") || is_place(spot));
        if let Some((spot, said)) =
            spot_and_said.filter(|(spot, _)| spot.contains(".go:") && !line.starts_with(' '))
        {
            report.broken.push(Failure {
                name: said.to_owned(),
                place: Some(spot.to_owned()),
                message: Vec::new(),
            });
        }
        at += 1;
    }
    report.failed = Some(report.failures.len() as u64).filter(|n| *n > 0);
    report
}

/// A failing test's lines: `file_test.go:13: message` or a panic. None for a parent whose failure is only its
/// subtests' (they come as their own `--- FAIL`).
fn go_failure(name: &str, block: &[&str]) -> Option<Failure> {
    if let Some(n) = block.iter().position(|l| l.starts_with("panic: ")) {
        // The place is the first frame in a test file of the project.
        let place = block[n..].iter().find_map(|l| {
            let spot = l.trim_start().split(' ').next()?;
            (l.starts_with('\t') && spot.contains("_test.go:")).then(|| spot.to_owned())
        });
        return Some(Failure {
            name: name.to_owned(),
            place,
            message: message([block[n]]),
        });
    }
    let own: Vec<&str> = block
        .iter()
        .take_while(|l| !l.trim_start().starts_with("--- "))
        .copied()
        .filter(|l| !l.trim().is_empty())
        .collect();
    let first = own.first()?;
    let (spot, said) = first
        .trim_start()
        .split_once(": ")
        .unwrap_or(("", first.trim_start()));
    let place = is_place(spot).then(|| spot.to_owned());
    let mut lines = vec![if place.is_some() {
        said
    } else {
        first.trim_start()
    }];
    lines.extend(own.iter().skip(1).copied());
    Some(Failure {
        name: name.to_owned(),
        place,
        message: message(lines),
    })
}

// --- swift ---------------------------------------------------------------------------------------------------------

fn swift(lines: &[&str]) -> Report {
    let mut report = Report::default();
    for (n, line) in lines.iter().enumerate() {
        // XCTest: `/path/CalcTests.swift:11: error: -[CalcTests.CalcXCTests testBad] : XCTAssertEqual failed: …`.
        if let Some((spot, rest)) = line.split_once(": error: -[") {
            if let Some((test, said)) = rest.split_once("] : ") {
                // `CalcTests.CalcXCTests testBad`: the class without its module, then the method.
                let (class, method) = test.split_once(' ').unwrap_or(("", test));
                let class = class.rsplit('.').next().unwrap_or(class);
                report.failures.push(Failure {
                    name: format!("{class}.{method}"),
                    place: Some(spot.to_owned()),
                    message: message([said]),
                });
            }
            continue;
        }
        // Swift Testing: `✘ Test addsWrong() recorded an issue at CalcTests.swift:6:26: Expectation failed: …`.
        if let Some(rest) = line.strip_prefix("✘ Test ") {
            if let Some((name, issue)) = rest.split_once(" recorded an issue at ") {
                let (spot, said) = issue.split_once(": ").unwrap_or((issue, ""));
                let mut said = vec![said];
                said.extend(
                    lines[n + 1..]
                        .iter()
                        .take_while(|l| l.starts_with('↳'))
                        .copied(),
                );
                report.failures.push(Failure {
                    name: name.to_owned(),
                    place: is_place(spot).then(|| spot.to_owned()),
                    message: message(said),
                });
            }
            continue;
        }
        // The compiler: `/path/CalcTests.swift:10:36: error: use of 'add' …`, at the start of its line.
        if let Some((spot, said)) = line.split_once(": error: ")
            && is_place(spot)
            && !line.starts_with(' ')
        {
            report.broken.push(Failure {
                name: said.to_owned(),
                place: Some(spot.to_owned()),
                message: Vec::new(),
            });
        }
    }
    report.failed = Some(report.failures.len() as u64).filter(|n| *n > 0);
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{path}: {err}"))
    }

    fn one(name: &str, place: Option<&str>, first: &str) -> impl Fn(&Failure) {
        let (name, place, first) = (name.to_owned(), place.map(str::to_owned), first.to_owned());
        move |failure: &Failure| {
            assert_eq!(failure.name, name);
            assert_eq!(failure.place, place, "{failure:?}");
            assert_eq!(
                failure.message.first().map(String::as_str).unwrap_or(""),
                first,
                "{failure:?}"
            );
        }
    }

    #[test]
    fn cargo_gives_the_panic_s_place_and_message() {
        let report = read(Runner::Cargo, &fixture("cargo-test-fail.txt"));
        assert_eq!(report.failures.len(), 1, "{report:?}");
        one(
            "tests::adds_wrong",
            Some("src/lib.rs:6:47"),
            "assertion `left == right` failed: two and two",
        )(&report.failures[0]);
        assert_eq!(
            report.failures[0].message,
            [
                "assertion `left == right` failed: two and two",
                "  left: 4",
                " right: 5"
            ]
        );
        assert!(
            report.broken.is_empty(),
            "a warning is no error: {:?}",
            report.broken
        );
        assert_eq!(
            (report.passed, report.failed, report.exit),
            (Some(3), Some(1), Some(101))
        );
    }

    #[test]
    fn cargo_counts_a_passing_run_and_finds_a_failed_build() {
        let ok = read(Runner::Cargo, &fixture("cargo-test-ok.txt"));
        assert_eq!(
            (ok.passed, ok.failed, ok.exit, ok.failures.len()),
            (Some(25), Some(0), None, 0)
        );

        let build = read(Runner::Cargo, &fixture("cargo-test-build-fail.txt"));
        assert!(build.failures.is_empty());
        assert_eq!(build.broken.len(), 1, "{build:?}");
        one(
            "error[E0308]: mismatched types",
            Some("src/lib.rs:7:35"),
            "7 |     fn adds() { assert_eq!(add(2, \"2\"), 4); }",
        )(&build.broken[0]);
        assert!(
            build.broken[0]
                .message
                .iter()
                .any(|l| l.contains("expected `i32`, found `&str`"))
        );
    }

    #[test]
    fn cargo_reads_the_older_panic_and_a_bare_list() {
        let older =
            "---- t::a stdout ----\nthread 't::a' panicked at 'boom', src/x.rs:3:9\n\nfailures:\n";
        one("t::a", Some("src/x.rs:3:9"), "boom")(&read(Runner::Cargo, older).failures[0]);
        let bare = read(Runner::Cargo, "test t::b ... FAILED\ntest t::c ... ok\n");
        assert_eq!(bare.failures.len(), 1);
        one("t::b", None, "")(&bare.failures[0]);
    }

    #[test]
    fn pytest_gives_the_assertion_and_its_line() {
        let report = read(Runner::Pytest, &fixture("pytest-fail.txt"));
        assert_eq!(report.failures.len(), 1, "{report:?}");
        one("test_bad", Some("test_x.py:4"), "assert 4 == 5")(&report.failures[0]);
        assert_eq!(
            report.failures[0].message,
            ["assert 4 == 5", " +  where 4 = add(2, 2)"]
        );
        assert_eq!(
            (report.passed, report.failed, report.exit),
            (Some(2), Some(1), Some(1))
        );
    }

    #[test]
    fn pytest_tells_a_collection_error_from_a_failure() {
        let text = "==== ERRORS ====\n____ ERROR collecting test_y.py ____\n\
                    E   ModuleNotFoundError: No module named 'nope'\ntest_y.py:1: in <module>\n\
                    ==== short test summary info ====\nERROR test_y.py\n==== 1 error in 0.05s ====\n";
        let report = read(Runner::Pytest, text);
        assert!(report.failures.is_empty());
        one(
            "ERROR collecting test_y.py",
            Some("test_y.py:1"),
            "ModuleNotFoundError: No module named 'nope'",
        )(&report.broken[0]);
        assert_eq!(report.failed, Some(0));
    }

    #[test]
    fn vitest_gives_each_failure_without_colours() {
        let report = read(Runner::Npm, &fixture("vitest-fail.txt"));
        assert_eq!(report.failures.len(), 2, "{report:?}");
        one(
            "src/calc.test.js > add > adds wrong",
            Some("src/calc.test.js:6:46"),
            "AssertionError: expected 4 to be 5 // Object.is equality",
        )(&report.failures[0]);
        one(
            "src/calc.test.js > throws",
            Some("src/calc.test.js:9:28"),
            "Error: boom",
        )(&report.failures[1]);
        assert!(
            report.failures[0]
                .message
                .iter()
                .all(|l| !l.contains("[32m")),
            "{report:?}"
        );
        assert_eq!((report.passed, report.failed), (Some(1), Some(2)));
    }

    #[test]
    fn jest_gives_each_failure_and_its_place_in_the_project() {
        let report = read(Runner::Npm, &fixture("jest-fail.txt"));
        assert_eq!(report.failures.len(), 2, "{report:?}");
        one(
            "add › adds wrong",
            Some("calc.test.js:5:48"),
            "expect(received).toBe(expected) // Object.is equality",
        )(&report.failures[0]);
        assert_eq!(
            report.failures[0].message.len(),
            4,
            "{:?}",
            report.failures[0].message
        );
        one("throws", Some("calc.test.js:8:30"), "boom")(&report.failures[1]);
        assert_eq!(
            (report.passed, report.failed, report.exit),
            (Some(1), Some(2), Some(1))
        );
    }

    #[test]
    fn jest_s_logged_lines_are_no_failure_and_vitest_counts_a_passing_run() {
        let report = read(Runner::Npm, &fixture("jest-console.txt"));
        let names: Vec<&str> = report.failures.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["adds wrong"], "{report:?}");
        assert_eq!((report.passed, report.failed), (Some(1), Some(1)));
        let older =
            "  ● Console\n\n    console.log\n      adding\n\nTests:       2 passed, 2 total\n";
        let report = read(Runner::Npm, older);
        assert!(report.failures.is_empty(), "{report:?}");
        assert_eq!(report.passed, Some(2));

        let ok = read(Runner::Npm, &fixture("vitest-ok.txt"));
        assert_eq!(
            (ok.passed, ok.failed, ok.exit, ok.failures.len()),
            (Some(2), None, None, 0)
        );
    }

    #[test]
    fn pytest_reads_a_long_title_framed_by_one_fill_character() {
        let id = format!("TestAVeryLongClassName.test_case[{}]", "x".repeat(70));
        let text = format!(
            "{fill} FAILURES {fill}\n_ {id} _\n\n    def test(): assert 1 == 2\nE   assert 1 == 2\n\ntest_x.py:9: \
             AssertionError\n_ _ _ _ _ _ _ _ _ _\n{fill} 1 failed in 0.01s {fill}\n",
            fill = "=".repeat(20)
        );
        let report = read(Runner::Pytest, &text);
        assert_eq!(report.failures.len(), 1, "{report:?}");
        one(&id, Some("test_x.py:9"), "assert 1 == 2")(&report.failures[0]);
    }

    #[test]
    fn go_gives_failures_subtests_and_a_panic() {
        let report = read(Runner::Go, &fixture("go-test-fail.txt"));
        let names: Vec<&str> = report.failures.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            ["TestAddWrong", "TestTable/case#01", "TestPanics"],
            "{report:?}"
        );
        one(
            "TestAddWrong",
            Some("calc_test.go:13"),
            "Add(2, 2) = 4, want 5",
        )(&report.failures[0]);
        one(
            "TestTable/case#01",
            Some("calc_test.go:21"),
            "Add(1, 2) = 3, want 4",
        )(&report.failures[1]);
        one(
            "TestPanics",
            Some("/work/calc/calc_test.go:29"),
            "panic: assignment to entry in nil map [recovered, repanicked]",
        )(&report.failures[2]);
        assert!(report.broken.is_empty(), "{:?}", report.broken);
        assert_eq!(report.failed, Some(3));
    }

    #[test]
    fn go_finds_a_failed_build() {
        let text = "# example.com/calc [example.com/calc.test]\n./calc_test.go:6:5: undefined: Sub\n\
                    FAIL\texample.com/calc [build failed]\nFAIL\n\n[exit code 1]";
        let report = read(Runner::Go, text);
        one("undefined: Sub", Some("./calc_test.go:6:5"), "")(&report.broken[0]);
        assert!(report.failures.is_empty());
    }

    #[test]
    fn swift_gives_xctest_and_swift_testing_failures_and_compiler_errors() {
        let report = read(Runner::Swift, &fixture("swift-test-fail.txt"));
        assert_eq!(report.failures.len(), 2, "{report:?}");
        one(
            "CalcXCTests.testBad",
            Some("/work/sw/Tests/CalcTests/CalcTests.swift:11"),
            "XCTAssertEqual failed: (\"3\") is not equal to (\"4\")",
        )(&report.failures[0]);
        one(
            "addsWrong()",
            Some("CalcTests.swift:6:26"),
            "Expectation failed: add(2, 2) == 5",
        )(&report.failures[1]);
        assert_eq!(report.failures[1].message.len(), 3);

        let build = read(Runner::Swift, &fixture("swift-compile-fail.txt"));
        assert!(build.failures.is_empty());
        assert_eq!(build.broken.len(), 2, "{build:?}");
        assert_eq!(
            build.broken[0].place.as_deref(),
            Some("/work/sw/Tests/CalcTests/CalcTests.swift:10:36")
        );
    }

    #[test]
    fn an_unknown_output_yields_nothing_and_its_exit_status() {
        let report = read(Runner::Cargo, "something went wrong\n\n[exit code 2]");
        assert_eq!(
            report,
            Report {
                exit: Some(2),
                ..Report::default()
            }
        );
    }

    #[test]
    fn colours_go_and_long_lines_are_cut() {
        assert_eq!(
            plain("\u{1b}[31m+ 4\u{1b}[39m, [x] x[1m] \u{1b}"),
            "+ 4, [x] x[1m] "
        );
        let long = "x".repeat(LINE_CHARS + 10);
        assert_eq!(kept(&long).chars().count(), LINE_CHARS + 1);
        assert_eq!(message(["", "  a", "    b", "", "", "c"]).len(), 4);
    }
}
