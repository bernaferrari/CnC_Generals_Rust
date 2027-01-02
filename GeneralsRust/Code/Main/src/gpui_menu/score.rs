//! The score table and Tactical Analysis of a finished match.
use super::MenuImage;
use game_client::gui::UiState;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{
    AnyElement, FontWeight, IntoElement, ObjectFit, SharedString, base::ColorTokens, div, img,
    prelude::*, px, rgb, rgba,
};

mod comparison;
pub(super) use comparison::ReportTab;

/// Artwork from the same mapped image catalog as the original.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ScoreArtwork {
    backdrop: Option<MenuImage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScoreSummary {
    report: Option<MatchReport>,
    headings: [String; 8],
    rows: Vec<ScoreRow>,
    advice: Option<(String, Vec<String>)>,
    artwork: ScoreArtwork,
    backdrop_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ScoreRow {
    cells: [String; 8],
    totals: Option<[i32; 8]>,
    color: u32,
    icon: Option<MenuImage>,
    icon_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MatchReport {
    map: String,
    elapsed: u32,
    replay: bool,
}

// Retail strings may be questions ("Play again?"). The modern action
// is a direct command, including for locales with paired punctuation.
pub(super) fn action_label(label: &str) -> &str {
    label.trim().trim_start_matches('¿').trim_end_matches(['?', '？', '؟']).trim()
}

impl ScoreSummary {
    pub(crate) fn from_snapshot(
        snapshot: &game_client::gui::callbacks::score_screen::ScoreScreenAcademySnapshot,
        manager: &UiState,
    ) -> Self {
        let label = |key: &str, fallback: &str| {
            let value = manager.fetch_game_text(key);
            if value.trim().is_empty() || value == key || value.starts_with("MISSING:") {
                fallback.to_owned()
            } else {
                value.replace('&', "")
            }
        };
        let rows = game_client::gui::callbacks::score_screen::rows(snapshot).into_iter().map(|row| {
            let mut cells = [const { String::new() }; 8];
            cells[0] = match row.label.as_str() {
                "GUI:Player" => label("GUI:Player", "Player"),
                "GUI:EasyAI" => label("GUI:EasyAI", "Easy AI"),
                "GUI:MediumAI" => label("GUI:MediumAI", "Medium AI"),
                "GUI:HardAI" => label("GUI:HardAI", "Hard AI"),
                key if key.starts_with("GUI:") && (key.ends_with("Allies") || key.ends_with("Enemies")) =>
                    label(key, &key[4..].replace("Allies", " allies").replace("Enemies", " enemies")),
                _ => row.label,
            };
            if let Some(values) = row.counters {
                for (cell, value) in cells[1..].iter_mut().zip(values) {
                    *cell = value.to_string();
                }
            } else {
                cells[0].push_str(" · ");
                cells[0].push_str(&label("GUI:Observer", "Observer"));
            }
            ScoreRow { cells, totals: row.counters, color: row.color, icon: None, icon_name: (!row.icon.is_empty()).then_some(row.icon) }
        }).collect();
        let tips: Vec<_> = snapshot.advice.advice.iter().take(snapshot.advice.num_tips.max(0) as usize)
            .filter(|key| !key.is_empty()).map(|key| label(key, "")).filter(|tip| !tip.is_empty()).collect();
        Self {
            rows,
            report: Some(MatchReport {
                map: super::save_map_label_with_text(&snapshot.map_name, |key| manager.fetch_game_text(key)),
                elapsed: snapshot.end_frame / generals_sim::time::LOGIC_HZ,
                replay: snapshot.replay_multiplayer.is_some(),
            }),
            headings: [
                ("GUI:Players", "Players"), ("GUI:UnitsBuilt", "Units created"),
                ("GUI:UnitsLost", "Units lost"), ("GUI:UnitsDestroyed", "Units destroyed"),
                ("GUI:BuildingsConstructed", "Buildings built"), ("GUI:BuildingsLost", "Buildings lost"),
                ("GUI:BuildingsDestroyed", "Buildings destroyed"), ("GUI:SuppliesCollected", "Supplies collected"),
            ].map(|(key, fallback)| label(key, fallback)),
            advice: (snapshot.show_advice && !tips.is_empty()).then(|| (label("GUI:WarSchool", "Tactical analysis"), tips)),
            artwork: ScoreArtwork::default(),
            backdrop_name: snapshot.player_roster.as_ref().and_then(|players| players.iter().find(|p| p.is_local))
                .map(|local| if snapshot.replay_multiplayer.unwrap_or(snapshot.is_single_player != Some(true)) {
                    "MutiPlayer_ScoreScreen".to_owned()
                } else { local.score_screen_image.clone() }).filter(|name| !name.is_empty()),
        }
    }

    pub(crate) fn challenge_result(&mut self, header: String, remarks: String) {
        self.advice = Some((header, vec![remarks]));
    }

    pub(crate) fn resolve_artwork(&mut self, mut export: impl FnMut(&str) -> Option<MenuImage>) {
        self.artwork = ScoreArtwork {
            backdrop: self.backdrop_name.as_deref().and_then(&mut export),
        };
        for row in &mut self.rows {
            row.icon = row.icon_name.as_deref().and_then(&mut export);
        }
    }

    pub(super) fn backdrop_art(&self) -> Option<&MenuImage> {
        self.artwork.backdrop.as_ref()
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

    pub(super) fn has_comparisons(&self) -> bool {
        self.rows.iter().any(|row| row.totals.is_some())
    }

    pub(super) fn render(
        &self,
        colors: &ColorTokens,
        window: &gpui_kit::Window,
        tabs: Option<(ReportTab, gpui_kit::Entity<ReportTab>)>,
    ) -> AnyElement {
        if self.rows.is_empty() && self.advice.is_none() {
            return div().flex().items_center().justify_center().p_6()
                .text_sm().text_color(rgb(0xb9cde0))
                .child("No match statistics available.").into_any_element();
        }
        let active = tabs.as_ref().map(|(tab, _)| tab.category).unwrap_or_default();
        let roster = self.roster_width(window);
        let yellow = rgb(0xffd58a);
        let outline = rgba(0x39536fff);
        let row = |cells: &[String; 8], header: bool, icon: Option<&MenuImage>, striped: bool, color: Option<u32>| {
            div()
                .flex()
                .items_center()
                .min_w(px(roster + 7. * 90. + 80.))
                .min_h(px(if header { 60. } else { 44. }))
                .gap_2()
                .px_3()
                .py_2()
                .when(header, |r| r.bg(rgba(0x13223ae8)))
                .when(!header && striped, |r| r.bg(rgba(0x0d182b66)))
                .when(!header, |r| {
                    r.border_t_1().border_color(rgba(0x5268d828))
                })
                .children(cells.iter().enumerate().map(|(column, text)| {
                    if header && column == 0 {
                        return div().w(px(roster)).flex_shrink_0()
                            .flex().items_center().gap_2()
                            .font_weight(FontWeight::BOLD).text_size(px(12.))
                            .child("Players")
                            .child(div().text_color(yellow).child(self.rows.len().to_string()));
                    }
                    div()
                        .when(column == 0, |cell| {
                            cell.w(px(roster)).flex_shrink_0()
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .gap_2()
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(column != 0, |cell| {
                            cell.w(px(90.)).flex_shrink_0().text_center()
                                .flex_grow(1.)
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
                                .justify_center()
                                .gap_2()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(12.))
                        })
                        .children(color.filter(|_| column == 0).map(|argb| {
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
                }))
        };
        div()
            .flex()
            .min_h(px(0.))
            .flex_col()
            .overflow_hidden()
            .border_color(outline)
            .bg(rgba(0x040a14d8))
            .children(tabs.map(|(tab, state)| comparison::tabs(self, tab, state)))
            .child(if active != comparison::Category::Summary {
                comparison::chart(self, active, roster)
            } else {
                div()
                    .min_h(px(0.))
                    .overflow_scrollbar()
                    .id("score-table")
                    .child(
                        row(&self.headings, true, None, false, None)
                            .text_color(rgb(0xc6d8e9))
                            .border_b_1()
                            .border_color(outline),
                    )
                    .children(self.rows.iter().enumerate().map(|(idx, entry)| {
                        row(&entry.cells, false, entry.icon.as_ref(), idx % 2 == 1, Some(entry.color))
                            .text_color(rgba(0xeaf2faff))
                    }))
                    .into_any_element()
            })
            .children(self.advice.as_ref().map(|(title, tips)| {
                div()
                    .relative()
                    .flex_shrink_0()
                    .border_t_1()
                    .min_h(px(96.))
                    .max_h(px(180.))
                    .overflow_hidden()
                    .border_color(outline)
                    .bg(rgba(0x061026cc))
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

    #[test]
    fn score_action_uses_the_localized_command() {
        assert_eq!(action_label("PLAY AGAIN?"), "PLAY AGAIN");
        assert_eq!(action_label("¿Volver a jugar?"), "Volver a jugar");
        assert_eq!(action_label("Rejouer ?"), "Rejouer");
        assert_eq!(action_label("继续？"), "继续");
        assert_eq!(action_label("Continue"), "Continue");
    }
}
