//! GPUI layout for the skirmish lobby and map browser.

use super::{MenuAction, MenuControl, MenuRow, MenuScreen};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{
    AnyElement, FontWeight, ObjectFit, SharedString, base::ColorTokens, div, img, prelude::*, px,
    rgba,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct BattleHonor {
    #[serde(skip)]
    pub image_name: String,
    pub image: Option<PathBuf>,
    pub label: String,
    pub earned: bool,
}

struct HonorTooltip(SharedString, bool);

impl gpui_kit::Render for HonorTooltip {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        div()
            .max_w(px(280.))
            .rounded_sm()
            .border_1()
            .border_color(if self.1 {
                rgba(0xe0b86ccc)
            } else {
                rgba(0x5268d899)
            })
            .px_3()
            .py_2()
            .bg(rgba(0x07101ef7))
            .shadow_md()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(if self.1 {
                        rgba(0xe0b86cff)
                    } else {
                        rgba(0x93a4baff)
                    })
                    .child(if self.1 { "EARNED HONOR" } else { "LOCKED HONOR" }),
            )
            .child(
                div()
                    .text_color(gpui_kit::rgb(0xffffff))
                    .text_sm()
                    .child(self.0.clone()),
            )
    }
}

pub(super) fn render_honors(honors: &[BattleHonor]) -> AnyElement {
    let earned_count = honors.iter().filter(|honor| honor.earned).count();
    div()
        .flex()
        .flex_col()
        .gap_1()
        .w_full()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0x93a4baff))
                        .child("BATTLE HONORS"),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xe0b86cff))
                        .child(SharedString::from(format!("{earned_count}/{}", honors.len()))),
                ),
        )
        .child(
            div()
                .grid()
                .grid_cols(6)
                .gap_1()
                .w_full()
                .p_2()
                .rounded_sm()
                .border_1()
                .border_color(rgba(0x5268d855))
                .bg(rgba(0x091323cc))
                .children(honors.iter().enumerate().map(|(index, honor)| {
                    let label = SharedString::from(honor.label.clone());
                    let earned = honor.earned;
                    let cell = div()
                        .id(("battle-honor", index))
                        .flex()
                        .justify_center()
                        .items_center()
                        .size(px(34.))
                        .rounded_sm()
                        .border_1()
                        .border_color(if earned {
                            rgba(0xe0b86c88)
                        } else {
                            rgba(0x5268d828)
                        })
                        .bg(if earned {
                            rgba(0x1a273bcc)
                        } else {
                            rgba(0x09111f88)
                        })
                        .hover(|style| style.border_color(rgba(0x7acef5cc)))
                        .tooltip(move |_, cx| {
                            cx.new(|_| HonorTooltip(label.clone(), earned)).into()
                        });
                    if let Some(path) = honor.image.as_deref() {
                        cell.child(
                            img(path)
                                .size(px(28.))
                                .object_fit(ObjectFit::Contain)
                                .opacity(if earned { 1. } else { 0.35 }),
                        )
                    } else {
                        cell.text_xs()
                            .truncate()
                            .child(SharedString::from(honor.label.clone()))
                    }
                })),
        )
        .into_any_element()
}

pub(super) fn render_stats(stats: &[(String, String)], colors: &ColorTokens) -> AnyElement {
    div()
        .grid()
        .grid_cols(2)
        .gap_2()
        .w_full()
        .p_2()
        .rounded_sm()
        .border_1()
        .border_color(rgba(0x5268d844))
        .bg(rgba(0x091323b8))
        .children(stats.iter().map(|(label, value)| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(rgba(0x5268d828))
                .text_sm()
                .child(
                    div()
                        .text_color(colors.muted_foreground)
                        .child(SharedString::from(label.clone())),
                )
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.foreground)
                        .child(SharedString::from(value.clone())),
                )
        }))
        .into_any_element()
}

pub(super) fn render(
    screen: &MenuScreen,
    backdrop: super::shell_style::StageBackdrop<'_>,
    colors: &ColorTokens,
    mut control: impl FnMut(usize, MenuRow<'_>) -> AnyElement,
) -> impl IntoElement {
    let map_browser = screen.layout == "skirmishmapselectmenu.wnd";
    let mut title = None;
    let mut main = Vec::new();
    let mut captions = Vec::new();
    let mut map = Vec::new();
    let mut honors = Vec::new();
    let mut settings = Vec::new();
    let mut official = Vec::new();
    let mut unofficial = Vec::new();
    let mut primary = Vec::new();
    let mut footer = Vec::new();
    for (index, row) in screen.rows().into_iter().enumerate() {
        let entries = match &row {
            MenuRow::Control(MenuControl::ScreenTitle(text)) => {
                title.get_or_insert_with(|| SharedString::from(text.clone()));
                continue;
            }
            MenuRow::Control(MenuControl::MapCaption(_)) => &mut captions,
            MenuRow::Control(MenuControl::MapPreview(_)) => &mut map,
            MenuRow::Control(MenuControl::BattleHonors(_)) => &mut honors,
            MenuRow::Control(MenuControl::Slider(slider))
                if slider.name.ends_with(":SliderGameSpeed") =>
            {
                &mut settings
            }
            MenuRow::Control(MenuControl::Choices(choice))
                if choice.name.ends_with(":ComboBoxStartingCash") =>
            {
                &mut settings
            }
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
                Some("ButtonReset") => &mut honors,
                Some("CheckboxLimitSuperweapons") => &mut settings,
                Some("RadioButtonSystemMaps") => &mut official,
                Some("RadioButtonUserMaps") => &mut unofficial,
                Some("ButtonStart" | "ButtonOK") => &mut primary,
                Some("ButtonBack") => &mut footer,
                _ => &mut main,
            },
            _ => &mut main,
        };
        entries.push(control(index, row));
    }
    let filters: Vec<_> = official.into_iter().chain(unofficial).collect();
    let border = rgba(0x5268d8b8);
    let actions = div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap_3()
        .bg(rgba(0x0a1527eb))
        .when(map_browser, |row| {
            row.justify_end()
                .px_5()
                .py_3()
                .border_t_1()
                .border_color(border)
        })
        .when(!map_browser, |row| {
            row.justify_between()
                .px_5()
                .py_3()
                .border_t_1()
                .border_color(border)
        })
        .children(if map_browser {
            footer.into_iter().chain(primary).collect::<Vec<_>>()
        } else {
            primary.into_iter().chain(footer).collect::<Vec<_>>()
        });
    let base = div().relative().size_full();
    let base = match backdrop {
        super::shell_style::StageBackdrop::Solid => base.bg(colors.background),
        super::shell_style::StageBackdrop::Image(path) => base.bg(colors.background).child(
            img(path)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover),
        ),
        super::shell_style::StageBackdrop::Live3D => base,
    };
    base.child(div().absolute().inset_0().bg(rgba(0x04091366)))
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
                .items_center()
                .gap_3()
                .px(px(42.))
                .py(px(28.))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .w_full()
                        .min_h(px(0.))
                        .when(map_browser, |pane| pane.max_w(px(860.)).my_4())
                        .flex_col()
                        .border_1()
                        .border_t_2()
                        .border_color(border)
                        .bg(rgba(0x060d18f0))
                        .shadow_lg()
                        .children(title.map(|title| {
                            div()
                                .flex()
                                .flex_shrink_0()
                                .items_center()
                                .justify_between()
                                .px_5()
                                .py_3()
                                .bg(rgba(0x0d1b31ea))
                                .border_b_1()
                                .border_color(border)
                                .child(
                                    div()
                                        .text_xl()
                                        .text_color(colors.foreground)
                                        .font_weight(FontWeight::BOLD)
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(colors.muted_foreground)
                                        .child("ESC to go back"),
                                )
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
                                        .gap_3()
                                        .children((!filters.is_empty()).then(|| {
                                            div()
                                                .flex()
                                                .gap_2()
                                                .border_b_1()
                                                .border_color(rgba(0x5268d850))
                                                .children(filters)
                                        }))
                                        .child(
                                            // Outer non-scrolling wrapper holds border/bg/rounded so borders never scroll off.
                                            div()
                                                .flex()
                                                .flex_1()
                                                .min_h(px(0.))
                                                .flex_col()
                                                .overflow_hidden()
                                                .when(map_browser, |list| {
                                                    list.border_1()
                                                        .border_color(rgba(0x5268d844))
                                                        .bg(rgba(0x081120cc))
                                                        .rounded_sm()
                                                })
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_1()
                                                        .min_h(px(0.))
                                                        .flex_col()
                                                        .when(!map_browser, |list| list.gap_2())
                                                        .overflow_y_scrollbar()
                                                        .id(("skirmish-settings", usize::from(map_browser)))
                                                        .children(main),
                                                ),
                                        )
                                        .children((!settings.is_empty()).then(|| {
                                            div()
                                                .flex()
                                                .flex_shrink_0()
                                                .flex_col()
                                                .gap_2()
                                                .p_3()
                                                .rounded_sm()
                                                .border_1()
                                                .border_color(rgba(0x5268d855))
                                                .bg(rgba(0x091323d8))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(rgba(0xe0b86cff))
                                                        .child("MATCH RULES"),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_wrap()
                                                        .items_end()
                                                        .gap_3()
                                                        .children(settings.into_iter().map(
                                                            |control| {
                                                                div()
                                                                    .min_w(px(176.))
                                                                    .flex_1()
                                                                    .child(control)
                                                            },
                                                        )),
                                                )
                                        })),
                                )
                                .children(
                                    (!map.is_empty() || !captions.is_empty() || !honors.is_empty())
                                        .then(|| {
                                            // Outer non-scrolling card holds border/bg/rounded; inner child scrolls.
                                            div()
                                                .w(px(278.))
                                                .min_h(px(0.))
                                                .flex_shrink_0()
                                                .flex()
                                                .flex_col()
                                                .overflow_hidden()
                                                .rounded_sm()
                                                .border_1()
                                                .border_color(rgba(0x5268d844))
                                                .bg(rgba(0x081222cc))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_1()
                                                        .min_h(px(0.))
                                                        .flex_col()
                                                        .items_center()
                                                        .gap_2()
                                                        .p_3()
                                                        .overflow_y_scrollbar()
                                                        .id(("skirmish-sidebar", usize::from(map_browser)))
                                                        .children(captions)
                                                        .children(map)
                                                        .children(honors),
                                                )
                                        }),
                                ),
                        )
                        .child(actions),
                ),
        )
}
