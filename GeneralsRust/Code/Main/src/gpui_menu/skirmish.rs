//! GPUI layout for the skirmish lobby and map browser.

use super::{MenuAction, MenuControl, MenuRow, MenuScreen, console};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{
    AnyElement, FontWeight, ObjectFit, SharedString, base::ColorTokens, div, img, prelude::*, px,
    rgba,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
            .rounded(px(2.))
            .border_1()
            .border_color(if self.1 {
                rgba(console::GOLD_EDGE)
            } else {
                rgba(0x000000ff)
            })
            .px_3()
            .py_2()
            .bg(console::glass(false))
            .shadow_md()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(if self.1 {
                        rgba(console::GOLD)
                    } else {
                        rgba(console::MUTED)
                    })
                    .child(if self.1 {
                        "EARNED HONOR"
                    } else {
                        "LOCKED HONOR"
                    }),
            )
            .child(
                div()
                    .text_color(gpui_kit::rgb(0xffffff))
                    .text_sm()
                    .child(self.0.clone()),
            )
    }
}

fn medal_layout(width: f32) -> (usize, f32) {
    // Reserve the map column, frame, gutters and rack padding.
    let space =
        width.min(1312.) - sidebar_width(width, false) - if width < 1024. { 80. } else { 136. };
    let columns = if space >= 528. { 12 } else { 6 };
    (
        columns,
        (space / columns as f32 - 4.).floor().clamp(28., 52.),
    )
}

pub(super) fn render_honors(honors: &[BattleHonor], width: f32) -> AnyElement {
    let earned_count = honors.iter().filter(|honor| honor.earned).count();
    let (columns, size) = medal_layout(width);
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .w_full()
        .px(px(10.))
        .pt(px(8.))
        .pb(px(10.))
        .rounded(px(2.))
        .border_1()
        .border_color(rgba(0x000000ff))
        .bg(rgba(0x03090dff))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(console::GOLD))
                        .child("BATTLE HONORS"),
                )
                .child(div().flex_1().h(px(1.)).bg(rgba(0x3fb9d633)))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(3.))
                        .text_size(px(11.))
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(if earned_count > 0 {
                                    console::GOLD
                                } else {
                                    console::MUTED
                                }))
                                .child(SharedString::from(earned_count.to_string())),
                        )
                        .child(
                            div()
                                .text_color(rgba(0x5f7884ff))
                                .child(SharedString::from(format!("/ {}", honors.len()))),
                        ),
                ),
        )
        .children(honors.chunks(columns).enumerate().map(|(row, medals)| {
            div()
                .flex()
                .w_full()
                .justify_between()
                .children(medals.iter().enumerate().map(|(column, honor)| {
                    let label = SharedString::from(honor.label.clone());
                    let earned = honor.earned;
                    // The medal art stands on its own: locked honors stay
                    // dim until hovered, earned ones shine at full strength.
                    let cell = div()
                        .id(("battle-honor", row * columns + column))
                        .aria_label(honor.label.clone())
                        .flex()
                        .justify_center()
                        .items_center()
                        .size(px(size))
                        .opacity(if earned { 1. } else { 0.4 })
                        .hover(|style| style.opacity(1.))
                        .tooltip(move |_, cx| {
                            cx.new(|_| HonorTooltip(label.clone(), earned)).into()
                        });
                    if let Some(path) = honor.image.as_deref() {
                        cell.child(img(path).size(px(size - 2.)).object_fit(ObjectFit::Contain))
                    } else {
                        cell.text_size(px((size * 0.42).round()))
                            .text_color(rgba(if earned { console::GOLD } else { 0x3d5a68ff }))
                            .child("★")
                    }
                }))
        }))
        .into_any_element()
}

/// The career numbers as a flat readout: one row, thin dividers, no frames,
/// so they read as data rather than buttons.
/// Career readout beside the map: a gold label and hairline with the small
/// reset link on the right, the numbers underneath.
fn service_record(stats: Vec<AnyElement>, reset: Vec<AnyElement>) -> gpui_kit::Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.))
        .pt(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(console::GOLD))
                        .child("SERVICE RECORD"),
                )
                .child(div().flex_1().h(px(1.)).bg(rgba(0x3fb9d633)))
                .children(reset),
        )
        .children(stats)
}

pub(super) fn render_stats(stats: &[(String, String)], _colors: &ColorTokens) -> AnyElement {
    div()
        .flex()
        .w_full()
        .flex_shrink_0()
        .children(stats.iter().enumerate().map(|(i, (label, value))| {
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.))
                .when(i > 0, |cell| {
                    cell.border_l_1().border_color(rgba(0x3fb9d62a))
                })
                .child(
                    div()
                        .text_size(px(20.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(console::TEXT))
                        .child(SharedString::from(value.clone())),
                )
                .child(
                    div()
                        .px(px(2.))
                        .text_size(px(9.))
                        .line_height(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_center()
                        .text_color(rgba(0x7fa3b5ff))
                        .child(SharedString::from(label.to_uppercase())),
                )
        }))
        .into_any_element()
}

// Keep localized names intact when the player suffix is absent or nonnumeric.
pub(super) fn map_label(text: &str) -> (&str, Option<u8>) {
    if let Some((name, suffix)) = text.rsplit_once(" (")
        && let Some(players) = suffix.strip_suffix(')').and_then(|s| s.parse().ok())
        && (1..=8).contains(&players)
    {
        return (name, Some(players));
    }
    (text, None)
}

pub(crate) const TOGGLE_FAVORITE: &str = "SkirmishMapSelectMenu.wnd:ToggleFavorite";

fn favorite_action(index: usize) -> MenuAction {
    MenuAction::Select {
        name: TOGGLE_FAVORITE.into(),
        index,
    }
}

pub(super) fn favorite_selected(controls: &[MenuControl]) -> Option<MenuAction> {
    controls.iter().find_map(|control| match control {
        MenuControl::MapTile {
            selected: true,
            enabled: true,
            favorite: Some(_),
            action: MenuAction::Select { index, .. },
            ..
        } => Some(favorite_action(*index)),
        _ => None,
    })
}

pub(super) fn with_favorite(
    tile: AnyElement,
    row: usize,
    starred: bool,
    text: &str,
    tab: usize,
    revision: u64,
    cx: &mut gpui_kit::Context<super::MenuView>,
) -> AnyElement {
    use gpui_kit::component::Icon;
    let label = if starred {
        format!("Remove {text} from favorites")
    } else {
        format!("Add {text} to favorites")
    };
    let star = div()
        .id(("map-favorite", row))
        .role(gpui_kit::accesskit::Role::Button)
        .aria_label(label)
        .aria_selected(starred)
        .tab_index(tab as isize)
        .cursor_pointer()
        .absolute()
        .top_2()
        .right_2()
        .size(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .border_1()
        .bg(rgba(if starred { 0xf4cd83ff } else { 0x071421e8 }))
        .text_color(rgba(if starred { 0x071421ff } else { 0xdce9f5ff }))
        .border_color(rgba(if starred { 0xffe2a9ff } else { 0x99bfd260 }))
        .hover(|s| s.bg(rgba(0xffdfa2ff)).text_color(rgba(0x0a1420ff)))
        .focus_visible(|s| s.border_color(rgba(0xffffffff)))
        .child(Icon::default().path("icons/star.svg").size(px(17.)))
        .on_click(cx.listener(move |view, _, _, cx| {
            cx.stop_propagation();
            super::activate(cx, revision, favorite_action(row), view.text_edits(cx));
        }));
    // Siblings keep a click on the star independent of the provisional map selection.
    div()
        .relative()
        .min_w(px(0.))
        .w_full()
        .child(tile)
        .child(star)
        .into_any_element()
}

pub(super) fn map_tile(
    text: &str,
    image: Option<&std::path::Path>,
    selected: bool,
) -> gpui_kit::Div {
    map_tile_with_height(text, image, selected, 110.)
}

pub(super) fn map_tile_with_height(
    text: &str,
    image: Option<&std::path::Path>,
    selected: bool,
    height: f32,
) -> gpui_kit::Div {
    use gpui_kit::{component::Icon, linear_color_stop, linear_gradient};
    let (name, players) = map_label(text);
    div()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded_sm()
        .border_1()
        .border_color(if selected {
            rgba(0xf4cd83ff)
        } else {
            rgba(0x40576fff)
        })
        .bg(if selected {
            rgba(0x28394aff)
        } else {
            rgba(0x0e1d30ff)
        })
        .child(
            div()
                .relative()
                .w_full()
                .h(px(height))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .bg(rgba(0x13283aff))
                .children(image.map(|path| img(path).size_full().object_fit(ObjectFit::Cover)))
                .children(
                    image
                        .is_none()
                        .then(|| Icon::default().path("icons/map.svg").size(px(28.))),
                )
                .child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(0x00000000), 0.52),
                    linear_color_stop(rgba(0x0311228f), 1.),
                )))
                .children(players.map(|count| {
                    div()
                        .absolute()
                        .bottom_2()
                        .right_2()
                        .flex()
                        .gap_1()
                        .items_center()
                        .rounded_sm()
                        .px_2()
                        .py(px(3.))
                        .bg(rgba(0x071421eb))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(Icon::default().path("icons/users.svg").size(px(14.)))
                        .child(SharedString::from(count.to_string()))
                }))
                .children(selected.then(|| {
                    div()
                        .absolute()
                        .top_2()
                        .left_2()
                        .p_1()
                        .rounded_sm()
                        .bg(rgba(0xf4cd83ff))
                        .text_color(rgba(0x071421ff))
                        .child(Icon::default().path("icons/check.svg").size(px(16.)))
                })),
        )
        .child(
            div()
                .px_3()
                .py_2()
                .truncate()
                .text_sm()
                .line_height(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if selected {
                    rgba(0xffdc99ff)
                } else {
                    rgba(0xe5eff9ff)
                })
                .child(SharedString::from(name.to_owned())),
        )
}

pub(super) fn sidebar_width(width: f32, map_browser: bool) -> f32 {
    if map_browser {
        (width * 0.34).clamp(268., 344.)
    } else {
        (width * 0.29).clamp(248., 356.)
    }
}

// Capacity only changes which tiles are painted. WND owns the selected map
// and each tile keeps its original list index, even in a filtered gallery.
fn capacities<'a>(labels: impl Iterator<Item = &'a str>) -> Vec<u8> {
    let mut present = [false; 9];
    for count in labels.filter_map(|text| map_label(text).1) {
        present[count as usize] = true;
    }
    (1..=8).filter(|n| present[*n as usize]).collect()
}

pub(super) fn selection_hidden(controls: &[MenuControl], size: Option<u8>) -> bool {
    size.is_some() && !controls.iter().any(|control| {
        matches!(
            control, MenuControl::MapTile { text, selected: true, .. } if map_label(text).1 == size
        )
    })
}

fn capacity_selection(controls: &[MenuControl], size: Option<u8>) -> Option<MenuAction> {
    if !selection_hidden(controls, size) {
        return None;
    }
    controls.iter().find_map(|control| match control {
        MenuControl::MapTile {
            action,
            text,
            enabled: true,
            favorite: Some(_),
            ..
        } if map_label(text).1 == size => Some(action.clone()),
        _ => None,
    })
}

pub(super) fn capacity_filter(
    screen: &MenuScreen,
    selected: Option<u8>,
    cx: &mut gpui_kit::Context<super::MenuView>,
) -> Option<(Option<u8>, AnyElement)> {
    let sizes = capacities(screen.controls.iter().filter_map(|control| match control {
        MenuControl::MapTile { text, .. } => Some(text.as_str()),
        _ => None,
    }));
    if sizes.is_empty() {
        return None;
    }
    let active = selected.filter(|n| sizes.contains(n));
    let choices = std::iter::once(None).chain(sizes.into_iter().map(Some));
    let bar = div()
        .flex()
        .items_center()
        .gap_1()
        .text_sm()
        .child(div().pr_2().text_color(rgba(0xb9cde0ff)).child("Players"))
        .children(choices.map(|size| {
            let label = size.map_or_else(|| "All".to_owned(), |n| n.to_string());
            div()
                .id(("map-capacity", size.unwrap_or(0) as usize))
                .role(gpui_kit::accesskit::Role::Button)
                .aria_label(size.map_or_else(|| "All maps".to_owned(), |n| format!("{n} players")))
                .aria_selected(active == size)
                .tab_index(0)
                .flex()
                .items_center()
                .justify_center()
                .h(px(30.))
                .min_w(px(34.))
                .px_2()
                .rounded_sm()
                .border_1()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .bg(rgba(if active == size {
                    0x29384aff
                } else {
                    0x101e32ff
                }))
                .text_color(rgba(if active == size {
                    0xffda91ff
                } else {
                    0xc9d9ecff
                }))
                .border_color(rgba(if active == size {
                    0xf4cd83ff
                } else {
                    0x38516aff
                }))
                .hover(|d| d.bg(rgba(0x213950ff)))
                .focus_visible(|d| d.border_color(rgba(0xffffffff)))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(action) = capacity_selection(&view.frame.screen.controls, size) {
                        super::activate(cx, view.frame.revision, action, view.text_edits(cx));
                    }
                    view.map_capacity = size;
                    cx.notify();
                }))
                .child(SharedString::from(label))
        }));
    Some((active, bar.into_any_element()))
}

pub(super) fn render(
    screen: &MenuScreen,
    backdrop: super::shell_style::StageBackdrop<'_>,
    colors: &ColorTokens,
    (width, height): (f32, f32),
    capacity: Option<(Option<u8>, AnyElement)>,
    mut control: impl FnMut(usize, MenuRow<'_>) -> AnyElement,
) -> impl IntoElement {
    let map_browser = screen.layout == "skirmishmapselectmenu.wnd";
    let active = capacity.as_ref().and_then(|(size, _)| *size);
    let mut title = None;
    let mut main = Vec::new();
    let mut tiles = Vec::new();
    let mut captions = Vec::new();
    let mut map = Vec::new();
    let mut map_actions = Vec::new();
    let mut stats = Vec::new();
    let mut reset = Vec::new();
    let mut speed = Vec::new();
    let mut funds = Vec::new();
    let mut limits = Vec::new();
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
            MenuRow::Control(MenuControl::MapTile { text, selected, .. }) => {
                if *selected {
                    captions.push(
                        div()
                            .w_full()
                            .py_2()
                            .text_center()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(0xffda91ff))
                            .child(SharedString::from(text.clone()))
                            .into_any_element(),
                    );
                }
                if active.is_some() && map_label(text).1 != active {
                    continue;
                }
                &mut tiles
            }
            MenuRow::Control(MenuControl::MapCaption(_)) => &mut captions,
            MenuRow::Control(MenuControl::MapPreview(_)) => &mut map,
            MenuRow::Control(MenuControl::CareerStats(_)) => &mut stats,
            MenuRow::Control(MenuControl::Slider(slider))
                if slider.name.ends_with(":SliderGameSpeed") =>
            {
                &mut speed
            }
            MenuRow::Control(MenuControl::Choices(choice))
                if choice.name.ends_with(":ComboBoxStartingCash") =>
            {
                &mut funds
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
                Some("ButtonSelectMap") => &mut map_actions,
                Some("ButtonReset") => &mut reset,
                Some("CheckboxLimitSuperweapons") => &mut limits,
                Some("RadioButtonSystemMaps") => &mut official,
                Some(
                    "RadioButtonUserMaps" | "RadioButtonFavoriteMaps" | "RadioButtonRecentMaps",
                ) => &mut unofficial,
                Some("ButtonStart" | "ButtonOK") => &mut primary,
                Some("ButtonBack") => &mut footer,
                _ => &mut main,
            },
            _ => &mut main,
        };
        entries.push(control(index, row));
    }
    let category = screen.controls.iter().position(|control| matches!(
        control, MenuControl::Action { action: MenuAction::Press(name), selected: Some(true), .. }
            if name.contains(":RadioButton")
    )).unwrap_or(0);
    let tile_count = tiles.len();
    if tile_count > 0 {
        let columns = if width >= 1060. { 3 } else { 2 };
        main.push(
            div()
                .grid()
                .grid_cols(columns)
                .gap_3()
                .w_full()
                .id("map-gallery")
                .role(gpui_kit::accesskit::Role::ListBox)
                .children(tiles)
                .into_any_element(),
        );
    } else if map_browser && main.is_empty() {
        main.push(
            div()
                .p_5()
                .text_sm()
                .text_color(colors.muted_foreground)
                .child("No maps in this category.")
                .into_any_element(),
        );
    }
    let filters: Vec<_> = official.into_iter().chain(unofficial).collect();
    let show_sidebar = !map.is_empty()
        || !map_actions.is_empty()
        || !captions.is_empty()
        || !stats.is_empty()
        || !reset.is_empty();
    let border = rgba(0x6287a7b8);
    // The full roster, medal rack and map statistics share the height left
    // after both fixed footers. Reserve their gutters only on taller screens.
    let compact = width < 1024. || height < if map_browser { 740. } else { 808. };
    let narrow = width < 920.;
    let actions = div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap_3()
        .bg(rgba(0x040b10ff))
        .justify_between()
        .p(px(if compact { 8. } else { 12. }))
        .border_t_1()
        .border_color(rgba(0x000000ff))
        .children(footer)
        .children(primary);
    // Keep the three game settings together, independent of roster scrolling.
    // The authored control order varies between WND files.
    let rules = (!speed.is_empty() || !funds.is_empty() || !limits.is_empty()).then(|| {
        let column = |weight: f32| {
            div()
                .flex()
                .flex_col()
                .min_w(px(0.))
                .flex_basis(px(0.))
                .flex_grow(weight)
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_end()
            .gap(px(if narrow { 14. } else { 28. }))
            .px_4()
            .py(px(if compact { 10. } else { 16. }))
            .bg(rgba(0x0a1822ff))
            .border_t_1()
            .border_color(rgba(0x3fb9d633))
            .children((!speed.is_empty()).then(|| column(1.0).children(speed)))
            .children((!funds.is_empty()).then(|| column(1.0).children(funds)))
            .children((!limits.is_empty()).then(|| column(1.03).children(limits)))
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
                .px(px(if compact { 14. } else { 36. }))
                .py(px(if compact { 14. } else { 32. }))
                .child(
                    // The console's panel: gunmetal rim, teal header band,
                    // dark glass body.
                    super::console::panel(
                        div()
                            .flex()
                            .flex_1()
                            .w_full()
                            .min_h(px(0.))
                            .flex_col()
                            .children(title.map(|title| {
                                super::console::header(title, None)
                                    .when(compact, |d| d.py(px(6.)))
                                    .children(screen.capacity_warning.as_ref().map(|warning| {
                                        div()
                                            .min_w_0()
                                            .ml_3()
                                            .truncate()
                                            .text_sm()
                                            .text_color(rgba(0xffce7aff))
                                            .child(SharedString::from(warning.clone()))
                                    }))
                                    .children(capacity.map(|(_, bar)| bar))
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .gap(px(if compact { 8. } else { 16. }))
                                    .p(px(if compact { 8. } else { 16. }))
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
                                                    .border_color(rgba(0x6287a750))
                                                    .items_center()
                                                    .children(filters)
                                                    .children((tile_count > 0 && !narrow).then(
                                                        || {
                                                            div()
                                                                .flex_1()
                                                                .text_right()
                                                                .text_sm()
                                                                .text_color(colors.muted_foreground)
                                                                .child(SharedString::from(format!(
                                                                    "{tile_count} {}",
                                                                    if tile_count == 1 {
                                                                        "map"
                                                                    } else {
                                                                        "maps"
                                                                    }
                                                                )))
                                                        },
                                                    ))
                                            }))
                                            .child(
                                                // Outer non-scrolling wrapper holds border/bg/rounded so borders never scroll off.
                                                div()
                                                    .flex()
                                                    .flex_1()
                                                    .min_h(px(0.))
                                                    .flex_col()
                                                    .overflow_hidden()
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_1()
                                                            .min_h(px(0.))
                                                            .flex_col()
                                                            .when(!map_browser, |list| list.gap_2())
                                                            .overflow_y_scrollbar()
                                                            .id((
                                                                "skirmish-settings",
                                                                if map_browser {
                                                                    ((tile_count + 1) * 9
                                                                        + active.unwrap_or(0)
                                                                            as usize)
                                                                        * 8
                                                                        + category
                                                                } else {
                                                                    0
                                                                },
                                                            ))
                                                            .children(main.into_iter().map(
                                                                |item| {
                                                                    div()
                                                                        .flex_shrink_0()
                                                                        .child(item)
                                                                },
                                                            )),
                                                    ),
                                            ),
                                    )
                                    .children(show_sidebar.then(|| {
                                        // Outer non-scrolling card holds border/bg/rounded; inner child scrolls.
                                        div()
                                            .w(px(sidebar_width(width, map_browser)))
                                            .min_h(px(0.))
                                            .flex_shrink_0()
                                            .flex()
                                            .flex_col()
                                            .overflow_hidden()
                                            .rounded(px(2.))
                                            .border_1()
                                            .border_color(rgba(0x000000ff))
                                            .bg(rgba(0x03090dff))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_1()
                                                    .min_h(px(0.))
                                                    .flex_col()
                                                    .items_center()
                                                    .gap_2()
                                                    .p(px(if narrow { 4. } else { 12. }))
                                                    .overflow_y_scrollbar()
                                                    .id((
                                                        "skirmish-sidebar",
                                                        usize::from(map_browser),
                                                    ))
                                                    .children(captions)
                                                    .children(map)
                                                    .children(map_actions.into_iter().map(
                                                        |action| {
                                                            div()
                                                                .w_full()
                                                                .flex()
                                                                .flex_col()
                                                                .child(action)
                                                        },
                                                    ))
                                                    .children(
                                                        (!stats.is_empty() || !reset.is_empty())
                                                            .then(|| service_record(stats, reset)),
                                                    ),
                                            )
                                    })),
                            )
                            .children(rules)
                            .child(actions),
                    )
                    .flex_1()
                    .w_full()
                    .min_h(px(0.))
                    .max_w(px(1240.)),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(
        index: usize,
        text: &str,
        selected: bool,
        enabled: bool,
        favorite: Option<bool>,
    ) -> MenuControl {
        MenuControl::MapTile {
            action: MenuAction::Select {
                name: "maps".into(),
                index,
            },
            text: text.into(),
            selected,
            enabled,
            favorite,
            map_path: String::new(),
            image: None,
        }
    }

    #[test]
    fn favorite_shortcut_targets_only_enabled_native_selection() {
        let controls = [
            tile(0, "Official (2)", true, true, None),
            tile(1, "Locked (4)", true, false, Some(false)),
            tile(2, "Others (4)", false, true, Some(true)),
            tile(3, "Custom (6)", true, true, Some(false)),
        ];
        assert_eq!(favorite_selected(&controls[..3]), None);
        assert_eq!(favorite_selected(&controls), Some(favorite_action(3)));
        for (i, control) in controls.iter().enumerate() {
            assert_eq!(control.permits(&favorite_action(i)), i >= 2);
            assert!(!control.permits(&favorite_action(99)));
        }
    }

    #[test]
    fn capacity_filter_keeps_the_preview_on_a_visible_native_map() {
        let controls = [
            tile(5, "First (2)", true, true, Some(true)),
            tile(6, "Disabled (4)", false, false, Some(false)),
            tile(7, "Available (4)", false, true, Some(false)),
        ];
        assert_eq!(capacity_selection(&controls, None), None);
        assert_eq!(capacity_selection(&controls, Some(2)), None);
        assert_eq!(
            capacity_selection(&controls, Some(4)),
            Some(MenuAction::Select {
                name: "maps".into(),
                index: 7
            })
        );
    }

    #[test]
    fn medals_fit_beside_the_map_at_common_window_sizes() {
        for width in [800., 920., 1024., 1152., 1280., 1600.] {
            let (columns, size) = super::medal_layout(width);
            let gutters = if width < 1024. { 80. } else { 136. };
            assert!(
                columns as f32 * size + gutters + super::sidebar_width(width, false)
                    <= width.min(1312.)
            );
            assert_eq!(12 % columns, 0);
        }
    }

    #[test]
    fn map_sizes_are_sorted_unique_and_ignore_unlabeled_maps() {
        assert_eq!(
            super::capacities(
                [
                    "Bay (8)",
                    "Bay (Night)",
                    "Lake (2)",
                    "Hill (8)",
                    "Village (Night) (4)",
                    "Large (16)"
                ]
                .into_iter()
            ),
            [2, 4, 8]
        );
    }

    #[test]
    fn only_numeric_player_suffixes_become_capacity_badges() {
        assert_eq!(super::map_label("Lone Eagle (4)"), ("Lone Eagle", Some(4)));
        assert_eq!(
            super::map_label("Bay (Night) (2)"),
            ("Bay (Night)", Some(2))
        );
        for name in ["Bay (Night)", "Bay (12)", "Bay"] {
            assert_eq!(super::map_label(name), (name, None));
        }
    }
}
