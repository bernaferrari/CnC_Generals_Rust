//! Responsive layout for the authored Options groups.

use gpui_kit::base::ColorTokens;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{
    AnyElement, FontWeight, IntoElement, SharedString, div, prelude::*, px, rgba,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub(crate) enum OptionsArea {
    Display,
    Audio,
    Controls,
    Network,
    Advanced,
    Footer,
}

impl OptionsArea {
    pub(crate) fn heading_key(self) -> &'static str {
        match self {
            Self::Display => "GUI:DisplayOptions",
            Self::Audio => "GUI:AudioOptions",
            Self::Controls => "GUI:ControlOptions",
            Self::Network => "GUI:NetworkOptions",
            Self::Advanced => "GUI:AdvanceDisplayOptions",
            Self::Footer => "",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct OptionsRow {
    pub index: usize,
    pub caption: Option<String>,
    pub compact: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct OptionsSection {
    pub area: OptionsArea,
    pub heading: String,
    pub rows: Vec<OptionsRow>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct OptionsLayout {
    pub title: String,
    pub sections: Vec<OptionsSection>,
    pub footer: Vec<usize>,
    pub version: Option<String>,
}

pub(super) fn render(
    layout: &OptionsLayout,
    backdrop: super::shell_style::StageBackdrop<'_>,
    colors: &ColorTokens,
    mut control: impl FnMut(usize) -> Option<AnyElement>,
) -> impl IntoElement {
    let border = rgba(0x5268d8b8);
    let mut primary = div().flex().flex_wrap().gap_3();
    let mut secondary = div().flex().flex_col().gap_3();
    for section in &layout.sections {
        let mut full_rows = Vec::new();
        let mut compact_rows = Vec::new();
        for row in &section.rows {
            let Some(element) = control(row.index) else {
                continue;
            };
            let cell = div()
                .flex()
                .flex_col()
                .gap_1()
                .children(row.caption.as_ref().map(|caption| {
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.muted_foreground)
                        .child(SharedString::from(caption.clone()))
                }))
                .child(element);
            if row.compact {
                compact_rows.push(cell);
            } else {
                full_rows.push(cell);
            }
        }

        let panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_sm()
            .border_1()
            .border_color(rgba(0x5268d866))
            .bg(rgba(0x0b1526e4))
            .child(
                div()
                    .pb_1()
                    .border_b_1()
                    .border_color(rgba(0x5268d844))
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(0xe0b86cff))
                    .child(SharedString::from(section.heading.to_uppercase())),
            )
            .children((!full_rows.is_empty()).then(|| {
                div().flex().flex_col().gap_3().children(full_rows)
            }))
            .children((!compact_rows.is_empty()).then(|| {
                // True 2-column grid prevents awkward 48%-width wrap gaps.
                div()
                    .grid()
                    .grid_cols(2)
                    .gap_2()
                    .children(compact_rows)
            }));

        match section.area {
            OptionsArea::Display | OptionsArea::Audio => {
                primary = primary.child(panel.flex_1().min_w(px(280.)));
            }
            _ => secondary = secondary.child(panel),
        }
    }

    super::shell_style::stage(backdrop, colors).child(
        div()
            .relative()
            .size_full()
            .flex()
            .justify_center()
            .items_center()
            .px(px(42.))
            .py(px(30.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(880.))
                    .max_w_full()
                    .max_h_full()
                    .bg(rgba(0x07101ef2))
                    .border_1()
                    .border_t_2()
                    .border_color(border)
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_between()
                            .px_5()
                            .py_3()
                            .bg(rgba(0x0d1b31e8))
                            .border_b_1()
                            .border_color(border)
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(colors.foreground)
                                    .child(SharedString::from(layout.title.clone())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child("ESC to go back"),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .p_4()
                            .overflow_y_scrollbar()
                            .id((
                                "options-sections",
                                usize::from(
                                    layout
                                        .sections
                                        .iter()
                                        .any(|s| s.area == OptionsArea::Advanced),
                                ),
                            ))
                            .child(primary)
                            .child(secondary),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .flex_wrap()
                            .px_5()
                            .py_3()
                            .bg(rgba(0x0b1628ea))
                            .border_t_1()
                            .border_color(border)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .children(layout.version.as_ref().map(|version| {
                                        SharedString::from(version.clone())
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .children(layout.footer.iter().filter_map(|index| control(*index))),
                            ),
                    ),
            ),
    )
}
