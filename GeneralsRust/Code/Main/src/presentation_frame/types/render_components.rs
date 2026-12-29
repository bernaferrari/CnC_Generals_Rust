//! Per-object samples frozen at the presentation boundary. All fields are
//! owned inline by the frame row, including the game-client-only samples.

use super::*;

/// The frozen mesh, material, and draw conditions consumed by the renderer.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderVisual {
    /// Actual receiving condition table, retained through diagnostic overlays.
    /// Runtime-only content is rebound by building a frame from its session.
    pub(crate) receiving_draw_models:
        Option<std::sync::Arc<crate::game_logic::thing::ReceivingDrawModels>>,
    /// Runtime-only handle to this Main world's drawable playback state.
    /// Serialized/frozen replay records do not retain live completion targets.
    pub(crate) draw_playback_identity: Option<crate::assets::LiveDrawPlaybackIdentity>,
    #[cfg(feature = "game_client")]
    pub(crate) native_emp_update: bool,
    /// C++ `TheKey_objectWeather` (0 follow map, 1 force normal, 2 force snow).
    pub object_weather: i32,
    /// C++ `TheKey_objectTime` (0 follow map, 1 force day, 2 force night).
    pub object_time: i32,
    /// Team tint for presentation-only draw (RGBA 0..1), mirrors Object::team_color.
    pub team_color: [f32; 4],
    /// C++ ModelConditionFlags (ALLOW_SURRENDER-off bit layout, low 128).
    pub model_condition_bits: u128,
    /// Host model-condition USER_1.
    pub user_1: bool,
    /// Host model-condition USER_2.
    pub user_2: bool,
    /// C++ EnemyNearUpdate model_enemy_near.
    pub enemy_near: bool,
    /// C++ SubObjectsUpgrade show/hide (Bombload / BombWing).
    /// Reveal halfpoint `forceRefreshSubObjectUpgradeStatus` rebuilds this
    /// after the disguise drawable discarded the previous W3D children.
    pub sub_object_visibility: crate::game_logic::host_sub_objects_upgrade::HostSubObjectVisibility,
    /// W3D / mesh resolve key (template model name). Snapshot-owned so the unit
    /// mesh pass does not re-read live ThingTemplate during GPU collect.
    pub model_key: Option<String>,
    /// Exact source-authored W3D models selected from every active Object INI
    /// Draw module, in declaration order.  The primary `model_key` above is
    /// retained for snapshot compatibility and UI/prewarm callers; rendering
    /// submits this whole list without deduplicating same-name modules.
    pub draw_models: std::sync::Arc<[crate::assets::AuthoredDrawModel]>,
    /// Mesh scale (Object INI Scale; common combat units retail **1.0**).
    /// Snapshot-owned so the unit mesh pass does not re-read live template Scale.
    /// Fail-closed: not full draw-scale bone / animation scale matrix.
    pub mesh_scale: f32,
    /// True when bridged to GameEngine ObjectFactory (retired host dual-id).
    /// Presentation-owned so the unit mesh pass can skip double-draw without
    /// locking live GameLogic for identity.
    pub engine_bridged: bool,
    pub shadow: RenderShadow,
    pub decal: RenderTerrainDecal,
    pub opacity: RenderOpacity,
}

/// Water-surface motion and sinking interval from FloatUpdate.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderBuoyancy {
    /// C++ FloatUpdate yaw (radians).
    pub yaw: f32,
    /// C++ FloatUpdate pitch (radians).
    pub pitch: f32,
    /// C++ FloatUpdate `m_enabled`: the hull is snapped to the water surface.
    /// Enhanced rendering rides it on the swell instead of the authored sway.
    pub enabled: bool,
    /// Logic frame an afloat hull's slow death began (Enhanced sinking).
    pub sink_since: Option<u32>,
    /// Logic frame the authored lifetime or slow death removes the object.
    pub sink_until: Option<u32>,
}

/// Toppling direction, local lean and destruction animation.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderCollapse {
    /// C++ ToppleUpdate lean (radians fallen about fall axis).
    pub lean_radians: f32,
    /// Share of a tree turned to ash that has blown away.
    pub ash: f32,
    /// C++ `m_toppleDirection.x` (host X).
    pub dir_x: f32,
    /// C++ `m_toppleDirection.y` (host Z).
    pub dir_y: f32,
    /// Local collapse or impact tilt in radians.
    /// Separate from the topple lean so it never selects TOPPLED art.
    pub local_lean: [f32; 2],
    /// Jet slow-death residual active.
    pub jet_slow_death_active: bool,
}

/// Projected shadow and the surface receiving it.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderShadow {
    /// C++ `Drawable::setShadowsEnabled`.
    pub enabled: bool,
    /// Template `Shadow` bits (C++ `ObjectShadowType`, SHADOW_VOLUME etc.).
    pub type_bits: u32,
    /// Template `ShadowSizeX` (decal width or minimum sun elevation angle in
    /// degrees for `SHADOW_VOLUME`, C++ `W3DVolumetricShadow.cpp:3870`).
    pub size_x: f32,
    pub(crate) receiver: crate::presentation_frame::shadow::ShadowReceiver,
}

/// Ground decal applied by the drawable.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderTerrainDecal {
    /// C++ `Drawable` terrain-decal type.
    pub kind: u8,
    pub size: f32,
    pub opacity: f32,
}

/// Current action and targets used by the command overlays.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderOrders {
    /// C++ AIUpdateInterface::setSurrendered.
    pub is_surrendered: bool,
    /// C++ OBJECT_STATUS_DEPLOYED.
    pub is_deployed: bool,
    /// C++ HackInternetAIInterface::isHackingPackingOrUnpacking.
    pub hacking_packing_or_unpacking: bool,
    /// Host ObjectStatus::repulsor.
    pub repulsor: bool,
    /// C++ loco/AI panicking.
    pub is_panicking: bool,
    /// Current movement order destination (host Movement::target_position).
    pub move_destination: Option<Vec3>,
    /// Host Object::target_location (script/order point).
    pub target_location: Option<Vec3>,
    /// Host guard_target.
    pub guard_target: Option<ObjectId>,
    /// Host ObjectStatus::using_ability.
    pub using_ability: bool,
    /// Host ObjectStatus::airborne_target.
    pub airborne_target: bool,
    /// Host AI state ordinal.
    pub ai_state_ordinal: u8,
    /// Attack target object id when set.
    pub attack_target: Option<ObjectId>,
    /// Guard position (units).
    pub guard_position: Option<Vec3>,
    /// Force-attack order.
    pub force_attack: bool,
    /// Host AI attitude.
    pub ai_attitude: i8,
    /// Host Object::guard_radius.
    pub guard_radius: f32,
}

/// Overhead healing icons, emotes and other timed feedback.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderIndicators {
    /// Receiving live beacon state; preserves explicitly entered captions,
    /// including captions equal to the object's template name.
    pub beacon_caption: Option<String>,
    /// Captured from the receiving player's authored BeaconName definition.
    pub is_beacon: bool,
    pub display_name: String,
    /// C++ DefectionHelper selection flash.
    pub defector_flash: bool,
    /// Whether Drawable::drawHealing would show the icon this frame.
    pub show_healing: bool,
    pub healing_icon_type: u8,
    /// C++ Drawable emoticon residual name.
    pub emoticon_name: String,
    /// Remaining logic frames for emoticon.
    pub emoticon_frames_left: i32,
    /// OCL timer residual seconds (ControlBar OclTimer dual path).
    pub ocl_timer_seconds: u32,
    /// Host cheer_timer.
    pub cheer_timer: f32,
    /// Host Object::show_health_bar.
    pub show_health_bar: bool,
}

/// Locomotor, formation and parachute animation samples.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderMotion {
    /// Host Object::crusher_level.
    pub crusher_level: u8,
    /// Host Object::crushable_level.
    pub crushable_level: u8,
    pub buoyancy: RenderBuoyancy,
    pub collapse: RenderCollapse,
    pub shock: RenderShock,
    /// C++ OBJECT_STATUS_PARACHUTING.
    pub parachuting: bool,
    /// C++ parachute open (false + parachuting => FREEFALL).
    pub parachute_open: bool,
    /// C++ prone (Infantry goProne timer).
    pub prone: bool,
    /// C++ Object::m_formationID (0 = none).
    pub formation_id: u32,
    /// C++ Object::m_formationOffset.
    pub formation_offset: glam::Vec2,
    /// Host movement max speed.
    pub move_max_speed: f32,
    /// World units per second on all three axes.
    pub velocity: Vec3,
    /// Enhanced presentation paces walk clips authored without
    /// DistanceCovered by ground speed; Classic keeps the fixed HAnim rate.
    pub stride_from_speed: bool,
    pub stride_speed: Option<f32>,
    /// Host movement path length.
    pub path_len: u16,
    /// Host movement current path index.
    pub path_index: u16,
    /// Host ObjectStatus::moving.
    pub moving: bool,
    /// C++ moving_backwards.
    pub moving_backwards: bool,
    /// C++ AnimationSteeringUpdate turn anim ordinal
    /// (0 invalid, 1 CTR, 2 CTL, 3 LTC, 4 RTC).
    pub anim_steer_turn: u8,
}

/// Surface queries at the object position for this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderTerrainContact {
    /// C++ OVER_WATER model condition (hover craft / water).
    pub over_water: bool,
    /// C++ terrain cell cliff.
    pub cell_is_cliff: bool,
    /// C++ terrain cell underwater.
    pub cell_is_underwater: bool,
    /// Terrain height sampled at the object, or `PRESENTATION_DEFAULT_GROUND_HEIGHT`
    /// if map height is unavailable. This sample does not follow bridges or
    /// override the locomotor's ground clamp.
    pub ground_height: f32,
    pub ground_height_from_terrain: bool,
    /// Surface contact is independent of the terrain height sample.
    #[cfg(feature = "game_client")]
    pub(crate) surface_contact: Option<crate::presentation_frame::surface_contact::SurfaceContact>,
}

/// Factory queue, control permissions and output location.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderProduction {
    /// Host BuildingType residual when structure has building_data.
    pub building_type: Option<PresentationBuildingType>,
    /// producer/slaver residual for IgnoredInGui mouseover remap.
    pub producer_id: Option<ObjectId>,
    /// Structure production queue (empty for non-buildings).
    pub queue: Vec<PresentationProductionItem>,
    /// Only relevant for a non-empty queue. Commands still revalidate on execution.
    #[cfg(gpui_menu_native)]
    pub(crate) can_repeat_production: bool,
    #[cfg(gpui_menu_native)]
    pub(crate) can_reorder_production: bool,
    /// Host BuildingData production pause.
    pub paused: bool,
    /// Structure rally point.
    pub rally_point: Option<Vec3>,
    /// C++ ProductionUpdate door residual phase (0 idle .. 3 closing).
    pub door_phase: u8,
    /// C++ KINDOF_PRODUCED_AT_HELIPAD keeps vehicle animation running under disable.
    pub produced_at_helipad: bool,
    /// Structure can enqueue production (host building_data present + constructed).
    pub can_produce: bool,
}

/// Current garrison, spawn and transport occupants.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderOccupants {
    /// Host occupant_count (transport/contain).
    pub occupant_count: u16,
    /// C++ `getRappellerCount` (`ControlBarCommand.cpp:972-987`): contained
    /// live occupants carrying `KINDOF_CAN_RAPPEL`.
    pub rappeller_count: u16,
    /// Contained unit ids (garrison / transport residual, capped).
    pub garrisoned_units: Vec<ObjectId>,
    /// SpawnBehavior's admitted children in registration order. None means no spawn interface.
    pub(crate) spawn_children: Option<Vec<ObjectId>>,
    /// C++ `getStealthUnitsContained` frozen independently of hide-from-nonallies
    /// so RMB `canEnterObject` can allow a stealth-only civilian garrison.
    pub stealth_garrison_occupant_count: u16,
    /// Authoritative count for input decisions, separate from a hidden UI roster.
    /// Shadow-only frames have no such fact and use their visible count.
    pub(crate) normal_enter_authoritative_occupant_count: Option<usize>,
    /// Max garrison slots (0 = not a container).
    pub max_garrison: usize,
    /// Container residual when this unit is inside another object.
    pub contained_by: Option<ObjectId>,
    pub combat_cycle_rider: u8,
}

/// Power balance and overcharge animation.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderPowerPlant {
    /// Structure/unit power provided.
    pub provided: i32,
    /// Structure/unit power consumed.
    pub consumed: i32,
    /// Host Object::overcharge_enabled.
    pub overcharge_enabled: bool,
    /// Frozen typed OverchargeBehavior authority.  The command strip uses
    /// this snapshot fact only for presentation; CommandExecutor repeats the
    /// metadata validation on the live ThingTemplate.
    pub can_toggle_overcharge: bool,
    /// C++ PowerPlantUpdate m_extended.
    pub rods_extended: bool,
    /// Frame when rods finish upgrading (0 idle).
    pub rods_done_frame: u32,
}

/// Warehouse inventory, cargo boxes and docking roles.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderSupply {
    /// Host Object::stored_resources.supplies residual (supply center / drop zone).
    pub stored_supplies: u32,
    pub authored_warehouse_boxes: i32,
    pub authored_carried_boxes: Option<i32>,
    /// C++ `updateDrawableSupplyStatus` current boxes (warehouse crate pile).
    pub drawable_supply_boxes: i32,
    /// C++ startingBoxes argument to `updateDrawableSupplyStatus`.
    pub drawable_supply_max_boxes: i32,
    /// Exact Object INI DockUpdate family, carried separately from KindOf so
    /// physical RMB classification never derives dockability from a name.
    pub dock_kind: DockKind,
}

/// Capture eligibility, ownership transitions and hacker actions.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderCapture {
    /// C++ CAPTURED model-condition.
    pub captured: bool,
    /// Exact C++ `KINDOF_CAPTURABLE` semantic, carried outside the compact
    /// KindOf bank for physical CaptureBuilding classification.
    pub capturable: bool,
    /// Exact C++ `KINDOF_IMMUNE_TO_CAPTURE` semantic.
    pub immune_to_capture: bool,
    /// Exact `GarrisonContain` presence.  This must remain distinct from an
    /// ordinary Enter/transport capacity for capture legality.
    pub capture_garrisonable: bool,
    /// Exact authored ConvertToHijackedVehicleCrateCollide presence. This is
    /// C++ ActionManager's actor-capability fact and is deliberately separate
    /// from the object/template spelling.
    pub authors_hijacked_vehicle_crate_collide: bool,
    /// Exact source capture SpecialPower module, if one is authored.
    pub capture_power: crate::game_logic::CapturePowerKind,
    /// Snapshot-time SpecialPower readiness for that same exact module.
    pub capture_power_ready: bool,
    /// Exact paired `SpecialAbility` + `SpecialAbilityUpdate` HDB capability.
    /// This is frozen from host authority; UI must not recognize Hacker by
    /// display/template spelling.
    pub hacker_disable_building_capable: bool,
    /// Frozen HDB module readiness for the same presentation frame.
    pub hacker_disable_building_ready: bool,
    /// Host ObjectStatus::hijacked.
    pub hijacked: bool,
    /// Actual source KINDOF_REJECT_UNMANNED; not encoded in the compact kind bank.
    pub reject_unmanned: bool,
}

/// Ready template, targeting override and cooldowns for special powers.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderSpecialPower {
    /// Exact parsed SpecialPowerTemplate identity for the ready structure
    /// module.  UI maps this canonical source name through the explicit
    /// command adapter; it must not reclassify `template_name` by substring.
    pub ready_template_name: Option<String>,
    /// Stable loaded SpecialPowerTemplate id paired with the canonical name.
    pub ready_template_id: Option<u32>,
    /// C++ overridable special-power dest while PUC/Spectre is active.
    pub override_destination: Option<Vec3>,
    /// Special power ready (superweapon / hero ability).
    pub ready: bool,
    /// Exact parsed SpecialPower module states keyed by canonical template name.
    /// Command buttons must use these instead of the compatibility aggregate.
    pub module_states: std::sync::Arc<[generals_presentation::SpecialPowerModulePresentationState]>,
    /// Special power full cooldown seconds.
    pub cooldown: f32,
    /// Special power remaining cooldown seconds.
    pub cooldown_remaining: f32,
}

/// Selection rules and the active selection flash.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderSelection {
    /// C++ KINDOF_UNATTACKABLE victim override.  This deliberately lives
    /// outside the compact 32-bit KindOf mirror so the existing bit layout
    /// remains snapshot-compatible while weapon-target picking stays exact.
    pub unattackable: bool,
    /// C++ `KINDOF_FORCEATTACKABLE` frozen outside the compact 32-bit KindOf
    /// bank. Force-attack and hover pick civ fences / cargo planes that are
    /// not Selectable.
    pub is_force_attackable: bool,
    /// C++ `KINDOF_CRATE` frozen outside the compact 32-bit KindOf bank.
    /// Physical crate-click routing uses this instead of a template name.
    pub is_crate: bool,
    /// C++ `Object::isSalvageCrate` / host money-crate salvage.
    pub is_salvage_crate: bool,
    /// C++ faction-structure distinction used by normal Enter's non-owner
    /// gate.  This is not inferred from a presentation template spelling.
    pub is_faction_structure: bool,
    /// C++ Drawable selection flash envelope residual frames.
    pub flash_remaining: u32,
    /// C++ `flashAsSelected(&myHouseColor)` envelope RGB. `None` is white default.
    pub flash_color: Option<[f32; 3]>,
    /// C++ InGameUI::removeIdleWorker receipt frozen for idle-worker queries.
    pub idle_worker_removed: bool,
    /// C++ OBJECT_STATUS_UNSELECTABLE residual frozen for presentation/UI.
    pub unselectable: bool,
    /// C++ Object::m_isSelectable, including changes made by map scripts.
    pub selectable: bool,
    /// C++ `KINDOF_ALWAYS_SELECTABLE` frozen outside the compact 32-bit KindOf
    /// bank. Dead UI-feedback / rubble stays clickable (SelectionXlat.cpp:113).
    pub always_selectable: bool,
}

/// Damage stage, destruction effects and subdual tint.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderDamage {
    /// C++ BodyDamageType residual ordinal (0 pristine .. 3 rubble).
    pub body_damage_state: u8,
    /// C++ TransitionDamageFX / FXListDie residual name frozen at snapshot.
    pub damage_fx_name: Option<String>,
    /// C++ BoneFXDamage / BoneFXUpdate residual FXList name.
    pub bone_fx_name: Option<String>,
    /// C++ TINT_STATUS_POISONED.
    pub poison_tinted: bool,
    /// C++ FXListDie death FX residual name.
    pub death_fx_name: Option<String>,
    /// C++ DeathType residual name for death FX (empty when alive).
    pub death_type_name: String,
    /// C++ ARMORSET_SECOND_LIFE / battle bus second life.
    pub second_life: bool,
    /// C++ front crushed.
    pub front_crushed: bool,
    /// C++ back crushed.
    pub back_crushed: bool,
    /// Host last_damage_source (0 = none).
    pub last_damage_source_host: u32,
    /// C++ TINT_STATUS_GAINING_SUBDUAL_DAMAGE (`subdual_damage > 0`).
    pub gaining_subdual: bool,
}

/// Construction progress, dozer tasks, sale and reconstruction.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderConstruction {
    pub under_construction: bool,
    /// C++ `dozerAI->isTaskPending(DOZER_TASK_BUILD)` (`dozer_task_build_target`).
    pub is_dozer_task_pending: bool,
    /// Site referenced by this builder in the same presentation snapshot.
    pub dozer_build_target: Option<ObjectId>,
    /// Construction progress 0..1 (structures / dozer builds).
    pub construction_percent: f32,
    /// C++ OBJECT_STATUS_SOLD residual frozen for presentation/UI.
    pub sold: bool,
    /// C++ OBJECT_STATUS_SCRIPT_UNSELLABLE residual frozen for ControlBar hide.
    pub script_unsellable: bool,
    /// C++ RebuildHole residual frozen for presentation/UI.
    pub is_rebuild_hole: bool,
    /// C++ RebuildHoleBehavior m_rebuildTemplate.
    pub rebuild_template_name: String,
    /// Host rebuild_ready_frame.
    pub rebuild_ready_frame: u32,
    /// RebuildHoleBehavior m_spawnerID.
    pub rebuild_spawner_id: Option<ObjectId>,
    /// RebuildHoleBehavior m_workerID.
    pub rebuild_worker_id: Option<ObjectId>,
    /// RebuildHoleBehavior m_reconstructingID.
    pub rebuild_reconstructing_id: Option<ObjectId>,
    /// C++ OBJECT_STATUS_RECONSTRUCTING residual frozen for presentation.
    pub reconstructing: bool,
}

/// Veterancy, experience and pilot transfer ownership.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderExperience {
    /// Veterancy rank residual for chevrons / UI.
    pub veterancy: PresentationVeterancy,
    /// Exact controller of a grounded pilot with transferable veterancy.
    pub pilot_promotion_source_owner: Option<u32>,
    /// Exact controller of a manned vehicle eligible to receive pilot XP.
    pub pilot_promotion_target_owner: Option<u32>,
    /// Experience points (display / debug).
    pub points: f32,
}

/// Individual disable reasons and aggregate disabled status.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderDisables {
    /// Host ObjectStatus::disabled_emp.
    pub emp: bool,
    /// Host ObjectStatus::disabled_paralyzed.
    pub paralyzed: bool,
    /// Host ObjectStatus::disabled_underpowered.
    pub underpowered: bool,
    /// Host ObjectStatus::disabled_hacked.
    pub hacked: bool,
    pub unmanned: bool,
    /// C++ DISABLED_HELD exempts disabled objects from blue health-bar colors.
    pub held: bool,
    /// C++ DISABLED_FREEFALL residual for Drawable TINT_STATUS_DISABLED.
    pub freefall: bool,
    /// C++ DISABLED_DEFAULT residual for Drawable TINT_STATUS_DISABLED.
    pub default: bool,
    /// C++ DISABLED_SCRIPT_UNDERPOWERED residual for Drawable TINT_STATUS_DISABLED.
    pub script_underpowered: bool,
    /// C++ OBJECT_STATUS_SCRIPT_DISABLED residual for ControlBar hide.
    pub script_disabled: bool,
    /// Any host disable residual that blocks acting.
    pub disabled: bool,
    /// Host ObjectStatus::disabled_subdued.
    pub subdued: bool,
}

/// Concealment, detection, disguise and friendly opacity.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderStealth {
    /// C++ UNDETECTED_DEFECTOR.
    pub undetected_defector: bool,
    /// Host ObjectStatus::masked.
    pub masked: bool,
    /// Host ObjectStatus::ignoring_stealth.
    pub ignoring_stealth: bool,
    /// C++ OBJECT_STATUS_STEALTHED.
    pub stealthed: bool,
    /// C++ OBJECT_STATUS_DETECTED.
    pub detected: bool,
    /// Stealthed && !detected && !disguised (not a legal auto-target).
    pub effectively_stealthed: bool,
    /// Exact active-host equivalent of C++
    /// `StealthUpdate::canDisguise()` (`DisguisesAsTeam`). This is a frozen
    /// source capability, not a transition-state inference: a Bomb Truck is
    /// scene-visible before its disguise reaches the visual halfpoint even
    /// though the host temporarily marks it STEALTHED.
    pub can_disguise_as_team: bool,
    /// Frozen C++ StealthUpdate FriendlyOpacityMin used by the two
    /// viewer-relative friendly looks.  Retail defaults to 50%; this stays
    /// separate from FOW alpha and from CamoNetting's object-local pulse.
    pub friendly_stealth_opacity: f32,
    /// Frozen FriendlyOpacityMax retained alongside the minimum for pulse
    /// and detected-friendly look transitions.
    pub friendly_stealth_opacity_max: f32,
    /// CamoNetting StealthLook ordinal (0..5).
    pub camo_stealth_look: u8,
    /// Bomb-truck disguise template.
    pub disguise_as_template: Option<String>,
    /// Apparent team while disguised.
    pub disguise_as_team: Option<Team>,
    /// C++ OBJECT_STATUS_DISGUISED.
    pub disguised: bool,
    /// C++ StealthUpdate disguise transition opacity (0..1).
    pub disguise_transition_opacity: f32,
    /// Stealth detector range (0 = none).
    pub detection_range: f32,
    /// Host detection_rate_frames (0 = continuous).
    pub detection_rate_frames: u32,
    /// Host innate_stealth.
    pub innate_stealth: bool,
    /// Host camo friendly opacity.
    pub camo_friendly_opacity: f32,
    /// Host Object::is_detector.
    pub is_detector: bool,
}

/// Active weapon performance, firing, ammunition and target eligibility.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderWeapon {
    pub set: RenderWeaponSet,
    pub turret: RenderTurret,
    pub bonuses: RenderCombatBonuses,
    /// Whether the actor has a flame weapon in its current WeaponSet.
    pub(crate) has_flame_weapon: bool,
    /// Host ObjectStatus::attacking.
    pub attacking: bool,
    /// Host ObjectStatus::is_firing_weapon.
    pub is_firing_weapon: bool,
    /// Host ObjectStatus::is_aiming_weapon.
    pub is_aiming_weapon: bool,
    /// Host ObjectStatus::weapons_jammed.
    pub weapons_jammed: bool,
    /// Primary weapon present.
    pub present: bool,
    /// Primary weapon range (0 when unarmed).
    pub range: f32,
    /// Primary weapon damage (0 when unarmed).
    pub damage: f32,
    /// Primary weapon min range.
    pub min_range: f32,
    /// Primary weapon reload time (seconds-ish).
    pub reload_time: f32,
    /// Primary weapon ammo (`u32::MAX` = unlimited).
    pub ammo: u32,
    /// Exact per-slot clip pairs for the C++ W3D projectile-bone feedback
    /// path. Older saved presentation frames contain no such vector and
    /// therefore fail closed with no dynamic projectile directives.
    pub projectile_clip_statuses: [Option<PresentationProjectileClipStatus>; 3],
    /// C++ getAmmoPipShowingInfo (0 = no ShowsAmmoPips weapon).
    pub ammo_pip_total: u32,
    /// Remaining rounds for the ShowsAmmoPips weapon.
    pub ammo_pip_full: u32,
    /// C++ getMostPercentReadyToFireAnyWeapon (0..100).
    pub ready_percent: u32,
    /// Primary weapon air/ground targeting.
    pub can_target_air: bool,
    pub can_target_ground: bool,
    /// Primary weapon projectile speed.
    pub projectile_speed: f32,
    /// C++ armed riders / ARMED model.
    pub armed: bool,
    /// Host Object::active_weapon_slot.
    pub active_weapon_slot: u8,
    /// C++ WeaponFireStatus ordinal (Ready/OutOfAmmo/Between/Reload/PreAttack).
    pub fire_status: u8,
}

/// Weapon-set conditions, secondary weapon and crate upgrades.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderWeaponSet {
    /// Host armed_riders_upgrade_weapon_set.
    pub armed_riders_upgrade_weapon_set: bool,
    /// Host weapon_set_player_upgrade.
    pub player_upgrade: bool,
    /// C++ weapon_crate_upgrade (0/1/2).
    pub weapon_crate_upgrade: u8,
    /// C++ armor_crate_upgrade (0/1/2).
    pub armor_crate_upgrade: u8,
    /// C++ WEAPONSET_CARBOMB residual for the local-player CarBomb icon.
    pub carbomb: bool,
    pub authors_carbomb_weapon_set: bool,
    /// Secondary weapon present.
    pub has_secondary_weapon: bool,
    /// Secondary weapon range (0 when none).
    pub secondary_weapon_range: f32,
    /// Secondary weapon damage (0 when none).
    pub secondary_weapon_damage: f32,
}

/// Bomb owner, fuse, mine and demolition states.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderExplosives {
    /// Live RemoteDemoCharge planter bond (mine_data) for SPECIAL_REMOTE_CHARGES.
    pub(crate) remote_charge_planter: Option<ObjectId>,
    pub is_carbomb: bool,
    /// C++ drawBombed sticky type: 0 none, 1 timed, 2 remote.
    pub bomb_type: u8,
    /// C++ StickyBombUpdate countdown residual in whole seconds.
    pub bomb_timer_seconds: u32,
    pub demo_suicided_detonating: bool,
    /// Mine / demo-trap residual present.
    pub has_mine: bool,
}

/// Weapon modifiers and their frame deadlines.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderCombatBonuses {
    /// Host weapon_bonus_frenzy_until_frame.
    pub frenzy_until_frame: u32,
    /// Host continuous_fire_consecutive.
    pub continuous_fire_consecutive: u16,
    /// Host continuous_fire_coast_until_frame.
    pub continuous_fire_coast_until_frame: u32,
    /// Host weapon-bonus residual flags (presentation UI/FX).
    pub enthusiastic: bool,
    pub subliminal: bool,
    pub horde: bool,
    pub nationalism: bool,
    pub frenzy: bool,
    pub frenzy_level: u8,
    /// Host battle-plan weapon-bonus (Strategy Center).
    pub battle_plan_bombardment: bool,
    pub battle_plan_hold_the_line: bool,
    pub battle_plan_search_and_destroy: bool,
    /// Host continuous-fire (gattling spin-up).
    pub continuous_fire_level: u8,
    /// Host faerie_fire_until_frame.
    pub faerie_fire_until_frame: u32,
}

/// Primary and alternate turret pose and idle behavior.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderTurret {
    /// Host turret yaw (degrees).
    pub angle_deg: f32,
    /// Host turret pitch (degrees).
    pub pitch_deg: f32,
    /// C++ `getTurretRotAndPitch(TURRET_ALT)` yaw (degrees); 0 with no alt TurretAI.
    pub alt_turret_angle_deg: f32,
    /// C++ `getTurretRotAndPitch(TURRET_ALT)` pitch (degrees); 0 with no alt TurretAI.
    pub alt_turret_pitch_deg: f32,
    /// Host turret idle-scan.
    pub idle_scanning: bool,
    /// Host turret_holding.
    pub holding: bool,
}

/// Sight, active radar and shroud-clearing range.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderVision {
    /// C++ `Object::m_safeOcclusionFrame`. Behind-building silhouettes wait.
    pub safe_occlusion_frame: u32,
    /// FOW visibility for `PresentationFrame.local_player_id` at snapshot time.
    /// Unit mesh pass applies alpha / never-explored skip from this only — no
    /// live shroud re-query mid-render.
    pub fow_visibility: ObjectVisibility,
    /// Exact C++ direct-object shroud input frozen with this object.  This is
    /// separate from scalar `fow_visibility`: it retains raw ordinal status,
    /// effective-death, and whether host drawable lifetime facts exist.
    pub drawable_shroud: PresentationDrawableShroudFacts,
    /// C++ RadarUpdate m_radarActive.
    pub radar_active: bool,
    /// C++ RadarUpdate m_extendComplete.
    pub radar_extend_complete: bool,
    /// Host battle_plan_sight_scalar_applied (1.0 = none).
    pub battle_plan_sight_scalar_applied: f32,
    /// Host vision_spied_mask.
    pub vision_spied_mask: u32,
    /// Host Object::vision_range.
    pub vision_range: f32,
    /// Host Object::shroud_clearing_range.
    pub shroud_clearing_range: f32,
}

/// Transport identities, admission rules and passenger capacity.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderTransport {
    /// Host transport-kind residual markers.
    pub is_humvee_transport: bool,
    pub is_listening_outpost_transport: bool,
    pub is_troop_crawler_transport: bool,
    pub is_helix_transport: bool,
    pub is_battle_bus_transport: bool,
    pub is_technical_transport: bool,
    pub is_combat_cycle_transport: bool,
    pub is_tunnel_network: bool,
    pub is_combat_chinook_transport: bool,
    pub max_transport: usize,
    pub overlord_bunker_capacity: usize,
    /// Exact parsed normal ContainModule presence.  This prevents a generic
    /// vehicle with a stale capacity field from becoming a player transport.
    pub contain_module_present: bool,
    /// Concrete parsed containment implementation.  RiderChange is retained
    /// separately so frozen RMB input can fail closed until its authored
    /// Rider1..Rider8 replacement transaction is represented.
    pub contain_module_kind: crate::game_logic::ContainModuleKind,
    /// Frozen `AllowInsideKindOf`/`ForbidInsideKindOf` result for physical
    /// RMB Enter. Unsupported metadata is deliberately fail-closed.
    pub contain_admission: crate::game_logic::ContainAdmission,
    /// The only RiderChange data frozen into the physical-input frame: exact
    /// supported rider template identities.  Visual/status/weapon metadata
    /// stays on the authoritative ThingTemplate; RMB needs only a bounded
    /// membership decision and repeats it in GameLogic at arrival.
    pub rider_change_allowed_templates: Vec<String>,
    /// C++ OpenContain relationship gates retained from the same module.
    pub contain_allow_allies_inside: bool,
    pub contain_allow_enemies_inside: bool,
    pub contain_allow_neutral_inside: bool,
    /// C++ `TransportSlotCount` frozen for source validation in the physical
    /// input path. Zero/missing metadata rejects normal Enter.
    pub transport_slot_count: usize,
    pub passengers_allowed_to_fire: bool,
}

/// Airborne and landing state after a shock impulse.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderShock {
    /// C++ shockwave airborne.
    pub was_airborne: bool,
    /// C++ shock allow bounce.
    pub allow_bounce: bool,
    /// C++ shock grounded-once.
    pub grounded_once: bool,
    /// Remaining shock stun frames.
    pub stun_frames: u32,
}

/// Selection, picking and health bar extents.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderBounds {
    /// Cull / selection radius for presentation-only draw (no live GameLogic re-read).
    pub selection_radius: f32,
    /// Local half extents of an authored box. The selection radius includes
    /// the diagonal and is much too generous for picking beside a building.
    pub pick_box_half_extents: Option<[f32; 2]>,
    /// C++ getHealthBoxDimensions width (geometry major+minor clamp).
    pub health_box_width: f32,
    /// C++ getHealthBoxPosition Z lift (maxHeight + 10 + offset [+20 nexus]).
    pub health_box_z_offset: f32,
    /// C++ `GeometryInfo::getMaxHeightAbovePosition` for construction z-sink.
    pub max_height_above_position: f32,
}

/// Fade envelope and explicit drawable material opacity.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderOpacity {
    /// C++ Drawable fadeIn/fadeOut (0 none, 1 in, 2 out).
    pub fade_mode: u8,
    /// Logic frame when the current Drawable fade started.
    pub fade_start_frame: u32,
    /// C++ `m_timeToFade` (logic frames).
    pub fade_frames: u32,
    /// C++ `Drawable::m_explicitOpacity`.
    pub explicit_opacity: f32,
    /// C++ `Drawable::m_secondMaterialPassOpacity`.
    pub camo_heat_vision_opacity: f32,
}

/// Command-set overrides and single-use command availability.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderCommands {
    /// Host ObjectType (UI / command set feed).
    pub object_type: PresentationObjectType,
    /// C++ `ThingTemplate::m_upgradeCameoUpgradeNames` (`UpgradeCameo1..5`).
    pub upgrade_cameo_names: std::sync::Arc<[String; 5]>,
    /// C++ `Object::m_singleUseCommandUsed` — leftover strip Restricted after first click.
    pub single_use_command_used: bool,
    /// Host Object::command_set_override (empty = template default).
    pub command_set_override: String,
    /// Effective command-set name freeze (override or ThingFactory template).
    pub command_set_name: String,
}
