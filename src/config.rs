//! Paths and settings. Files hold `name = "value"` lines, a subset of TOML.

use crate::store;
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
    pub font: String,
    /// Whether saving is confirmed with a notification.
    pub notify: bool,
}

/// Files outside the vault.
#[derive(Clone, Debug)]
pub struct Places {
    /// Written by hand.
    pub config: PathBuf,
    /// Written by the settings in the box; counts more than the other one.
    pub settings: PathBuf,
    pub state: PathBuf,
    /// Where Obsidian lists its vaults.
    pub vaults: PathBuf,
    pub home: PathBuf,
}

impl Places {
    pub fn find() -> Self {
        let home = home();
        let vaults = xdg("XDG_CONFIG_HOME", ".config").join("obsidian/obsidian.json");
        let flatpak = home.join(".var/app/md.obsidian.Obsidian/config/obsidian/obsidian.json");
        Places {
            config: config_dir().join("config.toml"),
            settings: config_dir().join("settings"),
            state: xdg("XDG_STATE_HOME", ".local/state").join("bitig"),
            vaults: if vaults.exists() || !flatpak.exists() {
                vaults
            } else {
                flatpak
            },
            home,
        }
    }
}

impl Config {
    pub fn load(places: &Places) -> Self {
        let mut c = Config {
            vault: places.home.join("Documents/Obsidian"),
            font: String::new(),
            notify: true,
        };
        for file in [&places.config, &places.settings] {
            c.read(
                &std::fs::read_to_string(file).unwrap_or_default(),
                &places.home,
            );
        }
        c
    }

    fn read(&mut self, text: &str, home: &Path) {
        for (name, value) in values(text) {
            match name {
                "vault" => {
                    self.vault = match value.strip_prefix("~/") {
                        Some(rest) => home.join(rest),
                        None => value.into(),
                    }
                }
                "font" => self.font = value.into(),
                "notification" => match value {
                    "on" => self.notify = true,
                    "off" => self.notify = false,
                    _ => {}
                },
                _ => {}
            }
        }
    }
}

/// Changes one setting and leaves the other lines as they are.
pub fn remember(path: &Path, name: &str, value: &str) -> Result<(), String> {
    if value.contains(['"', '\n']) {
        return Err("the name has a character that settings cannot hold".into());
    }
    let old = store::read(path)?;
    let mut text: String = old
        .lines()
        .filter(|line| {
            line.split_once('=')
                .is_none_or(|(known, _)| known.trim() != name)
        })
        .map(|line| format!("{line}\n"))
        .collect();
    text.push_str(&format!("{name} = \"{value}\"\n"));
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new("/")));
    store::write(path, &text)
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

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::store::tests::Temp;
    use std::fs;

    pub fn places(dir: &Path) -> Places {
        Places {
            config: dir.join("config/config.toml"),
            settings: dir.join("config/settings"),
            state: dir.join("state"),
            vaults: dir.join("obsidian.json"),
            home: dir.into(),
        }
    }

    #[test]
    fn settings() {
        let t = Temp::new();
        let p = places(&t.0);
        let c = Config::load(&p);
        assert_eq!(c.vault, t.0.join("Documents/Obsidian"));
        assert!(c.notify);
        fs::create_dir(t.0.join("config")).unwrap();
        fs::write(
            &p.config,
            "# mine\nvault = \"~/Vault\"\nnotes = \"Old\"\nfont=\"Inter\" # here\nnotification = \"off\"\nbad = 3\n",
        )
        .unwrap();
        let c = Config::load(&p);
        assert_eq!((c.vault, c.font.as_str()), (t.0.join("Vault"), "Inter"));
        assert!(!c.notify);
    }

    #[test]
    fn choices_count_more_than_the_file() {
        let t = Temp::new();
        let p = places(&t.0);
        fs::create_dir(t.0.join("config")).unwrap();
        fs::write(&p.config, "vault = \"/a\"\nfont = \"Inter\"\n").unwrap();
        for (name, value) in [
            ("vault", "/b"),
            ("notification", "on"),
            ("vault", "/data/v"),
            ("notification", "off"),
        ] {
            remember(&p.settings, name, value).unwrap();
        }
        assert_eq!(
            fs::read_to_string(&p.settings).unwrap(),
            "vault = \"/data/v\"\nnotification = \"off\"\n"
        );
        let c = Config::load(&p);
        assert_eq!(c.vault, Path::new("/data/v"));
        assert_eq!((c.font.as_str(), c.notify), ("Inter", false));
        assert!(remember(&p.settings, "vault", "a\"b").is_err());
        assert_eq!(
            fs::read_to_string(&p.config).unwrap(),
            "vault = \"/a\"\nfont = \"Inter\"\n"
        );
    }
}
