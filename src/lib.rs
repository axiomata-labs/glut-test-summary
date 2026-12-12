//! `test-summary`, a plugin for Glut: runs a project's tests through Glut — its gate, its sandbox, the owner's
//! word — and hands the model only what failed, each failure with its place, instead of the whole output.
//!
//! Rights: `tool` (it offers `run`), `files` (it lists the project's top to find the runner), `command` (it runs the
//! tests), `storage` (the owner's settings from its page). The model chooses a runner from a list and a filter of
//! plain characters; the command is the owner's or this plugin's default, never the model's.

pub mod kept;
pub mod runners;
pub mod summary;
pub mod told;

// What talks to Glut builds for WebAssembly alone; the rest is tested on the machine that builds it.
#[cfg(target_arch = "wasm32")]
mod plugin;
