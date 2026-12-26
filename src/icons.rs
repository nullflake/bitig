//! Icons from Tabler Icons 3.62.0 (tabler.io/icons), used under the MIT
//! license in assets/tabler-icons-license.txt.

use tiny_skia::{Path, PathBuilder};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    Back,
    Camera,
    Check,
    Chevron,
    Circle,
    CircleCheck,
    External,
    Trash,
}

impl Icon {
    /// The drawing on a grid of 24 by 24, as in the original files.
    fn data(self) -> &'static str {
        match self {
            Icon::Back => "M5 12l14 0M5 12l6 6M5 12l6 -6",
            Icon::Camera => {
                "M5 7h1a2 2 0 0 0 2 -2a1 1 0 0 1 1 -1h6a1 1 0 0 1 1 1a2 2 0 0 0 2 2h1a2 2 0 0 1 2 2v9a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-9a2 2 0 0 1 2 -2\
                 M9 13a3 3 0 1 0 6 0a3 3 0 0 0 -6 0"
            }
            Icon::Check => "M5 12l5 5l10 -10",
            Icon::Chevron => "M6 9l6 6l6 -6",
            Icon::Circle => "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0",
            Icon::CircleCheck => "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0M9 12l2 2l4 -4",
            Icon::External => {
                "M12 6h-6a2 2 0 0 0 -2 2v10a2 2 0 0 0 2 2h10a2 2 0 0 0 2 -2v-6M11 13l9 -9M15 4h5v5"
            }
            Icon::Trash => {
                "M4 7l16 0M10 11l0 6M14 11l0 6\
                 M5 7l1 12a2 2 0 0 0 2 2h8a2 2 0 0 0 2 -2l1 -12\
                 M9 7v-3a1 1 0 0 1 1 -1h4a1 1 0 0 1 1 1v3"
            }
        }
    }

    pub fn path(self) -> Option<Path> {
        read(self.data())
    }
}

/// Reads the few commands that the icons use: moves, lines and round arcs.
fn read(data: &str) -> Option<Path> {
    let mut path = PathBuilder::new();
    let (mut x, mut y) = (0.0, 0.0);
    let mut rest = data;
    while let Some(command) = rest.chars().next() {
        let end = rest[1..]
            .find(|c: char| c.is_ascii_alphabetic())
            .map_or(rest.len(), |i| i + 1);
        let numbers: Option<Vec<f32>> = rest[1..end]
            .split_whitespace()
            .map(|n| n.parse().ok())
            .collect();
        rest = &rest[end..];
        match (command, &numbers?[..]) {
            ('M', &[to_x, to_y]) => {
                (x, y) = (to_x, to_y);
                path.move_to(x, y);
                continue;
            }
            ('l', &[dx, dy]) => (x, y) = (x + dx, y + dy),
            ('h', &[dx]) => x += dx,
            ('v', &[dy]) => y += dy,
            ('a', &[r, _, _, large, sweep, dx, dy]) => {
                arc(&mut path, (x, y), (dx, dy), r, large > 0.0, sweep > 0.0);
                (x, y) = (x + dx, y + dy);
                continue;
            }
            _ => return None,
        }
        path.line_to(x, y);
    }
    path.finish()
}

/// Part of a circle, drawn as curves of a quarter at most.
fn arc(
    path: &mut PathBuilder,
    from: (f32, f32),
    way: (f32, f32),
    r: f32,
    large: bool,
    sweep: bool,
) {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let half = way.0.hypot(way.1) / 2.0;
    let side = if large == sweep { -1.0 } else { 1.0 };
    let off = side * (r * r - half * half).max(0.0).sqrt() / (2.0 * half);
    let center = (
        from.0 + way.0 / 2.0 - way.1 * off,
        from.1 + way.1 / 2.0 + way.0 * off,
    );
    let angle = |x: f32, y: f32| (y - center.1).atan2(x - center.0);
    let start = angle(from.0, from.1);
    let turn = (angle(from.0 + way.0, from.1 + way.1) - start).rem_euclid(TAU);
    let turn = if sweep { turn } else { turn - TAU };
    let parts = (turn.abs() / FRAC_PI_2 - 0.01).ceil().max(1.0);
    let step = turn / parts;
    let k = 4.0 / 3.0 * (step / 4.0).tan() * r;
    let point = |a: f32| (center.0 + r * a.cos(), center.1 + r * a.sin());
    for i in 0..parts as u8 {
        let a = start + step * f32::from(i);
        let b = a + step;
        let (p, q) = (point(a), point(b));
        path.cubic_to(
            p.0 - k * a.sin(),
            p.1 + k * a.cos(),
            q.0 + k * b.sin(),
            q.1 - k * b.cos(),
            q.0,
            q.1,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Icon; 8] = [
        Icon::Back,
        Icon::Camera,
        Icon::Check,
        Icon::Chevron,
        Icon::Circle,
        Icon::CircleCheck,
        Icon::External,
        Icon::Trash,
    ];

    #[test]
    fn icons_are_readable_and_inside_the_grid() {
        for icon in ALL {
            let b = icon.path().unwrap_or_else(|| panic!("{icon:?}")).bounds();
            assert!(b.left() >= 2.9 && b.top() >= 2.9, "{icon:?} {b:?}");
            assert!(b.right() <= 21.1 && b.bottom() <= 21.1, "{icon:?} {b:?}");
        }
        assert!(read("M5 5q1 1 2 2").is_none());
    }

    #[test]
    fn arcs_bend_the_right_way() {
        let bounds = |data: &str| {
            let b = read(data).unwrap().bounds();
            [b.left(), b.top(), b.right(), b.bottom()].map(|v| (v * 10.0).round() / 10.0)
        };
        assert_eq!(bounds(Icon::Circle.data()), [3.0, 3.0, 21.0, 21.0]);
        // Half circles from (5,10) to (15,10): over the top or the bottom.
        assert_eq!(bounds("M5 10a5 5 0 0 1 10 0"), [5.0, 5.0, 15.0, 10.0]);
        assert_eq!(bounds("M5 10a5 5 0 0 0 10 0"), [5.0, 10.0, 15.0, 15.0]);
        // The long way round.
        assert_eq!(bounds("M10 5a5 5 0 1 1 -5 5"), [5.0, 5.0, 15.0, 15.0]);
    }
}
