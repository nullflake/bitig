//! What keys and the pointer do.

use crate::app::{App, Focus};
use crate::draw::Rect;
use crate::editor::Move;
use crate::view::{Id, View};
use std::time::{Duration, Instant};
use xkbcommon::xkb::Keysym;

const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// How far the text moves when the pointer is dragged past its edge.
const DRAG: f32 = 22.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clip {
    Copy,
    Cut,
    Paste,
}

/// One key press; returns what the clipboard has to do.
pub fn key(
    app: &mut App,
    view: &mut View,
    sym: Keysym,
    ctrl: bool,
    shift: bool,
    text: &str,
) -> Option<Clip> {
    if view.panel_open() {
        panel_key(app, view, sym, ctrl);
        return None;
    }
    if ctrl && sym == Keysym::comma {
        view.open_panel(app);
        return None;
    }
    if !app.ready {
        if sym == Keysym::Escape {
            app.close();
        }
        return None;
    }
    let special = match app.focus {
        Focus::Text => text_key(app, view, sym, ctrl, shift),
        Focus::Title => title_key(app, sym, ctrl),
        Focus::Tags => tags_key(app, sym, ctrl),
    };
    if special {
        return None;
    }
    view.field.forget_column();
    edit_key(app, sym, ctrl, shift, text)
}

fn panel_key(app: &mut App, view: &mut View, sym: Keysym, ctrl: bool) {
    match sym {
        Keysym::Escape => view.close_panel(),
        Keysym::comma if ctrl => view.close_panel(),
        Keysym::Up | Keysym::Left | Keysym::ISO_Left_Tab => view.mark_setting(app, -1),
        Keysym::Down | Keysym::Right | Keysym::Tab => view.mark_setting(app, 1),
        Keysym::Return | Keysym::KP_Enter | Keysym::space => {
            if let Some(setting) = view.marked_setting(app) {
                app.set(setting);
            }
        }
        _ => {}
    }
}

/// Keys that only mean something in the text: they follow the rows on screen.
fn text_key(app: &mut App, view: &mut View, sym: Keysym, ctrl: bool, shift: bool) -> bool {
    let page = view.field.page();
    let lines = match sym {
        // Above the first line is the title.
        Keysym::Up if !ctrl && !shift && app.text.cursor() == 0 => {
            app.focus(Focus::Title);
            return true;
        }
        Keysym::Up if !ctrl => -1,
        Keysym::Down if !ctrl => 1,
        Keysym::Page_Up => -page,
        Keysym::Page_Down => page,
        Keysym::Home | Keysym::End if !ctrl => {
            view.field.forget_column();
            let end = sym == Keysym::End;
            let to = view.field.edge(&mut view.fonts, &app.text, end);
            app.text.go(to, shift);
            return true;
        }
        Keysym::Return | Keysym::KP_Enter if !ctrl => {
            view.field.forget_column();
            app.insert("\n");
            return true;
        }
        _ => return false,
    };
    let to = view.field.vertical(&mut view.fonts, &app.text, lines);
    app.text.go(to, shift);
    true
}

fn title_key(app: &mut App, sym: Keysym, ctrl: bool) -> bool {
    match sym {
        Keysym::Return | Keysym::KP_Enter | Keysym::Down if !ctrl => app.focus(Focus::Text),
        _ => return false,
    }
    true
}

fn tags_key(app: &mut App, sym: Keysym, ctrl: bool) -> bool {
    let empty = app.typed.text().is_empty();
    match sym {
        Keysym::Escape => {
            app.forget_typed();
            app.focus(Focus::Text);
        }
        Keysym::Up => app.mark(-1),
        Keysym::Down => app.mark(1),
        Keysym::comma => _ = app.choose_tag(app.marked),
        Keysym::Return | Keysym::KP_Enter if !ctrl => {
            // Enter without a tag is the way back.
            if !app.choose_tag(app.marked) && empty {
                app.focus(Focus::Text);
            }
        }
        Keysym::Tab if !empty => _ = app.choose_tag(app.marked),
        Keysym::BackSpace if empty => {
            if let Some(last) = app.tags.last().cloned() {
                app.remove_tag(&last);
            }
        }
        _ => return false,
    }
    true
}

/// Keys that work alike wherever text is written.
fn edit_key(app: &mut App, sym: Keysym, ctrl: bool, shift: bool, text: &str) -> Option<Clip> {
    let word = |far: Move, near: Move| if ctrl { far } else { near };
    let left = word(Move::WordLeft, Move::Left);
    let right = word(Move::WordRight, Move::Right);
    match (sym, ctrl) {
        (Keysym::Escape, _) => app.close(),
        (Keysym::Return | Keysym::KP_Enter, true) => app.submit(shift),
        (Keysym::Tab | Keysym::ISO_Left_Tab, false) => {
            app.next(shift || sym == Keysym::ISO_Left_Tab);
        }
        (Keysym::BackSpace, _) => app.edit(|e| e.erase(left)),
        (Keysym::Delete, false) if shift => return Some(Clip::Cut),
        (Keysym::Delete, _) => app.edit(|e| e.erase(right)),
        (Keysym::Insert, false) if shift => return Some(Clip::Paste),
        (Keysym::Insert, true) => return Some(Clip::Copy),
        (Keysym::Left, _) => app.active_mut().go(left, shift),
        (Keysym::Right, _) => app.active_mut().go(right, shift),
        (Keysym::Home, _) => app.active_mut().go(Move::Start, shift),
        (Keysym::End, _) => app.active_mut().go(Move::End, shift),
        (_, true) => match sym.key_char().map(|c| c.to_ascii_lowercase()) {
            Some('a') => app.active_mut().select_all(),
            Some('c') => return Some(Clip::Copy),
            Some('x') => return Some(Clip::Cut),
            Some('v') => return Some(Clip::Paste),
            Some('z') if shift => app.edit(|e| _ = e.redo()),
            Some('z') => app.edit(|e| _ = e.undo()),
            Some('y') => app.edit(|e| _ = e.redo()),
            _ => {}
        },
        (_, false) => {
            if !text.is_empty() && !text.chars().any(char::is_control) {
                app.insert(text);
            }
        }
    }
    None
}

#[derive(Default)]
pub struct Mouse {
    pub x: f32,
    pub y: f32,
    /// What the button went down on; the inner None is outside the box.
    pressed: Option<Option<Id>>,
    last: Option<(Instant, f32, f32)>,
    clicks: u32,
}

/// The places where text is written.
fn focus_of(id: &Id) -> Option<Focus> {
    match id {
        Id::Field => Some(Focus::Text),
        Id::Title => Some(Focus::Title),
        Id::Tags => Some(Focus::Tags),
        _ => None,
    }
}

impl Mouse {
    /// Returns whether something has to be drawn again.
    pub fn moved(&mut self, app: &mut App, view: &mut View, x: f32, y: f32) -> bool {
        (self.x, self.y) = (x, y);
        if let Some(Some(id)) = &self.pressed
            && focus_of(id).is_some()
        {
            if self.clicks == 1 {
                if *id == Id::Field {
                    let area = view.area(id).unwrap_or_default();
                    drag_scroll(view, area, y);
                }
                let at = view.position(id, x, y);
                app.active_mut().go(Move::To(at), true);
            }
            return true;
        }
        let now = view.hit(x, y).cloned();
        let changed = now != view.hovered;
        if changed {
            view.hovered = now;
            view.show_tip = false;
        }
        changed
    }

    pub fn left(&mut self, view: &mut View) {
        self.pressed = None;
        view.hovered = None;
        view.show_tip = false;
    }

    pub fn press(&mut self, app: &mut App, view: &mut View, shift: bool) {
        view.show_tip = false;
        let id = view.hit(self.x, self.y).cloned();
        // A click beside something that is open only closes it.
        let settings = matches!(id, Some(Id::Setting(_) | Id::Settings | Id::Box));
        if view.panel_open() && !settings {
            view.close_panel();
            self.pressed = None;
            return;
        }
        if app.focus == Focus::Tags && id.is_none() {
            app.focus(Focus::Text);
            self.pressed = None;
            return;
        }
        if let Some(id) = &id
            && let Some(focus) = focus_of(id)
        {
            let near = |(at, x, y): &(Instant, f32, f32)| {
                at.elapsed() < DOUBLE_CLICK && (x - self.x).abs() < 5.0 && (y - self.y).abs() < 5.0
            };
            self.clicks = if self.last.as_ref().is_some_and(near) {
                self.clicks % 3 + 1
            } else {
                1
            };
            self.last = Some((Instant::now(), self.x, self.y));
            let at = view.position(id, self.x, self.y);
            view.field.forget_column();
            app.focus(focus);
            let editor = app.active_mut();
            match self.clicks {
                1 => editor.go(Move::To(at), shift),
                2 => editor.select_word(at),
                _ => editor.select_line(at),
            }
        }
        self.pressed = Some(id);
    }

    pub fn release(&mut self, app: &mut App, view: &mut View) {
        let Some(pressed) = self.pressed.take() else {
            return;
        };
        if view.hit(self.x, self.y) != pressed.as_ref() {
            return;
        }
        let Some(id) = pressed else {
            app.close();
            return;
        };
        match id {
            Id::Field | Id::Title | Id::Tags | Id::Box => {}
            Id::Tag(tag) => app.remove_tag(&tag),
            Id::Choice(i) => _ = app.choose_tag(Some(i)),
            Id::Settings if view.panel_open() => view.close_panel(),
            Id::Settings => {
                app.focus(Focus::Text);
                view.open_panel(app);
            }
            Id::Setting(setting) => app.set(setting),
            Id::Camera => app.capture(),
            Id::Save => app.submit(false),
        }
    }
}

/// Dragging past an edge of the field shows what lies there.
fn drag_scroll(view: &mut View, area: Rect, y: f32) {
    if y < area.y {
        view.field.scroll(&mut view.fonts, -DRAG);
    } else if y > area.y + area.h {
        view.field.scroll(&mut view.fonts, DRAG);
    }
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod tests;
