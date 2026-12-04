//! Host combat `impl GameLogic` split.
//! Submodules are grandchildren of `game_logic.rs`; `pub(in super::super)`
//! matches the previous `pub(super)` visibility on the flat file.
#![allow(unused_imports, non_snake_case)]

mod air_and_mig;
mod base_defense_lasers;
mod drones_and_garrison;
pub(crate) use drones_and_garrison::apply_leftover_open_contain_door_pulse;
pub(crate) use drones_and_garrison::open_contain_exit_path;
mod fire_spread;
mod gps_and_fields;
mod heroes_and_plans;
mod infantry_weapons;
mod horde_update;
mod missile_defenders;
mod mob_member_slaved_update;
pub(in crate::game_logic) mod ocl_and_scud;
mod passive_weapon_fire;
mod registries;
mod slaved_update;
mod special_power_flights;
mod strategy_center;
mod streams_and_rpg;
mod tanks_and_upgrades;
mod temporary_weapon_fire;
mod temporary_weapon_force;
mod temporary_weapon_status;
mod vehicle_shells;
mod weapon_barrel_topology;
mod weapon_discharge;
pub(in crate::game_logic) mod weapon_effect_definitions;
pub(in crate::game_logic) use weapon_discharge::AcceptedWeaponDischarge;
mod weapon_fire_effects;
pub(crate) mod weapon_visual_capture;
mod weapon_visual_freeze;

#[cfg(test)]
mod temporary_weapon_fire_tests;
#[cfg(test)]
mod weapon_visual_dispatch_tests;

#[cfg(test)]
mod projectile_body_owner_tests;
#[cfg(test)]
mod residual_attribution_tests;
#[cfg(test)]
mod contamination_field_parity_tests;

#[cfg(test)]
mod passive_weapon_fire_tests;

#[cfg(test)]
mod weapon_fire_effects_tests;

#[cfg(test)]
pub(in crate::game_logic) mod slaved_update_tests;

#[cfg(test)]
mod scud_native_lifecycle_tests;

#[cfg(test)]
mod default_autoheal_owner_tests;

impl super::GameLogic {
    /// Collect both roles in registration order. Callers must reread payloads
    /// after transport updates, which can create or destroy them.
    fn collect_delivery_flight_objects(
        &self,
        is_transport: impl Fn(&super::Object) -> bool,
        is_payload: impl Fn(&super::Object) -> bool,
    ) -> (Vec<super::ObjectId>, Vec<super::ObjectId>) {
        let mut transports = Vec::new();
        let mut payloads = Vec::new();
        for (id, object) in self.objects.registered() {
            let transport = is_transport(object);
            let payload = is_payload(object);
            if (transport || payload) && object.is_alive() {
                if transport {
                    transports.push(*id);
                }
                if payload {
                    payloads.push(*id);
                }
            }
        }
        (transports, payloads)
    }
}
