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
    let side = if let Some((_, suffix)) = player.side.split_once(':') {
        translate(&player.side, suffix)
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

/// The same completed HUD owns both the panel contents and its close target.
#[derive(PartialEq)]
pub(super) enum NativeBriefing {
    Roster(MatchRoster),
    Mission(MissionBriefing),
}

pub(super) fn capture(
    world: &crate::game_logic::GameLogic,
    client: &game_client::core::GameClient,
    manager: &game_client::gui::window_manager::WindowManager,
    facts: game_client::gui::callbacks::diplomacy::DiplomacyWorldFacts,
    window: &Window,
    resolve: &mut impl FnMut(&str) -> Option<Artwork>,
) -> NativeBriefing {
    let roster = facts.multiplayer
        || world.isInNetworkGame()
        || world.game_mode() == crate::game_logic::GameMode::Skirmish;
    let width = f32::from(window.viewport_size().width);
    let height = f32::from(window.viewport_size().height);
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
                        world
                            .get_players()
                            .values()
                            .find(|p| p.map_side.map_player_name == name)
                            .and_then(|p| emblem(p.team))
                            .and_then(&mut *resolve)
                    }
                };
                roster_row(&player, translate, art)
            })
            .collect();
        let (bounds, close) =
            roster_geometry((0, 0), width, height, rows.len(), 1., 1.);
        NativeBriefing::Roster(MatchRoster {
            id: 0,
            bounds,
            close,
            close_state: WindowState::empty(),
            headings: ["Player", "Army", "Team", "Status"].map(str::to_owned),
            rows,
        })
    } else {
        let entries = client
            .diplomacy()
            .briefing_text_list()
            .iter()
            .map(|key| translate(key, key).trim().to_owned())
            .filter(|text| !text.is_empty())
            .collect();
        let (bounds, close) = briefing_geometry(width, height);
        NativeBriefing::Mission(MissionBriefing {
            id: 0,
            bounds,
            close,
            close_state: WindowState::empty(),
            entries,
            title: crate::gpui_menu::save_map_label_with_text(
                world.get_current_map_name(),
                |key| manager.fetch_game_text(key),
            ),
            emblem: world
                .local_player_id()
                .and_then(|id| world.get_player(id))
                .and_then(|p| emblem(p.team))
                .and_then(&mut *resolve),
        })
    }
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn briefing_card(
        &self,
        window: &Window,
    ) -> Option<(Div, [i32; 4])> {
        if !self.control.control_bar.native_hud() || !self.control.game_client.diplomacy().is_active() {
            return None;
        }
        let host = self.application.gpui_menu.as_ref()?;
        if host.hud_art.world_epoch != self.render.host_direct_visual_world_epoch {
            return None;
        }
        let width = f32::from(window.viewport_size().width);
        let height = f32::from(window.viewport_size().height);
        let layer = |bounds: &Rect| {
            div()
                .absolute()
                .left(px(((width - bounds.2 as f32) / 2.).round()))
                .top(px(((height - bounds.3 as f32) / 2.).round()))
                .w(px(bounds.2 as f32))
                .h(px(bounds.3 as f32))
        };
        let (panel, close) = match host.hud.native_briefing.as_ref()? {
            NativeBriefing::Roster(card) => (card.paint(layer(&card.bounds), 1., 1.), &card.close),
            NativeBriefing::Mission(card) => (card.paint(layer(&card.bounds), 1., 1.), &card.close),
        };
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
