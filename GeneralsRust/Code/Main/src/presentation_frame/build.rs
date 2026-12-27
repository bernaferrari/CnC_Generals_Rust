//! Freeze the simulation for one viewer, then deliver the frame's events.
//! Each scene owns its rows, fog samples and inventory observations.
mod effects;
mod scene;

use super::*;
use effects::{freeze_events, freeze_projectile_streams, freeze_weapon_lasers};
use crate::fow_rendering::{ObjectShroudFrame, ProjectedShroudMetadata};
use crate::game_logic::{Object, RiderChangeRiderMetadata, VictoryObservation};
use generals_sim::object::ObjectShroudStatus;

/// Both immediate drawable creation and frame publication measure the
/// same world motion. Client draw callbacks use horizontal X/Z as X/Y.
pub(super) fn draw_speed_squared(v: Vec3) -> f32 {
    v.x * v.x + v.z * v.z + v.y * v.y
}

#[cfg(feature = "game_client")]
pub(super) fn draw_physics(
    logic: &GameLogic,
    obj: &Object,
    velocity: Vec3,
    speed_squared: f32,
) -> game_client::core::game_client::PresentationDrawPhysics {
    use crate::game_logic::PhysicsTurningType;
    let acceleration = obj.previous_velocity_change();
    let treads = logic.motion_rules.enhanced()
        && obj.loco_appearance == crate::game_logic::LocomotorAppearance::Treads;
    game_client::core::game_client::PresentationDrawPhysics {
        speed: speed_squared.sqrt(),
        vel_x: velocity.x,
        vel_y: velocity.z,
        accel_x: acceleration.x,
        accel_y: acceleration.z,
        is_motive: obj.is_motive(logic.frame),
        airborne: obj.is_above_terrain(),
        turning: match obj.physics_turning {
            PhysicsTurningType::TurnNegative => -1.,
            PhysicsTurningType::TurnNone => 0.,
            PhysicsTurningType::TurnPositive => 1.,
        },
        tread_pace: if treads { obj.movement.max_speed.max(0.) } else { 0. },
        tread_half: obj.geometry_info().minor_radius,
    }
}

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
    } else if enhanced && is_infantry && !is_alive {
        // The falling body only wants to know where the last blow came from.
        obj.last_damage_source.and_then(|id| logic.host_object(id)).map_or([0.; 2], |source| {
            impact_axes(source.get_position() - obj.get_position(), obj.get_orientation(), 0.1)
        })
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


/// Team-only saves can identify a local actor only when the viewer is the
/// sole active player of that faction. Playerless snapshots use their house.
fn legacy_local_team(logic: &GameLogic, viewer: u32, team: Team) -> Option<Team> {
    (logic.get_players().is_empty() || logic.unique_player_id_for_team(team) == Some(viewer))
        .then_some(team)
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
    let legacy_team = obj.owner_player_id.is_none()
        .then(|| legacy_local_team(logic, local_player_id, local_team))
        .flatten();
    visibility_for_owner(obj, facts, local_player_id, legacy_team, fow_shell_bypass)
}

fn visibility_for_owner(
    obj: &Object,
    facts: &ObjectShroudFrame<'_>,
    local_player_id: u32,
    legacy_team: Option<Team>,
    fow_shell_bypass: bool,
) -> (ObjectVisibility, ObjectShroudStatus) {
    // Radar and native drawables consume the raw status. Use the same
    // controller decision for both even when two players share a faction.
    let local = obj.owner_player_id.map_or(legacy_team == Some(obj.team), |id| id == local_player_id);
    if fow_shell_bypass || local {
        return (ObjectVisibility::FULLY_VISIBLE, ObjectShroudStatus::Clear);
    }
    // Raw partition data can be available before the first full vision pass.
    let status = facts.object_status(obj);
    let visibility = if facts.visibility_active() {
        ObjectVisibility::from_shroud_status(status)
    } else {
        ObjectVisibility::FULLY_VISIBLE
    };
    (visibility, status)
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
        obj.disguise.shown_template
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

/// Controls query membership here, so truncating to the number of
/// visible buttons can make an acquired upgrade available to buy again.
fn sorted_names<'a>(names: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut names: Vec<_> = names.cloned().collect();
    names.sort_unstable();
    names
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

fn freeze_superweapon_timers(
    logic: &GameLogic,
    local_player_id: u32,
    players: &[PresentationPlayerInfo],
    superweapon_candidates: Vec<(u64, ObjectId)>,
) -> Vec<PresentationSuperweaponTimer> {
    // PublicTimer superweapon.
    // C++ InGameUI.cpp:3503 iterates SuperweaponInfo per object; skip UC;
    // SharedNSync breaks after the first valid; honor m_superweaponHiddenByScript
    // and per-info m_hiddenByScript. Sell keeps the row until destroy.
    let mut superweapon_timers: Vec<PresentationSuperweaponTimer> = Vec::new();
    if !superweapon_candidates.is_empty() {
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
                    && obj
                        .special_powers
                        .authored_public_timer_registered
                        .contains(&module.source_index)
                    && !obj
                        .special_powers
                        .authored_public_timer_hidden_by_science
                        .contains(&module.source_index)
                {
                    modules_by_owner
                        .entry(owner)
                        .or_default()
                        .push((obj, module));
                }
            }
        }
        for info in players {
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
                    obj.special_powers
                        .authored_special_power_timers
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
                    ready: remaining <= 0.0
                        && (module.shared_n_sync || (state_pause == 0 && !obj.is_disabled())),
                    power_key: power
                        .map(|power| public_timer_power_key(power, pid, local_player_id))
                        .unwrap_or_default(),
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
    superweapon_timers
}

/// Resolve the same build targets the command handler authorizes. An empty
/// authored set (including a script clearing its last slot) is authoritative.
fn production_targets(logic: &GameLogic, producer: &Object) -> Vec<String> {
    use crate::game_logic::host_production_buildable_command_residual::factory_command_set_for_producer;

    if let Some(slots) = logic.build_command_targets(producer) {
        let mut names = Vec::with_capacity(slots.len());
        for (_, name) in slots {
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
        return names;
    }

    // Preserve missing compatibility targets as unavailable quotes. Omitting
    // the quote lets the command strip enable a button for a nonexistent unit.
    if let Some(pack) = factory_command_set_for_producer(&producer.template_name) {
        return pack.slots.iter().map(|&(_, name)| name.to_owned()).collect();
    }
    let Some(building) = &producer.building_data else {
        return Vec::new();
    };
    // With no resolved command set or known factory, quote_unit falls back
    // to the building's typed capabilities even in a partial catalog. Keep
    // only a stable prefix of borrowed names before cloning and quoting.
    const LEGACY_LIMIT: usize = 32;
    let mut names = std::collections::BinaryHeap::new();
    for (name, template) in &logic.templates {
        if !building.can_produce(template) {
            continue;
        }
        if names.len() < LEGACY_LIMIT {
            names.push(name.as_str());
        } else if let Some(mut last) = names.peek_mut()
            && name.as_str() < *last
        {
            *last = name.as_str();
        }
    }
    names.into_sorted_vec().into_iter().map(str::to_owned).collect()
}

/// Context belongs to the current selection. An idle HUD or a combat squad
/// should never trigger a world-wide prerequisite count for a random factory.
fn freeze_production_preview(
    logic: &GameLogic,
    local_player_id: u32,
    local_team: Team,
    all_ownerless: bool,
    selected: &[ObjectId],
) -> (Option<u32>, Vec<PresentationCanMakeCameo>) {
    use crate::game_logic::host_production_buildable_command_residual::CANMAKE_OK;
    use crate::game_logic::host_ui_presentation::can_make_type_help_box_message;

    let local = logic.get_player(local_player_id);
    let legacy_team = all_ownerless
        .then(|| legacy_local_team(logic, local_player_id, local_team))
        .flatten();
    let eligible = |o: &Object| {
        (o.owner_player_id == Some(local_player_id) || legacy_team == Some(o.team))
            && (o.building_data.is_some()
                || o.is_kind_of(KindOf::Dozer)
                || o.is_kind_of(KindOf::Worker))
            && o.is_alive()
            && !o.status.destroyed
            && !o.status.sold
            && !o.status.under_construction
    };
    let producer = if local.is_some() {
        selected
            .iter()
            .filter_map(|&id| logic.host_object(id))
            .find(|o| eligible(o))
    } else if all_ownerless {
        // Playerless snapshots store selection on the actor itself.
        logic
            .host_objects()
            .registered_values()
            .find(|o| o.status.selected && !o.drawable_is_effectively_hidden() && eligible(o))
    } else {
        None
    };
    let Some(producer) = producer else {
        return (None, Vec::new());
    };
    let id = producer.id;
    let targets = production_targets(logic, producer);
    if targets.is_empty() {
        return (Some(id.0), Vec::new());
    }
    let counts = producer
        .owner_player_id
        .map(|owner| logic.production_counts(owner));
    let cameos = targets
        .into_iter()
        .map(|name| {
            let status = logic.quote_unit(id, &name, counts.as_ref());
            let template = logic.templates.get(&name);
            let is_structure = template.is_some_and(|t| t.is_kind_of(KindOf::Structure));
            // Show the player's actual price even while broke or at the queue limit.
            let build_cost = local.zip(template).map(|(player, template)| {
                logic.modified_build_cost_supplies(player.id, &name, template.build_cost.supplies)
            });
            PresentationCanMakeCameo {
                can_make: status,
                available: status == CANMAKE_OK,
                help_status: can_make_type_help_box_message(status, is_structure)
                    .map(str::to_owned),
                buildable_hidden: logic.human_control_bar_buildable_hidden(&name),
                build_cost,
                template_name: name,
            }
        })
        .collect();
    (Some(id.0), cameos)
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
        let application_assets = logic.application_assets();
        #[cfg(feature = "game_client")]
        let w3d_ghost_scene = Some(super::ghosts::freeze_owned_scene(logic, local_player_id));
        // Shell maps render fully visible background scenes (C++ parity).
        let fow_shell_bypass = logic.isInShellGame();
        // Local force: always present own-team objects fully visible.
        // C++ always draws the controlling player's units; host FOW membership can
        // miss builders when sight_range / ObjectManager dual-world is incomplete.
        let local_team = super::live_draw_source::receiving_local_team(logic, local_player_id);
        let world_env =
            PresentationWorldEnv::from_receiving_logic(logic, runtime_heightmap);
        // Freeze team base proximity once (camera snap / host residual).
        let local_team_base_position = logic.team_base_position(local_team);
        let enhanced = logic.motion_rules.enhanced();
        let logic_frame = logic.frame;
        let scene::Scene {
            objects,
            direct_host_drawables,
            native_ghost_scale_sources,
            object_poses,
            fow_grid,
            disabled_only_underpowered,
            all_ownerless,
            superweapon_candidates,
            emoticon_candidates,
        } = scene::freeze(
            logic,
            scene::Viewer { local_player_id, local_team, fow_shell_bypass, is_night: world_env.is_night },
            application_assets.as_deref(),
            storage,
            previous,
        );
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
            use crate::game_logic::host_rank_ui::{RankSkillState, rank_progress_percent_residual};
            let gameplay = logic.world_services.common().ini.gameplay_defs.read();
            let ranks = &gameplay.rank;
            let state = RankSkillState {
                rank_level: local_rank_level,
                skill_points: local_skill_points,
                science_purchase_points: local_science_purchase_points,
                level_up: local_rank_level.checked_add(1).and_then(|level| i32::try_from(level).ok()).and_then(|level| ranks.get_rank_info(level)).map(|r| r.skill_points_needed).unwrap_or(i32::MAX),
                level_down: i32::try_from(local_rank_level).ok().and_then(|level| ranks.get_rank_info(level)).map(|r| r.skill_points_needed).unwrap_or(0),
            };
            rank_progress_percent_residual(&state)
        };
        let local_unlocked_sciences =
            sorted_names(local.into_iter().flat_map(|p| &p.unlocked_sciences));
        let local_queued_upgrades =
            sorted_names(local.into_iter().flat_map(|p| &p.queued_upgrades));
        let local_completed_upgrades =
            sorted_names(local.into_iter().flat_map(|p| &p.completed_upgrades));

        let superweapon_timers = freeze_superweapon_timers(
            logic, local_player_id, &players, superweapon_candidates,
        );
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

        let (can_make_producer_id, can_make_cameos) = freeze_production_preview(
            logic, local_player_id, local_team, all_ownerless, &selected,
        );

        // Combat particle: freeze host registry for client/presentation observe.
        let particle_systems: Vec<PresentationParticleSystem> = logic
            .combat_particles()
            .systems_in_id_order()
            .map(PresentationParticleSystem::from_combat_entry)
            .collect();

        let laser_beams = freeze_weapon_lasers(logic);

        // Logic-only builders have no presentation owner. Native publication
        // appends its receiving client's completed renderer lines explicitly.
        let scene_lines: Vec<PresentationSceneLine> = Vec::new();


        // Waypoint drawing belongs to the receiving terrain/render operation.
        // A logic-only freeze must not publish an empty global device frame.

        let projectile_streams = freeze_projectile_streams(logic);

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

        // InGameUI floating text + MoneyPickUp Anim2D: freeze host registries.
        let mut floating_texts = collect_presentation_floating_texts(logic);
        // Active host emoticons → floating-text residual (presentation-only).
        for (_, obj_id) in emoticon_candidates {
            let Some(obj) = logic.host_object(obj_id) else {
                continue;
            };
            let pos = obj.get_position();
            floating_texts.push(PresentationFloatingText::from_parts(
                PresentationFloatingTextKind::Emoticon,
                obj.emoticon.name.clone(),
                obj.emoticon.name.clone(),
                glam::Vec3::new(pos.x, pos.y + 12.0, pos.z),
                (255, 255, 200, 255),
                0,
                logic_frame,
                obj.id,
            ));
        }
        let world_anims = collect_presentation_world_anims(logic);

        let (events, eva_delivery) = freeze_events(logic, discharges);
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
        let templates = logic.presentation_templates();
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
            notices: super::notices::MatchNotices::read(logic, local_player_id),
            can_make_cameos,
            can_make_producer_id,
            builders_queue: enhanced,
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
            // Freeze visual speed into presentation snapshot.
            visual_speed_multiplier: logic.visual_speed_multiplier(),
            // Freeze script default camera.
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
            // Freeze replay mode into presentation snapshot.
            in_replay_game: logic.isInReplayGame(),
            // Freeze fixed-step diagnostics.
            logic_steps_run: logic.fixed_step_diagnostics().steps_run as u32,
            logic_steps_budget_hit: logic.fixed_step_diagnostics().budget_hit,
            logic_steps_accumulated_seconds: logic
                .fixed_step_diagnostics()
                .accumulated_time_seconds,
            // Freeze template name keys for presentation-owned contains.
            known_template_names: templates.names,
            #[cfg(gpui_menu_native)]
            hud_templates: templates.hud,
            #[cfg(gpui_menu_native)]
            hud_definitions: super::HudDefinitions {
                upgrades: logic.upgrade_definitions.clone(),
                sciences: logic.receiving_module_content.as_ref().map(|content| content.science_facts()),
            },
            #[cfg(feature = "game_client")]
            airborne: super::environment::visible_air(logic, &fow_grid),
            #[cfg(feature = "game_client")]
            nuclear_bursts: super::environment::visible_bursts(logic, &fow_grid),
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
        // Named damage/death/bone FX residual → particle observe list.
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
        infantry_horde_decal_size_or_bbox, terrain_decal_texture_name,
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
            infantry_horde_decal_size_or_bbox(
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
mod sw_hud_tests;
