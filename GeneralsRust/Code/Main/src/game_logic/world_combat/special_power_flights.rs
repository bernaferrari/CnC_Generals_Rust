//! Host combat `impl GameLogic` — `special_power_flights`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

mod anthrax_cluster_emp_flights;
mod markers_and_pings;
mod tunnel_cave_bridge;
mod chinook_and_payloads;
mod chinook_controller;
#[cfg(test)]
mod bridge_ocl_receiving_owner_tests;
#[cfg(test)]
mod initial_transport_payload_owner_tests;
#[cfg(test)]
mod initial_transport_disabled_mask_tests;

impl GameLogic {
    #[cfg(test)]
    pub fn tensile_formation_registry(
        &self,
    ) -> &crate::game_logic::host_tensile_formation::HostTensileFormationRegistry {
        &self.behavior.behavior_modules.tensile_formation_reg
    }

    /// Record a residual Overlord BattleBunker enter (tests / host path).
    pub fn record_overlord_bunker_enter(&mut self) {
        #[cfg(test)] {
        self.observations.support.overlord_bunker_enters =
            self.observations.support.overlord_bunker_enters.saturating_add(1);
        }
    }

    /// Record a residual Overlord BattleBunker exit/evacuate (tests / host path).
    pub fn record_overlord_bunker_exit(&mut self) {
        #[cfg(test)] { self.observations.support.overlord_bunker_exits = self.observations.support.overlord_bunker_exits.saturating_add(1); }
    }
}

impl GameLogic {
    /// TransportContain.cpp:457-459 creates InitialPayload before its ordinary
    /// transport update. An empty passenger list is never a birth/retry signal.
    pub(crate) fn update_initial_transport_payloads_with_effects(
        &mut self,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // GameLogic::registerObject clamps a constructor's first wake to1.
        if self.timing.frame == 0 {
            return Ok(());
        }
        // GameLogic.cpp3721-3723 and UpdateModule.h154-157: this module
        // processes DISABLEDMASK_NONE, so any disabled bit defers its update.
        // Dying/zero-health and UNDER_CONSTRUCTION are separate source state.
        let carriers: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(id, object)| {
                (!object.has_disabled_type()
                    && !object.transit.passengers.initial_transport_payload_created
                    && (object.transit.passengers.is_listening_outpost_transport
                        || object.transit.passengers.is_troop_crawler_transport
                        || object.thing().template.transport.contain_module.kind
                            == crate::game_logic::ContainModuleKind::RiderChange))
                    .then_some((*id, object.display.visual_object_generation))
            })
            .collect();
        for (id, generation) in carriers {
            let Some((team, position, listening, crawler, rider_payload, owner)) = self
                .objects
                .get(&id)
                .filter(|object| {
                    !object.has_disabled_type()
                        && object.display.visual_object_generation == generation
                        && !object.transit.passengers.initial_transport_payload_created
                })
                .map(|object| {
                    (
                        object.team,
                        object.get_position(),
                        object.transit.passengers.is_listening_outpost_transport,
                        object.transit.passengers.is_troop_crawler_transport,
                        object.thing().template.transport.contain_module.initial_transport_payload.clone(),
                        object.owner_player_id,
                    )
                })
            else {
                continue;
            };
            if self.objects[&id].thing().template.transport.contain_module.kind
                == crate::game_logic::ContainModuleKind::RiderChange
            {
                // C++ resolves RiderN through the session's ThingFactory.
                let roster: Vec<_> = self.objects[&id].thing().template.transport.contain_module
                    .rider_change_riders.iter().map(|row| row.template_name.clone()).collect();
                for template in roster {
                    self.ensure_host_spawn_template(&template);
                }
            }
            if listening {
                self.apply_listening_outpost_initial_payload_with_effects_checked(
                    id, team, position, None, ui,
                )?;
            } else if crawler {
                self.apply_troop_crawler_initial_payload_with_effects_checked(
                    id, team, position, None, ui,
                )?;
            } else {
                // Keep the latch false throughout callbacks: RiderChange's
                // onContaining suppresses evacuation until createPayload ends.
                let result = (|| -> generals_sim::GameLogicResult<()> {
                    if let Some((name, count)) = rider_payload {
                        for _ in 0..count.max(0) {
                            let Some(rider_id) = self.create_object_for_owner_or_team_with_effects_checked(
                                &name, team, owner, glam::Vec3::ZERO, None, ui,
                            )? else {
                                continue;
                            };
                            if !self.objects.get(&id).is_some_and(|object| {
                                object.display.visual_object_generation == generation
                            }) {
                                break;
                            }
                            // Invalid riders remain real, uncontained objects,
                            // just as the source's failed admission does.
                            let _ = self.rider_change_initial_payload_with_effects(rider_id, id, ui)?;
                        }
                    }
                    Ok(())
                })();
                if let Some(object) = self.objects.get_mut(&id)
                    .filter(|object| object.display.visual_object_generation == generation)
                {
                    object.transit.passengers.initial_transport_payload_created = true;
                }
                result?;
                continue;
            }
            // Original createPayload sets the latch after admission. A failed
            // semantic child birth propagates instead of pretending success.
            if let Some(object) = self
                .objects
                .get_mut(&id)
                .filter(|object| object.display.visual_object_generation == generation)
            {
                object.transit.passengers.initial_transport_payload_created = true;
            }
        }
        Ok(())
    }
}
