# test-summary

A plugin for [Glut](https://glut-ai.com): it runs a project's tests through Glut and hands the model only what
failed — each failing test with its file and line and the first lines of its message, or the errors that stopped the
build, with the counts. The whole output stays out of the conversation.

```
`cargo test --workspace --no-fail-fast`: 1 failed, 41 passed (exit code 101).

Failing tests:
1. tests::adds_wrong — src/lib.rs:9:23
   assertion `left == right` failed: two and two
     left: 4
    right: 5
```

It reads cargo, pytest, npm (vitest and jest), go and swift (XCTest and Swift Testing). Where it recognises no
failure in an output, it shows the output's last lines instead.

## Install

```sh
glut plugin add axiomata-labs/glut-test-summary
```

Glut shows what it is and the rights it asks for first:

| Right | What for |
|---|---|
| `tool` | it offers the model one tool, `run` |
| `files` | it lists the project's top folder to find the runner (`Cargo.toml`, `pyproject.toml`, …) |
| `command` | it runs the tests |
| `storage` | it keeps the settings of its page |

## What runs

The model chooses a runner (`cargo`, `pytest`, `npm`, `go`, `swift`), or leaves it to the project's files, and may
pass a filter of letters, digits and `_ : . / - [ ]`. The command is never the model's: it is the one you set on the
plugin's page, or the usual one — `cargo test --workspace --no-fail-fast`, `go test ./...`, `swift test`, `npm test`
(`pnpm` or `yarn` by the lock file), `uv run pytest` or `python3 -m pytest`.

Glut judges that command as it judges the model's own: in its sandbox, and asking you where your mode asks. Its card
names the plugin. "Always" there is an allowance for this plugin alone; it never lets the model's own commands
through, and it ends when the plugin's code changes.

## Its page

In Glut's Plugins tab (⌃X P), the plugin's page sets the command for each runner, how many failures are shown (20)
and the time limit of a run in seconds (600, Glut's longest for one command).

## Build

```sh
cargo test                       # the readers, against real outputs in tests/fixtures
scripts/release.sh 0.1.0         # dist/plugin.wasm and dist/plugin.json (needs wasm32-wasip2 and jq)
glut plugin add ./dist           # try it from the folder
```

A tag `v0.1.0` publishes a release with both files (`.github/workflows/release.yml`). The interface in `wit/` is
written by `glut plugin wit wit`.

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
