//! Current immutable Drawable inputs at a camera observation point. No frame/event drain.
use super::*;
use generals_sim::weapon::WeaponSlotType;

/// The step renderer also samples this part without building a full scene row.
/// Slow death can start before the damage model switches to rubble.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ActorPose {
    Standard,
    InfantryGait,
    InfantryShot,
    FallenInfantry,
}

impl ActorPose {
    pub(super) fn observe(obj: &crate::game_logic::Object, frame: u32) -> Self {
        if !obj.is_kind_of(KindOf::Infantry) {
            Self::Standard
        } else if !obj.is_alive() {
            Self::FallenInfantry
        } else if infantry_shot(obj, frame) {
            Self::InfantryShot
        } else {
            Self::InfantryGait
        }
    }
}

fn infantry_shot(obj: &crate::game_logic::Object, frame: u32) -> bool {
    if obj.armament.discharge.last_weapon_discharge_sequence != 0 {
        return obj.armament.discharge.last_weapon_discharge_slot == obj.armament.firing.active_weapon_slot
            && obj.armament.discharge.last_weapon_discharge_frame.wrapping_add(1) == frame;
    }
    frame != 0
        && obj
            .armament.slot(obj.armament.firing.active_weapon_slot)
            .is_some_and(|weapon| weapon.last_fire_frame == frame)
}

/// A single observation shared by live condition queries and frozen scene rows.
/// No world reference survives the observation, even for linked teardown rows.
pub(super) struct DrawPose {
    pub(super) moving: bool,
    pub(super) attacking: bool,
    pub(super) aiming: bool,
    pub(super) actor: ActorPose,
    destroyed: bool,
    body_damage_state: u8,
    base_bits: u128,
    intact_structure: bool,
}

impl DrawPose {
    /// Enhanced meshes use pristine art while simulation and audio retain damage.
    pub(super) fn mesh_bits(&self, enhanced: bool) -> u128 {
        if enhanced && self.intact_structure {
            generals_sim::object::body::apply_body_damage_model_bits(
                self.base_bits, generals_sim::object::BodyDamageType::Pristine,
            )
        } else {
            self.base_bits
        }
    }
}

pub(super) fn observe_pose(obj: &crate::game_logic::Object, frame: u32) -> DrawPose {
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
    let actor = ActorPose::observe(obj, frame);
    let shot = actor == ActorPose::InfantryShot;
    let moving = !braced && obj.visually_moving() && !shot;
    let attacking = obj.attacking_for_draw(braced);
    let aiming = obj.status.weapon.aiming || braced;
    use crate::game_logic::host_enum_table_residual::MC_BIT_DISGUISED;
    for (bit, active) in [
        (MC_BIT_MOVING, moving),
        (MC_BIT_ATTACKING, attacking),
        (MC_BIT_DYING, destroyed),
        (MC_BIT_DISGUISED, obj.status.disguised),
    ] {
        let mask = 1u128 << bit;
        if active { bits |= mask; } else { bits &= !mask; }
    }

    // Object.cpp:4702-4740. A committed shot overrides even an immediate
    // reload. The AI firing flag can span multiple frames, so it cannot
    // identify that single animation frame. Zero is the unfired sentinel.
    let infantry = actor != ActorPose::Standard;
    if infantry && destroyed {
        bits = super::draw_conditions::infantry_death_pose(bits);
    } else if infantry && (shot || moving) {
        bits = super::draw_conditions::without_infantry_weapon_pose(bits);
    }
    if !destroyed && !(infantry && moving)
        && let Some(slot) = obj.armament.slot(obj.armament.firing.active_weapon_slot)
    {
        use crate::game_logic::host_enum_table_residual::WeaponPhaseMasks;
        use crate::game_logic::WeaponFireStatus;
        let phase = WeaponPhaseMasks::for_slot(obj.armament.firing.active_weapon_slot);
        bits &= !phase.firing;
        if shot || (!infantry && frame != 0 && slot.last_fire_frame == frame) {
            bits &= !phase.combined();
            if infantry {
                let slot = WeaponSlotType::from_u32(u32::from(obj.armament.firing.active_weapon_slot))
                    .unwrap_or(WeaponSlotType::Primary);
                bits = super::draw_conditions::infantry_firing_pose(bits, slot);
            } else {
                bits |= phase.firing;
            }
        } else if (obj.status.attacking || braced)
            && obj.armament.firing.weapon_fire_status == WeaponFireStatus::ReadyToFire
            && (aiming || obj.status.weapon.firing)
        {
            // Hold the between-shots pose through a ready tick during a burst.
            bits |= phase.between;
        }
    }
    DrawPose {
        moving,
        attacking,
        aiming,
        actor,
        destroyed,
        body_damage_state: state as u8,
        base_bits: bits,
        intact_structure: obj.is_kind_of(KindOf::Structure) && !obj.status.destroyed && health > 0.01,
    }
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
    if local_team == Team::Neutral
        && let Some(team) = logic
            .local_player_id()
            .and_then(|id| logic.get_player(id))
            .filter(|p| p.team != Team::Neutral)
            .map(|p| p.team)
    {
        local_team = team;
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
    let pose = observe_pose(obj, frame);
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
        attacking: pose.attacking,
        back_crushed: obj.active_body_ledger.back_crushed,
        body_damage_state: pose.body_damage_state,
        captured: obj.has_captured_model_condition() || obj.is_private_captured(),
        cell_is_underwater: obj.motion.surface.cell_is_underwater,
        construction_percent: construction_percent.clamp(0.0, 1.0),
        continuous_fire_coast_until_frame: obj.armament.discharge.continuous_fire_coast_until_frame,
        continuous_fire_level: obj.armament.discharge.continuous_fire_level,
        destroyed: pose.destroyed,
        disguised: obj.status.disguised,
        dock_kind: obj.thing().template.docking.dock_kind,
        enemy_near: obj.shows_enemy_near(),
        front_crushed: obj.active_body_ledger.front_crushed,
        is_deployed: obj.status.deployed,
        is_firing_weapon: obj.status.weapon.firing,
        is_aiming_weapon: pose.aiming,
        is_panicking: obj.orders.is_panicking,
        is_structure: obj.is_kind_of(KindOf::Structure),
        is_surrendered: obj.orders.is_surrendered,
        is_unit: obj.is_kind_of(KindOf::Infantry)
            || obj.is_kind_of(KindOf::Vehicle)
            || obj.is_kind_of(KindOf::Aircraft),
        jammed: obj.status.weapon.jammed,
        jet_slow_death_active: obj.life.demise.jet_slow_death.is_some(),
        logic_frame: frame,
        model_condition_bits: pose.base_bits,
        moving: pose.moving,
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
        under_construction,
        enhanced_models: false,
        user_1: obj.model_condition_bits
            & (1u128 << crate::game_logic::host_enum_table_residual::user_1_model_bit())
            != 0,
        user_2: obj.model_condition_bits
            & (1u128 << crate::game_logic::host_enum_table_residual::user_2_model_bit())
            != 0,
        using_ability: obj.status.using_ability,
        weapon_fire_status: Some(obj.armament.firing.weapon_fire_status),
        world_is_night,
        world_is_snow,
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
        let geometry = obj.geometry_info();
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
