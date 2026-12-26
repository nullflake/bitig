//! Paths and settings. Files hold `name = "value"` lines, a subset of TOML.

use std::path::{Path, PathBuf};

pub fn values(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(|line| {
        let (name, rest) = line.split_once('=')?;
        let (value, after) = rest.trim().strip_prefix('"')?.split_once('"')?;
        let after = after.trim();
        (after.is_empty() || after.starts_with('#')).then_some((name.trim(), value))
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub vault: PathBuf,
    /// Folders inside the vault, without slashes at the ends.
    pub notes: String,
    pub tasks: String,
    pub font: String,
}

impl Config {
    pub fn load() -> Self {
        let text = std::fs::read_to_string(config_dir().join("config.toml")).unwrap_or_default();
        Self::parse(&text, &home())
    }

    pub fn parse(text: &str, home: &Path) -> Self {
        let mut c = Config {
            vault: home.join("Documents/Obsidian"),
            notes: "Quick/Notes".into(),
            tasks: "Quick/Tasks".into(),
            font: String::new(),
        };
        for (name, value) in values(text) {
            // A folder has to stay inside the vault.
            let folder = || {
                let v = value.trim_matches('/');
                let safe =
                    !v.is_empty() && v.split('/').all(|p| !p.is_empty() && !p.starts_with('.'));
                safe.then(|| v.to_string())
            };
            match name {
                "vault" => {
                    c.vault = match value.strip_prefix("~/") {
                        Some(rest) => home.join(rest),
                        None => value.into(),
                    }
                }
                "notes" => c.notes = folder().unwrap_or(c.notes),
                "tasks" => c.tasks = folder().unwrap_or(c.tasks),
                "font" => c.font = value.into(),
                _ => {}
            }
        }
        c
    }

    /// "Quick/images" beside "Quick/Notes"; inside a folder that has no parent.
    pub fn images(&self) -> String {
        let parent = self
            .notes
            .rsplit_once('/')
            .map_or(self.notes.as_str(), |(p, _)| p);
        format!("{parent}/images")
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| "/".into(), PathBuf::from)
}

fn xdg(variable: &str, fallback: &str) -> PathBuf {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(fallback))
}

pub fn config_dir() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("bitig")
}

pub fn state_dir() -> PathBuf {
    xdg("XDG_STATE_HOME", ".local/state").join("bitig")
}

pub fn trash_dir() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("Trash")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings() {
        let home = Path::new("/home/me");
        let c = Config::parse("", home);
        assert_eq!(
            (c.vault.to_str(), c.images().as_str()),
            (Some("/home/me/Documents/Obsidian"), "Quick/images")
        );
        let c = Config::parse(
            "# my notes\nvault = \"~/Vault\"\nnotes=\"/Inbox/\" # here\ntasks = \"../out\"\nfont = \"Inter\"\nbad = 3\n",
            home,
        );
        assert_eq!(c.vault, Path::new("/home/me/Vault"));
        assert_eq!(
            (c.notes.as_str(), c.tasks.as_str(), c.font.as_str()),
            ("Inbox", "Quick/Tasks", "Inter")
        );
        assert_eq!(c.images(), "Inbox/images");
        assert_eq!(
            Config::parse("vault = \"/data/v\"", home).vault,
            Path::new("/data/v")
        );
    }
}
