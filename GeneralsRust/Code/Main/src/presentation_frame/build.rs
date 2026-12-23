use super::*;
use crate::fow_rendering::{ObjectShroudFrame, ProjectedShroudMetadata};
use crate::game_logic::{Object, RiderChangeRiderMetadata, VictoryObservation};
use generals_sim::object::ObjectShroudStatus;

pub(super) fn object_pose(
    obj: &Object,
    enhanced: bool,
    is_infantry: bool,
) -> Option<super::FrozenObjectPose> {
    // These facts also belong to registered Objects with hidden meshes.
    if enhanced && obj.loose.is_some() {
        // Keep the complete rolling transform on both full and retained draws.
        let pose = obj.get_transform_matrix();
        return Some(if obj.is_kind_of(KindOf::Hulk) {
            super::FrozenObjectPose::Wreck(pose)
        } else {
            super::FrozenObjectPose::Tumble(pose)
        });
    }
    if obj.structure_topple_data.is_some() {
        return Some(super::FrozenObjectPose::Topple(obj.get_transform_matrix()));
    } else if enhanced
        && obj.is_kind_of(KindOf::Shrubbery)
        && let Some(td) = &obj.topple_data
        && td.lean_radians > 0.
    {
        // The trunk sweeps in world space regardless of planting yaw.
        let hinge = Vec3::new(td.dir_y, 0., -td.dir_x).normalize_or_zero();
        if hinge != Vec3::ZERO {
            let mut pose =
                glam::Mat4::from_axis_angle(hinge, td.lean_radians) * obj.get_transform_matrix();
            pose.w_axis = obj.get_position().extend(1.);
            return Some(super::FrozenObjectPose::Topple(pose));
        }
    } else if obj.is_kind_of(KindOf::Projectile) {
        // The standalone shell pass was excluded above. Drawable.cpp:4278
        // uses the full object transform for the remaining flight actors.
        // Rebuilding only yaw makes a steep turn look like a flat pivot.
        return Some(super::FrozenObjectPose::Projectile(
            obj.get_transform_matrix(),
        ));
    } else if is_infantry {
        // PhysicsUpdate.cpp:711–735 integrates pitch and roll on the
        // object itself. The usual yaw reconstruction loses this tilt.
        let pose = obj.get_transform_matrix();
        if pose.y_axis.truncate() != Vec3::Y {
            return Some(super::FrozenObjectPose::Tumble(pose));
        }
    }
    None
}

pub(super) fn actor_attitude(
    logic: &GameLogic,
    obj: &Object,
    enhanced: bool,
    is_infantry: bool,
    is_alive: bool,
    logic_frame: u32,
) -> (f32, [f32; 2]) {
    let computed_orientation = if enhanced && is_alive && is_infantry {
        if super::live_draw_source::infantry_shot(obj, logic_frame) {
            obj.get_orientation()
        } else {
            obj.gait_facing()
        }
    } else {
        obj.get_orientation()
    };
    let computed_local_lean = if enhanced && is_infantry && is_alive && obj.contained_by.is_none() {
        infantry_combat_lean(logic, obj)
    } else {
        obj.presentation_collapse_lean()
    };
    (computed_orientation, computed_local_lean)
}

// A brief boot-anchored recoil in model space. Use the body's damage clock
// so near misses and muzzle flashes never cause a second reaction.
fn impact_lean(age: u32, damage: Option<crate::game_logic::combat::DamageType>) -> f32 {
    use crate::game_logic::combat::DamageType;
    let (peak, duration) = match damage {
        Some(DamageType::Explosive | DamageType::InfantryMissile | DamageType::LandMine
            | DamageType::JetMissiles | DamageType::StealthJetMissiles | DamageType::AuroraBomb) => (0.24, 11),
        Some(DamageType::ArmorPiercing | DamageType::Sniper | DamageType::Melee) => (0.15, 8),
        Some(DamageType::Bullet | DamageType::Laser | DamageType::Gattling) => (0.085, 6),
        _ => return 0.,
    };
    if age >= duration {
        return 0.;
    }
    // Two ticks to brace, then ease back under control.
    let t = age.saturating_sub(1) as f32 / (duration - 1) as f32;
    peak * if age == 0 { 0.55 } else { (1. - t).powi(2) }
}

// Local positive tilt displaces the head away from the corresponding axis.
// Resolve the attacker only during the brief reaction, never for stale hits.
fn impact_axes(toward_source: Vec3, orientation: f32, lean: f32) -> [f32; 2] {
    let flat = Vec3::new(toward_source.x, 0., toward_source.z);
    if let Some(direction) = flat.try_normalize() {
        let local = glam::Quat::from_rotation_y(-orientation) * direction;
        return [local.x * lean, local.z * lean];
    }
    [lean, 0.]
}

// Firing and receiving damage share one bounded pose. A hit takes
// precedence so simultaneous impulses cannot stack or cancel each other.
fn infantry_combat_lean(logic: &GameLogic, obj: &Object) -> [f32; 2] {
    if !obj.last_damage_cleared
        && let Some(hit) = obj.last_damage_timestamp
    {
        let lean = impact_lean(logic.frame.wrapping_sub(hit), obj.last_damage_info_type);
        if lean > 0. {
            let source = obj.last_damage_source.and_then(|id| logic.host_object(id));
            return source.map_or([lean, 0.], |source| {
                impact_axes(source.get_position() - obj.get_position(), obj.gait_facing(), lean)
            });
        }
    }
    if obj.fire_intent_count > 0 {
        let age = logic.frame.wrapping_sub(obj.last_fire_frame);
        return [shot_recoil(age, obj.last_fire_damage), 0.];
    }
    [0.; 2]
}

fn shot_recoil(age: u32, damage: f32) -> f32 {
    if age >= 6 || !damage.is_finite() || damage <= 0. {
        return 0.;
    }
    let peak = 0.025 + 0.036 * (damage / 60.).min(1.);
    peak * (1. - age as f32 / 6.).powi(2)
}

#[test]
fn firing_kick_is_shorter_and_smaller_than_incoming_impacts() {
    assert!(shot_recoil(0, 60.) > shot_recoil(0, 5.));
    assert!(shot_recoil(0, 500.) < impact_lean(1, Some(crate::game_logic::combat::DamageType::Bullet)));
    assert!(shot_recoil(0, 5.) > shot_recoil(2, 5.));
    assert_eq!(shot_recoil(6, 60.), 0.);
    assert_eq!(shot_recoil(0, 0.), 0.);
}

#[test]
fn impact_follows_the_incoming_direction_in_model_space() {
    assert_eq!(impact_axes(Vec3::Z * 5., 0., 0.2), [0., 0.2]);
    assert_eq!(impact_axes(-Vec3::X, 0., 0.2), [-0.2, 0.]);
    assert_eq!(impact_axes(Vec3::Y, 0., 0.2), [0.2, 0.]);
    let [x, z] = impact_axes(Vec3::X, std::f32::consts::FRAC_PI_2, 0.2);
    assert!(x.abs() < 1e-5 && (z - 0.2).abs() < 1e-5);
}

#[test]
fn infantry_braces_then_recovers_without_a_healing_or_stale_hit() {
    use crate::game_logic::combat::DamageType::*;
    assert!(impact_lean(1, Some(Explosive)) > impact_lean(1, Some(Bullet)));
    assert!(impact_lean(0, Some(Bullet)) > 0.);
    assert_eq!(impact_lean(1, Some(InfantryMissile)), impact_lean(1, Some(Explosive)));
    for age in 1..=11 {
        assert!(impact_lean(age, Some(Explosive)) >= impact_lean(age + 1, Some(Explosive)));
        assert_eq!(impact_lean(age, Some(Healing)), 0.);
    }
    assert_eq!(impact_lean(11, Some(Explosive)), 0.);
    assert_eq!(impact_lean(u32::MAX, Some(Bullet)), 0.);
}

/// Reuse authored enter rules while building one receiving world's presentation.
/// Scuttle state still belongs to each individual bike.
#[derive(Default)]
struct RiderChangeRosters {
    entries: Vec<RiderChangeRoster>,
}

struct RiderChangeRoster {
    rules: Vec<(Box<str>, bool)>,
    templates: Vec<String>,
}

impl RiderChangeRosters {
    fn allowed_templates(&mut self, logic: &GameLogic, container: &Object) -> Vec<String> {
        if !container.supports_authored_rider_change_normal_enter() {
            return Vec::new();
        }
        let rows = &container.get_template().contain_module.rider_change_riders;
        // Keep unsupported rows and their order: an unsupported equivalent
        // row can precede a supported row in matching_rider_change_row.
        let rules = || {
            rows.iter().map(|row: &RiderChangeRiderMetadata| {
                (
                    row.template_name.as_str(),
                    row.physical_enter_supported && row.active_locomotor_name.is_some(),
                )
            })
        };
        if let Some(entry) = self.entries.iter().find(|entry| {
            entry.rules.len() == rows.len()
                && entry
                    .rules
                    .iter()
                    .map(|(name, eligible)| (name.as_ref(), *eligible))
                    .eq(rules())
        }) {
            return entry.templates.clone();
        }
        let templates = logic.rider_change_presentation_templates(container);
        self.entries.push(RiderChangeRoster {
            rules: rules().map(|(name, eligible)| (name.into(), eligible)).collect(),
            templates: templates.clone(),
        });
        templates
    }
}


/// Freeze only the source facts C++ resolves for a direct Object-backed
/// Drawable. Host object FOW is the PartitionData COI mix stored by
/// `update_main_crate_vision` (Clear / PartialClear / Fogged / Shrouded).
pub(super) fn freeze_direct_object_shroud_facts(
    shroud: Option<&generals_sim::shroud::ShroudManager>,
    obj: &crate::game_logic::Object,
    local_player_id: u32,
    local_team: Team,
    fow_shell_bypass: bool,
) -> PresentationDrawableShroudFacts {
    freeze_direct_object_shroud_facts_with_frame(
        &ObjectShroudFrame::new(shroud, local_player_id),
        obj,
        local_player_id,
        local_team,
        fow_shell_bypass,
    )
}

pub(super) fn freeze_direct_object_shroud_facts_with_frame(
    frame: &ObjectShroudFrame<'_>,
    obj: &crate::game_logic::Object,
    local_player_id: u32,
    local_team: Team,
    fow_shell_bypass: bool,
) -> PresentationDrawableShroudFacts {
    let status =
        if direct_object_uses_shroud_status(obj, local_player_id, local_team, fow_shell_bypass) {
            frame.object_status(obj)
        } else {
            ObjectShroudStatus::Clear
        };
    freeze_direct_object_shroud_facts_from_status(obj, status)
}

fn direct_object_uses_shroud_status(
    obj: &crate::game_logic::Object,
    local_player_id: u32,
    local_team: Team,
    fow_shell_bypass: bool,
) -> bool {
    !fow_shell_bypass && obj.owner_player_id != Some(local_player_id) && obj.team != local_team
}

/// Snapshot rendering and fixed-tick traces must agree on who is visible.
pub(super) fn object_visibility(
    logic: &GameLogic,
    obj: &Object,
    facts: &ObjectShroudFrame<'_>,
    local_player_id: u32,
    local_team: Team,
    fow_shell_bypass: bool,
) -> (ObjectVisibility, ObjectShroudStatus) {
    let owner = obj
        .owner_player_id
        .or_else(|| logic.player_id_for_team(obj.team));
    let apply_visibility = !fow_shell_bypass
        && owner != Some(local_player_id)
        && facts.visibility_active();
    let apply_drawable = direct_object_uses_shroud_status(
        obj,
        local_player_id,
        local_team,
        fow_shell_bypass,
    );
    let status = if apply_visibility || apply_drawable {
        facts.object_status(obj)
    } else {
        ObjectShroudStatus::Clear
    };
    let visibility = if apply_visibility {
        ObjectVisibility::from_shroud_status(status)
    } else {
        ObjectVisibility::FULLY_VISIBLE
    };
    (visibility, if apply_drawable { status } else { ObjectShroudStatus::Clear })
}

fn freeze_direct_object_shroud_facts_from_status(
    obj: &crate::game_logic::Object,
    raw_status: ObjectShroudStatus,
) -> PresentationDrawableShroudFacts {
    // `Object::is_alive` also tests HP, which is deliberately not a direct
    // Drawable residency signal: deferred death paths retain a visual Object
    // with a sliver of HP.  Freeze only the C++ effectively-dead/deferred
    // death state that the client-owned shroud grace branch consumes.
    let effectively_dead = obj.status.effectively_dead
        || obj.status.keep_as_rubble
        || obj
            .slow_death
            .as_ref()
            .is_some_and(|slow_death| slow_death.is_active())
        || obj
            .jet_slow_death
            .as_ref()
            .is_some_and(|slow_death| slow_death.is_active())
        || obj
            .helicopter_slow_death
            .as_ref()
            .is_some_and(|slow_death| slow_death.is_active())
        || obj
            .structure_topple_data
            .as_ref()
            .is_some_and(|topple| topple.is_active())
        || obj
            .structure_collapse_data
            .as_ref()
            .is_some_and(|collapse| collapse.is_active());

    PresentationDrawableShroudFacts::direct_host_object(raw_status, effectively_dead)
}

// Short pier pieces fan out around bends. Their horizontal faces occupy
// the same plane at the joint. Assign the first unused local depth in stable
// object order, leaving isolated pieces and simulation heights untouched.
fn dock_joint_offset(joints: &mut Vec<(Vec3, u8)>, p: Vec3) -> f32 {
    let mut used = 0u32;
    for &(q, layer) in joints.iter() {
        if (p.y - q.y).abs() < 0.01 && p.distance_squared(q) < 24.0 * 24.0 {
            used |= 1 << layer;
        }
    }
    let layer = used.trailing_ones().min(31) as u8;
    joints.push((p, layer));
    f32::from(layer) * 0.045
}

#[test]
fn overlapping_dock_joints_receive_distinct_local_depths() {
    let mut joints = Vec::new();
    let offsets = [0., 7., 14., 50.].map(|x| dock_joint_offset(&mut joints, Vec3::X * x));
    assert_eq!(offsets, [0., 0.045, 0.09, 0.]);
}

pub(super) fn object_is_mine_kind(obj: &crate::game_logic::Object) -> bool {
    use crate::game_logic::KindOf;
    obj.mine_data.is_some() || obj.is_kind_of(KindOf::Mine) || obj.is_kind_of(KindOf::DemoTrap)
}

/// C++ mines force `setEffectiveOpacity(0,0)` every frame; other units keep
/// template FriendlyOpacityMin for the friendly pulse.
pub(super) fn freeze_friendly_stealth_opacity(obj: &crate::game_logic::Object) -> f32 {
    if object_is_mine_kind(obj) {
        obj.camo_friendly_opacity
    } else {
        obj.stealth_friendly_opacity_min()
    }
}

/// C++ drawBombed StickyBombUpdate: timed vs remote + countdown seconds.
pub(super) fn freeze_sticky_bomb_overlay(obj: &crate::game_logic::Object, now: u32) -> (u8, u32) {
    let Some(md) = obj.mine_data.as_ref() else {
        return (0, 0);
    };
    if md.attached_to.is_none() {
        return (0, 0);
    }
    match md.kind {
        crate::game_logic::host_mines::HostMineKind::TimedDemoCharge => {
            let deadline = obj
                .native_lifecycle
                .as_ref()
                .and_then(|lifecycle| lifecycle.first_lifetime_deadline())
                .or(md.detonate_at_frame);
            let seconds = deadline.map_or(0, |die| {
                die.saturating_sub(now)
                    .div_ceil(crate::game_logic::host_mines::UNIT_BOMB_PING_FRAMES)
            });
            (1, seconds)
        }
        crate::game_logic::host_mines::HostMineKind::RemoteDemoCharge => (2, 0),
        _ => (0, 0),
    }
}

/// SpawnBehavior.cpp:282-301 — the interface's admitted m_spawnIDs in
/// registration order, filtered to births this world still owns. `None`
/// means the object authors no SpawnBehavior at all.
pub(super) fn freeze_spawn_children(logic: &GameLogic, owner: &Object) -> Option<Vec<ObjectId>> {
    owner.authors_behavior_module("SpawnBehavior").then(|| {
        owner
            .spawn_behavior.child_births()
            .into_iter()
            .filter_map(|(id, birth)| {
                let child = logic.host_object(id)?;
                owner
                    .spawn_behavior_child_birth_matches(id, &birth, child)
                    .then_some(id)
            })
            .collect()
    })
}

/// Freeze the source capability consumed by C++
/// `StealthUpdate::canDisguise()`: the authored StealthUpdate's
/// `DisguisesAsTeam`, never the template name or a pending transition.
pub(super) fn freeze_direct_can_disguise_as_team(obj: &crate::game_logic::Object) -> bool {
    obj.stealth_update_data()
        .is_some_and(|data| data.disguises_as_team)
}

/// C++ visual disguise is an identity selection, not a mutation of the
/// gameplay Object template.  Keep the source ThingTemplate name for ordinary
/// Objects and use the committed disguise template only once the status says
/// it is active.
fn direct_host_visual_template_str(obj: &crate::game_logic::Object) -> &str {
    let actual_template_name = obj.thing().template.name.as_str();
    if obj.status.disguised {
        obj.disguise_as_template
            .as_deref()
            .filter(|template_name| !template_name.trim().is_empty())
            .unwrap_or(actual_template_name)
    } else {
        actual_template_name
    }
}

pub(super) fn direct_host_visual_template_name(obj: &crate::game_logic::Object) -> String {
    direct_host_visual_template_str(obj).to_owned()
}

/// The receiving Drawable owns its absolute current scale. Template scale is
/// copied at construction/replacement, never multiplied into every observation.
pub(super) fn direct_host_visual_mesh_scale(
    _logic: &GameLogic,
    obj: &crate::game_logic::Object,
    _visual_template_name: &str,
) -> f32 {
    obj.drawable_instance_scale
}

/// Freeze exactly the requested session Player's canonical Energy. Zero is a
/// valid grid; absence grants no authority to another player or object roster.
fn freeze_host_player_power(logic: &GameLogic, local_player_id: u32) -> (i32, i32, i32) {
    let Some(player) = logic.get_player(local_player_id) else {
        return (0, 0, 0);
    };
    (
        player.energy_available_at(logic.frame),
        player.energy_production_at(logic.frame),
        player.power_consumed,
    )
}

/// C++ InGameUI SuperweaponInfo name + `m_color` (player color).
/// Local rows stay unadorned; enemy/ally rows carry relationship + `#RRGGBB`.
fn public_timer_row_name(
    display: &str,
    is_local: bool,
    rel: game_engine::common::game_common::Relationship,
    color: (u8, u8, u8),
) -> String {
    if is_local {
        return display.to_string();
    }
    let rel = match rel {
        game_engine::common::game_common::Relationship::Enemies => "Enemy",
        game_engine::common::game_common::Relationship::Allies => "Ally",
        game_engine::common::game_common::Relationship::Neutral => "Neutral",
    };
    let (r, g, b) = color;
    format!("{display} ({rel} #{r:02X}{g:02X}{b:02X})")
}

/// Local player keeps a bare `SpecialPowerType` Debug key so overlay tests
/// that match `"ParticleCannon"` stay valid. Other players suffix `#id`.
fn public_timer_power_key(
    power: &crate::command_system::SpecialPowerType,
    player_id: u32,
    local_player_id: u32,
) -> String {
    if player_id == local_player_id {
        format!("{power:?}")
    } else {
        format!("{power:?}#{player_id}")
    }
}

/// Split overlay/HUD power_key into `(owner_player_id, SpecialPowerType Debug)`.
pub(crate) fn split_superweapon_power_key(power_key: &str, local_player_id: u32) -> (u32, &str) {
    match power_key.rsplit_once('#') {
        Some((key, id)) if !key.is_empty() => {
            if let Ok(pid) = id.parse::<u32>() {
                return (pid, key);
            }
        }
        _ => {}
    }
    (local_player_id, power_key)
}

impl PresentationFrame {
    /// Freeze a query frame from this world, leaving accepted weapon discharges pending.
    /// Completed health and construction receipts are captured in the frame.
    pub fn try_build_from_logic(logic: &mut GameLogic, local_player_id: u32) -> Result<Self, String> {
        let camera_fade = super::camera_fade::freeze_camera_fade(logic)?;
        let mut frame = Self::freeze_world(logic, local_player_id, None, Vec::new(), camera_fade, Default::default(), None);
        frame.freeze_drawable_status_tints_from_logic(logic);
        Ok(frame)
    }

    /// Publish a completed frame with pending weapon discharges and optional victory state.
    /// The receiving interpreter must be available before any presentation receipts are taken.
    pub fn try_publish(
        logic: &mut GameLogic,
        local_player_id: u32,
        runtime_heightmap: Option<std::sync::Arc<PresentationRuntimeHeightmap>>,
        with_victory: bool,
    ) -> Result<Self, String> {
        Self::try_publish_into(logic, local_player_id, runtime_heightmap, with_victory, Default::default(), None)
    }

    pub(crate) fn try_publish_into(
        logic: &mut GameLogic,
        local_player_id: u32,
        runtime_heightmap: Option<std::sync::Arc<PresentationRuntimeHeightmap>>,
        with_victory: bool,
        storage: super::render_worker::SnapshotStorage,
        previous: Option<&Self>,
    ) -> Result<Self, String> {
        let camera_fade = super::camera_fade::freeze_camera_fade(logic)?;
        // GameLogic.cpp owns victory and killPlayer in the logic step.
        let victory = with_victory.then(|| logic.current_victory_observation());
        let discharges = logic.take_weapon_discharges_for_presentation();
        let mut frame = Self::freeze_world(
            logic,
            local_player_id,
            runtime_heightmap,
            discharges,
            camera_fade,
            storage,
            previous,
        );
        if let Some(victory) = victory {
            frame.freeze_victory(logic, victory);
        }
        frame.freeze_drawable_status_tints_from_logic(logic);
        if let Some(previous) = previous {
            frame.objects.inherit_index(&previous.objects);
        }
        Ok(frame)
    }

    pub(super) fn inventory_occupants_for(
        logic: &GameLogic,
        objects: &[RenderableObject],
    ) -> std::collections::HashMap<
        u32,
        generals_presentation::hud::StructureInventoryOccupant,
    > {
        use generals_presentation::hud::StructureInventoryOccupant;
        use std::collections::hash_map::Entry;

        // ControlBarCommand.cpp iterates the transport's actual occupants.
        // Drawable-hidden passengers retain their registered Object and portrait.
        let occupant_upper_bound: usize = objects.iter().map(|o| o.garrisoned_units.len()).sum();
        if occupant_upper_bound == 0 {
            return std::collections::HashMap::new();
        }
        let mut portraits = std::collections::HashMap::with_capacity(occupant_upper_bound);
        let registered = logic.host_objects();
        let content = logic.receiving_module_content.as_ref();
        let mut button_image_cache: game_engine::common::fast_hash::FxHashMap<&str, String> =
            game_engine::common::fast_hash::FxHashMap::default();
        for id in objects.iter().flat_map(|object| &object.garrisoned_units) {
            let Entry::Vacant(entry) = portraits.entry(id.0) else {
                continue;
            };
            let Some(object) = registered.lookup_registered(id) else {
                continue;
            };
            let button_image = content
                .map(|content| {
                    button_image_cache
                        .entry(object.template_name.as_str())
                        .or_insert_with(|| {
                            content
                                .admitted_template(&object.template_name)
                                .map(|template| template.button_image_name().to_owned())
                                .unwrap_or_default()
                        })
                        .clone()
                })
                .unwrap_or_default();
            entry.insert(StructureInventoryOccupant {
                object_id: object.id.0,
                button_image,
                overlay_image: PresentationVeterancy::from_host(object.experience.level)
                    .chevron_overlay()
                    .map(str::to_owned),
            });
        }
        portraits
    }

    /// Freeze the receiving simulation's objects and drawables into one frame.
    fn freeze_world(
        logic: &mut GameLogic,
        local_player_id: u32,
        runtime_heightmap: Option<std::sync::Arc<PresentationRuntimeHeightmap>>,
        discharges: Vec<crate::game_logic::host_weapon_discharge_log::HostWeaponDischargeEvent>,
        camera_fade: PresentationCameraFade,
        storage: super::render_worker::SnapshotStorage,
        previous: Option<&Self>,
    ) -> Self {
        let mut lists = std::mem::take(&mut logic.snapshot_lists);
        let mut rider_change_rosters = RiderChangeRosters::default();
        let application_assets = logic.application_assets();
        #[cfg(feature = "game_client")]
        let w3d_ghost_scene = Some(super::ghosts::freeze_owned_scene(logic, local_player_id));
        // Shell maps render fully visible background scenes (C++ parity).
        let fow_shell_bypass = logic.isInShellGame();
        // Local force residual: always present own-team objects fully visible.
        // C++ always draws the controlling player's units; host FOW membership can
        // miss builders when sight_range / ObjectManager dual-world is incomplete.
        let local_team = super::live_draw_source::receiving_local_team(logic, local_player_id);
        let world_env =
            PresentationWorldEnv::from_receiving_logic(logic, runtime_heightmap);
        // Freeze team base proximity once (camera snap / host residual).
        let local_team_base_position = logic.team_base_position(local_team);
        // These shells own an Object for Body and Die callbacks. Their flight
        // pose and mesh already come from the projectile presentation pass.
        // Skip HashSet allocation entirely on frames with no active projectiles.
        let projectiles = logic.combat_system().get_projectiles();
        let mut projectile_draw_ids: game_engine::common::fast_hash::FxHashSet<_> =
            if projectiles.is_empty() {
                Default::default()
            } else {
                game_engine::common::fast_hash::FxHashSet::with_capacity_and_hasher(
                    projectiles.len(),
                    Default::default(),
                )
            };
        if !projectiles.is_empty() {
            for projectile in projectiles.values() {
                if projectile.missile_motion.is_none()
                    && projectile
                        .projectile_actor_birth
                        .is_some_and(|(generation, epoch)| {
                            logic.spawn_identity_matches(projectile.id, generation, epoch)
                        })
                {
                    projectile_draw_ids.insert(projectile.id);
                }
            }
        }
        let enhanced = logic.motion_rules.enhanced();
        let logic_frame = logic.frame;
        let logic_frame_u64 = logic.get_current_frame();
        let superweapon_display_enabled = logic.peek_script_superweapon_display_enabled();
        let hidden_superweapon_objects = logic.peek_script_superweapon_hidden_objects();
        let team_player_id = {
            let gla = logic.player_id_for_team(Team::GLA);
            let usa = logic.player_id_for_team(Team::USA);
            let china = logic.player_id_for_team(Team::China);
            let neutral = logic.player_id_for_team(Team::Neutral);
            move |team: Team| match team {
                Team::GLA => gla,
                Team::USA => usa,
                Team::China => china,
                Team::Neutral => neutral,
            }
        };
        let registered_len = logic.host_objects().registered_len();
        let mut ghost_capacity = 0usize;
        let mut pose_capacity = 0usize;
        let mut disabled_only_underpowered = std::collections::HashSet::new();
        let mut superweapon_candidates = Vec::new();
        let mut emoticon_candidates = Vec::new();
        // Freeze terrain FOW grid once for this presentation frame (local player only).
        // One borrow freezes all shroud facts, then releases the manager before
        // gameplay queries. The vectors use the same unchanged object traversal;
        // rendering consumes values without locks or ambient world selection.
        let (fow_grid, frozen_object_shrouds) = {
            let mut manager = logic.world_services.shroud().lock().ok();
            let grid = FOWRenderingBridge::snapshot_cached_terrain_grid(
                manager.as_deref_mut(),
                local_player_id,
                fow_shell_bypass,
            );
            let facts = ObjectShroudFrame::new(manager.as_deref(), local_player_id);
            let visibility_active = facts.visibility_active();
            let mut objects = Vec::with_capacity(registered_len);
            for (serial, obj) in logic.host_objects().presentation_order() {
                let status = &obj.status;
                if status.disabled_underpowered
                    && !(status.under_construction
                        || status.disabled_unmanned
                        || status.disabled_hacked
                        || status.disabled_emp
                        || status.disabled_paralyzed
                        || status.disabled_subdued
                        || status.disabled_freefall
                        || status.disabled_default
                        || status.disabled_script_disabled
                        || status.disabled_script_underpowered
                        || status.disabled_held
                        || status.disabled_awestruck
                        || status.disabled_brainwashed)
                {
                    disabled_only_underpowered.insert(obj.id.0);
                }
                if superweapon_display_enabled
                    && !obj.authored_public_timer_registered.is_empty()
                    && obj.is_alive()
                    && !status.under_construction
                    && !hidden_superweapon_objects.contains(&obj.id)
                    && (obj.is_kind_of(KindOf::Structure) || obj.is_kind_of(KindOf::FSSuperweapon))
                {
                    superweapon_candidates.push((serial, obj.id));
                }
                if obj.emoticon_frames_left > 0
                    && !obj.emoticon_name.is_empty()
                    && !status.destroyed
                    && obj.is_alive()
                {
                    emoticon_candidates.push((serial, obj.id));
                }
                if obj.retired_blast_shell() || projectile_draw_ids.contains(&obj.id) {
                    continue;
                }
                let owner = obj.owner_player_id.or_else(|| team_player_id(obj.team));
                let apply_visibility =
                    !fow_shell_bypass && owner != Some(local_player_id) && visibility_active;
                let apply_drawable = direct_object_uses_shroud_status(
                    obj,
                    local_player_id,
                    local_team,
                    fow_shell_bypass,
                );
                let shroud_status = if apply_visibility || apply_drawable {
                    facts.object_status(obj)
                } else {
                    ObjectShroudStatus::Clear
                };
                let visibility = if apply_visibility {
                    ObjectVisibility::from_shroud_status(shroud_status)
                } else {
                    ObjectVisibility::FULLY_VISIBLE
                };
                let drawable_status = if apply_drawable {
                    shroud_status
                } else {
                    ObjectShroudStatus::Clear
                };
                let drawable = freeze_direct_object_shroud_facts_from_status(obj, drawable_status);
                let remembers_ghost = obj.is_kind_of(KindOf::Immobile)
                    && !obj.get_template().default_draw_without_fog_memory;
                if remembers_ghost {
                    ghost_capacity += 1;
                }
                if obj.structure_topple_data.is_some()
                    || (enhanced
                        && obj.is_kind_of(KindOf::Shrubbery)
                        && obj
                            .topple_data
                            .as_ref()
                            .is_some_and(|td| td.lean_radians > 0.))
                    || obj.is_kind_of(KindOf::Projectile)
                    || obj.is_kind_of(KindOf::Infantry)
                {
                    pose_capacity += 1;
                }
                objects.push((obj, visibility, drawable, remembers_ghost));
            }
            (grid, objects)
        };
        // Objects are already in presentation order. Only these sparse HUD
        // queues require the original newest-first linked-list order.
        superweapon_candidates.sort_unstable_by_key(|row| std::cmp::Reverse(row.0));
        emoticon_candidates.sort_unstable_by_key(|row| std::cmp::Reverse(row.0));
        // Sample terrain heights under one read lock and release it before SurfaceContact::at.
        let ground_heights: Vec<(f32, bool)> = {
            let terrain = crate::read_or_recover(logic.world_services.terrain());
            let geometry = terrain.geometry();
            let mut heights = Vec::with_capacity(frozen_object_shrouds.len());
            for &(obj, _, _, _) in &frozen_object_shrouds {
                let gh = if obj.drawable_hidden && obj.status.destroyed && obj.health.current <= 0.0
                {
                    (PRESENTATION_DEFAULT_GROUND_HEIGHT, false)
                } else {
                    match logic.terrain_height_with_geometry(obj.get_position(), geometry) {
                        Some(h) if h.is_finite() => (h, true),
                        _ => (PRESENTATION_DEFAULT_GROUND_HEIGHT, false),
                    }
                };
                heights.push(gh);
            }
            heights
        };
        let frame_object_upper = frozen_object_shrouds.len();
        let weapon_ready_time_seconds = logic_frame as f32 / 30.0;
        let mut objects = storage.objects;
        let mut direct_host_drawables = storage.drawables;
        debug_assert!(objects.is_empty() && direct_host_drawables.is_empty());
        objects.reserve(frame_object_upper);
        direct_host_drawables.reserve(frame_object_upper);
        let mut native_ghost_scale_sources = std::collections::HashMap::with_capacity(ghost_capacity);
        let mut object_poses = std::collections::HashMap::with_capacity(pose_capacity);
        let mut beacon_templates = game_engine::common::fast_hash::FxHashMap::default();
        let mut dock_joints = Vec::new();
        let time_of_day = logic.lighting_rules().time_of_day;
        let is_night = world_env.is_night;
        let mut player_color_cache: game_engine::common::fast_hash::FxHashMap<
            u32,
            (Option<[f32; 4]>, [u8; 3]),
        > = game_engine::common::fast_hash::FxHashMap::with_capacity_and_hasher(
            logic.get_players().len(),
            Default::default(),
        );
        for (&pid, player) in logic.get_players() {
            let (r, g, b) = player.house_color_rgb_at(time_of_day);
            let house_rgba = if r == 0 && g == 0 && b == 0 {
                None
            } else {
                Some([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0])
            };
            let (ir, ig, ib) = if is_night {
                player.color_night_rgb
            } else {
                player.color_rgb
            };
            player_color_cache.insert(pid, (house_rgba, [ir, ig, ib]));
        }
        let receiving_content = logic.receiving_module_content.as_ref();
        // Resolve authored data once per distinct name in this publication.
        // The first visual use chooses the installed plan, just as before. A
        // disguise can use a different plan without changing command ownership.
        struct FrameTemplate<'a> {
            visual: Option<&'a crate::game_logic::ThingTemplate>,
            admitted: Option<std::sync::Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>>,
            client: std::cell::OnceCell<std::sync::Arc<crate::game_logic::thing::ReceivingClientTemplate>>,
            legacy_shadow: std::cell::OnceCell<u32>,
            command_set_name: std::cell::OnceCell<String>,
            supply_drop_zone: bool,
        }
        let resolve = |name: &str| FrameTemplate {
            visual: logic.templates.get(name),
            admitted: receiving_content.and_then(|content| content.admitted_template(name)),
            client: Default::default(),
            legacy_shadow: Default::default(),
            command_set_name: Default::default(),
            supply_drop_zone: crate::game_logic::host_supply_drop_zone::is_supply_drop_zone_template(name),
        };
        let mut templates = game_engine::common::fast_hash::FxHashMap::default();
        let mut fallback_draw_models_cache: game_engine::common::fast_hash::FxHashMap<
            (&str, Option<&str>, u128),
            std::sync::Arc<[crate::assets::AuthoredDrawModel]>,
        > = game_engine::common::fast_hash::FxHashMap::default();
        let mut named_decals = game_engine::common::fast_hash::FxHashMap::default();
        let mut read_power = logic.presentation_power_reader();
        for ((obj, fow_visibility, drawable_shroud, remembers_ghost), (ground_height, ground_height_from_terrain)) in
            frozen_object_shrouds.into_iter().zip(ground_heights)
        {
            if logic.host_objects().is_resting(&obj.id)
                && let Some(prev) = previous
                && let Some(direct) = prev.direct_host_drawables.get(direct_host_drawables.len())
                && direct.object.id == obj.id
                && !remembers_ghost
                && !obj.drawable_hidden
                && obj.get_transform_matrix().y_axis.truncate() == Vec3::Y
                && direct.object.local_lean == [0.; 2]
                && direct.object.team_color
                    == obj
                        .owner_player_id
                        .and_then(|id| player_color_cache.get(&id))
                        .and_then(|&(rgba, _)| rgba)
                        .unwrap_or(obj.team_color)
                && obj.custom_indicator_color.is_none()
                && direct.draw_indicator_color
                    == obj
                        .owner_player_id
                        .and_then(|id| player_color_cache.get(&id))
                        .map_or([0; 3], |&(_, rgb)| rgb)
                && direct.object.fow_visibility == fow_visibility
                && direct.object.drawable_shroud == drawable_shroud
                && direct.object.position == obj.get_position()
                && direct.object.ground_height == ground_height
                && direct.object.ground_height_from_terrain == ground_height_from_terrain
                && direct
                    .object
                    .draw_playback_identity
                    .as_ref()
                    .is_some_and(|id| {
                        let current = logic.live_draw_playback_identity(obj);
                        *id == current && id.native_pose() == current.native_pose()
                    })
            {
                let reused = RenderableObject::reuse_unchanged(&direct.object);
                lists.retain_path_row(objects.len(), &reused.path_waypoints);
                let mut display = direct.clone();
                display.object.status_tint = [0.; 3];
                direct_host_drawables.push(display);
                objects.push(reused);
                continue;
            }
            let is_infantry = obj.is_kind_of(KindOf::Infantry);
            let is_structure = obj.is_kind_of(KindOf::Structure);
            let is_vehicle = obj.is_kind_of(KindOf::Vehicle);
            let is_aircraft = obj.is_kind_of(KindOf::Aircraft);
            let is_unit = is_infantry || is_vehicle || is_aircraft;
            if let Some(pose) = object_pose(obj, enhanced, is_infantry) {
                object_poses.insert(obj.id, pose);
            }
            let hidden_dead = obj.drawable_hidden && obj.status.destroyed && obj.health.current <= 0.0;
            let draw_identity = if hidden_dead && !remembers_ghost {
                continue;
            } else {
                logic.live_draw_playback_identity(obj)
            };
            if remembers_ghost {
                use crate::game_logic::game_logic::world_objects::fog_ghosts::HostGhostScaleSource;
                let scale = obj.drawable_instance_scale;
                let chart_only = fow_visibility.fully_obscures_drawable() && logic.needs_landmark_capture(obj);
                if hidden_dead {
                    native_ghost_scale_sources.insert(
                        obj.id,
                        HostGhostScaleSource {
                            identity: draw_identity,
                            asset_scale: scale,
                            chart_only,
                            instance_scale: scale,
                        },
                    );
                    continue;
                }
                native_ghost_scale_sources.insert(
                    obj.id,
                    HostGhostScaleSource {
                        identity: draw_identity.clone(),
                        asset_scale: scale,
                        chart_only,
                        instance_scale: scale,
                    },
                );
            }

            let template = obj.get_template();
            // One ordinary lookup serves the snapshot. Keep its reset mask and
            // the existing per-field fallbacks for linked teardown objects.
            let canonical = logic.host_object(obj.id);
            let power_plant_rods = logic
                .host_objects()
                .power_plant_rods(obj.id)
                .unwrap_or_default();
            let body = canonical.unwrap_or(obj);
            let is_beacon = canonical.is_some_and(|actor| {
                let Some(owner) = actor.owner_player_id else {
                    return false;
                };
                let template = *beacon_templates.entry(owner).or_insert_with(|| {
                    crate::command_executor::host_beacon_template(logic, owner)
                });
                template.is_some_and(|template| actor.get_template().is_equivalent_to(template))
            });
            let auth_health = body.health.current;
            let auth_dest = canonical.and_then(|object| object.movement.target_position);
            let auth_target = canonical.and_then(|object| object.target);
            let auth_ammo = canonical
                .and_then(|object| object.weapon.as_ref())
                .and_then(|weapon| weapon.ammo);
            let projectile_clip_statuses = canonical
                .map_or([None; 3], |object| object.drawable_projectile_clip_statuses())
                .map(|clip| {
                    clip.map(|(shots_remaining, max_shots)| PresentationProjectileClipStatus {
                        shots_remaining,
                        max_shots,
                    })
                });
            let resolved_containment =
                canonical.map(|outer| logic.redirected_containment_object(outer));
            let auth_occupants =
                resolved_containment.map(|container| logic.occupant_count_at(container));
            let mut authoritative_contained = resolved_containment
                .map(|container| logic.contained_units_at(container))
                .unwrap_or_default();
            let containment = resolved_containment.unwrap_or(obj);
            let redirected_capacity = (containment.id != obj.id)
                .then(|| containment.transport_capacity());
            let shared_containment =
                obj.is_tunnel_network_style_container() || obj.is_cave_style_container();
            let auth_construction_percent = body.construction_percent;
            let auth_under_construction = body.status.under_construction;
            // Prefer the explicitly authored template model only when the
            // loaded Object INI has no retained ConditionState table.  A
            // source-authored Draw state below takes precedence; the render
            // collector must receive that exact W3D key untouched.
            let destroyed_for_mesh = obj.status.destroyed || auth_health <= 0.01;
            let body_ord = {
                use generals_sim::object::BodyDamageType;
                let state = if destroyed_for_mesh {
                    BodyDamageType::Rubble
                } else {
                    obj.body_damage_state
                };
                state as u8
            };
            let model_condition_bits =
                super::live_draw_source::current_base_condition_bits(logic, obj);
            let draw_models = template
                .authored_draw_models_for_conditions(model_condition_bits)
                .unwrap_or_else(|| {
                    std::sync::Arc::clone(
                        fallback_draw_models_cache
                            .entry((
                                obj.template_name.as_str(),
                                template.model_name.as_deref(),
                                model_condition_bits,
                            ))
                            .or_insert_with(|| {
                                let base_model_key =
                                    crate::assets::mesh_asset_resolve::model_key_from_template(
                                        application_assets.as_deref(),
                                        template,
                                    );
                                let fallback_draw_models =
                                    (!base_model_key.trim().is_empty()).then(|| {
                                        crate::assets::AuthoredDrawModel {
                                            module_index: 0,
                                            model_key: base_model_key,
                                            ..Default::default()
                                        }
                                    });
                                crate::assets::resolve_presentation_draw_models_for_conditions(
                                    application_assets.as_deref(),
                                    &obj.template_name,
                                    fallback_draw_models.as_slice(),
                                    model_condition_bits,
                                )
                                .into()
                            }),
                    )
                });
            // Wave 75: freeze mesh scale residual (common combat = 1.0; CINE/weapon peels).
            let mesh_scale = obj.drawable_instance_scale;

            // C++ Object::getControllingPlayer resolves through the Team.
            // Use the receiving team's player when the roster lacks an explicit owner.
            let resolved_owner = obj.owner_player_id.or_else(|| team_player_id(obj.team));
            // Wave 77: freeze ground-height residual at object XY (sample or default-0).
            let pos = obj.get_position();
            // Freeze the exact source module identity used by the selected
            // special-power command.  The UI must not rediscover this from a
            // structure basename after the logic snapshot has been taken.
            let ready_structure_special_power_module = template
                .special_power_modules
                .iter()
                .find(|module| {
                    module.command_power.as_ref().is_some_and(|power| {
                        matches!(
                            power,
                            &crate::command_system::SpecialPowerType::ParticleCannon
                                | &crate::command_system::SpecialPowerType::SuperweaponParticleCannon
                                | &crate::command_system::SpecialPowerType::LaserCannon
                                | &crate::command_system::SpecialPowerType::ScudStorm
                                | &crate::command_system::SpecialPowerType::NuclearMissile
                                | &crate::command_system::SpecialPowerType::NukeNeutronMissile
                                | &crate::command_system::SpecialPowerType::SuperweaponNeutronMissile
                        ) && logic.is_special_power_ready_for(obj.id, power)
                    })
                });
            // C++ GarrisonContain.cpp:1231-1236 — MODELCONDITION_GARRISONED if
            // first occupant is DETECTED or local player is apparent controller.
            let garrison_hide_from_local = super::live_draw_source::hide_garrison_from_viewer(
                logic,
                obj,
                &authoritative_contained,
                local_player_id,
            );
            let authoritative_contained_count = authoritative_contained.len();
            let building_data = obj.building_data.as_ref();
            let garrison_apparent_team = if garrison_hide_from_local {
                building_data
                    .and_then(|b| b.original_team)
                    .unwrap_or(obj.team)
            } else {
                obj.team
            };
            let (ammo_pip_total, ammo_pip_full) = obj.get_ammo_pip_showing_info().unwrap_or_default();
            let (is_crate, is_salvage_crate) = logic.presentation_crate_flags(obj);
            let (bomb_type, bomb_timer_seconds) =
                freeze_sticky_bomb_overlay(obj, logic_frame_u64 as u32);
            let name = obj.template_name.as_str();
            let facts = templates.entry(name).or_insert_with(|| resolve(name));
            let shadow_type_bits = match &obj.debris_draw {
                Some(debris) => debris.shadow_type,
                None if template.shadow_type != 0 => template.shadow_type,
                None => *facts.legacy_shadow.get_or_init(|| {
                    crate::game_logic::host_battlemaster::leftover_template_shadow_type(name, 0)
                }),
            };
            let prior = previous.and_then(|frame| frame.objects.get(objects.len()))
                .filter(|old| old.id == obj.id);
            let special_power_module_states = read_power(
                obj, &template.special_power_modules, prior.map(|row| &row.special_power_module_states),
            );
            let braced = obj.holds_weapon_pose(logic_frame);
            let is_alive = obj.is_alive();
            let float_update = obj.float_update.as_ref();
            let (topple_dir_x, topple_dir_y) = obj.presentation_topple_dir();
            let (rappeller_count, stealth_garrison_occupant_count) = {
                let need_rappeller = !garrison_hide_from_local;
                let need_stealth = !shared_containment;
                if !need_rappeller && !need_stealth {
                    (0, 0)
                } else {
                    let mut rappellers = 0usize;
                    let mut stealth = 0usize;
                    for id in obj.contained_unit_ids() {
                        if let Some(occupant) = logic.host_object(*id) {
                            if need_rappeller
                                && occupant.is_alive()
                                && occupant.is_kind_of(KindOf::CanRappel)
                            {
                                rappellers += 1;
                            }
                            if need_stealth && occupant.is_kind_of(KindOf::StealthGarrison) {
                                stealth += 1;
                            }
                        }
                    }
                    (
                        rappellers.min(u16::MAX as usize) as u16,
                        stealth.min(u16::MAX as usize) as u16,
                    )
                }
            };
            let weapon = obj.weapon.as_ref();
            let secondary_weapon = obj.secondary_weapon.as_ref();
            let command_set_override_ref = obj.command_set_override.as_deref().unwrap_or("");
            let command_set_name_ref = if !command_set_override_ref.is_empty() {
                command_set_override_ref
            } else {
                facts
                    .command_set_name
                    .get_or_init(|| {
                        if receiving_content.is_some() {
                            facts
                                .admitted
                                .as_deref()
                                .map(|plan| plan.command_set_name().to_owned())
                                .unwrap_or_default()
                        } else {
                            facts
                                .visual
                                .map(|template| template.command_set_name.clone())
                                .unwrap_or_default()
                        }
                    })
                    .as_str()
            };
            let geom = obj.geometry_info();
            let (health_box_position, health_box_z_offset) = obj.health_box_anchor();
            let computed_position = {
                let mut p = canonical.map_or(pos, |object| object.get_position());
                if template.name.eq_ignore_ascii_case("DockPieceStraightShort") {
                    p.y += dock_joint_offset(&mut dock_joints, p);
                }
                p.y += obj.presentation_collapse_height_offset();
                if !enhanced || !is_infantry {
                    p.y += obj.presentation_slow_death_sink_offset();
                }
                let (sx, sz) = obj.presentation_collapse_shudder();
                p.x += sx;
                p.z += sz;
                p
            };
            let (computed_orientation, computed_local_lean) =
                actor_attitude(logic, obj, enhanced, is_infantry, is_alive, logic_frame);
            let computed_shadows_enabled = if enhanced && is_infantry {
                obj.shadow_receiver_visible(shadow_type_bits)
            } else {
                obj.presentation_shadows_enabled_for(shadow_type_bits)
            };
            let computed_team_color = if garrison_hide_from_local {
                garrison_apparent_team.get_color()
            } else if obj.status.disguised && obj.team != local_team {
                if let Some(dt) = obj.disguise_as_team {
                    dt.get_color()
                } else {
                    obj.owner_player_id
                        .and_then(|id| player_color_cache.get(&id))
                        .and_then(|&(rgba, _)| rgba)
                        .unwrap_or(obj.team_color)
                }
            } else {
                obj.owner_player_id
                    .and_then(|id| player_color_cache.get(&id))
                    .and_then(|&(rgba, _)| rgba)
                    .unwrap_or(obj.team_color)
            };
            let computed_has_flame_weapon = (0..3).any(|slot| {
                obj.weapon_slot(slot).is_some()
                    && obj
                        .borrow_selected_native_weapon_rule(slot)
                        .or_else(|| {
                            let name = obj.weapon_name_for_slot(slot)?;
                            logic.weapon_definitions.as_ref()?.get_by_name(name)
                        })
                        .is_some_and(|rule| {
                            rule.damage_type == generals_sim::damage::DamageType::Flame
                        })
            });
            let computed_beacon_caption = logic.beacon_client.caption(obj.id);
            let computed_receiving_draw_models = template.receiving_draw_models();
            let computed_shadow_receiver = if !obj.drawable_hidden && shadow_type_bits != 0 {
                use generals_sim::pathfinding::PathfindLayerEnum;
                let layer = PathfindLayerEnum::from_u32(obj.pathfind_layer.into());
                let layer_height = (layer != PathfindLayerEnum::Ground).then(|| {
                    let terrain = crate::read_or_recover(logic.world_services.terrain());
                    logic.pathfinding_system.grid.receiving_surface_height(
                        &terrain,
                        computed_position,
                        layer,
                    )
                });
                let named = if shadow_type_bits
                    == crate::game_logic::host_enum_table_residual::SHADOW_DECAL
                    && template.shadow_texture.is_some()
                {
                    named_decals
                        .entry(std::ptr::from_ref(template))
                        .or_insert_with(|| super::shadow::ShadowDecal::from_template(template))
                        .clone()
                } else {
                    None
                };
                super::shadow::ShadowReceiver {
                    layer_height,
                    slow_death: obj.slow_death.is_some(),
                    contact_only: !computed_shadows_enabled
                        && obj.sinking_infantry_contact(shadow_type_bits),
                    named,
                }
            } else {
                Default::default()
            };
            #[cfg(feature = "game_client")]
            let computed_surface_contact = if is_aircraft
                || is_structure
                || {
                    use crate::game_logic::host_enum_table_residual::{
                        aflame_model_bit, smoldering_model_bit,
                    };
                    model_condition_bits
                        & ((1u128 << aflame_model_bit()) | (1u128 << smoldering_model_bit()))
                        != 0
                }
                || obj.movement.velocity.x != 0.
                || obj.movement.velocity.z != 0.
            {
                use super::surface_contact::SurfaceContact;
                SurfaceContact::at(logic, pos, SurfaceContact::ride_height(obj))
            } else {
                None
            };
            let computed_ocl_timer_seconds = if facts.supply_drop_zone {
                logic
                    .supply_drop_zones()
                    .remaining_ocl_timer_seconds(obj.id, logic_frame)
            } else {
                0
            };
            let computed_selected = obj.status.selected && !obj.drawable_is_effectively_hidden();
            let computed_occupant_count = if garrison_hide_from_local {
                0
            } else {
                auth_occupants.unwrap_or(obj.occupants.len().min(u16::MAX as usize) as u16)
            };
            let computed_death_type_name = if destroyed_for_mesh {
                obj.status.death_type.as_name()
            } else {
                ""
            };
            let computed_can_produce = building_data.is_some()
                && !auth_under_construction
                && auth_construction_percent >= 1.0
                && !destroyed_for_mesh
                && is_alive;
            let computed_building_type = building_data
                .map(|b| PresentationBuildingType::from_host(b.building_type));
            let computed_weapon_ammo = auth_ammo.unwrap_or_else(|| {
                weapon
                    .map(|w| w.ammo.unwrap_or(u32::MAX))
                    .unwrap_or(u32::MAX)
            });
            let computed_weapon_ready_percent = obj.get_most_percent_ready_to_fire_any_weapon(
                weapon_ready_time_seconds,
                &logic.solo_weapon_bonus_set,
            );
            let computed_max_garrison = if shared_containment {
                logic.effective_tunnel_capacity()
            } else {
                building_data.map(|b| b.max_garrison).unwrap_or(0)
            };
            let computed_pick_box_half_extents = (is_structure
                && geom.authored
                && matches!(geom.geom_type, crate::game_logic::HostGeometryType::Box)
                && geom.major_radius > 0.
                && geom.minor_radius > 0.)
                .then_some([geom.major_radius, geom.minor_radius]);
            let computed_max_height_above_position = if geom.authored {
                geom.max_height_above_position()
            } else {
                0.0
            };
            let computed_explicit_opacity =
                if enhanced && obj.slow_death.is_some() && is_infantry {
                    obj.drawable_explicit_opacity * obj.sinking_body_opacity(logic_frame)
                } else {
                    obj.drawable_explicit_opacity
                };
            let computed_model_key_ref = draw_models.first().map(|model| model.model_key.as_str());
            let computed_garrison_slice: &[ObjectId] = if garrison_hide_from_local {
                &[]
            } else if !shared_containment {
                &authoritative_contained[..authoritative_contained.len().min(32)]
            } else {
                &authoritative_contained
            };
            let computed_spawn_children =
                canonical.and_then(|owner| freeze_spawn_children(logic, owner));
            let computed_production_empty =
                building_data.is_none_or(|b| b.production_queue.is_empty());
            let computed_rider_change_empty =
                !containment.supports_authored_rider_change_normal_enter();
            let computed_damage_fx = obj
                .pending_transition_damage_fx
                .last()
                .and_then(|e| e.fx_name.as_deref());
            let computed_bone_fx = obj.bone_fx_damage.as_ref().and_then(|b| b.last_fx.as_deref());
            let computed_death_fx = obj.pending_death_fx.as_deref();
            let computed_float_yaw = float_update.map(|f| f.yaw).unwrap_or(0.0);
            let computed_float_pitch = float_update.map(|f| f.pitch).unwrap_or(0.0);
            let computed_float_enabled = float_update.is_some_and(|f| f.enabled);
            let computed_float_sink_since = obj.presentation_slow_death_began();
            let computed_float_sink_until = obj.presentation_removal_frame();
            let computed_topple_lean = obj.presentation_topple_lean_radians();
            let computed_decal_opacity = obj.presentation_terrain_decal_opacity();
            let computed_guard_target = obj.active_guard_target();
            let computed_remote_charge_planter = obj.remote_charge_planter();
            let computed_show_healing = obj.should_show_healing_icon(logic_frame_u64 as u32);
            let computed_healing_icon_type = if is_structure {
                1
            } else if is_vehicle {
                2
            } else {
                0
            };
            let computed_parachuting = obj.is_parachuting();
            let computed_parachute_open = obj.is_parachute_open();
            let computed_captured =
                obj.has_captured_model_condition() || obj.is_private_captured();
            let computed_prone = obj.prone_timer > 0.0;
            let computed_stride_speed = enhanced.then(|| obj.observed_stride_speed()).flatten();
            let computed_ai_state_ordinal = obj.ai_state().to_ordinal();
            let computed_path_len = obj.movement.path.len().min(u16::MAX as usize) as u16;
            let computed_path_index = obj
                .movement
                .path
                .cursor_ordinal(&obj.movement.path_cursor)
                .min(u16::MAX as usize) as u16;
            let computed_production_paused = building_data.is_some_and(|b| b.production_paused);
            let computed_rally_point = obj.rally_point_for_exit();
            let computed_guard_position = obj.active_guard_position();
            let computed_authored_warehouse_boxes = obj.warehouse_boxes();
            let computed_authored_carried_boxes = template
                .supply_truck_metadata
                .map(|_| obj.carried_supply_boxes());
            let computed_capture_power_ready = template
                .capture_power
                .special_power_type()
                .is_some_and(|power| logic.is_special_power_ready_for(obj.id, &power));
            let computed_hacker_disable_capable = template
                .hacker_disable_building
                .as_ref()
                .is_some_and(|metadata| metadata.is_hacker_command());
            let computed_hacker_disable_ready = logic.is_hacker_disable_building_ready(obj.id);
            let computed_ready_sp_name = ready_structure_special_power_module
                .map(|module| module.special_power_template.as_str());
            let computed_ready_sp_id = ready_structure_special_power_module
                .map(|module| module.special_power_template_id);
            let computed_defector_flash = obj
                .defection_helper
                .as_ref()
                .is_some_and(|d| d.flash_this_frame || d.final_white_flash);
            let computed_veterancy = PresentationVeterancy::from_host(obj.experience.level);
            let computed_pilot_source_owner = logic.pilot_promotion_source_owner(obj);
            let computed_pilot_target_owner =
                logic.pilot_promotion_target_owner(obj, ground_height);
            let computed_experience_points = obj.experience.current.max(0.0);
            let computed_moving =
                super::live_draw_source::moving_for_draw(obj, logic_frame, braced);
            let computed_attacking = obj.attacking_for_draw(braced);
            let computed_is_aiming_weapon = obj.status.is_aiming_weapon || braced;
            let computed_produced_at_helipad = obj.is_kind_of(KindOf::ProducedAtHelipad);
            let computed_hacking = logic.hacker_income.is_hacking(obj.id);
            let computed_unattackable = obj.is_kind_of(KindOf::Unattackable);
            let computed_reject_unmanned = obj.is_kind_of(KindOf::RejectUnmanned);
            let computed_is_force_attackable = obj.is_kind_of(KindOf::ForceAttackable);
            let computed_always_selectable = obj.is_kind_of(KindOf::AlwaysSelectable);
            let computed_effectively_stealthed = obj.is_effectively_stealthed();
            let computed_can_disguise_as_team = freeze_direct_can_disguise_as_team(obj);
            let computed_friendly_stealth_opacity = freeze_friendly_stealth_opacity(obj);
            let computed_friendly_stealth_opacity_max = obj.stealth_friendly_opacity_max();
            let computed_disabled = obj.is_disabled();
            let computed_weapon_set_player_upgrade = obj.test_weapon_condition(3);
            let computed_user_1 = (obj.model_condition_bits
                & (1u128 << crate::game_logic::host_enum_table_residual::user_1_model_bit()))
                != 0;
            let computed_user_2 = (obj.model_condition_bits
                & (1u128 << crate::game_logic::host_enum_table_residual::user_2_model_bit()))
                != 0;
            let computed_weapon_crate_upgrade = obj.weapon_crate_upgrade();
            let computed_enemy_near = obj.shows_enemy_near();
            let computed_armed = obj.armed_riders_upgrade_weapon_set
                || (!obj.occupants.is_empty() && obj.passengers_allowed_to_fire);
            let computed_weapon_set_carbomb = obj.test_weapon_condition(7);
            let computed_authors_carbomb = obj.authors_carbomb_weapon_set();
            let computed_disguise_transition_opacity = if obj.status.disguise_transition_frames > 0 {
                obj.status.disguise_transition_opacity
            } else {
                1.0
            };
            let computed_detection_range = obj.detector.range.max(0.0);
            let computed_continuous_fire_consecutive =
                obj.consecutive_shots_at_target.min(u16::MAX as u32) as u16;
            let computed_sp_cooldown = obj.special_power_cooldown.max(0.0);
            let computed_sp_cooldown_remaining = obj.special_power_cooldown_remaining.max(0.0);
            let computed_object_type = PresentationObjectType::from_host(obj.object_type);
            let computed_alt_turret_angle_deg = obj
                .alt_turret_ai
                .as_ref()
                .map_or(0.0, |alt| alt.turret_angle_deg);
            let computed_alt_turret_pitch_deg = obj
                .alt_turret_ai
                .as_ref()
                .map_or(0.0, |alt| alt.turret_pitch_deg);
            let computed_vision_spied_mask = obj.vision_spies.mask();
            let computed_overlord_bunker_capacity = redirected_capacity.unwrap_or(usize::MAX);
            let computed_contain_kind = containment.thing().template.contain_module.kind;
            let computed_contain_module_present =
                computed_contain_kind != crate::game_logic::ContainModuleKind::None;
            let computed_contain_admission = containment.normal_enter_admission();
            let computed_transport_slot_count = obj.transport_slot_count();
            let computed_is_faction_structure = obj.is_faction_structure();
            let computed_can_toggle_overcharge = template.supports_overcharge();
            let computed_anim_steer_turn = obj
                .animation_steering
                .as_ref()
                .map(|s| s.current_turn_anim as u8)
                .unwrap_or(0);
            let computed_is_mobile = obj.is_mobile();
            let computed_last_damage_source_host =
                obj.last_damage_source.map(|id| id.0).unwrap_or(0);
            let computed_camo_heat_vision_opacity =
                obj.pending_second_material_pass().unwrap_or(0.0);
            let computed_native_emp_update = {
                #[cfg(feature = "game_client")]
                { obj.has_native_emp_update() }
                #[cfg(not(feature = "game_client"))]
                { false }
            };
            let _ = computed_native_emp_update;
            let computed_construction_percent = auth_construction_percent.clamp(0.0, 1.0);
            let computed_authors_hijacked =
                template.authors_behavior_module("ConvertToHijackedVehicleCrateCollide");
            let computed_radar_active = obj.radar_extension.is_active();
            let computed_radar_extend_complete = obj.radar_extension.is_complete();
            let computed_poison_tinted = obj.is_poison_tinted();
            let computed_undetected_defector = obj.is_undetected_defector();
            let computed_gaining_subdual = obj.subdual_damage > 0.0;
            let computed_selection_radius = obj.selection_radius.max(5.0);
            let computed_health_box_width = obj.get_health_box_dimensions().1;
            let computed_kind_bits = obj.thing().template.kind_of.bits();
            let _ = computed_kind_bits;

            let can_reuse_prior = prior.is_some_and(|old| {
                if !computed_production_empty
                    || !computed_rider_change_empty
                    || !old.production_queue.is_empty()
                    || !old.rider_change_allowed_templates.is_empty()
                {
                    return false;
                }
                let old_data: &RenderableObjectData = old;
                // Quick reject on the fields that change most often for moving/fighting units.
                if old_data.id != obj.id
                    || old_data.position != computed_position
                    || old_data.position.is_negative_bitmask()
                        != computed_position.is_negative_bitmask()
                    || old_data.orientation.to_bits() != computed_orientation.to_bits()
                    || old_data.health_current != auth_health
                    || old_data.model_condition_bits != model_condition_bits
                    || old_data.velocity != obj.movement.velocity
                    || old_data.moving != computed_moving
                    || old_data.attacking != computed_attacking
                    || old_data.is_firing_weapon != obj.status.is_firing_weapon
                    || old_data.turret_angle_deg != obj.turret_ai.turret_angle_deg
                    || old_data.selected != computed_selected
                    || old_data.fow_visibility != fow_visibility
                    || old_data.weapon_ready_percent != computed_weapon_ready_percent
                    || old_data.local_lean != computed_local_lean
                {
                    return false;
                }
                let Some(prev_id) = old_data.draw_playback_identity.as_ref() else {
                    return false;
                };
                if prev_id != &draw_identity || prev_id.native_pose() != draw_identity.native_pose()
                {
                    return false;
                }
                // Exhaustive destructure guarantees compile-time coverage of every field.
                let RenderableObjectData {
                    receiving_draw_models,
                    draw_playback_identity: _,
                    #[cfg(feature = "game_client")]
                    native_emp_update,
                    id: _,
                    template_name,
                    has_flame_weapon,
                    beacon_caption,
                    is_beacon: old_is_beacon,
                    team,
                    owner_player_id,
                    team_color,
                    position: _,
                    orientation: _,
                    float_yaw,
                    float_pitch,
                    float_enabled,
                    float_sink_since,
                    float_sink_until,
                    topple_lean_radians,
                    topple_dir_x: old_topple_dir_x,
                    topple_dir_y: old_topple_dir_y,
                    local_lean: _,
                    shadows_enabled,
                    shadow_type_bits: old_shadow_type_bits,
                    shadow_size_x,
                    shadow_receiver,
                    terrain_decal_type,
                    terrain_decal_size,
                    terrain_decal_opacity,
                    move_destination,
                    target_location,
                    guard_target,
                    using_ability,
                    airborne_target,
                    producer_id,
                    remote_charge_planter,
                    show_healing,
                    healing_icon_type,
                    parachuting,
                    parachute_open,
                    object_weather,
                    object_time,
                    captured,
                    prone,
                    emoticon_name,
                    emoticon_frames_left,
                    is_surrendered,
                    formation_id,
                    formation_offset,
                    over_water,
                    cell_is_cliff,
                    cell_is_underwater,
                    move_max_speed,
                    velocity: _,
                    stride_from_speed,
                    stride_speed,
                    ai_state_ordinal,
                    attack_target,
                    path_waypoints,
                    path_len,
                    path_index,
                    occupant_count,
                    rappeller_count: old_rappeller_count,
                    production_queue: _,
                    production_paused,
                    rally_point,
                    guard_position,
                    garrisoned_units,
                    spawn_children,
                    stealth_garrison_occupant_count: old_stealth_garrison_count,
                    normal_enter_authoritative_occupant_count,
                    max_garrison,
                    power_provided,
                    power_consumed,
                    stored_supplies,
                    authored_warehouse_boxes,
                    authored_carried_boxes,
                    drawable_supply_boxes,
                    drawable_supply_max_boxes,
                    dock_kind,
                    capturable,
                    immune_to_capture,
                    capture_garrisonable,
                    authors_hijacked_vehicle_crate_collide,
                    capture_power,
                    capture_power_ready,
                    hacker_disable_building_capable,
                    hacker_disable_building_ready,
                    special_power_ready_template_name,
                    special_power_ready_template_id,
                    special_power_override_destination,
                    health_current: _,
                    health_max,
                    selected: _,
                    is_deployed,
                    selection_flash_remaining,
                    selection_flash_color,
                    destroyed,
                    idle_worker_removed,
                    model_condition_bits: _,
                    radar_active,
                    radar_extend_complete,
                    production_door_phase,
                    body_damage_state,
                    damage_fx_name,
                    bone_fx_name,
                    poison_tinted,
                    undetected_defector,
                    defector_flash,
                    death_fx_name,
                    death_type_name,
                    under_construction,
                    is_dozer_task_pending,
                    dozer_build_target,
                    construction_percent,
                    ocl_timer_seconds,
                    sold,
                    script_unsellable,
                    single_use_command_used,
                    unselectable,
                    selectable,
                    is_rebuild_hole,
                    rebuild_template_name,
                    rebuild_ready_frame,
                    rebuild_spawner_id,
                    rebuild_worker_id,
                    rebuild_reconstructing_id,
                    reconstructing,
                    veterancy,
                    pilot_promotion_source_owner,
                    pilot_promotion_target_owner,
                    experience_points,
                    moving: _,
                    attacking: _,
                    is_firing_weapon: _,
                    is_aiming_weapon,
                    produced_at_helipad,
                    disabled_emp,
                    disabled_paralyzed,
                    disabled_underpowered,
                    disabled_hacked,
                    disabled_unmanned,
                    disabled_held,
                    disabled_freefall,
                    disabled_default,
                    disabled_script_underpowered,
                    disabled_script_disabled,
                    hacking_packing_or_unpacking,
                    weapons_jammed,
                    masked,
                    unattackable,
                    reject_unmanned,
                    is_force_attackable,
                    always_selectable,
                    is_crate: old_is_crate,
                    is_salvage_crate: old_is_salvage_crate,
                    ignoring_stealth,
                    repulsor,
                    stealthed,
                    detected,
                    effectively_stealthed,
                    can_disguise_as_team,
                    friendly_stealth_opacity,
                    friendly_stealth_opacity_max,
                    disabled,
                    contained_by,
                    force_attack,
                    has_weapon,
                    weapon_range,
                    weapon_damage,
                    weapon_min_range,
                    weapon_reload_time,
                    weapon_ammo,
                    projectile_clip_statuses: old_clip_statuses,
                    ammo_pip_total: old_ammo_pip_total,
                    ammo_pip_full: old_ammo_pip_full,
                    weapon_ready_percent: _,
                    weapon_can_target_air,
                    weapon_can_target_ground,
                    weapon_projectile_speed,
                    armed_riders_upgrade_weapon_set,
                    weapon_set_player_upgrade,
                    second_life,
                    front_crushed,
                    back_crushed,
                    user_1,
                    user_2,
                    weapon_crate_upgrade,
                    armor_crate_upgrade,
                    enemy_near,
                    armed,
                    camo_stealth_look,
                    disguise_as_template,
                    disguise_as_team,
                    disguised,
                    disabled_subdued,
                    is_carbomb,
                    weapon_set_carbomb,
                    authors_carbomb_weapon_set,
                    bomb_type: old_bomb_type,
                    bomb_timer_seconds: old_bomb_timer_seconds,
                    hijacked,
                    disguise_transition_opacity,
                    detection_range,
                    detection_rate_frames,
                    innate_stealth,
                    weapon_bonus_frenzy_until_frame,
                    continuous_fire_consecutive,
                    continuous_fire_coast_until_frame,
                    battle_plan_sight_scalar_applied,
                    special_power_ready,
                    special_power_module_states: old_sp_states,
                    special_power_cooldown,
                    special_power_cooldown_remaining,
                    object_type,
                    applied_upgrades,
                    upgrade_cameo_names,
                    sub_object_visibility,
                    has_secondary_weapon,
                    secondary_weapon_range,
                    secondary_weapon_damage,
                    turret_angle_deg: _,
                    turret_pitch_deg,
                    alt_turret_angle_deg,
                    alt_turret_pitch_deg,
                    turret_idle_scanning,
                    weapon_bonus_enthusiastic,
                    weapon_bonus_subliminal,
                    weapon_bonus_horde,
                    weapon_bonus_nationalism,
                    weapon_bonus_frenzy,
                    weapon_bonus_frenzy_level,
                    weapon_bonus_battle_plan_bombardment,
                    weapon_bonus_battle_plan_hold_the_line,
                    weapon_bonus_battle_plan_search_and_destroy,
                    continuous_fire_level,
                    faerie_fire_until_frame,
                    ai_attitude,
                    camo_friendly_opacity,
                    vision_spied_mask,
                    vision_range,
                    shroud_clearing_range,
                    crusher_level,
                    crushable_level,
                    cheer_timer,
                    is_humvee_transport,
                    is_listening_outpost_transport,
                    is_troop_crawler_transport,
                    is_helix_transport,
                    is_battle_bus_transport,
                    is_technical_transport,
                    is_combat_cycle_transport,
                    combat_cycle_rider,
                    is_tunnel_network,
                    is_combat_chinook_transport,
                    max_transport,
                    overlord_bunker_capacity,
                    contain_module_present,
                    contain_module_kind,
                    contain_admission,
                    rider_change_allowed_templates: _,
                    contain_allow_allies_inside,
                    contain_allow_enemies_inside,
                    contain_allow_neutral_inside,
                    transport_slot_count,
                    is_faction_structure,
                    passengers_allowed_to_fire,
                    display_name,
                    demo_suicided_detonating,
                    turret_holding,
                    last_damage_source_host,
                    command_set_override,
                    command_set_name,
                    is_detector,
                    active_weapon_slot,
                    weapon_fire_status,
                    is_panicking,
                    moving_backwards,
                    overcharge_enabled,
                    can_toggle_overcharge,
                    shock_was_airborne,
                    shock_allow_bounce,
                    shock_grounded_once,
                    shock_stun_frames,
                    power_plant_rods_extended,
                    power_plant_rods_done_frame,
                    jet_slow_death_active,
                    anim_steer_turn,
                    show_health_bar,
                    guard_radius,
                    has_mine,
                    kind_of,
                    is_structure: old_is_structure,
                    is_unit: old_is_unit,
                    is_mobile,
                    safe_occlusion_frame,
                    can_produce,
                    building_type,
                    model_key,
                    draw_models: old_draw_models,
                    mesh_scale: old_mesh_scale,
                    selection_radius,
                    pick_box_half_extents,
                    health_box_width,
                    health_box_z_offset: old_health_box_z_offset,
                    max_height_above_position,
                    drawable_hidden,
                    engine_bridged,
                    fow_visibility: _,
                    drawable_shroud: old_drawable_shroud,
                    ground_height: old_ground_height,
                    ground_height_from_terrain: old_ground_height_from_terrain,
                    #[cfg(feature = "game_client")]
                    surface_contact,
                    drawable_fade_mode,
                    drawable_fade_start_frame,
                    drawable_fade_frames,
                    gaining_subdual,
                    drawable_explicit_opacity,
                    camo_heat_vision_opacity,
                } = old_data;

                let base_eq = template_name.as_str() == obj.template_name.as_str()
                    && *has_flame_weapon == computed_has_flame_weapon
                    && beacon_caption.as_deref() == computed_beacon_caption
                    && *old_is_beacon == is_beacon
                    && *team == garrison_apparent_team
                    && *owner_player_id == obj.owner_player_id
                    && *team_color == computed_team_color
                    && *float_yaw == computed_float_yaw
                    && *float_pitch == computed_float_pitch
                    && *float_enabled == computed_float_enabled
                    && *float_sink_since == computed_float_sink_since
                    && *float_sink_until == computed_float_sink_until
                    && *topple_lean_radians == computed_topple_lean
                    && *old_topple_dir_x == topple_dir_x
                    && *old_topple_dir_y == topple_dir_y
                    && *shadows_enabled == computed_shadows_enabled
                    && *old_shadow_type_bits == shadow_type_bits
                    && *shadow_size_x == template.shadow_size_x
                    && *shadow_receiver == computed_shadow_receiver
                    && *terrain_decal_type == obj.terrain_decal.decal_type
                    && *terrain_decal_size == obj.terrain_decal.size
                    && *terrain_decal_opacity == computed_decal_opacity
                    && *move_destination == auth_dest
                    && *target_location == obj.target_location
                    && *guard_target == computed_guard_target
                    && *using_ability == obj.status.using_ability
                    && *airborne_target == obj.status.airborne_target
                    && *producer_id == obj.producer_id
                    && *remote_charge_planter == computed_remote_charge_planter
                    && *show_healing == computed_show_healing
                    && *healing_icon_type == computed_healing_icon_type
                    && *parachuting == computed_parachuting
                    && *parachute_open == computed_parachute_open
                    && *object_weather == obj.object_weather
                    && *object_time == obj.object_time
                    && *captured == computed_captured
                    && *prone == computed_prone
                    && emoticon_name.as_str() == obj.emoticon_name.as_str()
                    && *emoticon_frames_left == obj.emoticon_frames_left
                    && *is_surrendered == obj.is_surrendered
                    && *formation_id == obj.formation_id
                    && *formation_offset == obj.formation_offset
                    && *over_water == obj.over_water
                    && *cell_is_cliff == obj.cell_is_cliff
                    && *cell_is_underwater == obj.cell_is_underwater
                    && *move_max_speed == obj.movement.max_speed
                    && *stride_from_speed == enhanced
                    && *stride_speed == computed_stride_speed
                    && *ai_state_ordinal == computed_ai_state_ordinal
                    && *attack_target == auth_target
                    && *path_len == computed_path_len
                    && *path_index == computed_path_index
                    && *occupant_count == computed_occupant_count
                    && *old_rappeller_count == rappeller_count
                    && *production_paused == computed_production_paused
                    && *rally_point == computed_rally_point
                    && *guard_position == computed_guard_position
                    && garrisoned_units.as_slice() == computed_garrison_slice
                    && *spawn_children == computed_spawn_children
                    && *old_stealth_garrison_count == stealth_garrison_occupant_count
                    && *normal_enter_authoritative_occupant_count
                        == Some(authoritative_contained_count)
                    && *max_garrison == computed_max_garrison
                    && *power_provided == obj.power_provided
                    && *power_consumed == obj.power_consumed
                    && *stored_supplies == obj.stored_resources.supplies
                    && *authored_warehouse_boxes == computed_authored_warehouse_boxes
                    && *authored_carried_boxes == computed_authored_carried_boxes
                    && *drawable_supply_boxes == obj.drawable_supply_boxes
                    && *drawable_supply_max_boxes == obj.drawable_supply_max_boxes
                    && *dock_kind == template.dock_kind
                    && *capturable == template.capturable
                    && *immune_to_capture == template.immune_to_capture
                    && *capture_garrisonable == template.garrison_contain_max.is_some()
                    && *authors_hijacked_vehicle_crate_collide == computed_authors_hijacked
                    && *capture_power == template.capture_power
                    && *capture_power_ready == computed_capture_power_ready
                    && *hacker_disable_building_capable == computed_hacker_disable_capable
                    && *hacker_disable_building_ready == computed_hacker_disable_ready
                    && special_power_ready_template_name.as_deref() == computed_ready_sp_name
                    && *special_power_ready_template_id == computed_ready_sp_id
                    && *special_power_override_destination == obj.special_power_override_destination
                    && *health_max == obj.health.maximum
                    && *is_deployed == obj.status.deployed
                    && *selection_flash_remaining == obj.selection_flash.remaining
                    && *selection_flash_color == obj.selection_flash.color
                    && *destroyed == destroyed_for_mesh
                    && *idle_worker_removed == obj.status.idle_worker_removed
                    && *radar_active == computed_radar_active
                    && *radar_extend_complete == computed_radar_extend_complete
                    && *production_door_phase == obj.production_doors.phases[0]
                    && *body_damage_state == body_ord
                    && damage_fx_name.as_deref() == computed_damage_fx
                    && bone_fx_name.as_deref() == computed_bone_fx
                    && *poison_tinted == computed_poison_tinted
                    && *undetected_defector == computed_undetected_defector
                    && *defector_flash == computed_defector_flash
                    && death_fx_name.as_deref() == computed_death_fx
                    && death_type_name.as_str() == computed_death_type_name
                    && *under_construction == auth_under_construction
                    && *is_dozer_task_pending == obj.dozer_tasks.requests[0].target.is_some()
                    && *dozer_build_target == obj.dozer_tasks.requests[0].target
                    && *construction_percent == computed_construction_percent
                    && *ocl_timer_seconds == computed_ocl_timer_seconds
                    && *sold == obj.status.sold
                    && *script_unsellable == obj.core.script_unsellable
                    && *single_use_command_used == obj.core.single_use_command_used
                    && *unselectable == obj.status.unselectable
                    && *selectable == obj.core.selectable
                    && *is_rebuild_hole == obj.rebuild_hole.present
                    && rebuild_template_name.as_str()
                        == obj.rebuild_hole.template_name.as_deref().unwrap_or("")
                    && *rebuild_ready_frame == obj.rebuild_hole.ready_frame
                    && *rebuild_spawner_id == obj.rebuild_hole.spawner_id
                    && *rebuild_worker_id == obj.rebuild_hole.worker_id
                    && *rebuild_reconstructing_id == obj.rebuild_hole.reconstructing_id
                    && *reconstructing == obj.status.reconstructing
                    && *veterancy == computed_veterancy
                    && *pilot_promotion_source_owner == computed_pilot_source_owner
                    && *pilot_promotion_target_owner == computed_pilot_target_owner
                    && *experience_points == computed_experience_points
                    && *is_aiming_weapon == computed_is_aiming_weapon
                    && *produced_at_helipad == computed_produced_at_helipad
                    && *disabled_emp == obj.status.disabled_emp
                    && *disabled_paralyzed == obj.status.disabled_paralyzed
                    && *disabled_underpowered == obj.status.disabled_underpowered
                    && *disabled_hacked == obj.status.disabled_hacked
                    && *disabled_unmanned == obj.status.disabled_unmanned
                    && *disabled_held == obj.status.disabled_held
                    && *disabled_freefall == obj.status.disabled_freefall
                    && *disabled_default == obj.status.disabled_default
                    && *disabled_script_underpowered == obj.status.disabled_script_underpowered
                    && *disabled_script_disabled == obj.status.disabled_script_disabled
                    && *hacking_packing_or_unpacking == computed_hacking
                    && *weapons_jammed == obj.status.weapons_jammed
                    && *masked == obj.status.masked
                    && *unattackable == computed_unattackable
                    && *reject_unmanned == computed_reject_unmanned
                    && *is_force_attackable == computed_is_force_attackable
                    && *always_selectable == computed_always_selectable
                    && *old_is_crate == is_crate
                    && *old_is_salvage_crate == is_salvage_crate
                    && *ignoring_stealth == obj.status.ignoring_stealth
                    && *repulsor == obj.status.repulsor
                    && *stealthed == obj.status.stealthed
                    && *detected == obj.status.detected
                    && *effectively_stealthed == computed_effectively_stealthed
                    && *can_disguise_as_team == computed_can_disguise_as_team
                    && *friendly_stealth_opacity == computed_friendly_stealth_opacity
                    && *friendly_stealth_opacity_max == computed_friendly_stealth_opacity_max
                    && *disabled == computed_disabled
                    && *contained_by == obj.contained_by
                    && *force_attack == obj.force_attack
                    && *has_weapon == weapon.is_some()
                    && *weapon_range == weapon.map(|w| w.range).unwrap_or(0.0)
                    && *weapon_damage == weapon.map(|w| w.damage).unwrap_or(0.0)
                    && *weapon_min_range == weapon.map(|w| w.min_range).unwrap_or(0.0)
                    && *weapon_reload_time == weapon.map(|w| w.reload_time).unwrap_or(0.0)
                    && *weapon_ammo == computed_weapon_ammo
                    && *old_clip_statuses == projectile_clip_statuses
                    && *old_ammo_pip_total == ammo_pip_total
                    && *old_ammo_pip_full == ammo_pip_full
                    && *weapon_can_target_air == weapon.map(|w| w.can_target_air).unwrap_or(false)
                    && *weapon_can_target_ground
                        == weapon.map(|w| w.can_target_ground).unwrap_or(true)
                    && *weapon_projectile_speed
                        == weapon.map(|w| w.projectile_speed).unwrap_or(0.0)
                    && *armed_riders_upgrade_weapon_set == obj.armed_riders_upgrade_weapon_set
                    && *weapon_set_player_upgrade == computed_weapon_set_player_upgrade
                    && *second_life == obj.armor_set_second_life
                    && *front_crushed == obj.front_crushed
                    && *back_crushed == obj.back_crushed
                    && *user_1 == computed_user_1
                    && *user_2 == computed_user_2
                    && *weapon_crate_upgrade == computed_weapon_crate_upgrade
                    && *armor_crate_upgrade == obj.armor_crate_upgrade
                    && *enemy_near == computed_enemy_near
                    && *armed == computed_armed
                    && *camo_stealth_look == obj.camo_stealth_look
                    && disguise_as_template.as_deref() == obj.disguise_as_template.as_deref()
                    && *disguise_as_team == obj.disguise_as_team
                    && *disguised == obj.status.disguised
                    && *disabled_subdued == obj.status.disabled_subdued
                    && *is_carbomb == obj.status.is_carbomb
                    && *weapon_set_carbomb == computed_weapon_set_carbomb
                    && *authors_carbomb_weapon_set == computed_authors_carbomb
                    && *old_bomb_type == bomb_type
                    && *old_bomb_timer_seconds == bomb_timer_seconds
                    && *hijacked == obj.status.hijacked
                    && *disguise_transition_opacity == computed_disguise_transition_opacity
                    && *detection_range == computed_detection_range
                    && *detection_rate_frames == obj.detector.rate_frames
                    && *innate_stealth == obj.innate_stealth
                    && *weapon_bonus_frenzy_until_frame == obj.weapon_bonus_frenzy_until_frame
                    && *continuous_fire_consecutive == computed_continuous_fire_consecutive
                    && *continuous_fire_coast_until_frame == obj.continuous_fire_coast_until_frame
                    && *battle_plan_sight_scalar_applied == obj.battle_plan_sight_scalar_applied
                    && *special_power_ready == obj.special_power_ready
                    && std::sync::Arc::ptr_eq(old_sp_states, &special_power_module_states)
                    && *special_power_cooldown == computed_sp_cooldown
                    && *special_power_cooldown_remaining == computed_sp_cooldown_remaining
                    && *object_type == computed_object_type
                    && (std::sync::Arc::ptr_eq(upgrade_cameo_names, &template.upgrade_cameo_names)
                        || *upgrade_cameo_names.as_ref() == *template.upgrade_cameo_names)
                    && *sub_object_visibility == obj.sub_object_visibility
                    && *has_secondary_weapon == secondary_weapon.is_some()
                    && *secondary_weapon_range == secondary_weapon.map(|w| w.range).unwrap_or(0.0)
                    && *secondary_weapon_damage
                        == secondary_weapon.map(|w| w.damage).unwrap_or(0.0)
                    && *turret_pitch_deg == obj.turret_ai.turret_pitch_deg
                    && *alt_turret_angle_deg == computed_alt_turret_angle_deg
                    && *alt_turret_pitch_deg == computed_alt_turret_pitch_deg
                    && *turret_idle_scanning == obj.turret_ai.turret_idle_scanning
                    && *weapon_bonus_enthusiastic == obj.weapon_bonus_enthusiastic
                    && *weapon_bonus_subliminal == obj.weapon_bonus_subliminal
                    && *weapon_bonus_horde == obj.weapon_bonus_horde
                    && *weapon_bonus_nationalism == obj.weapon_bonus_nationalism
                    && *weapon_bonus_frenzy == obj.weapon_bonus_frenzy
                    && *weapon_bonus_frenzy_level == obj.weapon_bonus_frenzy_level
                    && *weapon_bonus_battle_plan_bombardment
                        == obj.weapon_bonus_battle_plan_bombardment
                    && *weapon_bonus_battle_plan_hold_the_line
                        == obj.weapon_bonus_battle_plan_hold_the_line
                    && *weapon_bonus_battle_plan_search_and_destroy
                        == obj.weapon_bonus_battle_plan_search_and_destroy
                    && *continuous_fire_level == obj.continuous_fire_level
                    && *faerie_fire_until_frame == obj.faerie_fire_until_frame
                    && *ai_attitude == obj.ai_attitude
                    && *camo_friendly_opacity == obj.camo_friendly_opacity
                    && *vision_spied_mask == computed_vision_spied_mask
                    && *vision_range == obj.vision_range
                    && *shroud_clearing_range == obj.shroud_clearing_range
                    && *crusher_level == obj.crusher_level
                    && *crushable_level == obj.crushable_level
                    && *cheer_timer == obj.cheer_timer
                    && *is_humvee_transport == obj.is_humvee_transport
                    && *is_listening_outpost_transport == obj.is_listening_outpost_transport
                    && *is_troop_crawler_transport == obj.is_troop_crawler_transport
                    && *is_helix_transport == obj.is_helix_transport
                    && *is_battle_bus_transport == obj.is_battle_bus_transport
                    && *is_technical_transport == obj.is_technical_transport
                    && *is_combat_cycle_transport == obj.is_combat_cycle_transport
                    && *combat_cycle_rider == obj.combat_cycle_rider
                    && *is_tunnel_network == obj.is_tunnel_network
                    && *is_combat_chinook_transport == obj.is_combat_chinook_transport
                    && *max_transport == obj.max_transport
                    && *overlord_bunker_capacity == computed_overlord_bunker_capacity
                    && *contain_module_present == computed_contain_module_present
                    && *contain_module_kind == computed_contain_kind
                    && *contain_admission == computed_contain_admission
                    && *contain_allow_allies_inside
                        == containment.thing().template.contain_module.allow_allies_inside
                    && *contain_allow_enemies_inside
                        == containment.thing().template.contain_module.allow_enemies_inside
                    && *contain_allow_neutral_inside
                        == containment.thing().template.contain_module.allow_neutral_inside
                    && *transport_slot_count == computed_transport_slot_count
                    && *is_faction_structure == computed_is_faction_structure
                    && *passengers_allowed_to_fire == containment.passengers_allowed_to_fire
                    && display_name.as_str() == obj.name.as_str()
                    && *demo_suicided_detonating == obj.demo_suicided_detonating
                    && *turret_holding == obj.turret_ai.turret_holding
                    && *last_damage_source_host == computed_last_damage_source_host
                    && command_set_override.as_str() == command_set_override_ref
                    && command_set_name.as_str() == command_set_name_ref
                    && *is_detector == obj.detector.enabled
                    && *active_weapon_slot == obj.active_weapon_slot
                    && *weapon_fire_status == obj.weapon_fire_status as u8
                    && *is_panicking == obj.is_panicking
                    && *moving_backwards == obj.moving_backwards
                    && *overcharge_enabled == obj.overcharge_enabled
                    && *can_toggle_overcharge == computed_can_toggle_overcharge
                    && *shock_was_airborne == obj.shock.was_airborne
                    && *shock_allow_bounce == obj.shock.allow_bounce
                    && *shock_grounded_once == obj.shock.grounded_once
                    && *shock_stun_frames == obj.shock.stun_frames
                    && *power_plant_rods_extended == power_plant_rods.extended
                    && *power_plant_rods_done_frame == power_plant_rods.done_frame
                    && *jet_slow_death_active == obj.jet_slow_death.is_some()
                    && *anim_steer_turn == computed_anim_steer_turn
                    && *show_health_bar == obj.show_health_bar
                    && *guard_radius == obj.guard_radius
                    && *has_mine == obj.mine_data.is_some()
                    && *old_is_structure == is_structure
                    && *old_is_unit == is_unit
                    && *is_mobile == computed_is_mobile
                    && *safe_occlusion_frame == obj.safe_occlusion_frame
                    && *can_produce == computed_can_produce
                    && *building_type == computed_building_type
                    && model_key.as_deref() == computed_model_key_ref
                    && *old_draw_models == draw_models
                    && *old_mesh_scale == mesh_scale
                    && *selection_radius == computed_selection_radius
                    && *pick_box_half_extents == computed_pick_box_half_extents
                    && *health_box_width == computed_health_box_width
                    && *old_health_box_z_offset == health_box_z_offset
                    && *max_height_above_position == computed_max_height_above_position
                    && *drawable_hidden == obj.drawable_hidden
                    && !*engine_bridged
                    && *old_drawable_shroud == drawable_shroud
                    && *old_ground_height == ground_height
                    && *old_ground_height_from_terrain == ground_height_from_terrain
                    && *drawable_fade_mode == obj.drawable_fade_mode
                    && *drawable_fade_start_frame == obj.drawable_fade_start_frame
                    && *drawable_fade_frames == obj.drawable_fade_frames
                    && *gaining_subdual == computed_gaining_subdual
                    && *drawable_explicit_opacity == computed_explicit_opacity
                    && *camo_heat_vision_opacity == computed_camo_heat_vision_opacity
                    && *receiving_draw_models == computed_receiving_draw_models;

                if !base_eq {
                    return false;
                }
                #[cfg(feature = "game_client")]
                if *native_emp_update != obj.has_native_emp_update()
                    || *surface_contact != computed_surface_contact
                {
                    return false;
                }
                // Check kinds, upgrades, and path without allocating.
                let kinds_eq = obj.thing().template.kind_of.presentation_order().eq(kind_of.iter().copied());
                kinds_eq
                    && super::kind_facts::SnapshotLists::upgrades_match(
                        &obj.applied_upgrades,
                        applied_upgrades,
                    )
                    && super::kind_facts::SnapshotLists::path_matches(
                        path_waypoints,
                        obj.movement.path.iter().copied(),
                    )
            });

            let renderable = if can_reuse_prior {
                let old = prior.expect("prior checked above");
                lists.retain_path_row(objects.len(), &old.path_waypoints);
                let reused = RenderableObject::reuse_unchanged(old);
                if obj.drawable_hidden {
                    objects.push(reused);
                    continue;
                }
                reused
            } else {
                let command_set_override = command_set_override_ref.to_owned();
                let command_set_name = if !command_set_override.is_empty() {
                    command_set_override.clone()
                } else {
                    command_set_name_ref.to_owned()
                };
                let model_key = computed_model_key_ref.map(str::to_owned);
                let mut renderable = RenderableObjectData {
                    receiving_draw_models: computed_receiving_draw_models,
                    draw_playback_identity: Some(draw_identity),
                    #[cfg(feature = "game_client")]
                    native_emp_update: obj.has_native_emp_update(),
                    id: obj.id,
                    template_name: obj.template_name.clone(),
                    has_flame_weapon: computed_has_flame_weapon,
                    beacon_caption: computed_beacon_caption.map(str::to_owned),
                    is_beacon,
                    team: garrison_apparent_team,
                    owner_player_id: obj.owner_player_id,
                    team_color: computed_team_color,
                    position: computed_position,
                    orientation: computed_orientation,
                    float_yaw: computed_float_yaw,
                    float_pitch: computed_float_pitch,
                    float_enabled: computed_float_enabled,
                    float_sink_since: computed_float_sink_since,
                    float_sink_until: computed_float_sink_until,
                    topple_lean_radians: computed_topple_lean,
                    topple_dir_x,
                    local_lean: computed_local_lean,
                    topple_dir_y,
                    shadows_enabled: computed_shadows_enabled,
                    shadow_type_bits,
                    shadow_size_x: template.shadow_size_x,
                    shadow_receiver: computed_shadow_receiver,
                    terrain_decal_type: obj.terrain_decal.decal_type,
                    terrain_decal_size: obj.terrain_decal.size,
                    terrain_decal_opacity: computed_decal_opacity,
                    move_destination: auth_dest,
                    target_location: obj.target_location,
                    guard_target: computed_guard_target,
                    using_ability: obj.status.using_ability,
                    airborne_target: obj.status.airborne_target,
                    producer_id: obj.producer_id,
                    remote_charge_planter: computed_remote_charge_planter,
                    show_healing: computed_show_healing,
                    healing_icon_type: computed_healing_icon_type,
                    parachuting: computed_parachuting,
                    parachute_open: computed_parachute_open,
                    object_weather: obj.object_weather,
                    object_time: obj.object_time,
                    captured: computed_captured,
                    prone: computed_prone,
                    emoticon_name: obj.emoticon_name.clone(),
                    emoticon_frames_left: obj.emoticon_frames_left,
                    is_surrendered: obj.is_surrendered,
                    formation_id: obj.formation_id,
                    formation_offset: obj.formation_offset,
                    over_water: obj.over_water,
                    cell_is_cliff: obj.cell_is_cliff,
                    cell_is_underwater: obj.cell_is_underwater,
                    move_max_speed: obj.movement.max_speed,
                    velocity: obj.movement.velocity,
                    stride_from_speed: enhanced,
                    stride_speed: computed_stride_speed,
                    ai_state_ordinal: computed_ai_state_ordinal,
                    attack_target: auth_target,
                    path_waypoints: lists.path(objects.len(), obj.movement.path.iter().copied()),
                    path_len: computed_path_len,
                    path_index: computed_path_index,
                    occupant_count: computed_occupant_count,
                    rappeller_count,
                    production_queue: building_data
                        .map(|b| {
                            b.production_queue
                                .iter()
                                .map(PresentationProductionItem::from_host_item)
                                .collect()
                        })
                        .unwrap_or_default(),
                    production_paused: computed_production_paused,
                    rally_point: computed_rally_point,
                    guard_position: computed_guard_position,
                    garrisoned_units: if garrison_hide_from_local {
                        Vec::new()
                    } else {
                        if !shared_containment {
                            authoritative_contained.truncate(32);
                        }
                        authoritative_contained
                    },
                    spawn_children: computed_spawn_children,
                    normal_enter_authoritative_occupant_count: Some(authoritative_contained_count),
                    stealth_garrison_occupant_count,
                    max_garrison: computed_max_garrison,
                    power_provided: obj.power_provided,
                    power_consumed: obj.power_consumed,
                    stored_supplies: obj.stored_resources.supplies,
                    authored_warehouse_boxes: computed_authored_warehouse_boxes,
                    authored_carried_boxes: computed_authored_carried_boxes,
                    drawable_supply_boxes: obj.drawable_supply_boxes,
                    drawable_supply_max_boxes: obj.drawable_supply_max_boxes,
                    dock_kind: template.dock_kind,
                    capturable: template.capturable,
                    immune_to_capture: template.immune_to_capture,
                    capture_garrisonable: template.garrison_contain_max.is_some(),
                    authors_hijacked_vehicle_crate_collide: computed_authors_hijacked,
                    capture_power: template.capture_power,
                    capture_power_ready: computed_capture_power_ready,
                    hacker_disable_building_capable: computed_hacker_disable_capable,
                    hacker_disable_building_ready: computed_hacker_disable_ready,
                    special_power_ready_template_name: computed_ready_sp_name.map(str::to_owned),
                    special_power_ready_template_id: computed_ready_sp_id,
                    special_power_override_destination: obj.special_power_override_destination,
                    health_current: auth_health,
                    health_max: obj.health.maximum,
                    selected: computed_selected,
                    is_deployed: obj.status.deployed,
                    selection_flash_remaining: obj.selection_flash.remaining,
                    selection_flash_color: obj.selection_flash.color,
                    destroyed: destroyed_for_mesh,
                    idle_worker_removed: obj.status.idle_worker_removed,
                    model_condition_bits,
                    radar_active: computed_radar_active,
                    radar_extend_complete: computed_radar_extend_complete,
                    production_door_phase: obj.production_doors.phases[0],
                    body_damage_state: body_ord,
                    damage_fx_name: computed_damage_fx.map(str::to_owned),
                    bone_fx_name: computed_bone_fx.map(str::to_owned),
                    poison_tinted: computed_poison_tinted,
                    undetected_defector: computed_undetected_defector,
                    defector_flash: computed_defector_flash,
                    death_fx_name: computed_death_fx.map(str::to_owned),
                    death_type_name: computed_death_type_name.to_owned(),
                    under_construction: auth_under_construction,
                    is_dozer_task_pending: obj.dozer_tasks.requests[0].target.is_some(),
                    dozer_build_target: obj.dozer_tasks.requests[0].target,
                    construction_percent: computed_construction_percent,
                    ocl_timer_seconds: computed_ocl_timer_seconds,
                    sold: obj.status.sold,
                    script_unsellable: obj.core.script_unsellable,
                    single_use_command_used: obj.core.single_use_command_used,
                    unselectable: obj.status.unselectable,
                    selectable: obj.core.selectable,
                    is_rebuild_hole: obj.rebuild_hole.present,
                    rebuild_template_name: obj.rebuild_hole.template_name.clone().unwrap_or_default(),
                    rebuild_ready_frame: obj.rebuild_hole.ready_frame,
                    rebuild_spawner_id: obj.rebuild_hole.spawner_id,
                    rebuild_worker_id: obj.rebuild_hole.worker_id,
                    rebuild_reconstructing_id: obj.rebuild_hole.reconstructing_id,
                    reconstructing: obj.status.reconstructing,
                    veterancy: computed_veterancy,
                    pilot_promotion_source_owner: computed_pilot_source_owner,
                    pilot_promotion_target_owner: computed_pilot_target_owner,
                    experience_points: computed_experience_points,
                    moving: computed_moving,
                    attacking: computed_attacking,
                    is_firing_weapon: obj.status.is_firing_weapon,
                    is_aiming_weapon: computed_is_aiming_weapon,
                    produced_at_helipad: computed_produced_at_helipad,
                    disabled_emp: obj.status.disabled_emp,
                    disabled_paralyzed: obj.status.disabled_paralyzed,
                    disabled_underpowered: obj.status.disabled_underpowered,
                    disabled_hacked: obj.status.disabled_hacked,
                    disabled_unmanned: obj.status.disabled_unmanned,
                    disabled_held: obj.status.disabled_held,
                    disabled_freefall: obj.status.disabled_freefall,
                    disabled_default: obj.status.disabled_default,
                    disabled_script_underpowered: obj.status.disabled_script_underpowered,
                    disabled_script_disabled: obj.status.disabled_script_disabled,
                    hacking_packing_or_unpacking: computed_hacking,
                    weapons_jammed: obj.status.weapons_jammed,
                    masked: obj.status.masked,
                    unattackable: computed_unattackable,
                    reject_unmanned: computed_reject_unmanned,
                    is_force_attackable: computed_is_force_attackable,
                    always_selectable: computed_always_selectable,
                    is_crate,
                    is_salvage_crate,
                    ignoring_stealth: obj.status.ignoring_stealth,
                    repulsor: obj.status.repulsor,
                    stealthed: obj.status.stealthed,
                    detected: obj.status.detected,
                    effectively_stealthed: computed_effectively_stealthed,
                    can_disguise_as_team: computed_can_disguise_as_team,
                    friendly_stealth_opacity: computed_friendly_stealth_opacity,
                    friendly_stealth_opacity_max: computed_friendly_stealth_opacity_max,
                    disabled: computed_disabled,
                    contained_by: obj.contained_by,
                    force_attack: obj.force_attack,
                    has_weapon: weapon.is_some(),
                    weapon_range: weapon.map(|w| w.range).unwrap_or(0.0),
                    weapon_damage: weapon.map(|w| w.damage).unwrap_or(0.0),
                    weapon_min_range: weapon.map(|w| w.min_range).unwrap_or(0.0),
                    weapon_reload_time: weapon.map(|w| w.reload_time).unwrap_or(0.0),
                    weapon_ammo: computed_weapon_ammo,
                    projectile_clip_statuses,
                    ammo_pip_total,
                    ammo_pip_full,
                    weapon_ready_percent: computed_weapon_ready_percent,
                    weapon_can_target_air: weapon.map(|w| w.can_target_air).unwrap_or(false),
                    weapon_can_target_ground: weapon.map(|w| w.can_target_ground).unwrap_or(true),
                    weapon_projectile_speed: weapon.map(|w| w.projectile_speed).unwrap_or(0.0),
                    armed_riders_upgrade_weapon_set: obj.armed_riders_upgrade_weapon_set,
                    weapon_set_player_upgrade: computed_weapon_set_player_upgrade,
                    second_life: obj.armor_set_second_life,
                    front_crushed: obj.front_crushed,
                    back_crushed: obj.back_crushed,
                    user_1: computed_user_1,
                    user_2: computed_user_2,
                    weapon_crate_upgrade: computed_weapon_crate_upgrade,
                    armor_crate_upgrade: obj.armor_crate_upgrade,
                    enemy_near: computed_enemy_near,
                    armed: computed_armed,
                    camo_stealth_look: obj.camo_stealth_look,
                    disguise_as_template: obj.disguise_as_template.clone(),
                    disguise_as_team: obj.disguise_as_team,
                    disguised: obj.status.disguised,
                    disabled_subdued: obj.status.disabled_subdued,
                    is_carbomb: obj.status.is_carbomb,
                    weapon_set_carbomb: computed_weapon_set_carbomb,
                    authors_carbomb_weapon_set: computed_authors_carbomb,
                    bomb_type,
                    bomb_timer_seconds,
                    hijacked: obj.status.hijacked,
                    disguise_transition_opacity: computed_disguise_transition_opacity,
                    detection_range: computed_detection_range,
                    detection_rate_frames: obj.detector.rate_frames,
                    innate_stealth: obj.innate_stealth,
                    weapon_bonus_frenzy_until_frame: obj.weapon_bonus_frenzy_until_frame,
                    continuous_fire_consecutive: computed_continuous_fire_consecutive,
                    continuous_fire_coast_until_frame: obj.continuous_fire_coast_until_frame,
                    battle_plan_sight_scalar_applied: obj.battle_plan_sight_scalar_applied,
                    special_power_ready: obj.special_power_ready,
                    special_power_module_states,
                    special_power_cooldown: computed_sp_cooldown,
                    special_power_cooldown_remaining: computed_sp_cooldown_remaining,
                    object_type: computed_object_type,
                    applied_upgrades: lists.upgrades(
                        &obj.applied_upgrades,
                        prior.map(|row| &row.applied_upgrades),
                    ),
                    sub_object_visibility: obj.sub_object_visibility.clone(),
                    upgrade_cameo_names: template.upgrade_cameo_names.clone(),
                    has_secondary_weapon: secondary_weapon.is_some(),
                    secondary_weapon_range: secondary_weapon.map(|w| w.range).unwrap_or(0.0),
                    secondary_weapon_damage: secondary_weapon.map(|w| w.damage).unwrap_or(0.0),
                    turret_angle_deg: obj.turret_ai.turret_angle_deg,
                    turret_pitch_deg: obj.turret_ai.turret_pitch_deg,
                    alt_turret_angle_deg: computed_alt_turret_angle_deg,
                    alt_turret_pitch_deg: computed_alt_turret_pitch_deg,
                    turret_idle_scanning: obj.turret_ai.turret_idle_scanning,
                    weapon_bonus_enthusiastic: obj.weapon_bonus_enthusiastic,
                    weapon_bonus_subliminal: obj.weapon_bonus_subliminal,
                    weapon_bonus_horde: obj.weapon_bonus_horde,
                    weapon_bonus_nationalism: obj.weapon_bonus_nationalism,
                    weapon_bonus_frenzy: obj.weapon_bonus_frenzy,
                    weapon_bonus_frenzy_level: obj.weapon_bonus_frenzy_level,
                    weapon_bonus_battle_plan_bombardment: obj.weapon_bonus_battle_plan_bombardment,
                    weapon_bonus_battle_plan_hold_the_line: obj.weapon_bonus_battle_plan_hold_the_line,
                    weapon_bonus_battle_plan_search_and_destroy: obj
                        .weapon_bonus_battle_plan_search_and_destroy,
                    continuous_fire_level: obj.continuous_fire_level,
                    faerie_fire_until_frame: obj.faerie_fire_until_frame,
                    ai_attitude: obj.ai_attitude,
                    camo_friendly_opacity: obj.camo_friendly_opacity,
                    vision_spied_mask: computed_vision_spied_mask,
                    vision_range: obj.vision_range,
                    shroud_clearing_range: obj.shroud_clearing_range,
                    crusher_level: obj.crusher_level,
                    crushable_level: obj.crushable_level,
                    cheer_timer: obj.cheer_timer,
                    is_humvee_transport: obj.is_humvee_transport,
                    is_listening_outpost_transport: obj.is_listening_outpost_transport,
                    is_troop_crawler_transport: obj.is_troop_crawler_transport,
                    is_helix_transport: obj.is_helix_transport,
                    is_battle_bus_transport: obj.is_battle_bus_transport,
                    is_technical_transport: obj.is_technical_transport,
                    is_combat_cycle_transport: obj.is_combat_cycle_transport,
                    combat_cycle_rider: obj.combat_cycle_rider,
                    is_tunnel_network: obj.is_tunnel_network,
                    is_combat_chinook_transport: obj.is_combat_chinook_transport,
                    max_transport: obj.max_transport,
                    overlord_bunker_capacity: computed_overlord_bunker_capacity,
                    contain_module_present: computed_contain_module_present,
                    contain_module_kind: computed_contain_kind,
                    contain_admission: computed_contain_admission,
                    rider_change_allowed_templates: rider_change_rosters
                        .allowed_templates(logic, containment),
                    contain_allow_allies_inside: containment
                        .thing()
                        .template
                        .contain_module
                        .allow_allies_inside,
                    contain_allow_enemies_inside: containment
                        .thing()
                        .template
                        .contain_module
                        .allow_enemies_inside,
                    contain_allow_neutral_inside: containment
                        .thing()
                        .template
                        .contain_module
                        .allow_neutral_inside,
                    transport_slot_count: computed_transport_slot_count,
                    is_faction_structure: computed_is_faction_structure,
                    passengers_allowed_to_fire: containment.passengers_allowed_to_fire,
                    display_name: obj.name.clone(),
                    demo_suicided_detonating: obj.demo_suicided_detonating,
                    turret_holding: obj.turret_ai.turret_holding,
                    last_damage_source_host: computed_last_damage_source_host,
                    command_set_override,
                    command_set_name,
                    is_detector: obj.detector.enabled,
                    active_weapon_slot: obj.active_weapon_slot,
                    weapon_fire_status: obj.weapon_fire_status as u8,
                    is_panicking: obj.is_panicking,
                    moving_backwards: obj.moving_backwards,
                    overcharge_enabled: obj.overcharge_enabled,
                    can_toggle_overcharge: computed_can_toggle_overcharge,
                    shock_was_airborne: obj.shock.was_airborne,
                    shock_allow_bounce: obj.shock.allow_bounce,
                    shock_grounded_once: obj.shock.grounded_once,
                    shock_stun_frames: obj.shock.stun_frames,
                    power_plant_rods_extended: power_plant_rods.extended,
                    power_plant_rods_done_frame: power_plant_rods.done_frame,
                    jet_slow_death_active: obj.jet_slow_death.is_some(),
                    anim_steer_turn: computed_anim_steer_turn,
                    show_health_bar: obj.show_health_bar,
                    guard_radius: obj.guard_radius,
                    has_mine: obj.mine_data.is_some(),
                    kind_of: lists.kinds(obj),
                    is_structure,
                    is_unit,
                    is_mobile: computed_is_mobile,
                    safe_occlusion_frame: obj.safe_occlusion_frame,
                    can_produce: computed_can_produce,
                    building_type: computed_building_type,
                    model_key,
                    draw_models,
                    mesh_scale,
                    selection_radius: computed_selection_radius,
                    pick_box_half_extents: computed_pick_box_half_extents,
                    health_box_width: computed_health_box_width,
                    health_box_z_offset,
                    max_height_above_position: computed_max_height_above_position,
                    drawable_hidden: obj.drawable_hidden,
                    engine_bridged: false,
                    fow_visibility,
                    drawable_shroud,
                    ground_height,
                    ground_height_from_terrain,
                    #[cfg(feature = "game_client")]
                    surface_contact: computed_surface_contact,
                    drawable_fade_mode: obj.drawable_fade_mode,
                    drawable_fade_start_frame: obj.drawable_fade_start_frame,
                    drawable_fade_frames: obj.drawable_fade_frames,
                    gaining_subdual: computed_gaining_subdual,
                    drawable_explicit_opacity: computed_explicit_opacity,
                    camo_heat_vision_opacity: computed_camo_heat_vision_opacity,
                };
                if renderable.drawable_hidden {
                    objects.push(RenderableObject::publish(renderable, prior));
                    continue;
                }
                RenderableObject::publish(renderable, prior)
            };
            let visual_template_str = direct_host_visual_template_str(obj);
            let visual_mesh_scale =
                direct_host_visual_mesh_scale(logic, obj, visual_template_str);
            let visual = if name == visual_template_str {
                facts
            } else {
                templates.entry(visual_template_str).or_insert_with(|| resolve(visual_template_str))
            };
            let visual_template = visual.visual;
            let object_visual = (visual_template_str == template.name.as_str()).then_some(template);
            let object_plan =
                object_visual.and_then(|template| template.receiving_client_template.as_ref());
            let receiving_client_template = match &visual.admitted {
                Some(plan) => Some(std::sync::Arc::clone(visual.client.get_or_init(|| {
                    let installed = visual_template
                        .and_then(|template| template.receiving_client_template.as_ref())
                        .or(object_plan);
                    std::sync::Arc::new(crate::game_logic::thing::ReceivingClientTemplate::for_presentation(
                        std::sync::Arc::clone(plan), installed,
                    ))
                }))),
                // Unadmitted compatibility objects can carry independent plans.
                None => object_plan.cloned().map(std::sync::Arc::new),
            };
            let visual_template_name = visual_template_str.to_owned();
            direct_host_drawables.push(PresentationDirectHostDrawable {
                object: renderable.clone(),
                construction_center_height: geom.center_height(),
                health_box_position: health_box_position.to_array(),
                receiving_client_template,
                authored_client_template_required: template
                    .receiving_object_definition
                    .is_some(),
                #[cfg(feature = "game_client")]
                draw_physics: {
                    let velocity = obj.movement.velocity;
                    let acceleration = obj.previous_acceleration();
                    game_client::core::game_client::PresentationDrawPhysics {
                        // Original Coord3D accumulation is X/Y/Z, with Main's
                        // corresponding horizontal X/Z and vertical Y.
                        speed: (velocity.x * velocity.x
                            + velocity.z * velocity.z
                            + velocity.y * velocity.y)
                            .sqrt(),
                        vel_x: velocity.x,
                        vel_y: velocity.z,
                        accel_x: acceleration.x,
                        accel_y: acceleration.z,
                        is_motive: obj.is_motive(logic_frame),
                        airborne: obj.is_above_terrain(),
                        turning: match obj.physics_turning {
                            crate::game_logic::object::PhysicsTurningType::TurnNegative => -1.0,
                            crate::game_logic::object::PhysicsTurningType::TurnNone => 0.0,
                            crate::game_logic::object::PhysicsTurningType::TurnPositive => 1.0,
                        },
                    }
                },
                draw_velocity_magnitude_squared: {
                    let velocity = obj.movement.velocity;
                    velocity.x * velocity.x + velocity.z * velocity.z + velocity.y * velocity.y
                },
                draw_indicator_color: if let Some(raw) = obj.custom_indicator_color {
                    [(raw >> 16) as u8, (raw >> 8) as u8, raw as u8]
                } else if let Some(&(_, rgb)) = obj
                    .owner_player_id
                    .and_then(|id| player_color_cache.get(&id))
                {
                    rgb
                } else {
                    // Object.cpp1621-1667: absent controlling Player is black.
                    [0, 0, 0]
                },
                receiving_visual_draw_models: visual_template
                    .and_then(|template| template.receiving_draw_models())
                    .or_else(|| object_visual.and_then(|template| template.receiving_draw_models())),
                debris_model_override: obj
                    .debris_draw
                    .as_ref()
                    .map(|debris| debris.model_name.clone()),
                visual_template_name,
                visual_mesh_scale,
                // Direct Object lifetime is host roster presence.  Do not
                // derive it from health or gameplay destruction flags.
                resident: true,
            });
            objects.push(renderable);
        }
        lists.finish(objects.len());
        drop(read_power);
        logic.snapshot_lists = lists;
        // C++ W3DShroud copies logical cells into a padded destination texture
        // before per-object material passes sample it.  Freeze that complete
        // renderer input here, including GlobalData tint/levels, so WGPU never
        // reads live FOW or GlobalData while drawing.
        let projected_shroud = {
            // Freeze this session's script override beside its own FOW grid.
            // No published display or peer session supplies presentation state.
            let border_alpha_override = logic.session_view.border_shroud_level;
            let metadata = ProjectedShroudMetadata::from_lighting_rules(
                logic.lighting_rules_baseline(),
                border_alpha_override,
            );
            logic.projected_shroud_cache.snapshot(&fow_grid, metadata)
        };
        #[cfg(feature = "game_client")]
        let host_physics_visuals = {
            let capture = super::physics_visual_host::HostPhysicsVisualState::capture(logic);
            logic.host_physics_visuals.freeze(capture)
        };
        let local = logic.get_player(local_player_id);
        #[cfg(gpui_menu_native)]
        let local_groups = local.map(|p| p.hotkey_squads.clone()).unwrap_or_default();
        #[cfg(gpui_menu_native)]
        let local_earned = local.map_or(0, |p| p.statistics.money_earned());
        let receiving_science_player = logic.freeze_receiving_science_player(local_player_id);
        // local_team already resolved above for FOW residual (may fall back to
        // the first is_local non-Neutral team when the slot is Neutral/missing).
        let _local_team_check = local.map(|p| p.team).unwrap_or(Team::Neutral);
        debug_assert!(
            _local_team_check == local_team || _local_team_check == Team::Neutral,
            "local_team FOW residual drifted from player slot"
        );
        let mut players: Vec<PresentationPlayerInfo> = logic
            .get_players()
            .iter()
            .map(|(&id, p)| PresentationPlayerInfo {
                id,
                name: p.name.clone(),
                team: p.team,
                alliance_team: p.alliance_team,
                is_alive: p.is_alive,
                is_local: logic.local_player_id() == Some(id),
                is_ai: logic.ai_manager_contains_player(id),
                color_rgb: p.color_rgb,
            })
            .collect();
        players.sort_by_key(|p| p.id);
        // Observe the canonical cash balance owned by this player.
        let local_supplies = local.map(|p| p.effective_supplies()).unwrap_or(0);
        let (local_power, local_power_produced, local_power_consumed) =
            freeze_host_player_power(logic, local_player_id);
        let local_color_rgb = local.map(|p| p.color_rgb).unwrap_or((200, 200, 200));
        let local_is_alive = local.map(|p| p.is_alive).unwrap_or(false);
        let local_has_radar = local.map(|p| p.has_radar()).unwrap_or(false);
        let local_radar_count = local.map(|p| p.radar_count).unwrap_or(0);
        let local_radar_disabled = local.map(|p| p.radar_disabled).unwrap_or(false);
        let local_cash_bounty_percent = local
            .map(|p| p.cash_bounty_percent.clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let local_rank_level = local.map(|p| p.rank_level.max(1)).unwrap_or(1);
        let local_skill_points = local.map(|p| p.skill_points).unwrap_or(0);
        let local_science_purchase_points = local.map(|p| p.science_purchase_points).unwrap_or(0);
        let local_rank_progress_percent = {
            use crate::game_logic::host_rank_ui_residual::{RankSkillStateResidual, rank_progress_percent_residual};
            let gameplay = logic.world_services.common().ini.gameplay_defs.read();
            let ranks = &gameplay.rank;
            let state = RankSkillStateResidual {
                rank_level: local_rank_level,
                skill_points: local_skill_points,
                science_purchase_points: local_science_purchase_points,
                level_up: local_rank_level.checked_add(1).and_then(|level| i32::try_from(level).ok()).and_then(|level| ranks.get_rank_info(level)).map(|r| r.skill_points_needed).unwrap_or(i32::MAX),
                level_down: i32::try_from(local_rank_level).ok().and_then(|level| ranks.get_rank_info(level)).map(|r| r.skill_points_needed).unwrap_or(0),
            };
            rank_progress_percent_residual(&state)
        };
        const MAX_SCIENCE_NAMES: usize = 32;
        const MAX_UPGRADE_NAMES: usize = 32;
        let mut local_unlocked_sciences: Vec<String> = local
            .map(|p| {
                let mut v: Vec<String> = p.unlocked_sciences.iter().cloned().collect();
                v.sort();
                v.truncate(MAX_SCIENCE_NAMES);
                v
            })
            .unwrap_or_default();
        let mut local_queued_upgrades: Vec<String> = local
            .map(|p| {
                let mut v: Vec<String> = p.queued_upgrades.iter().cloned().collect();
                v.sort();
                v.truncate(MAX_UPGRADE_NAMES);
                v
            })
            .unwrap_or_default();
        let mut local_completed_upgrades: Vec<String> = local
            .map(|p| {
                let mut v: Vec<String> = p.completed_upgrades.iter().cloned().collect();
                v.sort();
                v.truncate(MAX_UPGRADE_NAMES);
                v
            })
            .unwrap_or_default();
        let _ = (
            &mut local_unlocked_sciences,
            &mut local_queued_upgrades,
            &mut local_completed_upgrades,
        );

        // PublicTimer superweapon residual.
        // C++ InGameUI.cpp:3503 iterates SuperweaponInfo per object; skip UC;
        // SharedNSync breaks after the first valid; honor m_superweaponHiddenByScript
        // and per-info m_hiddenByScript. Sell keeps the row until destroy.
        let mut superweapon_timers: Vec<PresentationSuperweaponTimer> = Vec::new();
        if superweapon_display_enabled && !superweapon_candidates.is_empty() {
            use game_engine::common::fast_hash::{FxHashMap, FxHashSet};

            let mut modules_by_owner: FxHashMap<u32, Vec<_>> = FxHashMap::default();
            let mut owner_by_team = FxHashMap::default();
            for (_, obj_id) in superweapon_candidates {
                let Some(obj) = logic.host_object(obj_id) else {
                    continue;
                };
                // C++ registers a timer with the object's controlling player.
                // Team-only objects from old saves need one unambiguous owner.
                let owner = obj.owner_player_id.or_else(|| {
                    *owner_by_team
                        .entry(obj.team)
                        .or_insert_with(|| logic.unique_player_id_for_team(obj.team))
                });
                let Some(owner) = owner else { continue };
                for module in &obj.thing().template.special_power_modules {
                    if module.public_timer
                        && obj.authored_public_timer_registered.contains(&module.source_index)
                        && !obj.authored_public_timer_hidden_by_science.contains(&module.source_index)
                    {
                        modules_by_owner.entry(owner).or_default().push((obj, module));
                    }
                }
            }
            for info in &players {
                let pid = info.id;
                let Some(p) = logic.get_player(pid) else {
                    continue;
                };
                let Some(owned_structure_modules) = modules_by_owner.get(&p.id) else {
                    continue;
                };
                let is_local = pid == local_player_id;
                let rel = logic.player_relationship(local_player_id, pid);
                let mut shared_seen: FxHashSet<String> = FxHashSet::default();
                for &(obj, module) in owned_structure_modules {
                    if obj.owner_player_id.is_none() && obj.team != p.team {
                        continue;
                    }
                    let (remaining, state_pause) = if module.shared_n_sync {
                        let template_key = module.special_power_template.to_ascii_lowercase();
                        let value = p
                            .authored_special_power_timers
                            .get(&template_key)
                            .copied()
                            .unwrap_or(0.0);
                        if !shared_seen.insert(template_key) {
                            continue;
                        }
                        (value, 0)
                    } else {
                        obj.authored_special_power_timers
                            .get(&module.source_index)
                            .copied()
                            .unwrap_or_default()
                    };
                    let power = module.command_power.as_ref();
                    let display = format!("GUI:{}", module.special_power_template);
                    let name = if is_local {
                        display
                    } else {
                        public_timer_row_name(&display, false, rel, p.color_rgb)
                    };
                    let icon = logic
                        .receiving_module_content
                        .as_ref()
                        .and_then(|content| content.admitted_template(&obj.template_name))
                        .map(|template| template.button_image_name().to_owned())
                        .unwrap_or_default();
                    superweapon_timers.push(PresentationSuperweaponTimer {
                        name,
                        template_name: module.special_power_template.clone(),
                        icon,
                        recharge_time: module.reload_time_frames as f32 / 30.0,
                        remaining,
                        unlocked: true,
                        // SharedNSync isReady returns the player's frame before
                        // inspecting the module's local pause count.
                        ready: remaining <= 0.0 && (module.shared_n_sync || (state_pause == 0 && !obj.is_disabled())),
                        power_key: power.map(|power| public_timer_power_key(power, pid, local_player_id)).unwrap_or_default(),
                    });
                }
            }
            superweapon_timers.sort_by(|a, b| {
                a.power_key
                    .cmp(&b.power_key)
                    .then_with(|| a.name.cmp(&b.name))
            });
            superweapon_timers.truncate(16);
        }

        // ControlBar CanMake residual for selected local producer (HelpBox feed).
        // C++ ControlBar::evaluateContextUI walks the local player's selection
        // and every C++ Drawable has a controlling player. A playerless roster
        // (old snapshots / playerless harnesses — every host object ownerless)
        // resolves the local house through the freeze fallback and stands in
        // the Object-side `selected` flags for the player selection list.
        let mut can_make_cameos: Vec<PresentationCanMakeCameo> = Vec::new();
        let mut can_make_producer_id: Option<u32> = None;
        let scope_team = local.map(|p| p.team).or_else(|| {
            logic
                .host_objects()
                .registered()
                .all(|(_, o)| o.owner_player_id.is_none())
                .then_some(local_team)
        });
        if let Some(scope_team) = scope_team {
            use crate::game_logic::KindOf;
            use crate::game_logic::host_production_buildable_command_residual::{
                CANMAKE_OK, factory_command_set_for_producer,
            };
            use crate::game_logic::host_ui_presentation_residual::can_make_type_help_box_message_residual;
            let is_builder = |o: &crate::game_logic::Object| {
                o.is_kind_of(KindOf::Dozer) || o.is_kind_of(KindOf::Worker)
            };
            let is_producer = |o: &crate::game_logic::Object| {
                o.team == scope_team
                    && o.is_alive()
                    && !o.status.destroyed
                    && (o.building_data.is_some() || is_builder(o))
                    && !logic
                        .host_authoritative_construction(o.id)
                        .map(|(_, uc)| uc)
                        .unwrap_or(o.status.under_construction)
            };
            // Walk selection in its original order without copying it every frame.
            let selected_producer = |id: ObjectId| logic.host_object(id).is_some_and(is_producer);
            let selected_id = if let Some(player) = local {
                player
                    .selected_objects
                    .iter()
                    .copied()
                    .find(|&id| selected_producer(id))
            } else {
                logic.host_objects().registered().find_map(|(id, o)| {
                    (o.status.selected && selected_producer(*id)).then_some(*id)
                })
            };
            if let Some(pid) = selected_id.or_else(|| {
                logic
                    .host_objects()
                    .registered()
                    .find_map(|(id, o)| is_producer(o).then_some(*id))
            }) {
                can_make_producer_id = Some(pid.0);
                let producer = logic.host_object(pid);
                let counts = producer
                    .and_then(|o| o.owner_player_id)
                    .map(|owner| logic.production_counts(owner));
                let quote = |name: String| {
                    // Missing templates still need the NO_PREREQ result.
                    let status = logic.quote_unit(pid, &name, counts.as_ref());
                    let template = logic.templates.get(&name);
                    let is_struct = template.is_some_and(|t| t.is_kind_of(KindOf::Structure));
                    // ControlBarPopupDescription.cpp quotes calcCostToBuild(player)
                    // even when the queue is full or the player lacks funds.
                    let build_cost = local.zip(template).map(|(player, t)| {
                        logic.modified_build_cost_supplies(player.id, &name, t.build_cost.supplies)
                    });
                    PresentationCanMakeCameo {
                        can_make: status,
                        available: status == CANMAKE_OK,
                        help_status: can_make_type_help_box_message_residual(status, is_struct)
                            .map(str::to_owned),
                        buildable_hidden: logic.human_control_bar_buildable_hidden(&name),
                        build_cost,
                        template_name: name,
                    }
                };
                // Sample residual templates by factory kind.
                let samples: &[&str] = {
                    if producer.is_some_and(is_builder) {
                        // CommandSet construct slots are appended below.
                        &[]
                    } else {
                        let bt = producer
                            .and_then(|o| o.building_data.as_ref())
                            .map(|b| b.building_type);
                        use crate::game_logic::buildings::BuildingType;
                        match bt {
                            Some(BuildingType::Barracks) => &[
                                "AmericaInfantryRanger",
                                "AmericaInfantryMissileDefender",
                                "AmericaInfantryColonelBurton",
                                "TestInfantry",
                            ],
                            Some(BuildingType::WarFactory) => &[
                                "AmericaTankCrusader",
                                "AmericaVehicleHumvee",
                                "TestVehicleUnit",
                            ],
                            Some(BuildingType::Airfield) => {
                                &["AmericaJetRaptor", "AmericaJetAurora", "TestRaptor"]
                            }
                            Some(BuildingType::CommandCenter) => {
                                &["AmericaVehicleDozer", "TestDozer"]
                            }
                            _ => &["TestInfantry", "TestRaptor", "AmericaInfantryColonelBurton"],
                        }
                    }
                };
                const MAX_CAMEOS: usize = 32;
                can_make_cameos.extend(
                    samples
                        .iter()
                        .take(MAX_CAMEOS)
                        .map(|&name| quote(name.to_owned())),
                );
                if let Some(pack) =
                    producer.and_then(|o| factory_command_set_for_producer(&o.template_name))
                {
                    for &(_, name) in pack.slots {
                        if can_make_cameos.len() == MAX_CAMEOS {
                            break;
                        }
                        if !can_make_cameos
                            .iter()
                            .any(|c| c.template_name.eq_ignore_ascii_case(name))
                        {
                            can_make_cameos.push(quote(name.to_owned()));
                        }
                    }
                }
                // Parsed CommandSet names use exact identity, unlike fallback slots.
                if can_make_cameos.len() < MAX_CAMEOS {
                    if let Some(targets) = producer.and_then(|o| logic.build_command_targets(o)) {
                        for (_, target) in targets {
                            if !can_make_cameos.iter().any(|c| c.template_name == target) {
                                can_make_cameos.push(quote(target));
                                if can_make_cameos.len() == MAX_CAMEOS {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }

        let selected: Vec<ObjectId> = local
            .map(|p| {
                let mut out = Vec::with_capacity(p.selected_objects.len());
                for &id in &p.selected_objects {
                    if logic
                        .host_object(id)
                        .is_some_and(|o| !o.drawable_is_effectively_hidden())
                    {
                        out.push(id);
                    }
                }
                out
            })
            .unwrap_or_default();

        // Combat particle residual: freeze host registry for client/presentation observe.
        let particle_systems: Vec<PresentationParticleSystem> = logic
            .combat_particles()
            .systems_in_id_order()
            .map(PresentationParticleSystem::from_combat_entry)
            .collect();

        let active_lasers = logic.active_weapon_lasers();
        let mut laser_beams = Vec::with_capacity(active_lasers.len());
        // Weapon.ini LaserName residual beams (combat fire path).
        if !active_lasers.is_empty() {
            let terrain = crate::read_or_recover(logic.world_services.terrain());
            let geometry = terrain.geometry();
            for (i, l) in active_lasers
                .iter()
                .filter(|l| l.is_active_at(logic_frame))
                .enumerate()
            {
                let mid = Vec3::new(
                    (l.from_x + l.to_x) * 0.5,
                    (l.from_y + l.to_y) * 0.5,
                    (l.from_z + l.to_z) * 0.5,
                );
                let (gh, from_terrain) = match logic.terrain_height_with_geometry(mid, geometry) {
                    Some(h) if h.is_finite() => (h, true),
                    _ => (PRESENTATION_DEFAULT_GROUND_HEIGHT, false),
                };
                laser_beams.push(PresentationLaserBeam::from_weapon_laser(
                    l,
                    i as u32,
                    gh,
                    from_terrain,
                ));
            }
        }

        // Logic-only builders have no presentation owner. Native publication
        // appends its receiving client's completed renderer lines explicitly.
        let scene_lines: Vec<PresentationSceneLine> = Vec::new();


        // Waypoint drawing belongs to the receiving terrain/render operation.
        // A logic-only freeze must not publish an empty global device frame.

        let projectile_streams: Vec<PresentationProjectileStream> = logic
            .projectile_stream_snapshot()
            .into_iter()
            .map(|(shooter_id, stream_name, points, target_id)| {
                let authored = logic
                    .receiving_module_content
                    .as_ref()
                    .and_then(|content| content.admitted_template(&stream_name))
                    .and_then(|template| {
                        template.draw_modules().iter().find_map(|entry| {
                            let guard = entry.data.read();
                            guard
                                .as_any()
                                .downcast_ref::<gamelogic::object::draw::W3DProjectileStreamDrawModuleData>()
                                .map(|data| {
                                    (
                                        data.texture_name.as_str().to_string(),
                                        data.width,
                                        data.tile_factor,
                                        data.scroll_rate,
                                    )
                                })
                        })
                    });
                let (texture_name, width, tile_factor, scroll_rate) = match authored {
                    Some((tex, w, tf, sr)) => (tex, Some(w), Some(tf), Some(sr)),
                    None => (String::new(), None, None, None),
                };
                PresentationProjectileStream {
                    shooter_id,
                    stream_name,
                    points: points.into_iter().map(|p| (p.x, p.y, p.z)).collect(),
                    target_id,
                    texture_name,
                    width,
                    tile_factor,
                    scroll_rate,
                }
            })
            .collect();

        // DumbProjectileBehavior writes the pose without changing the Draw
        // condition bank. Freeze the receiving source and environment here.
        use crate::game_logic::host_enum_table_residual::{night_model_bit, snow_model_bit};
        let projectile_conditions = (u128::from(world_env.night_model_condition) << night_model_bit())
            | (u128::from(world_env.is_snow) << snow_model_bit());
        let projectiles: Vec<PresentationProjectile> = logic
            .combat_system()
            .get_projectiles()
            .values()
            .map(|projectile| {
                PresentationProjectile::from_receiving_combat(projectile, logic, projectile_conditions)
            })
            .collect();

        // InGameUI floating text + MoneyPickUp Anim2D residual: freeze host registries.
        let mut floating_texts = collect_presentation_floating_texts(logic);
        // Wave 514: active host emoticons → floating-text residual (presentation-only).
        for (_, obj_id) in emoticon_candidates {
            let Some(obj) = logic.host_object(obj_id) else {
                continue;
            };
            let pos = obj.get_position();
            floating_texts.push(PresentationFloatingText::from_parts(
                PresentationFloatingTextKind::Emoticon,
                obj.emoticon_name.clone(),
                obj.emoticon_name.clone(),
                glam::Vec3::new(pos.x, pos.y + 12.0, pos.z),
                (255, 255, 200, 255),
                0,
                logic_frame,
                obj.id,
            ));
        }
        let world_anims = collect_presentation_world_anims(logic);

        let destroyed_len = logic.combat_particles().destroyed_this_frame().len();
        let radar_notifications = logic.radar_notification_snapshot();
        let spawned_len = logic.combat_particles().spawned_this_frame().len();
        let mut events = Vec::with_capacity(
            destroyed_len + radar_notifications.len() + discharges.len() + spawned_len,
        );
        for (id, team) in logic.combat_particles().destroyed_this_frame() {
            events.push(PresentationEvent::ObjectDestroyed {
                id: *id,
                team: *team,
            });
        }
        // Freeze pending radar texts (UI drain later remains authoritative consumer).
        for entry in radar_notifications {
            let kind = match entry.kind {
                crate::game_logic::radar_notifications::RadarKind::Generic => 0u8,
                crate::game_logic::radar_notifications::RadarKind::Attack => 1u8,
                crate::game_logic::radar_notifications::RadarKind::Ally => 2u8,
            };
            events.push(PresentationEvent::RadarMessage {
                team: Team::Neutral, // host residual: text is global/team-agnostic here
                text: entry.text,
                args: entry.args,
                position: entry.position,
                kind,
            });
        }
        // Drain: freeze this frame's completions into the snapshot (sole consumer).
        for ev in logic.construction_events.drain() {
            events.push(PresentationEvent::ConstructionComplete {
                id: ev.id,
                template: ev.template_name,
            });
        }
        for up in logic.host_upgrades().completed_this_frame_snapshot() {
            events.push(PresentationEvent::UpgradeComplete {
                name: up.name,
                player_id: up.player_id,
                team: up.team,
                units_affected: up.units_affected,
            });
        }
        // Consume this match’s completed production receipts exactly once.
        for ev in logic.production_events.take_completed() {
            let crate::game_logic::host_production_log::HostProductionEvent::Complete {
                producer,
                template_name,
                spawned,
            } = ev;
            events.push(PresentationEvent::ProductionComplete {
                producer,
                template: template_name,
                spawned,
            });
        }
        for ev in logic.ownership_events.take_completed() {
            events.push(PresentationEvent::OwnerChanged {
                id: ev.object,
                team: ev.team,
            });
        }
        for ev in logic.attack_events.take_completed() {
            events.push(PresentationEvent::AttackTargeted {
                attacker: ev.attacker,
                target: Some(ev.target),
            });
        }
        // A presentation frame can follow several fixed logic steps. Freeze
        // every real accepted discharge in order; the renderer must never
        // infer recoil from the lossy AI fire-intent residual.
        for ev in discharges {
            events.push(PresentationEvent::WeaponDischarged {
                source: ev.source,
                weapon_slot: ev.weapon_slot,
                fired_barrel: ev.fired_barrel,
                sequence: ev.sequence,
                logic_frame: ev.logic_frame,
                visual_plan: ev.visual_plan,
            });
        }
        // Wave 532: FireSound loop drain is a sibling of attack_log (not nested).
        // Nested drain only ran when attack_log was non-empty and could drop loops.
        for ev in logic.combat_system.fire_sound_loop_events.take_completed() {
            if ev.start {
                events.push(PresentationEvent::WeaponFireLoopStarted {
                    unit: ev.unit,
                    sound: ev.sound,
                });
            } else {
                events.push(PresentationEvent::WeaponFireLoopStopped {
                    unit: ev.unit,
                    sound: ev.sound,
                });
            }
        }
        for ev in logic.movement_events.take_completed() {
            if let Some(destination) = ev.destination {
                events.push(PresentationEvent::MoveOrdered {
                    unit: ev.unit,
                    destination,
                    session: ev.session,
                    logic_frame: ev.logic_frame,
                    sequence: ev.sequence,
                });
            }
        }
        for ev in logic.health_events.take_last_damage() {
            events.push(PresentationEvent::DamageApplied {
                target: ev.target,
                amount: ev.amount,
                source: ev.source,
                destroyed: ev.destroyed,
            });
            // C++ addFloatingText is cash-only (Player.cpp / AutoDeposit /
            // SupplyCenter / crates). Do not invent CombatDamage -N floaters.
        }

        for ev in logic.health_events.take_last_heal() {
            events.push(PresentationEvent::HealApplied {
                target: ev.target,
                health: ev.health,
            });
        }
        for ev in logic.economy_events.take_completed() {
            events.push(PresentationEvent::EconomyChanged {
                player_id: ev.player_id,
                supplies: ev.supplies,
                power_available: ev.power_available,
            });
        }
        let eva_delivery = logic.eva_announcements.take_delivery();
        // SetEnabled clears waiting speech latches even for repeated true.
        // HUD diagnostics expose only requests remaining after the last control.
        if eva_delivery.enabled {
            let first = eva_delivery
                .operations
                .iter()
                .rposition(|op| {
                    matches!(
                        op,
                        crate::game_logic::host_eva_log::EvaOperation::SetEnabled(_)
                    )
                })
                .map_or(0, |i| i + 1);
            for operation in &eva_delivery.operations[first..] {
                if let crate::game_logic::host_eva_log::EvaOperation::Request(event) = operation {
                    events.push(PresentationEvent::EvaAlert {
                        name: crate::game_logic::host_eva_log::eva_event_audio_name(*event),
                    });
                }
            }
        }
        #[cfg(feature = "game_client")]
        let eva_context = game_client::eva::EvaFrameContext {
            frame: logic.frame,
            local_player: logic.get_player(local_player_id).map(|player| {
                let side = logic
                    .resolved_player_template(player.id)
                    .map(|template| template.get_side().to_string())
                    .filter(|side| !side.is_empty())
                    .unwrap_or_else(|| match player.team {
                        crate::game_logic::Team::USA => "America".into(),
                        crate::game_logic::Team::China => "China".into(),
                        crate::game_logic::Team::GLA => "GLA".into(),
                        crate::game_logic::Team::Neutral => String::new(),
                    });
                game_client::eva::EvaLocalPlayerContext {
                    side,
                    index: player.id,
                    sufficient_power: player.has_sufficient_energy_at(logic.frame),
                }
            }),
        };
        for pid in logic.combat_particles().spawned_this_frame() {
            if let Some(entry) = logic.combat_particles().get(*pid) {
                events.push(PresentationEvent::ParticleSystemSpawned {
                    id: entry.id,
                    kind: entry.kind,
                    template_name: entry.template_name.clone(),
                    position: entry.position,
                });
            }
        }

        #[cfg(feature = "game_client")]
        let purchase_science = super::science_purchase::freeze(logic, local_player_id);
        #[cfg(feature = "game_client")]
        let selected_players = super::science_purchase::freeze_selected_owners(logic);
        #[cfg(feature = "game_client")]
        let receiving_shortcuts = super::shortcuts::freeze(logic, local_player_id);
        let inventory_occupants = Self::inventory_occupants_for(logic, &objects);
        let mut fx_sound_names = std::collections::BTreeMap::new();
        for event in &events {
            let PresentationEvent::ParticleSystemSpawned { template_name, .. } = event else {
                continue;
            };
            if !(template_name.starts_with("FX_") || template_name.starts_with("WeaponFX_"))
                || fx_sound_names.contains_key(template_name.as_str())
            {
                continue;
            }
            #[cfg(feature = "game_client")]
            let sounds = logic.fx_list_sound_names(template_name);
            #[cfg(not(feature = "game_client"))]
            let sounds = crate::game_logic::sound_names_for_fx_list(template_name);
            fx_sound_names.insert(template_name.clone(), sounds);
        }
        let (beacons, new_beacons) = crate::command_executor::freeze_host_beacon_positions(logic);
        let (use_shadow_decals, occluded_luminance) = {
            let settings = logic.world_services.common().system.runtime_global_data.read();
            (
                settings.writable.use_shadow_decals,
                (settings.enable_behind_building_markers && logic.show_behind_building_markers())
                    .then_some(settings.occluded_luminance_scale),
            )
        };
        #[cfg(feature = "game_client")]
        let camera_attachment = logic.session_view.camera.camera_slave_mode.as_ref()
            .and_then(|mode| logic.owned_named_script_object(&mode.thing_template_name, None))
            .map(|id| logic.current_native_slave_source(id, local_player_id));
        let mut frame = Self {
            use_shadow_decals,
            occluded_luminance,
            #[cfg(feature = "game_client")]
            camera_attachment,
            asset_owner: PresentationAssetOwner(application_assets),
            health_bars: Default::default(),
            high_contrast: false,
            render_memo: Default::default(),
            frame: LogicFrame(logic.get_frame()),
            money_audio_receipts: logic.economy_events.take_money_audio(),
            // C++ TheAudio->getMiscAudio() of the engine that owns this match.
            money_audio_event_names: {
                let assets = logic.world_services.common().ini.asset_defs.read();
                let misc = &assets.misc_audio;
                [crate::game_logic::host_economy_log::HostMoneyAudio::Withdraw, crate::game_logic::host_economy_log::HostMoneyAudio::Deposit].map(|kind| {
                    crate::game_logic::host_economy_log::resolve_misc_audio_event(
                        &misc,
                        crate::game_logic::host_economy_log::money_audio_token(kind),
                    )
                })
            },
            disable_audio_receipts: {
                let assets = logic.world_services.common().ini.asset_defs.read();
                let misc = &assets.misc_audio;
                logic
                    .health_events
                    .take_disable_audio()
                    .into_iter()
                    .map(|cue| cue.resolve(&misc))
                    .collect()
            },
            native_ghost_scale_sources,
            #[cfg(feature = "game_client")]
            w3d_ghost_scene,
            #[cfg(feature = "game_client")]
            dynamic_lights: Vec::new(),
            total_play_time_seconds: logic.get_total_play_time(),
            ai_difficulty: logic.get_difficulty(),
            game_mode: logic.game_mode(),
            objects: objects.into(),
            object_poses,
            direct_host_drawables,
            #[cfg(feature = "game_client")]
            surface_motion: Default::default(),
            #[cfg(feature = "game_client")]
            host_physics_visuals,
            local_player_id,
            #[cfg(feature = "game_client")]
            local_beacon_button_enabled: super::beacon_limit::freeze(logic, local_player_id),
            local_team,
            local_team_base_position,
            players,
            local_supplies,
            #[cfg(gpui_menu_native)]
            local_earned,
            #[cfg(gpui_menu_native)]
            local_groups,
            local_power,
            local_power_produced,
            local_power_consumed,
            local_color_rgb,
            local_completed_upgrades,
            local_is_alive,
            local_radar_count,
            local_radar_disabled,
            local_cash_bounty_percent,
            local_rank_level,
            local_skill_points,
            local_science_purchase_points,
            local_rank_progress_percent,
            local_unlocked_sciences,
            #[cfg(feature = "game_client")]
            purchase_science,
            #[cfg(feature = "game_client")]
            selected_players,
            #[cfg(feature = "game_client")]
            receiving_shortcuts,
            inventory_occupants,
            #[cfg(feature = "game_client")]
            selected_portraits: Default::default(),
            #[cfg(feature = "game_client")]
            selected_production_images: Default::default(),
            disabled_only_underpowered,
            receiving_science_player,
            superweapon_timers,
            can_make_cameos,
            can_make_producer_id,
            restrict_a: PresentationRestrictA::default(),
            selected_restrict_a: Default::default(),
            control_bar_overrides: logic.control_bar_overrides().clone(),
            command_definitions: Some(logic.command_definitions()),
            control_bar_bridge: super::frame::FrameControlBarBridge(logic.control_bar_bridge()),
            local_queued_upgrades,
            selected,
            events,
            fx_sound_names,
            match_over: false,
            victory_label: None,
            defeated_player_ids: Vec::new(),
            alliance_events: Vec::new(),
            victory_summary: None,
            beacons,
            new_beacons,
            script_messages: {
                let mut v = logic.script_broadcast_texts();
                v.extend(logic.peek_new_script_messages().iter().cloned());
                v.truncate(32);
                v
            },
            new_script_messages: logic
                .peek_new_script_messages()
                .iter()
                .cloned()
                .take(16)
                .collect(),
            cinematic_letterbox: logic.cinematic_letterbox(),
            cinematic_text: logic.cinematic_text().map(|s| s.to_string()),
            cinematic_text_remaining_ms: logic.cinematic_text_remaining_ms(),
            cinematic_font: logic.cinematic_font().map(|s| s.to_string()),
            military_caption: logic.military_caption_text().map(|s| s.to_string()),
            military_caption_remaining_ms: logic.military_caption_remaining_ms(),
            radar_ui_enabled: logic.radar_forced() || (logic.radar_script_enabled() && local_has_radar),
            radar_forced: logic.radar_forced(),
            objectives: logic.mission_objectives().to_vec(),
            pending_movie: logic.peek_pending_movie().map(|s| s.to_string()),
            pending_radar_movie: logic.peek_pending_radar_movie().map(|s| s.to_string()),
            pending_music_stop: logic.peek_pending_music_stop(),
            pending_popup_messages: logic
                .peek_pending_popup_messages()
                .iter()
                .map(|p| PresentationPopupMessage {
                    message: p.message.clone(),
                    x_percent: p.x_percent,
                    y_percent: p.y_percent,
                    width: p.width,
                    pause: p.pause,
                    pause_music: p.pause_music,
                })
                .take(16)
                .collect(),
            script_time_frozen: logic.is_script_time_frozen(),
            script_camera_time_frozen: logic.is_script_camera_time_frozen(),
            time_frozen_for_simulation: logic.is_time_frozen_for_simulation(),
            // Wave 251: freeze visual speed into presentation snapshot.
            visual_speed_multiplier: logic.visual_speed_multiplier(),
            // Wave 252: freeze script default camera residuals.
            script_default_camera_max_height: logic.script_default_camera_max_height(),
            script_default_camera_pitch: logic.script_default_camera_pitch(),
            script_fps_limit: logic.peek_pending_script_fps_limit(),
            view_guardband: {
                let [x, y] = logic.native_view_guardband();
                Some((x, y))
            },
            camera_focus: logic.peek_pending_camera_focus().map(|p| [p.x, p.y, p.z]),
            camera_focus_previous_target: logic
                .session_view
                .pending_focus_previous_target
                .map(|p| p.to_array()),
            camera_follow_object_id: logic.camera_follow_object_id(),
            camera_follow_facts: super::follow_facts::freeze(logic),
            camera_follow_position: logic
                .peek_camera_follow_target_position()
                .map(|p| [p.x, p.y, p.z]),
            camera_bw_mode: logic
                .peek_pending_camera_bw_mode()
                .map(|m| (m.enabled, m.frames)),
            camera_shakers: logic
                .peek_pending_camera_add_shakers()
                .iter()
                .map(|s| {
                    (
                        [s.position.x, s.position.y, s.position.z],
                        s.amplitude,
                        s.duration_seconds,
                        s.radius,
                    )
                })
                .take(8)
                .collect(),
            camera_motion_blur_count: logic.peek_pending_camera_motion_blur_count(),
            camera_motion_blur: logic.peek_pending_camera_motion_blur().to_vec(),
            camera_zoom: logic
                .peek_pending_camera_zoom()
                .map(|z| (z.zoom, z.duration_seconds)),
            camera_zoom_reset: logic.peek_pending_camera_zoom_reset(),
            camera_zoom_reset_duration: logic.peek_pending_camera_zoom_reset_duration(),
            camera_zoom_reset_ease: logic.peek_pending_camera_zoom_reset_ease(),
            camera_zoom_ease: logic
                .peek_pending_camera_zoom()
                .map(|z| (z.ease_in_seconds, z.ease_out_seconds))
                .unwrap_or((0.0, 0.0)),
            camera_pitch: logic
                .peek_pending_camera_pitch()
                .map(|p| (p.pitch, p.duration_seconds)),
            camera_pitch_ease: logic
                .peek_pending_camera_pitch()
                .map(|p| (p.ease_in_seconds, p.ease_out_seconds))
                .unwrap_or((0.0, 0.0)),
            camera_rotate: logic
                .peek_pending_camera_rotate()
                .map(|r| (r.rotations, r.duration_seconds)),
            camera_rotate_ease: logic
                .peek_pending_camera_rotate()
                .map(|r| (r.ease_in_seconds, r.ease_out_seconds))
                .unwrap_or((0.0, 0.0)),
            camera_look_toward: logic
                .peek_pending_camera_look_toward()
                .map(|l| [l.position.x, l.position.y, l.position.z]),
            camera_look_toward_duration: logic
                .peek_pending_camera_look_toward()
                .map(|l| l.duration_seconds)
                .unwrap_or(0.0),
            camera_look_toward_ease: logic
                .peek_pending_camera_look_toward()
                .map(|l| (l.ease_in_seconds, l.ease_out_seconds))
                .unwrap_or((0.0, 0.0)),
            camera_look_toward_reverse_rotation: logic
                .peek_pending_camera_look_toward()
                .map(|l| l.reverse_rotation)
                .unwrap_or(false),
            camera_tether_play: logic.peek_camera_tether_play(),
            camera_slave_enable: logic
                .peek_pending_camera_slave_enable()
                .map(|s| (s.thing_template_name.clone(), s.bone_name.clone())),
            camera_slave_disable: logic.peek_pending_camera_slave_disable(),
            named_timers: {
                let mut timers: Vec<(String, String, bool)> = logic
                    .peek_script_named_timers()
                    .iter()
                    .map(|(n, (t, c))| (n.clone(), t.clone(), *c))
                    .collect();
                timers.sort_by(|a, b| a.0.cmp(&b.0));
                timers.truncate(16);
                timers
            },
            cameo_flash: {
                let mut flashes: Vec<(String, i32)> = logic
                    .peek_script_cameo_flash_count()
                    .iter()
                    .map(|(b, c)| (b.clone(), *c))
                    .collect();
                flashes.sort_by(|a, b| a.0.cmp(&b.0));
                flashes.truncate(16);
                flashes
            },
            screen_shakes: logic
                .peek_pending_screen_shakes()
                .iter()
                .map(|s| s.intensity)
                .take(8)
                .collect(),
            script_skybox_enabled: logic.peek_script_skybox_enabled(),
            superweapon_display_enabled: logic.peek_script_superweapon_display_enabled(),
            named_timer_display_shown: logic.peek_script_named_timer_display_shown(),
            superweapon_hidden_objects: {
                let mut ids: Vec<u32> = logic
                    .peek_script_superweapon_hidden_objects()
                    .iter()
                    .map(|id| id.0)
                    .collect();
                ids.sort_unstable();
                ids.truncate(32);
                ids
            },
            eva_delivery,
            #[cfg(feature = "game_client")]
            eva_context,
            eva_low_power_count: logic.eva_low_power_count(),
            eva_insufficient_funds_count: logic.eva_insufficient_funds_count(),
            eva_base_under_attack_count: logic.eva_base_under_attack_count(),
            eva_ally_under_attack_count: logic.eva_ally_under_attack_count(),
            fow_shell_bypass,
            // Wave 557: freeze replay mode into presentation snapshot.
            in_replay_game: logic.isInReplayGame(),
            // Wave 561/564: freeze fixed-step diagnostics residual.
            logic_steps_run: logic.fixed_step_diagnostics().steps_run as u32,
            // Wave 564
            logic_steps_budget_hit: logic.fixed_step_diagnostics().budget_hit,
            logic_steps_accumulated_seconds: logic
                .fixed_step_diagnostics()
                .accumulated_time_seconds,
            // Wave 563: freeze template name keys for presentation-owned contains residual.
            known_template_names: logic.presentation_known_template_names(),
            #[cfg(feature = "game_client")]
            airborne: logic.motion_rules.enhanced().then(|| {
                logic.atmosphere.visible_air(|p| {
                    fow_grid.state_at_world_xy(p.x, p.z)
                        == crate::fow_rendering::PresentationFowGrid::CELL_VISIBLE
                })
            }),
            #[cfg(feature = "game_client")]
            nuclear_bursts: logic.special_power_strikes.neutron_slow_death_fields().iter()
                .zip(logic.special_power_strikes.neutron_slow_death_meta())
                .filter_map(|(state, meta)| {
                    let p = meta.position;
                    let age = logic.get_frame().checked_sub(state.activation_frame)?;
                    if !state.is_active() { return None; }
                    if fow_grid.state_at_world_xy(p.x, p.z) != crate::fow_rendering::PresentationFowGrid::CELL_VISIBLE {
                        return None;
                    }
                    Some(game_client::effects::particle_renderer::NuclearBurst {
                        center: glam::Vec3::new(p.x, p.z, p.y),
                        id: meta.id,
                        elapsed_ticks: age,
                        lifetime_ticks: state.destruction_frame().saturating_sub(state.activation_frame),
                    })
                }).collect(),
            fow_grid,
            projected_shroud,
            particle_systems,
            laser_beams,
            scene_lines,
            camera_fade,
            projectile_streams,
            projectiles,
            floating_texts,
            world_anims,
            world_env,
            gameworld_overlay_stamped: 0,
            gameworld_appended: 0,
            gameworld_rebuilt: 0,
            gameworld_primary_objects: false,
        };
        #[cfg(feature = "game_client")]
        if let Some(content) = &logic.receiving_module_content {
            frame.selected_portraits = frame.freeze_selected_portraits(content);
            frame.selected_production_images = frame.freeze_selected_production_images(content);
        }
        #[cfg(feature = "game_client")]
        {
            frame.surface_motion = frame.freeze_surface_motion(previous);
        }
        frame.stamp_restrict_a(logic);
        // Wave 500: named damage/death/bone FX residual → particle observe list.
        let _ = frame.append_object_fx_particles();
        frame
    }

    fn freeze_victory(&mut self, logic: &GameLogic, victory: VictoryObservation) {
        self.match_over = victory.match_over;
        if let Some(outcome) = victory.outcome {
            self.victory_label = Some(format!("{outcome:?}"));
            let winner = match outcome {
                crate::game_logic::VictoryCondition::Winner(id) => Some(id),
                _ => None,
            };
            self.events.push(PresentationEvent::Victory {
                winner_player: winner,
            });
            self.victory_summary = Some(logic.build_victory_summary(winner));
        }
        self.defeated_player_ids = logic.peek_defeat_events().to_vec();
        self.alliance_events = logic.peek_alliance_events().to_vec();
    }

    /// Lightweight fingerprint for dual-run presentation determinism.
    pub fn presentation_hash(&self) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut h = DefaultHasher::new();
        self.camera_follow_object_id.hash(&mut h);
        if let Some(facts) = self.camera_follow_facts {
            facts.id.hash(&mut h);
            facts.position.to_array().map(f32::to_bits).hash(&mut h);
            facts.airborne_orientation.map(f32::to_bits).hash(&mut h);
        }
        self.receiving_science_player.hash(&mut h);
        self.frame.0.hash(&mut h);
        self.objects.len().hash(&mut h);
        for o in &self.objects {
            o.id.0.hash(&mut h);
            o.template_name.hash(&mut h);
            o.team.hash(&mut h);
            o.health_current.to_bits().hash(&mut h);
            o.selected.hash(&mut h);
            o.destroyed.hash(&mut h);
            o.drawable_hidden.hash(&mut h);
            o.fow_visibility.visibility_alpha.to_bits().hash(&mut h);
            o.fow_visibility.is_explored.to_bits().hash(&mut h);
            o.drawable_shroud.hash(&mut h);
            o.can_disguise_as_team.hash(&mut h);
            o.friendly_stealth_opacity.to_bits().hash(&mut h);
            o.friendly_stealth_opacity_max.to_bits().hash(&mut h);
            o.drawable_fade_mode.hash(&mut h);
            o.drawable_fade_start_frame.hash(&mut h);
            o.drawable_fade_frames.hash(&mut h);
            o.gaining_subdual.hash(&mut h);
        }
        // This transient source can diverge from the GameWorld-primary object
        // roster during deferred death, so include the direct visual identity
        // in the deterministic presentation fingerprint as well.
        self.direct_host_drawables.len().hash(&mut h);
        for drawable in &self.direct_host_drawables {
            drawable.object.id.0.hash(&mut h);
            drawable.visual_template_name.hash(&mut h);
            drawable.debris_model_override.hash(&mut h);
            drawable.visual_mesh_scale.to_bits().hash(&mut h);
            drawable.resident.hash(&mut h);
            drawable.object.position.x.to_bits().hash(&mut h);
            drawable.object.position.y.to_bits().hash(&mut h);
            drawable.object.position.z.to_bits().hash(&mut h);
            drawable.object.orientation.to_bits().hash(&mut h);
            drawable.object.destroyed.hash(&mut h);
            drawable.object.drawable_shroud.hash(&mut h);
            drawable.object.can_disguise_as_team.hash(&mut h);
            drawable
                .object
                .friendly_stealth_opacity
                .to_bits()
                .hash(&mut h);
            drawable
                .object
                .friendly_stealth_opacity_max
                .to_bits()
                .hash(&mut h);
        }
        self.local_supplies.hash(&mut h);
        self.match_over.hash(&mut h);
        self.fow_shell_bypass.hash(&mut h);
        self.in_replay_game.hash(&mut h);
        self.logic_steps_run.hash(&mut h);
        self.logic_steps_budget_hit.hash(&mut h);
        self.logic_steps_accumulated_seconds.to_bits().hash(&mut h);
        self.known_template_names.len().hash(&mut h);
        for n in self.known_template_names.iter() {
            n.hash(&mut h);
        }
        self.fow_grid.content_fingerprint().hash(&mut h);
        self.projected_shroud.content_fingerprint().hash(&mut h);
        self.local_player_id.hash(&mut h);
        match self.local_team {
            Team::USA => 0u8,
            Team::China => 1u8,
            Team::GLA => 2u8,
            Team::Neutral => 3u8,
        }
        .hash(&mut h);
        self.players.len().hash(&mut h);
        for p in &self.players {
            p.id.hash(&mut h);
            p.name.hash(&mut h);
            match p.team {
                Team::USA => 0u8,
                Team::China => 1u8,
                Team::GLA => 2u8,
                Team::Neutral => 3u8,
            }
            .hash(&mut h);
            p.is_alive.hash(&mut h);
            (p.id == self.local_player_id).hash(&mut h);
            p.is_ai.hash(&mut h);
            p.color_rgb.0.hash(&mut h);
            p.color_rgb.1.hash(&mut h);
            p.color_rgb.2.hash(&mut h);
        }
        self.laser_beams.len().hash(&mut h);
        for beam in &self.laser_beams {
            beam.beam_index.hash(&mut h);
            beam.from_id.0.hash(&mut h);
            beam.to_id.0.hash(&mut h);
            beam.segments.len().hash(&mut h);
            beam.scroll_offset.to_bits().hash(&mut h);
        }
        self.scene_lines.len().hash(&mut h);
        for line in &self.scene_lines {
            line.start.0.to_bits().hash(&mut h);
            line.start.1.to_bits().hash(&mut h);
            line.start.2.to_bits().hash(&mut h);
            line.end.0.to_bits().hash(&mut h);
            line.end.1.to_bits().hash(&mut h);
            line.end.2.to_bits().hash(&mut h);
            line.width.to_bits().hash(&mut h);
            line.texture_name.hash(&mut h);
        }
        self.floating_texts.len().hash(&mut h);
        for ft in &self.floating_texts {
            ft.kind.hash(&mut h);
            ft.text.hash(&mut h);
            ft.amount.hash(&mut h);
            ft.spawn_frame.hash(&mut h);
            ft.source_id.0.hash(&mut h);
            ft.position.x.to_bits().hash(&mut h);
            ft.position.y.to_bits().hash(&mut h);
            ft.position.z.to_bits().hash(&mut h);
        }
        self.world_anims.len().hash(&mut h);
        for wa in &self.world_anims {
            wa.template.hash(&mut h);
            wa.spawn_frame.hash(&mut h);
            wa.crate_id.0.hash(&mut h);
            wa.picker_id.0.hash(&mut h);
            wa.display_time_seconds.to_bits().hash(&mut h);
        }
        self.world_env.map_name.hash(&mut h);
        self.world_env.has_map_metadata.hash(&mut h);
        self.world_env.map_object_count.hash(&mut h);
        h.finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LiveTerrainDecalSpec {
    /// Owning object for `-interpolate` anchor correction.
    pub object_id: crate::game_logic::ObjectId,
    pub texture: String,
    pub radius: f32,
    pub position: [f32; 3],
    pub color: [u8; 3],
    pub opacity: f32,
}

/// Freeze the existing per-frame terrain decal roster without choosing a
/// projected-shadow manager. The receiving client applies it through its own
/// borrowed DrawableWorld at the render boundary.
pub(crate) fn live_terrain_decal_specs(
    objects: &[RenderableObject],
    local_team: crate::game_logic::Team,
) -> Vec<LiveTerrainDecalSpec> {
    use crate::game_logic::host_battlemaster::{
        TERRAIN_DECAL_NONE, TERRAIN_DECAL_SHADOW_TEXTURE,
        leftover_infantry_horde_decal_size_or_bbox, terrain_decal_texture_name,
    };
    let mut specs = Vec::new();
    for obj in objects {
        if obj.terrain_decal_type == TERRAIN_DECAL_NONE || obj.terrain_decal_opacity <= 0.0 {
            continue;
        }
        if obj.terrain_decal_type == TERRAIN_DECAL_SHADOW_TEXTURE
            && obj.team != local_team
            && obj.team != crate::game_logic::Team::Neutral
        {
            continue;
        }
        let texture = terrain_decal_texture_name(obj.terrain_decal_type);
        if texture.is_empty() {
            continue;
        }
        let size = if obj.terrain_decal_size > 0.0 {
            obj.terrain_decal_size
        } else {
            // C++ W3DProjectedShadow::addDecal: bbox Extent*2 when ShadowSize 0.
            leftover_infantry_horde_decal_size_or_bbox(
                0.0,
                0.0,
                obj.selection_radius,
                obj.selection_radius,
            )
        };
        if size <= 0.0 {
            continue;
        }
        let color = match obj.terrain_decal_type {
            5 => [255, 210, 64],
            7 => [64, 220, 96],
            TERRAIN_DECAL_SHADOW_TEXTURE => [16, 16, 16],
            _ => [255, 255, 255],
        };
        specs.push(LiveTerrainDecalSpec {
            object_id: obj.id,
            texture: texture.to_owned(),
            radius: size * 0.5,
            position: [obj.position.x, obj.position.y, obj.position.z],
            color,
            opacity: obj.terrain_decal_opacity,
        });
    }
    specs
}

#[cfg(test)]
mod sw_hud_tests {
    use super::*;
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{
        GameLogic, KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team,
        ThingTemplate,
    };
    fn sw_module(
        template: &str,
        power: SpecialPowerType,
        shared: bool,
    ) -> SpecialPowerModuleMetadata {
        SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: Some("ModuleTag_SpecialPower".into()),
            module_kind: SpecialPowerModuleKind::OclSpecialPower,
            special_power_template: template.into(),
            special_power_template_id: 1,
            command_power: Some(power),
            reload_time_frames: 9000,
            required_science: None,
            public_timer: true,
            shared_n_sync: shared,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
        }
}

    #[test]
    fn science_grant_registers_paused_shared_timer_only_once() {
        fn world() -> (GameLogic, crate::game_logic::ObjectId) {
            let mut world = GameLogic::new();
            world.add_player(Player::new(0, Team::USA, "Owner", true));
            let mut template = ThingTemplate::new("ScienceTimerStructure");
            template.add_kind_of(KindOf::Structure).set_health(4000.0);
            let mut module = sw_module("ScienceTimer", SpecialPowerType::ScudStorm, true);
            module.required_science = Some("SCIENCE_TestTimer".into());
            module.starts_paused = true;
            template.special_power_modules.push(module);
            world.templates.insert(template.name.clone(), template);
            let id = world.create_object_for_player("ScienceTimerStructure", 0, glam::Vec3::ZERO).unwrap();
            (world, id)
        }
        let (mut first, id) = world();
        let (mut second, peer_id) = world();
        assert_eq!(id, peer_id);
        assert!(PresentationFrame::try_build_from_logic(&mut first, 0).unwrap().superweapon_timers().is_empty());
        assert!(first.unlock_team_science(Team::USA, "SCIENCE_TestTimer"));
        assert_eq!(first.host_object(id).unwrap().authored_special_power_timers[&0].1, 2);
        let frame = PresentationFrame::try_build_from_logic(&mut first, 0).unwrap();
        assert!(frame.superweapon_timers().iter().any(|row| row.template_name == "ScienceTimer" && row.ready));
        first.script_pause_special_power_countdown(id, &SpecialPowerType::ScudStorm, false);
        first.script_pause_special_power_countdown(id, &SpecialPowerType::ScudStorm, false);
        assert!(first.consume_special_power_charge_for(id, &SpecialPowerType::ScudStorm));
        first.script_pause_special_power_countdown(id, &SpecialPowerType::ScudStorm, true);
        assert!(!first.unlock_team_science(Team::USA, "SCIENCE_TestTimer"));
        assert!(first.script_add_special_power_countdown(id, &SpecialPowerType::ScudStorm, 10));
        assert_eq!(first.host_object(id).unwrap().special_power_countdown_seconds(&SpecialPowerType::ScudStorm), 310.0);
        assert_eq!(first.host_object(id).unwrap().authored_special_power_timers[&0].1, 1);
        let frame = PresentationFrame::try_build_from_logic(&mut first, 0).unwrap();
        assert_eq!(frame.superweapon_timers().iter().find(|row| row.template_name == "ScienceTimer").unwrap().remaining, 300.0);
        assert!(PresentationFrame::try_build_from_logic(&mut second, 0).unwrap().superweapon_timers().is_empty());
    }

    fn spawn_sw(
        logic: &mut GameLogic,
        name: &str,
        owner: u32,
        power: SpecialPowerType,
        shared: bool,
        object_remaining: f32,
    ) -> crate::game_logic::ObjectId {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSSuperweapon)
            .set_health(4000.0);
        let generated_name;
        let template_name = if shared {
            "SuperweaponSharedParticle"
        } else {
            generated_name = format!("Superweapon{name}");
            &generated_name
        };
        tpl.special_power_modules.push(sw_module(
            template_name,
            power.clone(),
            shared,
        ));
        logic.templates.insert(name.into(), tpl);
        let id = logic
            .create_object_for_player(name, owner, glam::Vec3::ZERO)
            .expect("sw");
        if let Some(o) = logic.host_object_mut(id) {
            o.status.under_construction = false;
            o.construction_percent = 1.0;
            o.authored_special_power_timers.entry(0).or_default().0 = object_remaining;
            o.authored_public_timer_registered.insert(0);
            o.special_power_cooldown_remaining = object_remaining;
            o.special_power_ready = object_remaining <= 0.0;
        }
        id
    }

    #[test]
    fn superweapon_strip_iterates_all_players_with_enemy_color() {
        // C++ InGameUI.cpp:3503 iterates MAX_PLAYER_COUNT so enemy rows
        // draw in SuperweaponInfo.m_color (player color).
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "USA", true);
        local.alliance_team = 0;
        local.color_rgb = (0x22, 0x44, 0xCC);
        local.apply_faction_intrinsic_sciences();
        logic.add_player(local);
        let mut enemy = Player::new(1, Team::China, "China", false);
        enemy.alliance_team = 1;
        enemy.color_rgb = (0xCC, 0x22, 0x22);
        enemy.apply_faction_intrinsic_sciences();
        logic.add_player(enemy);

        spawn_sw(
            &mut logic,
            "LocalPuc",
            0,
            SpecialPowerType::ParticleCannon,
            false,
            30.0,
        );
        spawn_sw(
            &mut logic,
            "EnemyNuke",
            1,
            SpecialPowerType::NuclearMissile,
            false,
            90.0,
        );

        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let local_row = frame
            .superweapon_timers
            .iter()
            .find(|t| t.template_name == "SuperweaponLocalPuc")
            .expect("local PUC row");
        assert!(
            !local_row.name.contains("Enemy"),
            "local row must stay unadorned: {}",
            local_row.name
        );
        // Select the enemy nuke row by its player-specific power key.
        let enemy_row = frame
            .superweapon_timers
            .iter()
            .find(|t| t.power_key == "NuclearMissile#1")
            .expect("enemy nuke row");
        assert!(
            enemy_row.name.contains("Enemy"),
            "enemy row {}",
            enemy_row.name
        );
        assert!(
            enemy_row.name.contains("#CC2222"),
            "player color on enemy row {}",
            enemy_row.name
        );
        assert_eq!(enemy_row.power_key, "NuclearMissile#1");
        assert!(
            (enemy_row.remaining - 90.0).abs() < 0.5,
            "enemy remaining {}",
            enemy_row.remaining
        );
    }

    #[test]
    fn shared_nsync_rows_use_each_owning_players_ready_frame() {
        // C++ SpecialPowerModule.cpp:756-765: a SharedNSync row's remaining
        // time is its owning player's ready frame, not the local player's.
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "USA", true);
        local.alliance_team = 0;
        local.apply_faction_intrinsic_sciences();
        local.authored_special_power_timers.insert("superweaponsharedparticle".into(), 11.0);
        logic.add_player(local);
        let mut enemy = Player::new(1, Team::USA, "Enemy", false);
        enemy.alliance_team = 1;
        enemy.apply_faction_intrinsic_sciences();
        enemy.authored_special_power_timers.insert("superweaponsharedparticle".into(), 77.0);
        logic.add_player(enemy);
        spawn_sw(&mut logic, "LocalPuc", 0, SpecialPowerType::ParticleCannon, true, 1.0);
        spawn_sw(&mut logic, "EnemyPuc", 1, SpecialPowerType::ParticleCannon, true, 1.0);

        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let remaining = |key: &str| {
            frame
                .superweapon_timers
                .iter()
                .find(|t| t.power_key == key)
                .unwrap_or_else(|| panic!("{key} row"))
                .remaining
        };
        assert!((remaining("ParticleCannon") - 11.0).abs() < 1e-5);
        assert!(
            (remaining("ParticleCannon#1") - 77.0).abs() < 1e-5,
            "enemy remaining must come from player 1's shared frame"
        );
    }

    #[test]
    fn ownerless_public_timer_uses_only_the_unique_living_faction_player() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        logic.add_player(Player::new(1, Team::USA, "Same faction", false));
        let ownerless = spawn_sw(
            &mut logic, "LegacyTimer", 0, SpecialPowerType::ParticleCannon, false, 17.0,
        );
        logic.host_object_mut(ownerless).unwrap().owner_player_id = None;
        spawn_sw(
            &mut logic, "OwnedTimer", 1, SpecialPowerType::ParticleCannon, false, 29.0,
        );

        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert_eq!(frame.superweapon_timers.len(), 1);
        assert_eq!(frame.superweapon_timers[0].template_name, "SuperweaponOwnedTimer");
        assert_eq!(frame.superweapon_timers[0].remaining, 29.0);

        logic.get_player_mut(1).unwrap().is_alive = false;
        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert_eq!(frame.superweapon_timers.len(), 2);
        let legacy = frame.superweapon_timers.iter()
            .find(|timer| timer.template_name == "SuperweaponLegacyTimer").unwrap();
        assert_eq!(legacy.power_key, "ParticleCannon");
        assert_eq!(legacy.remaining, 17.0);
    }

    #[test]
    fn shared_nsync_uses_player_shared_ready_frame_not_object_min() {
        // C++ SpecialPowerModule::getReadyFrame (SpecialPowerModule.cpp:756-765)
        // returns Player::getOrStartSpecialPowerReadyFrame when SharedNSync.
        // Two CCs with 10s/90s object timers must not min() to 10s.
        let mut logic = GameLogic::new();
        let mut p = Player::new(0, Team::USA, "USA", true);
        p.apply_faction_intrinsic_sciences();
        p.authored_special_power_timers.insert("superweaponsharedparticle".into(), 45.0);
        logic.add_player(p);

        spawn_sw(
            &mut logic,
            "PucA",
            0,
            SpecialPowerType::ParticleCannon,
            true,
            10.0,
        );
        spawn_sw(
            &mut logic,
            "PucB",
            0,
            SpecialPowerType::ParticleCannon,
            true,
            90.0,
        );

        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let rows: Vec<_> = frame
            .superweapon_timers
            .iter()
            .filter(|t| t.template_name == "SuperweaponSharedParticle")
            .collect();
        assert_eq!(
            rows.len(),
            1,
            "SharedNSync is one row per player (InGameUI.cpp:3684): {:?}",
            rows.iter().map(|t| &t.name).collect::<Vec<_>>()
        );
        assert!(
            (rows[0].remaining - 45.0).abs() < 0.01,
            "shared ready frame 45, not object min 10: {}",
            rows[0].remaining
        );
        assert!(!rows[0].ready);
    }

    #[test]
    fn two_nonshared_pucs_emit_two_rows_not_min_merge() {
        let mut logic = GameLogic::new();
        let mut p = Player::new(0, Team::USA, "USA", true);
        p.apply_faction_intrinsic_sciences();
        logic.add_player(p);
        spawn_sw(
            &mut logic,
            "PucA",
            0,
            SpecialPowerType::ParticleCannon,
            false,
            10.0,
        );
        spawn_sw(
            &mut logic,
            "PucB",
            0,
            SpecialPowerType::ParticleCannon,
            false,
            90.0,
        );
        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let mut rem: Vec<f32> = frame
            .superweapon_timers
            .iter()
            .filter(|t| t.template_name.starts_with("SuperweaponPuc"))
            .map(|t| t.remaining)
            .collect();
        rem.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(rem.len(), 2, "C++ SuperweaponInfo is per-object");
        assert!((rem[0] - 10.0).abs() < 0.01, "{rem:?}");
        assert!((rem[1] - 90.0).abs() < 0.01, "{rem:?}");
    }

    #[test]
    fn script_hide_and_uc_skip_sold_keeps_row() {
        let mut logic = GameLogic::new();
        let mut p = Player::new(0, Team::USA, "USA", true);
        p.apply_faction_intrinsic_sciences();
        logic.add_player(p);
        let ready = spawn_sw(
            &mut logic,
            "PucReady",
            0,
            SpecialPowerType::ParticleCannon,
            false,
            0.0,
        );
        let hidden = spawn_sw(
            &mut logic,
            "PucHidden",
            0,
            SpecialPowerType::ParticleCannon,
            false,
            20.0,
        );
        let uc = spawn_sw(
            &mut logic,
            "PucUc",
            0,
            SpecialPowerType::ParticleCannon,
            false,
            0.0,
        );
        if let Some(o) = logic.host_object_mut(uc) {
            o.status.under_construction = true;
            o.construction_percent = 0.4;
        }
        if let Some(o) = logic.host_object_mut(ready) {
            o.status.sold = true;
            o.construction_percent = 0.999;
            o.status.under_construction = false;
        }
        logic.hide_script_superweapon_object_for_test(hidden);

        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let rows: Vec<_> = frame
            .superweapon_timers
            .iter()
            .filter(|t| t.template_name.starts_with("SuperweaponPuc"))
            .collect();
        assert_eq!(
            rows.len(),
            1,
            "UC skipped, hidden skipped, sold kept: {:?}",
            rows.iter().map(|t| t.remaining).collect::<Vec<_>>()
        );
        assert!(
            (rows[0].remaining - 0.0).abs() < 0.01,
            "sold ready PUC stays until destroy"
        );
        assert!(
            rows[0].ready,
            "C++ HUD keeps sold SuperweaponInfo; Player sold skip is fire only"
        );

        logic.set_script_superweapon_display_enabled_for_test(false);
        let hidden_frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert!(
            hidden_frame.superweapon_timers.is_empty(),
            "HideSuperweaponDisplay emits no strip"
        );
    }

    #[test]
    fn disabled_ready_puc_is_not_bold() {
        let mut logic = GameLogic::new();
        let mut p = Player::new(0, Team::USA, "USA", true);
        p.apply_faction_intrinsic_sciences();
        logic.add_player(p);
        let id = spawn_sw(
            &mut logic,
            "PucBrownout",
            0,
            SpecialPowerType::ParticleCannon,
            false,
            0.0,
        );
        if let Some(o) = logic.host_object_mut(id) {
            o.status.disabled_underpowered = true;
        }
        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let row = frame
            .superweapon_timers
            .iter()
            .find(|t| t.template_name == "SuperweaponPucBrownout")
            .expect("row");
        assert!(row.remaining <= 0.0);
        assert!(!row.ready, "brownout ready PUC is 0:00 not bold");
    }
}
