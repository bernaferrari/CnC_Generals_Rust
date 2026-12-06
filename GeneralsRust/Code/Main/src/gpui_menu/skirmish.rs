//! GPUI layout for the skirmish lobby and map browser.

use super::{MenuAction, MenuControl, MenuRow, MenuScreen};
use gpui_kit::{
    AnyElement, FontWeight, ObjectFit, SharedString, base::ColorTokens, div, img, prelude::*, px,
    rgba,
};
use std::path::Path;

pub(super) fn render(
    screen: &MenuScreen,
    backdrop: Option<&Path>,
    colors: &ColorTokens,
    mut control: impl FnMut(usize, MenuRow<'_>) -> AnyElement,
) -> impl IntoElement {
    let mut title = None;
    let mut main = Vec::new();
    let mut captions = Vec::new();
    let mut map = Vec::new();
    let mut filters = Vec::new();
    let mut footer = Vec::new();
    for (index, row) in screen.rows().into_iter().enumerate() {
        let entries = match &row {
            MenuRow::Control(MenuControl::ScreenTitle(text)) => {
                title.get_or_insert_with(|| SharedString::from(text.clone()));
                continue;
            }
            MenuRow::Control(MenuControl::MapCaption(_)) => &mut captions,
            MenuRow::Control(MenuControl::MapPreview(_)) => &mut map,
            MenuRow::Control(MenuControl::Text(entry))
                if entry.name.ends_with(":TextEntryMapDisplay") =>
            {
                &mut map
            }
            MenuRow::Control(MenuControl::Action {
                action: MenuAction::Press(name),
                ..
            }) => match name.rsplit(':').next() {
                Some("ButtonSelectMap") => &mut map,
                Some("RadioButtonSystemMaps" | "RadioButtonUserMaps") => &mut filters,
                Some("ButtonStart" | "ButtonOK" | "ButtonBack") => &mut footer,
                _ => &mut main,
            },
            _ => &mut main,
        };
        entries.push(control(index, row));
    }
    let border = rgba(0x5268d8b8);
    div()
        .relative()
        .size_full()
        .children(backdrop.map(|path| {
            img(path)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
        }))
        .children(screen.frame_art.as_deref().map(|path| {
            img(path)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Fill)
        }))
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .gap_3()
                .px(px(46.))
                .py(px(30.))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h(px(0.))
                        .flex_col()
                        .border_1()
                        .border_color(border)
                        .bg(rgba(0x060d18ed))
                        .children(title.map(|title| {
                            div()
                                .px_4()
                                .py_2()
                                .border_b_1()
                                .border_color(border)
                                .text_xl()
                                .text_color(colors.foreground)
                                .font_weight(FontWeight::MEDIUM)
                                .child(title)
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_h(px(0.))
                                .gap_4()
                                .p_4()
                                .child(
                                    div()
                                        .flex()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .flex_col()
                                        .gap_2()
                                        .children(
                                            (!filters.is_empty())
                                                .then(|| div().flex().gap_2().children(filters)),
                                        )
                                        .child(
                                            div()
                                                .id("skirmish-settings")
                                                .flex()
                                                .flex_1()
                                                .min_h(px(0.))
                                                .flex_col()
                                                .gap_2()
                                                .overflow_y_scroll()
                                                .children(main),
                                        ),
                                )
                                .children((!map.is_empty() || !captions.is_empty()).then(|| {
                                    div()
                                        .w(px(250.))
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap_2()
                                        .children(captions)
                                        .children(map)
                                })),
                        ),
                )
                .child(div().flex().justify_between().gap_3().children(footer)),
        )
}
