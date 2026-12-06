//! GPUI layout for the skirmish lobby and map browser.

use super::{MenuAction, MenuControl, MenuRow, MenuScreen};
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

struct HonorTooltip(SharedString);

impl gpui_kit::Render for HonorTooltip {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        div()
            .max_w(px(280.))
            .rounded_sm()
            .px_2()
            .py_1()
            .bg(rgba(0x0b1422f5))
            .text_color(gpui_kit::rgb(0xffffff))
            .text_sm()
            .child(self.0.clone())
    }
}

pub(super) fn render_honors(honors: &[BattleHonor]) -> AnyElement {
    div()
        .grid()
        .grid_cols(6)
        .gap_2()
        .w_full()
        .children(honors.iter().enumerate().map(|(index, honor)| {
            let label = SharedString::from(honor.label.clone());
            let cell = div()
                .id(("battle-honor", index))
                .flex()
                .justify_center()
                .items_center()
                .min_h(px(32.))
                .tooltip(move |_, cx| cx.new(|_| HonorTooltip(label.clone())).into());
            if let Some(path) = honor.image.as_deref() {
                cell.child(
                    img(path)
                        .size(px(30.))
                        .object_fit(ObjectFit::Contain)
                        .opacity(if honor.earned { 1. } else { 0.48 }),
                )
            } else {
                cell.text_xs()
                    .truncate()
                    .child(SharedString::from(honor.label.clone()))
            }
        }))
        .into_any_element()
}

pub(super) fn render_stats(stats: &[(String, String)], colors: &ColorTokens) -> AnyElement {
    div()
        .grid()
        .grid_cols(2)
        .gap_2()
        .w_full()
        .children(stats.iter().map(|(label, value)| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(rgba(0x5268d834))
                .text_sm()
                .child(
                    div()
                        .text_color(colors.muted_foreground)
                        .child(SharedString::from(label.clone())),
                )
                .child(SharedString::from(value.clone()))
        }))
        .into_any_element()
}

pub(super) fn render(
    screen: &MenuScreen,
    backdrop: Option<&Path>,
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
        .gap_3()
        .when(map_browser, |row| {
            row.justify_end()
                .px_4()
                .py_3()
                .border_t_1()
                .border_color(border)
        })
        .when(!map_browser, |row| {
            row.justify_between()
                .px_4()
                .py_2()
                .border_t_1()
                .border_color(border)
        })
        .children(if map_browser {
            footer.into_iter().chain(primary).collect::<Vec<_>>()
        } else {
            primary.into_iter().chain(footer).collect::<Vec<_>>()
        });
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
                .items_center()
                .gap_3()
                .px(px(46.))
                .py(px(30.))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .w_full()
                        .min_h(px(0.))
                        .when(map_browser, |pane| pane.max_w(px(800.)).my_4())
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
                                        .children((!filters.is_empty()).then(|| {
                                            div()
                                                .flex()
                                                .gap_2()
                                                .border_b_1()
                                                .border_color(rgba(0x5268d850))
                                                .children(filters)
                                        }))
                                        .child(
                                            div()
                                                .id("skirmish-settings")
                                                .flex()
                                                .flex_1()
                                                .min_h(px(0.))
                                                .flex_col()
                                                .when(!map_browser, |list| list.gap_2())
                                                .overflow_y_scroll()
                                                .children(main),
                                        )
                                        .children((!settings.is_empty()).then(|| {
                                            div()
                                                .flex()
                                                .flex_shrink_0()
                                                .flex_wrap()
                                                .items_end()
                                                .gap_3()
                                                .pt_2()
                                                .border_t_1()
                                                .border_color(rgba(0x5268d850))
                                                .children(settings.into_iter().map(|control| {
                                                    div().min_w(px(145.)).flex_1().child(control)
                                                }))
                                        })),
                                )
                                .children(
                                    (!map.is_empty() || !captions.is_empty() || !honors.is_empty())
                                        .then(|| {
                                            div()
                                                .w(px(250.))
                                                .flex_shrink_0()
                                                .flex()
                                                .flex_col()
                                                .items_center()
                                                .gap_2()
                                                .children(captions)
                                                .children(map)
                                                .children(honors)
                                        }),
                                ),
                        )
                        .child(actions),
                ),
        )
}
