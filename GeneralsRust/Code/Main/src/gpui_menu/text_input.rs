//! Single-line editing for the native menu. The engine owns committed values.
use super::{MenuText, MenuTextEdit};
use gpui_kit::base::Theme;
use gpui_kit::prelude::*;
use gpui_kit::{
    self as gpui,
    Bounds, ClipboardItem, Context, ElementInputHandler, EntityInputHandler, FocusHandle,
    KeyDownEvent, MouseButton, Pixels, Point, ShapedLine, SharedString, TextAlign, TextRun, UTF16Selection,
    UnderlineStyle, Window, canvas, div, fill, point, px, size,
};
use std::ops::Range;

pub(super) struct TextInput {
    field: MenuText,
    value: String,
    anchor: usize,
    cursor: usize,
    marked: Option<Range<usize>>,
    focus: FocusHandle,
    display: Option<(Point<Pixels>, ShapedLine)>,
}

impl TextInput {
    pub fn new(field: &MenuText, focus: FocusHandle) -> Self {
        let cursor = field.value.len();
        Self {
            field: field.clone(),
            value: field.value.clone(),
            anchor: cursor,
            cursor,
            marked: None,
            focus,
            display: None,
        }
    }

    pub fn sync(&mut self, field: &MenuText, cx: &mut Context<Self>) {
        if &self.field == field {
            return;
        }
        if self.field.value != field.value || !field.enabled {
            self.value.clone_from(&field.value);
            self.cursor = self.value.len();
            self.anchor = self.cursor;
            self.marked = None;
        }
        self.field = field.clone();
        cx.notify();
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

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked.is_some() || !self.field.enabled {
            return;
        }
        let key = &event.keystroke;
        let range = self.selection();
        match (key.modifiers.platform, key.key.as_str()) {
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
                    self.previous()..self.cursor
                } else {
                    range
                };
                self.commit(range, "", cx);
            }
            (_, "delete") => {
                let range = if range.is_empty() {
                    self.cursor..self.next()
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
        let (origin, line) = self.display.as_ref()?;
        let index = line
            .closest_index_for_x(position.x - origin.x)
            .min(self.value.len());
        Some(self.to_utf16(index))
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Theme::global(cx).tokens.colors;
        let entity = cx.entity();
        let focus = self.focus.clone();
        let enabled = self.field.enabled;
        let style = window.text_style();
        let body = canvas(
            {
                let entity = entity.clone();
                move |bounds, window, cx| {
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
                    let scroll = (caret - (bounds.size.width - px(2.)).max(px(0.))).max(px(0.));
                    let origin = point(bounds.left() - scroll, bounds.top());
                    (origin, line, input.selection(), caret)
                }
            },
            move |bounds, (origin, line, selection, caret), window, cx| {
                let focus = entity.read(cx).focus.clone();
                if enabled && focus.is_focused(window) {
                    window.handle_input(
                        &focus,
                        ElementInputHandler::new(bounds, entity.clone()),
                        cx,
                    );
                    let (start, width) = if selection.is_empty() {
                        (caret, px(1.))
                    } else {
                        let left = line.x_for_index(selection.start);
                        (left, line.x_for_index(selection.end) - left)
                    };
                    window.paint_quad(fill(
                        Bounds::new(
                            point(origin.x + start, origin.y),
                            size(width, bounds.size.height),
                        ),
                        colors.selection,
                    ));
                }
                if let Err(error) =
                    line.paint(origin, window.line_height(), TextAlign::Left, None, window, cx)
                {
                    log::debug!("Could not draw menu input: {error}");
                }
                entity.update(cx, |input, _| input.display = Some((origin, line)));
            },
        )
        .w_full()
        .h(window.line_height());
        let container = div()
            .id(SharedString::from(self.field.name.clone()))
            .bg(colors.input)
            .rounded_md()
            .px_3()
            .py_2()
            .when(self.field.name == "SkirmishGameOptionsMenu.wnd:TextEntryPlayerName", |cell| {
                cell.rounded_none().px_2().py_1().bg(gpui::rgba(0x00000000))
            })
            .overflow_hidden()
            .child(body);
        if enabled {
            container
                .track_focus(&focus)
                .tab_index(0)
                .focus(|style| style.bg(colors.secondary))
                .on_key_down(cx.listener(Self::key))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|input, event: &gpui::MouseDownEvent, window, cx| {
                        input.focus.focus(window, cx);
                        if input.marked.is_none() {
                            if let Some((origin, line)) = &input.display {
                                input.cursor = line
                                    .closest_index_for_x(event.position.x - origin.x)
                                    .min(input.value.len());
                                if !event.modifiers.shift {
                                    input.anchor = input.cursor;
                                }
                            }
                        }
                        cx.notify();
                    }),
                )
        } else {
            container
        }
    }
}
