//! World-owned Dragon Tank FireWall activations and their save continuation.

use generals_game_domain::{ObjectId, Team};
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Logic frames per second (host fixed step).
pub const FIREWALL_LOGIC_FPS: f32 = 30.0;

/// Retail FireWallSegment DeletionUpdate Min/MaxLifetime = 4000 ms @ 30 FPS.
pub const FIREWALL_DURATION_FRAMES: u32 = 120;

/// Retail FireWallSegmentWeapon DelayBetweenShots = 250 ms → ~7.5 frames @ 30 FPS.
pub const FIREWALL_TICK_INTERVAL_FRAMES: u32 = 8;

/// Retail FireWallSegmentWeapon PrimaryDamage.
pub const FIREWALL_DAMAGE_PER_TICK: f32 = 4.0;
/// Retail FireWallSegmentUpgradedWeapon PrimaryDamage (BlackNapalm).
pub const FIREWALL_DAMAGE_PER_TICK_UPGRADED: f32 = 5.0;

/// Retail FireWallSegmentWeapon PrimaryDamageRadius.
pub const FIREWALL_SEGMENT_RADIUS: f32 = 10.0;

/// Spacing between residual segments along the wall line.
pub const FIREWALL_SEGMENT_SPACING: f32 = 12.0;

/// Maximum wall length residual (fail-closed vs full projectile range matrix).
pub const FIREWALL_MAX_LENGTH: f32 = 120.0;

/// Minimum wall length so a point-click near the caster still spawns zones.
pub const FIREWALL_MIN_LENGTH: f32 = 36.0;

/// Offset from caster toward target where the first segment starts
/// (retail DragonTankFireWallWeapon AttackRange ≈ 25 residual).
pub const FIREWALL_START_OFFSET: f32 = 20.0;

/// Retail InchForwardLocomotor Speed residual (dist/sec).
pub const FIREWALL_INCH_SPEED: f32 = 25.0;
/// InchForward crawl per logic frame @ 30 FPS (25/30).
pub const FIREWALL_INCH_PER_FRAME: f32 = FIREWALL_INCH_SPEED / FIREWALL_LOGIC_FPS;
/// Retail InchForwardLocomotor MinSpeed residual.
pub const FIREWALL_INCH_MIN_SPEED: f32 = 25.0;
/// Retail InchForwardLocomotor TurnRate residual (deg/sec).
pub const FIREWALL_INCH_TURN_RATE: f32 = 1.0;
/// Retail InchForwardLocomotor PreferredHeight residual.
pub const FIREWALL_INCH_PREFERRED_HEIGHT: f32 = 1.0;

/// Activate audio residual (CommandButton UnitSpecificSound residual name).
pub const FIREWALL_ACTIVATE_AUDIO: &str = "DragonTankVoiceModeFireStorm";

/// Loop / ambient fire residual cue name (Weapon.ini FireSound residual).
pub const FIREWALL_BURN_AUDIO: &str = "DragonTankWeaponLoop";

/// One residual fire damage zone along the wall.
#[derive(Debug, Clone, PartialEq)]
pub struct HostFireWallSegment {
    pub position: Vec3,
    pub radius: f32,
}

/// One active residual FireWall activation.
#[derive(Debug, Clone, PartialEq)]
pub struct HostFireWall {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    /// BlackNapalm PLAYER_UPGRADE residual (segment weapon 5 dmg / upgraded OCL).
    pub upgraded: bool,
    /// Unit crawl direction XZ (InchForward residual).
    pub dir_x: f32,
    pub dir_z: f32,
    pub target_position: Vec3,
    pub activate_frame: u32,
    pub expires_frame: u32,
    /// Next absolute frame at which damage ticks apply.
    pub next_tick_frame: u32,
    pub segments: Vec<HostFireWallSegment>,
    /// Total damage dealt across all ticks (honesty / tests).
    pub total_damage_applied: f32,
    /// Number of distinct damage applications (object×tick).
    pub damage_applications: u32,
    /// Number of objects destroyed by this wall.
    pub objects_destroyed: u32,
}

impl HostFireWall {
    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn is_due_tick(&self, current_frame: u32) -> bool {
        !self.is_expired(current_frame) && current_frame >= self.next_tick_frame
    }
}

/// Damage application plan for a single victim this tick.
#[derive(Debug, Clone, Copy)]
pub struct HostFireWallDamageHit {
    pub target_id: ObjectId,
    pub damage: f32,
    pub wall_id: u32,
}

/// Result of resolving one wall's damage tick.
#[derive(Debug, Clone)]
pub struct HostFireWallTickPlan {
    pub wall_id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub hits: Vec<HostFireWallDamageHit>,
}

/// Host residual registry for FireWall activations.
#[derive(Debug, Clone, Default)]
pub struct HostFireWallRegistry {
    next_id: u32,
    /// Active (not yet expired) residual walls.
    active: Vec<HostFireWall>,
    /// Total activations (honesty).
    pub activations: u32,
    /// BlackNapalm upgraded activations (honesty).
    pub upgraded_activations: u32,
    /// InchForward crawl frames applied (honesty).
    pub crawl_steps: u32,
    /// Walls that have expired (bookkeeping prune).
    pub expirations: u32,
    /// Total residual damage applied across all walls.
    pub total_damage_applied: f32,
    /// Total damage application events.
    pub damage_applications: u32,
    /// Objects destroyed by residual fire.
    pub objects_destroyed: u32,
    /// Honesty: FireWallSegment objects spawned via OCL residual.
    pub segments_spawned: u32,
}

impl HostFireWallRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn active_walls(&self) -> &[HostFireWall] {
        &self.active
    }

    pub fn activations(&self) -> u32 {
        self.activations
    }

    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Build residual segment positions along the caster → target line.
    pub fn build_segments(caster_pos: Vec3, target_pos: Vec3) -> Vec<HostFireWallSegment> {
        let dx = target_pos.x - caster_pos.x;
        let dz = target_pos.z - caster_pos.z;
        let dist = (dx * dx + dz * dz).sqrt();

        // Default forward if target coincides with caster.
        let (dir_x, dir_z) = if dist < 1.0 {
            (1.0_f32, 0.0_f32)
        } else {
            (dx / dist, dz / dist)
        };

        let wall_len = dist
            .max(FIREWALL_MIN_LENGTH)
            .min(FIREWALL_MAX_LENGTH)
            .max(FIREWALL_START_OFFSET + FIREWALL_SEGMENT_SPACING);

        let mut segments = Vec::new();
        let mut along = FIREWALL_START_OFFSET;
        while along <= wall_len + 0.01 {
            segments.push(HostFireWallSegment {
                position: Vec3::new(
                    caster_pos.x + dir_x * along,
                    caster_pos.y,
                    caster_pos.z + dir_z * along,
                ),
                radius: FIREWALL_SEGMENT_RADIUS,
            });
            along += FIREWALL_SEGMENT_SPACING;
        }
        if segments.is_empty() {
            segments.push(HostFireWallSegment {
                position: Vec3::new(
                    caster_pos.x + dir_x * FIREWALL_START_OFFSET,
                    caster_pos.y,
                    caster_pos.z + dir_z * FIREWALL_START_OFFSET,
                ),
                radius: FIREWALL_SEGMENT_RADIUS,
            });
        }
        segments
    }

    /// Queue a residual FireWall from caster toward target.
    pub fn activate(
        &mut self,
        source_object: ObjectId,
        source_team: Team,
        caster_pos: Vec3,
        target_pos: Vec3,
        activate_frame: u32,
        upgraded: bool,
    ) -> u32 {
        let id = self.alloc_id();
        let segments = Self::build_segments(caster_pos, target_pos);
        let (dir_x, dir_z) = Self::wall_direction(caster_pos, target_pos);
        let wall = HostFireWall {
            id,
            source_object,
            source_team,
            upgraded,
            dir_x,
            dir_z,
            target_position: target_pos,
            activate_frame,
            expires_frame: activate_frame.saturating_add(FIREWALL_DURATION_FRAMES),
            // First damage tick on the activation frame so residual is immediately observable.
            next_tick_frame: activate_frame,
            segments,
            total_damage_applied: 0.0,
            damage_applications: 0,
            objects_destroyed: 0,
        };
        self.active.push(wall);
        self.activations = self.activations.saturating_add(1);
        if upgraded {
            self.upgraded_activations = self.upgraded_activations.saturating_add(1);
        }
        id
    }

    /// Damage per tick for a wall (BlackNapalm upgrades segment weapon 4 → 5).
    pub fn wall_damage_per_tick(upgraded: bool) -> f32 {
        if upgraded {
            FIREWALL_DAMAGE_PER_TICK_UPGRADED
        } else {
            FIREWALL_DAMAGE_PER_TICK
        }
    }

    /// Segment template / OCL residual for upgrade state.
    pub fn wall_segment_template(upgraded: bool) -> &'static str {
        if upgraded {
            FIREWALL_SEGMENT_TEMPLATE_UPGRADED
        } else {
            FIREWALL_SEGMENT_TEMPLATE
        }
    }

    /// Unit XZ direction from caster toward target (default +X).
    pub fn wall_direction(caster_pos: Vec3, target_pos: Vec3) -> (f32, f32) {
        let dx = target_pos.x - caster_pos.x;
        let dz = target_pos.z - caster_pos.z;
        let dist = (dx * dx + dz * dz).sqrt();
        if dist < 1.0 {
            (1.0, 0.0)
        } else {
            (dx / dist, dz / dist)
        }
    }

    /// Advance all active wall segment positions by InchForward residual step.
    pub fn crawl_segments(&mut self) {
        if self.active.is_empty() {
            return;
        }
        let step = FIREWALL_INCH_PER_FRAME;
        self.crawl_steps = self.crawl_steps.saturating_add(1);
        for wall in &mut self.active {
            for seg in &mut wall.segments {
                seg.position.x += wall.dir_x * step;
                seg.position.z += wall.dir_z * step;
                // StickToGround residual: keep preferred height band.
                if seg.position.y < FIREWALL_INCH_PREFERRED_HEIGHT {
                    seg.position.y = FIREWALL_INCH_PREFERRED_HEIGHT;
                }
            }
        }
    }

    /// Crawl offset delta this frame for object motion residual.
    pub fn inch_step_for_wall(&self, wall_id: u32) -> Option<(f32, f32)> {
        self.active.iter().find(|w| w.id == wall_id).map(|w| {
            (
                w.dir_x * FIREWALL_INCH_PER_FRAME,
                w.dir_z * FIREWALL_INCH_PER_FRAME,
            )
        })
    }

    /// Plan damage for all walls due to tick this frame.
    ///
    /// Retail FireWallSegmentWeapon RadiusDamageAffects = ALLIES ENEMIES NEUTRALS
    /// (friendly fire). Residual still skips the source caster object.
    pub fn plan_due_ticks(
        &self,
        current_frame: u32,
        object_positions: &[(ObjectId, Vec3, Team, bool)],
    ) -> Vec<HostFireWallTickPlan> {
        self.plan_due_ticks_with_objects(current_frame, || object_positions)
    }

    pub fn plan_due_ticks_with_objects<P: AsRef<[(ObjectId, Vec3, Team, bool)]>>(
        &self,
        current_frame: u32,
        object_positions: impl FnOnce() -> P,
    ) -> Vec<HostFireWallTickPlan> {
        let object_positions = std::cell::LazyCell::new(object_positions);
        let mut plans = Vec::new();
        for wall in &self.active {
            if !wall.is_due_tick(current_frame) {
                continue;
            }
            let mut hits = Vec::new();
            for &(id, pos, _team, alive) in object_positions.as_ref() {
                if !alive || id == wall.source_object {
                    continue;
                }
                let mut in_fire = false;
                for seg in &wall.segments {
                    let dx = pos.x - seg.position.x;
                    let dz = pos.z - seg.position.z;
                    if dx * dx + dz * dz <= seg.radius * seg.radius {
                        in_fire = true;
                        break;
                    }
                }
                if in_fire {
                    hits.push(HostFireWallDamageHit {
                        target_id: id,
                        damage: Self::wall_damage_per_tick(wall.upgraded),
                        wall_id: wall.id,
                    });
                }
            }
            plans.push(HostFireWallTickPlan {
                wall_id: wall.id,
                source_object: wall.source_object,
                source_team: wall.source_team,
                hits,
            });
        }
        plans.sort_by_key(|p| p.wall_id);
        plans
    }

    /// Record results after GameLogic applied a tick's damage.
    pub fn record_tick_complete(
        &mut self,
        wall_id: u32,
        damage_applied: f32,
        applications: u32,
        destroyed: u32,
        current_frame: u32,
    ) {
        if let Some(wall) = self.active.iter_mut().find(|w| w.id == wall_id) {
            wall.total_damage_applied += damage_applied;
            wall.damage_applications = wall.damage_applications.saturating_add(applications);
            wall.objects_destroyed = wall.objects_destroyed.saturating_add(destroyed);
            wall.next_tick_frame = current_frame.saturating_add(FIREWALL_TICK_INTERVAL_FRAMES);
        }
        self.total_damage_applied += damage_applied;
        self.damage_applications = self.damage_applications.saturating_add(applications);
        self.objects_destroyed = self.objects_destroyed.saturating_add(destroyed);
    }

    /// Drop expired walls.
    pub fn prune_expired(&mut self, current_frame: u32) {
        let before = self.active.len();
        self.active.retain(|w| !w.is_expired(current_frame));
        let removed = before.saturating_sub(self.active.len()) as u32;
        self.expirations = self.expirations.saturating_add(removed);
    }

    pub fn record_segment_spawns(&mut self, count: u32) {
        self.segments_spawned = self.segments_spawned.saturating_add(count);
    }

    /// True if any active residual segment covers `pos` horizontally.
    pub fn is_position_in_active_fire(&self, pos: Vec3) -> bool {
        self.active.iter().any(|w| {
            w.segments.iter().any(|seg| {
                let dx = pos.x - seg.position.x;
                let dz = pos.z - seg.position.z;
                dx * dx + dz * dz <= seg.radius * seg.radius
            })
        })
    }
}

// --- Wave 69 residual honesty peels (retail FireWallSegment weapon / ability) ---

/// Retail FireWallSegmentWeapon name residual.
pub const FIREWALL_SEGMENT_WEAPON: &str = "FireWallSegmentWeapon";
/// Retail DragonTankFireWallWeapon name residual.
pub const FIREWALL_DRAGON_WEAPON: &str = "DragonTankFireWallWeapon";
/// Retail FireWallSegment DeletionUpdate lifetime residual (msec).
pub const FIREWALL_DURATION_MS: u32 = 4_000;
/// Retail FireWallSegmentWeapon DelayBetweenShots residual (msec).
pub const FIREWALL_TICK_MS: u32 = 250;
/// Retail DamageType residual.
pub const FIREWALL_DAMAGE_TYPE: &str = "FLAME";
/// Retail DeathType residual.
pub const FIREWALL_DEATH_TYPE: &str = "BURNED";
/// Retail DragonTankFireWallWeapon AttackRange residual.
pub const FIREWALL_DRAGON_ATTACK_RANGE: f32 = 25.0;
/// Retail DragonTankFireWallWeapon PrimaryDamage residual.
pub const FIREWALL_DRAGON_PRIMARY_DAMAGE: f32 = 10.0;
/// Retail ProjectileDetonationOCL residual.
pub const FIREWALL_OCL_SEGMENT: &str = "OCL_FireWallSegment";
/// Retail OCL_FireWallSegment CreateObject residual.
pub const FIREWALL_SEGMENT_TEMPLATE: &str = "FireWallSegment";
/// Retail BlackNapalm upgraded segment object.
pub const FIREWALL_SEGMENT_TEMPLATE_UPGRADED: &str = "FireWallSegmentUpgraded";
/// Retail BlackNapalm OCL CreateObject residual.
pub const FIREWALL_OCL_UPGRADED: &str = "OCL_FireWallSegmentUpgraded";
/// Retail upgraded segment weapon residual.
pub const FIREWALL_SEGMENT_WEAPON_UPGRADED: &str = "FireWallSegmentUpgradedWeapon";
/// Retail segment MaxHealth residual (ImmortalBody).
pub const FIREWALL_SEGMENT_MAX_HEALTH: f32 = 50.0;
/// Retail FireWallSegmentWeapon AttackRange residual.
pub const FIREWALL_SEGMENT_ATTACK_RANGE: f32 = 15.0;

/// Convert residual msec → logic frames @ 30 FPS.
pub fn firewall_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * FIREWALL_LOGIC_FPS / 1000.0).round() as u32
}

impl HostFireWallRegistry {
    pub fn snapshot(&self) -> FireWallRecordSnapshot {
        FireWallRecordSnapshot {
            next_id: self.next_id,
            active: self.active.iter().map(capture_wall).collect(),
            activations: self.activations,
            upgraded_activations: self.upgraded_activations,
            crawl_steps: self.crawl_steps,
            expirations: self.expirations,
            total_damage_applied_bits: self.total_damage_applied.to_bits(),
            damage_applications: self.damage_applications,
            objects_destroyed: self.objects_destroyed,
            segments_spawned: self.segments_spawned,
        }
    }

    pub fn from_snapshot(snapshot: &FireWallRecordSnapshot) -> Self {
        Self {
            next_id: snapshot.next_id,
            active: snapshot.active.iter().map(restore_wall).collect(),
            activations: snapshot.activations,
            upgraded_activations: snapshot.upgraded_activations,
            crawl_steps: snapshot.crawl_steps,
            expirations: snapshot.expirations,
            total_damage_applied: snapshot.total_damage_applied(),
            damage_applications: snapshot.damage_applications,
            objects_destroyed: snapshot.objects_destroyed,
            segments_spawned: snapshot.segments_spawned,
        }
    }
}

/// Typed FireWall registry state. Floats retain their exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWallRecordSnapshot {
    pub next_id: u32,
    pub active: Vec<FireWallSnapshot>,
    pub activations: u32,
    pub upgraded_activations: u32,
    pub crawl_steps: u32,
    pub expirations: u32,
    pub total_damage_applied_bits: u32,
    pub damage_applications: u32,
    pub objects_destroyed: u32,
    pub segments_spawned: u32,
}

impl FireWallRecordSnapshot {
    pub fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}

/// One typed FireWall activation row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWallSnapshot {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub upgraded: bool,
    pub dir_x_bits: u32,
    pub dir_z_bits: u32,
    pub target_position_bits: [u32; 3],
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub next_tick_frame: u32,
    pub segments: Vec<FireWallSegmentSnapshot>,
    pub total_damage_applied_bits: u32,
    pub damage_applications: u32,
    pub objects_destroyed: u32,
}

impl FireWallSnapshot {
    pub fn target_position(&self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.target_position_bits[0]),
            f32::from_bits(self.target_position_bits[1]),
            f32::from_bits(self.target_position_bits[2]),
        )
    }

    pub fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}

/// One typed FireWall damage-segment row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireWallSegmentSnapshot {
    pub position_bits: [u32; 3],
    pub radius_bits: u32,
}

impl FireWallSegmentSnapshot {
    pub fn position(&self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.position_bits[0]),
            f32::from_bits(self.position_bits[1]),
            f32::from_bits(self.position_bits[2]),
        )
    }

    pub fn radius(&self) -> f32 {
        f32::from_bits(self.radius_bits)
    }
}

fn restore_wall(wall: &FireWallSnapshot) -> HostFireWall {
    HostFireWall {
        id: wall.id,
        source_object: wall.source_object,
        source_team: wall.source_team,
        upgraded: wall.upgraded,
        dir_x: f32::from_bits(wall.dir_x_bits),
        dir_z: f32::from_bits(wall.dir_z_bits),
        target_position: wall.target_position(),
        activate_frame: wall.activate_frame,
        expires_frame: wall.expires_frame,
        next_tick_frame: wall.next_tick_frame,
        segments: wall
            .segments
            .iter()
            .map(|segment| HostFireWallSegment {
                position: segment.position(),
                radius: segment.radius(),
            })
            .collect(),
        total_damage_applied: wall.total_damage_applied(),
        damage_applications: wall.damage_applications,
        objects_destroyed: wall.objects_destroyed,
    }
}

fn capture_wall(wall: &HostFireWall) -> FireWallSnapshot {
    FireWallSnapshot {
        id: wall.id,
        source_object: wall.source_object,
        source_team: wall.source_team,
        upgraded: wall.upgraded,
        dir_x_bits: wall.dir_x.to_bits(),
        dir_z_bits: wall.dir_z.to_bits(),
        target_position_bits: [
            wall.target_position.x.to_bits(),
            wall.target_position.y.to_bits(),
            wall.target_position.z.to_bits(),
        ],
        activate_frame: wall.activate_frame,
        expires_frame: wall.expires_frame,
        next_tick_frame: wall.next_tick_frame,
        segments: wall
            .segments
            .iter()
            .map(|segment| FireWallSegmentSnapshot {
                position_bits: [
                    segment.position.x.to_bits(),
                    segment.position.y.to_bits(),
                    segment.position.z.to_bits(),
                ],
                radius_bits: segment.radius.to_bits(),
            })
            .collect(),
        total_damage_applied_bits: wall.total_damage_applied.to_bits(),
        damage_applications: wall.damage_applications,
        objects_destroyed: wall.objects_destroyed,
    }
}
