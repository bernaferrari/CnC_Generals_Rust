//! Project the receiving match into the same briefing and roster components as
//! the compatibility HUD. All geometry here is in logical display points.
use super::*;
use crate::game_logic::Team;
use game_client::gui::callbacks::diplomacy::{PlayerInfo, PlayerStatus};

fn briefing_geometry(width: f32, height: f32) -> (Rect, Rect) {
    let scale = hud_reading_scale(width, height);
    let w = (width - 32.).min(950. * scale).max(1.).round() as i32;
    let h = (height - 32.).min(528. * scale).max(1.).round() as i32;
    let margin = (16. * scale).round() as i32;
    let bw = (114. * scale).round() as i32;
    let bh = (40. * scale).round() as i32;
    (
        Rect(0, 0, w, h),
        Rect(w - margin - bw, h - margin - bh, bw, bh),
    )
}

fn emblem(team: Team) -> Option<&'static str> {
    super::super::save_browser::emblem(match team {
        Team::USA => "USA",
        Team::China => "China",
        Team::GLA => "GLA",
        Team::Neutral => return None,
    })
}

fn roster_row(
    player: &PlayerInfo,
    translate: impl Fn(&str, &str) -> String,
    emblem: Option<Artwork>,
) -> RosterRow {
    let name = if !player.is_human && player.name.starts_with("GUI:") {
        translate(&player.name, "Computer")
    } else {
        player.name.clone()
    };
    let side = if player.side.contains(':') {
        translate(&player.side, player.side.split_once(':').unwrap().1)
    } else {
        player.side.clone()
    };
    let team = if player.team >= 0 {
        let number = player.team + 1;
        let value = translate(&format!("Team:{number}"), &number.to_string());
        if value.parse::<i32>().is_ok() {
            format!("Team {value}")
        } else {
            value
        }
    } else if !player.is_human {
        translate("Team:AI", "CPU")
    } else {
        String::new()
    };
    let (key, fallback, status_color) = match player.status {
        PlayerStatus::Active => ("GUI:PlayerAlive", "Active", 0x00ff00),
        PlayerStatus::Defeated => ("GUI:PlayerDead", "Defeated", 0xff0000),
        PlayerStatus::Observer => ("GUI:PlayerObserver", "Observer", 0xffffff),
        PlayerStatus::Disconnected => ("GUI:PlayerGone", "Disconnected", 0xc40000),
    };
    RosterRow {
        fields: [name, side, team, translate(key, fallback)],
        color: player.color & 0xffffff,
        status_color,
        emblem,
    }
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn briefing_card(
        &mut self,
        window: &Window,
    ) -> Option<(Div, [i32; 4])> {
        if !self.control_bar.native_hud() || !self.game_client.diplomacy().is_active() {
            return None;
        }
        let facts = self.receiving_diplomacy_world_facts().ok()?;
        let roster = facts.multiplayer
            || self.game_logic.isInNetworkGame()
            || self.game_logic.game_mode() == crate::game_logic::GameMode::Skirmish;
        let width = f32::from(window.viewport_size().width);
        let height = f32::from(window.viewport_size().height);
        let host = self.gpui_menu.as_mut()?;
        let client = &self.game_client;
        let mut decode = true;
        let mut resolve = |name: &str| {
            host.hud_art.resolve(name, client, &mut decode, |filename| {
                gamelogic::system::engine_stores::with_world_services(
                    &self.game_logic.world_services,
                    || {
                        game_client::display::image::load_image_from_engine_filesystem(filename)
                            .ok()
                    },
                )
                .or_else(|| super::super::decode_menu_page(filename, &self.application_assets))
            })
        };
        let layer = |bounds: &Rect| {
            div()
                .absolute()
                .left(px(((width - bounds.2 as f32) / 2.).round()))
                .top(px(((height - bounds.3 as f32) / 2.).round()))
                .w(px(bounds.2 as f32))
                .h(px(bounds.3 as f32))
        };
        let (panel, close) = client
            .window_manager_owner_ref()
            .with_manager_ref(|manager| {
                let translate = |key: &str, fallback: &str| {
                    let text = manager.fetch_game_text(key);
                    if text.starts_with("MISSING:") || text == key || text.is_empty() {
                        fallback.to_owned()
                    } else {
                        text
                    }
                };
                if roster && !facts.players.is_empty() {
                    let mut slots: Vec<_> = facts.players.into_iter().collect();
                    slots.sort_unstable_by_key(|(slot, _)| *slot);
                    let rows: Vec<_> = slots
                        .into_iter()
                        .map(|(slot, player)| {
                            // Random and observer slots cannot disclose the actual faction.
                            let art = match player.side.as_str() {
                                "GUI:Random" => resolve("GameinfoRANDOM"),
                                "GUI:Observer" => None,
                                _ => {
                                    let name = format!("player{slot}");
                                    self.game_logic
                                        .get_players()
                                        .values()
                                        .find(|p| p.map_side.map_player_name == name)
                                        .and_then(|p| emblem(p.team))
                                        .and_then(&mut resolve)
                                }
                            };
                            roster_row(&player, translate, art)
                        })
                        .collect();
                    let (bounds, close) =
                        roster_geometry((0, 0), width, height, rows.len(), 1., 1.);
                    let card = MatchRoster {
                        id: 0,
                        bounds,
                        close,
                        close_state: WindowState::empty(),
                        headings: ["Player", "Army", "Team", "Status"].map(str::to_owned),
                        rows,
                    };
                    (card.paint(layer(&card.bounds), 1., 1.), card.close)
                } else {
                    let entries = client
                        .diplomacy()
                        .briefing_text_list()
                        .iter()
                        .map(|key| translate(key, key).trim().to_owned())
                        .filter(|text| !text.is_empty())
                        .collect();
                    let (bounds, close) = briefing_geometry(width, height);
                    let card = MissionBriefing {
                        id: 0,
                        bounds,
                        close,
                        close_state: WindowState::empty(),
                        entries,
                        title: crate::gpui_menu::save_map_label_with_text(
                            self.game_logic.get_current_map_name(),
                            |key| manager.fetch_game_text(key),
                        ),
                        emblem: self
                            .game_logic
                            .local_player_id()
                            .and_then(|id| self.game_logic.get_player(id))
                            .and_then(|p| emblem(p.team))
                            .and_then(&mut resolve),
                    };
                    (card.paint(layer(&card.bounds), 1., 1.), card.close)
                }
            });
        Some((panel, [close.0, close.1, close.2, close.3]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windowless_briefing_preserves_footer_insets_and_viewport_margin() {
        for (width, height) in [(640., 400.), (1024., 768.), (3840., 2160.)] {
            let (panel, button) = briefing_geometry(width, height);
            assert!(panel.2 as f32 <= width - 32. && panel.3 as f32 <= height - 32.);
            assert_eq!(panel.2 - button.0 - button.2, panel.3 - button.1 - button.3);
            assert_eq!(
                communicator_frame(&panel, &button, 1., 1.).0,
                panel.2 as f32
            );
        }
    }
}
