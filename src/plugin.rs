//! The plugin as Glut sees it: the tool, its run, and the page.

wit_bindgen::generate!({ path: "wit", world: "glut", generate_all });

use crate::kept::{self, Refused, Settings};
use crate::runners::{self, Runner};
use crate::{summary, told};
use axiomata::plugin::ui::{Action, Block, Button, Event, Field, Node, Page};
use axiomata::plugin::{log, settings, storage};
use exports::axiomata::plugin::page;
use exports::glut::plugin::hooks::{self, Tool};
use glut::plugin::{command, files};

/// The tool's name; Glut shows it to the model as `plugin__test-summary__run`.
const TOOL: &str = "run";

/// What the model reads about the tool: at most 500 characters.
const DESCRIPTION: &str = "Runs the project's tests and returns only what failed: each failing test with its file and \
line and the first lines of its message, or the errors that stopped the build, with the counts. The runner is found \
from the project's files unless `runner` names one; `filter` narrows the run to matching tests. Use it instead of \
running the tests through bash when the failures are what matters.";

struct Plugin;

/// The owner's settings, or the defaults where none are kept or storage is not granted.
fn settings_kept() -> Settings {
    storage::get(kept::KEY)
        .ok()
        .flatten()
        .map(|bytes| Settings::parse(&String::from_utf8_lossy(&bytes)))
        .unwrap_or_default()
}

/// The string argument `key` of the call's JSON object, if given.
fn argument<'a>(arguments: &'a serde_json::Value, key: &str) -> Result<Option<&'a str>, String> {
    match arguments.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(text)) if text.is_empty() => Ok(None),
        Some(serde_json::Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("{key} is a string")),
    }
}

/// One run of the tool.
fn run(arguments: &str) -> Result<String, String> {
    let arguments: serde_json::Value = serde_json::from_str(arguments)
        .map_err(|_| "the arguments are a JSON object".to_owned())?;
    // The top folder's names choose the runner where the model named none; a named one needs them only for its usual
    // command (npm's lock file), so a folder too large to list does not keep it from running.
    let listed = files::names(".");
    let (runner, others) = match argument(&arguments, "runner")? {
        Some(name) => {
            let runner = Runner::named(name)
                .ok_or_else(|| format!("no runner {name}: one of cargo, pytest, npm, go, swift"))?;
            (runner, Vec::new())
        }
        None => {
            let names = listed
                .as_ref()
                .map_err(|why| format!("the project's files could not be listed: {why}"))?;
            let found = runners::found(names);
            let runner = *found.first().ok_or(
                "no test runner was found at the project's top (Cargo.toml, go.mod, Package.swift, package.json, \
                 pyproject.toml …): name one in `runner`",
            )?;
            let others = found[1..].iter().map(|r| r.name()).collect();
            (runner, others)
        }
    };
    let settings = settings_kept();
    let base = settings
        .command(runner)
        .unwrap_or_else(|| runner.default_command(listed.as_deref().unwrap_or_default()));
    let line = match argument(&arguments, "filter")? {
        Some(filter) => runner.filtered(base, runners::check_filter(filter)?),
        None => base.to_owned(),
    };
    let output = match command::run(&line, Some(settings.seconds)) {
        Ok(output) => output,
        // A run whose tests failed still ran: Glut noted its exit status on the last line. Anything else did not run
        // to its end (the gate or the owner refused it, its time ran out) — whatever counts its output printed.
        Err(output) if summary::ended_with(&output).is_some() => output,
        Err(why) => return Err(told::unfinished(&line, &why)),
    };
    let report = summary::read(runner, &output);
    Ok(told::told(
        &line,
        &output,
        &report,
        settings.most as usize,
        &others,
    ))
}

impl hooks::Guest for Plugin {
    fn tools() -> Vec<Tool> {
        let runners: Vec<String> = runners::ALL
            .iter()
            .map(|r| format!("\"{}\"", r.name()))
            .collect();
        vec![Tool {
            name: TOOL.into(),
            description: DESCRIPTION.into(),
            parameters: format!(
                "{{\"type\":\"object\",\"properties\":{{\
                 \"runner\":{{\"type\":\"string\",\"enum\":[{}],\"description\":\"Which tests to run; found from \
                 the project's files when left out.\"}},\
                 \"filter\":{{\"type\":\"string\",\"description\":\"Only tests whose name or path matches: letters, \
                 digits and _ : . / - [ ] only.\"}}}}}}",
                runners.join(",")
            ),
        }]
    }

    fn call_tool(name: String, arguments: String) -> Result<String, String> {
        if name != TOOL {
            return Err(format!("no tool {name}"));
        }
        run(&arguments)
    }
}

/// The page's words, in German or English.
struct Words {
    title: &'static str,
    what: &'static str,
    commands: &'static str,
    empty: &'static str,
    limits: &'static str,
    most: &'static str,
    seconds: &'static str,
    keep: &'static str,
    defaults: &'static str,
    kept: &'static str,
    /// What was refused, for the field labelled `{label}`.
    refused: fn(&str, Refused) -> String,
}

fn words() -> Words {
    if settings::language().starts_with("de") {
        Words {
            title: "Testzusammenfassung",
            what: "Lässt das Modell die Tests des Projekts über Glut laufen und gibt ihm nur, was \
                   fehlschlug — jeden Fehler mit Datei und Zeile. Den Befehl fragt Glut wie jeden anderen; das \
                   Modell wählt nur den Testläufer und einen Filter.",
            commands: "Befehle",
            empty: "Leer: der übliche Befehl (npm, pnpm oder yarn und uv oder python3 nach den Lock-Dateien des \
                    Projekts).",
            limits: "Grenzen",
            most: "Höchstens so viele Fehler zeigen",
            seconds: "Zeitgrenze in Sekunden (höchstens 600)",
            keep: "Behalten",
            defaults: "Zurück auf Standard",
            kept: "Behalten.",
            refused: |label, why| match why {
                Refused::Command => format!(
                    "{label}: eine Zeile mit höchstens {} Zeichen",
                    kept::MAX_COMMAND
                ),
                Refused::Number { most } => format!("{label}: eine Zahl von 1 bis {most}"),
                Refused::Unknown => format!("{label}: unbekannt"),
            },
        }
    } else {
        Words {
            title: "Test summary",
            what: "Lets the model run the project's tests through Glut and hands it only what failed — each failure \
                   with its file and line. Glut asks about the command as about any other; the model only picks the \
                   runner and a filter.",
            commands: "Commands",
            empty: "Empty: the usual command (npm, pnpm or yarn, and uv or python3, as the project's lock files say).",
            limits: "Limits",
            most: "Show at most this many failures",
            seconds: "Time limit in seconds (at most 600)",
            keep: "Keep",
            defaults: "Back to the defaults",
            kept: "Kept.",
            refused: |label, why| match why {
                Refused::Command => format!(
                    "{label}: one line of at most {} characters",
                    kept::MAX_COMMAND
                ),
                Refused::Number { most } => format!("{label}: a number from 1 to {most}"),
                Refused::Unknown => format!("{label}: unknown"),
            },
        }
    }
}

/// The page with `said` (what the last action did) at its end.
fn page_with(said: Option<&str>) -> Page {
    let words = words();
    let settings = settings_kept();
    let mut nodes = Vec::new();
    let mut add = |parent: Option<u32>, block: Block| -> u32 {
        nodes.push(Node { parent, block });
        (nodes.len() - 1) as u32
    };
    let field = |id: &str, label: &str, value: String, placeholder: &str| {
        Block::Field(Field {
            id: id.into(),
            label: label.into(),
            value,
            placeholder: placeholder.into(),
        })
    };
    let top = add(None, Block::Card(words.title.into()));
    add(Some(top), Block::Text(words.what.into()));
    let commands = add(None, Block::Card(words.commands.into()));
    for (runner, command) in runners::ALL.iter().zip(&settings.commands) {
        add(
            Some(commands),
            field(
                runner.name(),
                runner.name(),
                command.clone(),
                runner.default_command(&[]),
            ),
        );
    }
    add(Some(commands), Block::Note(words.empty.into()));
    let limits = add(None, Block::Card(words.limits.into()));
    add(
        Some(limits),
        field(
            "most",
            words.most,
            settings.most.to_string(),
            &kept::MOST.to_string(),
        ),
    );
    add(
        Some(limits),
        field(
            "seconds",
            words.seconds,
            settings.seconds.to_string(),
            &kept::SECONDS.to_string(),
        ),
    );
    let row = add(None, Block::Row);
    add(
        Some(row),
        Block::Button(Button {
            id: "keep".into(),
            label: words.keep.into(),
            primary: true,
        }),
    );
    add(
        Some(row),
        Block::Button(Button {
            id: "defaults".into(),
            label: words.defaults.into(),
            primary: false,
        }),
    );
    if let Some(said) = said {
        add(None, Block::Note(said.into()));
    }
    Page { nodes }
}

/// Keeps `settings`; why not, where storage refused.
fn keep(settings: &Settings) -> Result<(), String> {
    storage::set(kept::KEY, settings.text().as_bytes()).inspect_err(|why| {
        log::log(log::Level::Error, &format!("settings not kept: {why}"));
    })
}

impl page::Guest for Plugin {
    fn show() -> Page {
        page_with(None)
    }

    fn handle(event: Event) -> Page {
        let said = match &event.action {
            Action::Clicked(id) if id == "keep" => {
                let words = words();
                let mut settings = settings_kept();
                let set: Result<(), String> = event.fields.iter().try_for_each(|(id, value)| {
                    let label = match id.as_str() {
                        "most" => words.most,
                        "seconds" => words.seconds,
                        runner => runner,
                    };
                    settings
                        .set(id, value)
                        .map_err(|why| (words.refused)(label, why))
                });
                Some(
                    set.and_then(|()| keep(&settings))
                        .map(|()| words.kept.to_owned()),
                )
            }
            Action::Clicked(id) if id == "defaults" => {
                Some(keep(&Settings::default()).map(|()| words().kept.to_owned()))
            }
            _ => None,
        };
        match said {
            Some(Ok(said) | Err(said)) => page_with(Some(&said)),
            None => page_with(None),
        }
    }
}

export!(Plugin);
