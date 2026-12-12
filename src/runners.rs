//! Which test runner a project uses, the command that runs it, and how a test filter is added to that command.
//!
//! The model picks only a runner from this list and a filter of plain characters: the command itself is the
//! owner's (on the plugin's page) or this plugin's default, so an allowance the owner gives this plugin's command
//! covers what the owner saw, never a command the model wrote.

/// A test runner this plugin reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runner {
    Cargo,
    Pytest,
    Npm,
    Go,
    Swift,
}

/// Every runner, in the order a project's files are looked at.
pub const ALL: [Runner; 5] = [
    Runner::Cargo,
    Runner::Go,
    Runner::Swift,
    Runner::Npm,
    Runner::Pytest,
];

/// The longest filter taken.
pub const MAX_FILTER: usize = 200;

impl Runner {
    /// Its name, as the tool's argument and the page say it.
    pub fn name(self) -> &'static str {
        match self {
            Runner::Cargo => "cargo",
            Runner::Pytest => "pytest",
            Runner::Npm => "npm",
            Runner::Go => "go",
            Runner::Swift => "swift",
        }
    }

    /// The runner named `name`.
    pub fn named(name: &str) -> Option<Runner> {
        ALL.into_iter().find(|runner| runner.name() == name)
    }

    /// Whether the files at a project's top (`names`, a folder's ending in `/`) say it uses this runner.
    fn found_in(self, names: &[String]) -> bool {
        let has = |name: &str| names.iter().any(|n| n == name);
        match self {
            Runner::Cargo => has("Cargo.toml"),
            Runner::Go => has("go.mod"),
            Runner::Swift => has("Package.swift"),
            Runner::Npm => has("package.json"),
            Runner::Pytest => [
                "pyproject.toml",
                "pytest.ini",
                "setup.py",
                "setup.cfg",
                "tox.ini",
                "conftest.py",
            ]
            .into_iter()
            .any(has),
        }
    }

    /// The command where the owner set none, chosen by the project's files: its package manager's.
    pub fn default_command(self, names: &[String]) -> &'static str {
        let has = |name: &str| names.iter().any(|n| n == name);
        match self {
            // Every test binary runs, not only those before the first that fails.
            Runner::Cargo => "cargo test --workspace --no-fail-fast",
            Runner::Go => "go test ./...",
            Runner::Swift => "swift test",
            Runner::Npm if has("pnpm-lock.yaml") => "pnpm test",
            Runner::Npm if has("yarn.lock") => "yarn test",
            Runner::Npm => "npm test",
            Runner::Pytest if has("uv.lock") => "uv run pytest",
            Runner::Pytest => "python3 -m pytest",
        }
    }

    /// `command` narrowed to the tests `filter` names, in the runner's own way; `filter` must have passed
    /// [`check_filter`].
    pub fn filtered(self, command: &str, filter: &str) -> String {
        let quoted = format!("'{filter}'");
        match self {
            Runner::Cargo => format!("{command} {quoted}"),
            // A path or a node id is named as it is; anything else is a keyword.
            Runner::Pytest
                if filter.contains("::") || filter.contains('/') || filter.ends_with(".py") =>
            {
                format!("{command} {quoted}")
            }
            Runner::Pytest => format!("{command} -k {quoted}"),
            // vitest and jest read a word as a file's pattern; a test's name goes after `-t`.
            Runner::Npm if filter.contains('/') || looks_like_file(filter) => {
                format!("{command} -- {quoted}")
            }
            Runner::Npm => format!("{command} -- -t {quoted}"),
            Runner::Go => format!("{command} -run {quoted}"),
            Runner::Swift => format!("{command} --filter {quoted}"),
        }
    }
}

/// Whether `filter` ends like a source file's name (`calc.test.js`).
fn looks_like_file(filter: &str) -> bool {
    filter.rsplit_once('.').is_some_and(|(_, ending)| {
        ["js", "ts", "jsx", "tsx", "mjs", "cjs", "mts", "cts", "py"].contains(&ending)
    })
}

/// The runners a project's top-level `names` point to, in [`ALL`]'s order.
pub fn found(names: &[String]) -> Vec<Runner> {
    ALL.into_iter()
        .filter(|runner| runner.found_in(names))
        .collect()
}

/// Takes a filter only of letters, digits and `_ : . / - [ ]`, not starting with `-` or `/`, without `..`, not longer
/// than [`MAX_FILTER`]: it goes into a command line, quoted, and must be neither an option nor anything a shell reads.
pub fn check_filter(filter: &str) -> Result<&str, String> {
    // `[` and `]` name a parametrized case (`test_a[1-2]`); inside single quotes no shell reads them.
    let allowed =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.' | '/' | '-' | '[' | ']');
    if filter.is_empty() || filter.len() > MAX_FILTER {
        Err(format!("a filter has 1 to {MAX_FILTER} characters"))
    } else if filter.starts_with('-') {
        Err("a filter may not start with -".to_owned())
    } else if filter.starts_with('/') || filter.contains("..") {
        Err("a filter names nothing outside the project".to_owned())
    } else if !filter.chars().all(allowed) {
        Err("a filter has only letters, digits and _ : . / - [ ]".to_owned())
    } else {
        Ok(filter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn a_project_s_files_name_its_runners_and_their_commands() {
        let rust_site = names(&["Cargo.toml", "src/", "package.json", "pnpm-lock.yaml"]);
        assert_eq!(found(&rust_site), [Runner::Cargo, Runner::Npm]);
        assert_eq!(Runner::Npm.default_command(&rust_site), "pnpm test");
        let python = names(&["pyproject.toml", "uv.lock"]);
        assert_eq!(found(&python), [Runner::Pytest]);
        assert_eq!(Runner::Pytest.default_command(&python), "uv run pytest");
        assert_eq!(
            Runner::Pytest.default_command(&names(&["setup.py"])),
            "python3 -m pytest"
        );
        assert!(
            found(&names(&["README.md", "Cargo.toml/"])).is_empty(),
            "a folder is no manifest"
        );
        for runner in ALL {
            assert_eq!(Runner::named(runner.name()), Some(runner));
        }
        assert_eq!(Runner::named("make"), None);
    }

    #[test]
    fn a_filter_is_added_quoted_in_each_runner_s_way() {
        assert_eq!(
            Runner::Cargo.filtered("cargo test", "tests::adds"),
            "cargo test 'tests::adds'"
        );
        assert_eq!(
            Runner::Pytest.filtered("uv run pytest", "adds"),
            "uv run pytest -k 'adds'"
        );
        assert_eq!(
            Runner::Pytest.filtered("uv run pytest", "tests/test_x.py::test_bad"),
            "uv run pytest 'tests/test_x.py::test_bad'"
        );
        assert_eq!(
            Runner::Npm.filtered("npm test", "adds"),
            "npm test -- -t 'adds'"
        );
        assert_eq!(
            Runner::Go.filtered("go test ./...", "TestAdd"),
            "go test ./... -run 'TestAdd'"
        );
        assert_eq!(
            Runner::Swift.filtered("swift test", "CalcTests"),
            "swift test --filter 'CalcTests'"
        );
    }

    #[test]
    fn a_filter_is_never_an_option_or_shell_text() {
        for bad in [
            "",
            "-x",
            "--config=x",
            "a b",
            "a'b",
            "a;b",
            "$(x)",
            "a`b`",
            "a\nb",
            "a|b",
            "ä",
        ] {
            assert!(check_filter(bad).is_err(), "{bad:?}");
        }
        assert!(check_filter(&"a".repeat(MAX_FILTER + 1)).is_err());
        for good in [
            "test_x.py::test_a[1-2]",
            "tests::adds_wrong",
            "TestTable/case",
            "src/calc.test.js",
            "a-b.c",
        ] {
            assert_eq!(check_filter(good), Ok(good));
        }
    }
}
