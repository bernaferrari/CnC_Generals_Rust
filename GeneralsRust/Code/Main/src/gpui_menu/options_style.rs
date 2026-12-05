//! Responsive layout for the authored Options groups.

use gpui_kit::base::ColorTokens;
use gpui_kit::{
    AnyElement, FontWeight, IntoElement, SharedString, div, prelude::*, px, relative, rgba,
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
    backdrop: Option<&Path>,
    colors: &ColorTokens,
    mut control: impl FnMut(usize) -> Option<AnyElement>,
) -> impl IntoElement {
    let mut primary = div().flex().flex_wrap().gap_3();
    let mut secondary = div().flex().flex_col().gap_3();
    for section in &layout.sections {
        let panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .border_1()
            .border_color(colors.border)
            .bg(rgba(0x101923de))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.primary)
                    .child(SharedString::from(section.heading.clone())),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(section.rows.iter().filter_map(|row| {
                        let element = control(row.index)?;
                        Some(
                            div()
                                .w(if row.compact {
                                    relative(0.48)
                                } else {
                                    relative(1.0)
                                })
                                .flex()
                                .flex_col()
                                .gap_1()
                                .children(row.caption.as_ref().map(|caption| {
                                    div().text_sm().child(SharedString::from(caption.clone()))
                                }))
                                .child(element),
                        )
                    })),
            );
        match section.area {
            OptionsArea::Display | OptionsArea::Audio => {
                primary = primary.child(panel.flex_1().min_w(px(240.)));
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
            .p_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(820.))
                    .max_w_full()
                    .max_h_full()
                    .bg(rgba(0x101923f2))
                    .border_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .px_5()
                            .py_3()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .border_b_1()
                            .border_color(colors.border)
                            .child(SharedString::from(layout.title.clone())),
                    )
                    .child(
                        div()
                            .id("options-sections")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .p_4()
                            .child(primary)
                            .child(secondary),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_3()
                            .flex_wrap()
                            .px_4()
                            .py_2()
                            .border_t_1()
                            .border_color(colors.border)
                            .children(layout.version.as_ref().map(|version| {
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(SharedString::from(version.clone()))
                            }))
                            .children(layout.footer.iter().filter_map(|index| control(*index))),
                    ),
            ),
    )
}
