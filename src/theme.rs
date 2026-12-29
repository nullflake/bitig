//! Colours, from the built-in palette or from colors.toml.

use crate::config;

pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub bg: Rgb,
    /// Behind the text being written.
    pub field: Rgb,
    pub raised: Rgb,
    pub line: Rgb,
    pub fg: Rgb,
    pub dim: Rgb,
    pub faint: Rgb,
    pub accent: Rgb,
    pub on_accent: Rgb,
    pub error: Rgb,
}

impl Default for Theme {
    fn default() -> Self {
        Self::from(
            [0x19, 0x1c, 0x1f],
            [0xe2, 0xe6, 0xeb],
            None,
            [0x9b, 0xc2, 0xed],
            None,
        )
    }
}

impl Theme {
    pub fn load() -> Self {
        std::fs::read_to_string(config::config_dir().join("colors.toml"))
            .ok()
            .and_then(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    /// None when a colour is missing or the text would be hard to read.
    pub fn parse(text: &str) -> Option<Self> {
        let get = |wanted: &str| {
            config::values(text)
                .find(|(name, _)| *name == wanted)
                .and_then(|(_, value)| hex(value))
        };
        let (bg, fg, accent) = (get("background")?, get("foreground")?, get("accent")?);
        if contrast(bg, fg) < 4.5 {
            return None;
        }
        Some(Self::from(bg, fg, get("card"), accent, get("error")))
    }

    /// Given colours are used as they are. The shades between them are derived.
    fn from(bg: Rgb, fg: Rgb, card: Option<Rgb>, accent: Rgb, error: Option<Rgb>) -> Self {
        let field = card.map_or(mix(bg, fg, 0.05), |c| mix(bg, c, 0.6));
        let field = if contrast(field, fg) < 4.5 {
            mix(bg, fg, 0.05)
        } else {
            field
        };
        // Text sits on both surfaces, so check it against the closer one.
        let ground = if contrast(field, fg) < contrast(bg, fg) {
            field
        } else {
            bg
        };
        let red = if luminance(bg) > luminance(fg) {
            [0xb0, 0x1b, 0x3c]
        } else {
            [0xf1, 0x9a, 0x9f]
        };
        Theme {
            bg,
            field,
            raised: mix(bg, fg, 0.12),
            line: mix(bg, fg, 0.2),
            fg,
            dim: legible(mix(bg, fg, 0.68), ground, fg, 4.5),
            faint: legible(mix(bg, fg, 0.5), ground, fg, 3.0),
            accent,
            on_accent: if contrast(accent, bg) >= contrast(accent, fg) {
                bg
            } else {
                fg
            },
            error: error.unwrap_or_else(|| legible(red, ground, fg, 4.5)),
        }
    }
}

fn hex(value: &str) -> Option<Rgb> {
    let digits = value.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let part = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

pub fn mix(from: Rgb, to: Rgb, amount: f32) -> Rgb {
    std::array::from_fn(|i| {
        let (a, b) = (f32::from(from[i]), f32::from(to[i]));
        (a + (b - a) * amount).round() as u8
    })
}

fn luminance(c: Rgb) -> f32 {
    let part = |v: u8| {
        let x = f32::from(v) / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * part(c[0]) + 0.7152 * part(c[1]) + 0.0722 * part(c[2])
}

pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Moves a colour towards the text colour until it can be read.
fn legible(mut color: Rgb, on: Rgb, fg: Rgb, least: f32) -> Rgb {
    for _ in 0..40 {
        if contrast(color, on) >= least {
            break;
        }
        color = mix(color, fg, 0.1);
    }
    color
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_colors() {
        let t = Theme::parse(
            "background = \"#1e1e2e\"\nforeground = \"#cdd6f4\"\naccent = \"#cba6f7\"\n",
        )
        .unwrap();
        assert_eq!(
            (t.bg, t.fg, t.accent),
            ([0x1e, 0x1e, 0x2e], [0xcd, 0xd6, 0xf4], [0xcb, 0xa6, 0xf7])
        );
        for bad in [
            "",
            "background = \"#1e1e2e\"\nforeground = \"#cdd6f4\"",
            "background = \"#1e1e2e\"\nforeground = \"#2e2e3e\"\naccent = \"#cba6f7\"",
            "background = \"#1e1e2\"\nforeground = \"#cdd6f4\"\naccent = \"#cba6f7\"",
            "background = \"#ğğğ\"\nforeground = \"#cdd6f4\"\naccent = \"#cba6f7\"",
        ] {
            assert_eq!(Theme::parse(bad), None, "{bad}");
        }
    }

    // The accent and error colours stay as given. All other text has to be
    // readable, whatever palette arrives.
    #[test]
    fn keeps_colors_and_text_legible() {
        let shades = [
            "#000000", "#ffffff", "#808080", "#1e1e2e", "#eff1f5", "#ff0000", "#00ff00", "#0000ff",
        ];
        for bg in shades {
            for fg in shades {
                for other in shades {
                    let text = format!(
                        "background=\"{bg}\"\nforeground=\"{fg}\"\naccent=\"{other}\"\ncard=\"{other}\"\nerror=\"{other}\""
                    );
                    let Some(t) = Theme::parse(&text) else {
                        continue;
                    };
                    for ground in [t.bg, t.field] {
                        for c in [t.fg, t.dim] {
                            assert!(contrast(c, ground) >= 4.4, "{text} {t:?}");
                        }
                        assert!(contrast(t.faint, ground) >= 2.9, "{text}");
                    }
                    assert_eq!([Some(t.accent), Some(t.error)], [hex(other); 2]);
                    assert!(contrast(t.on_accent, t.accent) >= 2.1, "{text} {t:?}");
                }
            }
        }
        let t = Theme::parse("background=\"#1e1e2e\"\nforeground=\"#cdd6f4\"\naccent=\"#1e1e2e\"")
            .unwrap();
        assert!(contrast(t.error, t.field) >= 4.5);
        let t = Theme::default();
        assert!(contrast(t.dim, t.field) >= 4.5 && contrast(t.on_accent, t.accent) >= 4.5);
    }
}
