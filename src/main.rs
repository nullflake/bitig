//! A small box for writing notes and tasks into an Obsidian vault.

mod app;
mod clock;
mod commands;
mod config;
mod draw;
mod editor;
mod field;
mod icons;
mod input;
mod instance;
mod merge;
mod rules;
mod shm;
mod store;
mod theme;
mod view;
mod window;

use std::process::ExitCode;

const HELP: &str = "\
Usage: bitig

Opens the box. Run it again to close it.
Settings are read from ~/.config/bitig/config.toml.

  --help      Show this text
  --version   Show the version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        [] => window::run(),
        ["--notify", title, body, path] => {
            commands::notify_and_wait(title, body, path.as_ref());
            Ok(())
        }
        ["--help" | "-h"] => {
            println!("{HELP}");
            Ok(())
        }
        ["--version" | "-V"] => {
            println!("bitig {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => Err(format!("unknown arguments\n\n{HELP}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bitig: {e}");
            ExitCode::FAILURE
        }
    }
}
