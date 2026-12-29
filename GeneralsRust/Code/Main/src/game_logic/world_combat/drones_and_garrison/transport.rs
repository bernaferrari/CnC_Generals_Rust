use super::super::super::*;

#[cfg(test)]
#[path = "transport_tests.rs"]
mod tests;

impl GameLogic {
    /// Residual fire-from-transport: docked passengers auto-engage nearest
    /// enemy in weapon range. HelixContain riders fire from hull origin +8 Y
    /// (`HelixContain::redeployOccupants`). Other transports use sequential
    /// `FIREPOINT` bones (`OpenContain::putObjAtNextFirePoint`); hull if none.
    pub(in crate::game_logic) fn try_transport_passenger_fire_with_effects(
        &mut self,
        passenger_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let current_time = self.timing.frame as f32 * LOGIC_FRAME_TIMESTEP;

        let Some(attacker) = self.objects.get(&passenger_id) else {
            return Ok(());
        };
        if !attacker.is_alive() {
            return Ok(());
        }

        let container_id = attacker.container_id();
        let Some(cid) = container_id else {
            return Ok(());
        };
        let Some(container) = self.objects.get(&cid) else {
            return Ok(());
        };
        // C++ ActiveBody::onSubdualChange → OpenContain::orderAllPassengersToIdle
        // (flashbang / ECM-jammed Humvee/Chinook). Garrison sibling already
        // gates DISABLED_SUBDUED; transport residual fire did not.
        if container.status.disabled.subdued {
            return Ok(());
        }
        // C++ OverlordContain::isPassengerAllowedToFire — nested contain voids fire.
        let outer = container
            .transit.contained_by
            .filter(|outer| self.redirected_containment_owner(*outer) == cid);
        if !self.passenger_allowed_to_fire(passenger_id) {
            return Ok(());
        }
        let helix_rider = container.transit.passengers.is_helix_transport
            && container.transit.passengers.overlord_portable_occupant == Some(passenger_id);

        let is_battle_bus = container.is_battle_bus_style_container();
        let is_combat_chinook = container.is_combat_chinook_style_container();
        let is_listening_outpost = container.is_listening_outpost_style_container();
        let portable_rider = attacker.is_kind_of(KindOf::PortableStructure);
        let ranges = self.passenger_attack_ranges(attacker, !portable_rider);
        let max_range = ranges.into_iter().flatten().fold(0.0_f32, f32::max);
        if max_range <= 0.0 {
            return Ok(());
        }
        let passenger_index = container
            .contained_unit_ids()
            .iter()
            .position(|&id| id == passenger_id)
            .unwrap_or(0);
        let fire_pos = if helix_rider {
            // The separate portable structure follows the hull itself; only
            // the TransportContain passenger roster is redeployed at +8.
            attacker.get_position()
        } else {
            self.transport_passenger_fire_origin(
                outer
                    .and_then(|id| self.objects.get(&id))
                    .unwrap_or(container),
                passenger_index,
                presentation_effects.pristine_bones,
            )
        };
        let mut best = None;
        for (&id, target) in self.objects.registered() {
            let distance = fire_pos.distance(target.get_position());
            if distance > max_range || best.is_some_and(|(_, d, _)| distance >= d)
                || !self.passenger_can_target(attacker, target)
            {
                continue;
            }
            let Some(slot) = self.select_receiving_combat_weapon_slot(attacker, target, current_time)
            else {
                continue;
            };
            if let Some(&Some(range)) = ranges.get(usize::from(slot))
                && range > 0.0 && distance <= range
            {
                best = Some((id, distance, slot));
            }
        }

        let Some((target_id, _, slot)) = best else {
            return Ok(());
        };

        if !self.fire_owned_passive_weapon_with_effects(
            passenger_id,
            target_id,
            slot,
            fire_pos,
            presentation_effects,
        )? {
            return Ok(());
        }

        if portable_rider {
            return Ok(());
        }
        if is_battle_bus {
            self.logistics.transports.battle_bus.record_passenger_fire();
        } else if is_combat_chinook {
            self.logistics.transports.combat_chinook.record_passenger_fire();
        } else if is_listening_outpost {
            self.logistics.transports.listening_outpost.record_passenger_fire();
        }
        Ok(())
    }

    /// C++ `OpenContain::markAllPassengersDetected` (`OpenContain.cpp:1322-1343`).
    /// Reveal `KINDOF_STEALTH_GARRISON` riders immediately before an evac dump
    /// so they do not walk out still cloaked.
    pub(crate) fn mark_all_passengers_detected(&mut self, container_id: ObjectId) {
        let occupants = self
            .objects
            .get(&container_id)
            .map(|c| c.contained_units())
            .unwrap_or_default();
        for pid in occupants {
            if self
                .objects
                .get(&pid)
                .is_some_and(|o| o.is_kind_of(KindOf::StealthGarrison))
            {
                self.mark_stealth_detected(pid, 0);
            }
        }
    }
}
