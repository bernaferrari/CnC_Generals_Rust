//! World-owned Inferno Cannon fire zones and their typed save continuation.

use generals_game_domain::{ObjectId, Team};
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Retail FireFieldSmall DeletionUpdate Min/MaxLifetime = 2500 ms @ 30 FPS.
pub const INFERNO_FIRE_DURATION_FRAMES: u32 = 75;

/// Retail SmallFireFieldWeapon DelayBetweenShots = 250 ms → ~7.5 frames @ 30 FPS.
pub const INFERNO_FIRE_TICK_INTERVAL_FRAMES: u32 = 8;

/// Retail SmallFireFieldWeapon PrimaryDamage.
pub const INFERNO_FIRE_DAMAGE_PER_TICK: f32 = 5.0;

/// Retail SmallFireFieldWeaponUpgraded PrimaryDamage (BlackNapalm residual).
pub const INFERNO_FIRE_DAMAGE_PER_TICK_UPGRADED: f32 = 7.5;

/// Retail SmallFireFieldWeapon PrimaryDamageRadius.
pub const INFERNO_FIRE_RADIUS: f32 = 30.0;

/// One active residual Inferno fire damage zone (FireFieldSmall residual).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InfernoFireZone {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    pub radius: f32,
    pub damage_per_tick: f32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    /// Next absolute frame at which damage ticks apply.
    pub next_tick_frame: u32,
    /// Upgraded BlackNapalm residual (higher damage when true).
    pub upgraded: bool,
    /// Total damage dealt across all ticks (honesty / tests).
    pub total_damage_applied: f32,
    /// Number of distinct damage applications (object×tick).
    pub damage_applications: u32,
    /// Number of objects destroyed by this zone.
    pub objects_destroyed: u32,
}

impl InfernoFireZone {
    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn is_due_tick(&self, current_frame: u32) -> bool {
        !self.is_expired(current_frame) && current_frame >= self.next_tick_frame
    }
}

/// Damage application plan for a single victim this tick.
#[derive(Debug, Clone, Copy)]
pub struct InfernoFireDamageHit {
    pub target_id: ObjectId,
    pub damage: f32,
    pub zone_id: u32,
}

/// Result of resolving one zone's damage tick.
#[derive(Debug, Clone)]
pub struct InfernoFireTickPlan {
    pub zone_id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub hits: Vec<InfernoFireDamageHit>,
}

/// Host residual registry for Inferno Cannon fire zones.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InfernoFireZoneRegistry {
    next_id: u32,
    /// Active (not yet expired) residual fire zones.
    active: Vec<InfernoFireZone>,
    /// Total fire zones spawned (honesty).
    pub zones_spawned: u32,
    /// Honesty: FireFieldSmall objects spawned via OCL residual.
    pub fire_field_objects_spawned: u32,
    /// Zones that have expired (bookkeeping prune).
    pub expirations: u32,
    /// Total residual damage applied across all zones.
    pub total_damage_applied: f32,
    /// Total damage application events.
    pub damage_applications: u32,
    /// Objects destroyed by residual fire.
    pub objects_destroyed: u32,
}

impl InfernoFireZoneRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn active_zones(&self) -> &[InfernoFireZone] {
        &self.active
    }

    pub fn zones_spawned(&self) -> u32 {
        self.zones_spawned
    }

    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Spawn a residual FireFieldSmall at impact from an Inferno Cannon shell.
    ///
    /// Retail path: InfernoTankShell death → SmallFireFieldCreationWeapon →
    /// OCL_FireFieldSmall → FireFieldSmall with SmallFireFieldWeapon.
    pub fn spawn_zone(
        &mut self,
        source_object: ObjectId,
        source_team: Team,
        impact_pos: Vec3,
        activate_frame: u32,
        upgraded: bool,
    ) -> u32 {
        let id = self.alloc_id();
        let (damage, radius) = if upgraded {
            // Retail SmallFireFieldWeaponUpgraded: 7.5 dmg / 30 radius.
            (INFERNO_FIRE_DAMAGE_PER_TICK_UPGRADED, INFERNO_FIRE_RADIUS)
        } else {
            (INFERNO_FIRE_DAMAGE_PER_TICK, INFERNO_FIRE_RADIUS)
        };
        let zone = InfernoFireZone {
            id,
            source_object,
            source_team,
            position: impact_pos,
            radius,
            damage_per_tick: damage,
            activate_frame,
            expires_frame: activate_frame.saturating_add(INFERNO_FIRE_DURATION_FRAMES),
            // First damage tick on the activation frame so residual is immediately observable.
            next_tick_frame: activate_frame,
            upgraded,
            total_damage_applied: 0.0,
            damage_applications: 0,
            objects_destroyed: 0,
        };
        self.active.push(zone);
        self.zones_spawned = self.zones_spawned.saturating_add(1);
        id
    }

    /// Plan damage for all zones due to tick this frame.
    ///
    /// Retail SmallFireFieldWeapon RadiusDamageAffects = ALLIES ENEMIES NEUTRALS
    /// (friendly fire). Residual still skips the source Inferno Cannon object.
    pub fn plan_due_ticks(
        &self,
        current_frame: u32,
        object_positions: &[(ObjectId, Vec3, Team, bool)],
    ) -> Vec<InfernoFireTickPlan> {
        self.plan_due_ticks_with_objects(current_frame, || object_positions)
    }

    pub fn plan_due_ticks_with_objects<P: AsRef<[(ObjectId, Vec3, Team, bool)]>>(
        &self,
        current_frame: u32,
        object_positions: impl FnOnce() -> P,
    ) -> Vec<InfernoFireTickPlan> {
        let object_positions = std::cell::LazyCell::new(object_positions);
        let mut plans = Vec::new();
        for zone in &self.active {
            if !zone.is_due_tick(current_frame) {
                continue;
            }
            let mut hits = Vec::new();
            let r2 = zone.radius * zone.radius;
            for &(id, pos, _team, alive) in object_positions.as_ref() {
                if !alive || id == zone.source_object {
                    continue;
                }
                let dx = pos.x - zone.position.x;
                let dz = pos.z - zone.position.z;
                if dx * dx + dz * dz <= r2 {
                    hits.push(InfernoFireDamageHit {
                        target_id: id,
                        damage: zone.damage_per_tick,
                        zone_id: zone.id,
                    });
                }
            }
            plans.push(InfernoFireTickPlan {
                zone_id: zone.id,
                source_object: zone.source_object,
                source_team: zone.source_team,
                hits,
            });
        }
        plans.sort_by_key(|p| p.zone_id);
        plans
    }

    /// Record results after GameLogic applied a tick's damage.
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
            zone.next_tick_frame = current_frame.saturating_add(INFERNO_FIRE_TICK_INTERVAL_FRAMES);
        }
        self.total_damage_applied += damage_applied;
        self.damage_applications = self.damage_applications.saturating_add(applications);
        self.objects_destroyed = self.objects_destroyed.saturating_add(destroyed);
    }

    /// Drop expired zones.
    pub fn prune_expired(&mut self, current_frame: u32) {
        let before = self.active.len();
        self.active.retain(|z| !z.is_expired(current_frame));
        let removed = before.saturating_sub(self.active.len()) as u32;
        self.expirations = self.expirations.saturating_add(removed);
    }

    /// Residual honesty: at least one fire zone spawned.
    pub fn record_fire_field_object(&mut self, n: u32) {
        self.fire_field_objects_spawned = self.fire_field_objects_spawned.saturating_add(n);
    }

    /// True if any active residual zone covers `pos` horizontally.
    pub fn is_position_in_active_fire(&self, pos: Vec3) -> bool {
        self.active.iter().any(|z| {
            let dx = pos.x - z.position.x;
            let dz = pos.z - z.position.z;
            dx * dx + dz * dz <= z.radius * z.radius
        })
    }

    pub fn snapshot(&self) -> InfernoFireRecordSnapshot {
        InfernoFireRecordSnapshot {
            next_id: self.next_id,
            zones: self
                .active
                .iter()
                .map(|zone| InfernoFireZoneSnapshot {
                    id: zone.id,
                    source_object: zone.source_object,
                    source_team: zone.source_team,
                    position_bits: zone.position.to_array().map(f32::to_bits),
                    radius_bits: zone.radius.to_bits(),
                    damage_per_tick_bits: zone.damage_per_tick.to_bits(),
                    activate_frame: zone.activate_frame,
                    expires_frame: zone.expires_frame,
                    next_tick_frame: zone.next_tick_frame,
                    upgraded: zone.upgraded,
                    total_damage_applied_bits: zone.total_damage_applied.to_bits(),
                    damage_applications: zone.damage_applications,
                    objects_destroyed: zone.objects_destroyed,
                })
                .collect(),
            zones_spawned: self.zones_spawned,
            fire_field_objects_spawned: self.fire_field_objects_spawned,
            expirations: self.expirations,
            total_damage_applied_bits: self.total_damage_applied.to_bits(),
            damage_applications: self.damage_applications,
            objects_destroyed: self.objects_destroyed,
        }
    }

    pub fn from_snapshot(snapshot: &InfernoFireRecordSnapshot) -> Self {
        Self {
            next_id: snapshot.next_id,
            active: snapshot
                .zones
                .iter()
                .map(|zone| InfernoFireZone {
                    id: zone.id,
                    source_object: zone.source_object,
                    source_team: zone.source_team,
                    position: zone.position(),
                    radius: zone.radius(),
                    damage_per_tick: zone.damage_per_tick(),
                    activate_frame: zone.activate_frame,
                    expires_frame: zone.expires_frame,
                    next_tick_frame: zone.next_tick_frame,
                    upgraded: zone.upgraded,
                    total_damage_applied: zone.total_damage_applied(),
                    damage_applications: zone.damage_applications,
                    objects_destroyed: zone.objects_destroyed,
                })
                .collect(),
            zones_spawned: snapshot.zones_spawned,
            fire_field_objects_spawned: snapshot.fire_field_objects_spawned,
            expirations: snapshot.expirations,
            total_damage_applied: snapshot.total_damage_applied(),
            damage_applications: snapshot.damage_applications,
            objects_destroyed: snapshot.objects_destroyed,
        }
    }
}

/// Schema-76 typed Inferno fire-zone registry state. Positional bincode
/// framing is not typed state; every f32 retains exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfernoFireRecordSnapshot {
    pub next_id: u32,
    pub zones: Vec<InfernoFireZoneSnapshot>,
    pub zones_spawned: u32,
    pub fire_field_objects_spawned: u32,
    pub expirations: u32,
    pub total_damage_applied_bits: u32,
    pub damage_applications: u32,
    pub objects_destroyed: u32,
}

/// One typed Inferno Cannon fire-damage zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfernoFireZoneSnapshot {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position_bits: [u32; 3],
    pub radius_bits: u32,
    pub damage_per_tick_bits: u32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub next_tick_frame: u32,
    pub upgraded: bool,
    pub total_damage_applied_bits: u32,
    pub damage_applications: u32,
    pub objects_destroyed: u32,
}

impl InfernoFireRecordSnapshot {
    pub fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}

impl InfernoFireZoneSnapshot {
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

    pub fn damage_per_tick(&self) -> f32 {
        f32::from_bits(self.damage_per_tick_bits)
    }

    pub fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}
