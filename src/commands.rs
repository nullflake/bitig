//! Other programs: taking a screenshot, opening links and notifications.

use crate::store;
use std::io::ErrorKind;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn run(program: &str, args: &[&str]) -> Result<Output, String> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            ErrorKind::NotFound => format!("{program} is not installed"),
            _ => format!("{program}: {e}"),
        })
}

/// Lets the user pick a part of the screen. None when they changed their mind.
pub fn screenshot() -> Result<Option<Vec<u8>>, String> {
    let area = run("slurp", &[])?;
    if area.status.code() == Some(1) {
        return Ok(None);
    }
    if !area.status.success() {
        return Err("Could not select an area".into());
    }
    let area = String::from_utf8_lossy(&area.stdout);
    let picture = run("grim", &["-g", area.trim(), "-"])?;
    if !picture.status.success() || picture.stdout.is_empty() {
        return Err("Could not take the screenshot".into());
    }
    Ok(Some(picture.stdout))
}

/// Starts something that outlives this program.
fn detach(command: &mut Command) {
    let started = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    if let Ok(mut child) = started {
        std::thread::spawn(move || child.wait());
    }
}

pub fn open_in_obsidian(path: &Path) {
    let link = format!(
        "obsidian://open?path={}",
        store::encode(&path.to_string_lossy())
    );
    detach(Command::new("xdg-open").arg(link));
}

/// A notification has to be waited for to know whether its button was used,
/// so a copy of this program does that.
pub fn notify(title: &str, body: &str, path: &Path) {
    if let Ok(program) = std::env::current_exe() {
        detach(
            Command::new(program)
                .arg("--notify")
                .args([title, body])
                .arg(path),
        );
    }
}

pub fn notify_and_wait(title: &str, body: &str, path: &Path) {
    let body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let args = [
        "--app-name=Bitig",
        "--icon=bitig",
        "--hint=string:desktop-entry:bitig",
        "--action=open=Open in Obsidian",
        "--",
        title,
        &body,
    ];
    let Ok(answer) = run("notify-send", &args) else {
        return;
    };
    if String::from_utf8_lossy(&answer.stdout).trim() == "open" {
        open_in_obsidian(path);
        // Give the detached program time to start before this one ends.
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}
