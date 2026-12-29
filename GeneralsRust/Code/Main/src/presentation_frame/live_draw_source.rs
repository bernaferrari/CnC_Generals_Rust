//! Current immutable Drawable inputs at a camera observation point. No frame/event drain.
use super::*;
use generals_sim::weapon::WeaponSlotType;

pub(super) fn infantry_shot(obj: &crate::game_logic::Object, frame: u32) -> bool {
    if !obj.is_kind_of(KindOf::Infantry) || !obj.is_alive() {
        return false;
    }
    if obj.armament.discharge.last_weapon_discharge_sequence != 0 {
        return obj.armament.discharge.last_weapon_discharge_slot == obj.armament.firing.active_weapon_slot
            && obj.armament.discharge.last_weapon_discharge_frame.wrapping_add(1) == frame;
    }
    frame != 0
        && obj
            .armament.slot(obj.armament.firing.active_weapon_slot)
            .is_some_and(|weapon| weapon.last_fire_frame == frame)
}

pub(super) fn moving_for_draw(obj: &crate::game_logic::Object, frame: u32, braced: bool) -> bool {
    !braced && obj.visually_moving() && !infantry_shot(obj, frame)
}

/// The bank that picks the drawn model. See `DrawConditionFacts::enhanced_models`.
pub(super) fn drawn_condition_bits(logic: &GameLogic, obj: &crate::game_logic::Object) -> u128 {
    let bits = current_base_condition_bits(logic, obj);
    let whole = logic.rules.motion_rules.enhanced() && obj.is_kind_of(KindOf::Structure)
        && !obj.status.destroyed && obj.active_body_ledger.health.current > 0.01;
    if !whole { return bits; }
    generals_sim::object::body::apply_body_damage_model_bits(bits, generals_sim::object::BodyDamageType::Pristine)
}

/// Same initial condition bank used by the frozen Drawable producer.
pub(super) fn current_base_condition_bits(
    logic: &GameLogic,
    obj: &crate::game_logic::Object,
) -> u128 {
    base_condition_bits_from_object(obj, logic.get_frame())
}

fn base_condition_bits_from_object(obj: &crate::game_logic::Object, frame: u32) -> u128 {
    let health = obj.active_body_ledger.health.current;
    let destroyed = obj.status.destroyed || health <= 0.01;
    let mut bits = obj.model_condition_bits;
    use crate::game_logic::host_enum_table_residual::{MC_BIT_ATTACKING, MC_BIT_DYING, MC_BIT_MOVING};
    use generals_sim::object::BodyDamageType;
    use generals_sim::object::body::apply_body_damage_model_bits;
    use crate::game_logic::host_neutron_missile_slow_death::{
        MC_BIT_BACKCRUSHED, MC_BIT_FRONTCRUSHED,
    };
    let state = if destroyed {
        BodyDamageType::Rubble
    } else {
        obj.active_body_ledger.body_damage_state
    };
    bits = apply_body_damage_model_bits(bits, state);

    if obj.active_body_ledger.front_crushed {
        bits |= 1u128 << MC_BIT_FRONTCRUSHED;
    }
    if obj.active_body_ledger.back_crushed {
        bits |= 1u128 << MC_BIT_BACKCRUSHED;
    }
    let braced = obj.holds_weapon_pose(frame);
    let shot = infantry_shot(obj, frame);
    let moving = moving_for_draw(obj, frame, braced);
    if moving {
        bits |= 1u128 << MC_BIT_MOVING;
    } else {
        bits &= !(1u128 << MC_BIT_MOVING);
    }
    if obj.attacking_for_draw(braced) {
        bits |= 1u128 << MC_BIT_ATTACKING;
    } else {
        bits &= !(1u128 << MC_BIT_ATTACKING);
    }
    if destroyed {
        bits |= 1u128 << MC_BIT_DYING;
    } else {
        bits &= !(1u128 << MC_BIT_DYING);
    }
    use crate::game_logic::host_enum_table_residual::MC_BIT_DISGUISED;
    if obj.status.disguised {
        bits |= 1u128 << MC_BIT_DISGUISED;
    } else {
        bits &= !(1u128 << MC_BIT_DISGUISED);
    }

    // Object.cpp:4702-4740. A committed shot overrides even an immediate
    // reload. The AI firing flag can span multiple frames, so it cannot
    // identify that single animation frame. Zero is the unfired sentinel.
    if destroyed && obj.is_kind_of(KindOf::Infantry) {
        return super::draw_conditions::infantry_death_pose(bits);
    }
    if !destroyed
        && obj.is_kind_of(KindOf::Infantry)
        && (shot || moving)
    {
        bits = super::draw_conditions::without_infantry_weapon_pose(bits);
        if moving {
            return bits;
        }
    }
    if !destroyed
        && let Some(slot) = obj.armament.slot(obj.armament.firing.active_weapon_slot)
    {
        use crate::game_logic::host_enum_table_residual::{
            MC_BIT_BETWEEN_FIRING_SHOTS_A, MC_BIT_BETWEEN_FIRING_SHOTS_B,
            MC_BIT_BETWEEN_FIRING_SHOTS_C, MC_BIT_FIRING_A, MC_BIT_FIRING_B,
            MC_BIT_FIRING_C, MC_BIT_PREATTACK_A, MC_BIT_PREATTACK_B, MC_BIT_PREATTACK_C,
            MC_BIT_RELOADING_A, MC_BIT_RELOADING_B, MC_BIT_RELOADING_C,
        };
        use crate::game_logic::WeaponFireStatus;
        let (pre, fire, between, reload) = match obj.armament.firing.active_weapon_slot {
            1 => (
                MC_BIT_PREATTACK_B,
                MC_BIT_FIRING_B,
                MC_BIT_BETWEEN_FIRING_SHOTS_B,
                MC_BIT_RELOADING_B,
            ),
            2 => (
                MC_BIT_PREATTACK_C,
                MC_BIT_FIRING_C,
                MC_BIT_BETWEEN_FIRING_SHOTS_C,
                MC_BIT_RELOADING_C,
            ),
            _ => (
                MC_BIT_PREATTACK_A,
                MC_BIT_FIRING_A,
                MC_BIT_BETWEEN_FIRING_SHOTS_A,
                MC_BIT_RELOADING_A,
            ),
        };
        bits &= !(1u128 << fire);
        if shot || (!obj.is_kind_of(KindOf::Infantry) && frame != 0 && slot.last_fire_frame == frame) {
            bits &= !((1u128 << pre) | (1u128 << between) | (1u128 << reload));
            if obj.is_kind_of(KindOf::Infantry) {
                let slot = WeaponSlotType::from_u32(u32::from(obj.armament.firing.active_weapon_slot))
                    .unwrap_or(WeaponSlotType::Primary);
                bits = super::draw_conditions::infantry_firing_pose(bits, slot);
            } else {
                bits |= 1u128 << fire;
            }
        } else if (obj.status.attacking || braced)
            && obj.armament.firing.weapon_fire_status == WeaponFireStatus::ReadyToFire
            && (braced || obj.status.is_aiming_weapon || obj.status.is_firing_weapon)
        {
            // Hold the between-shots pose through a ready tick during a burst.
            bits |= 1u128 << between;
        }
    }
    bits
}

pub(super) fn receiving_local_team(logic: &GameLogic, local_player_id: u32) -> Team {
    let mut local_team = logic
        .get_player(local_player_id)
        .map(|p| p.team)
        .unwrap_or(Team::Neutral);
    // If the requested slot is missing or Neutral, own-team objects would
    // fall through to shroud HIDDEN. Prefer the first is_local non-Neutral
    // player so builders/CCs stay FULLY_VISIBLE (FOW still applies to
    // Neutral/unexplored enemies).
    if local_team == Team::Neutral {
        if let Some(team) = logic
            .local_player_id()
            .and_then(|id| logic.get_player(id))
            .filter(|p| p.team != Team::Neutral)
            .map(|p| p.team)
        {
            local_team = team;
        }
    }
    // C++ always resolves a real local house (skirmish slot 0 = America):
    // there is no Neutral local controller.  Leaving local_team Neutral
    // makes the legacy team-fallback treat every object as hostile and
    // nothing as locally owned, so fail over to the default local house.
    if local_team == Team::Neutral {
        local_team = Team::USA;
    }
    local_team
}

/// C++ garrison visibility for one receiving viewer: the first occupant's
/// DETECTED state reveals it; otherwise a concealed garrison remains visible
/// to players whose relationship with the current controller is ALLIES.
pub(super) fn hide_garrison_from_viewer(
    logic: &GameLogic,
    obj: &crate::game_logic::Object,
    contained: &[crate::game_logic::ObjectId],
    local_player_id: u32,
) -> bool {
    let first_detected = contained
        .first()
        .and_then(|id| logic.host_object(*id))
        .is_some_and(|o| o.status.detected);
    let controlling_owner = logic.player_owner_for_host_object(obj);
    obj.work.building_data
        .as_ref()
        .is_some_and(|b| b.hide_garrisoned_state)
        && !first_detected
        && controlling_owner.is_some_and(|source_owner| {
            logic.owner_relationship_to_player_default_team(
                Some(source_owner),
                local_player_id,
            ) != game_engine::common::game_common::Relationship::Allies
        })
}

pub(super) fn current_condition_facts(
    logic: &GameLogic,
    obj: &crate::game_logic::Object,
    local_player_id: u32,
) -> super::draw_conditions::DrawConditionFacts {
    let (world_is_snow, world_is_night) = super::world_env::current_model_environment(logic);
    let hide_garrison =
        hide_garrison_from_viewer(logic, obj, obj.contained_unit_ids(), local_player_id);
    object_condition_facts(
        obj,
        logic.get_current_frame() as u32,
        (world_is_snow, world_is_night),
        hide_garrison,
        logic.host_authoritative_occupant_count(obj.id).unwrap_or(0),
    )
}

/// Current Object fields are observed at each source callback. The caller lends
/// receiving environmental observations; no world/ObjectStore is retained.
pub(super) fn object_condition_facts(
    obj: &crate::game_logic::Object,
    frame: u32,
    (world_is_snow, world_is_night): (bool, bool),
    hide_garrison: bool,
    occupant_count: u16,
) -> super::draw_conditions::DrawConditionFacts {
    let health = obj.active_body_ledger.health.current;
    let destroyed = obj.status.destroyed || health <= 0.01;
    let body_damage_state = if destroyed {
        generals_sim::object::BodyDamageType::Rubble
    } else {
        obj.active_body_ledger.body_damage_state
    } as u8;
    let braced = obj.holds_weapon_pose(frame);
    let construction_percent = obj.work.construction.percent;
    let under_construction = obj.status.under_construction;
    super::draw_conditions::DrawConditionFacts {
        active_weapon_slot: WeaponSlotType::from_u32(u32::from(obj.armament.firing.active_weapon_slot))
            .unwrap_or(WeaponSlotType::Primary),
        ai_state: obj.ai_state(),
        airborne_target: obj.status.airborne_target,
        anim_steer_turn: obj
            .display.collapse.animation_steering
            .as_ref()
            .map(|state| state.current_turn_anim)
            .unwrap_or_default(),
        armor_crate_upgrade: obj.armament.upgrades.armor_crate_upgrade,
        attacking: obj.attacking_for_draw(braced),
        back_crushed: obj.active_body_ledger.back_crushed,
        body_damage_state: body_damage_state,
        captured: obj.has_captured_model_condition() || obj.is_private_captured(),
        cell_is_underwater: obj.motion.surface.cell_is_underwater,
        construction_percent: construction_percent.clamp(0.0, 1.0),
        continuous_fire_coast_until_frame: obj.armament.discharge.continuous_fire_coast_until_frame,
        continuous_fire_level: obj.armament.discharge.continuous_fire_level,
        destroyed: destroyed,
        disguised: obj.status.disguised,
        dock_kind: obj.thing().template.docking.dock_kind,
        enemy_near: obj.shows_enemy_near(),
        front_crushed: obj.active_body_ledger.front_crushed,
        is_deployed: obj.status.deployed,
        is_firing_weapon: obj.status.is_firing_weapon,
        is_aiming_weapon: obj.status.is_aiming_weapon || braced,
        is_panicking: obj.orders.is_panicking,
        is_structure: obj.is_kind_of(KindOf::Structure),
        is_surrendered: obj.orders.is_surrendered,
        is_unit: obj.is_kind_of(KindOf::Infantry)
            || obj.is_kind_of(KindOf::Vehicle)
            || obj.is_kind_of(KindOf::Aircraft),
        jammed: obj.status.weapons_jammed,
        jet_slow_death_active: obj.life.demise.jet_slow_death.is_some(),
        logic_frame: frame,
        model_condition_bits: base_condition_bits_from_object(obj, frame),
        moving: moving_for_draw(obj, frame, braced),
        object_type: PresentationObjectType::from_host(obj.identity.object_type),
        object_weather: obj.display.appearance.object_weather,
        object_time: obj.display.appearance.object_time,
        occupant_count: if hide_garrison { 0 } else { occupant_count },
        over_water: obj.motion.surface.over_water,
        parachute_open: obj.is_parachute_open(),
        parachuting: obj.is_parachuting(),
        production_door_phase: obj.work.production.production_doors.phases[0],
        prone: obj.display.appearance.prone_timer > 0.0,
        radar_active: obj.sensors.vision.radar_extension.is_active(),
        radar_extend_complete: obj.sensors.vision.radar_extension.is_complete(),
        second_life: obj.armament.upgrades.armor_set_second_life,
        shock_grounded_once: obj.motion.shock.grounded_once,
        shock_stun_frames: obj.motion.shock.stun_frames,
        stored_supplies: obj.thing().template.docking.supply_truck_metadata.map_or(
            obj.work.stored_resources.supplies,
            |_| obj.carried_supply_boxes().max(0) as u32,
        ),
        topple_lean_radians: obj.presentation_topple_lean_radians(),
        under_construction: under_construction,
        enhanced_models: false,
        user_1: obj.model_condition_bits
            & (1u128 << crate::game_logic::host_enum_table_residual::user_1_model_bit())
            != 0,
        user_2: obj.model_condition_bits
            & (1u128 << crate::game_logic::host_enum_table_residual::user_2_model_bit())
            != 0,
        using_ability: obj.status.using_ability,
        weapon_fire_status: Some(obj.armament.firing.weapon_fire_status),
        world_is_night: world_is_night,
        world_is_snow: world_is_snow,
    }
}

impl GameLogic {
    pub(crate) fn current_native_slave_source(
        &self,
        id: ObjectId,
        local_player_id: u32,
    ) -> Result<crate::game_logic::NativeSlaveSource, &'static str> {
        let obj = self.host_object(id).ok_or("missing source object")?;
        let template_name = super::build::direct_host_visual_template_name(obj);
        let receiving_draw_models = self
            .definitions.templates
            .get(&template_name)
            .and_then(|t| t.receiving_draw_models())
            .or_else(|| {
                (template_name == obj.get_template().name)
                    .then(|| obj.get_template().receiving_draw_models())
                    .flatten()
            })
            .ok_or("missing receiving Draw definitions")?;
        let mesh_scale = super::build::direct_host_visual_mesh_scale(self, obj, &template_name);
        if !mesh_scale.is_finite() {
            return Err("invalid receiving visual scale");
        }
        let facts = current_condition_facts(self, obj, local_player_id);
        let geometry = &(*obj.geometry_info());
        Ok(crate::game_logic::NativeSlaveSource {
            identity: self.live_draw_playback_identity(obj),
            mesh_scale,
            template_name,
            receiving_draw_models,
            condition_bits: facts.bits(),
            float_yaw: obj.display.collapse.float_update.as_ref().map_or(0.0, |f| f.yaw),
            float_pitch: obj.display.collapse.float_update.as_ref().map_or(0.0, |f| f.pitch),
            under_construction: facts.under_construction,
            construction_percent: facts.construction_percent,
            max_height_above_position: if geometry.authored {
                geometry.max_height_above_position()
            } else {
                0.0
            },
        })
    }
}

pub(crate) struct ObjectNativeDrawObservation {
    pub condition_bits: u128,
    pub under_construction: bool,
    pub construction_percent: f32,
}
pub(crate) fn object_native_draw_observation(
    object: &crate::game_logic::Object,
    frame: u32,
    weather: (bool, bool),
    hide_garrison: bool,
    occupant_count: u16,
) -> ObjectNativeDrawObservation {
    let facts = object_condition_facts(object, frame, weather, hide_garrison, occupant_count);
    ObjectNativeDrawObservation {
        condition_bits: facts.bits(),
        under_construction: facts.under_construction,
        construction_percent: facts.construction_percent,
    }
}

pub(crate) fn current_object_visual_template(object: &crate::game_logic::Object) -> String {
    super::build::direct_host_visual_template_name(object)
}
