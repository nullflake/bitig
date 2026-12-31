# Bitig

Bitig is a small box that opens over your desktop, takes a note, and puts it into your [Obsidian](https://obsidian.md) vault. Obsidian does not have to be running. Notes are plain Markdown files, and reading or changing them later is up to Obsidian.

![Bitig with a note, its title and a tag, and the list of tags](assets/screenshot.png)

## Features

- **Write and go:** `Ctrl+Enter` saves and closes the box. If you only close it, your unfinished text is there the next time
- **A name for every note:** type a title, or leave it to the first line. You see the name before you save, also when it gets a number because it is taken
- **Tags:** pick from those in your vault, the most used ones first, or type a new one
- **Pictures:** paste one with `Ctrl+V`, or select a part of the screen
- **Follows Obsidian:** new notes use the template and the folders that are set in your vault
- **Light:** a single program that draws itself, without a toolkit. It only runs while the box is open, or while other programs may still paste what you copied in it

## Before you rely on it

- **Only Wayland:** the box needs a compositor with the layer shell protocol, such as Sway, Hyprland or niri. Elsewhere, as on GNOME, it opens as a normal window, and screenshots may not work.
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

The button beside the camera sets the vault and the notification. Bitig keeps these choices in `~/.config/bitig/settings`.

You can also write `~/.config/bitig/config.toml` yourself. Everything is optional, and what you choose in the box counts more. These are the defaults:

```toml
vault = "~/Documents/Obsidian"
font = ""                         # The sans-serif font of your system
notification = "on"               # Or "off"
```

### From Obsidian

Three settings come from Obsidian itself, under *Files and links*: the folder for new notes, the folder for attachments and the template for new notes. Bitig fills in `{{title}}`, `{{date}}` and `{{time}}`, and adds your tags to the `tags` property. Without a template, a note starts with that property alone.

### Colors

To give Bitig your own colors, write them to `~/.config/bitig/colors.toml`. A program that makes color schemes can do that too.

```toml
background = "#191c1f"
foreground = "#e2e6eb"
accent = "#9bc2ed"
card = "#232629"                  # Optional, behind the text
error = "#f19a9f"                 # Optional
```

Bitig uses these colors as they are, and keeps its own if the text could not be read at all.

## Keys

| Key | |
| --- | --- |
| `Ctrl+Enter` | Save and close |
| `Ctrl+Shift+Enter` | Save and open the note in Obsidian |
| `Tab` | Go to the title, the tags and back to the text |
| `Esc` | Close the list of tags or the settings, then the box. Your text is kept |
| `Ctrl+,` | Settings |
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

[MIT](LICENSE). Most icons are from [Tabler Icons](https://tabler.io/icons), also under the [MIT license](assets/tabler-icons-license.txt).
