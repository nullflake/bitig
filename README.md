# Bitig

Bitig is a small box that opens over your desktop, takes a note or a task, and puts it into your [Obsidian](https://obsidian.md) vault. Obsidian does not have to be running. Notes and tasks are plain Markdown files.

![Bitig with a task being typed above the list of tasks](assets/screenshot.png)

## Features

- **Write and go:** `Ctrl+Enter` saves and closes the box. If you only close it, your unfinished text is there the next time
- **Tasks:** start a line with `+`, and end it with a day if you like: `+ pay the bill tomorrow`
- **Notes and tasks at hand:** open, finish or delete them in the box. An open one saves itself, and deleted ones go to the trash
- **Pictures:** paste one with `Ctrl+V`, or select a part of the screen
- **Together with Obsidian:** changes made in both places at once are merged. If they do not fit together, you keep both versions
- **Light:** a single program that draws itself, without a toolkit. It only runs while the box is open, or while other programs may still paste what you copied in it

## Before you rely on it

- **Only Wayland:** the box needs a compositor with the layer shell protocol, such as Sway, Hyprland or niri. Elsewhere, as on GNOME, it opens as a normal window, and screenshots may not work.
- **Dates in English and Turkish:** `today`, `tomorrow`, `friday`, `next week`, `in 3 days`, `5 jan` and `2027-01-05`, or `yarın`, `cuma`, `3 gün sonra` and `5 ocak`. A date only counts at the end of the line.
- **No input methods:** dead keys and the compose key work, but you cannot write Chinese, Japanese or Korean.

## Install

Bitig is developed on NixOS and tested with Sway. To try it:

```sh
nix run github:nullflake/bitig
```

To install it, add the flake input:

```nix
inputs.bitig = {
  url = "github:nullflake/bitig";
  inputs.nixpkgs.follows = "nixpkgs";
};
```

Then add the package. This needs `inputs` in `specialArgs`.

```nix
{ inputs, pkgs, ... }:
{
  environment.systemPackages = [ inputs.bitig.packages.${pkgs.stdenv.hostPlatform.system}.default ];
}
```

Let your compositor run `bitig` with a key of your choice, for example in Sway:

```
bindsym Mod4+n exec bitig
```

The same key closes the box again.

## Configuration

Bitig reads `~/.config/bitig/config.toml` when it opens. Everything is optional; these are the defaults:

```toml
vault = "~/Documents/Obsidian"
notes = "Quick/Notes"             # Folders inside the vault
tasks = "Quick/Tasks"
font = ""                         # The sans-serif font of your system
```

Pictures go into a folder called `images` beside the one for notes. You can pick another folder for a single note in the box.

### Colors

To give Bitig your own colors, write them to `~/.config/bitig/colors.toml`. A program that makes color schemes can do that too.

```toml
background = "#191c1f"
foreground = "#e2e6eb"
accent = "#9bc2ed"
card = "#232629"                  # Optional, behind the text
error = "#f19a9f"                 # Optional
```

Bitig adjusts colors that would be hard to read, and keeps its own if the text could not be read at all.

## Tasks

Each task is a file of its own, so it can hold a description, links and pictures:

```markdown
---
done: false
due: 2026-12-27
---
The reference number is on the last letter.
```

In the box, the first line is the task with its day, and the description follows below it. Your own properties are left as they are. In Obsidian, a [base](https://help.obsidian.md/bases) can show all tasks in one table.

## Keys

| Key | |
| --- | --- |
| `Ctrl+Enter` | Save and close |
| `Esc` | Go back from an open note, then close the box. Your text is kept |
| `Ctrl+V` | Paste text or a picture |
| `Ctrl+Z`, `Ctrl+Y` | Undo and redo |

## Build from source

You need Cargo and Rust 1.89 or later, pkg-config and the development files of libxkbcommon. `nix develop` provides all of them.

```sh
cargo test
cargo build --release
```

While it runs, Bitig uses `fc-match` to find your font, slurp and grim for screenshots, `notify-send` for notifications and `xdg-open` for links to Obsidian. The Nix package brings all of them.

## License

[MIT](LICENSE). The icons are from [Tabler Icons](https://tabler.io/icons), also under the [MIT license](assets/tabler-icons-license.txt).
