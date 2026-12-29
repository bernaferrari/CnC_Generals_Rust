// C++ ownership: Weapon.cpp fire acceptance, authored effects, and delayed-shot queues.

pub use generals_sim::combat::DamageEvent;

use crate::game_logic::projectile_definitions::{ProjectileDefinitions, ProjectileProfile};
use crate::game_logic::weapon_bootstrap::{HostProjectileFlight, HostProjectileLifecycle};
use crate::read_or_recover;
use generals_sim::weapon::WeaponDeliveryDecision;

#[derive(Debug, Clone)]
pub(in crate::game_logic) enum ProjectileDetonationSource {
    VirtualProjectile(VirtualProjectileImpact),
    Object {
        id: ObjectId,
        generation: u64,
        epoch: u64,
        pre_physics_pose: Option<glam::Mat4>,
        weapon_key: String,
        primary_damage_radius: f32,
    },
}

#[derive(Debug, Clone)]
pub(in crate::game_logic) struct VirtualProjectileImpact {
    pub id: ObjectId,
    pub controller: Option<u32>,
    pub layer: u8,
    pub pose: glam::Mat4,
    pub primary_damage_radius: f32,
    pub team: crate::game_logic::Team,
    pub veterancy: crate::game_logic::VeterancyLevel,
    pub velocity: Vec3,
}

impl VirtualProjectileImpact {
    fn capture(projectile: &Projectile) -> Self {
        let position = projectile.position;
        let pose = projectile
            .dumb_flight_transform(position)
            .unwrap_or_else(|| {
                projectile.velocity.try_normalize().map_or_else(
                    || glam::Mat4::from_translation(position),
                    |direction| projectile_forward_transform(position, direction),
                )
            });
        Self {
            id: projectile.id,
            controller: projectile.source_owner_player_id,
            layer: projectile.flight_runtime.layer,
            pose,
            primary_damage_radius: projectile.explosion_radius,
            team: projectile.source_team,
            veterancy: projectile.source_veterancy,
            velocity: projectile.velocity,
        }
    }
}

/// The Weapon::handleProjectileDetonation effects that precede warhead damage.
#[derive(Debug, Clone)]
pub struct ProjectileImpactFx {
    pub position: Vec3,
    pub(in crate::game_logic) detonation_source: ProjectileDetonationSource,
    pub target_id: Option<ObjectId>,
    pub detonation_fx_name: String,
    pub detonation_ocl_name: String,
}

impl ProjectileImpactFx {
    fn weapon_detonation(
        projectile: &Projectile,
        position: Vec3,
        target_id: Option<ObjectId>,
        pre_physics_pose: Option<glam::Mat4>,
    ) -> Option<Self> {
        // The launch rank can leave both names empty while the live actor's
        // detonation rank has an authored list. Deliver its weapon identity.
        let has_authored_source = projectile.projectile_actor_birth.is_some()
            && !projectile.historic_weapon_key.is_empty();
        if !has_authored_source
            && projectile.detonation_fx_name.is_empty()
            && projectile.detonation_ocl_name.is_empty()
        {
            return None;
        }
        let id = projectile.id;
        let detonation_source = match projectile.projectile_actor_birth {
            Some((generation, epoch)) => ProjectileDetonationSource::Object {
                id,
                generation,
                epoch,
                pre_physics_pose,
                weapon_key: projectile.historic_weapon_key.to_ascii_lowercase(),
                primary_damage_radius: projectile.explosion_radius,
            },
            None => ProjectileDetonationSource::VirtualProjectile(
                VirtualProjectileImpact::capture(projectile),
            ),
        };
        Some(Self {
            position,
            detonation_source,
            target_id,
            detonation_fx_name: projectile.detonation_fx_name.clone(),
            detonation_ocl_name: projectile.detonation_ocl_name.clone(),
        })
    }
}

/// Ordered receiving Object::onDie callbacks for a projectile with no registered Body.
pub(in crate::game_logic) struct VirtualProjectileDeath {
    pub projectile: VirtualProjectileImpact,
    pub effects: Vec<ProjectileDieEffect>,
}

#[derive(Debug, Clone)]
pub(in crate::game_logic) enum ProjectileDieEffect {
    Fx {
        name: String,
        audio: Option<String>,
        orient_to_object: bool,
    },
    Ocl(String),
}

/// C++ `Weapon::fireWeaponTemplate` fire-time authored effects.  `FireFX` and
/// `FireOCL` run when the shot is accepted, before the projectile needs a live
/// target, so they are kept separately from projectile impact events.
#[derive(Debug, Clone)]
pub struct WeaponFireOcl {
    pub origin: Vec3,
    pub shooter_id: ObjectId,
    pub target_id: Option<ObjectId>,
    pub target_position: Option<Vec3>,
    pub weapon_speed: f32,
    pub primary_damage_radius: f32,
    pub source_team: crate::game_logic::Team,
    pub source_veterancy: crate::game_logic::VeterancyLevel,
    pub source_orientation: f32,
    /// Launching body velocity in world units per second.
    pub source_velocity: Vec3,
    /// C++ Weapon.ini `FireFX` selected for the source's frozen veterancy.
    pub fire_fx_name: String,
    pub fire_ocl_name: String,
}

/// Combat system manager
#[derive(Debug)]
pub struct CombatSystem {
    pub(crate) fire_sound_loop_events:
        crate::game_logic::host_fire_sound_loop_log::FireSoundLoopEvents,
    projectiles: generals_sim::combat::projectile_arena::ProjectileArena,
    shots: generals_sim::combat::ShotQueue,
    /// Impacts carrying ProjectileDetonationFX (drained by GameLogic).
    impact_fx: Vec<ProjectileImpactFx>,
    /// C++ TheRadar->tryUnderAttackEvent victims from this projectile pass.
    pending_under_attack: Vec<ObjectId>,
    /// Victims whose HP hit zero this projectile/splash pass; world tick runs onDie.
    pending_on_die: Vec<ObjectId>,
    /// Parsed fire-time FX/OCL references accepted with queued projectile shots.
    fire_ocl: Vec<WeaponFireOcl>,
    /// Effective GameData retention admitted by this receiving match.
    historic_damage_limit: u32,
    /// Same-template impact history and pending bonuses belong to this match.
    historic_bonus: generals_sim::combat::historic_damage::HistoricDamageHistory,
}

/// C++ `WeaponTemplate::getProjectileTemplate()==NULL` (empty / `NONE`).
pub(in crate::game_logic) fn is_projectileless_object_name(name: &str) -> bool {
    let n = name.trim();
    n.is_empty() || n.eq_ignore_ascii_case("NONE")
}

#[cfg(test)]
fn queue_live_projectileless_delayed(
    combat: &mut CombatSystem,
    when: u32,
    pending: PendingProjectile,
    damage_pos: Vec3,
    damage_id: Option<ObjectId>,
) {
    combat.shots.defer(LiveProjectilelessDelayedDamage::new(
        when, pending, damage_pos, damage_id,
    ));
}

/// Weapon.cpp:1197–1470. Projectile and projectileless impacts carry the
/// same accepted damage settings. Movement, ownership and FX are delivery-specific.
fn apply_pending_payload(projectile: &mut Projectile, pending: &PendingProjectile) {
    projectile.damage_type = pending.damage_type;
    projectile.death_type = pending.death_type;
    projectile.damage_status_type = pending.damage_status_type;
    projectile.secondary_damage = pending.secondary_damage;
    projectile.secondary_damage_radius = pending.secondary_damage_radius;
    projectile.shock_wave_amount = pending.shock_wave_amount;
    projectile.shock_wave_radius = pending.shock_wave_radius;
    projectile.shock_wave_taper_off = pending.shock_wave_taper_off;
    projectile.radius_damage_affects = pending.radius_damage_affects;
    projectile.radius_damage_angle = pending.radius_damage_angle;
    projectile.damage_at_self = pending.self_damage_position.is_some();
    projectile
        .historic_weapon_key
        .clone_from(&pending.historic_weapon_key);
    projectile.historic_bonus_time_frames = pending.historic_bonus_time_frames;
    projectile.historic_bonus_count = pending.historic_bonus_count;
    projectile.historic_bonus_radius = pending.historic_bonus_radius;
    projectile
        .historic_bonus_weapon
        .clone_from(&pending.historic_bonus_weapon);
}

/// Apply leftover delayed-damage entries whose frame has arrived to live objects.
#[cfg(test)]
pub fn apply_ready_projectileless_delayed_damage(
    combat: &mut CombatSystem,
    objects: &mut crate::game_logic::HostObjectStore,
    current_frame: u32,
    players: Option<&game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>>,
    health_events: &mut crate::game_logic::HostHealthEvents,
    ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
) {
    // Weapon.cpp:1589-1604 — dealDamageInternal then erase, continue the same
    // list walk so same-frame callback-appended due entries still fire now.
    let historic_damage_limit = combat.historic_damage_limit();
    drain_ready_projectileless_delayed(combat, current_frame, |combat, shot| {
        combat.apply_projectileless_delayed_shot(
            &shot,
            objects,
            players,
            current_frame,
            historic_damage_limit,
            health_events,
            ownership_events,
        );
    });
}

#[cfg(test)]
/// C++ WeaponStore::update delayed-damage walk: process one due entry at a time
/// so a dealDamageInternal callback can append another due entry and have it
/// run before this update returns.
pub(in crate::game_logic) fn drain_ready_projectileless_delayed(
    combat: &mut CombatSystem,
    current_frame: u32,
    mut apply: impl FnMut(&mut CombatSystem, LiveProjectilelessDelayedDamage),
) {
    let mut cursor = 0;
    while let Some(shot) = combat.take_due_projectileless_shot(current_frame, &mut cursor) {
        apply(combat, shot);
    }
}

/// Test/inspection helper: extract all currently-due entries without applying.
/// Production delivery uses [`drain_ready_projectileless_delayed`] so same-frame
/// appends still run (Weapon.cpp:1589-1604).
#[cfg(test)]
pub(in crate::game_logic) fn take_ready_projectileless_delayed_damage(
    combat: &mut CombatSystem,
    current_frame: u32,
) -> Vec<LiveProjectilelessDelayedDamage> {
    let mut ready = Vec::new();
    drain_ready_projectileless_delayed(combat, current_frame, |_combat, shot| {
        ready.push(shot);
    });
    ready
}

/// Queue a projectile for spawning. Called from Object::fire_at().
pub fn queue_projectile(combat: &mut CombatSystem, pending: PendingProjectile) {
    combat.shots.accept(pending);
}

impl CombatSystem {
    pub(in crate::game_logic) fn take_pending_projectiles(&mut self) -> Vec<PendingProjectile> {
        self.shots.take_accepted()
    }

    pub(in crate::game_logic) fn defer_projectileless_shot(
        &mut self,
        shot: LiveProjectilelessDelayedDamage,
    ) {
        self.shots.defer(shot);
    }

    pub(in crate::game_logic) fn take_due_projectileless_shot(
        &mut self,
        current_frame: u32,
        cursor: &mut usize,
    ) -> Option<LiveProjectilelessDelayedDamage> {
        self.shots.take_due(current_frame, cursor)
    }
}

/// Test helper: length of one owner's pending projectile queue.
#[cfg(test)]
pub fn pending_projectile_queue_len_for_test(combat: &CombatSystem) -> usize {
    combat.shots.accepted().len()
}

/// Test helper: clear one owner's pending projectile queue.
#[cfg(test)]
pub fn clear_pending_projectile_queue_for_test(combat: &mut CombatSystem) {
    combat.shots.clear_accepted();
}

/// Test helper: last queued projectile DamageType (fire_at → take_damage path).
#[cfg(test)]
pub fn last_pending_projectile_identity_for_test(
    combat: &CombatSystem,
) -> Option<(ObjectId, Option<ObjectId>, String)> {
    combat.shots.accepted().last().map(|shot| {
        (
            shot.shooter_id,
            shot.target_id,
            shot.historic_weapon_key.clone(),
        )
    })
}

#[cfg(test)]
pub fn last_pending_projectile_damage_type_for_test(combat: &CombatSystem) -> Option<DamageType> {
    combat.shots.accepted().last().map(|p| p.damage_type)
}

/// Test helper: last queued projectile secondary-ring amount.
#[cfg(test)]
pub fn last_pending_projectile_secondary_damage_for_test(combat: &CombatSystem) -> Option<f32> {
    combat.shots.accepted().last().map(|p| p.secondary_damage)
}

/// Test helper: leftover WeaponStore delayed-damage queue length.
#[cfg(test)]
pub fn delayed_damage_count_for_test() -> usize {
    crate::game_logic::weapon_bootstrap::with_host_weapon_store(|store| {
        store.get_delayed_damage_count()
    })
    .unwrap_or(0)
}

/// Test helper: live projectileless delayed-damage queue length.
#[cfg(test)]
pub fn live_projectileless_delayed_count_for_test(combat: &CombatSystem) -> usize {
    combat.shots.delayed().len()
}

#[cfg(test)]
pub fn last_live_projectileless_delayed_identity_for_test(
    combat: &CombatSystem,
) -> Option<(u32, ObjectId, Option<ObjectId>)> {
    combat.shots.delayed().last().map(|entry| {
        (
            entry.frame(),
            entry.pending.shooter_id,
            entry.pending.target_id,
        )
    })
}

/// C++ `TheTerrainLogic->getBridgeAttackPoints` nearer end (Weapon.cpp:819-831).
pub fn nearer_live_bridge_attack_point(from: glam::Vec3, victim: &Object) -> glam::Vec3 {
    let pos = victim.get_position();
    let half = victim.display.selection_radius.max(20.0);
    let a = glam::Vec3::new(pos.x - half, pos.y, pos.z);
    let b = glam::Vec3::new(pos.x + half, pos.y, pos.z);
    if from.distance_squared(a) <= from.distance_squared(b) {
        a
    } else {
        b
    }
}

/// C++ `Weapon.cpp:819-831`: queries `TerrainLogic::get_bridge_attack_points` for real
/// bridge abutment endpoints (respecting orientation and span) when terrain is available.
pub fn nearer_live_bridge_attack_point_with_terrain(
    from: glam::Vec3,
    victim: &Object,
    terrain: Option<&std::sync::Arc<std::sync::RwLock<gamelogic::terrain::TerrainLogic>>>,
) -> glam::Vec3 {
    if let Some(terrain_arc) = terrain {
        let guard = read_or_recover(terrain_arc);
        let mut matched: Option<(glam::Vec3, glam::Vec3)> = None;
        guard.for_each_bridge(|bridge| {
            if matched.is_none() && bridge.get_bridge_info().bridge_object_id == victim.id.0 {
                let mut info = gamelogic::terrain::BridgeAttackInfo::new();
                bridge.get_bridge_info().attack_points(&mut info);
                matched = Some((
                    glam::Vec3::new(
                        info.attack_point1.x,
                        info.attack_point1.z,
                        info.attack_point1.y,
                    ),
                    glam::Vec3::new(
                        info.attack_point2.x,
                        info.attack_point2.z,
                        info.attack_point2.y,
                    ),
                ));
            }
        });
        if let Some((p1, p2)) = matched {
            return if from.distance_squared(p1) <= from.distance_squared(p2) {
                p1
            } else {
                p2
            };
        }
    }
    nearer_live_bridge_attack_point(from, victim)
}

/// Drain all pending projectiles and spawn them into the combat system.
/// Resolves target object positions from the objects map.
/// Target expiry and projectileless travel time use the driving game's frame.
/// Explicit low-level mapless adapter. Main sessions use the receiving variant below.
#[cfg(test)]
pub fn drain_pending_projectiles(
    combat: &mut CombatSystem,
    objects: HostObjectRead<'_>,
    frame: u32,
    definitions: &crate::game_logic::projectile_definitions::ProjectileDefinitions,
) {
    let mut standalone_next = combat.projectiles.take_fixture_cursor();
    drain_pending_projectiles_with_partition(
        combat,
        objects,
        frame,
        definitions,
        None,
        &mut standalone_next,
        &game_engine::common::random_value::SessionRandom::default(),
    );
    combat.projectiles.set_fixture_cursor(standalone_next);
}

#[cfg(test)]
/// Actual Main admissions borrow the receiving partition for each path calculation.
pub(in crate::game_logic) fn drain_pending_projectiles_with_partition(
    combat: &mut CombatSystem,
    objects: HostObjectRead<'_>,
    frame: u32,
    definitions: &crate::game_logic::projectile_definitions::ProjectileDefinitions,
    partition: Option<&crate::game_logic::partition_manager::PartitionManager>,
    object_ids: &mut generals_sim::object::ObjectIds,
    random: &game_engine::common::random_value::SessionRandom,
) {
    let scene = ShotScene {
        objects,
        frame,
        definitions,
        partition,
        random,
        terrain: None,
    };
    for p in combat.take_pending_projectiles() {
        if let Some(
            MaterializedWeaponShot::ImmediateDamage(immediate)
            | MaterializedWeaponShot::Laser {
                damage: immediate, ..
            },
        ) = scene.materialize(
            combat,
            None,
            p,
            ProjectilePlacement::Flight(None),
            object_ids,
        ) {
            combat.defer_projectileless_shot(immediate);
        }
    }
}

pub(in crate::game_logic) enum ProjectilePlacement {
    /// Use the actor already born in the world, or allocate an ID when flight starts.
    Flight(Option<ObjectId>),
    AtDestination,
}

pub(in crate::game_logic) enum MaterializedWeaponShot {
    ImmediateDamage(LiveProjectilelessDelayedDamage),
    /// Projectileless authored beam: its named laser object must be born
    /// before the same shot's Body damage runs.
    Laser {
        damage: LiveProjectilelessDelayedDamage,
        target: Option<ObjectId>,
    },
    PlaceProjectile(Vec3),
}

/// Weapon.cpp:956–995 and 2602–2605 sample the height at the scattered
/// position. Detached fixtures can only supply a victim's cached elevation.
fn snap_scatter_height(
    position: &mut Vec3,
    terrain: Option<&std::sync::Arc<std::sync::RwLock<gamelogic::terrain::TerrainLogic>>>,
    layer: generals_sim::pathfinding::PathfindLayerEnum,
    fallback: Option<&Object>,
) {
    if let Some(owner) = terrain {
        let terrain = read_or_recover(owner);
        if terrain.has_height_map() {
            position.y = terrain.get_layer_height(position.x, position.z, layer, None, true);
            return;
        }
    }
    if let Some(target) = fallback
        && target.motion.surface.ground_height_from_terrain
    {
        position.y = target.motion.surface.ground_height;
    }
}

/// An object shot can lose its tracking goal while its original victim
/// still receives a countermeasure report. A table scatter replaces both.
struct ShotAim<'a> {
    victim: Option<&'a Object>,
    goal: Option<ObjectId>,
    victim_pos: Vec3,
    destination: Vec3,
    scatter_radius: f32,
}

impl<'a> ShotAim<'a> {
    fn resolve(
        shot: &PendingProjectile,
        scene: &ShotScene<'a>,
        lifecycle: Option<HostProjectileLifecycle>,
        projectileless: bool,
    ) -> Option<Self> {
        let ShotScene {
            objects,
            frame,
            terrain,
            random,
            ..
        } = *scene;
        use crate::game_logic::weapon_bootstrap::{
            HostProjectileLifecycle, scatter_aim_offset_logic, structure_scatter_aim_origin,
        };
        use generals_sim::pathfinding::PathfindLayerEnum as Layer;
        let original = shot.target_id.and_then(|id| objects.lookup(&id));
        let mut victim = original;
        let mut goal = shot.target_id;
        let mut destination = if let Some(target) = original {
            if let Some(offset) = target.get_sneaky_targeting_offset(frame) {
                victim = None;
                goal = None;
                target.get_position() + offset
            } else if target.is_kind_of(KindOf::Bridge) {
                nearer_live_bridge_attack_point_with_terrain(shot.shooter_pos, target, terrain)
            } else {
                target.get_position()
            }
        } else {
            shot.target_pos?
        };
        if matches!(
            lifecycle,
            Some(HostProjectileLifecycle::Missile {
                try_to_follow_target: false,
                ..
            })
        ) {
            goal = None;
        }
        if let Some(offset) = shot.scatter_table_offset {
            destination.x += offset.x;
            destination.z += offset.y;
            snap_scatter_height(&mut destination, terrain, Layer::Ground, original);
            victim = None;
            goal = None;
        }

        // Travel time is measured before the radius roll. A zero roll
        // consumes both draws but preserves the projectile's object goal.
        let victim_pos = destination;
        let mut scatter_radius = 0.0;
        if shot.scatter_radius > 0.0 {
            let target = goal.and(victim);
            if let Some(structure) = target.filter(|obj| obj.is_kind_of(KindOf::Structure)) {
                destination = structure_scatter_aim_origin(destination, structure.geometry_info());
            }
            let (radius, offset) = scatter_aim_offset_logic(shot.scatter_radius, random);
            scatter_radius = radius;
            destination += offset;
            let layer = target.map_or(Layer::Ground, |obj| {
                Layer::from_u32(obj.motion.pathfind_layer as u32)
            });
            snap_scatter_height(&mut destination, terrain, layer, target);
            if radius > 0.0 && !projectileless {
                goal = None;
            }
        }
        Some(Self {
            victim,
            goal,
            victim_pos,
            destination,
            scatter_radius,
        })
    }

    fn goal_object(&self) -> Option<&'a Object> {
        self.goal.and(self.victim)
    }
}

fn launch_context(p: &PendingProjectile, shooter: Option<&Object>) -> ProjectileLaunchContext {
    p.source_context
        .or_else(|| shooter.map(|source| source.projectile_launch_context(None, None)))
        .unwrap_or(ProjectileLaunchContext {
            source_team: crate::game_logic::Team::Neutral,
            projectile_team_id: None,
            source_owner_player_id: None,
            source_veterancy: crate::game_logic::VeterancyLevel::Rookie,
            source_orientation: 0.0,
            source_velocity: Vec3::ZERO,
            launch_transform: None,
            launcher_bonus_mask: 0,
        })
}

impl CombatSystem {
    /// FireOCL and muzzle FX still run if the target vanished since acceptance.
    fn emit_fire_effects(
        &mut self,
        p: &PendingProjectile,
        source_context: ProjectileLaunchContext,
    ) {
        let has_effect =
            |name: &str| !name.trim().is_empty() && !name.trim().eq_ignore_ascii_case("None");
        // C++ `Weapon::fireWeaponTemplate` handles FireFX and FireOCL at
        // acceptance independently.  In particular, a target that vanishes
        // before this deferred host queue drains must not erase its muzzle FX.
        if has_effect(&p.fire_fx_name) || has_effect(&p.fire_ocl_name) {
            self.fire_ocl.push(WeaponFireOcl {
                origin: p.shooter_pos,
                shooter_id: p.shooter_id,
                target_id: p.target_id,
                target_position: p.target_pos,
                weapon_speed: p.speed_unit.distance_per_logic_frame(p.speed),
                primary_damage_radius: p.splash_radius,
                source_team: source_context.source_team,
                source_veterancy: source_context.source_veterancy,
                source_orientation: source_context.source_orientation,
                source_velocity: source_context.source_velocity,
                fire_fx_name: p.fire_fx_name.clone(),
                fire_ocl_name: p.fire_ocl_name.clone(),
            });
        }
    }
}

impl ShotAim<'_> {
    /// Direct and delayed impacts select the same position and potential victim.
    fn damage(
        &self,
        shot: PendingProjectile,
        frame: u32,
        at_source: bool,
        hits_victim: bool,
    ) -> LiveProjectilelessDelayedDamage {
        let position = if at_source {
            shot.self_damage_position.unwrap_or(shot.shooter_pos)
        } else {
            self.victim_pos
        };
        let victim = self.goal.filter(|_| !at_source && hits_victim);
        LiveProjectilelessDelayedDamage::new(frame, shot, position, victim)
    }

    fn delivery(
        &self,
        p: &PendingProjectile,
        has_projectile_template: bool,
        frame: u32,
    ) -> WeaponDeliveryDecision {
        // C++ Weapon.cpp:998-1075: generals-sim admits projectile creation,
        // laser delivery, same-frame damage, or delayed damage. The host only
        // materializes the admitted effect; in particular, no CombatSystem dummy
        // is spawned for a projectileless shot.
        let delivery_source_pos = p.self_damage_position.unwrap_or(p.shooter_pos);
        generals_sim::weapon::evaluate_weapon_delivery(generals_sim::weapon::WeaponDeliveryFacts {
            // Weapon.cpp:397-405 resolves ProjectileObject through
            // TheThingFactory once at template load. Empty/NONE is an authored
            // projectileless weapon; a nonempty name whose receiving catalog has
            // no object/flight resolution also yields a NULL template after the
            // C++ content-error assert. It must not synthesize a flight object.
            has_projectile_template,
            is_projectile_detonation: false,
            is_laser: p.selected_weapon_is_laser,
            scatter_radius: self.scatter_radius,
            primary_damage_radius: p.splash_radius,
            secondary_damage_radius: p.secondary_damage_radius,
            damage_dealt_at_self_position: p.self_damage_position.is_some(),
            source_victim_distance: delivery_source_pos.distance(self.victim_pos),
            weapon_speed: p.speed_unit.distance_per_logic_frame(p.speed),
            victim_exists: self.goal.is_some(),
            inflict_damage: true,
            current_frame: frame,
        })
    }
}

fn flight_speed(p: &PendingProjectile, launch_pos: Vec3, flight_target: Vec3) -> f32 {
    // C++ DumbProjectileBehavior.cpp:348 ScaleWeaponSpeed (2D range
    // ratio) runs on the spawned projectile's behavior, never on a
    // projectileless shot's Weapon.cpp speed path.
    let mut flight_speed = p.speed;
    if p.scale_weapon_speed {
        let range_2d = generals_sim::weapon::center_distance_2d(
            (launch_pos.x, launch_pos.z),
            (flight_target.x, flight_target.z),
        );
        flight_speed = generals_sim::weapon::scaled_weapon_speed(
            generals_sim::weapon::WeaponSpeedScalingFacts {
                weapon_speed: p.speed,
                min_weapon_speed: p.min_weapon_speed,
                scale_weapon_speed: true,
                unmodified_attack_range: p.attack_range,
                authored_minimum_attack_range: p.min_attack_range,
                center_range: range_2d,
            },
        );
    }

    // WeaponSpeed is distance per logic frame. Normalize after scaling.
    p.speed_unit.distance_per_second(flight_speed)
}

/// Read access for one combat phase. Detached fixtures have no terrain or partition.
/// The caller retains the mutable combat, ID allocation and countermeasure owners.
pub(in crate::game_logic) struct ShotScene<'a> {
    pub objects: HostObjectRead<'a>,
    pub frame: u32,
    pub definitions: &'a ProjectileDefinitions,
    pub partition: Option<&'a crate::game_logic::partition_manager::PartitionManager>,
    pub random: &'a game_engine::common::random_value::SessionRandom,
    pub terrain: Option<&'a std::sync::Arc<std::sync::RwLock<gamelogic::terrain::TerrainLogic>>>,
}

impl ShotScene<'_> {
    /// Resolve exactly one accepted shot without draining or rearranging the queue.
    pub(in crate::game_logic) fn materialize(
        &self,
        combat: &mut CombatSystem,
        countermeasures: Option<
            &mut generals_sim::combat::countermeasures::CountermeasuresRegistry,
        >,
        p: PendingProjectile,
        placement: ProjectilePlacement,
        object_ids: &mut generals_sim::object::ObjectIds,
    ) -> Option<MaterializedWeaponShot> {
        let frame = self.frame;
        let profile = self.definitions.get(&p.projectile_object_name);
        let lifecycle = p
            .projectile_lifecycle
            .or_else(|| profile.map(|row| row.lifecycle));
        let shooter = self.objects.lookup(&p.shooter_id);
        let source = launch_context(&p, shooter);
        combat.emit_fire_effects(&p, source);
        let projectileless = is_projectileless_object_name(&p.projectile_object_name);
        let aim = ShotAim::resolve(&p, self, lifecycle, projectileless)?;
        let ProjectilePlacement::Flight(actor_id) = placement else {
            return Some(MaterializedWeaponShot::PlaceProjectile(aim.destination));
        };
        let delivery = aim.delivery(&p, !projectileless && profile.is_some(), frame);
        match delivery {
            WeaponDeliveryDecision::CreateProjectile => {
                let profile = profile?;
                let id = actor_id.unwrap_or_else(|| {
                    crate::game_logic::world_objects::allocate_live_object_id(
                        object_ids,
                        self.objects,
                        combat,
                    )
                });
                let (mut proj, valid) = self.flight(p, profile, &aim, id, source, shooter);
                report_launch_to_countermeasures(
                    &mut proj,
                    aim.victim,
                    countermeasures,
                    frame,
                    self.random,
                );
                if valid {
                    combat.projectiles.admit(proj);
                }
                None
            }
            WeaponDeliveryDecision::Laser { direct_object_hit } => {
                // A near scatter still hits the live victim. A miss or
                // coordinate shot keeps its scattered beam endpoint.
                let target = aim.goal_object().filter(|_| direct_object_hit);
                let damage_pos = target.map_or(aim.destination, Object::get_position);
                let beam_target = target.map(|object| object.id);
                let damage_id = beam_target.filter(|_| p.self_damage_position.is_none());
                Some(MaterializedWeaponShot::Laser {
                    damage: LiveProjectilelessDelayedDamage::new(frame, p, damage_pos, damage_id),
                    target: beam_target,
                })
            }
            WeaponDeliveryDecision::ImmediateDamage {
                damage_at_source,
                damage_id_is_victim,
            } => Some(MaterializedWeaponShot::ImmediateDamage(aim.damage(
                p,
                frame,
                damage_at_source,
                damage_id_is_victim,
            ))),
            WeaponDeliveryDecision::DelayedDamage {
                damage_at_source,
                damage_id_is_victim,
                damage_frame,
                ..
            } => {
                combat.shots.defer(aim.damage(
                    p,
                    damage_frame,
                    damage_at_source,
                    damage_id_is_victim,
                ));
                None
            }
        }
    }

    /// A flying projectile retains its launcher and FX even after the source dies.
    fn apply_flight_payload(
        &self,
        proj: &mut Projectile,
        p: PendingProjectile,
        source_context: ProjectileLaunchContext,
        shooter: Option<&Object>,
    ) {
        apply_pending_payload(proj, &p);
        proj.collision_geometry = self.definitions.geometry(&p.projectile_object_name);
        proj.projectile_object_name = p.projectile_object_name;
        proj.detonation_fx_name = p.detonation_fx_name;
        proj.detonation_ocl_name = p.detonation_ocl_name;
        proj.exhaust_name = p.exhaust_name;
        proj.source_team = source_context.source_team;
        proj.launcher_bonus_mask = source_context.launcher_bonus_mask;
        proj.source_projectile_team_id = source_context.projectile_team_id;
        proj.source_owner_player_id = source_context.source_owner_player_id;
        proj.source_team_instance_name = shooter
            .map(|o| o.identity.team_instance_name.clone())
            .unwrap_or_default();
        proj.source_veterancy = source_context.source_veterancy;
        proj.stream_binding = p.stream_binding;
        proj.die_on_detonate = p.die_on_detonate;
        proj.projectile_collides = p.projectile_collides;
    }

    fn flight(
        &self,
        p: PendingProjectile,
        profile: &ProjectileProfile,
        aim: &ShotAim<'_>,
        id: ObjectId,
        source_context: ProjectileLaunchContext,
        shooter: Option<&Object>,
    ) -> (Projectile, bool) {
        let projectile_lifecycle = p.projectile_lifecycle.unwrap_or(profile.lifecycle);
        let launch_pos = source_context
            .launch_transform
            .map_or(p.shooter_pos, |transform| transform.w_axis.truncate());
        let flight_target = if matches!(profile.flight, HostProjectileFlight::Dumb(_)) {
            aim.goal_object()
                .map(dumb_projectile_target_center)
                .unwrap_or(aim.destination)
        } else {
            aim.destination
        };
        let speed = flight_speed(&p, launch_pos, flight_target);
        let tracking = aim.goal.is_some()
            && matches!(
                projectile_lifecycle,
                HostProjectileLifecycle::Missile {
                    try_to_follow_target: true,
                    ..
                }
            );
        let homing = match projectile_lifecycle {
            HostProjectileLifecycle::Missile { .. } => tracking,
            lifecycle => lifecycle.follows_target(),
        };
        let mut proj = Projectile::fired(
            id,
            launch_pos,
            aim.destination,
            p.damage,
            p.splash_radius,
            p.shooter_id,
            aim.goal,
            speed,
            homing,
        );
        self.apply_flight_payload(&mut proj, p, source_context, shooter);
        proj.set_projectile_lifecycle(Some(projectile_lifecycle));
        proj.flight = Some(profile.flight.clone());
        proj.is_small_missile = profile.is_small_missile;
        // A zero WeaponSpeed does not disable an authored missile's locomotor.
        if matches!(profile.flight, HostProjectileFlight::Missile(_)) {
            proj.is_homing = tracking;
        }
        let flight_valid =
            proj.bind_authored_flight(launch_pos, flight_target, speed, |start, end| {
                self.partition
                    .and_then(|owner| owner.terrain_high_along_line(start, end))
            });
        if proj.uses_missile_object_goal()
            && let Some(target) = aim.goal_object()
        {
            // MissileAIUpdate.cpp:251–259 lifts only the initial move goal.
            // Keep the original victim position captured by bind_authored_flight.
            let facts = missile_goal_object_facts(target);
            proj.target_position = generals_sim::combat::missile_goal::missile_goal_object_on_enter(
                facts.position,
                facts.max_height_above_position,
            );
        }
        (proj, flight_valid)
    }
}

/// Weapon.cpp:1144–1155 reports at launch, including when the scattered
/// projectile has no object goal. Airborne status gates flare volleys later.
fn report_launch_to_countermeasures(
    projectile: &mut Projectile,
    target: Option<&Object>,
    registry: Option<&mut generals_sim::combat::countermeasures::CountermeasuresRegistry>,
    frame: u32,
    random: &game_engine::common::random_value::SessionRandom,
) {
    use generals_sim::combat::countermeasures;
    use generals_sim::weapon::{
        CountermeasureReportDecision, CountermeasureVictimReportFacts,
        evaluate_countermeasure_report_at_launch,
    };

    projectile.cm_reported = true;
    let (Some(target), Some(registry)) = (target, registry) else {
        return;
    };
    let facts = CountermeasureVictimReportFacts {
        has_active_countermeasures: countermeasures::aircraft_has_countermeasures_upgrade(
            &target.armament.upgrades.applied_upgrades,
        ),
        has_ai: target.has_ai_update_interface(),
        locomotor_is_supersonic: countermeasures::victim_locomotor_is_supersonic(
            target.get_cur_locomotor_set_token(),
        ),
    };
    if evaluate_countermeasure_report_at_launch(projectile.is_small_missile, Some(facts))
        == CountermeasureReportDecision::ReportAtLaunch
        && countermeasures::report_missile_for_countermeasures_named(
            registry,
            target.id,
            projectile.id,
            frame,
            facts.has_active_countermeasures,
            Some(target.identity.template_name.as_str()),
            random,
        )
    {
        projectile.frames_till_decoyed =
            frame.saturating_add(countermeasures::MISSILE_DECOY_DELAY_FRAMES);
    }
}
