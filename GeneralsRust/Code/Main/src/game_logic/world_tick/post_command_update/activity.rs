//! Per-object scheduling flags shared by the roster and the frame dispatcher.
//! The roster re-evaluates touched rows and summarizes 64 slots at a time.
use super::*;

impl GameLogic {
    pub(in crate::game_logic) const GUN_CONTACT: u64 = 1 << 49;
    pub(in crate::game_logic) const FIRE_CLOCK: u64 = 1 << 50;
    pub(in crate::game_logic) const STUN_OR_LANDING: u64 = 1 << 51;
    pub(in crate::game_logic) const DEBRIS: u64 = 1 << 52;
    pub(in crate::game_logic) const AIR_OBSTACLE: u64 = 1 << 47;
    pub(in crate::game_logic) const AIRCRAFT_WAKE: u64 = 1 << 48;
    pub(in crate::game_logic) const STATE_PARTICLES: u64 = 1 << 46;
    pub(in crate::game_logic) const RADIATION_FIELD: u64 = 1;
    pub(in crate::game_logic) const TOXIN_FIELD: u64 = 1 << 1;
    pub(in crate::game_logic) const FIRE_FIELD: u64 = 1 << 2;

    pub(in crate::game_logic) const BIT_WHOLE_PLAYER_HEAL: u64 = 1 << 3;
    pub(in crate::game_logic) const BIT_INITIAL_TRANSPORT_PAYLOAD: u64 = 1 << 4;
    pub(in crate::game_logic) const BIT_OCCUPANTS: u64 = 1 << 5;
    pub(in crate::game_logic) const BIT_OVERCHARGE: u64 = 1 << 6;
    pub(in crate::game_logic) const BIT_HORDE: u64 = 1 << 7;
    pub(in crate::game_logic) const BIT_TENSILE: u64 = 1 << 8;
    pub(in crate::game_logic) const BIT_FIRE_SPREAD: u64 = 1 << 9;
    pub(in crate::game_logic) const BIT_BASE_REGEN: u64 = 1 << 10;
    pub(in crate::game_logic) const BIT_ANIM_STEER: u64 = 1 << 11;
    pub(in crate::game_logic) const BIT_FLOAT: u64 = 1 << 12;
    pub(in crate::game_logic) const BIT_PRONE: u64 = 1 << 13;
    pub(in crate::game_logic) const BIT_RADIUS_DECAL: u64 = 1 << 14;
    pub(in crate::game_logic) const BIT_SMART_BOMB: u64 = 1 << 15;
    pub(in crate::game_logic) const BIT_SPECTRE: u64 = 1 << 16;
    pub(in crate::game_logic) const BIT_FUEL_AIR: u64 = 1 << 17;
    pub(in crate::game_logic) const BIT_CARPET_BOMB: u64 = 1 << 18;
    pub(in crate::game_logic) const BIT_ANTHRAX_BOMB: u64 = 1 << 19;
    pub(in crate::game_logic) const BIT_RAILED_TRANSPORT: u64 = 1 << 20;
    pub(in crate::game_logic) const BIT_RAILED_DOCK: u64 = 1 << 21;
    pub(in crate::game_logic) const BIT_QUEUE_EXIT: u64 = 1 << 22;
    pub(in crate::game_logic) const BIT_AMBULANCE: u64 = 1 << 23;
    pub(in crate::game_logic) const BIT_POINT_DEFENSE: u64 = 1 << 24;
    pub(in crate::game_logic) const BIT_SPAWN_BEHAVIOR: u64 = 1 << 25;
    pub(in crate::game_logic) const BIT_DEFAULT_AUTO_HEAL: u64 = 1 << 26;
    pub(in crate::game_logic) const BIT_ANGRY_MOB: u64 = 1 << 27;
    pub(in crate::game_logic) const BIT_HELIX_NAPALM_PROJ: u64 = 1 << 28;
    pub(in crate::game_logic) const BIT_AURORA_BOMB_PROJ: u64 = 1 << 29;
    pub(in crate::game_logic) const BIT_FIREWALL_SEG: u64 = 1 << 30;
    pub(in crate::game_logic) const BIT_PROPAGANDA_TOWER: u64 = 1 << 31;
    pub(in crate::game_logic) const BIT_WAVE_GUIDE: u64 = 1 << 32;
    pub(in crate::game_logic) const BIT_SUPERWEAPON_FX_OBJ: u64 = 1 << 33;
    pub(in crate::game_logic) const BIT_MINES_AND_TRAPS: u64 = 1 << 34;
    pub(in crate::game_logic) const BIT_MICROWAVE: u64 = 1 << 35;
    pub(in crate::game_logic) const BIT_RADAR_VAN_PING: u64 = 1 << 36;
    pub(in crate::game_logic) const BIT_SPY_SAT_PING: u64 = 1 << 37;
    pub(in crate::game_logic) const BIT_SCUD_FLIGHT: u64 = 1 << 38;
    pub(in crate::game_logic) const BIT_ARTILLERY_FLIGHT: u64 = 1 << 39;
    pub(in crate::game_logic) const BIT_A10_FLIGHT: u64 = 1 << 40;
    pub(in crate::game_logic) const BIT_LEAFLET_FLIGHT: u64 = 1 << 41;
    pub(in crate::game_logic) const BIT_DAISY_CUTTER_FLIGHT: u64 = 1 << 42;
    pub(in crate::game_logic) const BIT_CLUSTER_MINES_FLIGHT: u64 = 1 << 43;
    pub(in crate::game_logic) const BIT_PARADROP_FLIGHT: u64 = 1 << 44;
    pub(in crate::game_logic) const BIT_RAILROAD: u64 = 1 << 45;
    pub(in crate::game_logic) const BIT_EMP_FLIGHT: u64 = 1 << 53;

    pub(in crate::game_logic) fn object_activity(obj: &crate::game_logic::Object) -> u64 {
        use crate::game_logic::host_deliver_payload::CargoPayload;
        let mut mask = 0u64;
        let tmpl = obj.get_template();
        if obj.is_kind_of(crate::game_logic::KindOf::Structure) {
            mask |= Self::AIR_OBSTACLE;
        }
        if obj.is_kind_of(crate::game_logic::KindOf::Aircraft) {
            mask |= Self::AIRCRAFT_WAKE;
        }
        if obj.motion.shock.stun_frames > 0 || obj.motion.collision.landing_bounce.audio_pending > 0 {
            mask |= Self::STUN_OR_LANDING;
        }
        if obj.display.appearance.debris_draw.is_some() {
            mask |= Self::DEBRIS;
        }
        if super::super::super::contact_geometry::TrafficShape::has_gun(obj) {
            mask |= Self::GUN_CONTACT;
        }
        if tmpl.modules.receiving_object_definition.is_none()
            || (tmpl.draw.has_particle_sys_bones
                && (tmpl.draw.has_default_particle_sys_bones
                    || obj.model_condition_bits & tmpl.draw.particle_sys_bone_condition_mask != 0))
        {
            mask |= Self::STATE_PARTICLES;
        }
        // Fast branchless precheck for rare dynamic bool flags (all false
        // on 99%+ of objects in ordinary skirmishes).
        let rare_bool = u8::from(obj.effects.area_effect.nuke_radiation_field)
            | u8::from(obj.effects.area_effect.anthrax_toxin_field)
            | u8::from(obj.effects.area_effect.inferno_fire_field)
            | u8::from(obj.work.production.overcharge_enabled)
            | u8::from(obj.effects.payload.carpet_bomb_payload)
            | u8::from(obj.effects.payload.anthrax_bomb_payload)
            | u8::from(obj.squad.angry_mob_member)
            | u8::from(obj.effects.payload.helix_napalm_bomb_projectile)
            | u8::from(obj.effects.payload.aurora_bomb_projectile)
            | u8::from(obj.effects.area_effect.firewall_segment)
            | u8::from(obj.effects.payload.spectre_howitzer_shell)
            | u8::from(obj.effects.area_effect.particle_orbital_laser)
            | u8::from(obj.effects.area_effect.particle_connector_laser)
            | u8::from(obj.effects.area_effect.particle_trail_remnant)
            | u8::from(obj.effects.payload.booby_trap_special)
            | u8::from(obj.effects.area_effect.radar_van_ping)
            | u8::from(obj.effects.area_effect.spy_satellite_ping)
            | u8::from(obj.effects.payload.leaflet_container)
            | u8::from(obj.effects.payload.daisy_cutter_bomb)
            | u8::from(obj.effects.payload.emp_pulse_bomb)
            | u8::from(obj.effects.payload.cluster_mines_bomb)
            | u8::from(obj.effects.payload.paradrop_parachute);
        if rare_bool != 0 {
            if obj.effects.area_effect.nuke_radiation_field {
                mask |= Self::RADIATION_FIELD;
            }
            if obj.effects.area_effect.anthrax_toxin_field {
                mask |= Self::TOXIN_FIELD;
            }
            if obj.effects.area_effect.inferno_fire_field {
                mask |= Self::FIRE_FIELD;
            }
            if obj.work.production.overcharge_enabled {
                mask |= Self::BIT_OVERCHARGE;
            }
            if obj.effects.payload.carpet_bomb_payload {
                mask |= Self::BIT_CARPET_BOMB;
            }
            if obj.effects.payload.anthrax_bomb_payload {
                mask |= Self::BIT_ANTHRAX_BOMB;
            }
            if obj.squad.angry_mob_member {
                mask |= Self::BIT_ANGRY_MOB;
            }
            if obj.effects.payload.helix_napalm_bomb_projectile {
                mask |= Self::BIT_HELIX_NAPALM_PROJ;
            }
            if obj.effects.payload.aurora_bomb_projectile {
                mask |= Self::BIT_AURORA_BOMB_PROJ;
            }
            if obj.effects.area_effect.firewall_segment {
                mask |= Self::BIT_FIREWALL_SEG;
            }
            if obj.effects.payload.spectre_howitzer_shell
                || obj.effects.area_effect.particle_orbital_laser
                || obj.effects.area_effect.particle_connector_laser
                || obj.effects.area_effect.particle_trail_remnant
            {
                mask |= Self::BIT_SUPERWEAPON_FX_OBJ;
            }
            if obj.effects.payload.booby_trap_special {
                mask |= Self::BIT_MINES_AND_TRAPS;
            }
            if obj.effects.area_effect.radar_van_ping {
                mask |= Self::BIT_RADAR_VAN_PING;
            }
            if obj.effects.area_effect.spy_satellite_ping {
                mask |= Self::BIT_SPY_SAT_PING;
            }
            if obj.effects.payload.leaflet_container {
                mask |= Self::BIT_LEAFLET_FLIGHT;
            }
            if obj.effects.payload.daisy_cutter_bomb {
                mask |= Self::BIT_DAISY_CUTTER_FLIGHT;
            }
            if obj.effects.payload.emp_pulse_bomb {
                mask |= Self::BIT_EMP_FLIGHT;
            }
            if obj.effects.payload.cluster_mines_bomb {
                mask |= Self::BIT_CLUSTER_MINES_FLIGHT;
            }
            if obj.effects.payload.paradrop_parachute {
                mask |= Self::BIT_PARADROP_FLIGHT;
            }
        }
        // Fast branchless precheck for rare dynamic Option modules.
        let rare_opt = u8::from(obj.condition.damage.fire_spread.is_some())
            | u8::from(obj.condition.healing.base_regenerate.is_some())
            | u8::from(obj.display.collapse.animation_steering.is_some())
            | u8::from(obj.display.collapse.float_update.is_some())
            | u8::from(obj.display.collapse.prone_update.is_some())
            | u8::from(obj.display.appearance.radius_decal_update.is_some())
            | u8::from(obj.aircraft.flights.smart_bomb_target_homing.is_some())
            | u8::from(obj.abilities.powers.spectre_gunship_update.is_some())
            | u8::from(obj.life.demise.fuel_air_gas_slow_death.is_some())
            | u8::from(obj.condition.healing.default_auto_heal.is_some())
            | u8::from(obj.effects.mine_data.is_some())
            | u8::from(obj.aircraft.flights.scud_storm_missile_flight.is_some())
            | u8::from(obj.aircraft.flights.artillery_barrage_transport.is_some())
            | u8::from(obj.aircraft.flights.a10_strike_transport.is_some())
            | u8::from(obj.effects.payload.leaflet_transport_target.is_some())
            | u8::from(obj.effects.payload.paradrop_transport_target.is_some());
        if rare_opt != 0 {
            if let Some(fire) = obj.condition.damage.fire_spread.as_ref().filter(|_| !obj.status.destroyed) {
                // Keep the broad gate: an initially cold tree can be ignited
                // after the mask snapshot but before this tick's fire pass.
                mask |= Self::BIT_FIRE_SPREAD;
                if fire.is_aflame() || (fire.spread_enabled && fire.next_spread_frame != u32::MAX) {
                    mask |= Self::FIRE_CLOCK;
                }
            }
            if obj.condition.healing.base_regenerate.is_some() {
                mask |= Self::BIT_BASE_REGEN;
            }
            if obj.display.collapse.animation_steering.is_some() {
                mask |= Self::BIT_ANIM_STEER;
            }
            if obj.display.collapse.float_update.is_some() {
                mask |= Self::BIT_FLOAT;
            }
            if obj.display.collapse.prone_update.is_some() {
                mask |= Self::BIT_PRONE;
            }
            if obj.display.appearance.radius_decal_update.is_some() {
                mask |= Self::BIT_RADIUS_DECAL;
            }
            if obj.aircraft.flights.smart_bomb_target_homing.is_some() {
                mask |= Self::BIT_SMART_BOMB;
            }
            if obj.abilities.powers.spectre_gunship_update.is_some() {
                mask |= Self::BIT_SPECTRE;
            }
            if obj.life.demise.fuel_air_gas_slow_death.is_some() {
                mask |= Self::BIT_FUEL_AIR;
            }
            if !obj.status.effectively_dead && obj.condition.healing.default_auto_heal.is_some() {
                mask |= Self::BIT_DEFAULT_AUTO_HEAL;
            }
            if obj.effects.mine_data.is_some() {
                mask |= Self::BIT_MINES_AND_TRAPS;
            }
            if obj.aircraft.flights.scud_storm_missile_flight.is_some() {
                mask |= Self::BIT_SCUD_FLIGHT;
            }
            if obj.aircraft.flights.artillery_barrage_transport.is_some() {
                mask |= Self::BIT_ARTILLERY_FLIGHT;
            }
            if obj.aircraft.flights.a10_strike_transport.is_some() {
                mask |= Self::BIT_A10_FLIGHT;
            }
            if obj.effects.payload.leaflet_transport_target.is_some() {
                mask |= Self::BIT_LEAFLET_FLIGHT;
            }
            if obj.effects.payload.paradrop_transport_target.is_some() {
                mask |= Self::BIT_PARADROP_FLIGHT;
            }
        }
        if !obj.transit.passengers.initial_transport_payload_created
            && (obj.transit.passengers.is_listening_outpost_transport
                || obj.transit.passengers.is_troop_crawler_transport
                || tmpl.transport.contain_module.kind == crate::game_logic::ContainModuleKind::RiderChange)
        {
            mask |= Self::BIT_INITIAL_TRANSPORT_PAYLOAD;
        }
        if !obj.transit.occupants.is_empty() {
            mask |= Self::BIT_OCCUPANTS;
        }
        if obj.has_tensile_formation() {
            mask |= Self::BIT_TENSILE;
        }
        if obj.aircraft.flights.cargo_delivery.is_some() {
            match obj.cargo_payload() {
                Some(CargoPayload::CarpetBombs) => mask |= Self::BIT_CARPET_BOMB,
                Some(CargoPayload::Anthrax(_)) => mask |= Self::BIT_ANTHRAX_BOMB,
                Some(CargoPayload::DaisyCutter(_)) => mask |= Self::BIT_DAISY_CUTTER_FLIGHT,
                Some(CargoPayload::EmpPulse { .. }) => mask |= Self::BIT_EMP_FLIGHT,
                Some(CargoPayload::ClusterMines) => mask |= Self::BIT_CLUSTER_MINES_FLIGHT,
                _ => {}
            }
        }
        if !obj.life.spawn_behavior.child_births().is_empty() {
            mask |= Self::BIT_ANGRY_MOB;
        }
        if obj.remote_charge_planter().is_some() {
            mask |= Self::BIT_MINES_AND_TRAPS;
        }

        // Static template bits: precomputed at admission for retail INI
        // definitions, collapsing 10 template checks into bitwise ORs.
        if let Some(uncond) = tmpl.classification.static_frame_mask {
            if tmpl.matches_name(&obj.identity.template_name) {
                mask |= uncond;
                let live = tmpl.classification.static_live_frame_mask;
                if live != 0 {
                    if !obj.status.effectively_dead {
                        mask |= live & (Self::BIT_WHOLE_PLAYER_HEAL | Self::BIT_POINT_DEFENSE);
                    }
                    if obj.is_alive() {
                        mask |= live & Self::BIT_AMBULANCE;
                    }
                    if !obj.status.destroyed {
                        mask |= live & Self::BIT_SPAWN_BEHAVIOR;
                    }
                }
                return mask;
            }
        }
        if !obj.status.effectively_dead
            && tmpl
                .draw.receiving_client_template
                .as_ref()
                .is_some_and(|t| t.has_whole_player_auto_heal())
        {
            mask |= Self::BIT_WHOLE_PLAYER_HEAL;
        }
        if tmpl.upgrades.horde_update.is_some() {
            mask |= Self::BIT_HORDE;
        }
        if !tmpl.transport.railed_path_prefix_name.is_empty()
            && tmpl.docking.dock_kind == crate::game_logic::DockKind::RailedTransport
        {
            mask |= Self::BIT_RAILED_TRANSPORT;
        }
        if tmpl
            .draw.receiving_client_template
            .as_ref()
            .is_some_and(|t| t.railed_dock.is_some())
        {
            mask |= Self::BIT_RAILED_DOCK;
        }
        if tmpl.construction.production_exit_metadata.is_some_and(|m| m.is_queue()) {
            mask |= Self::BIT_QUEUE_EXIT;
        }
        let need_ambulance = obj.is_alive();

        let wave_guide_kind = obj.is_kind_of(crate::game_logic::KindOf::WaveGuide);
        if wave_guide_kind {
            mask |= Self::BIT_WAVE_GUIDE;
        }
        let need_wave_guide_traits = !wave_guide_kind;
        if need_ambulance || need_wave_guide_traits {
            if need_ambulance && obj.plays(crate::game_logic::Role::Ambulance) {
                mask |= Self::BIT_AMBULANCE;
            }
            if need_wave_guide_traits && obj.plays(crate::game_logic::Role::WaveGuide) {
                mask |= Self::BIT_WAVE_GUIDE;
            }
        }
        if !obj.status.effectively_dead
            && tmpl.modules.receiving_object_definition.is_some()
            && tmpl.classification.has_point_defense_laser != Some(false)
        {
            mask |= Self::BIT_POINT_DEFENSE;
        }
        if !obj.status.destroyed
            && tmpl
                .draw.receiving_client_template
                .as_ref()
                .is_some_and(|t| t.spawn_behavior().is_some())
        {
            mask |= Self::BIT_SPAWN_BEHAVIOR;
        }
        let is_propaganda = match tmpl.classification.has_propaganda_tower_behavior {
            Some(has) => has,
            None => {
                obj.authors_behavior_module("PropagandaTowerBehavior")
                    || (tmpl.modules.receiving_object_definition.is_none()
                        && obj.plays(crate::game_logic::Role::PropagandaTower))
            }
        };
        if is_propaganda {
            mask |= Self::BIT_PROPAGANDA_TOWER;
        }
        if obj.plays(crate::game_logic::Role::MicrowaveTank) {
            mask |= Self::BIT_MICROWAVE;
        }
        if (tmpl
            .draw.receiving_client_template
            .as_ref()
            .is_some_and(|t| t.railroad.is_some())
            || (tmpl.draw.receiving_client_template.is_none()
                && crate::game_logic::host_railroad::is_railroad_template(&obj.identity.template_name)))
        {
            mask |= Self::BIT_RAILROAD;
        }
        mask
    }
}
