//! Immutable Diplomacy.cpp observations from this actual native match.
use super::*;
#[cfg(feature = "game_client")]
impl CnCGameEngine {
    pub(super) fn receiving_diplomacy_world_facts(
        &self,
    ) -> Result<game_client::gui::callbacks::diplomacy::DiplomacyWorldFacts, String> {
        let multiplayer = self.receiving_observer_multiplayer();
        use game_client::gui::callbacks::diplomacy::{
            DiplomacyWorldFacts, DiplomaticRelationship, PlayerInfo, PlayerStatus,
        };
        let chat = super::chat_owner::chat_world_facts_from_world(&self.game_logic, multiplayer)
            .ok_or("Diplomacy requires an admitted local player")?;
        let mut players = HashMap::new();
        for slot in 0..8 {
            let Some(facts) = chat.slots[slot] else {
                continue;
            };
            let name = format!("player{slot}");
            let player = self
                .game_logic
                .get_players()
                .values()
                .find(|p| p.map_side.map_player_name == name)
                .ok_or("named native player disappeared")?;
            let source = self
                .game_logic
                .definitions.player_setup.initial_skirmish_admission
                .as_deref()
                .and_then(|a| a.source.as_ref())
                .map(|info| &info.slots[slot]);
            let admitted = self.game_logic.definitions.player_setup.initial_skirmish_admission.as_deref()
                .and_then(|a| a.config.slots.iter().find(|entry| entry.slot_index == slot));
            let settings = self.game_logic.definitions.player_setup.multiplayer_definitions.as_deref();
            let visibility = self.game_logic.definitions.player_setup.initial_skirmish_admission.as_deref().zip(admitted)
                .map(|(game, slot)| super::shell::saved_load_screen::slot_visibility(game, slot, settings));
            let side = if visibility.as_ref().is_some_and(|v| v.observer) {
                "GUI:Observer".to_owned()
            } else if visibility.as_ref().is_some_and(|v| v.hide_template) {
                "GUI:Random".to_owned()
            } else {
                self.game_logic.player_template_identity(player.id)
                .and_then(|identity| self.game_logic.resolve_player_template_identity(identity))
                .map(|template| template.get_display_name().to_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| format!("{:?}", player.team))
            };
            let (r, g, b) = player.color_rgb;
            let color = visibility.and_then(|view| {
                let index = if view.observer { -2 } else if view.hide_color {
                    source?.orig_color
                } else {
                    return None;
                };
                settings?.get_color_value(index)
            }).unwrap_or_else(|| u32::from_be_bytes([255, r, g, b]));
            players.insert(
                slot as i32,
                PlayerInfo {
                    name: source
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| player.name.clone()),
                    side,
                    team: admitted.map_or(player.alliance_team, |entry| entry.team),
                    is_human: admitted.map_or(player.is_human, |entry| entry.is_human),
                    color,
                    status: if player.is_observer {
                        PlayerStatus::Observer
                    } else if player.is_alive {
                        PlayerStatus::Active
                    } else {
                        PlayerStatus::Defeated
                    },
                    relationship: if facts.is_local || facts.mutually_allied {
                        DiplomaticRelationship::Ally
                    } else {
                        DiplomaticRelationship::Neutral
                    },
                    is_muted: facts.muted,
                },
            );
        }
        Ok(DiplomacyWorldFacts {
            input_enabled: self.gameplay_ui_active(),
            intro_movie: self.game_logic.scenario.scripting.intro_movie_playing,
            loading_map: self.game_logic.is_loading_map(),
            multiplayer: multiplayer,
            local_slot: chat.local_slot.map(i32::from),
            players,
        })
    }
}
