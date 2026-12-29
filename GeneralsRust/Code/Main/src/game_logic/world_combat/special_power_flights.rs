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

/// The carrier is revisited after child constructors and placement callbacks.
/// A reused id must never inherit an earlier carrier's passengers or latch.
#[derive(Clone, Copy)]
struct PayloadCarrier {
    id: ObjectId,
    generation: u64,
}

impl PayloadCarrier {
    fn matches(self, object: &Object) -> bool {
        object.display.visual_object_generation == self.generation
    }

    fn get(self, world: &GameLogic) -> Option<&Object> {
        world.objects.get(&self.id).filter(|o| self.matches(o))
    }

    fn get_mut(self, world: &mut GameLogic) -> Option<&mut Object> {
        world.objects.get_mut(&self.id).filter(|o| self.matches(o))
    }
}

#[derive(Clone, Copy)]
enum InitialPayload {
    Infantry(chinook_and_payloads::InfantryPayload),
    Riders,
}

fn pending_payload(object: &Object) -> Option<InitialPayload> {
    use chinook_and_payloads::InfantryPayload;
    let passengers = &object.transit.passengers;
    // GameLogic.cpp:3721-3723 and UpdateModule.h:154-157. This module
    // processes DISABLEDMASK_NONE. Dying and under construction are separate.
    if object.has_disabled_type() || passengers.initial_transport_payload_created {
        None
    } else if passengers.is_listening_outpost_transport {
        Some(InitialPayload::Infantry(InfantryPayload::TankHunters))
    } else if passengers.is_troop_crawler_transport {
        Some(InitialPayload::Infantry(InfantryPayload::RedGuards))
    } else if object.thing().template.transport.contain_module.kind
        == ContainModuleKind::RiderChange
    {
        Some(InitialPayload::Riders)
    } else {
        None
    }
}

impl GameLogic {
    /// TransportContain.cpp:457-459 creates InitialPayload before its ordinary
    /// transport update. An empty passenger list is never a birth/retry signal.
    pub(crate) fn update_initial_transport_payloads_with_effects(
        &mut self,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.timing.frame == 0 {
            return Ok(());
        }
        let carriers: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(id, object)| {
                pending_payload(object)?;
                Some(PayloadCarrier {
                    id: *id,
                    generation: object.display.visual_object_generation,
                })
            })
            .collect();
        for carrier in carriers {
            let Some(object) = carrier.get(self) else {
                continue;
            };
            let Some(payload) = pending_payload(object) else {
                continue;
            };
            let module = &object.thing().template.transport.contain_module;
            if module.kind == ContainModuleKind::RiderChange {
                let roster: Vec<_> = module
                    .rider_change_riders
                    .iter()
                    .map(|row| row.template_name.clone())
                    .collect();
                for template in roster {
                    self.ensure_host_spawn_template(&template);
                }
            }

            // RiderChange suppresses evacuation until createPayload returns,
            // including a rejected rider. Infantry creation errors abort first.
            let result = match payload {
                InitialPayload::Infantry(kind) => {
                    self.load_initial_infantry(carrier, kind, ui)?;
                    Ok(())
                }
                InitialPayload::Riders => self.create_initial_riders(carrier, ui),
            };
            if let Some(object) = carrier.get_mut(self) {
                object.transit.passengers.initial_transport_payload_created = true;
            }
            result?;
        }
        Ok(())
    }

    fn create_initial_riders(
        &mut self,
        carrier: PayloadCarrier,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(object) = carrier.get(self) else {
            return Ok(());
        };
        let Some((name, count)) = object
            .thing()
            .template
            .transport
            .contain_module
            .initial_transport_payload
            .clone()
        else {
            return Ok(());
        };
        let (team, owner) = (object.team, object.owner_player_id);
        for _ in 0..count {
            let Some(rider) = self.create_object_for_owner_or_team_with_effects_checked(
                &name,
                team,
                owner,
                Vec3::ZERO,
                None,
                ui,
            )?
            else {
                continue;
            };
            if carrier.get(self).is_none() {
                break;
            }
            // A rejected rider remains a real, uncontained object.
            self.rider_change_initial_payload_with_effects(rider, carrier.id, ui)?;
        }
        Ok(())
    }
}
