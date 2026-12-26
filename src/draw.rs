//! Shapes, icons and text on a pixel buffer. All measures are in logical
//! pixels; the canvas knows the scale of the screen.

use crate::icons::Icon;
use crate::theme::Rgb;
use cosmic_text::{
    Attrs, Buffer, CacheKeyFlags, Color, Ellipsize, EllipsizeHeightLimit, Family, FontSystem,
    LayoutGlyph, Metrics, Shaping, SwashCache, Weight, Wrap,
};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Rect { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn inset(&self, by: f32) -> Self {
        Rect::new(
            self.x + by,
            self.y + by,
            self.w - 2.0 * by,
            self.h - 2.0 * by,
        )
    }

    pub fn overlap(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (r, b) = (
            (self.x + self.w).min(o.x + o.w),
            (self.y + self.h).min(o.y + o.h),
        );
        Rect::new(x, y, (r - x).max(0.0), (b - y).max(0.0))
    }
}

pub struct Fonts {
    pub system: FontSystem,
    glyphs: SwashCache,
    family: String,
}

impl Fonts {
    /// `family` is empty for the system's sans-serif font.
    pub fn new(family: &str) -> Result<Self, String> {
        let family = family.to_string();
        let ask = std::thread::spawn(move || {
            if family.is_empty() {
                system_family()
            } else {
                family
            }
        });
        let system = FontSystem::new();
        if system.db().is_empty() {
            return Err("no fonts are installed".into());
        }
        Ok(Fonts {
            system,
            glyphs: SwashCache::new(),
            family: ask.join().unwrap_or_default(),
        })
    }

    pub fn attrs(&self) -> Attrs<'_> {
        let family = if self.family.is_empty() {
            Family::SansSerif
        } else {
            Family::Name(&self.family)
        };
        // Hinting stretches small letters until they look squeezed.
        Attrs::new()
            .family(family)
            .cache_key_flags(CacheKeyFlags::DISABLE_HINTING)
    }
}

/// Fontconfig's own answer; reading its files by hand gets the order wrong.
fn system_family() -> String {
    let answer = std::process::Command::new("fc-match")
        .args(["-f", "%{family[0]}", "sans-serif"])
        .output();
    answer
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Text style: size, weight and colour.
#[derive(Clone, Copy, Debug)]
pub struct Font {
    pub size: f32,
    pub bold: bool,
    pub color: Rgb,
    pub alpha: f32,
}

pub fn font(size: f32, color: Rgb) -> Font {
    Font {
        size,
        bold: false,
        color,
        alpha: 1.0,
    }
}

impl Font {
    pub fn bold(self) -> Self {
        Font { bold: true, ..self }
    }

    pub fn alpha(self, alpha: f32) -> Self {
        Font { alpha, ..self }
    }
}

/// How far the shadow of the box reaches.
pub const SHADOW: f32 = 40.0;

pub struct Canvas {
    pub pixels: Pixmap,
    pub scale: f32,
    /// Real pixels left free on every side.
    pub origin: f32,
    clip: Option<(Rect, Mask)>,
}

fn paint(color: Rgb, alpha: f32) -> Paint<'static> {
    let mut p = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    p.set_color_rgba8(color[0], color[1], color[2], (alpha * 255.0).round() as u8);
    p
}

fn rounded(r: Rect, radius: f32) -> Option<Path> {
    // How far the control points of a quarter circle lie from its corner.
    const K: f32 = 0.447_715;
    let q = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let k = q * K;
    let (l, t, rt, b) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let mut p = PathBuilder::new();
    p.move_to(l + q, t);
    p.line_to(rt - q, t);
    p.cubic_to(rt - k, t, rt, t + k, rt, t + q);
    p.line_to(rt, b - q);
    p.cubic_to(rt, b - k, rt - k, b, rt - q, b);
    p.line_to(l + q, b);
    p.cubic_to(l + k, b, l, b - k, l, b - q);
    p.line_to(l, t + q);
    p.cubic_to(l, t + k, l + k, t, l + q, t);
    p.close();
    p.finish()
}

impl Canvas {
    /// None only for a size of zero.
    pub fn new(w: f32, h: f32, scale: f32, margin: f32) -> Option<Self> {
        let origin = (margin * scale).round();
        let size = |v: f32| ((v * scale).round() + 2.0 * origin) as u32;
        let pixels = Pixmap::new(size(w), size(h))?;
        Some(Canvas {
            pixels,
            scale,
            origin,
            clip: None,
        })
    }

    fn transform(&self) -> Transform {
        Transform::from_row(self.scale, 0.0, 0.0, self.scale, self.origin, self.origin)
    }

    pub fn clip(&mut self, to: Option<Rect>) {
        self.clip = to.and_then(|r| {
            let mut mask = Mask::new(self.pixels.width(), self.pixels.height())?;
            let area = tiny_skia::Rect::from_xywh(r.x, r.y, r.w, r.h)?;
            mask.fill_path(
                &PathBuilder::from_rect(area),
                FillRule::Winding,
                false,
                self.transform(),
            );
            Some((r, mask))
        });
    }

    fn mask(&self) -> Option<&Mask> {
        self.clip.as_ref().map(|(_, m)| m)
    }

    pub fn fill(&mut self, r: Rect, radius: f32, color: Rgb, alpha: f32) {
        if let Some(path) = rounded(r, radius) {
            let (t, mask) = (self.transform(), self.clip.as_ref().map(|(_, m)| m));
            self.pixels
                .fill_path(&path, &paint(color, alpha), FillRule::Winding, t, mask);
        }
    }

    /// A filled shape with a line around it, both as sharp as the other.
    pub fn framed(&mut self, r: Rect, radius: f32, color: Rgb, line: Rgb) {
        self.fill(r, radius, line, 1.0);
        self.fill(r.inset(1.0), radius - 1.0, color, 1.0);
    }

    /// A soft shadow below something opaque that is drawn afterwards.
    pub fn shadow(&mut self, r: Rect, radius: f32) {
        const DROP: f32 = 8.0;
        const BLUR: f32 = SHADOW - DROP;
        let distance = |x: f32, y: f32| {
            let dx = (x - r.x - r.w / 2.0).abs() - r.w / 2.0 + radius;
            let dy = (y - r.y - r.h / 2.0).abs() - r.h / 2.0 + radius;
            dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius
        };
        let (origin, scale) = (self.origin, self.scale);
        let width = self.pixels.width() as usize;
        for (i, pixel) in self.pixels.pixels_mut().iter_mut().enumerate() {
            let x = ((i % width) as f32 + 0.5 - origin) / scale;
            let y = ((i / width) as f32 + 0.5 - origin) / scale;
            if y > r.y + r.h + SHADOW {
                break;
            }
            if distance(x, y) < -2.0 {
                continue; // hidden
            }
            let near = 1.0 - (distance(x, y - DROP).max(0.0) / BLUR).min(1.0);
            let alpha = (near * near * 0.42 * 255.0).round() as u8;
            *pixel = tiny_skia::ColorU8::from_rgba(0, 0, 0, alpha).premultiply();
        }
    }

    fn stroke(&mut self, path: &Path, width: f32, color: Rgb, alpha: f32, at: Transform) {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        let t = at.post_concat(self.transform());
        let mask = self.clip.as_ref().map(|(_, m)| m);
        self.pixels
            .stroke_path(path, &paint(color, alpha), &stroke, t, mask);
    }

    pub fn picture(&mut self, picture: &Pixmap, r: Rect, radius: f32) {
        let Some(path) = rounded(r, radius) else {
            return;
        };
        let fit = (r.w / picture.width() as f32).max(r.h / picture.height() as f32);
        let x = r.x + (r.w - picture.width() as f32 * fit) / 2.0;
        let y = r.y + (r.h - picture.height() as f32 * fit) / 2.0;
        let shader = tiny_skia::Pattern::new(
            picture.as_ref(),
            tiny_skia::SpreadMode::Pad,
            tiny_skia::FilterQuality::Bilinear,
            1.0,
            Transform::from_row(fit, 0.0, 0.0, fit, x, y),
        );
        let p = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        self.pixels.fill_path(
            &path,
            &p,
            FillRule::Winding,
            self.transform(),
            self.mask().cloned().as_ref(),
        );
    }

    /// Icons live on a 24 pixel grid.
    pub fn icon(&mut self, icon: Icon, cx: f32, cy: f32, size: f32, color: Rgb, alpha: f32) {
        const LINE: f32 = 1.5;
        let s = size / 24.0;
        // Lines begin on a real pixel, or they would be blurred on both sides.
        let half = LINE * self.scale / 2.0;
        let rest = half.ceil() - half;
        let snap = |v: f32| ((v * self.scale - rest).round() + rest) / self.scale;
        let (x, y) = (snap(cx - size / 2.0), snap(cy - size / 2.0));
        if let Some(path) = icon.path() {
            let at = Transform::from_row(s, 0.0, 0.0, s, x, y);
            self.stroke(&path, LINE / s, color, alpha, at);
        }
    }

    /// One line of text, shortened to `w`. Returns the width it took.
    pub fn text(&mut self, fonts: &mut Fonts, text: &str, x: f32, cy: f32, w: f32, f: Font) -> f32 {
        let buffer = shape(fonts, text, w, f, self.scale);
        let Some(run) = buffer.layout_runs().next() else {
            return 0.0;
        };
        let height = f.size * 1.4 * self.scale;
        let top = (cy * self.scale - height / 2.0).round();
        self.glyphs(
            fonts,
            run.glyphs,
            x * self.scale,
            top + run.line_y,
            f.color,
            f.alpha,
        );
        run.line_w / self.scale
    }

    /// Glyphs at a baseline given in real pixels.
    pub fn glyphs(
        &mut self,
        fonts: &mut Fonts,
        glyphs: &[LayoutGlyph],
        x: f32,
        y: f32,
        color: Rgb,
        alpha: f32,
    ) {
        let ink = Color::rgb(color[0], color[1], color[2]);
        let (w, h) = (self.pixels.width() as i32, self.pixels.height() as i32);
        let (left, top, right, bottom) = self.clip.as_ref().map_or((0, 0, w, h), |(r, _)| {
            let s = |v: f32| (v * self.scale + self.origin).round() as i32;
            (
                s(r.x).max(0),
                s(r.y).max(0),
                s(r.x + r.w).min(w),
                s(r.y + r.h).min(h),
            )
        });
        let data = self.pixels.data_mut();
        for glyph in glyphs {
            let place = glyph.physical((x + self.origin, y + self.origin), 1.0);
            fonts
                .glyphs
                .with_pixels(&mut fonts.system, place.cache_key, ink, |dx, dy, c| {
                    let (px, py) = (place.x + dx, place.y + dy);
                    if px < left || py < top || px >= right || py >= bottom {
                        return;
                    }
                    let at = (py * w + px) as usize * 4;
                    let a = f32::from(c.a()) / 255.0 * alpha;
                    let source = [c.r(), c.g(), c.b(), 255];
                    for (old, new) in data[at..at + 4].iter_mut().zip(source) {
                        *old = (f32::from(new) * a + f32::from(*old) * (1.0 - a)).round() as u8;
                    }
                });
        }
    }

    /// Copies the picture over another canvas, for layers above the box.
    #[cfg(test)]
    pub fn on(&self, ground: Rgb) -> Pixmap {
        let mut out = Pixmap::new(self.pixels.width(), self.pixels.height()).unwrap();
        out.fill(tiny_skia::Color::from_rgba8(
            ground[0], ground[1], ground[2], 255,
        ));
        out.draw_pixmap(
            0,
            0,
            self.pixels.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        out
    }
}

fn shape(fonts: &mut Fonts, text: &str, w: f32, f: Font, scale: f32) -> Buffer {
    let mut buffer = Buffer::new_empty(Metrics::new(f.size * scale, f.size * 1.4 * scale));
    buffer.set_wrap(Wrap::None);
    buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
    buffer.set_size(Some((w * scale).ceil()), None);
    let weight = if f.bold {
        Weight::SEMIBOLD
    } else {
        Weight::NORMAL
    };
    let line = text.replace(['\n', '\t'], " ");
    buffer.set_text(
        &line,
        &fonts.attrs().weight(weight),
        Shaping::Advanced,
        None,
    );
    buffer.shape_until_scroll(&mut fonts.system, false);
    buffer
}

pub fn text_width(fonts: &mut Fonts, text: &str, f: Font, scale: f32) -> f32 {
    let buffer = shape(fonts, text, 10_000.0, f, scale);
    buffer
        .layout_runs()
        .next()
        .map_or(0.0, |r| (r.line_w / scale).ceil())
}
