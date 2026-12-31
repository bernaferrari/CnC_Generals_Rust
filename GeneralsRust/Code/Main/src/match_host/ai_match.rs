//! Offline two-computer lobby for simulation tools. Retain the retail harness
//! rules and slot positions. Only the player selections and controllers change.

use super::{HeadlessSkirmish, SharedSkirmishAssets};
use crate::ai::AIDifficulty;
use crate::game_logic::VictoryCondition;
use crate::skirmish_config::{SkirmishPlayerTemplateSelection, apply_skirmish_config};

impl SharedSkirmishAssets {
    /// Start a fresh world at frame zero with two exact PlayerTemplate names.
    pub fn start_ai_match(
        &self,
        map_path: &str,
        seed: u32,
        templates: [&str; 2],
        difficulty: AIDifficulty,
    ) -> Result<HeadlessSkirmish, String> {
        let mut logic = self.definitions.boot_skirmish_world()?;
        let mut config = self.definitions.skirmish_config(map_path);
        config.random_seed = seed;
        let store = &self.definitions.player_templates;
        for (slot, name) in config.slots.iter_mut().zip(templates) {
            let template = store
                .find_template(name)
                .ok_or_else(|| format!("missing {name}"))?;
            slot.player_template =
                SkirmishPlayerTemplateSelection::exact_template_name_in(name, store);
            slot.faction = template.get_base_side().into();
            slot.player_name = format!("AI {}", slot.slot_index + 1);
            slot.is_human = false;
            slot.ai_difficulty = Some(format!("{difficulty:?}"));
        }
        logic.with_own_services_mut(|world| -> Result<(), String> {
            apply_skirmish_config(world, &config)?;
            if !world.load_map(map_path) {
                return Err(format!("cannot load {map_path}"));
            }
            for (id, name) in [0, 1].into_iter().zip(templates) {
                let player = world
                    .get_player(id)
                    .ok_or_else(|| format!("missing slot {id}"))?;
                let template = world
                    .resolved_player_template(id)
                    .ok_or_else(|| format!("missing {name} binding"))?;
                if player.is_human
                    || !player.is_alive
                    || player.is_observer
                    || template.get_name() != name
                    || !world.is_host_ai_active(id)
                    || world.host_ai_difficulty(id) != Some(difficulty)
                    || !world.host_objects().registered_values().any(|o| {
                        o.owner_player_id == Some(id)
                            && o.is_alive()
                            && o.get_template()
                                .name
                                .eq_ignore_ascii_case(template.get_starting_building())
                    })
                {
                    return Err(format!(
                        "slot {id} failed to initialize {name} with {difficulty:?} AI"
                    ));
                }
            }
            Ok(())
        })?;
        Ok(HeadlessSkirmish { logic })
    }
}

impl HeadlessSkirmish {
    /// Observe the completed tick without re-running victory or kill callbacks.
    pub fn outcome(&self) -> Option<VictoryCondition> {
        self.logic.current_victory_observation().outcome
    }

    /// Per-slot counters exclude any map-owned AI players.
    pub fn ai_actions(&self, player: u32) -> Option<u64> {
        self.logic
            .behavior
            .ai_manager
            .ai_players
            .get(&player)
            .map(|ai| ai.activity_count)
    }
}
