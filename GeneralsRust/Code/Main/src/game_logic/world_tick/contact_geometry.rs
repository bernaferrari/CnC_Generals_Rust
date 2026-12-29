//! Shared Y-up geometry for continuous travel and passive separation.
//! Uses the host footprint admitted by PartitionData::collidesWith.
use generals_game_domain::math::PortableMath as _;
use super::super::{Object, Vec3};

/// Fraction of a collapsed structure's authored height that survives as
/// rubble bulk for airflow. Real demolition pancakes a highrise to a low
/// mound; the mound still turns ground-hugging drift aside while smoke
/// that has risen past it clears freely.
const RUBBLE_AIR_HEIGHT_FRACTION: f32 = 0.15;

/// Positions observed before locomotion, valid only until the same tick's
/// contact pass. Never infer motion from velocity, a prior save or the camera.
#[derive(Default)]
pub(in crate::game_logic) struct FrameTravel {
    starts: Vec<(u32, u64, Vec3)>,
    pub(in crate::game_logic) reach: f32,
}

impl FrameTravel {
    pub(in crate::game_logic) fn observe(&mut self, o: &Object) {
        if o.transit.contained_by.is_none() && !o.status.no_collisions && o.is_alive() {
            self.starts.push((o.id.0, o.display.visual_object_generation, o.get_position()));
        }
    }

    pub(in crate::game_logic) fn finish(&mut self, objects: &mut crate::game_logic::HostObjectStore) {
        self.reach = 0.;
        self.starts.retain(|&(id, birth, start)| {
            let Some(o) = objects.lookup(&super::super::ObjectId(id)) else { return false };
            if o.display.visual_object_generation != birth || o.transit.contained_by.is_some() {
                return false;
            }
            let delta = o.get_position() - start;
            if !delta.is_finite() || delta == Vec3::ZERO {
                return false;
            }
            self.reach = self.reach.max(delta.x.abs()).max(delta.z.abs());
            true
        });
        self.starts.sort_unstable_by_key(|row| row.0);
        objects.checkpoint_motion();
    }

    /// A zero horizontal displacement still has a start pose for vertical
    /// movers. A later callback can push one sideways before impact.
    pub(in crate::game_logic) fn splash_reach(&self) -> Option<f32> {
        (!self.starts.is_empty()).then_some(self.reach)
    }

    fn displacement(&self, other: &Object) -> Vec3 {
        if let Ok(i) = self.starts.binary_search_by_key(&other.id.0, |row| row.0) {
            let (_, birth, start) = self.starts[i];
            if other.display.visual_object_generation == birth {
                return other.get_position() - start;
            }
        }
        Vec3::ZERO
    }

    pub(in crate::game_logic) fn position_at(&self, other: &Object, time: f32) -> Vec3 {
        other.get_position() - self.displacement(other) * (1. - time)
    }

    /// Both hulls move over [0, 1]. Subtracting the second displacement
    /// reduces this to the same continuous sweep used by locomotion.
    pub(in crate::game_logic) fn crossing(
        &self, actor: &Object, from: Vec3, to: Vec3, other: &Object,
    ) -> Option<f32> {
        let mut a = Hull::of(actor);
        a.center += from - actor.get_position();
        let mut b = Hull::of(other);
        let displacement = self.displacement(other);
        b.center -= displacement;
        let travel = to - from - displacement;
        a.hit(b, travel).map(|(time, _)| time)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Hull {
    pub(super) center: Vec3,
    axes: [Vec3; 2],
    pub(super) half: Vec3,
    round: bool,
}

/// How far from its nearest registered point a gun's owner may stand, after
/// this tick's steps.
pub(super) const GUN_OWNER_DRIFT: f32 = 20.;

// Only traffic reserves turret space. A narrow, oriented gun proxy lets
// adjacent chassis pass without reserving the entire turret turning circle.
#[derive(Clone, Copy)]
pub(super) struct TrafficShape {
    body: Hull,
    gun: Option<Hull>,
    alternate: Option<Hull>,
}

impl TrafficShape {
    pub(super) const EXTRA_REACH: f32 = 16.;

    fn primary_enabled(o: &Object) -> bool {
        o.turrets.turret_ai.turret_enabled && (o.turrets.turret_runtime.gun.is_some()
            || o.motion.locomotor.loco_appearance == super::super::LocomotorAppearance::Treads)
    }

    fn alternate(o: &Object) -> Option<crate::assets::models::Barrel> {
        o.turrets.alt_turret_ai.as_ref().filter(|ai| ai.turret_enabled)?;
        o.turrets.alt_turret_runtime.as_ref()?.gun
    }

    pub(super) fn has_gun(o: &Object) -> bool {
        Self::primary_enabled(o) || Self::alternate(o).is_some()
    }

    pub(super) fn obstacle(body: Hull) -> Self {
        Self { body, gun: None, alternate: None }
    }

    pub(super) fn new(body: Hull, o: &Object) -> Self {
        let gun = Self::primary_enabled(o).then(|| Self::gun_at(
            body, o.get_position(), o.turrets.turret_runtime.gun, o.turrets.turret_ai.turret_angle_deg, o.turrets.turret_ai.turret_pitch_deg,
        )).flatten();
        let alternate = Self::alternate(o).and_then(|g| {
            let ai = o.turrets.alt_turret_ai.as_ref()?;
            Self::gun_at(body, o.get_position(), Some(g), ai.turret_angle_deg, ai.turret_pitch_deg)
        });
        Self { body, gun, alternate }
    }

    fn gun_at(body: Hull, position: Vec3, measured: Option<crate::assets::models::Barrel>,
              yaw: f32, pitch: f32) -> Option<Hull> {
        // Hull axes already include host yaw. Turret angles are authored
        // in Z-up, so positive local yaw maps X toward host +Z, as in
        // turret_capture_controls and the projectile launch transform.
        let art = measured.map_or((0., 0.), |g| g.art_angles);
        let (sin, cos) = (yaw.to_radians() + art.0).p_sin_cos();
        let [x, z] = body.axes;
        let axis = x * cos + z * sin;
        let side = z * cos - x * sin;
        if let Some(g) = measured {
            let origin = position + x * g.pivot.x + z * g.pivot.y + Vec3::Y * g.pivot.z;
            let (s, c) = if g.pitches { (pitch.to_radians() + art.1).p_sin_cos() } else { (0., 1.) };
            let d = g.center - g.hinge;
            let mid = g.hinge - g.pivot + Vec3::new(c*d.x - s*d.z, d.y, s*d.x + c*d.z);
            let h = g.half;
            let gun = Hull {
                center: origin + axis * mid.x + side * mid.y + Vec3::Y * mid.z,
                axes: [axis, side],
                half: Vec3::new(
                    c.abs() * h.x + s.abs() * h.z,
                    c.abs() * h.z + s.abs() * h.x,
                    h.y,
                ),
                round: false,
            };
            return Some(gun);
        }
        // Legacy models without a separately articulated barrel.
        let width = (0.14 * body.half.z).min(1.2);
        let length = (body.half.x * 1.85).min(body.half.z + Self::EXTRA_REACH - width)
            * pitch.to_radians().p_cos();
        (length > body.span(axis)).then(|| Hull {
            center: body.center + axis * (length * 0.5) + Vec3::Y * (body.half.y * 0.52),
            axes: [axis, side],
            half: Vec3::new(length * 0.5, width.min(body.half.y * 0.4), width),
            round: false,
        })
    }

    pub(super) fn extent(self) -> Vec3 {
        let span = |h: Hull| Vec3::new(h.span(Vec3::X), h.half.y, h.span(Vec3::Z));
        let body = span(self.body);
        self.gun.into_iter().chain(self.alternate).fold(body, |size, g| {
            size.max((g.center - self.body.center).abs() + span(g))
        })
    }

    /// When bodies already overlap, the ordinary contact solver owns
    /// recovery. Otherwise resolve the deepest attachment contact once,
    /// even when several barrels intersect at the same time.
    pub(super) fn attachment_push(self, peer: Self) -> Vec3 {
        if (self.body.center - peer.body.center).abs().cmpge(self.extent() + peer.extent()).any() {
            return Vec3::ZERO;
        }
        let mut push = Vec3::ZERO;
        for (i, (a, b)) in self.pairs(peer).enumerate() {
            let delta = b.center - a.center;
            if delta.y.abs() >= a.half.y + b.half.y {
                continue;
            }
            let correction = a.separation(b, delta);
            if correction.length_squared() > push.length_squared() {
                if i == 0 {
                    return Vec3::ZERO;
                }
                push = correction;
            }
        }
        push
    }

    /// Conservative horizontal bounds for both attachment contact and
    /// friendly clearance. Expanding a rotated box by d on both local axes
    /// can add sqrt(2)*d on a world axis. Split that margin between peers.
    pub(super) fn spacing_extent(self, extent: Vec3) -> Vec3 {
        let room = Self::ELBOW_RATIO * self.width_radius() * std::f32::consts::SQRT_2;
        extent + Vec3::splat(room + 0.001)
    }

    const ELBOW_RATIO: f32 = 0.34;

    fn width_radius(self) -> f32 {
        self.body.half.x.min(self.body.half.z)
    }

    /// Sideways room a crew likes between its hull and the next: enough to
    /// open a hatch and to tell two tanks apart.
    pub(super) fn elbow_push(self, peer: Self) -> Vec3 {
        let mut wide = self.body;
        let room = Self::ELBOW_RATIO * (self.width_radius() + peer.width_radius());
        wide.half += Vec3::new(room, 0., room);
        wide.separation(peer.body, peer.body.center - self.body.center)
    }

    pub(super) fn obstacle_hit(self, obstacle: Hull, travel: Vec3) -> Option<(f32, Vec3)> {
        self.parts()
            .filter_map(|part| part.chassis_hit(obstacle, travel))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    fn parts(self) -> impl Iterator<Item = Hull> + Clone {
        std::iter::once(self.body).chain(self.gun).chain(self.alternate)
    }

    pub(super) fn pairs(self, peer: Self) -> impl Iterator<Item = (Hull, Hull)> {
        self.parts()
            .flat_map(move |a| peer.parts().map(move |b| (a, b)))
    }

    pub(super) fn hit(self, peer: Self, travel: Vec3) -> Option<(f32, Vec3)> {
        self.pairs(peer)
            .filter_map(|(a, b)| a.chassis_hit(b, travel))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
}

/// Pre-resolved visible shelter hulls for one frame of particle airflow
/// probes. Resolving `structure_hull` once per visible shelter replaces the
/// per-particle partition sweep through every nearby moving unit: a blocker
/// must be both a structure and visible, and visibility is exactly membership
/// in this set, so the per-entry swept test is identical to
/// `GameLogic::airflow_clear`.
#[derive(Default)]
pub(crate) struct VisibleShelterHulls {
    combined_min: Vec3,
    combined_max: Vec3,
    entries: Vec<(Vec3, Vec3, Hull)>,
}

impl Hull {
    fn contains(self, point: Vec3) -> bool {
        let d = point - self.center;
        d.y.abs() <= self.half.y && if self.round {
            d.with_y(0.).length_squared() <= self.half.x * self.half.x
        } else {
            d.dot(self.axes[0]).abs() <= self.half.x && d.dot(self.axes[1]).abs() <= self.half.z
        }
    }
}

/// The simulation and frozen scene both cast the same narrow probe. A
/// segment starting *inside* a group of buildings still needs to test them.
struct ShelterRay {
    probe: Hull,
    travel: Vec3,
    lo: Vec3,
    hi: Vec3,
}

impl ShelterRay {
    fn new(from: Vec3, to: Vec3) -> Self {
        let pad = Vec3::splat(0.005);
        Self {
            probe: Hull { center: from, axes: [Vec3::X, Vec3::Z], half: pad, round: true },
            travel: to - from,
            // Conservative padding for the probe and coordinate rounding.
            lo: from.min(to) - pad * 4.,
            hi: from.max(to) + pad * 4.,
        }
    }

    fn overlaps(&self, min: Vec3, max: Vec3) -> bool {
        !(max.cmplt(self.lo) | min.cmpgt(self.hi)).any()
    }

    fn hits(&self, min: Vec3, max: Vec3, hull: Hull) -> bool {
        self.overlaps(min, max) && self.probe.hit(hull, self.travel).is_some()
    }
}

impl VisibleShelterHulls {
    /// Foundation rendering and smoke probes use the very same resolved
    /// hulls, including the reduced height of a collapsing building.
    pub(crate) fn obstacles(
        &self,
    ) -> impl Iterator<Item = generals_sim::airflow::AirObstacle> + '_ {
        self.entries.iter().map(|(_, _, hull)| hull.air_obstacle())
    }

    /// Exact parity with `GameLogic::airflow_clear` for the visibility set
    /// these hulls were collected from.
    pub(crate) fn airflow_clear(&self, from: Vec3, to: Vec3) -> bool {
        self.crossings(from, to, false, 1) == 0
    }

    /// Count intervening solids. A direct hit cannot shelter itself, but
    /// further structures along the street still receive its shadow.
    pub(crate) fn pressure_barriers(&self, from: Vec3, to: Vec3) -> usize {
        self.crossings(from, to, true, 4)
    }

    fn crossings(&self, from: Vec3, to: Vec3, pressure: bool, limit: usize) -> usize {
        if !from.is_finite() || !to.is_finite() {
            return limit;
        }
        if from == to {
            return 0;
        }
        if self.entries.is_empty() {
            return 0;
        }
        let ray = ShelterRay::new(from, to);
        if !ray.overlaps(self.combined_min, self.combined_max) {
            return 0;
        }
        self.entries.iter().filter(|(min, max, hull)| {
            ray.hits(*min, *max, *hull)
                && (!pressure || (!hull.contains(from) && !hull.contains(to)))
        }).take(limit).count()
    }
}

impl super::super::GameLogic {
    /// Resolve `structure_hull` once per visible shelter and union a
    /// conservative world-space AABB per rotated hull. Entries keep the
    /// exact hull for the swept probe test.
    pub(crate) fn collect_visible_shelter_hulls(
        &self,
        ids: impl IntoIterator<Item = super::super::ObjectId>,
    ) -> VisibleShelterHulls {
        let mut entries = Vec::new();
        let mut combined_min = Vec3::splat(f32::INFINITY);
        let mut combined_max = Vec3::splat(f32::NEG_INFINITY);
        for id in ids {
            let Some(hull) = self.structure_hull(id) else { continue };
            let extent = hull.world_span();
            let min = hull.center - extent;
            let max = hull.center + extent;
            combined_min = combined_min.min(min);
            combined_max = combined_max.max(max);
            entries.push((min, max, hull));
        }
        VisibleShelterHulls { combined_min, combined_max, entries }
    }

    // Only recover an existing gun-to-gun penetration. If both chassis
    // are pinned, steer the muzzle toward the nearer free side. Try the
    // opposite direction if another obstacle closes the first arc.
    pub(super) fn turn_pinned_barrel(
        &mut self,
        id: super::super::ObjectId,
        peer: super::super::ObjectId,
    ) -> bool {
        let (Some(o), Some(b)) = (self.objects.get(&id), self.objects.get(&peer)) else {
            return false;
        };
        let ai = &o.turrets.turret_ai;
        let rate = ai.turret_turn_rate_rad;
        if !rate.is_finite() || rate <= 0. || o.is_disabled() {
            return false;
        }
        let Some(gun) = TrafficShape::new(Hull::of(o), o).gun else { return false };
        let other = TrafficShape::new(Hull::of(b), b);
        let Some(blocker) = other.gun.into_iter().chain(other.alternate).find(|part| {
            let delta = part.center - gun.center;
            delta.y.abs() < part.half.y + gun.half.y && gun.separation(*part, delta) != Vec3::ZERO
        }) else { return false };
        let from = (ai.turret_angle_deg, ai.turret_pitch_deg);
        let muzzle = gun.center + gun.axes[0] * gun.half.x;
        let outward = blocker.disc_contact(muzzle - blocker.center).0;
        let step = rate.to_degrees().min(5.).copysign(gun.axes[1].dot(outward));
        for angle in [from.0 + step, from.0 - step] {
            let Some(object) = self.objects.get_mut(&id) else {
                return false;
            };
            object.turrets.turret_ai.turret_angle_deg = angle;
            self.admit_turret_turn(id, from);
            let Some(object) = self.objects.get_mut(&id) else {
                return false;
            };
            let ai = &mut object.turrets.turret_ai;
            if ai.turret_angle_deg != from.0 {
                ai.turret_rotating = true;
                return true;
            }
        }
        false
    }

    // Validate the arc, including idle scans and return-to-center while parked.
    pub(super) fn admit_turret_turn(
        &mut self,
        id: super::super::ObjectId,
        from: (f32, f32),
    ) -> bool {
        use super::contact_policy::solid_pair;
        let o = &self.objects[&id];
        let ai = &o.turrets.turret_ai;
        if !self.rules.motion_rules.enhanced()
            || !TrafficShape::primary_enabled(o)
            || from == (ai.turret_angle_deg, ai.turret_pitch_deg)
        {
            return true;
        }
        let body = Hull::of(o);
        let dy = (ai.turret_angle_deg - from.0 + 180.).rem_euclid(360.) - 180.;
        let dp = ai.turret_pitch_deg - from.1;
        let reach = o.turrets.turret_runtime.gun.map_or_else(
            || body.half.length() + TrafficShape::EXTRA_REACH,
            |gun| gun.sweep_radius(),
        );
        let steps =
            (((dy.abs() + dp.abs()).to_radians() * reach / 0.5).ceil() as usize).clamp(1, 256);
        let r = Vec3::splat(reach + self.work.frame_scratch.max_gun_reach.max(TrafficShape::EXTRA_REACH));
        // A normal per-tick turn needs only a few poses. Compute them lazily
        // and share them across neighbors without allocating in a crowd.
        let mut poses = [None; 9];
        let mut safe = steps;
        self.partition_manager.visit_sweep_candidates(
            o.get_position() - r,
            o.get_position() + r,
            |key| {
                let key = super::super::ObjectId(key);
                if safe == 0 || key == id {
                    return;
                }
                let Some(other) = self.objects.get(&key) else {
                    return;
                };
                if !solid_pair(o, other, self.timing.frame) {
                    return;
                }
                let peer = TrafficShape::new(Hull::of(other), other);
                for part in peer.parts() {
                    if part.center.distance_squared(o.get_position()) > (reach+part.half.length()).powi(2) {
                        continue;
                    }
                    let mut depth = |i: usize| {
                        let pose = || {
                            let t = i as f32 / steps as f32;
                            TrafficShape::gun_at(body, o.get_position(), o.turrets.turret_runtime.gun, from.0 + t * dy, from.1 + t * dp)
                        };
                        let gun = match poses.get_mut(i) {
                            Some(slot) => *slot.get_or_insert_with(pose),
                            None => pose(),
                        };
                        let Some(g) = gun else { return 0. };
                        let delta = part.center - g.center;
                        let vertical = g.half.y + part.half.y - delta.y.abs();
                        if vertical <= 0. {
                            return 0.;
                        }
                        let penetration = g.separation(part, delta).length();
                        if penetration == 0. {
                            return 0.;
                        }
                        // A rotating box corner can briefly deepen while its
                        // muzzle withdraws. Measure tip clearance inside an
                        // existing overlap, keeping every actual hit positive.
                        let muzzle = g.axes[0] * g.half.x - delta;
                        let gap = part.disc_contact(muzzle).1;
                        if gap < g.half.z {
                            (g.half.z - gap).min(vertical).max(0.001)
                        } else {
                            penetration.min(vertical).min(0.001)
                        }
                    };
                    let mut last = depth(0);
                    for i in 1..=safe {
                        let d = depth(i);
                        if d > last + 0.0001 {
                            safe = i - 1;
                            break;
                        }
                        last = d;
                    }
                }
            },
        );
        if safe == steps {
            return true;
        }
        let Some(object) = self.objects.get_mut(&id) else {
            return false;
        };
        let ai = &mut object.turrets.turret_ai;
        // Two parked neighbors can each bar the other's gun for good. With a
        // target to shoot at, the crew works the barrel past, slowly.
        let engaged = ai.turret_target_id.is_some()
            && ai.turret_substate == crate::game_logic::object::TurretSubState::Aim;
        if engaged && dy.abs() + dp.abs() < 0.1 {
            return true;
        }
        let forced = if engaged { 0.25 } else { 0. };
        let t = (safe as f32 / steps as f32).max(forced);
        ai.turret_rotating = t > 0. && dy != 0.;
        ai.turret_angle_deg = from.0 + t * dy;
        ai.turret_pitch_deg = from.1 + t * dp;
        false
    }
}

impl Hull {
    fn air_obstacle(&self) -> generals_sim::airflow::AirObstacle {
        use glam::Vec3Swizzles;
        generals_sim::airflow::AirObstacle {
            center: self.center,
            half: self.half,
            axis: self.axes[0].xz(),
            round: self.round,
        }
    }

    /// Static partition contacts can also be requested at a prospective
    /// position during a sweep. The partition stores angles in the XZ plane.
    pub(super) fn from_partition(
        center: Vec3,
        geometry: &generals_sim::object::collision_geometry::GeometryInfo,
        angle: f32,
    ) -> Self {
        use generals_sim::object::collision_geometry::GeometryType;
        let x = Vec3::new(angle.p_cos(), 0., angle.p_sin());
        Self {
            center,
            axes: [x, Vec3::new(-x.z, 0., x.x)],
            half: Vec3::new(geometry.get_major_radius(), geometry.get_height() * 0.5,
                            geometry.get_minor_radius()),
            round: geometry.get_geom_type() != GeometryType::Box,
        }
    }

    /// Horizontal overlap and contact normal use the same closest face
    /// as the separation pass. Use the overlapping spans for the contact
    /// point so a small body inside a long one keeps a local contact.
    pub(super) fn planar_contact(self, other: Self, height: f32) -> Option<(Vec3, Vec3)> {
        let delta = (other.center - self.center).with_y(0.);
        let normal = self.separation(other, delta).try_normalize()?;
        let along = |axis: Vec3| {
            let (a, b) = (self.span(axis), other.span(axis));
            let distance = delta.dot(axis);
            let lo = (-a).max(distance - b);
            let hi = a.min(distance + b);
            axis * (0.5 * (lo + hi))
        };
        let point = self.center + along(normal) + along(Vec3::Y.cross(normal));
        Some((point.with_y(height), normal))
    }

    /// Formation spacing, steering and separation all use a walker's
    /// shoulders. Using the larger targeting volume for just the sweep
    /// can wedge infantry in a gap that every other pass considers open.
    /// Both sides of a ground sweep use this same horizontal footprint.
    pub(super) fn for_traffic(o: &Object, role: Option<super::contact_policy::GroundRole>) -> Self {
        let mut hull = Self::of(o);
        if role == Some(super::contact_policy::GroundRole::Walker) {
            let radius = super::contact_policy::walker_radius(o);
            hull.half.x = radius;
            hull.half.z = radius;
            hull.round = true;
        }
        hull
    }

    pub(super) fn of(o: &Object) -> Self {
        let g = super::collide_dispatch::host_object_footprint(o);
        let dir = o.unit_direction_vector_2d();
        let (center, y) = o.contact_vertical_span();
        Self {
            center,
            axes: [Vec3::new(dir.x, 0., dir.y), Vec3::new(-dir.y, 0., dir.x)],
            half: Vec3::new(
                g.major_radius,
                y,
                if g.is_box {
                    g.minor_radius
                } else {
                    g.major_radius
                },
            ),
            round: !g.is_box,
        }
    }

    fn world_span(self) -> Vec3 {
        Vec3::new(self.span(Vec3::X), self.half.y, self.span(Vec3::Z))
    }

    pub(super) fn span(self, axis: Vec3) -> f32 {
        if axis == Vec3::Y {
            return self.half.y;
        }
        if self.round {
            return self.half.x;
        }
        self.half.x * self.axes[0].dot(axis).abs() + self.half.z * self.axes[1].dot(axis).abs()
    }

    pub(super) fn chassis_hit(self, other: Self, travel: Vec3) -> Option<(f32, Vec3)> {
        if let Some(hit) = self.hit(other, travel) {
            return Some(hit);
        }
        // A turn can leave the leading corner inside another hull. The
        // entry time is negative. Reject only motion deeper into that face.
        let delta = other.center - self.center;
        if delta.y.abs() >= self.half.y + other.half.y {
            return None;
        }
        let normal = -self.separation(other, delta).try_normalize()?;
        (travel.dot(normal) < -1e-5).then_some((0., normal))
    }

    // Intersect the time intervals on each separating axis. Contact at t=0
    // permits travel away from a face and allows units to exit their factory.
    pub(super) fn hit(self, other: Self, travel: Vec3) -> Option<(f32, Vec3)> {
        self.hit_corridor(other, travel, Vec3::ZERO)
    }

    // Project the full segment of the earlier body onto each axis. Used
    // only after a simultaneous hit, to leave a safe place to wait while
    // that body finishes moving.
    pub(super) fn hit_corridor(
        self,
        other: Self,
        travel: Vec3,
        corridor: Vec3,
    ) -> Option<(f32, Vec3)> {
        let delta = self.center - other.center - corridor * 0.5;
        let mut enter = f32::NEG_INFINITY;
        let mut exit = 1.;
        let mut normal = Vec3::ZERO;
        // Heading has no geometric meaning for a disc. Only two boxes
        // need a second pair of axes.
        let [x, z] = match (self.round, other.round) {
            (true, true) => [Vec3::X, Vec3::Z],
            (true, false) => other.axes,
            _ => self.axes,
        };
        let count = if self.round || other.round { 3 } else { 5 };
        for &axis in &[Vec3::Y, x, z, other.axes[0], other.axes[1]][..count] {
            let r = self.span(axis) + other.span(axis) + corridor.dot(axis).abs() * 0.5;
            let d = delta.dot(axis);
            let speed = travel.dot(axis);
            if speed.abs() < 1e-6 {
                if d.abs() >= r {
                    return None;
                }
                continue;
            }
            let near = (-speed.signum() * r - d) / speed;
            let far = (speed.signum() * r - d) / speed;
            if near > enter {
                enter = near;
                normal = -speed.signum() * axis;
            }
            exit = f32::min(exit, far);
            if enter >= exit {
                return None;
            }
        }
        if corridor == Vec3::ZERO && (self.round || other.round) {
            return self.rounded_entry(other, travel, enter, exit, normal);
        }
        (enter >= 0.).then_some((enter, normal))
    }
    // Horizontal offset from the closest point on the unexpanded footprint.
    // A disc has a point core. A box has a rectangular core.
    fn offset(self, delta: Vec3) -> Vec3 {
        if self.round {
            return delta.with_y(0.);
        }
        let [x, z] = self.axes;
        let excess = |d: f32, half: f32| (d.abs() - half).max(0.).copysign(d);
        x * excess(delta.dot(x), self.half.x) + z * excess(delta.dot(z), self.half.z)
    }

    /// Outward normal and signed distance from the hull to a disc's center.
    /// Both depenetration and momentum transfer need the same closest face.
    pub(super) fn disc_contact(self, delta: Vec3) -> (Vec3, f32) {
        let offset = self.offset(delta);
        if !self.round && offset == Vec3::ZERO {
            let [x, z] = self.axes;
            let dx = self.half.x - delta.dot(x).abs();
            let dz = self.half.z - delta.dot(z).abs();
            return if dx < dz {
                (x * delta.dot(x).signum(), -dx)
            } else {
                (z * delta.dot(z).signum(), -dz)
            };
        }
        let distance = offset.length();
        let radius = if self.round { self.half.x } else { 0. };
        (offset.try_normalize().unwrap_or(Vec3::X), distance - radius)
    }

    pub(super) fn push_disc(self, delta: Vec3, radius: f32) -> Vec3 {
        let (normal, distance) = self.disc_contact(delta);
        normal * (radius - distance).max(0.)
    }

    pub(super) fn separation(self, other: Self, delta: Vec3) -> Vec3 {
        if other.round {
            return self.push_disc(delta, other.half.x);
        }
        if self.round {
            return -other.push_disc(-delta, self.half.x);
        }
        let mut depth = f32::INFINITY;
        let mut normal = Vec3::ZERO;
        for axis in self.axes.into_iter().chain(other.axes) {
            let distance = axis.dot(delta);
            let overlap = self.span(axis) + other.span(axis) - distance.abs();
            if overlap <= 0. {
                return Vec3::ZERO;
            }
            if overlap < depth {
                depth = overlap;
                normal = if distance < 0. { -axis } else { axis };
            }
        }
        normal * depth
    }

    // The slabs bound the time interval where the footprints could intersect.
    // At a rounded corner, solve for the first actual contact within it.
    fn rounded_entry(
        self,
        other: Self,
        travel: Vec3,
        enter: f32,
        exit: f32,
        normal: Vec3,
    ) -> Option<(f32, Vec3)> {
        let (disc, core) = if self.round {
            (self, other)
        } else {
            (other, self)
        };
        let radius = disc.half.x + if core.round { core.half.x } else { 0. };
        let start = enter.max(0.);
        let offset = core.offset(self.center - other.center + travel * start);
        let speed = travel.with_y(0.);
        let gap = offset.length_squared() - radius * radius;
        if gap < 0. || radius == 0. {
            return (enter >= 0.).then_some((enter, normal));
        }
        let closing = -offset.dot(speed);
        if closing <= 0. {
            return None;
        }
        let discriminant = closing * closing - speed.length_squared() * gap;
        if discriminant <= 0. {
            return None;
        }
        // Rationalized near root avoids cancellation at high speeds.
        let dt = gap / (closing + discriminant.sqrt());
        let t = start + dt;
        (t < exit).then(|| (t, (offset + speed * dt).normalize_or_zero()))
    }
}

impl crate::game_logic::GameLogic {
    /// A landing goal is occupied even while the previous arrival is still
    /// descending. Derive reservations from the live orders once per search.
    pub(in crate::game_logic) fn landing_clearance(&self, actor: &Object) -> impl Fn(Vec3) -> bool {
        use super::contact_policy::solid_pair;
        use generals_sim::chinook::ChinookFlightStatus;
        // Heading can change between choosing a pad and lifting off again.
        // Reserve the turning circle plus the controller's arrival tolerance.
        let radius = |h: Hull| {
            let r = if h.round { h.half.x } else { h.half.x.p_hypot(h.half.z) };
            r + generals_sim::chinook::ARRIVAL_DISTANCE
        };
        let body = Hull::of(actor);
        let mut pads = Vec::new();
        if self.rules.motion_rules.enhanced() && super::contact_policy::collidable(actor, self.timing.frame) {
            for peer in self.objects.registered_values() {
                if !peer.is_kind_of(super::super::KindOf::Aircraft) || !solid_pair(actor, peer, self.timing.frame) {
                    continue;
                }
                let mut hull = Hull::of(peer);
                let clearance = (radius(body) + radius(hull)).powi(2);
                pads.push((hull.center, hull.half.y, clearance));
                if let Some(ai) = &peer.aircraft.chinook_ai
                    && ai.flight_status == ChinookFlightStatus::Landing
                    && ai.pad_search_applied
                {
                    hull.center += Vec3::new(ai.dest[0], ai.dest[2], ai.dest[1]) - peer.get_position();
                    pads.push((hull.center, hull.half.y, clearance));
                }
            }
        }
        let from = actor.get_position();
        move |point| {
            let center = body.center + (point - from);
            pads.iter().all(|&(other, half, clearance)| {
                let delta = other - center;
                delta.y.abs() >= body.half.y + half
                    || delta.with_y(0.).length_squared() >= clearance
            })
        }
    }

    fn structure_hull(&self, id: super::super::ObjectId) -> Option<Hull> {
        let o = self.objects.lookup(&id)?;
        if !o.is_kind_of(super::super::KindOf::Structure) {
            return None;
        }
        // A collapsed structure leaves most of its bulk in place as a low
        // mound. The collapsed object stays alive and solid, so without a
        // dedicated shape the wind would keep meeting the phantom tower
        // forever. Enhanced replaces the full-height hull with the surviving
        // geometry: ground-hugging drift still has to go around or over the
        // mound, while smoke that has risen past it clears freely. Classic
        // keeps the full authored hull exactly as retail does.
        if self.rules.motion_rules.enhanced() {
            let post = crate::game_logic::host_enum_table_residual::post_collapse_model_bit();
            let collapsed = o.model_condition_bits & (1u128 << post) != 0;
            let collapse = o.display.collapse.structure_collapse_data.as_ref();
            if collapsed || collapse.is_some() {
                let g = o.geometry_info();
                let is_box = g.geom_type == crate::game_logic::HostGeometryType::Box;
                // Demolition rubble pancakes a structure to a small fraction
                // of its height; the exact mound is an authored mesh the
                // simulation never inspects, so the obstacle uses a bounded
                // fraction of the authored height as the surviving bulk.
                // While the sink proceeds the tower's surviving floors are
                // the descending remainder, and the obstacle is whichever
                // is larger — the not-yet-crushed tower or the mound already
                // forming beneath it — so smoke responds continuously as the
                // storeys crush instead of snapping at completion.
                let mound = g.height * RUBBLE_AIR_HEIGHT_FRACTION;
                let surviving = collapse
                    .map(|data| (data.building_height + data.current_height).max(0.0))
                    .unwrap_or(0.0);
                let total = surviving.max(mound).max(2.0);
                let half_height = total * 0.5;
                let dir = o.unit_direction_vector_2d();
                return Some(Hull {
                    center: o.get_position() + Vec3::Y * half_height,
                    axes: [Vec3::new(dir.x, 0., dir.y), Vec3::new(-dir.y, 0., dir.x)],
                    half: Vec3::new(
                        g.major_radius,
                        half_height,
                        if is_box { g.minor_radius } else { g.major_radius },
                    ),
                    round: !is_box,
                });
            }
        }
        (super::contact_policy::solid_obstacle(o, self.timing.frame)).then(|| Hull::of(o))
    }

    /// First hinge angle at which a round trunk touches an upright solid.
    /// Sweep its footprint once, then intersect the near face with the
    /// circle described by the tip. A low roof can catch the middle instead.
    pub(crate) fn trunk_support(
        &self, root: Vec3, direction: Vec3, length: f32, radius: f32, end: f32,
    ) -> Option<f32> {
        let travel = direction * length;
        // The partition is horizontal. Only query cells reached so far,
        // while keeping the full length for the exact near-face intersection.
        let tip = root + travel * end.p_sin();
        // Retail stamps a box from one corner in half-cell steps. Its near
        // face may be in a neighbouring cell, especially on the short axis.
        let search = Vec3::splat(radius + self.partition_manager.sweep_cell_margin());
        let mut first: Option<f32> = None;
        self.partition_manager.visit_sweep_candidates(
            root.min(tip) - search, root.max(tip) + search, |raw| {
                let Some(hull) = self.structure_hull(super::super::ObjectId(raw)) else { return };
                let top = hull.center.y + hull.half.y + radius - root.y;
                if top <= 0. { return; }
                let probe = Hull {
                    center: root.with_y(hull.center.y), axes: [Vec3::X, Vec3::Z],
                    half: Vec3::splat(radius), round: true,
                };
                let Some((t, _)) = probe.hit(hull, travel) else { return };
                let reach = t * length;
                let height = (length * length - reach * reach).max(0.).sqrt().min(top);
                if root.y + height + radius < hull.center.y - hull.half.y { return; }
                let angle = reach.p_atan2(height);
                if angle <= end && first.is_none_or(|a| angle < a) {
                    first = Some(angle);
                }
            },
        );
        first
    }

    /// Intersect a ray from the structure center with its current oriented
    /// wall. Return a point just outside, so the first sweep can move away.
    pub(in crate::game_logic) fn facade_contact(
        &self,
        id: super::super::ObjectId,
        toward: Vec3,
    ) -> Option<(Vec3, Vec3)> {
        let hull = self.structure_hull(id)?;
        let dir = toward.with_y(0.).try_normalize()?;
        let edge = if hull.round {
            hull.half.x
        } else {
            let along = |axis: Vec3, half: f32| half / axis.dot(dir).abs().max(1e-6);
            along(hull.axes[0], hull.half.x).min(along(hull.axes[1], hull.half.z))
        };
        let start = hull.center + Vec3::Y * (0.24 * hull.half.y);
        Some((start, start + dir * (edge + 0.5)))
    }

    pub(crate) fn air_obstacle(
        &self, id: super::super::ObjectId,
    ) -> Option<generals_sim::airflow::AirObstacle> {
        Some(self.structure_hull(id)?.air_obstacle())
    }

    /// Test the actual segment, including oblique travel across a floor edge.
    /// Lift both ends just clear of their supports for same-floor transfers.
    pub(crate) fn separated_by_floor(&self, from: Vec3, to: Vec3) -> bool {
        let owner = self.services.world_services.terrain();
        let terrain = crate::read_or_recover(owner);
        let lift = Vec3::Y * 0.05;
        self.pathfinding_system.grid.crosses_solid_span(terrain.geometry(), from + lift, to + lift)
    }

    /// A surface under an intact deck is sheltered even if the direct
    /// line to the aircraft misses every building. Use live support so
    /// collapse immediately opens the same path for spray and embers.
    pub(crate) fn airflow_reaches_surface(
        &self, from: Vec3, to: Vec3, visible: impl Fn(super::super::ObjectId) -> bool,
    ) -> bool {
        if from.y <= to.y {
            return false;
        }
        let (_, ceiling) = self.layer_below(to.with_y(from.y), to.y, true);
        ceiling <= to.y + 0.1
            && !self.separated_by_floor(from, to)
            && self.airflow_clear(from, to, visible)
    }

    pub(in crate::game_logic) fn blast_barriers(
        &self, from: Vec3, to: Vec3, include: impl Fn(super::super::ObjectId) -> bool,
    ) -> usize {
        let pad = Vec3::splat(0.005);
        let probe = Hull { center: from, axes: [Vec3::X, Vec3::Z], half: pad, round: true };
        let search = pad + Vec3::splat(self.partition_manager.sweep_cell_margin());
        let mut count = 0;
        self.partition_manager.visit_distinct_sweep_candidates(from.min(to) - search, from.max(to) + search, |raw| {
            let id = super::super::ObjectId(raw);
            if count < 4 && include(id) && self.structure_hull(id).is_some_and(|h|
                probe.hit(h, to - from).is_some() && !h.contains(from) && !h.contains(to))
            {
                count += 1;
            }
        });
        count
    }

    /// Material ejected from inside a sinking footprint can leave it.
    /// Once outside, the surviving floors intercept it like any other wall.
    pub(in crate::game_logic) fn transport_clear(&self, from: Vec3, to: Vec3) -> bool {
        self.airflow_clear(from, to, |id| {
            !self
                .objects
                .lookup(&id)
                .and_then(|o| o.display.collapse.structure_collapse_data.as_ref())
                .is_some_and(|c| {
                    c.nav_released && self.structure_hull(id).is_some_and(|h| h.contains(from))
                })
        })
    }

    /// Reuse locomotion's swept hulls for air crossing a solid building.
    /// Bridges have finite decks handled by the support query. Visibility
    /// belongs to the caller and never enters the simulation's fire rules.
    pub(crate) fn airflow_clear(
        &self, from: Vec3, to: Vec3, visible: impl Fn(super::super::ObjectId) -> bool,
    ) -> bool {
        self.airflow_clear_with_candidates(from, to, None, visible)
    }

    // With just a few known blockers, skip the partition walk through every
    // nearby moving unit. Both paths use the same swept shape and exclusions.
    pub(crate) fn airflow_clear_with_candidates(
        &self, from: Vec3, to: Vec3,
        candidates: Option<&std::collections::HashSet<super::super::ObjectId>>,
        visible: impl Fn(super::super::ObjectId) -> bool,
    ) -> bool {
        use super::super::ObjectId;
        if !from.is_finite() || !to.is_finite() {
            return false;
        }
        if from == to {
            return true;
        }
        let pad = Vec3::splat(0.005);
        let probe = Hull { center: from, axes: [Vec3::X, Vec3::Z], half: pad, round: true };
        let blocks = |id| self.structure_hull(id).is_some_and(|h| probe.hit(h, to - from).is_some()) && visible(id);
        if let Some(ids) = candidates.filter(|ids| ids.len() <= 4) {
            return !ids.iter().copied().any(blocks);
        }
        let mut clear = true;
        let search = if self.rules.motion_rules.enhanced() {
            pad + Vec3::splat(self.partition_manager.sweep_cell_margin())
        } else { pad };
        self.partition_manager.visit_sweep_candidates(from.min(to) - search, from.max(to) + search, |raw| {
            clear = clear && !blocks(ObjectId(raw));
        });
        clear
    }

    /// Snapshot live `KindOf::Structure` hulls and partition bounds once for
    /// repeated `airflow_clear` / `blast_barriers` queries in the same tick.
    pub(in crate::game_logic) fn build_structure_air_cache(&self) -> StructureAirCache {
        self.collect_air_geometry(false, |_| {})
    }

    /// Restrict the cover snapshot to cells crossed by the union of all
    /// victim rays. Include the probe width and the same margin as crossings.
    pub(in crate::game_logic) fn blast_air_cache(&self, lo: Vec3, hi: Vec3) -> StructureAirCache {
        let sweep_cell_margin = self.partition_manager.sweep_cell_margin();
        let pad = Vec3::splat(sweep_cell_margin + 0.005);
        let mut entries = Vec::new();
        self.partition_manager.visit_distinct_sweep_candidates(lo - pad, hi + pad, |raw| {
            let id = super::super::ObjectId(raw);
            if self.objects.get_registered(&id).is_some()
                && let Some(entry) = self.structure_air_entry(id)
            {
                entries.push(entry);
            }
        });
        StructureAirCache { entries, sweep_cell_margin, enhanced: self.rules.motion_rules.enhanced() }
    }

    fn structure_air_entry(&self, id: super::super::ObjectId) -> Option<StructureAirEntry> {
        let bounds = self.partition_manager.object_cell_bounds(id.0)?;
        let hull = self.structure_hull(id)?;
        Some(StructureAirEntry { id, bounds, hull, span: hull.world_span() })
    }

    pub(in crate::game_logic) fn collect_air_geometry(
        &self,
        include_aircraft: bool,
        mut aircraft: impl FnMut(&Object),
    ) -> StructureAirCache {
        let mut entries = Vec::new();
        let classes = Self::AIR_OBSTACLE | if include_aircraft { Self::AIRCRAFT_WAKE } else { 0 };
        for (&id, obj) in self.objects.candidates(classes) {
            if include_aircraft && obj.is_kind_of(super::super::KindOf::Aircraft) {
                aircraft(obj);
            }
            if !obj.is_kind_of(super::super::KindOf::Structure) {
                continue;
            }
            if let Some(entry) = self.structure_air_entry(id) {
                entries.push(entry);
            }
        }
        StructureAirCache {
            entries,
            sweep_cell_margin: self.partition_manager.sweep_cell_margin(),
            enhanced: self.rules.motion_rules.enhanced(),
        }
    }
}

struct StructureAirEntry {
    id: super::super::ObjectId,
    bounds: [i32; 4],
    hull: Hull,
    span: Vec3,
}

/// Operation-local cache of solid `KindOf::Structure` hulls avoiding repeated
/// partition-cell scans over dense moving units.
pub(in crate::game_logic) struct StructureAirCache {
    entries: Vec<StructureAirEntry>,
    sweep_cell_margin: f32,
    enhanced: bool,
}

impl StructureAirCache {
    pub(in crate::game_logic) fn airflow_clear(
        &self,
        pm: &crate::game_logic::PartitionManager,
        from: Vec3,
        to: Vec3,
        visible: impl Fn(super::super::ObjectId) -> bool,
    ) -> bool {
        if !from.is_finite() || !to.is_finite() {
            return false;
        }
        if from == to {
            return true;
        }
        let margin = if self.enhanced { self.sweep_cell_margin } else { 0. };
        self.crossings(pm, from, to, margin).all(|entry| !visible(entry.id))
    }

    /// Airflow and blast shielding use the same finite, oriented solids.
    /// Partition cells are coarse. Reject misses in world space (including
    /// shots over rooftops) before sweeping the thin probe against the hull.
    fn crossings<'a>(
        &'a self,
        pm: &'a crate::game_logic::PartitionManager,
        from: Vec3,
        to: Vec3,
        margin: f32,
    ) -> impl Iterator<Item = &'a StructureAirEntry> {
        let ray = ShelterRay::new(from, to);
        let search = ray.probe.half + Vec3::splat(margin);
        let cell_box = pm.cell_box_for_xz(from.min(to) - search, from.max(to) + search);
        let [x0, z0, x1, z1] = cell_box;
        self.entries.iter().filter(move |entry| {
            if entry.bounds[0] > x1 || entry.bounds[2] < x0
                || entry.bounds[1] > z1 || entry.bounds[3] < z0
                || !ray.hits(entry.hull.center - entry.span, entry.hull.center + entry.span, entry.hull)
            {
                return false;
            }
            (entry.bounds[0] >= x0 && entry.bounds[2] <= x1
                && entry.bounds[1] >= z0 && entry.bounds[3] <= z1)
                || pm.object_touches_cell_box(entry.id.0, cell_box)
        })
    }

    pub(in crate::game_logic) fn blast_barriers(
        &self,
        pm: &crate::game_logic::PartitionManager,
        from: Vec3,
        to: Vec3,
        include: impl Fn(super::super::ObjectId) -> bool,
    ) -> usize {
        self.crossings(pm, from, to, self.sweep_cell_margin)
            .filter(|entry| include(entry.id)
                && !entry.hull.contains(from)
                && !entry.hull.contains(to))
            .take(4)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(center: Vec3, round: bool) -> Hull {
        Hull {
            center,
            axes: [Vec3::X, Vec3::Z],
            half: Vec3::ONE,
            round,
        }
    }

    #[test]
    fn gun_contact_matches_z_up_launch_pose_on_a_rotated_chassis() {
        use glam::Mat4;
        let mut body = probe(Vec3::ZERO, false);
        let hull = Mat4::from_rotation_y(0.65);
        body.axes = [hull.transform_vector3(Vec3::X), hull.transform_vector3(Vec3::Z)];
        let g = crate::assets::models::Barrel {
            art_angles: (0.1, -0.05),
            pitches: true,
            pivot: Vec3::new(2., -1., 5.),
            hinge: Vec3::new(4., 1., 6.),
            center: Vec3::new(12., 2., 6.),
            half: Vec3::new(8., 0.5, 0.5),
        };
        for yaw in [-73.0_f32, 46., 90.] {
            let gun = TrafficShape::gun_at(body, Vec3::ZERO, Some(g), yaw, 15.).unwrap();
            let pose = Mat4::from_translation(g.pivot)
                * Mat4::from_rotation_z(yaw.to_radians() + g.art_angles.0)
                * Mat4::from_translation(g.hinge - g.pivot)
                * Mat4::from_rotation_y(-(15_f32.to_radians() + g.art_angles.1));
            let p = pose.transform_point3(g.center - g.hinge);
            let expected = hull.transform_point3(Vec3::new(p.x, p.z, p.y));
            assert!(gun.center.abs_diff_eq(expected, 1e-4));
        }
    }

    #[test]
    fn chassis_contact_permits_reverse_and_sliding() {
        let moving = probe(Vec3::ZERO, false);
        let parked = probe(Vec3::X * 1.9, false);
        assert_eq!(moving.chassis_hit(parked, Vec3::X), Some((0., -Vec3::X)));
        assert!(moving.chassis_hit(parked, -Vec3::X).is_none());
        assert!(moving.chassis_hit(parked, Vec3::Z).is_none());
        assert!(moving.chassis_hit(probe(Vec3::Y * 3., false), Vec3::X).is_none());
    }

    #[test]
    fn round_sweeps_distinguish_corner_clearance_from_contact() {
        let wall = probe(Vec3::ZERO, false);
        let disc = probe(Vec3::new(-3., 0., 1.8), true);
        assert!(disc.hit(wall, Vec3::X * 1.2).is_none());
        let (time, normal) = disc.hit(wall, Vec3::X * 1000.).unwrap();
        assert!((time * 1000. - 1.4).abs() < 0.001);
        assert!(normal.abs_diff_eq(Vec3::new(-0.6, 0., 0.8), 0.0001));
        let (reverse, opposite) = wall.hit(disc, -Vec3::X * 1000.).unwrap();
        assert_eq!(time, reverse);
        assert_eq!(normal, -opposite);
    }

    #[test]
    fn round_bodies_can_start_inside_each_others_bounds_without_overlapping() {
        let a = probe(Vec3::new(1.8, 0., 1.8), true);
        let b = probe(Vec3::ZERO, true);
        let (t, n) = a.hit(b, -a.center).unwrap();
        assert!((a.center.length() * (1. - t) - 2.).abs() < 0.0001);
        assert!(n.abs_diff_eq(a.center.normalize(), 0.0001));
        assert!(a.hit(b, a.center).is_none());
        let above = probe(a.center.with_y(4.), true);
        assert!(above.hit(b, -Vec3::Y * 8.).is_none());
        assert_eq!(above.hit(b, -above.center), Some((0.5, Vec3::Y)));
    }

    #[test]
    fn grazing_and_departing_contacts_do_not_snag() {
        let wall = probe(Vec3::ZERO, false);
        let disc = probe(Vec3::new(-2., 0., 0.), true);
        assert!(disc.hit(wall, -Vec3::X).is_none());
        assert!(disc.hit(wall, Vec3::Z * 4.).is_none());
        assert_eq!(disc.hit(wall, Vec3::X), Some((0., -Vec3::X)));
        let corner = probe(Vec3::new(-1.8, 0., 1.8), true);
        assert!(corner.hit(wall, Vec3::new(1., 0., 1.)).is_none());
    }

    #[test]
    fn rotating_a_disc_does_not_move_its_contact_or_change_the_escape_direction() {
        let mut disc = probe(Vec3::new(-4., 0., 1.6), true);
        let wall = probe(Vec3::ZERO, false);
        for i in 0..32 {
            let (s, c) = (i as f32 * 0.27).p_sin_cos();
            disc.axes = [Vec3::new(c, 0., s), Vec3::new(-s, 0., c)];
            let step = Vec3::X * 8.;
            let (t, n) = disc.hit(wall, step).unwrap();
            let delta = disc.center + t * step;
            assert!(delta.abs_diff_eq(Vec3::new(-1.8, 0., 1.6), 0.0001));
            let push = wall.separation(disc, delta - n * 0.1);
            assert!(push.abs_diff_eq(n * 0.1, 0.0001));
            assert_eq!(wall.separation(disc, delta + n * 0.1), Vec3::ZERO);
        }
    }

    #[test]
    fn dense_battle_blast_cache_excludes_distant_structures_without_losing_cover() {
        use crate::game_logic::{GameLogic, HostGeometryType, KindOf, ObjectId, Team, ThingTemplate};
        let mut world = GameLogic::new();
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        let from = Vec3::new(100., 1., 100.);
        let to = from + Vec3::X * 60.;
        for raw in 1..=128 {
            let id = ObjectId(raw);
            let mut template = ThingTemplate::new("Wall");
            template.add_kind_of(KindOf::Structure);
            template.geometry.geometry_info.authored = true;
            template.geometry.geometry_info.geom_type = HostGeometryType::Box;
            template.geometry.geometry_info.major_radius = 5.;
            template.geometry.geometry_info.minor_radius = 5.;
            template.geometry.geometry_info.height = 10.;
            let mut wall = Object::new(template, id, Team::Neutral);
            let x = if raw == 1 { 130. } else { 800. + raw as f32 * 50. };
            wall.set_position(Vec3::new(x, 0., 100.));
            world.objects.insert(id, wall);
            world.partition_manager.register_object_at(raw, x, 100.);
        }
        let cache = world.blast_air_cache(from, to);
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.blast_barriers(&world.partition_manager, from, to, |_| true), 1);
        assert_eq!(cache.blast_barriers(&world.partition_manager, to, from, |_| true), 1);
        assert_eq!(cache.blast_barriers(&world.partition_manager, from, to, |_| false), 0);
    }

    #[test]
    fn street_inside_the_city_bounds_still_has_directional_cover() {
        let left = probe(-Vec3::X * 5., false);
        let right = probe(Vec3::X * 5., true);
        let hulls = VisibleShelterHulls {
            combined_min: left.center - left.world_span(),
            combined_max: right.center + right.world_span(),
            entries: [left, right].map(|h|
                (h.center - h.world_span(), h.center + h.world_span(), h)
            ).to_vec(),
        };
        for direction in [Vec3::X, -Vec3::X] {
            let end = direction * 12.;
            assert_eq!(hulls.pressure_barriers(Vec3::ZERO, end), 1);
            assert!(!hulls.airflow_clear(Vec3::ZERO, end));
            assert_eq!(hulls.pressure_barriers(Vec3::Y * 3., end + Vec3::Y * 3.), 0);
        }
        assert!(hulls.airflow_clear(Vec3::ZERO, Vec3::Z * 12.));
        assert_eq!(hulls.pressure_barriers(left.center, Vec3::X * 12.), 1);
    }

    #[test]
    fn visible_shelter_hulls_match_swept_hull_semantics() {
        // A 20x10x20 structure centered at (50, 10, 50) with axes aligned.
        let hull = Hull {
            center: Vec3::new(50., 10., 50.),
            axes: [Vec3::X, Vec3::Z],
            half: Vec3::new(10., 10., 10.),
            round: false,
        };
        let entries = {
            let pad = Vec3::splat(0.005);
            let extent = hull.axes[0].abs() * hull.half.x
                + hull.axes[1].abs() * hull.half.z
                + Vec3::Y * hull.half.y
                + pad;
            vec![(hull.center - extent, hull.center + extent, hull)]
        };
        let hulls = VisibleShelterHulls {
            combined_min: entries[0].0,
            combined_max: entries[0].1,
            entries,
        };
        let probe_at = |from: Vec3, to: Vec3| {
            let probe = Hull {
                center: from,
                axes: [Vec3::X, Vec3::Z],
                half: Vec3::splat(0.005),
                round: true,
            };
            probe.hit(hull, to - from).is_some()
        };
        // Blocked: a ray straight through the structure body.
        let from = Vec3::new(20., 10., 50.);
        let to = Vec3::new(80., 10., 50.);
        assert!(probe_at(from, to), "fixture ray must hit the raw hull");
        assert!(!hulls.airflow_clear(from, to), "blocked ray must not clear");
        assert_eq!(hulls.pressure_barriers(from, to), 1);
        assert_eq!(hulls.pressure_barriers(from, hull.center), 0);
        assert_eq!(hulls.pressure_barriers(hull.center, to), 0);
        // Clear: a ray passing high above the roof.
        let over = Vec3::new(80., 60., 50.);
        let over_from = Vec3::new(20., 60., 50.);
        assert_eq!(hulls.airflow_clear(over_from, over), !probe_at(over_from, over));
        assert!(hulls.airflow_clear(over_from, over));
        // Clear: a ray that misses the combined AABB entirely.
        assert!(hulls.airflow_clear(Vec3::new(-100., 10., -100.), Vec3::new(-50., 10., -50.)));
        // Degenerate and non-finite parity with GameLogic::airflow_clear.
        assert!(hulls.airflow_clear(from, from));
        assert!(!hulls.airflow_clear(Vec3::NAN, to));
        assert!(!hulls.airflow_clear(from, Vec3::NAN));
        // Empty entry set clears everything.
        let empty = VisibleShelterHulls {
            combined_min: Vec3::ZERO,
            combined_max: Vec3::ZERO,
            entries: Vec::new(),
        };
        assert!(empty.airflow_clear(from, to));
    }

}
