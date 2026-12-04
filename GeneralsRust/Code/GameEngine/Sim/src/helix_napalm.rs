//! World-owned Helix napalm damage and firestorm geometry.

use generals_game_domain::{ObjectId, Team};
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Particle slots in C++ FirestormDynamicGeometryInfoUpdate.
pub const FIRESTORM_SYSTEMS: usize = 16;

/// Authored settings for the first visual update of a firestorm.
#[derive(Debug, Clone, Default)]
pub struct FirestormVisualDefinition {
    pub particle_systems: [Option<String>; FIRESTORM_SYSTEMS],
    pub fx_list: Option<String>,
    pub particle_offset_z: f32,
}

pub trait FirestormVisualEffects {
    fn ground_height(&self, position: Vec3) -> f32;
    fn spawn_particle(&mut self, name: &str, position: Vec3) -> Option<u32>;
    fn play_fx(&mut self, name: &str, position: Vec3);
    /// Return false only when the receiving particle owner confirms the ID expired.
    fn follow_radius(&mut self, id: u32, radius: f32) -> bool;
}

/// FirestormDynamicGeometryInfoUpdate.cpp:99–175. Geometry advances before
/// this call. The first-fire sequence precedes resizing, even on its first tick.
pub fn update_firestorm_visuals(
    definition: &FirestormVisualDefinition,
    position: Vec3,
    radius: f32,
    particle_ids: &mut [u32; FIRESTORM_SYSTEMS],
    effects_fired: &mut bool,
    effects: &mut impl FirestormVisualEffects,
) {
    if !*effects_fired {
        let ground = effects.ground_height(position);
        let effect_position = Vec3::new(position.x, ground + definition.particle_offset_z, position.z);
        for (slot, name) in particle_ids.iter_mut().zip(&definition.particle_systems) {
            if let Some(id) = name.as_deref().and_then(|name| effects.spawn_particle(name, effect_position)) {
                *slot = id;
            }
        }
        if let Some(name) = &definition.fx_list {
            effects.play_fx(name, effect_position);
        }
        *effects_fired = true;
    }
    for id in particle_ids {
        if *id != 0 && !effects.follow_radius(*id, radius) {
            *id = 0;
        }
    }
}

/// Logic frames per second (host fixed step).
pub const HELIX_NAPALM_LOGIC_FPS: f32 = 30.0;

/// Retail SpecialAbilityHelixNapalmBomb ReloadTime = 10000 ms → 300 frames.
pub const HELIX_NAPALM_RELOAD_MS: u32 = 10_000;
/// Retail SpecialAbilityHelixNapalmBomb ReloadTime = 10000 ms → 300 frames.
pub const HELIX_NAPALM_RELOAD_FRAMES: u32 = 300;
/// Retail SpecialAbilityHelixNapalmBomb RadiusCursorRadius residual.
pub const HELIX_NAPALM_RADIUS_CURSOR: f32 = 100.0;
/// Retail SpecialAbilityUpdate StartAbilityRange residual.
pub const HELIX_NAPALM_START_ABILITY_RANGE: f32 = 3.0;
/// Retail MaxSpecialObjects residual.
pub const HELIX_NAPALM_MAX_SPECIAL_OBJECTS: u32 = 1;
/// Retail NapalmBombWeapon DamageType residual.
pub const HELIX_NAPALM_DAMAGE_TYPE: &str = "EXPLOSION";
/// Retail NapalmBombWeapon DeathType residual.
pub const HELIX_NAPALM_DEATH_TYPE: &str = "EXPLODED";
/// Retail NapalmBombWeapon FireOCL residual.
pub const HELIX_NAPALM_FIRE_OCL: &str = "OCL_FirestormSmall";
/// Retail BlackNapalmBombWeapon FireOCL residual.
pub const HELIX_NAPALM_BLACK_FIRE_OCL: &str = "OCL_BlackNapalmFirestormSmall";
/// Retail FirestormSmall DelayBetweenDamageFrames residual (msec).
pub const HELIX_FIRESTORM_TICK_MS: u32 = 500;
/// Retail FirestormSmall LifetimeUpdate residual (msec).
pub const HELIX_FIRESTORM_DURATION_MS: u32 = 6_000;
/// Retail Upgrade_HelixNapalmBomb BuildCost residual.
pub const HELIX_NAPALM_UPGRADE_BUILD_COST: u32 = 800;
/// Retail Upgrade_HelixNapalmBomb BuildTime residual (seconds).
pub const HELIX_NAPALM_UPGRADE_BUILD_TIME_SEC: f32 = 20.0;
/// BuildTime 20s → 600 frames @ 30 FPS.
pub const HELIX_NAPALM_UPGRADE_BUILD_TIME_FRAMES: u32 = 600;
/// Retail SpecialAbilityHelixNapalmBomb Enum residual.
pub const HELIX_NAPALM_SPECIAL_POWER: &str = "SpecialAbilityHelixNapalmBomb";

/// Retail NapalmBombWeapon PrimaryDamage / PrimaryDamageRadius.
pub const HELIX_NAPALM_PRIMARY_DAMAGE: f32 = 75.0;
pub const HELIX_NAPALM_PRIMARY_RADIUS: f32 = 5.0;

/// Retail NapalmBombWeapon SecondaryDamage / SecondaryDamageRadius.
pub const HELIX_NAPALM_SECONDARY_DAMAGE: f32 = 40.0;
pub const HELIX_NAPALM_SECONDARY_RADIUS: f32 = 30.0;

/// Retail FirestormSmall FinalMajorRadius.
pub const HELIX_FIRESTORM_RADIUS: f32 = 90.0;
/// Retail FirestormSmall InitialMajorRadius (GeometryMajorRadius start).
pub const HELIX_FIRESTORM_INITIAL_RADIUS: f32 = 1.0;
/// Retail FirestormSmall TransitionTime = 3000 ms → 90 frames @ 30 FPS.
pub const HELIX_FIRESTORM_TRANSITION_MS: u32 = 3_000;
/// TransitionTime 3000 ms @ 30 FPS. Grow then ReverseAtTransitionTime shrink.
pub const HELIX_FIRESTORM_TRANSITION_FRAMES: u32 = 90;
/// Retail ReverseAtTransitionTime = Yes.
pub const HELIX_FIRESTORM_REVERSE_AT_TRANSITION: bool = true;
/// Retail FirestormSmall ScorchSize (placed once when directions switch).
pub const HELIX_FIRESTORM_SCORCH_SIZE: f32 = 90.0;

/// Retail FirestormSmall DamageAmount per damage frame.
pub const HELIX_FIRESTORM_DAMAGE_PER_TICK: f32 = 100.0;

/// Retail BlackNapalmFirestormSmall DamageAmount.
pub const HELIX_FIRESTORM_DAMAGE_UPGRADED: f32 = 150.0;

/// Retail DelayBetweenDamageFrames = 500 ms → 15 frames @ 30 FPS.
pub const HELIX_FIRESTORM_TICK_INTERVAL_FRAMES: u32 = 15;

/// Retail FirestormSmall LifetimeUpdate 6000 ms → 180 frames @ 30 FPS.
pub const HELIX_FIRESTORM_DURATION_FRAMES: u32 = 180;
/// C++ FirestormDynamicGeometryInfoUpdateModuleData default MaxHeightForDamage
/// (`FirestormDynamicGeometryInfoUpdate.cpp:36`). Host Y-up maps C++ Z.
pub const HELIX_FIRESTORM_MAX_HEIGHT_FOR_DAMAGE: f32 = 20.0;

/// Retail upgrade that unpauses Helix NapalmBomb special power.
pub const UPGRADE_HELIX_NAPALM_BOMB: &str = "Upgrade_HelixNapalmBomb";
/// Retail Nuke_Upgrade_HelixNukeBomb residual unlock name.
pub const UPGRADE_HELIX_NUKE_BOMB: &str = "Nuke_Upgrade_HelixNukeBomb";
/// Retail Nuke_SpecialAbilityHelixNukeBomb name residual.
pub const HELIX_NUKE_BOMB_SPECIAL_POWER: &str = "Nuke_SpecialAbilityHelixNukeBomb";

/// Retail BlackNapalm player upgrade (swaps NapalmBomb → BlackNapalmBomb weapon).
pub const UPGRADE_CHINA_BLACK_NAPALM: &str = "Upgrade_ChinaBlackNapalm";

/// Residual weapon names.
pub const NAPALM_BOMB_WEAPON: &str = "NapalmBombWeapon";
/// Retail SpecialObject projectile residual dropped by Helix NapalmBomb ability.
pub const NAPALM_BOMB_PROJECTILE: &str = "NapalmBomb";
/// Retail NapalmBomb MaxHealth residual.
pub const NAPALM_BOMB_MAX_HEALTH: f32 = 100.0;
/// Retail HeightDieUpdate TargetHeight residual.
pub const NAPALM_BOMB_HEIGHT_DIE_TARGET: f32 = 1.0;
/// Residual fall speed (world units / frame) — Host Y-up freefall peel.
pub const NAPALM_BOMB_FALL_SPEED_PER_FRAME: f32 = 4.0;
pub const BLACK_NAPALM_BOMB_WEAPON: &str = "BlackNapalmBombWeapon";

/// Drop / impact audio residual.
pub const HELIX_NAPALM_DROP_AUDIO: &str = "HelixVoiceModeNapalmBomb";
pub const HELIX_FIRESTORM_AUDIO: &str = "FireStormLoop";

/// Whether template is a residual Helix that can drop NapalmBomb.
///
/// Fail-closed: name residual. Reuses Overlord-family Helix name matrix but
/// allows TestHelix explicitly. Excludes NapalmBomb projectile objects.
pub fn is_helix_napalm_caster(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    if n.is_empty() {
        return false;
    }
    if n == "testhelix" || n == "test_helix" {
        return true;
    }
    // Projectile / bomb / firestorm objects are not the Helix vehicle.
    if n.contains("napalmbomb")
        || n.contains("napalm_bomb")
        || n.contains("firestorm")
        || n.contains("projectile")
        || n.contains("shell")
        || n.contains("gattling")
        || n.contains("propaganda")
        || n.contains("bunker")
    {
        return false;
    }
    n.contains("vehiclehelix")
        || n.contains("china_helix")
        || n.contains("chinahelix")
        || (n.contains("helix") && (n.contains("vehicle") || n.contains("china")))
}

/// Whether the Helix residual has unlocked NapalmBomb (upgrade or test host).
pub fn helix_napalm_unlocked(template_name: &str, has_upgrade: bool) -> bool {
    if !is_helix_napalm_caster(template_name) {
        return false;
    }
    let n = template_name.to_ascii_lowercase();
    // Test host residual: always unlocked for deterministic host tests.
    if n == "testhelix" || n == "test_helix" {
        return true;
    }
    has_upgrade
}

/// Instant NapalmBombWeapon area damage at distance (max of primary/secondary).
pub fn helix_napalm_blast_damage_at(distance: f32) -> f32 {
    if distance <= HELIX_NAPALM_PRIMARY_RADIUS {
        HELIX_NAPALM_PRIMARY_DAMAGE
    } else if distance <= HELIX_NAPALM_SECONDARY_RADIUS {
        HELIX_NAPALM_SECONDARY_DAMAGE
    } else {
        0.0
    }
}

/// C++ `DynamicGeometryInfoUpdate::update` major-radius lerp at `elapsed`
/// frames after activate (`DynamicGeometryInfoUpdate.cpp:115-148`).
///
/// Grow `InitialMajorRadius → FinalMajorRadius` over TransitionTime, then
/// ReverseAtTransitionTime swaps ends and shrinks. Damage scan uses this
/// current bounding-circle radius (`FirestormDynamicGeometryInfoUpdate.cpp:221-228`).
pub fn firestorm_major_radius_at(elapsed: u32) -> f32 {
    let t = HELIX_FIRESTORM_TRANSITION_FRAMES.max(1);
    let init = HELIX_FIRESTORM_INITIAL_RADIUS;
    let fin = HELIX_FIRESTORM_RADIUS;
    if elapsed <= t {
        let ratio = elapsed as f32 / t as f32;
        return init + ratio * (fin - init);
    }
    let shrink_t = elapsed - t - 1;
    if shrink_t <= t {
        let ratio = shrink_t as f32 / t as f32;
        return fin + ratio * (init - fin);
    }
    init
}

/// True once C++ `m_switchedDirections` is set (end of grow, start of shrink).
/// Scorch is placed the first frame this becomes true (`:181-187`).
#[inline]
pub fn firestorm_switched_directions(elapsed: u32) -> bool {
    HELIX_FIRESTORM_REVERSE_AT_TRANSITION && elapsed >= HELIX_FIRESTORM_TRANSITION_FRAMES
}

/// One active residual FirestormSmall damage zone from a Helix napalm drop.
#[derive(Debug, Clone, PartialEq)]
pub struct HostHelixFirestormZone {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    pub radius: f32,
    pub damage_per_tick: f32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub next_tick_frame: u32,
    pub black_napalm: bool,
    pub total_damage_applied: f32,
    pub damage_applications: u32,
    pub objects_destroyed: u32,
    /// C++ `m_switchedDirections` residual (grow finished, reverse started).
    pub switched_directions: bool,
    /// C++ `m_scorchPlaced` residual (once, when directions switch).
    pub scorch_placed: bool,
    /// Leftover `m_myParticleSystemID[MAX_FIRESTORM_SYSTEMS]`.
    pub leftover_particle_system_ids: [u32; FIRESTORM_SYSTEMS],
    /// Leftover `m_effectsFired`.
    pub leftover_effects_fired: bool,
}

impl HostHelixFirestormZone {
    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn is_due_tick(&self, current_frame: u32) -> bool {
        !self.is_expired(current_frame) && current_frame >= self.next_tick_frame
    }

    /// Current expand/reverse major radius at `current_frame`.
    pub fn current_radius(&self, current_frame: u32) -> f32 {
        firestorm_major_radius_at(current_frame.saturating_sub(self.activate_frame))
    }
}

/// Damage application plan for a single victim this tick.
#[derive(Debug, Clone, Copy)]
pub struct HostHelixFirestormHit {
    pub target_id: ObjectId,
    pub damage: f32,
    pub zone_id: u32,
}

/// Result of resolving one zone's damage tick.
#[derive(Debug, Clone)]
pub struct HostHelixFirestormTickPlan {
    pub zone_id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub hits: Vec<HostHelixFirestormHit>,
    /// Bounding-circle radius used for this damage scan.
    pub damage_radius: f32,
    /// Place reverse-at-transition scorch this tick.
    pub place_scorch: bool,
    pub scorch_size: f32,
}

/// Host residual registry for Helix NapalmBomb drops + Firestorm zones.
#[derive(Debug, Clone, Default)]
pub struct HostHelixNapalmRegistry {
    next_id: u32,
    active: Vec<HostHelixFirestormZone>,
    /// Successful napalm drops (special-power activations).
    pub drops: u32,
    /// SpecialObject NapalmBomb projectiles spawned residual.
    pub projectile_spawns: u32,
    /// Instant blast residual applications (object hits from primary/secondary).
    pub blast_hits: u32,
    /// Instant blast damage dealt (honesty).
    pub blast_damage_dealt: f32,
    /// Firestorm zones spawned.
    pub zones_spawned: u32,
    pub expirations: u32,
    pub total_fire_damage_applied: f32,
    pub fire_damage_applications: u32,
    pub objects_destroyed: u32,
    /// BlackNapalm-upgraded drops.
    pub black_napalm_drops: u32,
}

impl HostHelixNapalmRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn active_zones(&self) -> &[HostHelixFirestormZone] {
        &self.active
    }

    pub fn active_zones_mut(&mut self) -> &mut [HostHelixFirestormZone] {
        &mut self.active
    }

    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Record a residual napalm drop and spawn FirestormSmall at impact.
    pub fn record_projectile_spawn(&mut self) {
        self.projectile_spawns = self.projectile_spawns.saturating_add(1);
    }

    pub fn record_drop_and_spawn_firestorm(
        &mut self,
        source_object: ObjectId,
        source_team: Team,
        impact_pos: Vec3,
        activate_frame: u32,
        black_napalm: bool,
        blast_hits: u32,
        blast_damage: f32,
    ) -> u32 {
        self.drops = self.drops.saturating_add(1);
        self.blast_hits = self.blast_hits.saturating_add(blast_hits);
        if blast_damage > 0.0 {
            self.blast_damage_dealt += blast_damage;
        }
        if black_napalm {
            self.black_napalm_drops = self.black_napalm_drops.saturating_add(1);
        }

        let id = self.alloc_id();
        let damage = if black_napalm {
            HELIX_FIRESTORM_DAMAGE_UPGRADED
        } else {
            HELIX_FIRESTORM_DAMAGE_PER_TICK
        };
        let zone = HostHelixFirestormZone {
            id,
            source_object,
            source_team,
            position: impact_pos,
            radius: firestorm_major_radius_at(0),
            damage_per_tick: damage,
            activate_frame,
            expires_frame: activate_frame.saturating_add(HELIX_FIRESTORM_DURATION_FRAMES),
            // Immediate first tick so residual is host-testable on activation frame.
            next_tick_frame: activate_frame,
            black_napalm,
            total_damage_applied: 0.0,
            damage_applications: 0,
            objects_destroyed: 0,
            switched_directions: false,
            scorch_placed: false,
            leftover_particle_system_ids: [0; FIRESTORM_SYSTEMS],
            leftover_effects_fired: false,
        };
        self.active.push(zone);
        self.zones_spawned = self.zones_spawned.saturating_add(1);
        id
    }

    /// Plan Firestorm damage for zones due this frame.
    ///
    /// Retail Firestorm damages ALLIES ENEMIES NEUTRALS; residual skips source Helix.
    /// C++ `doDamageScan` (`FirestormDynamicGeometryInfoUpdate.cpp:221-244`)
    /// uses the **current** bounding-circle radius and skips objects whose
    /// height is above `z + MaxHeightForDamage`. Reverse-at-transition scorch
    /// is armed the first frame `m_switchedDirections` is true (`:181-187`).
    pub fn plan_due_ticks(
        &self,
        current_frame: u32,
        object_positions: &[(ObjectId, Vec3, Team, bool)],
    ) -> Vec<HostHelixFirestormTickPlan> {
        let mut plans = Vec::new();
        for zone in &self.active {
            if !zone.is_due_tick(current_frame) {
                continue;
            }
            let mut hits = Vec::new();
            let elapsed = current_frame.saturating_sub(zone.activate_frame);
            let radius = firestorm_major_radius_at(elapsed);
            let r2 = radius * radius;
            let height_cap = zone.position.y + HELIX_FIRESTORM_MAX_HEIGHT_FOR_DAMAGE;
            for &(id, pos, _team, alive) in object_positions {
                if !alive || id == zone.source_object {
                    continue;
                }
                // C++ other->getPosition()->z > firestorm.z + m_maxHeightForDamage
                // Host Y-up: skip aircraft / high objects over the firestorm.
                if pos.y > height_cap {
                    continue;
                }
                let dx = pos.x - zone.position.x;
                let dz = pos.z - zone.position.z;
                if dx * dx + dz * dz <= r2 {
                    hits.push(HostHelixFirestormHit {
                        target_id: id,
                        damage: zone.damage_per_tick,
                        zone_id: zone.id,
                    });
                }
            }
            let place_scorch = firestorm_switched_directions(elapsed) && !zone.scorch_placed;
            plans.push(HostHelixFirestormTickPlan {
                zone_id: zone.id,
                source_object: zone.source_object,
                source_team: zone.source_team,
                hits,
                damage_radius: radius,
                place_scorch,
                scorch_size: HELIX_FIRESTORM_SCORCH_SIZE,
            });
        }
        plans.sort_by_key(|p| p.zone_id);
        plans
    }

    pub fn record_tick_complete(
        &mut self,
        zone_id: u32,
        damage_applied: f32,
        applications: u32,
        destroyed: u32,
        current_frame: u32,
    ) {
        if let Some(zone) = self.active.iter_mut().find(|z| z.id == zone_id) {
            zone.total_damage_applied += damage_applied;
            zone.damage_applications = zone.damage_applications.saturating_add(applications);
            zone.objects_destroyed = zone.objects_destroyed.saturating_add(destroyed);
            zone.next_tick_frame =
                current_frame.saturating_add(HELIX_FIRESTORM_TICK_INTERVAL_FRAMES);
            let elapsed = current_frame.saturating_sub(zone.activate_frame);
            zone.radius = firestorm_major_radius_at(elapsed);
            if firestorm_switched_directions(elapsed) {
                zone.switched_directions = true;
                zone.scorch_placed = true;
            }
        }
        self.total_fire_damage_applied += damage_applied;
        self.fire_damage_applications = self.fire_damage_applications.saturating_add(applications);
        self.objects_destroyed = self.objects_destroyed.saturating_add(destroyed);
    }

    pub fn prune_expired(&mut self, current_frame: u32) {
        let before = self.active.len();
        self.active.retain(|z| !z.is_expired(current_frame));
        let removed = before.saturating_sub(self.active.len()) as u32;
        self.expirations = self.expirations.saturating_add(removed);
    }

    pub fn is_position_in_active_fire(&self, pos: Vec3) -> bool {
        self.active.iter().any(|z| {
            let dx = pos.x - z.position.x;
            let dz = pos.z - z.position.z;
            dx * dx + dz * dz <= z.radius * z.radius
        })
    }

    /// Position-in-fire using the expand/reverse radius at `current_frame`.
    pub fn is_position_in_active_fire_at(&self, pos: Vec3, current_frame: u32) -> bool {
        self.active.iter().any(|z| {
            let r = z.current_radius(current_frame);
            let dx = pos.x - z.position.x;
            let dz = pos.z - z.position.z;
            dx * dx + dz * dz <= r * r
        })
    }

    /// Sync stored radius / reverse-scorch flags to `current_frame`.
    pub fn advance_geometry(&mut self, current_frame: u32) {
        for zone in &mut self.active {
            let elapsed = current_frame.saturating_sub(zone.activate_frame);
            zone.radius = firestorm_major_radius_at(elapsed);
            if firestorm_switched_directions(elapsed) {
                zone.switched_directions = true;
                if !zone.scorch_placed {
                    zone.scorch_placed = true;
                }
            }
        }
    }
}

/// Convert msec residual → logic frames @ 30 FPS (round half-up).
pub fn helix_napalm_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * HELIX_NAPALM_LOGIC_FPS / 1000.0).round() as u32
}

impl HostHelixNapalmRegistry {
    pub fn snapshot(&self) -> HelixNapalmRecordSnapshot {
        HelixNapalmRecordSnapshot {
            next_id: self.next_id,
            active: self.active.iter().map(capture_zone).collect(),
            drops: self.drops,
            projectile_spawns: self.projectile_spawns,
            blast_hits: self.blast_hits,
            blast_damage_dealt_bits: self.blast_damage_dealt.to_bits(),
            zones_spawned: self.zones_spawned,
            expirations: self.expirations,
            total_fire_damage_applied_bits: self.total_fire_damage_applied.to_bits(),
            fire_damage_applications: self.fire_damage_applications,
            objects_destroyed: self.objects_destroyed,
            black_napalm_drops: self.black_napalm_drops,
        }
    }

    pub fn from_snapshot(snapshot: &HelixNapalmRecordSnapshot) -> Self {
        Self {
            next_id: snapshot.next_id,
            active: snapshot.active.iter().map(restore_zone).collect(),
            drops: snapshot.drops,
            projectile_spawns: snapshot.projectile_spawns,
            blast_hits: snapshot.blast_hits,
            blast_damage_dealt: f32::from_bits(snapshot.blast_damage_dealt_bits),
            zones_spawned: snapshot.zones_spawned,
            expirations: snapshot.expirations,
            total_fire_damage_applied: f32::from_bits(snapshot.total_fire_damage_applied_bits),
            fire_damage_applications: snapshot.fire_damage_applications,
            objects_destroyed: snapshot.objects_destroyed,
            black_napalm_drops: snapshot.black_napalm_drops,
        }
    }
}

/// Schema-80 typed Helix napalm registry state. Floats retain exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelixNapalmRecordSnapshot {
    pub next_id: u32,
    pub active: Vec<HelixFirestormSnapshot>,
    pub drops: u32,
    pub projectile_spawns: u32,
    pub blast_hits: u32,
    pub blast_damage_dealt_bits: u32,
    pub zones_spawned: u32,
    pub expirations: u32,
    pub total_fire_damage_applied_bits: u32,
    pub fire_damage_applications: u32,
    pub objects_destroyed: u32,
    pub black_napalm_drops: u32,
}

/// One typed Helix Firestorm zone row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelixFirestormSnapshot {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position_bits: [u32; 3],
    pub radius_bits: u32,
    pub damage_per_tick_bits: u32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub next_tick_frame: u32,
    pub black_napalm: bool,
    pub total_damage_applied_bits: u32,
    pub damage_applications: u32,
    pub objects_destroyed: u32,
    pub switched_directions: bool,
    pub scorch_placed: bool,
    pub leftover_particle_system_ids: [u32; FIRESTORM_SYSTEMS],
    pub leftover_effects_fired: bool,
}

fn restore_zone(zone: &HelixFirestormSnapshot) -> HostHelixFirestormZone {
    HostHelixFirestormZone {
        id: zone.id,
        source_object: zone.source_object,
        source_team: zone.source_team,
        position: Vec3::from_array(zone.position_bits.map(f32::from_bits)),
        radius: f32::from_bits(zone.radius_bits),
        damage_per_tick: f32::from_bits(zone.damage_per_tick_bits),
        activate_frame: zone.activate_frame,
        expires_frame: zone.expires_frame,
        next_tick_frame: zone.next_tick_frame,
        black_napalm: zone.black_napalm,
        total_damage_applied: f32::from_bits(zone.total_damage_applied_bits),
        damage_applications: zone.damage_applications,
        objects_destroyed: zone.objects_destroyed,
        switched_directions: zone.switched_directions,
        scorch_placed: zone.scorch_placed,
        leftover_particle_system_ids: zone.leftover_particle_system_ids,
        leftover_effects_fired: zone.leftover_effects_fired,
    }
}

fn capture_zone(zone: &HostHelixFirestormZone) -> HelixFirestormSnapshot {
    HelixFirestormSnapshot {
        id: zone.id,
        source_object: zone.source_object,
        source_team: zone.source_team,
        position_bits: zone.position.to_array().map(f32::to_bits),
        radius_bits: zone.radius.to_bits(),
        damage_per_tick_bits: zone.damage_per_tick.to_bits(),
        activate_frame: zone.activate_frame,
        expires_frame: zone.expires_frame,
        next_tick_frame: zone.next_tick_frame,
        black_napalm: zone.black_napalm,
        total_damage_applied_bits: zone.total_damage_applied.to_bits(),
        damage_applications: zone.damage_applications,
        objects_destroyed: zone.objects_destroyed,
        switched_directions: zone.switched_directions,
        scorch_placed: zone.scorch_placed,
        leftover_particle_system_ids: zone.leftover_particle_system_ids,
        leftover_effects_fired: zone.leftover_effects_fired,
    }
}

#[cfg(test)]
mod visual_tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    enum Receipt {
        Particle(String, Vec3),
        Fx(String, Vec3),
        Radius(u32, f32),
    }

    #[derive(Default)]
    struct Visuals {
        receipts: Vec<Receipt>,
        expired: Option<u32>,
    }

    impl FirestormVisualEffects for Visuals {
        fn ground_height(&self, _: Vec3) -> f32 {
            7.0
        }

        fn spawn_particle(&mut self, name: &str, position: Vec3) -> Option<u32> {
            self.receipts.push(Receipt::Particle(name.into(), position));
            Some(self.receipts.len() as u32)
        }

        fn play_fx(&mut self, name: &str, position: Vec3) {
            self.receipts.push(Receipt::Fx(name.into(), position));
        }

        fn follow_radius(&mut self, id: u32, radius: f32) -> bool {
            self.receipts.push(Receipt::Radius(id, radius));
            self.expired != Some(id)
        }
    }

    #[test]
    fn firestorm_effect_order_and_expired_ids_follow_cpp_update() {
        let mut definition = FirestormVisualDefinition {
            fx_list: Some("FirestormFX".into()),
            particle_offset_z: 13.0,
            ..Default::default()
        };
        definition.particle_systems[0] = Some("Base".into());
        definition.particle_systems[15] = Some("Top".into());
        let mut particle_ids = [0; FIRESTORM_SYSTEMS];
        let mut fired = false;
        let mut visuals = Visuals::default();
        let position = Vec3::new(3.0, 400.0, 5.0);
        let expected = Vec3::new(3.0, 20.0, 5.0);
        update_firestorm_visuals(
            &definition, position, 1.0, &mut particle_ids, &mut fired, &mut visuals,
        );
        assert_eq!(
            visuals.receipts,
            [
                Receipt::Particle("Base".into(), expected),
                Receipt::Particle("Top".into(), expected),
                Receipt::Fx("FirestormFX".into(), expected),
                Receipt::Radius(1, 1.0),
                Receipt::Radius(2, 1.0),
            ]
        );
        assert!(fired);
        assert_eq!(particle_ids[0], 1);
        assert_eq!(particle_ids[15], 2);

        visuals.receipts.clear();
        visuals.expired = Some(2);
        update_firestorm_visuals(
            &definition, position, 90.0, &mut particle_ids, &mut fired, &mut visuals,
        );
        assert_eq!(visuals.receipts, [Receipt::Radius(1, 90.0), Receipt::Radius(2, 90.0)]);
        assert_eq!(particle_ids[15], 0);
        visuals.receipts.clear();
        update_firestorm_visuals(
            &definition, position, 2.0, &mut particle_ids, &mut fired, &mut visuals,
        );
        assert_eq!(visuals.receipts, [Receipt::Radius(1, 2.0)]);
    }
}
