//! Shared look for the in-game console and the panels it opens.
//!
//! One visual language, taken from the bottom dock: gunmetal rims around
//! dark teal glass, a teal header band, glass keys with a black edge that
//! light cyan on hover and gold when chosen, and gold primary actions.
//! Panels built from these pieces match the HUD instead of a web page.

use gpui_kit::prelude::*;
use gpui_kit::{
    Div, FontWeight, SharedString, Stateful, div, linear_color_stop, linear_gradient, px, rgba,
};

/// Headline text on glass.
pub(crate) const TEXT: u32 = 0xe8f4faff;
/// Secondary text on glass.
pub(crate) const MUTED: u32 = 0x9fc3d6ff;
/// Accent for ranks, costs and anything the player can spend.
pub(crate) const GOLD: u32 = 0xffd68cff;
/// Edge of a chosen key.
pub(crate) const GOLD_EDGE: u32 = 0xffcf4aff;
/// Edge of a hovered key.
pub(crate) const CYAN_EDGE: u32 = 0x8fe3ffff;
/// Edge of an owned or completed item.
pub(crate) const TEAL_EDGE: u32 = 0x3fae86ff;
/// Glowing hairline used between sections.
pub(crate) const RULE: u32 = 0x3fb9d6ff;

/// A panel: a gunmetal rim with a dark inner edge around teal glass. Size
/// and place the returned element; its glass is a column for the content.
pub(crate) fn panel(content: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .p(px(3.))
        .rounded(px(3.))
        .border_1()
        .border_color(rgba(0x0a0d10ff))
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0x5a666dff), 0.),
            linear_color_stop(rgba(0x262e33ff), 1.),
        ))
        .shadow_lg()
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .rounded(px(2.))
                .border_1()
                .border_color(rgba(0x000000ff))
                .bg(rgba(0x061017fa))
                .text_color(rgba(TEXT))
                .child(content),
        )
}

/// The teal band across the top of a panel, title in capitals with an
/// optional line under it. Add buttons or readouts as further children;
/// they sit on the right.
pub(crate) fn header(title: impl Into<SharedString>, subtitle: Option<String>) -> Div {
    let title: SharedString = title.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .px(px(16.))
        .py(px(10.))
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0x23627bff), 0.),
            linear_color_stop(rgba(0x0e3246ff), 1.),
        ))
        .border_b_1()
        .border_color(rgba(0x000000ff))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(17.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(TEXT))
                        .child(SharedString::from(title.to_uppercase())),
                )
                .children(subtitle.map(|line| {
                    div()
                        .text_size(px(11.))
                        .line_height(px(14.))
                        .text_color(rgba(0xb9dbe8ff))
                        .child(line)
                })),
        )
}

/// A hairline that glows in the middle and fades out at both ends.
pub(crate) fn rule(color: u32) -> Div {
    let clear = color & 0xffff_ff00;
    div()
        .w_full()
        .h(px(1.))
        .flex_none()
        .flex()
        .child(div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(rgba(clear), 0.),
            linear_color_stop(rgba(color), 1.),
        )))
        .child(div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(rgba(color), 0.),
            linear_color_stop(rgba(clear), 1.),
        )))
}

/// Glass fill of a key, tinted gold when chosen. Nearly flat: a strong
/// vertical ramp reads as a cheap web button.
pub(crate) fn glass(chosen: bool) -> gpui_kit::Background {
    linear_gradient(
        180.,
        linear_color_stop(rgba(if chosen { 0x2c2410ff } else { 0x0e1f27ff }), 0.),
        linear_color_stop(rgba(if chosen { 0x251e0cff } else { 0x0b1920ff }), 1.),
    )
}

/// Hover fill for a glass key.
pub(crate) fn glass_hot(chosen: bool) -> gpui_kit::Background {
    linear_gradient(
        180.,
        linear_color_stop(rgba(if chosen { 0x3a2f12ff } else { 0x13303aff }), 0.),
        linear_color_stop(rgba(if chosen { 0x33290fff } else { 0x102832ff }), 1.),
    )
}

/// A glass key: black edge, cyan on hover, gold edge and tint when
/// `chosen`. Interactive; give it content and a click handler.
pub(crate) fn key(id: impl Into<gpui_kit::ElementId>, chosen: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .rounded(px(2.))
        .border_1()
        .border_color(rgba(if chosen { GOLD_EDGE } else { 0x000000e0 }))
        .bg(glass(chosen))
        .cursor_pointer()
        .hover(move |d| d.border_color(rgba(if chosen { 0xfff0b0ff } else { CYAN_EDGE })))
}

/// A gold primary action, such as Close, Continue or Start.
pub(crate) fn action(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(32.))
        .px(px(16.))
        .rounded(px(2.))
        .border_1()
        .border_color(rgba(0xc9a24aff))
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0x3a2e0fff), 0.),
            linear_color_stop(rgba(0x31270cff), 1.),
        ))
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgba(GOLD))
        .cursor_pointer()
        .hover(|d| {
            d.border_color(rgba(0xffe7a8ff)).bg(linear_gradient(
                180.,
                linear_color_stop(rgba(0x4c3c14ff), 0.),
                linear_color_stop(rgba(0x433510ff), 1.),
            ))
        })
        .child(SharedString::from(label.to_uppercase()))
}
