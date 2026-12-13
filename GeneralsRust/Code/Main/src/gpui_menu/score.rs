//! Read-only projection of the authored score table and Tactical Analysis.
use game_client::gui::{GameWindow, WindowWidget, window_manager::WindowManager};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{
    AnyElement, FontWeight, IntoElement, ObjectFit, SharedString, base::ColorTokens, div, img,
    prelude::*, px, rgb, rgba,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const HEADINGS: [&str; 8] = [
    "PlayerName",
    "UnitsBuilt",
    "UnitsLost",
    "UnitsDestroyed",
    "BuildingsConstructed",
    "BuildingsLost",
    "BuildingsDestroyed",
    "SuppliesCollected",
];
const CELLS: [&str; 8] = [
    "Player",
    "UnitsBuilt",
    "UnitsLost",
    "UnitsDestroyed",
    "BuildingsBuilt",
    "BuildingsLost",
    "BuildingsDestroyed",
    "Resources",
];
const PARENT: &str = "ScoreScreen.wnd:ParentScoreScreen";
const WINNER: &str = "ScoreScreen.wnd:GameWindowWinner";
const ADVICE: &str = "ScoreScreen.wnd:ListboxWarschoolAdvice";
const ADVICE_TITLE: &str = "ScoreScreen.wnd:StaticTextWarSchool";

/// Artwork from the same mapped image catalog as the retail WND.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ScoreArtwork {
    backdrop: Option<PathBuf>,
    frame: Option<PathBuf>,
    analysis: Option<PathBuf>,
    cameos: [Option<PathBuf>; 7],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ScoreSummary {
    #[serde(default)]
    report: Option<MatchReport>,
    headings: [String; 8],
    rows: Vec<ScoreRow>,
    advice: Option<(String, Vec<String>)>,
    #[serde(default)]
    artwork: ScoreArtwork,
    #[serde(skip)]
    backdrop_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ScoreRow {
    cells: [String; 8],
    color: u32,
    #[serde(default)]
    icon: Option<PathBuf>,
    #[serde(skip)]
    icon_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct MatchReport {
    map: String,
    elapsed: u32,
    replay: bool,
}

impl ScoreSummary {
    pub(crate) fn capture(manager: &WindowManager) -> Option<Self> {
        let visible = |name: &str| {
            manager
                .find_window_by_name(name)
                .filter(|window| !window.borrow().is_hidden())
        };
        let text = |field: &str, row: &str| {
            visible(&format!("ScoreScreen.wnd:StaticText{field}{row}"))
                .map(|window| window.borrow().get_text().to_owned())
                .unwrap_or_default()
        };
        let image_name = |name: &str| {
            visible(name)?
                .borrow()
                .get_enabled_draw_data(0)?
                .image
                .map(|image| image.name)
        };
        let headings = HEADINGS.map(|field| text(field, ""));
        if headings[0].is_empty() && visible(PARENT).is_none() {
            return None;
        }
        let rows: Vec<_> = (0..8)
            .filter_map(|index| {
                let row = index.to_string();
                let player = visible(&format!("ScoreScreen.wnd:StaticTextPlayer{row}"))?;
                let color = player.borrow().instance_data().enabled_text.color;
                let mut cells = CELLS.map(|field| text(field, &row));
                if matches!(cells[0].as_str(), "GUI:EasyAI" | "GUI:MediumAI" | "GUI:HardAI") {
                    let label = manager.fetch_game_text(&cells[0]);
                    if !label.is_empty() && !label.starts_with("MISSING:") {
                        cells[0] = label;
                    }
                }
                (!cells[0].is_empty()).then(|| ScoreRow {
                    cells,
                    color,
                    icon: None,
                    icon_name: image_name(&format!("{WINNER}{row}")),
                })
            })
            .collect();
        let advice = visible(ADVICE_TITLE)
            .zip(visible(ADVICE))
            .and_then(|(title, window)| {
                let window = window.borrow();
                let Some(WindowWidget::ListBox(list)) = window.widget() else {
                    return None;
                };
                let entries = list.items().iter().map(|item| item.text.clone()).collect();
                Some((title.borrow().get_text().to_owned(), entries))
            });
        // The shell map can already be running by the next projection.
        // The score window owns the outgoing match, including frame zero.
        let report = visible(PARENT).and_then(|parent| {
            use game_client::gui::callbacks::score_screen::ScoreScreenAcademySnapshot;
            let parent = parent.borrow();
            let snapshot = parent.get_user_data::<ScoreScreenAcademySnapshot>()?;
            Some(MatchReport {
                map: super::save_map_label_with_text(&snapshot.map_name, |key| manager.fetch_game_text(key)),
                elapsed: snapshot.end_frame / generals_sim::time::LOGIC_HZ,
                replay: snapshot.replay_multiplayer.is_some(),
            })
        });
        Some(Self {
            report,
            headings,
            rows,
            advice,
            artwork: ScoreArtwork::default(),
            backdrop_name: image_name(PARENT),
        })
    }

    pub(crate) fn owns_window(window: &GameWindow) -> bool {
        let name = window.get_name();
        if matches!(name, ADVICE | ADVICE_TITLE) || name.starts_with(WINNER) {
            return true;
        }
        let Some(suffix) = name.strip_prefix("ScoreScreen.wnd:StaticText") else {
            return false;
        };
        HEADINGS.contains(&suffix)
            || CELLS.iter().any(|prefix| {
                suffix
                    .strip_prefix(prefix)
                    .is_some_and(|row| row.len() == 1 && row.as_bytes()[0].is_ascii_digit())
            })
    }

    pub(crate) fn resolve_artwork(&mut self, mut export: impl FnMut(&str) -> Option<PathBuf>) {
        self.artwork = ScoreArtwork {
            backdrop: self.backdrop_name.as_deref().and_then(&mut export),
            frame: export("MainMenuRuler"),
            analysis: export("WarSchoolWindow"),
            cameos: [
                "UnitCreated",
                "UnitLost",
                "UnitDestroyed",
                "BuildingCreated",
                "BuildingLost",
                "BuildingDestroyed",
                "SuppliesCollected",
            ]
            .map(&mut export),
        };
        for row in &mut self.rows {
            row.icon = row.icon_name.as_deref().and_then(&mut export);
        }
    }

    pub(super) fn backdrop_art(&self) -> Option<&Path> {
        self.artwork.backdrop.as_deref()
    }

    pub(super) fn frame_art(&self) -> Option<&Path> {
        self.artwork.frame.as_deref()
    }

    pub(super) fn heading(&self, save_replay: Option<AnyElement>) -> AnyElement {
        let report = self.report.as_ref();
        let title = if report.is_some_and(|r| r.replay) { "REPLAY SUMMARY" } else { "BATTLE REPORT" };
        div().flex().items_center().flex_shrink_0().gap_4().px_5().h(px(58.))
            .bg(rgb(0x0c1c30)).border_b_1().border_color(rgb(0x36516c))
            .child(div().text_base().font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffd58a)).child(title))
            .child(div().flex_1().min_w(px(0.)).truncate().text_sm()
                .text_color(rgb(0xb9cde0))
                .child(report.map(|r| r.map.clone()).unwrap_or_default()))
            .children(report.map(|r| div().flex().items_center().gap_2()
                .text_color(rgb(0xdbe7f2)).text_sm()
                .child(gpui_kit::component::Icon::default().path("icons/clock.svg").size(px(16.)))
                .child(super::match_clock(r.elapsed))))
            .children(save_replay)
            .into_any_element()
    }

    // Share one measured column across the header and every row. Reserve room
    // for the team stripe, faction emblem and gaps, then cap unusually long names.
    fn roster_width(&self, window: &gpui_kit::Window) -> f32 {
        let style = window.text_style();
        let rem = window.rem_size();
        self.rows.iter().map(|row| {
            let name = &row.cells[0];
            let mut run = style.to_run(name.len());
            run.font.weight = FontWeight::SEMIBOLD;
            let line = window.text_system().shape_line(name.clone().into(), rem * 0.875, &[run], None);
            let emblem = if row.icon.is_some() { px(24.) + rem * 0.5 } else { px(0.) };
            f32::from(line.width + emblem + rem * 0.5 + px(8.)).ceil()
        }).fold(104., f32::max).min(208.)
    }

    pub(super) fn render(&self, colors: &ColorTokens, classic: bool, window: &gpui_kit::Window) -> AnyElement {
        let roster = if classic { 0. } else { self.roster_width(window) };
        let yellow = rgb(if classic { 0xbaff0c } else { 0xffd58a });
        let outline = rgba(if classic { 0x5268d8b8 } else { 0x39536fff });
        let row = |cells: &[String; 8], header: bool, icon: Option<&Path>, striped: bool, color: Option<u32>| {
            div()
                .flex()
                .items_center()
                .min_w(px(if classic { 860. } else { roster + 7. * 90. + 80. }))
                .when(!classic, |r| r.min_h(px(if header { 100. } else { 50. })))
                .gap_2()
                .px_3()
                .py_2()
                .when(header, |r| r.bg(rgba(0x13223ae8)))
                .when(!header && striped, |r| r.bg(rgba(0x0d182b66)))
                .when(!header, |r| {
                    r.border_t_1().border_color(rgba(0x5268d828))
                })
                .children(cells.iter().enumerate().map(|(column, text)| {
                    if header && column == 0 && !classic {
                        return div().w(px(roster)).flex_shrink_0()
                            .flex().items_center().gap_2()
                            .font_weight(FontWeight::BOLD).text_size(px(12.))
                            .child("Players")
                            .child(div().text_color(yellow).child(self.rows.len().to_string()));
                    }
                    let cameo = column
                        .checked_sub(1)
                        .filter(|_| header)
                        .and_then(|index| self.artwork.cameos[index].as_deref());
                    div()
                        .when(column == 0, |cell| {
                            cell.when(classic, |d| d.flex_1().min_w(px(140.)))
                                .when(!classic, |d| d.w(px(roster)).flex_shrink_0())
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .gap_2()
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(column != 0, |cell| {
                            cell.w(px(90.)).flex_shrink_0().text_center()
                                .when(!classic && column > 1, |d| d.flex_grow(1.))
                        })
                        .text_sm()
                        .when(header && column == 0, |cell| {
                            cell.justify_start()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(12.))
                        })
                        .when(header && column != 0, |cell| {
                            cell.flex()
                                .flex_col()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(12.))
                        })
                        .children(color.filter(|_| !classic && column == 0).map(|argb| {
                            div().flex_shrink_0().w(px(4.)).h(px(24.)).bg(rgb(argb & 0x00ff_ffff))
                        }))
                        .children(icon.filter(|_| column == 0).map(|path| {
                            img(path)
                                .w(px(24.))
                                .h(px(22.))
                                .flex_shrink_0()
                                .object_fit(ObjectFit::Contain)
                        }))
                        .child(
                            div()
                                .min_w(px(0.))
                                .when(column == 0, |d| d.flex_1().overflow_hidden().truncate())
                                .child(SharedString::from(text.clone())),
                        )
                        .children(cameo.map(|path| {
                            img(path)
                                .w(px(60.))
                                .h(px(48.))
                                .object_fit(ObjectFit::Contain)
                        }))
                }))
        };
        div()
            .flex()
            .when(classic, |d| d.flex_1().shadow_lg())
            .min_h(px(0.))
            .flex_col()
            .overflow_hidden()
            .when(classic, |panel| panel.gap_3().border_1().border_t_2())
            .border_color(outline)
            .bg(rgba(0x040a14d8))
            .child(
                div()
                    .when(classic, |d| d.flex_1())
                    .min_h(px(0.))
                    .overflow_scrollbar()
                    .id("score-table")
                    .child(
                        row(&self.headings, true, None, false, None)
                            .text_color(if classic { yellow } else { rgb(0xc6d8e9) })
                            .border_b_1()
                            .border_color(outline),
                    )
                    .children(self.rows.iter().enumerate().map(|(idx, entry)| {
                        // WND WinColor stores ARGB. GPUI rgba expects RGBA.
                        row(&entry.cells, false, entry.icon.as_deref(), idx % 2 == 1, Some(entry.color))
                            .text_color(if classic { rgba(entry.color.rotate_left(8)) } else { rgba(0xeaf2faff) })
                    })),
            )
            .children(self.advice.as_ref().map(|(title, tips)| {
                div()
                    .relative()
                    .flex_shrink_0()
                    .when(classic, |d| d.mx(px(28.)).mb_4().rounded_sm().border_1())
                    .when(!classic, |d| d.border_t_1())
                    .min_h(px(96.))
                    .max_h(px(180.))
                    .overflow_hidden()
                    .border_color(outline)
                    .bg(rgba(0x061026cc))
                    .children(self.artwork.analysis.as_deref().filter(|_| classic).map(|path| {
                        img(path)
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Fill)
                    }))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .p_4()
                            .overflow_y_scrollbar()
                            .id("score-advice")
                            .child(
                                div()
                                    .text_color(yellow)
                                    .font_weight(FontWeight::BOLD)
                                    .when(classic, |label| label.text_center())
                                    .child(SharedString::from(title.clone())),
                            )
                            .children(tips.iter().map(|tip| {
                                div()
                                    .text_sm()
                                    .text_color(colors.foreground)
                                    .child(SharedString::from(tip.clone()))
                            })),
                    )
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::gui::{gadgets::ListBox, game_window::WindowEventEffects};

    #[test]
    fn projects_score_columns_and_advice_as_read_only_content() {
        crate::game_logic::ensure_world_ambient();
        let mut manager = WindowManager::new();
        WindowEventEffects::with_standalone(|effects| {
            let mut text = |name: &str, value: &str| {
                let window = manager.create_window(None, 0, 0, 160, 40, effects).unwrap();
                window.borrow_mut().set_name(name);
                window.borrow_mut().set_text(value).unwrap();
                window.borrow_mut().hide(false, &mut manager).unwrap();
                window
            };
            text("ScoreScreen.wnd:StaticTextPlayerName", "Player Name");
            text("ScoreScreen.wnd:StaticTextPlayer0", "USA");
            text("ScoreScreen.wnd:StaticTextUnitsBuilt0", "12");
            for (window, name) in [
                (text(PARENT, ""), "USAScoreScreen"),
                (text(&format!("{WINNER}0"), ""), "USABadge"),
            ] {
                window
                    .borrow_mut()
                    .set_enabled_image(
                        0,
                        game_client::gui::game_window::Image {
                            name: name.into(),
                            width: 20,
                            height: 20,
                        },
                    )
                    .unwrap();
            }
            text(ADVICE_TITLE, "Tactical Analysis");
            let advice = text(ADVICE, "");
            let mut list = ListBox::new(1, 0, 0, 400, 100);
            list.add_item("Protect your supplies.");
            advice.borrow_mut().set_widget(WindowWidget::ListBox(list));
        });
        use game_client::gui::callbacks::score_screen::ScoreScreenAcademySnapshot;
        let parent = manager.find_window_by_name(PARENT).unwrap();
        parent.borrow_mut().set_user_data(ScoreScreenAcademySnapshot {
            end_frame: 19 * generals_sim::time::LOGIC_HZ + 1,
            show_advice: true,
            advice: Default::default(),
            player_roster: None,
            is_single_player: None,
            is_skirmish: Some(true),
            session_difficulty: None,
            skirmish_outcome: None,
            replay_multiplayer: None,
            map_name: "Maps/Alpine Assault/alpine assault.map".into(),
            recorded_replay: None,
        });
        let mut summary = ScoreSummary::capture(&manager).unwrap();
        let report = summary.report.as_ref().unwrap();
        assert_eq!(report.elapsed, 19);
        assert_eq!(report.map, "Alpine Assault");
        assert!(!report.replay);
        let mut snapshot = parent.borrow()
            .get_user_data::<ScoreScreenAcademySnapshot>().unwrap().clone();
        snapshot.replay_multiplayer = Some(false);
        parent.borrow_mut().set_user_data(snapshot);
        assert!(ScoreSummary::capture(&manager).unwrap().report.unwrap().replay);
        summary.resolve_artwork(|name| Some(PathBuf::from(format!("{name}.png"))));
        assert_eq!(
            summary.backdrop_art(),
            Some(Path::new("USAScoreScreen.png"))
        );
        assert_eq!(
            summary.rows[0].icon.as_deref(),
            Some(Path::new("USABadge.png"))
        );
        assert_eq!(summary.rows.len(), 1);
        assert_eq!(summary.rows[0].cells[0], "USA");
        assert_eq!(summary.rows[0].cells[1], "12");
        assert_eq!(
            summary.advice,
            Some((
                "Tactical Analysis".into(),
                vec!["Protect your supplies.".into()]
            ))
        );
    }
}
