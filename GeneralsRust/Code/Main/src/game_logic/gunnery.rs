//! Bullets, for every gun in the game. A round leaves the muzzle, spreads
//! with distance and lands somewhere: in the man it was meant for, in the one
//! beside him, in armour or in the dirt. The same record is what the renderer
//! draws, so the flash, the streak and the puff always agree with the hit.
//!
//! Enhanced rules only. Average damage per second stays as authored: a miss
//! costs what the hits that land give back.
use generals_game_domain::math::PortableMath as _;
use super::combat::PendingProjectile;
use super::game_logic::world_combat::weapon_visual_capture::PendingWeaponVisualDispatchCapture as Capture;
use super::hit_cause::Cause;
use super::{GameLogic, KindOf, Object, ObjectId};
use generals_sim::damage::DamageType;
use generals_sim::material::Material;
use generals_sim::weapon::WeaponDefinition;
use glam::{Vec2, Vec3, Vec3Swizzles};

/// Ticks a round is remembered: until its last dust has settled.
pub(crate) const ROUND_TICKS: u32 = 40;
const MOST: usize = 400;

/// One round fired, in world space with Y up.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Round {
    pub from: Vec3,
    pub to: Vec3,
    pub tick: u32,
    pub seed: u32,
    /// 1 for a rifle, more for heavier guns.
    pub calibre: f32,
    /// What it struck. None is the ground.
    pub struck: Option<Material>,
}

/// Signed distance between nearby combat frames, including across frame zero.
/// All effect lifetimes and scheduled bursts are shorter than half a counter.
pub(super) fn tick_age(now: u32, tick: u32) -> i32 {
    now.wrapping_sub(tick) as i32
}

impl Round {
    /// Rotary bursts include a few shots scheduled just beyond this tick.
    /// A signed relative age keeps those shots pending across frame wrap.
    pub(crate) fn age_ticks(&self, now: u32) -> i32 {
        tick_age(now, self.tick)
    }

    pub(crate) fn pending_or_visible(&self, now: u32) -> bool {
        self.age_ticks(now) < ROUND_TICKS as i32
    }
}

/// Energy released at one point: propellant at a muzzle or a warhead going off.
/// The renderer sizes the smoke, fire and dust from it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Charge {
    pub at: Vec3,
    pub tick: u32,
    pub damage: f32,
    pub reach: f32,
    pub kind: ChargeKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum ChargeKind {
    Gun,
    Rocket,
    Blast,
    /// Gas or fumes that caught fire in the open.
    Vapour,
}

/// Ticks a point of a trail is remembered.
const WAKE_TICKS: u32 = 170;
const MOST_WAKES: usize = 90;

/// How big a motor is, 1 for a shoulder-fired rocket. None without a motor.
pub(crate) fn motor_size(exhaust: &str, damage: f32) -> Option<f32> {
    if exhaust.is_empty() || exhaust.eq_ignore_ascii_case("none") { return None; }
    let name = exhaust.to_ascii_lowercase();
    // Strategic missiles carry their damage in what they turn into.
    let damage = if name.contains("neutron") { 2200. } else if name.contains("scud") { damage.max(600.) } else { damage };
    Some((damage.max(1.).p_cbrt() / 3.4).clamp(0.75, 3.8))
}

/// Where the nozzle is. Cruise and ballistic missiles are long, and their
/// position is the middle of the body.
pub(crate) fn nozzle(exhaust: &str, at: Vec3, velocity: Vec3) -> Vec3 {
    let name = exhaust.to_ascii_lowercase();
    let half = if name.contains("tomahawk") || name.contains("scud") { 11.5 } else { 0. };
    at - velocity.normalize_or_zero() * half
}

/// Rockets leave their tubes a little apart and climbing, then bend onto the
/// target. Point-blank shots and big missiles, which climb anyway, go straight.
pub(crate) fn scatter_launch(pose: glam::Mat4, target: Vec3, id: u32) -> glam::Mat4 {
    let from = pose.w_axis.truncate();
    let room = ((from.distance(target) - 45.) / 90.).clamp(0., 1.);
    let forward = pose.x_axis.truncate();
    if room <= 0. || forward.y.abs() > 0.5 { return pose; }
    let Some(side) = forward.cross(Vec3::Y).try_normalize() else { return pose };
    let yaw = (noise(id, 41) - 0.5) * 0.62 * room;
    let climb = (0.10 + 0.26 * noise(id, 42)) * room;
    let turn = glam::Quat::from_rotation_y(yaw) * glam::Quat::from_axis_angle(side, climb);
    glam::Mat4::from_translation(from) * glam::Mat4::from_quat(turn) * glam::Mat4::from_translation(-from) * pose
}

/// Wide arcs need a seeker that can close them.
pub(crate) fn sharpen_seeker(missile: &mut Object) {
    let least = 230f32.to_radians();
    let m = &mut missile.movement;
    m.turn_rate = m.turn_rate.max(least);
    m.turn_rate_damaged = m.turn_rate_damaged.max(least);
}

/// Ticks a charge is remembered: as long as its cloud can hang.
pub(crate) const CHARGE_TICKS: u32 = 240;

/// Where a rocket motor has been, for the smoke it leaves.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Flown {
    pub id: u32,
    pub size: f32,
    pub kind: Option<super::rocket::Rocket>,
    pub points: Vec<(Vec3, u32)>,
}

/// Fixed character of one man, 0 to 1. Shared by the rules and the picture.
pub(crate) fn noise(id: u32, salt: u32) -> f32 {
    let mut x = id.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.
}

/// More than half of all riflemen drop to a knee to shoot. A man keeps his habit.
pub(crate) fn kneels(id: u32) -> bool {
    noise(id, 7) < 0.55
}

/// Only single-target gunfire uses the accuracy and tracer model. A shell
/// or area weapon can share the same damage type but owns its impact point,
/// falloff and damage budget for all victims.
fn fires_bullets(rule: &WeaponDefinition) -> bool {
    matches!(rule.damage_type, DamageType::SmallArms | DamageType::Gattling | DamageType::Sniper | DamageType::ComancheVulcan)
        && rule.primary_damage_radius == 0.
        && rule.secondary_damage_radius == 0.
        && !rule.is_laser()
        && (rule.projectile_name.is_empty() || rule.projectile_name.eq_ignore_ascii_case("none"))
        // Knives, fists and mine probes share the damage type.
        && rule.attack_range > 15.
}

/// Muzzle of an aimed gun: ahead, above and to the right of the man's feet.
/// The renderer poses its rifles to match; a test holds the two together.
pub(crate) fn stance(id: u32, heavy: bool, prone: bool) -> [f32; 3] {
    if prone { [10.4, 2.5, 1.2] }
        else if heavy { [8.7, 9.6, 1.45] }
        else if kneels(id) { [9.7, 7., 1.6] }
        else { [10., 11., 1.3] }
}

impl Object {
    /// Where a soldier's muzzle is when he aims at `to`.
    fn muzzle(&self, to: Vec3, heavy: bool) -> Vec3 {
        let at = self.get_position();
        let ahead = (to - at).xz().try_normalize().unwrap_or(Vec2::X);
        let [out, up, right] = stance(self.id.0, heavy, self.display.appearance.prone_timer > 0.);
        let ground = ahead * out - ahead.perp() * right;
        at + Vec3::new(ground.x, up, ground.y)
    }

    /// Mouth of a launch tube on the right shoulder.
    pub(in crate::game_logic) fn tube_mouth(&self, to: Vec3) -> Vec3 {
        let at = self.get_position();
        let ahead = (to - at).xz().try_normalize().unwrap_or(Vec2::X);
        let ground = ahead * 5. - ahead.perp() * 1.35;
        at + Vec3::new(ground.x, if kneels(self.id.0) { 7.6 } else { 11.5 }, ground.y)
    }

    /// Not before `frame`. Never brings a shot forward.
    pub(super) fn hold_fire(&mut self, slot: u8, frame: u32) {
        if let Some(weapon) = self.armament.slot_mut(slot)
            && weapon.next_fire_frame < frame
        {
            weapon.next_fire_frame = frame;
            weapon.frame_clock_active = true;
            weapon.frame_clock_status = generals_sim::weapon::WeaponFireStatus::BetweenFiringShots;
        }
    }

    /// Fired or was hit within the last few seconds.
    pub(crate) fn roused(&self, frame: u32) -> bool {
        const MEMORY: u32 = 240;
        self.targeting.target.is_some()
            || self.active_body_ledger.last_damage_timestamp.is_some_and(|t| frame.saturating_sub(t) < MEMORY)
            || self.armament.selected_slot().and_then(|slot| self.armament.slot(slot))
                .is_some_and(|w| w.last_fire_frame > 0 && frame.saturating_sub(w.last_fire_frame) < MEMORY)
    }
}

/// A building that was brought down.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Fall {
    pub id: ObjectId,
    pub at: Vec3,
    pub radius: f32,
    pub tick: u32,
    /// What finished it, and from where.
    pub cause: Cause,
    pub from: Vec3,
    /// From its foot to where its top came down. Zero if it sank where it stood.
    #[serde(default)]
    pub over: Vec2,
}

/// A hit that cost a standing building health: the point, and what is left.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Knock {
    pub id: ObjectId,
    pub at: Vec3,
    pub tick: u32,
    pub left: f32,
    pub cause: Cause,
    /// Health it cost.
    pub lost: f32,
}

/// Debris, smoke and the temporary infantry cover share one end point.
pub(crate) const SMOULDER: u32 = 18 * generals_sim::time::LOGIC_HZ;

impl GameLogic {
    /// Expire short-lived records once per tick. A burst can add hundreds
    /// of rounds in a tick, and the last shot may be followed by silence.
    pub(in crate::game_logic) fn expire_combat_effects(&mut self, frame: u32) {
        self.weapons.gunnery.rounds.retain(|r| r.pending_or_visible(frame));
        self.weapons.gunnery.charges.retain(|c| frame.wrapping_sub(c.tick) < CHARGE_TICKS);
        self.weapons.gunnery.falls.retain(|fall| frame.wrapping_sub(fall.tick) < SMOULDER);
    }

    pub(in crate::game_logic) fn note_charge(&mut self, kind: ChargeKind, at: Vec3, damage: f32, reach: f32) {
        if !self.rules.motion_rules.enhanced() || !at.is_finite() || damage <= 0. { return; }
        let now = self.timing.frame;
        if self.weapons.gunnery.charges.len() >= 240 {
            self.weapons.gunnery.charges.retain(|c| now.wrapping_sub(c.tick) < CHARGE_TICKS / 2);
        }
        if self.weapons.gunnery.charges.len() >= 480 { self.weapons.gunnery.charges.drain(..120); }
        self.weapons.gunnery.charges.push(Charge { at, tick: now, damage, reach, kind });
        if matches!(kind, ChargeKind::Blast | ChargeKind::Vapour) && reach > 4. {
            self.frighten(None, at, (reach * 1.8).min(260.), (0.25 + damage * 0.004).min(1.1));
        }
    }

    /// A building that was killed leaves its own pieces behind.
    pub(in crate::game_logic) fn note_fall(&mut self, id: ObjectId) {
        if !self.rules.motion_rules.enhanced() { return; }
        let now = self.timing.frame;
        let Some(o) = self.objects.get(&id) else { return };
        // Bridges, towers that topple in one piece, mines and holes have their own end.
        if !o.is_kind_of(KindOf::Structure) || o.is_kind_of(KindOf::Bridge) || o.is_kind_of(KindOf::LandmarkBridge)
            || o.is_kind_of(KindOf::BridgeTower) || o.thing().template.destruction.authored_structure_topple
            || o.status.sold || o.life.rebuild_hole.present || o.effects.mine_data.is_some()
            || o.status.under_construction && o.work.construction.percent < 0.3 { return; }
        let last = self.weapons.gunnery.knocks.iter().rfind(|k| k.id == id);
        let height = Self::falling_height(o);
        let over = self.collapse_fall_direction(id).map(Vec2::from).filter(|_| height >= super::landscape::FALLS_OVER)
            .zip(o.surface_release()).map_or(Vec2::ZERO, |(way, walls)| {
                let at = o.get_position();
                self.heap_reaches(id, at, way, walls.radius.clamp(4., 60.), height) - at.xz()
            });
        let fall = Fall {
            id, at: o.get_position(), radius: o.geometry_info().bounding_circle_radius(), tick: now,
            cause: last.map_or(Cause::Bullet, |k| k.cause), from: last.map_or(o.get_position(), |k| k.at), over,
        };
        let fall_cause = fall.cause;
        self.weapons.gunnery.falls.push(fall);
        self.bury_crew(id, fall_cause);
        self.drop_masonry(id);
    }

    /// Note where every burning motor is, once per tick.
    pub(in crate::game_logic) fn trace_motors(&mut self) {
        if !self.rules.motion_rules.enhanced() { return; }
        let now = self.timing.frame;
        for wake in &mut self.weapons.gunnery.wakes { wake.points.retain(|(_, tick)| now.wrapping_sub(*tick) < WAKE_TICKS); }
        self.weapons.gunnery.wakes.retain(|wake| !wake.points.is_empty());
        for p in self.weapons.combat_system.projectiles_snapshot() {
            let Some(size) = motor_size(&p.exhaust_name, p.damage) else { continue };
            if !p.position.is_finite() { continue; }
            let at_nozzle = nozzle(&p.exhaust_name, p.position, p.velocity);
            let id = p.id.0;
            if let Some(wake) = self.weapons.gunnery.wakes.iter_mut().find(|w| w.id == id) {
                if wake.points.last().is_none_or(|(at, _)| at.distance_squared(at_nozzle) > 0.25) {
                    wake.points.push((at_nozzle, now));
                }
            } else if self.weapons.gunnery.wakes.len() < MOST_WAKES {
                self.weapons.gunnery.wakes.push(Flown { id, size, kind: super::rocket::Rocket::of(&p.projectile_object_name), points: vec![(at_nozzle, now)] });
            }
        }
    }

    /// Bend an air strike's missile onto its target. Each one picks its own
    /// spot, so a salvo walks over the target instead of one hole.
    pub(in crate::game_logic) fn steer_strike_missile(
        &mut self,
        id: ObjectId,
        aim: Vec3,
        effects: &mut super::ScriptPresentationEffects<'_>,
    ) {
        let r = |salt| noise(id.0, salt);
        let spot = Vec2::from_angle(std::f32::consts::TAU * r(51)) * (22. * r(52).sqrt());
        let mut aim = aim + Vec3::new(spot.x, 0., spot.y);
        aim.y = self.terrain_ground_height_at(aim).unwrap_or(aim.y);
        let Some(o) = self.objects.get_mut(&id) else { return };
        let at = o.get_position();
        let step = o.velocity_per_tick();
        let speed = step.length().clamp(26., 46.);
        let now = step.normalize_or(Vec3::NEG_Y);
        let left = aim - at;
        // The turn tightens as it closes in.
        let grip = (0.22 + 14. / left.length().max(1.)).min(1.);
        let way = now.lerp(left.normalize_or(Vec3::NEG_Y), grip).normalize_or(Vec3::NEG_Y);
        o.set_velocity_per_tick(way * speed.min(left.length().max(6.)));
        let side = way.cross(Vec3::Y).normalize_or(Vec3::Z);
        let up = side.cross(way);
        let pose = glam::Mat4::from_cols(way.extend(0.), up.extend(0.), side.extend(0.), at.extend(1.));
        o.set_transform_matrix_with_partition_owner(pose, self.timing.frame, effects, &mut self.partition_manager);
    }

    /// The same for a missile that flies outside the projectile system.
    pub(in crate::game_logic) fn trace_rocket(&mut self, id: u32, at: Vec3, damage: f32) {
        if !self.rules.motion_rules.enhanced() { return; }
        let Some(size) = motor_size("MissileExhaust", damage) else { return };
        let now = self.timing.frame;
        if let Some(wake) = self.weapons.gunnery.wakes.iter_mut().find(|w| w.id == id) {
            wake.points.push((at, now));
        } else if self.weapons.gunnery.wakes.len() < MOST_WAKES {
            self.weapons.gunnery.wakes.push(Flown { id, size, kind: Some(super::rocket::Rocket::Maverick), points: vec![(at, now)] });
        }
    }

    /// A gun or launcher that is not drawn as bullets.
    pub(in crate::game_logic) fn note_muzzle(&mut self, source: ObjectId, slot: u8, at: Vec3) {
        let Some((kind, damage)) = self.objects.get(&source).and_then(|o| o.selected_native_weapon_rule(slot)).map(|rule| {
            let rocket = rule.projectile_exhaust_names.iter().flatten().any(|n| !n.eq_ignore_ascii_case("none"));
            (if rocket { ChargeKind::Rocket } else { ChargeKind::Gun }, rule.primary_damage)
        }) else { return };
        self.note_charge(kind, at, damage, 0.);
    }

    /// Decide where an accepted round goes. Runs after the range check and
    /// before any effect or damage, so everything downstream sees one truth.
    pub(in crate::game_logic) fn spread_round(
        &self, rule: Option<&WeaponDefinition>, shot: &mut PendingProjectile, capture: Option<&mut Capture>,
    ) {
        if !self.rules.motion_rules.enhanced() { return; }
        let Some(rule) = rule.filter(|rule| fires_bullets(rule)) else { return };
        let (Some(source), Some(victim)) = (
            self.objects.get(&shot.shooter_id),
            shot.target_id.and_then(|id| self.objects.get(&id)),
        ) else { return };
        // A marksman takes his time.
        if rule.damage_type == DamageType::Sniper { return; }
        let random = |lo, hi| self.timing.logic_random.next_real(lo, hi);
        let at = victim.get_position();
        let away = (at - shot.shooter_pos).xz();
        let far = (away.length() / rule.attack_range.max(1.)).clamp(0., 1.);
        let mut miss = if victim.is_kind_of(KindOf::Structure) { 0. }
            else if victim.is_kind_of(KindOf::Infantry) { 0.10 + 0.26 * far }
            else { 0.04 + 0.10 * far };
        if victim.movement.velocity.xz().length() > 8. { miss += 0.10; }
        miss *= 1. - 0.22 * source.veterancy.experience.level as u32 as f32;
        // What a hit gives back makes up for distance only. Hugging the
        // ground, cover and a frightened marksman really do save lives.
        let low = if victim.display.appearance.prone_timer > 0. { 0.25 } else { 0. };
        let cover = 0.6 * self.logistics.field_operations.fieldcraft.cover_from(victim.id, -away.normalize_or_zero()).max(self.hidden_by_grass(victim));
        let shaky = 0.3 * self.logistics.field_operations.fieldcraft.fear(source.id, self.timing.frame).min(1.);
        if random(0., 1.) < (1. - miss) * (1. - low) * (1. - cover) * (1. - shaky) {
            // No two wounds are alike.
            shot.damage *= random(0.72, 1.28) / (1. - miss);
            return;
        }
        // Past a shoulder and into the ground behind him.
        let ahead = away.try_normalize().unwrap_or(Vec2::X);
        let side = if random(0., 1.) < 0.5 { -1. } else { 1. };
        let flat = at.xz() + ahead * random(-3., 16.) + ahead.perp() * (side * random(2.2, 3. + 5. * far));
        let mut to = Vec3::new(flat.x, at.y, flat.y);
        to.y = self.terrain_ground_height_at(to).unwrap_or(at.y);
        let struck = self.partition_manager.ids_in_radius(flat.x, flat.y, 12.).into_iter().map(ObjectId)
            .find(|id| *id != victim.id && self.objects.get(id).is_some_and(|o| {
                o.is_alive() && o.is_kind_of(KindOf::Infantry) && o.transit.contained_by.is_none()
                    && o.owner_player_id == victim.owner_player_id
                    && o.get_position().xz().distance_squared(flat) < 16.
            }));
        shot.target_id = struck;
        shot.target_pos = Some(to);
        if let Some(capture) = capture {
            capture.target_id = struck;
            capture.target_pos = Some(to.to_array());
        }
    }

    /// Remember the round for the renderer. True when it draws the whole shot
    /// and the authored flash, shells and tracer must not.
    pub(in crate::game_logic) fn show_round(&mut self, source: ObjectId, capture: &Capture, bone: Option<Vec3>, to: Option<Vec3>) -> bool {
        if !self.rules.motion_rules.enhanced() { return false; }
        let (Some(o), Some(to)) = (self.objects.get(&source), to) else { return false };
        let Some(rule) = o.selected_native_weapon_rule(capture.weapon_slot as u8).filter(|rule| fires_bullets(rule)) else { return false };
        let infantry = o.is_kind_of(KindOf::Infantry);
        let heavy = rule.damage_type == DamageType::Gattling;
        let from = if infantry && o.transit.contained_by.is_none() { o.muzzle(to, heavy) } else {
            bone.unwrap_or_else(|| o.get_position() + Vec3::Y * 9.)
        };
        let victim = capture.target_id.and_then(|id| self.objects.get(&id));
        let seed = source.0.wrapping_mul(0x9E37_79B9) ^ self.timing.frame.wrapping_mul(0x85EB_CA6B) ^ u32::from(capture.fired_barrel);
        let lane = |salt: u32| ((seed ^ salt.wrapping_mul(0x2C1B_3C6D)).wrapping_mul(0x297A_2D39) >> 16) as f32 / 65535. - 0.5;
        // Rounds land all over a target, not in its exact middle.
        let round: f32 = victim.map_or(0., |v| 0.35 * v.geometry_info().bounding_circle_radius().min(24.));
        let scatter = Vec3::new(lane(1) * round, lane(2) * round.min(5.), lane(3) * round);
        let mut end = to + scatter;
        if let Some(v) = victim.filter(|v| !v.is_kind_of(KindOf::Infantry)) {
            // Stop at the near side of a hull or wall.
            end -= (to - from).normalize_or_zero() * f32::min(0.7 * v.geometry_info().bounding_circle_radius(), 0.8 * from.distance(to));
        }
        let round = Round {
            from, to: end, tick: self.timing.frame, seed,
            calibre: match (infantry, rule.damage_type) { (true, DamageType::Sniper) => 1.5, (true, _) if !heavy => 1., (true, _) => 1.25, _ => 2.3 },
            struck: victim.map(Object::body_material),
        };
        let now = self.timing.frame;
        let (side, hit) = (o.owner_player_id, victim.is_some());
        self.frighten(side, end, if heavy { 16. } else { 11. }, if hit { 0.13 } else { 0.09 } * if heavy { 1.8 } else { 1. });
        if self.weapons.gunnery.rounds.len() >= MOST { self.weapons.gunnery.rounds.drain(..MOST / 4); }
        self.weapons.gunnery.rounds.push(round);
        // One authored shot of a rotary gun stands for a burst.
        if heavy || !infantry {
            let gap = (rule.min_delay_between_shots as u32).clamp(1, 14);
            for i in 1..(gap / 2).min(6) {
                let seed = seed ^ i.wrapping_mul(0x9E37_79B1);
                let wide = |salt| (noise(seed, salt) - 0.5) * (3. + 0.05 * from.distance(end));
                self.weapons.gunnery.rounds.push(Round { to: end + Vec3::new(wide(1), 0., wide(2)), tick: now.wrapping_add(2 * i), seed, ..round });
            }
        }
        true
    }

    /// Shells of an aircraft that circles overhead, straight down its line of fire.
    pub(in crate::game_logic) fn rain_rounds(&mut self, side: Option<u32>, from: Vec3, to: Vec3, calibre: f32) {
        let now = self.timing.frame;
        self.frighten(side, to, 18., 0.24);
        if self.weapons.gunnery.rounds.len() >= MOST { self.weapons.gunnery.rounds.drain(..MOST / 4); }
        let seed = side.unwrap_or(0) ^ now.wrapping_mul(0x85EB_CA6B);
        self.weapons.gunnery.rounds.push(Round { from, to, tick: now, seed, calibre, struck: None });
    }

    /// Men do not reload in step. Longer or shorter by up to a third, evenly.
    pub(in crate::game_logic) fn vary_cadence(&mut self, id: ObjectId, slot: u8) {
        if !self.rules.motion_rules.enhanced() { return; }
        let frame = self.timing.frame;
        let Some(object) = self.objects.get(&id).filter(|o| o.is_kind_of(KindOf::Infantry)) else { return };
        let Some(wait) = object.armament.slot(slot).map(|w| w.next_fire_frame.saturating_sub(frame)).filter(|w| (6..600).contains(w)) else { return };
        let change = (wait as f32 * self.timing.logic_random.next_real(-0.34, 0.34)).round() as i32;
        let Some(object) = self.objects.get_mut(&id) else { return };
        // Weapons that reload together stay together.
        let shared = object.thing().template.weapons.share_weapon_reload_time;
        for other in 0..3 {
            if (other == slot || shared) && let Some(weapon) = object.armament.slot_mut(other) {
                weapon.next_fire_frame = weapon.next_fire_frame.saturating_add_signed(change);
            }
        }
    }

    /// See him, raise the rifle, find him in the sights: a fresh target costs
    /// each man a different fraction of a second.
    pub(in crate::game_logic) fn take_aim(&mut self, id: ObjectId) {
        if !self.rules.motion_rules.enhanced() { return; }
        let Some(slot) = self.objects.get(&id).filter(|o| o.is_kind_of(KindOf::Infantry)).and_then(|object| object.armament.selected_slot()) else { return };
        let ready = self.timing.frame + self.timing.logic_random.next_int(4, 17) as u32;
        if let Some(object) = self.objects.get_mut(&id) {
            object.hold_fire(slot, ready);
        }
    }

    /// A man in a fight looks for his next target now, not in two seconds.
    pub(in crate::game_logic) fn stay_alert(&mut self, id: ObjectId) {
        let frame = self.timing.frame;
        if self.rules.motion_rules.enhanced()
            && self.objects.get(&id).is_some_and(|o| {
                o.orders.next_mood_check_time > frame + 14 && o.targeting.target.is_none() && o.is_kind_of(KindOf::Infantry) && o.roused(frame)
            })
        {
            self.objects.schedule_mood_scan(id, frame + 3 + (id.0.wrapping_mul(7) + frame) % 9);
        }
    }

    /// Someone within a few paces is fighting, so an idle man joins him.
    pub(in crate::game_logic) fn called_to_fight(&self, me: &Object) -> bool {
        if !self.rules.motion_rules.enhanced() || !me.is_kind_of(KindOf::Infantry) || me.transit.contained_by.is_some() || !me.can_move() {
            return false;
        }
        let at = me.get_position();
        me.roused(self.timing.frame) || self.partition_manager.any_in_radius_buckets(at.x, at.z, 45., |id| {
            self.objects.get(&ObjectId(id)).is_some_and(|o| {
                o.owner_player_id == me.owner_player_id && o.is_kind_of(KindOf::Infantry) && o.status.weapon.firing
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Team, ThingTemplate};
    use generals_sim::world_rules::MotionRules;

    #[test]
    fn a_burst_crossing_frame_wrap_keeps_only_pending_and_visible_rounds() {
        let mut world = GameLogic::new();
        world.rules.motion_rules = MotionRules::Enhanced;
        world.timing.frame = u32::MAX - 2;
        world.note_charge(ChargeKind::Gun, Vec3::ZERO, 10., 1.);
        let round = Round { from: Vec3::ZERO, to: Vec3::X, tick: world.timing.frame,
            seed: 7, calibre: 1., struck: None };
        let later = Round { tick: world.timing.frame.wrapping_add(4), ..round };
        world.weapons.gunnery.rounds.extend([round, later]);
        world.expire_combat_effects(0);
        assert_eq!(world.weapons.gunnery.rounds.len(), 2);
        assert_eq!(world.weapons.gunnery.rounds[0].age_ticks(0), 3);
        assert_eq!(world.weapons.gunnery.rounds[1].age_ticks(0), -1);
        world.expire_combat_effects(round.tick.wrapping_add(ROUND_TICKS));
        assert_eq!(world.weapons.gunnery.rounds, [later]);
        assert_eq!(world.weapons.gunnery.charges.len(), 1);
        world.expire_combat_effects(round.tick.wrapping_add(CHARGE_TICKS));
        assert!(world.weapons.gunnery.rounds.is_empty() && world.weapons.gunnery.charges.is_empty());
    }

    #[test]
    fn damage_type_alone_does_not_turn_an_area_weapon_into_a_rifle() {
        let mut rule = WeaponDefinition::new("Burst".into());
        rule.damage_type = DamageType::SmallArms;
        rule.attack_range = 100.;
        assert!(fires_bullets(&rule));
        rule.primary_damage_radius = 5.;
        assert!(!fires_bullets(&rule));
        rule.primary_damage_radius = 0.;
        rule.secondary_damage_radius = 10.;
        assert!(!fires_bullets(&rule));
        rule.secondary_damage_radius = 0.;
        rule.projectile_name = "Shell".into();
        assert!(!fires_bullets(&rule));
    }

    fn range(rules: MotionRules, far: f32) -> (f32, usize) {
        let mut world = GameLogic::new();
        world.rules.motion_rules = rules;
        for (id, team, x) in [(1, Team::USA, 0.), (2, Team::China, far)] {
            let mut template = ThingTemplate::new("Rifleman");
            template.add_kind_of(KindOf::Infantry);
            let mut man = Object::new(template, ObjectId(id), team);
            man.set_position(Vec3::new(x, 0., 0.));
            world.objects.insert(ObjectId(id), man);
        }
        let mut rule = WeaponDefinition::new("Rifle".into());
        rule.damage_type = DamageType::SmallArms;
        rule.attack_range = 100.;
        let mut damage = 0.;
        let mut hits = 0;
        for _ in 0..4000 {
            let mut shot = crate::game_logic::combat::tests::lifecycle_test_pending_projectile("", Some(ObjectId(2)), Vec3::X * far);
            shot.shooter_id = ObjectId(1);
            shot.damage = 10.;
            world.spread_round(Some(&rule), &mut shot, None);
            if shot.target_id == Some(ObjectId(2)) { damage += shot.damage; hits += 1; }
        }
        (damage / 4000., hits)
    }

    #[test]
    fn rounds_miss_with_distance_but_average_the_authored_damage() {
        assert_eq!(range(MotionRules::Classic, 90.), (10., 4000));
        let (near, near_hits) = range(MotionRules::Enhanced, 10.);
        let (far, far_hits) = range(MotionRules::Enhanced, 95.);
        assert!(near_hits > far_hits && far_hits > 2000, "{near_hits} {far_hits}");
        for mean in [near, far] { assert!((mean - 10.).abs() < 0.5, "{mean}"); }
    }
}
