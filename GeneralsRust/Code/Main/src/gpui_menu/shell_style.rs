//! Shared composition for the main menu and its shell navigation screens.

use super::MenuImage;
use gpui_kit::base::ColorTokens;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{FontWeight, IntoElement, ObjectFit, div, img, prelude::*, px, relative, rgba};

#[derive(Clone, Copy)]
pub(super) enum StageBackdrop<'a> {
    Solid,
    Image(&'a MenuImage),
    Live3D,
}

pub(super) fn render(
    controls: impl IntoElement,
    backdrop: StageBackdrop<'_>,
    logo: Option<&MenuImage>,
    colors: &ColorTokens,
) -> impl IntoElement {
    stage(backdrop, colors).child(
        div()
            .relative()
            .flex()
            .justify_end()
            .items_start()
            .size_full()
            .px(px(44.))
            .py(px(38.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(336.))
                    .max_w(relative(0.92))
                    .max_h_full()
                    .gap_3()
                    .children(logo.map(|path| {
                        div().w_full().px_2().py_1().flex().justify_center().child(
                            img(path)
                                .w_full()
                                .h(px(116.))
                                .object_fit(ObjectFit::Contain),
                        )
                    }))
                    .children(logo.is_none().then(|| {
                        div()
                            .px_3()
                            .py_2()
                            .border_l_2()
                            .border_color(rgba(0xe0b86cff))
                            .bg(rgba(0x071120cc))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(0xe0b86cff))
                                    .child("COMMAND & CONQUER"),
                            )
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(colors.foreground)
                                    .child("GENERALS: ZERO HOUR"),
                            )
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h(px(0.))
                            .flex_col()
                            .overflow_hidden()
                            .border_1()
                            .border_t_2()
                            .border_color(rgba(0x5268d8cc))
                            .bg(rgba(0x081324e6))
                            .shadow_lg()
                            .child(
                                div()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .p_3()
                                    .overflow_y_scrollbar()
                                    .id("shell-command-panel")
                                    .child(controls),
                            ),
                    ),
            ),
    )
}

pub(super) fn stage(backdrop: StageBackdrop<'_>, colors: &ColorTokens) -> gpui_kit::Div {
    let base = div().relative().size_full().overflow_hidden();
    let base = match backdrop {
        StageBackdrop::Solid => base.bg(colors.background),
        StageBackdrop::Image(path) => base.child(
            img(path)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover),
        ),
        StageBackdrop::Live3D => base,
    };
    base.child(div().absolute().inset_0().bg(rgba(0x050b1670)))
}

/// Compact mode keeps the navigation rail inside a 600-point window.
/// Longer translated menus scroll independently of the logo.
pub(super) fn command_rail(
    controls: impl IntoElement,
    backdrop: StageBackdrop<'_>,
    logo: Option<&MenuImage>,
    colors: &ColorTokens,
    compact: bool,
) -> impl IntoElement {
    use gpui_kit::{linear_color_stop, linear_gradient};
    let logo_height = if compact { 86. } else { 124. };
    let inset = if compact { 32. } else { 52. };
    stage(backdrop, colors)
        .child(div().absolute().inset_0().bg(linear_gradient(
            90.,
            linear_color_stop(rgba(0x030b1600), 0.36),
            linear_color_stop(rgba(0x030b16b0), 1.),
        )))
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_end()
                .px(px(inset))
                .py(px(inset))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w(px(if compact { 304. } else { 350. }))
                        .max_w_full()
                        .max_h_full()
                        .gap(px(if compact { 14. } else { 24. }))
                        .children(logo.map(|path| {
                            img(path)
                                .flex_shrink_0()
                                .w_full()
                                .h(px(logo_height))
                                .object_fit(ObjectFit::Contain)
                        }))
                        .children(logo.is_none().then(|| {
                            div()
                                .flex_shrink_0()
                                .text_center()
                                .text_color(colors.foreground)
                                .font_weight(FontWeight::BOLD)
                                .text_2xl()
                                .child("GENERALS")
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(rgba(0xf2cd85ff))
                                        .child("ZERO HOUR"),
                                )
                        }))
                        .child(
                            super::console::panel(
                                div()
                                    .min_h(px(0.))
                                    .p(px(6.))
                                    .overflow_y_scrollbar()
                                    .id("shell-navigation")
                                    .child(controls),
                            )
                            .min_h(px(0.)),
                        ),
                ),
        )
}

pub(super) fn command_label(
    name: &str,
    text: &str,
    enabled: bool,
    resume: Option<&super::SavePreview>,
    emblem: Option<&MenuImage>,
) -> gpui_kit::Div {
    use gpui_kit::{SharedString, component::Icon};
    let resume = resume.filter(|_| name == "ButtonContinue");
    let (icon, onward) = match name {
        "ButtonSinglePlayer" => ("icons/play.svg", true),
        "ButtonSave" => ("icons/save.svg", true),
        "ButtonContinue" | "ButtonReturn" => ("icons/play.svg", false),
        "ButtonRestart" => ("icons/rotate-cw.svg", false),
        "ButtonSaveLoad" => ("icons/folder-open.svg", true),
        "ButtonMultiplayer" | "ButtonMultiPlayer" => ("icons/globe.svg", true),
        "ButtonLoad" | "ButtonLoadGame" | "ButtonLoadReplay" => ("icons/folder-open.svg", true),
        "ButtonOptions" => ("icons/settings-2.svg", true),
        "ButtonCredits" => ("icons/file-text.svg", false),
        "ButtonExit" | "ButtonQuit" | "ButtonExitGame" => ("icons/close.svg", false),
        "ButtonBack"
        | "ButtonCancel"
        | "ButtonDiffBack"
        | "ButtonLoadReplayBack"
        | "ButtonSingleBack"
        | "ButtonMultiBack" => ("icons/arrow-left.svg", false),
        "ButtonUSA" | "ButtonChina" | "ButtonGLA" => ("icons/flag.svg", true),
        "ButtonCampaign" => ("icons/flag.svg", true),
        "ButtonTRAINING" => ("icons/play.svg", false),
        "ButtonOnline" | "ButtonNetwork" => ("icons/globe.svg", true),
        "ButtonReplay" | "ButtonReplays" => ("icons/rotate-cw.svg", true),
        "ButtonSkirmish" | "ButtonChallenge" => ("icons/map.svg", true),
        _ => ("icons/chevron-right.svg", false),
    };
    div()
        .w_full()
        .min_w(px(0.))
        .flex()
        .items_center()
        .justify_start()
        .text_left()
        .gap_3()
        .child(
            div()
                .w(px(20.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .children(emblem.map(|path| {
                    img(path)
                        .flex_none()
                        .size(px(32.))
                        .object_fit(ObjectFit::Contain)
                }))
                .children(
                    emblem
                        .is_none()
                        .then(|| Icon::default().path(icon).size(px(18.))),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .flex()
                .flex_col()
                .child(SharedString::from(text.to_owned()))
                .when_some(resume, |label, save| {
                    label.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w(px(0.))
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(0xc0d1e2ff))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .truncate()
                                    .child(SharedString::from(save.map.clone())),
                            )
                            .children(save.elapsed.map(|elapsed| {
                                div()
                                    .flex_none()
                                    .text_color(rgba(0x9fb4caff))
                                    .child(SharedString::from(super::match_clock(elapsed)))
                            })),
                    )
                }),
        )
        .children(resume.and_then(|save| save.image.as_ref()).map(|path| {
            div()
                .flex_none()
                .relative()
                .w(px(68.))
                .h(px(40.))
                .rounded(px(3.))
                .overflow_hidden()
                .border_1()
                .border_color(rgba(0xead09a80))
                .child(img(path).size_full().object_fit(ObjectFit::Cover))
        }))
        .children((onward && enabled).then(|| {
            Icon::default()
                .path("icons/chevron-right.svg")
                .size(px(16.))
        }))
}
