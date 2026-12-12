//! What the owner set on the plugin's page: a command per runner, how many failures are shown, the time limit. Kept
//! in the plugin's storage as lines `key=value`; the model never writes them (only the page does).

use crate::runners::{self, Runner};

/// The storage key.
pub const KEY: &str = "settings";
/// The failures shown where the owner set nothing.
pub const MOST: u32 = 20;
/// The most failures the owner may ask for.
pub const MOST_ALLOWED: u32 = 200;
/// The time limit where the owner set nothing — Glut's own longest for one command.
pub const SECONDS: u32 = 600;
/// The longest command kept.
pub const MAX_COMMAND: usize = 1000;

/// Why the page's value for a setting was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// A command that is not one line of at most [`MAX_COMMAND`] characters.
    Command,
    /// A number outside 1 to `most`.
    Number { most: u32 },
    /// A key the page never shows.
    Unknown,
}

/// The owner's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// The command per runner, in [`runners::ALL`]'s order; empty for the default.
    pub commands: [String; 5],
    pub most: u32,
    pub seconds: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            commands: Default::default(),
            most: MOST,
            seconds: SECONDS,
        }
    }
}

impl Settings {
    /// The owner's command for `runner`, if set.
    pub fn command(&self, runner: Runner) -> Option<&str> {
        let at = runners::ALL.iter().position(|r| *r == runner)?;
        Some(self.commands[at].as_str()).filter(|c| !c.is_empty())
    }

    /// Reads them from the stored text; what does not parse keeps its default.
    pub fn parse(text: &str) -> Settings {
        let mut settings = Settings::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            settings.set(key, value).ok();
        }
        settings
    }

    /// Sets `key` (a runner's name, `most` or `seconds`) from the page's `value`: an empty one means the default.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), Refused> {
        let value = value.trim();
        if let Some(at) = runners::ALL.iter().position(|r| r.name() == key) {
            if value.len() > MAX_COMMAND || value.contains(['\n', '\r']) {
                return Err(Refused::Command);
            }
            self.commands[at] = value.to_owned();
            return Ok(());
        }
        let number = |default: u32, most: u32| -> Result<u32, Refused> {
            if value.is_empty() {
                return Ok(default);
            }
            value
                .parse()
                .ok()
                .filter(|n| (1..=most).contains(n))
                .ok_or(Refused::Number { most })
        };
        match key {
            "most" => self.most = number(MOST, MOST_ALLOWED)?,
            "seconds" => self.seconds = number(SECONDS, SECONDS)?,
            _ => return Err(Refused::Unknown),
        }
        Ok(())
    }

    /// The text kept in storage.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for (runner, command) in runners::ALL.iter().zip(&self.commands) {
            text.push_str(&format!("{}={command}\n", runner.name()));
        }
        text.push_str(&format!("most={}\nseconds={}\n", self.most, self.seconds));
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_go_through_their_text_and_refuse_what_does_not_fit() {
        let mut settings = Settings::default();
        settings.set("cargo", " cargo nextest run ").unwrap();
        settings.set("most", "5").unwrap();
        settings.set("seconds", "").unwrap();
        assert_eq!(Settings::parse(&settings.text()), settings);
        assert_eq!(settings.command(Runner::Cargo), Some("cargo nextest run"));
        assert_eq!(settings.command(Runner::Go), None);
        assert_eq!(settings.seconds, SECONDS);

        assert_eq!(
            settings.set("most", "0"),
            Err(Refused::Number { most: MOST_ALLOWED })
        );
        assert!(settings.set("seconds", "601").is_err());
        assert!(settings.set("npm", "npm test\nrm -rf x").is_err());
        assert!(settings.set("npm", &"x".repeat(MAX_COMMAND + 1)).is_err());
        assert_eq!(settings.set("make", "make test"), Err(Refused::Unknown));
        assert_eq!(
            Settings::parse("most=many\nnothing\nseconds=30"),
            Settings {
                seconds: 30,
                ..Settings::default()
            }
        );
    }
}
