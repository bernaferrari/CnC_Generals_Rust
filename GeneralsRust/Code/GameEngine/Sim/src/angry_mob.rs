//! Host GLA Angry Mob residual (SpawnBehavior members fire independently).
//!
//! Residual slice (playability):
//! - `GLAInfantryAngryMobNexus` (and Chem_/Demo_/Slth_ / Boss_ variants) is the
//!   playable residual "mob" unit. Each live member independently attacks one
//!   closest victim inside residual AttackRange (C++ MobMemberSlavedUpdate
//!   `getNextMoodTarget` + `aiAttackObject`) — not full stack on every hostile.
//! - SpawnBehavior owns the ordered children and their replacement timing;
//!   the combat residual reads actual live members from that roster.
//! - `Upgrade_GLAArmTheMob` residual multiplies damage by 1.25× (WeaponBonus
//!   PLAYER_UPGRADE DAMAGE 125%).
//!
//! Fail-closed honesty:
//! - Not full member models / wander locomotor matrix
//! - Not full MobMemberSlavedUpdate / MobNexusContain slave AI matrix
//! - Rock/molotov DumbProjectile Bezier lob residual (GLAAngryMobRockProjectileObject /
//!   GLAAngryMobMolotovCocktailProjectileObject First/SecondHeight + WeaponSpeed)
//! - Not full ArmTheMob AK47 WeaponSet swap / member models / wander locomotor matrix
//! - Not full IGNORED_IN_GUI member selection behavior
//! - Not network AngryMob replication (network deferred)

use generals_game_domain::{ObjectId, Team};
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Logic frames per second (host fixed step).
pub const ANGRY_MOB_LOGIC_FPS: f32 = 30.0;

/// Retail member weapon AttackRange residual (~100; nexus AI uses 90).
pub const ANGRY_MOB_ATTACK_RANGE: f32 = 100.0;

/// Residual aggregate fire tick: pistol DelayBetweenShots 250 ms → ~8 frames @ 30 FPS.
pub const ANGRY_MOB_TICK_INTERVAL_FRAMES: u32 = 8;

/// Damage contribution per residual member per tick (aggregate residual).
/// 5 members × 4 = 20; 10 members × 4 = 40 (between pistol 10 and rock 40).
pub const ANGRY_MOB_DAMAGE_PER_MEMBER_TICK: f32 = 4.0;

/// Retail SpawnBehavior InitialBurst residual (first set does not delay).
pub const ANGRY_MOB_INITIAL_MEMBERS: u32 = 5;

/// Retail SpawnBehavior SpawnNumber residual (max members).
pub const ANGRY_MOB_MAX_MEMBERS: u32 = 10;

/// Retail SpawnTemplateName rotation residual (SpawnBehavior ModuleTag_05).
pub const ANGRY_MOB_MEMBER_TEMPLATES: &[&str] = &[
    "GLAInfantryAngryMobPistol01",
    "GLAInfantryAngryMobRock02",
    "GLAInfantryAngryMobMolotov02",
    "GLAInfantryAngryMobPistol03",
    "GLAInfantryAngryMobRock04",
    "GLAInfantryAngryMobMolotov02",
    "GLAInfantryAngryMobPistol05",
];
/// Member infantry residual MaxHealth honesty.
pub const ANGRY_MOB_MEMBER_MAX_HEALTH: f32 = 50.0;

/// Retail SpawnReplaceDelay 30000 ms → 900 frames @ 30 FPS (C++ replacement delay).
pub const ANGRY_MOB_EXPAND_INTERVAL_FRAMES: u32 = 900;
/// C++ QueueProductionExitUpdate ExitDelay=5000ms → 150 frames @ 30 FPS.
pub const ANGRY_MOB_EXIT_DELAY_FRAMES: u32 = 150;
/// C++ SPAWN_DELAY_MIN_FRAMES (SpawnBehavior.cpp:36) — unused birth-frame stagger.
pub const ANGRY_MOB_SPAWN_DELAY_MIN_FRAMES: u32 = 16;

/// ArmTheMob PLAYER_UPGRADE damage multiplier residual (WeaponBonus DAMAGE 125%).
pub const ANGRY_MOB_ARMED_DAMAGE_MULT: f32 = 1.25;

/// Retail object-upgrade name.
pub const UPGRADE_GLA_ARM_THE_MOB: &str = "Upgrade_GLAArmTheMob";

/// Residual primary / AI target weapon (nexus uses harmless weapon; residual
/// binds a synthetic aggregate fire weapon for host combat/AI range).
pub const ANGRY_MOB_RESIDUAL_WEAPON: &str = "GLAAngryMobResidualWeapon";

/// Retail rock projectile weapon residual.
pub const ANGRY_MOB_ROCK_WEAPON: &str = "GLAAngryMobRockProjectileWeapon";
/// Retail molotov projectile weapon residual.
pub const ANGRY_MOB_MOLOTOV_WEAPON: &str = "GLAAngryMobMolotovCocktailProjectileWeapon";
/// Retail rock ProjectileObject residual.
pub const ANGRY_MOB_ROCK_PROJECTILE: &str = "GLAAngryMobRockProjectileObject";
/// Retail molotov ProjectileObject residual.
pub const ANGRY_MOB_MOLOTOV_PROJECTILE: &str = "GLAAngryMobMolotovCocktailProjectileObject";
/// Rock PrimaryDamage residual.
pub const ANGRY_MOB_ROCK_DAMAGE: f32 = 40.0;
/// Rock PrimaryDamageRadius residual.
pub const ANGRY_MOB_ROCK_RADIUS: f32 = 1.0;
/// Rock WeaponSpeed residual (dist/sec).
pub const ANGRY_MOB_ROCK_WEAPON_SPEED: f32 = 130.0;
/// Molotov PrimaryDamage residual.
pub const ANGRY_MOB_MOLOTOV_DAMAGE: f32 = 40.0;
/// Molotov PrimaryDamageRadius residual.
pub const ANGRY_MOB_MOLOTOV_RADIUS: f32 = 11.0;
/// Molotov WeaponSpeed residual (dist/sec).
pub const ANGRY_MOB_MOLOTOV_WEAPON_SPEED: f32 = 60.0;
/// Retail rock DamageType residual.
pub const ANGRY_MOB_ROCK_DAMAGE_TYPE: &str = "EXPLOSION";
/// Retail rock DeathType residual.
pub const ANGRY_MOB_ROCK_DEATH_TYPE: &str = "NORMAL";
/// Retail molotov DamageType residual.
pub const ANGRY_MOB_MOLOTOV_DAMAGE_TYPE: &str = "MOLOTOV_COCKTAIL";
/// Retail molotov DeathType residual.
pub const ANGRY_MOB_MOLOTOV_DEATH_TYPE: &str = "BURNED";

/// Rock DumbProjectile First/SecondHeight residual.
pub const ANGRY_MOB_ROCK_FIRST_HEIGHT: f32 = 10.0;
pub const ANGRY_MOB_ROCK_SECOND_HEIGHT: f32 = 10.0;
/// Molotov DumbProjectile First/SecondHeight residual (tall arc).
pub const ANGRY_MOB_MOLOTOV_FIRST_HEIGHT: f32 = 30.0;
pub const ANGRY_MOB_MOLOTOV_SECOND_HEIGHT: f32 = 30.0;
/// Shared First/SecondPercentIndent residual (50% / 90%).
pub const ANGRY_MOB_PROJ_FIRST_PERCENT_INDENT: f32 = 0.50;
pub const ANGRY_MOB_PROJ_SECOND_PERCENT_INDENT: f32 = 0.90;
/// Projectile MaxHealth residual.
pub const ANGRY_MOB_PROJ_MAX_HEALTH: f32 = 100.0;

/// Residual fire audio (pistol/AK ambient residual cue).
pub const ANGRY_MOB_FIRE_AUDIO: &str = "AngryMobWeaponPistol";

/// Normalize template name for residual matching.
fn alnum_lower(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Whether template is a residual Angry Mob nexus (the playable mob unit).
///
/// Fail-closed: name residual (not full KindOf MOB_NEXUS / SpawnBehavior matrix).
/// Excludes individual mob members, projectiles, weapons, and command tokens.

/// Kind of residual Angry Mob thrown projectile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AngryMobProjectileKind {
    Rock,
    Molotov,
}

/// Continuation of a launched rock or Molotov on its receiving projectile.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AngryMobProjectileFlight {
    pub kind: AngryMobProjectileKind,
    pub from: Vec3,
    pub aim: Vec3,
    pub launch_frame: u32,
    pub flight_frames: std::num::NonZeroU32,
    pub intended_target: Option<ObjectId>,
}

impl AngryMobProjectileKind {
    pub fn projectile_name(self) -> &'static str {
        match self {
            Self::Rock => ANGRY_MOB_ROCK_PROJECTILE,
            Self::Molotov => ANGRY_MOB_MOLOTOV_PROJECTILE,
        }
    }
    pub fn weapon_speed(self) -> f32 {
        match self {
            Self::Rock => ANGRY_MOB_ROCK_WEAPON_SPEED,
            Self::Molotov => ANGRY_MOB_MOLOTOV_WEAPON_SPEED,
        }
    }
    pub fn damage(self) -> f32 {
        match self {
            Self::Rock => ANGRY_MOB_ROCK_DAMAGE,
            Self::Molotov => ANGRY_MOB_MOLOTOV_DAMAGE,
        }
    }
    pub fn radius(self) -> f32 {
        match self {
            Self::Rock => ANGRY_MOB_ROCK_RADIUS,
            Self::Molotov => ANGRY_MOB_MOLOTOV_RADIUS,
        }
    }
    pub fn first_height(self) -> f32 {
        match self {
            Self::Rock => ANGRY_MOB_ROCK_FIRST_HEIGHT,
            Self::Molotov => ANGRY_MOB_MOLOTOV_FIRST_HEIGHT,
        }
    }
    pub fn second_height(self) -> f32 {
        match self {
            Self::Rock => ANGRY_MOB_ROCK_SECOND_HEIGHT,
            Self::Molotov => ANGRY_MOB_MOLOTOV_SECOND_HEIGHT,
        }
    }
}

/// Cubic Bezier point residual (DumbProjectileBehavior First/SecondHeight + indents).
pub fn angry_mob_projectile_bezier_point(
    from: Vec3,
    to: Vec3,
    t: f32,
    kind: AngryMobProjectileKind,
) -> Vec3 {
    let t = t.clamp(0.0, 1.0);
    let delta = to - from;
    let p0 = from;
    let p3 = to;
    let p1 = from + delta * ANGRY_MOB_PROJ_FIRST_PERCENT_INDENT + Vec3::Y * kind.first_height();
    let p2 = from + delta * ANGRY_MOB_PROJ_SECOND_PERCENT_INDENT + Vec3::Y * kind.second_height();
    let u = 1.0 - t;
    p0 * (u * u * u) + p1 * (3.0 * u * u * t) + p2 * (3.0 * u * t * t) + p3 * (t * t * t)
}

/// Flight frames from horizontal distance / WeaponSpeed @ 30 FPS.
pub fn angry_mob_projectile_flight_frames(
    from: Vec3,
    to: Vec3,
    kind: AngryMobProjectileKind,
) -> u32 {
    let dx = to.x - from.x;
    let dz = to.z - from.z;
    let dist = (dx * dx + dz * dz).sqrt().max(1.0);
    let frames = (dist / (kind.weapon_speed() / ANGRY_MOB_LOGIC_FPS)).ceil() as u32;
    frames.max(1)
}

/// Splash damage at distance for rock/molotov residual.
pub fn angry_mob_projectile_damage_at(kind: AngryMobProjectileKind, distance: f32) -> f32 {
    if distance <= kind.radius() + 0.001 {
        kind.damage()
    } else {
        0.0
    }
}

/// Alternate rock/molotov residual by tick counter (member mix honesty).
pub fn angry_mob_projectile_kind_for_tick(tick_index: u32) -> AngryMobProjectileKind {
    if tick_index % 3 == 2 {
        AngryMobProjectileKind::Molotov
    } else {
        AngryMobProjectileKind::Rock
    }
}

/// Whether `alnum_lower(s)` contains "angrymob", without allocating.
fn alnum_lower_contains_angrymob(s: &str) -> bool {
    const NEEDLE: &[u8] = b"angrymob";
    let mut window = [0u8; 8];
    let mut seen = 0usize;
    for b in s.bytes().filter(u8::is_ascii_alphanumeric) {
        window.copy_within(1.., 0);
        window[7] = b.to_ascii_lowercase();
        seen += 1;
        if seen >= NEEDLE.len() && window == *NEEDLE {
            return true;
        }
    }
    false
}

pub fn is_angry_mob_nexus_template(template_name: &str) -> bool {
    // Every accepting branch below needs "angrymob" in the folded name; this
    // runs per object per frame, so reject the rest without allocating.
    if !alnum_lower_contains_angrymob(template_name) {
        return false;
    }
    let n = alnum_lower(template_name);
    if n.is_empty() {
        return false;
    }
    // Explicit residual test / shorthand names.
    if n == "testangrymob" || n == "test_angry_mob" || n == "testangrymobnexus" {
        return true;
    }
    // Projectile / weapon / command tokens are not the living nexus.
    if n.contains("projectile")
        || n.contains("weapon")
        || n.contains("command")
        || n.contains("rock") && !n.contains("nexus")
        || n.contains("molotov") && !n.contains("nexus")
        || n.contains("pistol")
        || n.contains("ak47")
    {
        return false;
    }
    // Individual mob members (GLAInfantryAngryMobPistol01, …) are not the nexus.
    if n.contains("angrymob") && !n.contains("nexus") {
        // Allow bare "AngryMob" / "GLAAngryMob" as residual shorthand for nexus.
        if n == "angrymob" || n == "glaangrymob" || n.ends_with("angrymob") {
            return true;
        }
        return false;
    }
    n.contains("angrymobnexus") || n.contains("infantryangrymobnexus")
}

/// Whether residual target can take Angry Mob damage.
///
/// C++ members auto-acquire ENEMIES only (`getNextMoodTarget` →
/// `findClosestEnemy`, AIUpdate.cpp:4619; MobMemberSlavedUpdate.cpp:300).
/// `same_team` is "not player ENEMIES" (Allies / same controller), not
/// faction `Team` equality — 2v2 GLA+China is Allies; FFA same-faction is
/// Enemies. Residual: alive non-self enemy combat kinds, not under construction.
pub fn is_legal_angry_mob_damage_target(
    is_alive: bool,
    same_team: bool,
    is_self: bool,
    under_construction: bool,
    is_attackable_or_combat_kind: bool,
) -> bool {
    is_alive && !same_team && !is_self && !under_construction && is_attackable_or_combat_kind
}

/// 2D distance check residual (C++ FROM_CENTER_2D).
pub fn in_angry_mob_range_2d(mob_pos: (f32, f32), target_pos: (f32, f32), range: f32) -> bool {
    let dx = mob_pos.0 - target_pos.0;
    let dy = mob_pos.1 - target_pos.1;
    dx * dx + dy * dy <= range * range
}

/// Retail GLAAngryMobPistol/Rock/Molotov: AntiAirborneVehicle/Infantry = No.
/// C++ WeaponTemplate ctor `m_antiMask = WEAPON_ANTI_GROUND` (Weapon.cpp:287).
pub const ANGRY_MOB_ANTI_AIR: bool = false;
/// C++ `WEAPON_ANTI_GROUND` — leftover `get_victim_anti_mask` overlap bit.
pub const ANGRY_MOB_WEAPON_ANTI_MASK: u32 = 0x02;

/// C++ `getVictimAntiMask` airborne path plus live Aircraft residual.
/// `PartitionFilterPossibleToAttack` AntiAir=No cannot engage these.
pub fn is_angry_mob_air_target(is_aircraft: bool, airborne_target: bool) -> bool {
    is_aircraft || airborne_target
}

/// Residual PossibleToAttack: GROUND-only weapons skip air victims.
/// Wires leftover `get_victim_anti_mask` / live `weapon_target_anti_mask`.
pub fn angry_mob_possible_to_attack(
    is_aircraft: bool,
    airborne_target: bool,
    victim_anti_mask: u32,
) -> bool {
    if !ANGRY_MOB_ANTI_AIR && is_angry_mob_air_target(is_aircraft, airborne_target) {
        return false;
    }
    (victim_anti_mask & ANGRY_MOB_WEAPON_ANTI_MASK) != 0
}

/// True when mob vs target is C++ ENEMIES (`Object::getRelationship`).
/// `same_team` means not ENEMIES (Allies / same controller). Neutral
/// (oil derricks) is not hostile. Faction `Team` equality is leftover
/// fallback only — live host wires player relationship.
pub fn is_angry_mob_hostile_team(
    mob_team_is_neutral: bool,
    same_team: bool,
    target_is_neutral: bool,
) -> bool {
    if mob_team_is_neutral || target_is_neutral {
        return false;
    }
    !same_team
}

/// Per-member residual fire (C++ one victim per member).
pub fn angry_mob_damage_per_member(armed: bool) -> f32 {
    if armed {
        ANGRY_MOB_DAMAGE_PER_MEMBER_TICK * ANGRY_MOB_ARMED_DAMAGE_MULT
    } else {
        ANGRY_MOB_DAMAGE_PER_MEMBER_TICK
    }
}

/// Residual damage if every live member independently hits the **same** victim.
/// C++ scales with `m_spawnCount`; dead members do not contribute.
pub fn angry_mob_damage_for_tick(member_count: u32, armed: bool) -> f32 {
    angry_mob_damage_per_member(armed) * member_count as f32
}

fn angry_mob_dist2_xz(a: Vec3, b: Vec3) -> f32 {
    let dx = a.x - b.x;
    let dz = a.z - b.z;
    dx * dx + dz * dz
}

/// C++ MobMemberSlavedUpdate.cpp:300-304: each member independently
/// `getNextMoodTarget` (findClosestEnemy from that member) + `aiAttackObject`.
/// Same victim may be chosen by several members; distinct victims never each
/// take the full member-stack.
pub fn assign_angry_mob_member_hits(
    mob_id: ObjectId,
    nexus_pos: Vec3,
    member_origins: &[Vec3],
    victims: &[(ObjectId, Vec3)],
    armed: bool,
) -> Vec<HostAngryMobDamageHit> {
    if member_origins.is_empty() || victims.is_empty() {
        return Vec::new();
    }
    let per = angry_mob_damage_per_member(armed);
    let mut stacked: Vec<(ObjectId, f32)> = Vec::new();
    for &origin in member_origins {
        let Some(&(vid, _)) = victims.iter().min_by(|a, b| {
            let da = angry_mob_dist2_xz(origin, a.1);
            let db = angry_mob_dist2_xz(origin, b.1);
            da.partial_cmp(&db)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.0.0.cmp(&b.0.0))
        }) else {
            break;
        };
        if let Some(entry) = stacked.iter_mut().find(|e| e.0 == vid) {
            entry.1 += per;
        } else {
            stacked.push((vid, per));
        }
    }
    stacked.sort_by(|a, b| {
        let pa = victims
            .iter()
            .find(|v| v.0 == a.0)
            .map(|v| v.1)
            .unwrap_or(nexus_pos);
        let pb = victims
            .iter()
            .find(|v| v.0 == b.0)
            .map(|v| v.1)
            .unwrap_or(nexus_pos);
        angry_mob_dist2_xz(nexus_pos, pa)
            .partial_cmp(&angry_mob_dist2_xz(nexus_pos, pb))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.0.cmp(&b.0.0))
    });
    stacked
        .into_iter()
        .map(|(target_id, damage)| HostAngryMobDamageHit {
            target_id,
            damage,
            mob_id,
        })
        .collect()
}

/// C++ `PartitionFilterStealthedAndUndetected(me, false)` reject.
/// Leftover `PartitionFilterStealthedAndUndetected` already matches C++
/// (`partition_filters.rs`). Live residual applies the same predicate as
/// `Object::is_effectively_stealthed`: STEALTHED && !DETECTED && !DISGUISED.
#[inline]
pub fn angry_mob_skips_stealthed_undetected(
    stealthed: bool,
    detected: bool,
    disguised: bool,
) -> bool {
    stealthed && !detected && !disguised
}

/// C++ SpawnBehavior::computeAggregateStates sets OBJECT_STATUS_MASKED
/// (`SpawnBehavior.cpp:995`) so weapons skip the 99999-HP nexus. Live
/// `Object::is_selectable` treats MASKED as unselectable, which made the
/// playable mob a turret. Keep the nexus unmasked; weapons skip it via
/// `is_angry_mob_nexus_template`.
pub fn angry_mob_nexus_should_be_masked() -> bool {
    false
}

/// C++ WeaponSet OBJECT_STATUS_MASKED override: the nexus is not a victim.
pub fn angry_mob_nexus_is_weapon_target() -> bool {
    false
}

/// C++ MobMemberSlavedUpdate MustCatchUpRadius default.
pub const ANGRY_MOB_MUST_CATCH_UP_RADIUS: f32 = 50.0;

/// Orbit slot around the nexus (host XZ). Members path here; they are not teleported.
pub fn angry_mob_member_orbit_destination(origin: Vec3, slot: u32) -> Vec3 {
    use std::f32::consts::PI;
    let angle = (slot as f32) * (2.0 * PI / 8.0);
    let radius = 8.0 + (slot % 3) as f32 * 2.0;
    Vec3::new(
        origin.x + angle.cos() * radius,
        origin.y,
        origin.z + angle.sin() * radius,
    )
}

/// C++ evaluateSoloNexus / IGNORED_IN_GUI slaver remap: clicking a member
/// commands the nexus.
pub fn remap_angry_mob_selection_id(
    is_member: bool,
    nexus_id: Option<ObjectId>,
    self_id: ObjectId,
) -> ObjectId {
    if is_member {
        nexus_id.unwrap_or(self_id)
    } else {
        self_id
    }
}

/// Per-nexus residual state (SpawnBehavior slaves + fire cadence).

#[derive(Debug, Clone)]
pub struct HostAngryMobState {
    pub object_id: ObjectId,
    birth: Option<u64>,
    pub team: Team,
    /// Next absolute frame for aggregate fire damage tick.
    pub next_tick_frame: u32,
    /// Position snapshot at last plan (diagnostic).
    pub position: Vec3,
    /// Total damage dealt by this mob (honesty).
    pub total_damage_applied: f32,
    /// Damage application events (object×tick).
    pub damage_applications: u32,
}

impl HostAngryMobState {
    pub fn new(object_id: ObjectId, team: Team, position: Vec3, activate_frame: u32) -> Self {
        Self {
            object_id,
            birth: None,
            team,
            // Immediate first tick so residual damage is observable on first update.
            next_tick_frame: activate_frame,
            position,
            total_damage_applied: 0.0,
            damage_applications: 0,
        }
    }

    pub fn is_due_tick(&self, current_frame: u32) -> bool {
        current_frame >= self.next_tick_frame
    }
}

/// Damage application plan for a single victim this tick.
#[derive(Debug, Clone, Copy)]
pub struct HostAngryMobDamageHit {
    pub target_id: ObjectId,
    pub damage: f32,
    pub mob_id: ObjectId,
}

/// Result of resolving one mob's damage tick.
#[derive(Debug, Clone)]
pub struct HostAngryMobTickPlan {
    pub mob_id: ObjectId,
    pub source_team: Team,
    pub member_count: u32,
    pub hits: Vec<HostAngryMobDamageHit>,
}

/// Host residual registry for Angry Mob nexus units.
#[derive(Debug, Clone, Default)]
pub struct HostAngryMobRegistry {
    /// Active residual mobs keyed by object id (stable order via vec).
    active: Vec<HostAngryMobState>,
    /// Honesty: member objects spawned residual.
    pub members_spawned: u32,
    /// Total residual fire ticks that applied ≥1 hit.
    pub fire_ticks: u32,
    /// Total residual damage applications (object×tick).
    pub damage_applications: u32,
    /// Total residual damage applied.
    pub total_damage_applied: f32,
    /// Objects destroyed by residual mob fire.
    pub objects_destroyed: u32,
}

impl HostAngryMobRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn record_member_spawned(&mut self, n: u32) {
        self.members_spawned = self.members_spawned.saturating_add(n);
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn active_mobs(&self) -> &[HostAngryMobState] {
        &self.active
    }

    pub fn active_mobs_mut(&mut self) -> &mut [HostAngryMobState] {
        &mut self.active
    }

    /// Ensure living nexus objects are tracked; drop dead / removed.
    pub fn sync_mobs(&mut self, living: &[(ObjectId, Team, Vec3, u64)], current_frame: u32) {
        self.active.retain(|mob| {
            living.iter().any(|(id, _, _, birth)| {
                *id == mob.object_id && mob.birth.is_none_or(|old| old == *birth)
            })
        });
        for (id, team, pos, birth) in living {
            if let Some(m) = self.active.iter_mut().find(|m| m.object_id == *id) {
                m.team = *team;
                m.position = *pos;
                m.birth = Some(*birth);
            } else {
                let mut mob = HostAngryMobState::new(*id, *team, *pos, current_frame);
                mob.birth = Some(*birth);
                self.active.push(mob);
            }
        }
        self.active.sort_by_key(|m| m.object_id.0);
    }

    /// Plan damage ticks for all mobs due this frame.
    ///
    /// `candidates`: (id, pos, team, alive, legal_combat_kind,
    /// under_construction, stealthed_undetected)
    ///
    /// C++ each member attacks one victim. After filters, assign independently
    /// (closest from member/orbit origin) — do not apply 4*N to every hostile.
    /// Faction `Team` residual for leftover tests; live host uses
    /// [`Self::plan_due_ticks_with_enemies`].
    pub fn plan_due_ticks(
        &self,
        current_frame: u32,
        candidates: &[(ObjectId, Vec3, Team, bool, bool, bool, bool)],
        armed_by_team: impl Fn(Team) -> bool,
        member_origins: impl Fn(ObjectId) -> Vec<Vec3>,
    ) -> Vec<HostAngryMobTickPlan> {
        self.plan_due_ticks_with_enemies(
            current_frame,
            candidates,
            armed_by_team,
            |_, mob_team, _, team| {
                is_angry_mob_hostile_team(
                    mob_team == Team::Neutral,
                    team == mob_team,
                    team == Team::Neutral,
                )
            },
            member_origins,
        )
    }

    /// Like [`Self::plan_due_ticks`], but hostility is C++ ENEMIES
    /// (`Object::getRelationship` / `Player::getRelationship`). Live host
    /// passes player relationship so 2v2 cross-faction allies are skipped
    /// and FFA same-faction enemies are acquired.
    pub fn plan_due_ticks_with_enemies(
        &self,
        current_frame: u32,
        candidates: &[(ObjectId, Vec3, Team, bool, bool, bool, bool)],
        armed_by_team: impl Fn(Team) -> bool,
        is_enemies: impl Fn(ObjectId, Team, ObjectId, Team) -> bool,
        member_origins: impl Fn(ObjectId) -> Vec<Vec3>,
    ) -> Vec<HostAngryMobTickPlan> {
        let mut plans = Vec::new();
        for mob in &self.active {
            if !mob.is_due_tick(current_frame) {
                continue;
            }
            let armed = armed_by_team(mob.team);
            let mob_neutral = mob.team == Team::Neutral;
            let mut victims: Vec<(ObjectId, Vec3)> = Vec::new();
            for &(id, pos, team, alive, combat_kind, under_construction, stealthed_undetected) in
                candidates
            {
                if id == mob.object_id {
                    continue;
                }
                let enemies = is_enemies(mob.object_id, mob.team, id, team);
                // Leftover helpers take `same_team` = not player ENEMIES.
                let same_team = !enemies;
                let target_neutral = team == Team::Neutral;
                if !is_angry_mob_hostile_team(mob_neutral, same_team, target_neutral) {
                    continue;
                }
                if !is_legal_angry_mob_damage_target(
                    alive,
                    same_team,
                    false,
                    under_construction,
                    combat_kind,
                ) {
                    continue;
                }
                if !in_angry_mob_range_2d(
                    (mob.position.x, mob.position.z),
                    (pos.x, pos.z),
                    ANGRY_MOB_ATTACK_RANGE,
                ) {
                    continue;
                }
                // C++ PartitionFilterStealthedAndUndetected(me, false).
                if stealthed_undetected {
                    continue;
                }
                victims.push((id, pos));
            }
            let origins = member_origins(mob.object_id);
            if origins.is_empty() {
                continue;
            }
            let hits = assign_angry_mob_member_hits(
                mob.object_id,
                mob.position,
                &origins,
                &victims,
                armed,
            );
            plans.push(HostAngryMobTickPlan {
                mob_id: mob.object_id,
                source_team: mob.team,
                member_count: origins.len() as u32,
                hits,
            });
        }
        plans.sort_by_key(|p| p.mob_id.0);
        plans
    }

    /// Record results after GameLogic applied a tick's damage.
    pub fn record_tick_complete(
        &mut self,
        mob_id: ObjectId,
        damage_applied: f32,
        applications: u32,
        destroyed: u32,
        current_frame: u32,
        had_hits: bool,
    ) {
        if let Some(mob) = self.active.iter_mut().find(|m| m.object_id == mob_id) {
            mob.total_damage_applied += damage_applied;
            mob.damage_applications = mob.damage_applications.saturating_add(applications);
            mob.next_tick_frame = current_frame.saturating_add(ANGRY_MOB_TICK_INTERVAL_FRAMES);
        }
        if had_hits {
            self.fire_ticks = self.fire_ticks.saturating_add(1);
        }
        self.total_damage_applied += damage_applied;
        self.damage_applications = self.damage_applications.saturating_add(applications);
        self.objects_destroyed = self.objects_destroyed.saturating_add(destroyed);
    }
}

// --- Wave 69 residual honesty peels (retail weapon / body / upgrade) ---

/// Convert residual msec → logic frames @ 30 FPS (round half-up).
pub fn angry_mob_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * ANGRY_MOB_LOGIC_FPS / 1000.0).round() as u32
}

/// Retail GLAAngryMobPistolWeapon PrimaryDamage residual.
pub const ANGRY_MOB_PISTOL_DAMAGE: f32 = 10.0;
/// Retail pistol AttackRange residual.
pub const ANGRY_MOB_PISTOL_RANGE: f32 = 100.0;
/// Retail pistol DelayBetweenShots residual (msec).
pub const ANGRY_MOB_PISTOL_DELAY_MS: u32 = 250;
/// Retail pistol ClipSize residual.
pub const ANGRY_MOB_PISTOL_CLIP: u32 = 8;
/// Retail pistol ClipReloadTime residual (msec).
pub const ANGRY_MOB_PISTOL_CLIP_RELOAD_MS: u32 = 3_000;
/// Retail pistol DamageType residual.
pub const ANGRY_MOB_PISTOL_DAMAGE_TYPE: &str = "MOLOTOV_COCKTAIL";
/// Retail pistol DeathType residual.
pub const ANGRY_MOB_PISTOL_DEATH_TYPE: &str = "NORMAL";
/// Retail GLAAngryMobPistolWeapon name residual.
pub const ANGRY_MOB_PISTOL_WEAPON: &str = "GLAAngryMobPistolWeapon";
/// Retail SpawnReplaceDelay residual (msec).
pub const ANGRY_MOB_SPAWN_REPLACE_DELAY_MS: u32 = 30_000;

/// Retail nexus MaxHealth residual (effectively immortal AggregateHealth).
pub const ANGRY_MOB_MAX_HEALTH: f32 = 99_999.0;
/// Retail BuildCost residual.
pub const ANGRY_MOB_BUILD_COST: u32 = 800;
/// Retail BuildTime residual (seconds).
pub const ANGRY_MOB_BUILD_TIME_SEC: f32 = 15.0;
/// Retail BuildTime → frames @ 30 FPS.
pub const ANGRY_MOB_BUILD_TIME_FRAMES: u32 = 450;
/// Retail VisionRange residual.
pub const ANGRY_MOB_VISION_RANGE: f32 = 150.0;
/// Retail ShroudClearingRange residual.
pub const ANGRY_MOB_SHROUD_CLEARING_RANGE: f32 = 0.0;
/// Retail TransportSlotCount residual (not transportable).
pub const ANGRY_MOB_TRANSPORT_SLOT_COUNT: u32 = 0;
/// Retail nexus locomotor speed residual.
pub const ANGRY_MOB_LOCOMOTOR_SPEED: f32 = 18.0;

/// Retail ArmTheMob BuildCost residual.
pub const ARM_THE_MOB_BUILD_COST: u32 = 1_000;
/// Retail ArmTheMob BuildTime residual (seconds).
pub const ARM_THE_MOB_BUILD_TIME_SEC: f32 = 30.0;
/// Retail ArmTheMob BuildTime → frames.
pub const ARM_THE_MOB_BUILD_TIME_FRAMES: u32 = 900;
/// Retail ArmTheMob research audio residual.
pub const ARM_THE_MOB_RESEARCH_SOUND: &str = "AngryMobVoiceUpgradeArmTheMob";

impl HostAngryMobRegistry {
    pub fn snapshot(&self) -> AngryMobRecordSnapshot {
        AngryMobRecordSnapshot {
            active: self
                .active
                .iter()
                .map(|mob| AngryMobSnapshot {
                    object_id: mob.object_id,
                    team: mob.team,
                    next_tick_frame: mob.next_tick_frame,
                    position_bits: mob.position.to_array().map(f32::to_bits),
                    total_damage_applied_bits: mob.total_damage_applied.to_bits(),
                    damage_applications: mob.damage_applications,
                })
                .collect(),
            members_spawned: self.members_spawned,
            fire_ticks: self.fire_ticks,
            damage_applications: self.damage_applications,
            total_damage_applied_bits: self.total_damage_applied.to_bits(),
            objects_destroyed: self.objects_destroyed,
        }
    }

    pub fn from_snapshot(snapshot: &AngryMobRecordSnapshot) -> Self {
        Self {
            active: snapshot
                .active
                .iter()
                .map(|mob| HostAngryMobState {
                    object_id: mob.object_id,
                    birth: None,
                    team: mob.team,
                    next_tick_frame: mob.next_tick_frame,
                    position: mob.position(),
                    total_damage_applied: mob.total_damage_applied(),
                    damage_applications: mob.damage_applications,
                })
                .collect(),
            members_spawned: snapshot.members_spawned,
            fire_ticks: snapshot.fire_ticks,
            damage_applications: snapshot.damage_applications,
            total_damage_applied: snapshot.total_damage_applied(),
            objects_destroyed: snapshot.objects_destroyed,
        }
    }
}

/// Typed Angry Mob registry state. Positions and damage totals retain exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AngryMobRecordSnapshot {
    pub active: Vec<AngryMobSnapshot>,
    pub members_spawned: u32,
    pub fire_ticks: u32,
    pub damage_applications: u32,
    pub total_damage_applied_bits: u32,
    pub objects_destroyed: u32,
}

impl AngryMobRecordSnapshot {
    pub fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}

/// One typed Angry Mob nexus combat-cadence row. The runtime birth generation
/// is rebound by the first receiving-world synchronization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AngryMobSnapshot {
    pub object_id: ObjectId,
    pub team: Team,
    pub next_tick_frame: u32,
    pub position_bits: [u32; 3],
    pub total_damage_applied_bits: u32,
    pub damage_applications: u32,
}

impl AngryMobSnapshot {
    pub fn position(&self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.position_bits[0]),
            f32::from_bits(self.position_bits[1]),
            f32::from_bits(self.position_bits[2]),
        )
    }

    pub fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}
