//! Single-line editing for the native menu. The engine owns committed values.
use super::{MenuText, MenuTextEdit};
use gpui_kit::base::Theme;
use gpui_kit::prelude::*;
use gpui_kit::{
    self as gpui, Bounds, ClipboardItem, Context, ElementInputHandler, EntityInputHandler,
    FocusHandle, KeyDownEvent, MouseButton, Pixels, Point, ShapedLine, SharedString, TextAlign,
    TextRun, UTF16Selection, UnderlineStyle, Window, canvas, div, fill, point, px, rgba, size,
};
use std::ops::Range;

pub(super) struct TextInput {
    field: MenuText,
    value: String,
    anchor: usize,
    cursor: usize,
    marked: Option<Range<usize>>,
    dragging: bool,
    scroll_x: Pixels,
    revision: u64,
    focus: FocusHandle,
    display: Option<(Point<Pixels>, ShapedLine)>,
}

impl TextInput {
    pub fn new(field: &MenuText, revision: u64, focus: FocusHandle) -> Self {
        let cursor = field.value.len();
        Self {
            field: field.clone(),
            value: field.value.clone(),
            anchor: cursor,
            cursor,
            marked: None,
            dragging: false,
            scroll_x: px(0.),
            revision,
            focus,
            display: None,
        }
    }

    pub fn sync(&mut self, field: &MenuText, revision: u64, cx: &mut Context<Self>) {
        self.revision = revision;
        if &self.field == field {
            return;
        }
        if self.field.value != field.value || !field.enabled {
            self.value.clone_from(&field.value);
            self.cursor = self.value.len();
            self.anchor = self.cursor;
            self.marked = None;
            self.dragging = false;
            self.scroll_x = px(0.);
        }
        self.field = field.clone();
        cx.notify();
    }

    pub(super) fn focus_and_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.anchor = 0;
        self.cursor = self.value.len();
        cx.notify();
    }

    pub(super) fn value(&self) -> &str {
        &self.value
    }

    pub fn can_submit(&self, window: &Window) -> bool {
        self.field.enabled && self.marked.is_none() && self.focus.is_focused(window)
    }

    pub fn edit(&self) -> Option<MenuTextEdit> {
        let value = match &self.marked {
            // An unfinished composition is not a committed edit.
            Some(_) => return None,
            None => &self.value,
        };
        let edit = MenuTextEdit {
            name: self.field.name.clone(),
            value: value.clone(),
        };
        (*value != self.field.value && self.field.permits(&edit)).then_some(edit)
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    fn from_utf16(text: &str, offset: usize) -> usize {
        let mut units = 0;
        for (index, ch) in text.char_indices() {
            units += ch.len_utf16();
            if units > offset {
                return index;
            }
        }
        text.len()
    }

    fn to_utf16(&self, offset: usize) -> usize {
        self.value[..offset].encode_utf16().count()
    }

    fn utf16_range(&self, range: Range<usize>) -> Range<usize> {
        Self::from_utf16(&self.value, range.start)..Self::from_utf16(&self.value, range.end)
    }

    fn replacement_range(&self, range: Option<Range<usize>>) -> Range<usize> {
        range
            .map(|range| self.utf16_range(range))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection())
    }

    fn commit(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        let available = self
            .field
            .max_bytes
            .saturating_sub(self.value.len() - range.len());
        let mut accepted = String::new();
        for ch in text
            .chars()
            .filter(|&ch| !ch.is_control() && self.field.validation.accepts(ch))
        {
            if accepted.len() + ch.len_utf8() > available {
                break;
            }
            accepted.push(ch);
        }
        if !text.is_empty() && accepted.is_empty() && self.marked.is_none() {
            return;
        }
        self.cursor = range.start + accepted.len();
        self.anchor = self.cursor;
        self.value.replace_range(range, &accepted);
        self.marked = None;
        // Notify engine live so reactive WND dialogs (e.g. PopupReplay ButtonSave) enable immediately.
        // Save names are committed with the confirmation, keeping cancel inert
        // and preventing an echo from moving the caret during mid-name edits.
        if self.field.name != super::save_gallery::RENAME_FIELD
            && self.field.name != super::save_gallery::SEARCH_FIELD
            && self.field.name != super::options_style::SEARCH_FIELD
            && !matches!(
                self.field.name.as_str(),
                "PopupSaveLoad.wnd:EntryDesc" | "SaveLoad.wnd:EntryDesc"
            )
            && let Some(edit) = self.edit()
        {
            super::notify_text_edit(cx, self.revision, edit);
        }
        cx.notify();
    }

    fn previous(&self) -> usize {
        self.value[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next(&self) -> usize {
        self.value[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |ch| self.cursor + ch.len_utf8())
    }

    fn index_for_x(&self, x: Pixels) -> usize {
        self.display
            .as_ref()
            .map_or(self.value.len(), |(origin, line)| {
                // The last shaped line may predate an IME commit.
                self.value
                    .floor_char_boundary(line.closest_index_for_x(x - origin.x))
            })
    }

    fn word_at(text: &str, index: usize) -> Range<usize> {
        let Some((start, ch)) = text[index..]
            .chars()
            .next()
            .map(|ch| (index, ch))
            .or_else(|| text.char_indices().next_back())
        else {
            return 0..0;
        };
        let same_kind = |other: char| {
            if ch.is_alphanumeric() {
                other.is_alphanumeric()
            } else if ch.is_whitespace() {
                other.is_whitespace()
            } else {
                ch == other
            }
        };
        let left = text[..start].trim_end_matches(same_kind).len();
        let right = text.len() - text[start..].trim_start_matches(same_kind).len();
        left..right
    }

    fn word_previous(&self) -> usize {
        let before = &self.value[..self.cursor];
        let trimmed = before.trim_end_matches(|c: char| !c.is_alphanumeric());
        trimmed
            .rfind(|c: char| !c.is_alphanumeric())
            .map_or(0, |idx| {
                idx + trimmed[idx..].chars().next().map_or(1, char::len_utf8)
            })
    }

    fn word_next(&self) -> usize {
        let after = &self.value[self.cursor..];
        let skip_alnum = after
            .find(|c: char| !c.is_alphanumeric())
            .unwrap_or(after.len());
        let rest = &after[skip_alnum..];
        let skip_sep = rest
            .find(|c: char| c.is_alphanumeric())
            .unwrap_or(rest.len());
        self.cursor + skip_alnum + skip_sep
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked.is_some() || !self.field.enabled {
            return;
        }
        let key = &event.keystroke;
        let range = self.selection();
        let primary_shortcut = key.modifiers.platform || key.modifiers.control;
        let word_modifier = key.modifiers.alt || (key.modifiers.control && !key.modifiers.platform);
        match (primary_shortcut, key.key.as_str()) {
            (true, "a") => {
                self.anchor = 0;
                self.cursor = self.value.len();
            }
            (true, "c" | "x") if !range.is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(
                    self.value[range.clone()].to_owned(),
                ));
                if key.key == "x" {
                    self.commit(range, "", cx);
                }
            }
            (true, "v") => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.commit(range, &text, cx);
                }
            }
            (_, "backspace") => {
                let range = if range.is_empty() {
                    let start = if key.modifiers.platform {
                        0
                    } else if word_modifier {
                        self.word_previous()
                    } else {
                        self.previous()
                    };
                    start..self.cursor
                } else {
                    range
                };
                self.commit(range, "", cx);
            }
            (_, "delete") => {
                let range = if range.is_empty() {
                    let end = if word_modifier {
                        self.word_next()
                    } else {
                        self.next()
                    };
                    self.cursor..end
                } else {
                    range
                };
                self.commit(range, "", cx);
            }
            (_, "left" | "right" | "home" | "end") => {
                self.cursor = match key.key.as_str() {
                    "home" => 0,
                    "end" => self.value.len(),
                    "left" if !key.modifiers.shift && !range.is_empty() => range.start,
                    "right" if !key.modifiers.shift && !range.is_empty() => range.end,
                    "left" if key.modifiers.platform => 0,
                    "right" if key.modifiers.platform => self.value.len(),
                    "left" if word_modifier => self.word_previous(),
                    "right" if word_modifier => self.word_next(),
                    "left" => self.previous(),
                    _ => self.next(),
                };
                if !key.modifiers.shift {
                    self.anchor = self.cursor;
                }
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.utf16_range(range);
        *actual = Some(self.to_utf16(range.start)..self.to_utf16(range.end));
        Some(self.value[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let range = self.selection();
        Some(UTF16Selection {
            range: self.to_utf16(range.start)..self.to_utf16(range.end),
            reversed: self.cursor < self.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|range| self.to_utf16(range.start)..self.to_utf16(range.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.field.enabled {
            return;
        }
        if let Some(range) = self.marked.clone() {
            let text = self.value[range.clone()].to_owned();
            self.commit(range, &text, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.field.enabled {
            return;
        }
        self.commit(self.replacement_range(range), text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.field.enabled {
            return;
        }
        let range = self.replacement_range(range);
        self.value.replace_range(range.clone(), text);
        self.marked = (!text.is_empty()).then_some(range.start..range.start + text.len());
        let selected = selected.unwrap_or(text.encode_utf16().count()..text.encode_utf16().count());
        self.anchor = range.start + Self::from_utf16(text, selected.start);
        self.cursor = range.start + Self::from_utf16(text, selected.end);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (origin, line) = self.display.as_ref()?;
        let range = self.utf16_range(range);
        Some(Bounds::from_corners(
            point(origin.x + line.x_for_index(range.start), bounds.top()),
            point(origin.x + line.x_for_index(range.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.display.as_ref()?;
        Some(self.to_utf16(self.index_for_x(position.x)))
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Theme::global(cx).tokens.colors;
        let entity = cx.entity();
        let focus = self.focus.clone();
        let enabled = self.field.enabled;
        let is_focused = enabled && focus.is_focused(window);
        let is_roster_name = self.field.name == "SkirmishGameOptionsMenu.wnd:TextEntryPlayerName";
        let body = canvas(
            {
                let entity = entity.clone();
                move |bounds, window, cx| {
                    let style = window.text_style();
                    let input = entity.read(cx);
                    let empty = input.value.is_empty();
                    let text = if empty {
                        input.field.placeholder.as_str()
                    } else {
                        &input.value
                    };
                    let run = TextRun {
                        len: text.len(),
                        font: style.font(),
                        color: if empty || !enabled {
                            colors.muted_foreground
                        } else {
                            style.color
                        },
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let runs = if let Some(marked) = &input.marked {
                        vec![
                            TextRun {
                                len: marked.start,
                                ..run.clone()
                            },
                            TextRun {
                                len: marked.len(),
                                underline: Some(UnderlineStyle {
                                    color: Some(run.color),
                                    thickness: px(1.),
                                    wavy: false,
                                }),
                                ..run.clone()
                            },
                            TextRun {
                                len: text.len() - marked.end,
                                ..run
                            },
                        ]
                    } else {
                        vec![run]
                    };
                    let text: SharedString = text.to_owned().into();
                    let line = window.text_system().shape_line(
                        text,
                        style.font_size.to_pixels(window.rem_size()),
                        &runs,
                        None,
                    );
                    let caret = line.x_for_index(input.cursor);
                    let visible_width = (bounds.size.width - px(4.)).max(px(0.));
                    let max_scroll = (line.width - visible_width).max(px(0.));
                    // Stateful horizontal scroll: only shift minimally when cursor exits view;
                    // unfocused inputs rest cleanly at scroll = 0 showing the start of the text.
                    let mut scroll = if is_focused {
                        input.scroll_x.clamp(px(0.), max_scroll)
                    } else {
                        px(0.)
                    };
                    if is_focused {
                        if caret < scroll {
                            scroll = caret;
                        } else if caret > scroll + visible_width {
                            scroll = (caret - visible_width).clamp(px(0.), max_scroll);
                        }
                    }
                    let origin = point(bounds.left() - scroll, bounds.top());
                    (origin, scroll, line, input.selection(), caret)
                }
            },
            move |bounds, (origin, scroll, line, selection, caret), window, cx| {
                let focus = entity.read(cx).focus.clone();
                // Clip caret, selection, and text strictly to the inner content bounds (never bleed into padding).
                window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                    if enabled && focus.is_focused(window) {
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        );
                        if selection.is_empty() {
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(origin.x + caret, bounds.top() + px(1.)),
                                    size(px(2.), (bounds.size.height - px(2.)).max(px(1.))),
                                ),
                                rgba(super::console::GOLD),
                            ));
                        } else {
                            let left = line.x_for_index(selection.start);
                            let width = (line.x_for_index(selection.end) - left).max(px(2.));
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(origin.x + left, bounds.top()),
                                    size(width, bounds.size.height),
                                ),
                                rgba(0x2c6b80cc),
                            ));
                        }
                    }
                    if let Err(error) = line.paint(
                        origin,
                        bounds.size.height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    ) {
                        log::debug!("Could not draw menu input: {error}");
                    }
                });
                entity.update(cx, |input, _| {
                    input.scroll_x = scroll;
                    input.display = Some((origin, line));
                });
                // Global mouse-move/up capture while drag-selecting so dragging outside the 28px box stays smooth.
                let move_entity = entity.downgrade();
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    let Some(ent) = move_entity.upgrade() else {
                        return;
                    };
                    if !ent.read(cx).dragging {
                        return;
                    }
                    ent.update(cx, |input, cx| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            input.cursor = input.index_for_x(event.position.x);
                        } else {
                            input.dragging = false;
                        }
                        cx.notify();
                    });
                });
                let up_entity = entity.downgrade();
                window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                    if phase.bubble() && event.button == MouseButton::Left {
                        if let Some(ent) = up_entity.upgrade() {
                            if ent.read(cx).dragging {
                                ent.update(cx, |input, _| input.dragging = false);
                            }
                        }
                    }
                });
            },
        )
        .w_full()
        .h(if is_roster_name {
            px(18.)
        } else {
            window.line_height()
        });

        let container = div()
            .id(SharedString::from(self.field.name.clone()))
            .role(gpui::accesskit::Role::TextInput)
            .aria_label(self.field.label.clone())
            .aria_placeholder(self.field.placeholder.clone())
            .aria_value(self.value.clone())
            .min_w(px(0.))
            // A recessed console field: black lip around glass that is darkest
            // at the top, gold edge while typing, cyan under the pointer.
            .text_color(rgba(super::console::TEXT))
            .border_1()
            .border_color(rgba(if is_focused {
                super::console::GOLD_EDGE
            } else {
                0x000000e0
            }))
            .bg(gpui_kit::linear_gradient(
                180.,
                gpui_kit::linear_color_stop(rgba(0x050d12ff), 0.),
                gpui_kit::linear_color_stop(
                    rgba(if is_focused { 0x0b1a21ff } else { 0x08141aff }),
                    1.,
                ),
            ))
            .rounded(px(2.))
            .when(is_roster_name, |cell| {
                cell.h(px(30.)).flex().items_center().px_2().text_sm()
            })
            .when(!is_roster_name, |cell| cell.px_3().py_2())
            .overflow_hidden()
            .child(body);

        if enabled {
            container
                .cursor_text()
                .track_focus(&focus)
                .tab_index(0)
                .hover(|style| {
                    if is_focused {
                        style.border_color(rgba(0xfff0b0ff))
                    } else {
                        style.border_color(rgba(super::console::CYAN_EDGE))
                    }
                })
                .on_key_down(cx.listener(Self::key))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|input, event: &gpui::MouseDownEvent, window, cx| {
                        input.focus.focus(window, cx);
                        if let Some(range) = input.marked.clone() {
                            let text = input.value[range.clone()].to_owned();
                            input.commit(range, &text, cx);
                        }
                        if event.click_count >= 3 {
                            input.anchor = 0;
                            input.cursor = input.value.len();
                            input.dragging = false;
                        } else if event.click_count == 2 {
                            let word =
                                Self::word_at(&input.value, input.index_for_x(event.position.x));
                            input.anchor = word.start;
                            input.cursor = word.end;
                            input.dragging = false;
                        } else {
                            input.cursor = input.index_for_x(event.position.x);
                            if !event.modifiers.shift {
                                input.anchor = input.cursor;
                            }
                            input.dragging = true;
                        }
                        cx.notify();
                    }),
                )
        } else {
            container.opacity(0.6)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TextInput;

    #[test]
    fn double_click_selects_only_the_clicked_run() {
        let text = "Red  Équipe-二";
        for (index, expected) in [
            (0, "Red"),
            (3, "  "),
            (5, "Équipe"),
            (12, "-"),
            (text.len(), "二"),
        ] {
            assert_eq!(&text[TextInput::word_at(text, index)], expected);
        }
        assert_eq!(TextInput::word_at("", 0), 0..0);
    }
}
