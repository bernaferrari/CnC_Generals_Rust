//! Save/replay compatibility for the original flat RenderableObject record.
//!
//! Keep positional fields in wire order, independently of the in-memory layout.
//! Each line names both the old key and the current field. Serialize borrows
//! the row, so saving a frame does not clone strings or rebuild shared lists.
//! Runtime-only handles are absent from both records and reset on load.

use super::*;

macro_rules! renderable_wire {
    ($($(#[$attr:meta])* $key:ident: $ty:ty => $($path:ident).+ $(if $cfg:meta)?,)*) => {
        impl Serialize for RenderableObjectData {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                #[derive(Serialize)]
                #[serde(rename = "RenderableObject")]
                struct Borrowed<'a> {
                    $($(#[cfg($cfg)])? $(#[$attr])* $key: &'a $ty,)*
                }
                Borrowed {
                    $($(#[cfg($cfg)])? $key: &self.$($path).+,)*
                }.serialize(serializer)
            }
        }

        #[derive(Deserialize)]
        #[serde(rename = "RenderableObject")]
        struct Saved {
            $($(#[cfg($cfg)])? $(#[$attr])* $key: $ty,)*
        }
    };
}

renderable_wire! {
    id: ObjectId => id,
    template_name: String => template_name,
    #[serde(default)]
    beacon_caption: Option<String> => indicators.beacon_caption,
    #[serde(default)]
    is_beacon: bool => indicators.is_beacon,
    team: Team => team,
    #[serde(default)]
    owner_player_id: Option<u32> => owner_player_id,
    team_color: [f32; 4] => visual.team_color,
    position: Vec3 => position,
    orientation: f32 => orientation,
    #[serde(default)]
    float_yaw: f32 => motion.buoyancy.yaw,
    #[serde(default)]
    float_pitch: f32 => motion.buoyancy.pitch,
    #[serde(default)]
    float_enabled: bool => motion.buoyancy.enabled,
    #[serde(default)]
    float_sink_since: Option<u32> => motion.buoyancy.sink_since,
    #[serde(default)]
    float_sink_until: Option<u32> => motion.buoyancy.sink_until,
    #[serde(default)]
    topple_lean_radians: f32 => motion.collapse.lean_radians,
    ash: f32 => motion.collapse.ash,
    #[serde(default)]
    topple_dir_x: f32 => motion.collapse.dir_x,
    #[serde(default)]
    topple_dir_y: f32 => motion.collapse.dir_y,
    #[serde(default, rename = "collapse_lean")]
    local_lean: [f32; 2] => motion.collapse.local_lean,
    #[serde(default = "default_shadows_enabled")]
    shadows_enabled: bool => visual.shadow.enabled,
    #[serde(default)]
    shadow_type_bits: u32 => visual.shadow.type_bits,
    #[serde(default)]
    shadow_size_x: f32 => visual.shadow.size_x,
    #[serde(default = "default_terrain_decal_none")]
    terrain_decal_type: u8 => visual.decal.kind,
    #[serde(default)]
    terrain_decal_size: f32 => visual.decal.size,
    #[serde(default)]
    terrain_decal_opacity: f32 => visual.decal.opacity,
    move_destination: Option<Vec3> => orders.move_destination,
    target_location: Option<Vec3> => orders.target_location,
    guard_target: Option<ObjectId> => orders.guard_target,
    using_ability: bool => orders.using_ability,
    airborne_target: bool => orders.airborne_target,
    #[serde(default)]
    producer_id: Option<ObjectId> => production.producer_id,
    #[serde(default)]
    remote_charge_planter: Option<ObjectId> => explosives.remote_charge_planter,
    #[serde(default)]
    show_healing: bool => indicators.show_healing,
    #[serde(default)]
    healing_icon_type: u8 => indicators.healing_icon_type,
    parachuting: bool => motion.parachuting,
    parachute_open: bool => motion.parachute_open,
    #[serde(default)]
    object_weather: i32 => visual.object_weather,
    #[serde(default)]
    object_time: i32 => visual.object_time,
    captured: bool => capture.captured,
    prone: bool => motion.prone,
    emoticon_name: String => indicators.emoticon_name,
    emoticon_frames_left: i32 => indicators.emoticon_frames_left,
    is_surrendered: bool => orders.is_surrendered,
    formation_id: u32 => motion.formation_id,
    formation_offset: glam::Vec2 => motion.formation_offset,
    over_water: bool => terrain.over_water,
    cell_is_cliff: bool => terrain.cell_is_cliff,
    cell_is_underwater: bool => terrain.cell_is_underwater,
    move_max_speed: f32 => motion.move_max_speed,
    velocity: Vec3 => motion.velocity,
    #[serde(default)]
    stride_from_speed: bool => motion.stride_from_speed,
    #[serde(default)]
    stride_speed: Option<f32> => motion.stride_speed,
    ai_state_ordinal: u8 => orders.ai_state_ordinal,
    attack_target: Option<ObjectId> => orders.attack_target,
    path_waypoints: std::sync::Arc<[Vec3]> => path_waypoints,
    path_len: u16 => motion.path_len,
    path_index: u16 => motion.path_index,
    occupant_count: u16 => occupants.occupant_count,
    #[serde(default)]
    rappeller_count: u16 => occupants.rappeller_count,
    production_queue: Vec<PresentationProductionItem> => production.queue,
    #[serde(default)]
    production_paused: bool => production.paused,
    rally_point: Option<Vec3> => production.rally_point,
    guard_position: Option<Vec3> => orders.guard_position,
    garrisoned_units: Vec<ObjectId> => occupants.garrisoned_units,
    #[serde(default)]
    spawn_children: Option<Vec<ObjectId>> => occupants.spawn_children,
    #[serde(default)]
    stealth_garrison_occupant_count: u16 => occupants.stealth_garrison_occupant_count,
    max_garrison: usize => occupants.max_garrison,
    power_provided: i32 => power.provided,
    power_consumed: i32 => power.consumed,
    stored_supplies: u32 => supply.stored_supplies,
    authored_warehouse_boxes: i32 => supply.authored_warehouse_boxes,
    authored_carried_boxes: Option<i32> => supply.authored_carried_boxes,
    #[serde(default)]
    drawable_supply_boxes: i32 => supply.drawable_supply_boxes,
    #[serde(default)]
    drawable_supply_max_boxes: i32 => supply.drawable_supply_max_boxes,
    #[serde(default)]
    dock_kind: DockKind => supply.dock_kind,
    #[serde(default)]
    capturable: bool => capture.capturable,
    #[serde(default)]
    immune_to_capture: bool => capture.immune_to_capture,
    #[serde(default)]
    capture_garrisonable: bool => capture.capture_garrisonable,
    #[serde(default)]
    authors_hijacked_vehicle_crate_collide: bool => capture.authors_hijacked_vehicle_crate_collide,
    #[serde(default)]
    capture_power: crate::game_logic::CapturePowerKind => capture.capture_power,
    #[serde(default)]
    capture_power_ready: bool => capture.capture_power_ready,
    #[serde(default)]
    hacker_disable_building_capable: bool => capture.hacker_disable_building_capable,
    #[serde(default)]
    hacker_disable_building_ready: bool => capture.hacker_disable_building_ready,
    #[serde(default)]
    special_power_ready_template_name: Option<String> => special_power.ready_template_name,
    #[serde(default)]
    special_power_ready_template_id: Option<u32> => special_power.ready_template_id,
    #[serde(default)]
    special_power_override_destination: Option<Vec3> => special_power.override_destination,
    health_current: f32 => health_current,
    health_max: f32 => health_max,
    selected: bool => selected,
    is_deployed: bool => orders.is_deployed,
    selection_flash_remaining: u32 => selection.flash_remaining,
    #[serde(default)]
    selection_flash_color: Option<[f32; 3]> => selection.flash_color,
    destroyed: bool => destroyed,
    #[serde(default)]
    idle_worker_removed: bool => selection.idle_worker_removed,
    model_condition_bits: u128 => visual.model_condition_bits,
    radar_active: bool => vision.radar_active,
    radar_extend_complete: bool => vision.radar_extend_complete,
    production_door_phase: u8 => production.door_phase,
    body_damage_state: u8 => damage.body_damage_state,
    #[serde(default)]
    damage_fx_name: Option<String> => damage.damage_fx_name,
    #[serde(default)]
    bone_fx_name: Option<String> => damage.bone_fx_name,
    #[serde(default)]
    poison_tinted: bool => damage.poison_tinted,
    #[serde(default)]
    undetected_defector: bool => stealth.undetected_defector,
    #[serde(default)]
    defector_flash: bool => indicators.defector_flash,
    #[serde(default)]
    death_fx_name: Option<String> => damage.death_fx_name,
    death_type_name: String => damage.death_type_name,
    under_construction: bool => construction.under_construction,
    #[serde(default)]
    is_dozer_task_pending: bool => construction.is_dozer_task_pending,
    #[serde(default)]
    dozer_build_target: Option<ObjectId> => construction.dozer_build_target,
    construction_percent: f32 => construction.construction_percent,
    ocl_timer_seconds: u32 => indicators.ocl_timer_seconds,
    sold: bool => construction.sold,
    #[serde(default)]
    script_unsellable: bool => construction.script_unsellable,
    #[serde(default)]
    single_use_command_used: bool => commands.single_use_command_used,
    unselectable: bool => selection.unselectable,
    #[serde(default)]
    selectable: bool => selection.selectable,
    is_rebuild_hole: bool => construction.is_rebuild_hole,
    #[serde(default)]
    rebuild_template_name: String => construction.rebuild_template_name,
    #[serde(default)]
    rebuild_ready_frame: u32 => construction.rebuild_ready_frame,
    #[serde(default)]
    rebuild_spawner_id: Option<ObjectId> => construction.rebuild_spawner_id,
    #[serde(default)]
    rebuild_worker_id: Option<ObjectId> => construction.rebuild_worker_id,
    #[serde(default)]
    rebuild_reconstructing_id: Option<ObjectId> => construction.rebuild_reconstructing_id,
    reconstructing: bool => construction.reconstructing,
    veterancy: PresentationVeterancy => experience.veterancy,
    #[serde(default)]
    pilot_promotion_source_owner: Option<u32> => experience.pilot_promotion_source_owner,
    #[serde(default)]
    pilot_promotion_target_owner: Option<u32> => experience.pilot_promotion_target_owner,
    experience_points: f32 => experience.points,
    moving: bool => motion.moving,
    attacking: bool => weapon.attacking,
    is_firing_weapon: bool => weapon.is_firing_weapon,
    is_aiming_weapon: bool => weapon.is_aiming_weapon,
    disabled_emp: bool => disables.emp,
    #[serde(default)]
    produced_at_helipad: bool => production.produced_at_helipad,
    disabled_paralyzed: bool => disables.paralyzed,
    #[serde(default)]
    disabled_underpowered: bool => disables.underpowered,
    #[serde(default)]
    disabled_hacked: bool => disables.hacked,
    disabled_unmanned: bool => disables.unmanned,
    #[serde(default)]
    disabled_held: bool => disables.held,
    #[serde(default)]
    disabled_freefall: bool => disables.freefall,
    #[serde(default)]
    disabled_default: bool => disables.default,
    #[serde(default)]
    disabled_script_underpowered: bool => disables.script_underpowered,
    #[serde(default)]
    disabled_script_disabled: bool => disables.script_disabled,
    #[serde(default)]
    hacking_packing_or_unpacking: bool => orders.hacking_packing_or_unpacking,
    weapons_jammed: bool => weapon.weapons_jammed,
    masked: bool => stealth.masked,
    #[serde(default)]
    unattackable: bool => selection.unattackable,
    #[serde(default)]
    is_force_attackable: bool => selection.is_force_attackable,
    #[serde(default)]
    always_selectable: bool => selection.always_selectable,
    #[serde(default)]
    is_crate: bool => selection.is_crate,
    #[serde(default)]
    is_salvage_crate: bool => selection.is_salvage_crate,
    ignoring_stealth: bool => stealth.ignoring_stealth,
    repulsor: bool => orders.repulsor,
    stealthed: bool => stealth.stealthed,
    detected: bool => stealth.detected,
    effectively_stealthed: bool => stealth.effectively_stealthed,
    #[serde(default)]
    can_disguise_as_team: bool => stealth.can_disguise_as_team,
    #[serde(default = "default_friendly_stealth_opacity")]
    friendly_stealth_opacity: f32 => stealth.friendly_stealth_opacity,
    #[serde(default = "default_friendly_stealth_opacity_max")]
    friendly_stealth_opacity_max: f32 => stealth.friendly_stealth_opacity_max,
    disabled: bool => disables.disabled,
    contained_by: Option<ObjectId> => occupants.contained_by,
    force_attack: bool => orders.force_attack,
    has_weapon: bool => weapon.present,
    weapon_range: f32 => weapon.range,
    weapon_damage: f32 => weapon.damage,
    weapon_min_range: f32 => weapon.min_range,
    weapon_reload_time: f32 => weapon.reload_time,
    weapon_ammo: u32 => weapon.ammo,
    #[serde(default)]
    projectile_clip_statuses: [Option<PresentationProjectileClipStatus>; 3] => weapon.projectile_clip_statuses,
    ammo_pip_total: u32 => weapon.ammo_pip_total,
    ammo_pip_full: u32 => weapon.ammo_pip_full,
    weapon_ready_percent: u32 => weapon.ready_percent,
    weapon_can_target_air: bool => weapon.can_target_air,
    weapon_can_target_ground: bool => weapon.can_target_ground,
    weapon_projectile_speed: f32 => weapon.projectile_speed,
    armed_riders_upgrade_weapon_set: bool => weapon.set.armed_riders_upgrade_weapon_set,
    weapon_set_player_upgrade: bool => weapon.set.player_upgrade,
    second_life: bool => damage.second_life,
    front_crushed: bool => damage.front_crushed,
    back_crushed: bool => damage.back_crushed,
    user_1: bool => visual.user_1,
    user_2: bool => visual.user_2,
    weapon_crate_upgrade: u8 => weapon.set.weapon_crate_upgrade,
    armor_crate_upgrade: u8 => weapon.set.armor_crate_upgrade,
    enemy_near: bool => visual.enemy_near,
    armed: bool => weapon.armed,
    camo_stealth_look: u8 => stealth.camo_stealth_look,
    disguise_as_template: Option<String> => stealth.disguise_as_template,
    disguise_as_team: Option<Team> => stealth.disguise_as_team,
    disguised: bool => stealth.disguised,
    disabled_subdued: bool => disables.subdued,
    is_carbomb: bool => explosives.is_carbomb,
    #[serde(default)]
    weapon_set_carbomb: bool => weapon.set.carbomb,
    #[serde(default)]
    authors_carbomb_weapon_set: bool => weapon.set.authors_carbomb_weapon_set,
    #[serde(default)]
    bomb_type: u8 => explosives.bomb_type,
    #[serde(default)]
    bomb_timer_seconds: u32 => explosives.bomb_timer_seconds,
    hijacked: bool => capture.hijacked,
    disguise_transition_opacity: f32 => stealth.disguise_transition_opacity,
    detection_range: f32 => stealth.detection_range,
    detection_rate_frames: u32 => stealth.detection_rate_frames,
    innate_stealth: bool => stealth.innate_stealth,
    weapon_bonus_frenzy_until_frame: u32 => weapon.bonuses.frenzy_until_frame,
    continuous_fire_consecutive: u16 => weapon.bonuses.continuous_fire_consecutive,
    continuous_fire_coast_until_frame: u32 => weapon.bonuses.continuous_fire_coast_until_frame,
    battle_plan_sight_scalar_applied: f32 => vision.battle_plan_sight_scalar_applied,
    special_power_ready: bool => special_power.ready,
    #[serde(default)]
    special_power_module_states: std::sync::Arc<[generals_presentation::SpecialPowerModulePresentationState]> => special_power.module_states,
    special_power_cooldown: f32 => special_power.cooldown,
    special_power_cooldown_remaining: f32 => special_power.cooldown_remaining,
    object_type: PresentationObjectType => commands.object_type,
    applied_upgrades: std::sync::Arc<[String]> => applied_upgrades,
    #[serde(default)]
    upgrade_cameo_names: std::sync::Arc<[String; 5]> => commands.upgrade_cameo_names,
    #[serde(default)]
    sub_object_visibility: crate::game_logic::host_sub_objects_upgrade::HostSubObjectVisibility => visual.sub_object_visibility,
    has_secondary_weapon: bool => weapon.set.has_secondary_weapon,
    secondary_weapon_range: f32 => weapon.set.secondary_weapon_range,
    secondary_weapon_damage: f32 => weapon.set.secondary_weapon_damage,
    turret_angle_deg: f32 => weapon.turret.angle_deg,
    turret_pitch_deg: f32 => weapon.turret.pitch_deg,
    alt_turret_angle_deg: f32 => weapon.turret.alt_turret_angle_deg,
    alt_turret_pitch_deg: f32 => weapon.turret.alt_turret_pitch_deg,
    turret_idle_scanning: bool => weapon.turret.idle_scanning,
    weapon_bonus_enthusiastic: bool => weapon.bonuses.enthusiastic,
    weapon_bonus_subliminal: bool => weapon.bonuses.subliminal,
    weapon_bonus_horde: bool => weapon.bonuses.horde,
    weapon_bonus_nationalism: bool => weapon.bonuses.nationalism,
    weapon_bonus_frenzy: bool => weapon.bonuses.frenzy,
    weapon_bonus_frenzy_level: u8 => weapon.bonuses.frenzy_level,
    weapon_bonus_battle_plan_bombardment: bool => weapon.bonuses.battle_plan_bombardment,
    weapon_bonus_battle_plan_hold_the_line: bool => weapon.bonuses.battle_plan_hold_the_line,
    weapon_bonus_battle_plan_search_and_destroy: bool => weapon.bonuses.battle_plan_search_and_destroy,
    continuous_fire_level: u8 => weapon.bonuses.continuous_fire_level,
    faerie_fire_until_frame: u32 => weapon.bonuses.faerie_fire_until_frame,
    ai_attitude: i8 => orders.ai_attitude,
    camo_friendly_opacity: f32 => stealth.camo_friendly_opacity,
    vision_spied_mask: u32 => vision.vision_spied_mask,
    #[serde(default)]
    vision_range: f32 => vision.vision_range,
    #[serde(default)]
    shroud_clearing_range: f32 => vision.shroud_clearing_range,
    #[serde(default)]
    crusher_level: u8 => motion.crusher_level,
    #[serde(default)]
    crushable_level: u8 => motion.crushable_level,
    cheer_timer: f32 => indicators.cheer_timer,
    is_humvee_transport: bool => transport.is_humvee_transport,
    is_listening_outpost_transport: bool => transport.is_listening_outpost_transport,
    is_troop_crawler_transport: bool => transport.is_troop_crawler_transport,
    is_helix_transport: bool => transport.is_helix_transport,
    is_battle_bus_transport: bool => transport.is_battle_bus_transport,
    is_technical_transport: bool => transport.is_technical_transport,
    is_combat_cycle_transport: bool => transport.is_combat_cycle_transport,
    combat_cycle_rider: u8 => occupants.combat_cycle_rider,
    is_tunnel_network: bool => transport.is_tunnel_network,
    is_combat_chinook_transport: bool => transport.is_combat_chinook_transport,
    max_transport: usize => transport.max_transport,
    overlord_bunker_capacity: usize => transport.overlord_bunker_capacity,
    #[serde(default)]
    contain_module_present: bool => transport.contain_module_present,
    #[serde(default)]
    contain_module_kind: crate::game_logic::ContainModuleKind => transport.contain_module_kind,
    #[serde(default)]
    contain_admission: crate::game_logic::ContainAdmission => transport.contain_admission,
    #[serde(default)]
    rider_change_allowed_templates: Vec<String> => transport.rider_change_allowed_templates,
    #[serde(default = "default_presentation_allow_inside")]
    contain_allow_allies_inside: bool => transport.contain_allow_allies_inside,
    #[serde(default = "default_presentation_allow_inside")]
    contain_allow_enemies_inside: bool => transport.contain_allow_enemies_inside,
    #[serde(default = "default_presentation_allow_inside")]
    contain_allow_neutral_inside: bool => transport.contain_allow_neutral_inside,
    #[serde(default)]
    transport_slot_count: usize => transport.transport_slot_count,
    #[serde(default)]
    is_faction_structure: bool => selection.is_faction_structure,
    passengers_allowed_to_fire: bool => transport.passengers_allowed_to_fire,
    display_name: String => indicators.display_name,
    demo_suicided_detonating: bool => explosives.demo_suicided_detonating,
    turret_holding: bool => weapon.turret.holding,
    last_damage_source_host: u32 => damage.last_damage_source_host,
    command_set_override: String => commands.command_set_override,
    command_set_name: String => commands.command_set_name,
    is_detector: bool => stealth.is_detector,
    active_weapon_slot: u8 => weapon.active_weapon_slot,
    weapon_fire_status: u8 => weapon.fire_status,
    is_panicking: bool => orders.is_panicking,
    moving_backwards: bool => motion.moving_backwards,
    overcharge_enabled: bool => power.overcharge_enabled,
    #[serde(default)]
    can_toggle_overcharge: bool => power.can_toggle_overcharge,
    shock_was_airborne: bool => motion.shock.was_airborne,
    shock_allow_bounce: bool => motion.shock.allow_bounce,
    shock_grounded_once: bool => motion.shock.grounded_once,
    shock_stun_frames: u32 => motion.shock.stun_frames,
    power_plant_rods_extended: bool => power.rods_extended,
    power_plant_rods_done_frame: u32 => power.rods_done_frame,
    jet_slow_death_active: bool => motion.collapse.jet_slow_death_active,
    anim_steer_turn: u8 => motion.anim_steer_turn,
    show_health_bar: bool => indicators.show_health_bar,
    guard_radius: f32 => orders.guard_radius,
    has_mine: bool => explosives.has_mine,
    kind_of: std::sync::Arc<Vec<crate::game_logic::KindOf>> => kind_of,
    is_structure: bool => is_structure,
    is_unit: bool => is_unit,
    is_mobile: bool => is_mobile,
    #[serde(default)]
    safe_occlusion_frame: u32 => vision.safe_occlusion_frame,
    can_produce: bool => production.can_produce,
    building_type: Option<PresentationBuildingType> => production.building_type,
    model_key: Option<String> => visual.model_key,
    #[serde(default)]
    draw_models: std::sync::Arc<[crate::assets::AuthoredDrawModel]> => visual.draw_models,
    mesh_scale: f32 => visual.mesh_scale,
    selection_radius: f32 => bounds.selection_radius,
    #[serde(default)]
    pick_box_half_extents: Option<[f32; 2]> => bounds.pick_box_half_extents,
    #[serde(default)]
    health_box_width: f32 => bounds.health_box_width,
    #[serde(default)]
    health_box_z_offset: f32 => bounds.health_box_z_offset,
    #[serde(default)]
    max_height_above_position: f32 => bounds.max_height_above_position,
    #[serde(default)]
    drawable_hidden: bool => drawable_hidden,
    engine_bridged: bool => visual.engine_bridged,
    fow_visibility: ObjectVisibility => vision.fow_visibility,
    #[serde(default)]
    drawable_shroud: PresentationDrawableShroudFacts => vision.drawable_shroud,
    ground_height: f32 => terrain.ground_height,
    ground_height_from_terrain: bool => terrain.ground_height_from_terrain,
    // Even an absent surface contact occupies a position in the client record.
    #[serde(default)]
    surface_contact: Option<crate::presentation_frame::surface_contact::SurfaceContact> => terrain.surface_contact if feature = "game_client",
    #[serde(default)]
    drawable_fade_mode: u8 => visual.opacity.fade_mode,
    #[serde(default)]
    drawable_fade_start_frame: u32 => visual.opacity.fade_start_frame,
    #[serde(default)]
    drawable_fade_frames: u32 => visual.opacity.fade_frames,
    #[serde(default)]
    gaining_subdual: bool => damage.gaining_subdual,
    #[serde(default = "default_one_f32_presentation")]
    drawable_explicit_opacity: f32 => visual.opacity.explicit_opacity,
    #[serde(default)]
    camo_heat_vision_opacity: f32 => visual.opacity.camo_heat_vision_opacity,
    #[serde(default = "missing_recrew_kind")]
    reject_unmanned: bool => capture.reject_unmanned,
}

impl<'de> Deserialize<'de> for RenderableObjectData {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let saved = Saved::deserialize(deserializer)?;
        Ok(Self {
            id: saved.id,
            template_name: saved.template_name,
            team: saved.team,
            owner_player_id: saved.owner_player_id,
            position: saved.position,
            orientation: saved.orientation,
            path_waypoints: saved.path_waypoints,
            health_current: saved.health_current,
            health_max: saved.health_max,
            selected: saved.selected,
            destroyed: saved.destroyed,
            applied_upgrades: saved.applied_upgrades,
            kind_of: saved.kind_of,
            is_structure: saved.is_structure,
            is_unit: saved.is_unit,
            is_mobile: saved.is_mobile,
            drawable_hidden: saved.drawable_hidden,
            orders: RenderOrders {
                is_surrendered: saved.is_surrendered,
                is_deployed: saved.is_deployed,
                hacking_packing_or_unpacking: saved.hacking_packing_or_unpacking,
                repulsor: saved.repulsor,
                is_panicking: saved.is_panicking,
                move_destination: saved.move_destination,
                target_location: saved.target_location,
                guard_target: saved.guard_target,
                using_ability: saved.using_ability,
                airborne_target: saved.airborne_target,
                ai_state_ordinal: saved.ai_state_ordinal,
                attack_target: saved.attack_target,
                guard_position: saved.guard_position,
                force_attack: saved.force_attack,
                ai_attitude: saved.ai_attitude,
                guard_radius: saved.guard_radius,
            },
            indicators: RenderIndicators {
                beacon_caption: saved.beacon_caption,
                is_beacon: saved.is_beacon,
                display_name: saved.display_name,
                defector_flash: saved.defector_flash,
                show_healing: saved.show_healing,
                healing_icon_type: saved.healing_icon_type,
                emoticon_name: saved.emoticon_name,
                emoticon_frames_left: saved.emoticon_frames_left,
                ocl_timer_seconds: saved.ocl_timer_seconds,
                cheer_timer: saved.cheer_timer,
                show_health_bar: saved.show_health_bar,
            },
            motion: RenderMotion {
                crusher_level: saved.crusher_level,
                crushable_level: saved.crushable_level,
                buoyancy: RenderBuoyancy {
                    yaw: saved.float_yaw,
                    pitch: saved.float_pitch,
                    enabled: saved.float_enabled,
                    sink_since: saved.float_sink_since,
                    sink_until: saved.float_sink_until,
                },
                collapse: RenderCollapse {
                    lean_radians: saved.topple_lean_radians,
                    ash: saved.ash,
                    dir_x: saved.topple_dir_x,
                    dir_y: saved.topple_dir_y,
                    local_lean: saved.local_lean,
                    jet_slow_death_active: saved.jet_slow_death_active,
                },
                shock: RenderShock {
                    was_airborne: saved.shock_was_airborne,
                    allow_bounce: saved.shock_allow_bounce,
                    grounded_once: saved.shock_grounded_once,
                    stun_frames: saved.shock_stun_frames,
                },
                parachuting: saved.parachuting,
                parachute_open: saved.parachute_open,
                prone: saved.prone,
                formation_id: saved.formation_id,
                formation_offset: saved.formation_offset,
                move_max_speed: saved.move_max_speed,
                velocity: saved.velocity,
                stride_from_speed: saved.stride_from_speed,
                stride_speed: saved.stride_speed,
                path_len: saved.path_len,
                path_index: saved.path_index,
                moving: saved.moving,
                moving_backwards: saved.moving_backwards,
                anim_steer_turn: saved.anim_steer_turn,
            },
            terrain: RenderTerrainContact {
                over_water: saved.over_water,
                cell_is_cliff: saved.cell_is_cliff,
                cell_is_underwater: saved.cell_is_underwater,
                ground_height: saved.ground_height,
                ground_height_from_terrain: saved.ground_height_from_terrain,
                #[cfg(feature = "game_client")]
                surface_contact: saved.surface_contact,
            },
            production: RenderProduction {
                building_type: saved.building_type,
                producer_id: saved.producer_id,
                queue: saved.production_queue,
                #[cfg(gpui_menu_native)]
                can_repeat_production: Default::default(),
                #[cfg(gpui_menu_native)]
                can_reorder_production: Default::default(),
                paused: saved.production_paused,
                rally_point: saved.rally_point,
                door_phase: saved.production_door_phase,
                produced_at_helipad: saved.produced_at_helipad,
                can_produce: saved.can_produce,
            },
            occupants: RenderOccupants {
                occupant_count: saved.occupant_count,
                rappeller_count: saved.rappeller_count,
                garrisoned_units: saved.garrisoned_units,
                spawn_children: saved.spawn_children,
                stealth_garrison_occupant_count: saved.stealth_garrison_occupant_count,
                normal_enter_authoritative_occupant_count: Default::default(),
                max_garrison: saved.max_garrison,
                contained_by: saved.contained_by,
                combat_cycle_rider: saved.combat_cycle_rider,
            },
            power: RenderPowerPlant {
                provided: saved.power_provided,
                consumed: saved.power_consumed,
                overcharge_enabled: saved.overcharge_enabled,
                can_toggle_overcharge: saved.can_toggle_overcharge,
                rods_extended: saved.power_plant_rods_extended,
                rods_done_frame: saved.power_plant_rods_done_frame,
            },
            supply: RenderSupply {
                stored_supplies: saved.stored_supplies,
                authored_warehouse_boxes: saved.authored_warehouse_boxes,
                authored_carried_boxes: saved.authored_carried_boxes,
                drawable_supply_boxes: saved.drawable_supply_boxes,
                drawable_supply_max_boxes: saved.drawable_supply_max_boxes,
                dock_kind: saved.dock_kind,
            },
            capture: RenderCapture {
                captured: saved.captured,
                capturable: saved.capturable,
                immune_to_capture: saved.immune_to_capture,
                capture_garrisonable: saved.capture_garrisonable,
                authors_hijacked_vehicle_crate_collide: saved
                    .authors_hijacked_vehicle_crate_collide,
                capture_power: saved.capture_power,
                capture_power_ready: saved.capture_power_ready,
                hacker_disable_building_capable: saved.hacker_disable_building_capable,
                hacker_disable_building_ready: saved.hacker_disable_building_ready,
                hijacked: saved.hijacked,
                reject_unmanned: saved.reject_unmanned,
            },
            special_power: RenderSpecialPower {
                ready_template_name: saved.special_power_ready_template_name,
                ready_template_id: saved.special_power_ready_template_id,
                override_destination: saved.special_power_override_destination,
                ready: saved.special_power_ready,
                module_states: saved.special_power_module_states,
                cooldown: saved.special_power_cooldown,
                cooldown_remaining: saved.special_power_cooldown_remaining,
            },
            selection: RenderSelection {
                unattackable: saved.unattackable,
                is_force_attackable: saved.is_force_attackable,
                is_crate: saved.is_crate,
                is_salvage_crate: saved.is_salvage_crate,
                is_faction_structure: saved.is_faction_structure,
                flash_remaining: saved.selection_flash_remaining,
                flash_color: saved.selection_flash_color,
                idle_worker_removed: saved.idle_worker_removed,
                unselectable: saved.unselectable,
                selectable: saved.selectable,
                always_selectable: saved.always_selectable,
            },
            damage: RenderDamage {
                body_damage_state: saved.body_damage_state,
                damage_fx_name: saved.damage_fx_name,
                bone_fx_name: saved.bone_fx_name,
                poison_tinted: saved.poison_tinted,
                death_fx_name: saved.death_fx_name,
                death_type_name: saved.death_type_name,
                second_life: saved.second_life,
                front_crushed: saved.front_crushed,
                back_crushed: saved.back_crushed,
                last_damage_source_host: saved.last_damage_source_host,
                gaining_subdual: saved.gaining_subdual,
            },
            construction: RenderConstruction {
                under_construction: saved.under_construction,
                is_dozer_task_pending: saved.is_dozer_task_pending,
                dozer_build_target: saved.dozer_build_target,
                construction_percent: saved.construction_percent,
                sold: saved.sold,
                script_unsellable: saved.script_unsellable,
                is_rebuild_hole: saved.is_rebuild_hole,
                rebuild_template_name: saved.rebuild_template_name,
                rebuild_ready_frame: saved.rebuild_ready_frame,
                rebuild_spawner_id: saved.rebuild_spawner_id,
                rebuild_worker_id: saved.rebuild_worker_id,
                rebuild_reconstructing_id: saved.rebuild_reconstructing_id,
                reconstructing: saved.reconstructing,
            },
            experience: RenderExperience {
                veterancy: saved.veterancy,
                pilot_promotion_source_owner: saved.pilot_promotion_source_owner,
                pilot_promotion_target_owner: saved.pilot_promotion_target_owner,
                points: saved.experience_points,
            },
            disables: RenderDisables {
                emp: saved.disabled_emp,
                paralyzed: saved.disabled_paralyzed,
                underpowered: saved.disabled_underpowered,
                hacked: saved.disabled_hacked,
                unmanned: saved.disabled_unmanned,
                held: saved.disabled_held,
                freefall: saved.disabled_freefall,
                default: saved.disabled_default,
                script_underpowered: saved.disabled_script_underpowered,
                script_disabled: saved.disabled_script_disabled,
                disabled: saved.disabled,
                subdued: saved.disabled_subdued,
            },
            stealth: RenderStealth {
                undetected_defector: saved.undetected_defector,
                masked: saved.masked,
                ignoring_stealth: saved.ignoring_stealth,
                stealthed: saved.stealthed,
                detected: saved.detected,
                effectively_stealthed: saved.effectively_stealthed,
                can_disguise_as_team: saved.can_disguise_as_team,
                friendly_stealth_opacity: saved.friendly_stealth_opacity,
                friendly_stealth_opacity_max: saved.friendly_stealth_opacity_max,
                camo_stealth_look: saved.camo_stealth_look,
                disguise_as_template: saved.disguise_as_template,
                disguise_as_team: saved.disguise_as_team,
                disguised: saved.disguised,
                disguise_transition_opacity: saved.disguise_transition_opacity,
                detection_range: saved.detection_range,
                detection_rate_frames: saved.detection_rate_frames,
                innate_stealth: saved.innate_stealth,
                camo_friendly_opacity: saved.camo_friendly_opacity,
                is_detector: saved.is_detector,
            },
            weapon: RenderWeapon {
                set: RenderWeaponSet {
                    armed_riders_upgrade_weapon_set: saved.armed_riders_upgrade_weapon_set,
                    player_upgrade: saved.weapon_set_player_upgrade,
                    weapon_crate_upgrade: saved.weapon_crate_upgrade,
                    armor_crate_upgrade: saved.armor_crate_upgrade,
                    carbomb: saved.weapon_set_carbomb,
                    authors_carbomb_weapon_set: saved.authors_carbomb_weapon_set,
                    has_secondary_weapon: saved.has_secondary_weapon,
                    secondary_weapon_range: saved.secondary_weapon_range,
                    secondary_weapon_damage: saved.secondary_weapon_damage,
                },
                turret: RenderTurret {
                    angle_deg: saved.turret_angle_deg,
                    pitch_deg: saved.turret_pitch_deg,
                    alt_turret_angle_deg: saved.alt_turret_angle_deg,
                    alt_turret_pitch_deg: saved.alt_turret_pitch_deg,
                    idle_scanning: saved.turret_idle_scanning,
                    holding: saved.turret_holding,
                },
                bonuses: RenderCombatBonuses {
                    frenzy_until_frame: saved.weapon_bonus_frenzy_until_frame,
                    continuous_fire_consecutive: saved.continuous_fire_consecutive,
                    continuous_fire_coast_until_frame: saved.continuous_fire_coast_until_frame,
                    enthusiastic: saved.weapon_bonus_enthusiastic,
                    subliminal: saved.weapon_bonus_subliminal,
                    horde: saved.weapon_bonus_horde,
                    nationalism: saved.weapon_bonus_nationalism,
                    frenzy: saved.weapon_bonus_frenzy,
                    frenzy_level: saved.weapon_bonus_frenzy_level,
                    battle_plan_bombardment: saved.weapon_bonus_battle_plan_bombardment,
                    battle_plan_hold_the_line: saved.weapon_bonus_battle_plan_hold_the_line,
                    battle_plan_search_and_destroy: saved.weapon_bonus_battle_plan_search_and_destroy,
                    continuous_fire_level: saved.continuous_fire_level,
                    faerie_fire_until_frame: saved.faerie_fire_until_frame,
                },
                has_flame_weapon: Default::default(),
                attacking: saved.attacking,
                is_firing_weapon: saved.is_firing_weapon,
                is_aiming_weapon: saved.is_aiming_weapon,
                weapons_jammed: saved.weapons_jammed,
                present: saved.has_weapon,
                range: saved.weapon_range,
                damage: saved.weapon_damage,
                min_range: saved.weapon_min_range,
                reload_time: saved.weapon_reload_time,
                ammo: saved.weapon_ammo,
                projectile_clip_statuses: saved.projectile_clip_statuses,
                ammo_pip_total: saved.ammo_pip_total,
                ammo_pip_full: saved.ammo_pip_full,
                ready_percent: saved.weapon_ready_percent,
                can_target_air: saved.weapon_can_target_air,
                can_target_ground: saved.weapon_can_target_ground,
                projectile_speed: saved.weapon_projectile_speed,
                armed: saved.armed,
                active_weapon_slot: saved.active_weapon_slot,
                fire_status: saved.weapon_fire_status,
            },
            explosives: RenderExplosives {
                remote_charge_planter: saved.remote_charge_planter,
                is_carbomb: saved.is_carbomb,
                bomb_type: saved.bomb_type,
                bomb_timer_seconds: saved.bomb_timer_seconds,
                demo_suicided_detonating: saved.demo_suicided_detonating,
                has_mine: saved.has_mine,
            },
            vision: RenderVision {
                safe_occlusion_frame: saved.safe_occlusion_frame,
                fow_visibility: saved.fow_visibility,
                drawable_shroud: saved.drawable_shroud,
                radar_active: saved.radar_active,
                radar_extend_complete: saved.radar_extend_complete,
                battle_plan_sight_scalar_applied: saved.battle_plan_sight_scalar_applied,
                vision_spied_mask: saved.vision_spied_mask,
                vision_range: saved.vision_range,
                shroud_clearing_range: saved.shroud_clearing_range,
            },
            transport: RenderTransport {
                is_humvee_transport: saved.is_humvee_transport,
                is_listening_outpost_transport: saved.is_listening_outpost_transport,
                is_troop_crawler_transport: saved.is_troop_crawler_transport,
                is_helix_transport: saved.is_helix_transport,
                is_battle_bus_transport: saved.is_battle_bus_transport,
                is_technical_transport: saved.is_technical_transport,
                is_combat_cycle_transport: saved.is_combat_cycle_transport,
                is_tunnel_network: saved.is_tunnel_network,
                is_combat_chinook_transport: saved.is_combat_chinook_transport,
                max_transport: saved.max_transport,
                overlord_bunker_capacity: saved.overlord_bunker_capacity,
                contain_module_present: saved.contain_module_present,
                contain_module_kind: saved.contain_module_kind,
                contain_admission: saved.contain_admission,
                rider_change_allowed_templates: saved.rider_change_allowed_templates,
                contain_allow_allies_inside: saved.contain_allow_allies_inside,
                contain_allow_enemies_inside: saved.contain_allow_enemies_inside,
                contain_allow_neutral_inside: saved.contain_allow_neutral_inside,
                transport_slot_count: saved.transport_slot_count,
                passengers_allowed_to_fire: saved.passengers_allowed_to_fire,
            },
            bounds: RenderBounds {
                selection_radius: saved.selection_radius,
                pick_box_half_extents: saved.pick_box_half_extents,
                health_box_width: saved.health_box_width,
                health_box_z_offset: saved.health_box_z_offset,
                max_height_above_position: saved.max_height_above_position,
            },
            commands: RenderCommands {
                object_type: saved.object_type,
                upgrade_cameo_names: saved.upgrade_cameo_names,
                single_use_command_used: saved.single_use_command_used,
                command_set_override: saved.command_set_override,
                command_set_name: saved.command_set_name,
            },
            visual: RenderVisual {
                receiving_draw_models: Default::default(),
                draw_playback_identity: Default::default(),
                #[cfg(feature = "game_client")]
                native_emp_update: Default::default(),
                object_weather: saved.object_weather,
                object_time: saved.object_time,
                team_color: saved.team_color,
                model_condition_bits: saved.model_condition_bits,
                user_1: saved.user_1,
                user_2: saved.user_2,
                enemy_near: saved.enemy_near,
                sub_object_visibility: saved.sub_object_visibility,
                model_key: saved.model_key,
                draw_models: saved.draw_models,
                mesh_scale: saved.mesh_scale,
                engine_bridged: saved.engine_bridged,
                shadow: RenderShadow {
                    enabled: saved.shadows_enabled,
                    type_bits: saved.shadow_type_bits,
                    size_x: saved.shadow_size_x,
                    receiver: Default::default(),
                },
                decal: RenderTerrainDecal {
                    kind: saved.terrain_decal_type,
                    size: saved.terrain_decal_size,
                    opacity: saved.terrain_decal_opacity,
                },
                opacity: RenderOpacity {
                    fade_mode: saved.drawable_fade_mode,
                    fade_start_frame: saved.drawable_fade_start_frame,
                    fade_frames: saved.drawable_fade_frames,
                    explicit_opacity: saved.drawable_explicit_opacity,
                    camo_heat_vision_opacity: saved.camo_heat_vision_opacity,
                },
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Object, ThingTemplate};

    #[test]
    fn component_rows_keep_legacy_wire_order_keys_and_defaults() {
        let mut template = ThingTemplate::new("WireInfantry");
        template.set_health(100.0);
        let mut world = GameLogic::new();
        let id = ObjectId(42);
        world.add_object(Object::new(template, id, Team::USA));
        let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let mut row = frame.objects.iter().find(|r| r.id == id).unwrap().clone();
        row.visual.model_condition_bits = 0;
        row.indicators.beacon_caption = Some("North".into());
        row.visual.team_color = [0.25, 0.5, 0.75, 1.0];
        row.motion.crusher_level = 3;
        row.orders.is_panicking = true;
        row.selection.is_force_attackable = true;
        row.motion.buoyancy.yaw = 0.25;
        row.motion.buoyancy.pitch = -0.5;
        row.motion.collapse.local_lean = [0.5, 0.75];
        row.visual.shadow.enabled = false;
        row.visual.decal.kind = 3;
        row.visual.opacity.fade_mode = 2;
        row.visual.opacity.fade_start_frame = 309;
        row.visual.opacity.fade_frames = 17;
        row.damage.gaining_subdual = true;
        row.visual.opacity.explicit_opacity = 0.5;
        row.visual.opacity.camo_heat_vision_opacity = 0.25;
        row.capture.reject_unmanned = false;
        row.weapon.has_flame_weapon = true;

        // The ends of the original positional record cross component boundaries.
        // A round trip alone would miss a symmetric change to read/write order.
        let encoded = generals_save::codec::encode(&row).unwrap();
        let prefix = generals_save::codec::encode(&(
            id,
            &row.template_name,
            &row.indicators.beacon_caption,
            row.indicators.is_beacon,
            row.team,
            row.owner_player_id,
            row.visual.team_color,
            row.position,
            row.orientation,
            0.25_f32,
            -0.5_f32,
        ))
        .unwrap();
        let suffix =
            generals_save::codec::encode(&(2_u8, 309_u32, 17_u32, true, 0.5_f32, 0.25_f32, false))
                .unwrap();
        assert!(encoded.starts_with(&prefix));
        assert!(encoded.ends_with(&suffix));
        let restored: RenderableObject = generals_save::codec::decode_exact(&encoded).unwrap();
        assert_eq!(restored.indicators.beacon_caption, row.indicators.beacon_caption);
        assert_eq!(restored.visual.team_color, row.visual.team_color);
        assert_eq!(restored.motion.crusher_level, 3);
        assert!(restored.orders.is_panicking);
        assert!(restored.selection.is_force_attackable);
        assert_eq!(restored.motion.buoyancy, row.motion.buoyancy);
        assert_eq!(restored.visual.opacity, row.visual.opacity);
        assert!(restored.damage.gaining_subdual);
        assert!(!restored.capture.reject_unmanned);
        assert!(!restored.weapon.has_flame_weapon);
        assert!(restored.visual.draw_playback_identity.is_none());

        let mut legacy = serde_json::to_value(&row).unwrap();
        assert_eq!(legacy["collapse_lean"], serde_json::json!([0.5, 0.75]));
        assert_eq!(legacy["float_yaw"], 0.25);
        assert_eq!(legacy["beacon_caption"], "North");
        assert_eq!(legacy["crusher_level"], 3);
        assert!(legacy.get("visual").is_none());
        assert!(legacy.get("buoyancy").is_none());
        assert!(legacy.get("has_flame_weapon").is_none());
        let object = legacy.as_object_mut().unwrap();
        object.remove("shadows_enabled");
        object.remove("terrain_decal_type");
        object.remove("drawable_explicit_opacity");
        object.remove("reject_unmanned");
        let old: RenderableObject = serde_json::from_value(legacy).unwrap();
        assert!(old.visual.shadow.enabled);
        assert_eq!(old.visual.decal.kind, 8);
        assert_eq!(old.visual.opacity.explicit_opacity, 1.0);
        assert!(old.capture.reject_unmanned);
    }
}
