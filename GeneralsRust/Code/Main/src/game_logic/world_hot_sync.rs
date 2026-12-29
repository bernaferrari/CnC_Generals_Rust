//! Bridge between live `GameLogic` objects and the sim-owned SoA hot table
//! (`ObjectHotTable`) and continuous spatial index (`UnifiedSpatialIndex`).
//!
//! All state stays owned by the caller's `GameLogic` instance (or caller-owned
//! `UnifiedSpatialIndex`); this module introduces no statics, TLS, or `unsafe`,
//! and never mutates gameplay state, RNG, or snapshots.

use generals_game_domain::math::PortableMath as _;
#[cfg(test)]
use super::game_logic::host_object_footprint;
#[cfg(test)]
use super::{GameLogic, KindOf, Object, ObjectId, ObjectType};
#[cfg(test)]
use generals_sim::object::soa::{ObjectHotFlags, ObjectHotSnapshot, ObjectHotTable};
#[cfg(test)]
use generals_sim::spatial_index::{
    CollisionShape, SpatialBody, SweepHit, UnifiedSpatialIndex, query_first_hit,
};
#[cfg(test)]
use glam::Vec3;

#[inline]
#[cfg(test)]
fn sanitize_non_neg(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

#[inline]
#[cfg(test)]
fn object_hot_flags(obj: &Object) -> ObjectHotFlags {
    let mut flags = ObjectHotFlags::empty();
    if obj.is_alive() {
        flags |= ObjectHotFlags::ALIVE;
    }
    if obj.is_selectable() {
        flags |= ObjectHotFlags::SELECTABLE;
    }
    if obj.is_mobile() {
        flags |= ObjectHotFlags::MOBILE;
    }
    if obj.is_above_terrain() {
        flags |= ObjectHotFlags::AIRBORNE;
    }
    if obj.status.stealthed {
        flags |= ObjectHotFlags::STEALTHED;
    }
    if obj.drawable_is_effectively_hidden() {
        flags |= ObjectHotFlags::HIDDEN;
    }
    if obj.is_kind_of(KindOf::Structure) || obj.identity.object_type == ObjectType::Building {
        flags |= ObjectHotFlags::BUILDING;
    }
    if obj.is_kind_of(KindOf::Projectile) || obj.identity.object_type == ObjectType::Projectile {
        flags |= ObjectHotFlags::PROJECTILE;
    }
    if obj.is_disabled() {
        flags |= ObjectHotFlags::DISABLED;
    }
    flags
}

#[inline]
#[cfg(test)]
fn object_is_spatially_live(obj: &Object) -> bool {
    obj.is_alive() && obj.transit.contained_by.is_none()
}

#[cfg(test)]
fn object_spatial_body(obj: &Object) -> SpatialBody {
    let (center, half_height) = obj.contact_vertical_span();
    let footprint = host_object_footprint(obj);
    let shape = if footprint.is_box {
        let orientation = obj.get_orientation();
        // Object::unit_direction_xz uses (cos(a), -sin(a)), while
        // ObbBasis2d uses (cos(yaw), sin(yaw)); negate orientation to match Hull::of.
        let yaw = if orientation.is_finite() {
            -orientation
        } else {
            0.0
        };
        CollisionShape::Obb {
            half_extents: Vec3::new(
                sanitize_non_neg(footprint.major_radius),
                sanitize_non_neg(half_height),
                sanitize_non_neg(footprint.minor_radius),
            ),
            yaw,
        }
    } else {
        CollisionShape::Circle {
            radius: sanitize_non_neg(footprint.major_radius),
            half_height: sanitize_non_neg(half_height),
        }
    };
    let flags = object_hot_flags(obj);
    let solid = !obj.status.no_collisions
        && !obj.is_kind_of(KindOf::NoCollide)
        && !flags.contains(ObjectHotFlags::PROJECTILE);
    SpatialBody {
        id: obj.id.0,
        center,
        velocity: obj.movement.velocity,
        shape,
        layer: obj.motion.pathfind_layer,
        category_mask: flags.bits(),
        solid,
    }
}

#[cfg(test)]
impl GameLogic {
    /// Projects a live `Object`'s hot fields into a contiguous SoA snapshot.
    #[inline]
    pub(crate) fn object_hot_snapshot(obj: &Object) -> ObjectHotSnapshot {
        let max_health = if obj.active_body_ledger.health.maximum > 0.0 {
            obj.active_body_ledger.health.maximum
        } else {
            obj.active_body_ledger.max_health
        };
        ObjectHotSnapshot {
            position: obj.get_position(),
            velocity: obj.movement.velocity,
            orientation: obj.get_orientation(),
            health: obj.active_body_ledger.health.current,
            max_health,
            radius: sanitize_non_neg(obj.physics_collide_circle_radius()),
            team: obj.team as u8,
            layer: obj.motion.pathfind_layer,
            flags: object_hot_flags(obj),
        }
    }

    /// Synchronizes every registered `Object` into `self.objects`'s contiguous
    /// `ObjectHotTable` in registration order without allocating.
    pub(crate) fn sync_hot_objects(&mut self) -> usize {
        let len = self.objects.registered_len();
        let mut synced = 0usize;
        for i in 0..len {
            let id = self.objects.ordered_ids()[i];
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            let snap = Self::object_hot_snapshot(obj);
            if self.objects.sync_hot_state(id, snap) {
                synced += 1;
            }
        }
        synced
    }

    /// Borrows the contiguous SoA hot component table owned by this world's roster.
    #[inline]
    pub(crate) fn hot_objects(&self) -> &ObjectHotTable {
        self.objects.hot()
    }

    /// Runs a deterministic XZ-plane sphere overlap scan over the synced hot table.
    #[inline]
    pub(crate) fn query_hot_sphere_xz(
        &self,
        center: Vec3,
        radius: f32,
        layer: Option<u8>,
        required_flags: u32,
        excluded_flags: u32,
        out: &mut Vec<ObjectId>,
    ) {
        self.objects.hot().query_sphere_xz(
            center,
            radius,
            layer,
            required_flags,
            excluded_flags,
            out,
        );
    }

    /// Finds the nearest synced object on a different team within `max_dist` on the XZ plane.
    #[inline]
    pub(crate) fn nearest_hot_hostile(
        &self,
        origin: Vec3,
        team: u8,
        max_dist: f32,
        required_flags: u32,
        excluded_flags: u32,
    ) -> Option<(ObjectId, f32)> {
        self.objects
            .hot()
            .nearest_hostile(origin, team, max_dist, required_flags, excluded_flags)
    }

    /// Incrementally synchronizes live, uncontained registered objects into `index`
    /// as circle/OBB `SpatialBody` entries (using `ObjectHotFlags` bits as
    /// `category_mask`) and prunes stale/dead/contained IDs without rebuilding
    /// unaffected cells.
    pub(crate) fn sync_spatial_index(&self, index: &mut UnifiedSpatialIndex) -> usize {
        index.retain(|body| {
            self.objects
                .get_registered(&ObjectId(body.id))
                .is_some_and(object_is_spatially_live)
        });
        let mut synced = 0usize;
        for obj in self.objects.registered_values() {
            if !object_is_spatially_live(obj) {
                continue;
            }
            let body = object_spatial_body(obj);
            if index.get(body.id) != Some(&body) {
                index.upsert(body);
            }
            synced += 1;
        }
        synced
    }

    /// Queries the earliest continuous collision for `mover` over `[0.0, dt]`
    /// against solid bodies in `index` on the same layer matching `category_mask`.
    #[inline]
    pub(crate) fn query_first_swept_hit(
        &self,
        index: &mut UnifiedSpatialIndex,
        mover: &SpatialBody,
        dt: f32,
        category_mask: u32,
        scratch: &mut Vec<u32>,
    ) -> Option<SweepHit> {
        query_first_hit(index, mover, dt, category_mask, scratch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{HostGeometryType, Team, ThingTemplate};
    use glam::Vec2;

    fn make_unit(
        id: u32,
        team: Team,
        object_type: ObjectType,
        kinds: &[KindOf],
        pos: Vec3,
        radius: f32,
        height: f32,
    ) -> Object {
        let mut template = ThingTemplate::new(&format!("HotSyncUnit_{id}"));
        for &kind in kinds {
            template.kind_of.insert(kind);
        }
        template.geometry.geometry_info.authored = true;
        template.geometry.geometry_info.geom_type = HostGeometryType::Cylinder;
        template.geometry.geometry_info.major_radius = radius;
        template.geometry.geometry_info.minor_radius = radius;
        template.geometry.geometry_info.height = height;
        let mut obj = Object::new(template, ObjectId(id), team);
        obj.identity.object_type = object_type;
        obj.set_position(pos);
        obj.motion.surface.ground_height = 0.0;
        obj.active_body_ledger.health.current = 100.0;
        obj.active_body_ledger.health.maximum = 100.0;
        obj.active_body_ledger.max_health = 100.0;
        obj
    }

    fn make_box_building(
        id: u32,
        team: Team,
        pos: Vec3,
        major_radius: f32,
        minor_radius: f32,
        height: f32,
        orientation: f32,
    ) -> Object {
        let mut template = ThingTemplate::new(&format!("HotSyncBuilding_{id}"));
        template.kind_of.insert(KindOf::Structure);
        template.geometry.geometry_info.authored = true;
        template.geometry.geometry_info.geom_type = HostGeometryType::Box;
        template.geometry.geometry_info.major_radius = major_radius;
        template.geometry.geometry_info.minor_radius = minor_radius;
        template.geometry.geometry_info.height = height;
        let mut obj = Object::new(template, ObjectId(id), team);
        obj.identity.object_type = ObjectType::Building;
        obj.set_position(pos);
        obj.set_orientation(orientation);
        obj.motion.surface.ground_height = 0.0;
        obj.active_body_ledger.health.current = 500.0;
        obj.active_body_ledger.health.maximum = 500.0;
        obj.active_body_ledger.max_health = 500.0;
        obj
    }

    fn brute_sphere_xz(
        world: &GameLogic,
        center: Vec3,
        radius: f32,
        layer_filter: Option<u8>,
        required_flags: u32,
        excluded_flags: u32,
    ) -> Vec<ObjectId> {
        if !(radius >= 0.0 && center.x.is_finite() && center.z.is_finite()) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for obj in world.objects.registered_values() {
            let snap = GameLogic::object_hot_snapshot(obj);
            if let Some(layer) = layer_filter
                && snap.layer != layer
            {
                continue;
            }
            let bits = snap.flags.bits();
            if (bits & required_flags) != required_flags || (bits & excluded_flags) != 0 {
                continue;
            }
            let dx = snap.position.x - center.x;
            let dz = snap.position.z - center.z;
            let combined = radius + snap.radius.max(0.0);
            if dx * dx + dz * dz <= combined * combined {
                out.push(obj.id);
            }
        }
        out.sort_unstable();
        out
    }

    fn brute_nearest_hostile(
        world: &GameLogic,
        origin: Vec3,
        team: u8,
        max_dist: f32,
        required_flags: u32,
        excluded_flags: u32,
    ) -> Option<(ObjectId, f32)> {
        if !(max_dist >= 0.0 && origin.x.is_finite() && origin.z.is_finite()) {
            return None;
        }
        let mut best: Option<(ObjectId, f32)> = None;
        let max_sq = max_dist * max_dist;
        for obj in world.objects.registered_values() {
            let snap = GameLogic::object_hot_snapshot(obj);
            if snap.team == team {
                continue;
            }
            let bits = snap.flags.bits();
            if (bits & required_flags) != required_flags || (bits & excluded_flags) != 0 {
                continue;
            }
            let dx = snap.position.x - origin.x;
            let dz = snap.position.z - origin.z;
            let d_sq = dx * dx + dz * dz;
            if d_sq <= max_sq
                && best.is_none_or(|(best_id, prev_sq)| {
                    d_sq < prev_sq || (d_sq == prev_sq && obj.id < best_id)
                })
            {
                best = Some((obj.id, d_sq));
            }
        }
        best.map(|(id, d_sq)| (id, d_sq.sqrt()))
    }

    #[test]
    fn hot_sync_and_queries_match_brute_force_live_objects() {
        let mut world = GameLogic::new();

        // Mixed teams, layers, mobility, altitude, stealth, hidden, disabled, building, projectile, dead.
        let mut usa_infantry = make_unit(
            1,
            Team::USA,
            ObjectType::Infantry,
            &[KindOf::Infantry],
            Vec3::new(0.0, 0.0, 0.0),
            2.0,
            2.0,
        );
        usa_infantry.movement.velocity = Vec3::new(1.5, 0.0, -0.5);

        let china_tank = make_unit(
            2,
            Team::China,
            ObjectType::Vehicle,
            &[KindOf::Vehicle],
            Vec3::new(25.0, 0.0, 0.0),
            4.0,
            3.0,
        );

        let gla_jet = make_unit(
            3,
            Team::GLA,
            ObjectType::Aircraft,
            &[KindOf::Aircraft],
            Vec3::new(10.0, 40.0, 10.0),
            5.0,
            3.0,
        );

        let mut china_stealth = make_unit(
            4,
            Team::China,
            ObjectType::Infantry,
            &[KindOf::Infantry],
            Vec3::new(8.0, 0.0, 0.0),
            2.0,
            2.0,
        );
        china_stealth.set_status_stealthed(true);

        let china_building = make_box_building(
            5,
            Team::China,
            Vec3::new(30.0, 0.0, 15.0),
            12.0,
            8.0,
            10.0,
            0.25,
        );

        let mut gla_hidden = make_unit(
            6,
            Team::GLA,
            ObjectType::Infantry,
            &[KindOf::Infantry],
            Vec3::new(6.0, 0.0, 0.0),
            2.0,
            2.0,
        );
        gla_hidden.set_drawable_hidden(true);

        let mut china_disabled = make_unit(
            7,
            Team::China,
            ObjectType::Vehicle,
            &[KindOf::Vehicle],
            Vec3::new(12.0, 0.0, 0.0),
            3.0,
            3.0,
        );
        china_disabled.set_status_disabled_emp(true);

        let usa_projectile = make_unit(
            8,
            Team::USA,
            ObjectType::Projectile,
            &[KindOf::Projectile],
            Vec3::new(5.0, 3.0, 0.0),
            1.0,
            1.0,
        );

        let mut dead_china = make_unit(
            9,
            Team::China,
            ObjectType::Vehicle,
            &[KindOf::Vehicle],
            Vec3::new(2.0, 0.0, 0.0),
            4.0,
            3.0,
        );
        dead_china.active_body_ledger.health.current = 0.0;
        dead_china.status.destroyed = true;

        let mut layer1_china = make_unit(
            10,
            Team::China,
            ObjectType::Infantry,
            &[KindOf::Infantry],
            Vec3::new(4.0, 0.0, 0.0),
            2.0,
            2.0,
        );
        layer1_china.motion.pathfind_layer = 1;

        for obj in [
            usa_infantry,
            china_tank,
            gla_jet,
            china_stealth,
            china_building,
            gla_hidden,
            china_disabled,
            usa_projectile,
            dead_china,
            layer1_china,
        ] {
            world.objects.insert(obj.id, obj);
        }

        let synced = world.sync_hot_objects();
        assert_eq!(synced, 10);
        assert_eq!(world.hot_objects().active_count(), 10);

        for obj in world.objects.registered_values() {
            let slot = world
                .hot_objects()
                .ids()
                .iter()
                .position(|&id| id == obj.id)
                .expect("registered object must have a hot slot");
            assert_eq!(
                world.hot_objects().slot_snapshot(slot),
                Some(GameLogic::object_hot_snapshot(obj))
            );
        }

        let alive = ObjectHotFlags::ALIVE.bits();
        let stealth_or_hidden = (ObjectHotFlags::STEALTHED | ObjectHotFlags::HIDDEN).bits();
        let mut out = vec![ObjectId(999)];

        for (center, radius, layer, required, excluded) in [
            (Vec3::ZERO, 15.0, None, 0, 0),
            (Vec3::ZERO, 15.0, None, alive, 0),
            (Vec3::ZERO, 15.0, Some(0), alive, stealth_or_hidden),
            (Vec3::ZERO, 15.0, Some(1), alive, 0),
            (
                Vec3::new(30.0, 0.0, 15.0),
                0.0,
                Some(0),
                ObjectHotFlags::BUILDING.bits(),
                0,
            ),
            (Vec3::ZERO, 100.0, None, ObjectHotFlags::AIRBORNE.bits(), 0),
            (
                Vec3::ZERO,
                100.0,
                None,
                ObjectHotFlags::PROJECTILE.bits(),
                0,
            ),
            (Vec3::ZERO, 100.0, None, ObjectHotFlags::DISABLED.bits(), 0),
            (Vec3::ZERO, -1.0, None, alive, 0),
        ] {
            world.query_hot_sphere_xz(center, radius, layer, required, excluded, &mut out);
            assert_eq!(
                out,
                brute_sphere_xz(&world, center, radius, layer, required, excluded)
            );
        }

        for team in [Team::USA, Team::China, Team::GLA, Team::Neutral] {
            for (max_dist, required, excluded) in [
                (50.0, alive, 0),
                (50.0, alive, stealth_or_hidden),
                (
                    50.0,
                    alive,
                    stealth_or_hidden | ObjectHotFlags::DISABLED.bits(),
                ),
                (
                    50.0,
                    (ObjectHotFlags::ALIVE | ObjectHotFlags::BUILDING).bits(),
                    0,
                ),
                (0.0, alive, 0),
                (-5.0, alive, 0),
            ] {
                assert_eq!(
                    world.nearest_hot_hostile(Vec3::ZERO, team as u8, max_dist, required, excluded),
                    brute_nearest_hostile(
                        &world,
                        Vec3::ZERO,
                        team as u8,
                        max_dist,
                        required,
                        excluded
                    ),
                );
            }
        }

        // Excluding dead/stealthed/hidden/disabled units on USA's scan picks layer-1 unit (id 10).
        assert_eq!(
            world.nearest_hot_hostile(
                Vec3::ZERO,
                Team::USA as u8,
                50.0,
                alive,
                stealth_or_hidden | ObjectHotFlags::DISABLED.bits(),
            ),
            Some((ObjectId(10), 4.0)),
        );

        // Mutating an object and re-syncing updates queries without stale data.
        world
            .objects
            .get_mut(&ObjectId(4))
            .unwrap()
            .set_status_stealthed(false);
        world.objects.remove(&ObjectId(10));
        assert_eq!(world.sync_hot_objects(), 9);
        assert_eq!(world.hot_objects().active_count(), 9);
        assert_eq!(
            world.nearest_hot_hostile(
                Vec3::ZERO,
                Team::USA as u8,
                50.0,
                alive,
                stealth_or_hidden | ObjectHotFlags::DISABLED.bits(),
            ),
            Some((ObjectId(4), 8.0)),
        );
    }

    #[test]
    fn spatial_index_incremental_sync_and_fast_projectile_sweep() {
        let mut world = GameLogic::new();
        let mut index = UnifiedSpatialIndex::new(Vec2::new(-100.0, -100.0), 40, 40, 10.0);

        // Rotate +30 deg in Object orientation: long axis runs toward (+cos 30, -sin 30) = (+0.866, -0.5).
        let building = make_box_building(
            10,
            Team::China,
            Vec3::new(100.0, 0.0, 50.0),
            12.0,
            4.0,
            10.0,
            std::f32::consts::FRAC_PI_6,
        );
        let vehicle = make_unit(
            20,
            Team::USA,
            ObjectType::Vehicle,
            &[KindOf::Vehicle],
            Vec3::new(20.0, 0.0, 20.0),
            3.0,
            4.0,
        );
        let mut contained = make_unit(
            30,
            Team::USA,
            ObjectType::Infantry,
            &[KindOf::Infantry],
            Vec3::new(20.0, 0.0, 20.0),
            1.0,
            2.0,
        );
        contained.transit.contained_by = Some(ObjectId(20));

        world.objects.insert(building.id, building);
        world.objects.insert(vehicle.id, vehicle);
        world.objects.insert(contained.id, contained);

        assert_eq!(world.sync_spatial_index(&mut index), 2);
        assert_eq!(index.len(), 2);
        assert!(matches!(
            index.get(10).unwrap().shape,
            CollisionShape::Obb { .. }
        ));
        assert!(matches!(
            index.get(20).unwrap().shape,
            CollisionShape::Circle { .. }
        ));
        assert!(index.get(30).is_none());

        let building_span_before = index.cell_span_of(10).unwrap();
        let vehicle_span_before = index.cell_span_of(20).unwrap();

        // Re-syncing unchanged world preserves exact cell spans.
        assert_eq!(world.sync_spatial_index(&mut index), 2);
        assert_eq!(index.cell_span_of(10), Some(building_span_before));
        assert_eq!(index.cell_span_of(20), Some(vehicle_span_before));

        // Moving the vehicle across cells updates only the vehicle's span.
        world
            .objects
            .get_mut(&ObjectId(20))
            .unwrap()
            .set_position(Vec3::new(-40.0, 0.0, -30.0));
        assert_eq!(world.sync_spatial_index(&mut index), 2);
        assert_eq!(index.cell_span_of(10), Some(building_span_before));
        assert_ne!(index.cell_span_of(20), Some(vehicle_span_before));

        // Fast projectile sweeps 300 units in one tick across many cells and hits the rotated OBB.
        let mut scratch = Vec::new();
        let building_layer = index.get(10).unwrap().layer;
        let hit_mover = SpatialBody {
            id: 999,
            center: Vec3::new(108.0, 2.0, -108.0),
            velocity: Vec3::new(0.0, 0.0, 600.0),
            shape: CollisionShape::Circle {
                radius: 0.5,
                half_height: 0.5,
            },
            layer: building_layer,
            category_mask: ObjectHotFlags::PROJECTILE.bits(),
            solid: false,
        };
        let hit = world
            .query_first_swept_hit(
                &mut index,
                &hit_mover,
                0.5,
                ObjectHotFlags::BUILDING.bits(),
                &mut scratch,
            )
            .expect("fast projectile must hit rotated building without tunneling");
        assert_eq!(hit.target_id, 10);
        assert!(!hit.initial_overlap);
        assert!(hit.time > 0.0 && hit.time < 0.5);

        // Aiming along the negated-yaw arm (108, 58) must miss the true oriented box.
        let miss_mover = SpatialBody {
            center: Vec3::new(108.0, 2.0, 58.0),
            velocity: Vec3::new(100.0, 0.0, 0.0),
            ..hit_mover
        };
        assert!(
            world
                .query_first_swept_hit(
                    &mut index,
                    &miss_mover,
                    0.5,
                    ObjectHotFlags::BUILDING.bits(),
                    &mut scratch,
                )
                .is_none()
        );

        // Removing the vehicle prunes only its ID while keeping the building indexed.
        world.objects.remove(&ObjectId(20));
        assert_eq!(world.sync_spatial_index(&mut index), 1);
        assert!(index.get(20).is_none());
        assert_eq!(index.cell_span_of(10), Some(building_span_before));

        // Destroying the building removes it on the next sync so the projectile now misses.
        let b = world.objects.get_mut(&ObjectId(10)).unwrap();
        b.active_body_ledger.health.current = 0.0;
        b.status.destroyed = true;
        assert_eq!(world.sync_spatial_index(&mut index), 0);
        assert!(index.is_empty());
        assert!(
            world
                .query_first_swept_hit(
                    &mut index,
                    &hit_mover,
                    0.5,
                    ObjectHotFlags::BUILDING.bits(),
                    &mut scratch,
                )
                .is_none()
        );
    }

    #[test]
    fn two_game_logic_instances_remain_isolated() {
        let mut world_a = GameLogic::new();
        let mut world_b = GameLogic::new();
        let mut index_a = UnifiedSpatialIndex::new(Vec2::new(-50.0, -50.0), 20, 20, 10.0);
        let mut index_b = UnifiedSpatialIndex::new(Vec2::new(-50.0, -50.0), 20, 20, 10.0);

        let a1 = make_unit(
            1,
            Team::USA,
            ObjectType::Vehicle,
            &[KindOf::Vehicle],
            Vec3::new(0.0, 0.0, 0.0),
            3.0,
            3.0,
        );
        let a2 = make_unit(
            2,
            Team::China,
            ObjectType::Vehicle,
            &[KindOf::Vehicle],
            Vec3::new(10.0, 0.0, 0.0),
            3.0,
            3.0,
        );
        let b1 = make_unit(
            1,
            Team::GLA,
            ObjectType::Infantry,
            &[KindOf::Infantry],
            Vec3::new(25.0, 0.0, 25.0),
            2.0,
            2.0,
        );
        let b2 = make_unit(
            2,
            Team::China,
            ObjectType::Vehicle,
            &[KindOf::Vehicle],
            Vec3::new(40.0, 0.0, 25.0),
            3.0,
            3.0,
        );

        world_a.objects.insert(a1.id, a1);
        world_a.objects.insert(a2.id, a2);
        world_b.objects.insert(b1.id, b1);
        world_b.objects.insert(b2.id, b2);

        assert_eq!(world_a.sync_hot_objects(), 2);
        assert_eq!(world_b.sync_hot_objects(), 2);
        assert_eq!(world_a.sync_spatial_index(&mut index_a), 2);
        assert_eq!(world_b.sync_spatial_index(&mut index_b), 2);

        assert_eq!(
            world_a.nearest_hot_hostile(Vec3::ZERO, Team::USA as u8, 50.0, 0, 0),
            Some((ObjectId(2), 10.0))
        );
        assert_eq!(
            world_b.nearest_hot_hostile(Vec3::new(25.0, 0.0, 25.0), Team::GLA as u8, 50.0, 0, 0),
            Some((ObjectId(2), 15.0))
        );
        assert_eq!(index_a.get(1).unwrap().center.x, 0.0);
        assert_eq!(index_b.get(1).unwrap().center.x, 25.0);

        // Removing ObjectId(1) from world_a must not affect world_b.
        world_a.objects.remove(&ObjectId(1));
        assert_eq!(world_a.sync_hot_objects(), 1);
        assert_eq!(world_b.sync_hot_objects(), 2);
        assert_eq!(world_a.sync_spatial_index(&mut index_a), 1);
        assert_eq!(world_b.sync_spatial_index(&mut index_b), 2);

        assert_eq!(world_a.hot_objects().active_count(), 1);
        assert_eq!(world_b.hot_objects().active_count(), 2);
        assert!(index_a.get(1).is_none());
        assert!(index_b.get(1).is_some());
    }

    fn brute_vertical_overlap(
        a_min: f32,
        a_max: f32,
        a_vy: f32,
        b_min: f32,
        b_max: f32,
        b_vy: f32,
        dt: f32,
    ) -> Option<(f64, f64)> {
        let mut enter = 0.0_f64;
        let mut exit = dt as f64;
        let d = a_vy as f64 - b_vy as f64;
        let lo = b_min as f64 - a_max as f64;
        let hi = b_max as f64 - a_min as f64;
        if d.abs() <= 1e-12 {
            if 0.0 < lo || 0.0 > hi {
                return None;
            }
            return Some((enter, exit));
        }
        let inv = 1.0 / d;
        let (t0, t1) = if d > 0.0 {
            (lo * inv, hi * inv)
        } else {
            (hi * inv, lo * inv)
        };
        enter = enter.max(t0);
        exit = exit.min(t1);
        (enter <= exit).then_some((enter, exit))
    }

    fn brute_sweep_circle_vs_body(
        mover: &SpatialBody,
        target: &SpatialBody,
        dt: f32,
    ) -> Option<SweepHit> {
        use generals_sim::spatial_index::{sweep_circle_circle, sweep_circle_obb};

        let CollisionShape::Circle { radius: ar, .. } = mover.shape else {
            panic!("brute_sweep_circle_vs_body expects a circle mover");
        };
        match target.shape {
            CollisionShape::Circle { radius: br, .. } => {
                sweep_circle_circle(mover.center, mover.velocity, ar, target.center, target.velocity, br, dt)
            }
            CollisionShape::Obb { half_extents, yaw } => {
                let mut hit = sweep_circle_obb(
                    mover.center,
                    mover.velocity - target.velocity,
                    ar,
                    target.center,
                    half_extents,
                    yaw,
                    dt,
                )?;
                hit.point += target.velocity * hit.time;
                Some(hit)
            }
            CollisionShape::Capsule { .. } => {
                panic!("host objects only construct Circle or Obb shapes");
            }
        }
    }

    fn brute_first_swept_hit(
        world: &GameLogic,
        mover: &SpatialBody,
        dt: f32,
        category_mask: u32,
    ) -> Option<SweepHit> {
        if !dt.is_finite()
            || dt < 0.0
            || category_mask == 0
            || !mover.center.is_finite()
            || !mover.velocity.is_finite()
        {
            return None;
        }
        let (a_min_y, a_max_y) = mover.vertical_span();
        let mut best: Option<SweepHit> = None;
        for obj in world.objects.registered_values() {
            if !object_is_spatially_live(obj) {
                continue;
            }
            let target = object_spatial_body(obj);
            if target.id == mover.id
                || target.layer != mover.layer
                || !target.solid
                || (target.category_mask & category_mask) == 0
            {
                continue;
            }
            let (b_min_y, b_max_y) = target.vertical_span();
            let Some((vy_enter, vy_exit)) = brute_vertical_overlap(
                a_min_y,
                a_max_y,
                mover.velocity.y,
                b_min_y,
                b_max_y,
                target.velocity.y,
                dt,
            ) else {
                continue;
            };
            let Some(mut hit) = brute_sweep_circle_vs_body(mover, &target, dt) else {
                continue;
            };
            if (hit.time as f64) > vy_exit + 1e-6 {
                continue;
            }
            if (hit.time as f64) < vy_enter {
                let te = vy_enter as f32;
                let mut a_at = *mover;
                let mut b_at = target;
                a_at.center += a_at.velocity * te;
                b_at.center += b_at.velocity * te;
                if brute_sweep_circle_vs_body(&a_at, &b_at, 0.0).is_none() {
                    continue;
                }
                let a_mid_y = 0.5 * (a_min_y + a_max_y) + mover.velocity.y * te;
                let b_mid_y = 0.5 * (b_min_y + b_max_y) + target.velocity.y * te;
                let ny = if a_mid_y >= b_mid_y { 1.0 } else { -1.0 };
                let contact_y = if ny > 0.0 {
                    b_max_y + target.velocity.y * te
                } else {
                    b_min_y + target.velocity.y * te
                };
                hit.time = te;
                hit.normal = Vec3::new(0.0, ny, 0.0);
                hit.point = Vec3::new(a_at.center.x, contact_y, a_at.center.z);
                hit.initial_overlap = false;
            }
            hit.target_id = target.id;
            let is_better = best.is_none_or(|prev| {
                hit.time
                    .total_cmp(&prev.time)
                    .then_with(|| hit.target_id.cmp(&prev.target_id))
                    .is_lt()
            });
            if is_better {
                best = Some(hit);
            }
        }
        best
    }

    #[test]
    fn hot_sync_and_sweeps_1024_mixed_objects_parity_and_timing() {
        use std::time::Instant;

        const TOTAL: usize = 1024;
        const QUERIES: usize = 64;
        let teams = [Team::USA, Team::China, Team::GLA, Team::Neutral];
        let mut world = GameLogic::new();

        for i in 0..TOTAL {
            let id = (i + 1) as u32;
            let col = (i % 32) as f32;
            let row = (i / 32) as f32;
            let jitter_x = ((i * 37) % 11) as f32 * 0.45 - 2.2;
            let jitter_z = ((i * 53) % 13) as f32 * 0.4 - 2.4;
            let x = (col - 15.5) * 16.0 + jitter_x;
            let z = (row - 15.5) * 16.0 + jitter_z;
            let team = teams[i % teams.len()];

            let mut obj = if i < 512 {
                let mut u = make_unit(
                    id,
                    team,
                    ObjectType::Infantry,
                    &[KindOf::Infantry],
                    Vec3::new(x, 0.0, z),
                    1.5 + (i % 3) as f32 * 0.5,
                    2.0,
                );
                u.movement.velocity = Vec3::new(((i % 7) as f32 - 3.0) * 1.2, 0.0, ((i % 5) as f32 - 2.0) * 1.1);
                if i % 16 == 0 {
                    u.motion.pathfind_layer = 1;
                }
                if i % 13 == 0 {
                    u.set_status_stealthed(true);
                }
                if i % 19 == 0 {
                    u.set_drawable_hidden(true);
                }
                u
            } else if i < 768 {
                let mut v = make_unit(
                    id,
                    team,
                    ObjectType::Vehicle,
                    &[KindOf::Vehicle],
                    Vec3::new(x, 0.0, z),
                    3.0 + (i % 4) as f32 * 0.5,
                    3.5,
                );
                v.movement.velocity = Vec3::new(((i % 9) as f32 - 4.0) * 2.0, 0.0, ((i % 7) as f32 - 3.0) * 1.8);
                if i % 11 == 0 {
                    v.set_status_disabled_emp(true);
                }
                v
            } else if i < 960 {
                let yaw = (i as f32 * 0.37) % std::f32::consts::TAU;
                make_box_building(
                    id,
                    team,
                    Vec3::new(x, 0.0, z),
                    6.0 + (i % 5) as f32,
                    4.0 + (i % 3) as f32,
                    8.0 + (i % 4) as f32,
                    yaw,
                )
            } else if i < 992 {
                let mut jet = make_unit(
                    id,
                    team,
                    ObjectType::Aircraft,
                    &[KindOf::Aircraft],
                    Vec3::new(x, 35.0 + (i % 5) as f32 * 4.0, z),
                    4.5,
                    3.0,
                );
                jet.movement.velocity = Vec3::new(20.0, 0.0, -12.0);
                jet
            } else {
                let mut proj = make_unit(
                    id,
                    team,
                    ObjectType::Projectile,
                    &[KindOf::Projectile],
                    Vec3::new(x, 2.0 + (i % 4) as f32, z),
                    0.75,
                    0.75,
                );
                proj.movement.velocity = Vec3::new(80.0, 0.0, 40.0);
                proj
            };
            if i % 29 == 0 {
                obj.active_body_ledger.health.current = 60.0;
            }
            world.objects.insert(obj.id, obj);
        }

        let mut index = UnifiedSpatialIndex::new(Vec2::new(-320.0, -320.0), 64, 64, 10.0);

        let t0 = Instant::now();
        let hot_synced = world.sync_hot_objects();
        let hot_sync_cold = t0.elapsed();
        assert_eq!(hot_synced, TOTAL);
        assert_eq!(world.hot_objects().active_count(), TOTAL);

        let t0 = Instant::now();
        let hot_synced_warm = world.sync_hot_objects();
        let hot_sync_warm = t0.elapsed();
        assert_eq!(hot_synced_warm, TOTAL);

        let t0 = Instant::now();
        let idx_synced_cold = world.sync_spatial_index(&mut index);
        let spatial_sync_cold = t0.elapsed();
        assert_eq!(idx_synced_cold, TOTAL);
        assert_eq!(index.len(), TOTAL);

        let t0 = Instant::now();
        let idx_synced_warm = world.sync_spatial_index(&mut index);
        let spatial_sync_warm = t0.elapsed();
        assert_eq!(idx_synced_warm, TOTAL);

        let alive = ObjectHotFlags::ALIVE.bits();
        let stealth_or_hidden = (ObjectHotFlags::STEALTHED | ObjectHotFlags::HIDDEN).bits();
        let sphere_queries: Vec<(Vec3, f32, Option<u8>, u32, u32)> = (0..QUERIES)
            .map(|q| {
                let qf = q as f32;
                let cx = ((q * 59) % 440) as f32 - 220.0;
                let cz = ((q * 97) % 440) as f32 - 220.0;
                let radius = 8.0 + (q % 7) as f32 * 6.0;
                let layer = match q % 4 {
                    0 => Some(0),
                    1 => Some(1),
                    _ => None,
                };
                let required = match q % 5 {
                    0 => alive,
                    1 => ObjectHotFlags::BUILDING.bits(),
                    2 => ObjectHotFlags::AIRBORNE.bits(),
                    3 => ObjectHotFlags::PROJECTILE.bits(),
                    _ => 0,
                };
                let excluded = if q % 3 == 0 {
                    stealth_or_hidden
                } else if q % 3 == 1 {
                    ObjectHotFlags::DISABLED.bits()
                } else {
                    0
                };
                (Vec3::new(cx, qf * 0.0, cz), radius, layer, required, excluded)
            })
            .collect();

        let mut hot_out = Vec::new();
        let mut hot_results = Vec::with_capacity(QUERIES);
        let t0 = Instant::now();
        for &(center, radius, layer, required, excluded) in &sphere_queries {
            world.query_hot_sphere_xz(center, radius, layer, required, excluded, &mut hot_out);
            hot_results.push(hot_out.clone());
        }
        let hot_sphere_elapsed = t0.elapsed();

        let mut brute_sphere_results = Vec::with_capacity(QUERIES);
        let t0 = Instant::now();
        for &(center, radius, layer, required, excluded) in &sphere_queries {
            brute_sphere_results.push(brute_sphere_xz(&world, center, radius, layer, required, excluded));
        }
        let brute_sphere_elapsed = t0.elapsed();

        let mut total_sphere_hits = 0usize;
        for (q, (got, expected)) in hot_results.iter().zip(brute_sphere_results.iter()).enumerate() {
            assert_eq!(got, expected, "sphere query {q} diverged from brute force");
            total_sphere_hits += got.len();
        }

        let sweep_queries: Vec<(SpatialBody, f32, u32)> = (0..QUERIES)
            .map(|q| {
                let start_x = ((q * 73) % 420) as f32 - 210.0;
                let start_z = ((q * 113) % 420) as f32 - 210.0;
                let angle = q as f32 * 0.43;
                let speed = 180.0 + (q % 5) as f32 * 75.0;
                let mover = SpatialBody {
                    id: 100_000 + q as u32,
                    center: Vec3::new(start_x, if q % 8 == 0 { 38.0 } else { 1.5 }, start_z),
                    velocity: Vec3::new(angle.p_cos() * speed, 0.0, angle.p_sin() * speed),
                    shape: CollisionShape::Circle {
                        radius: 0.75 + (q % 3) as f32 * 0.5,
                        half_height: 1.0,
                    },
                    layer: if q % 7 == 0 { 1 } else { 0 },
                    category_mask: ObjectHotFlags::PROJECTILE.bits(),
                    solid: false,
                };
                let mask = match q % 3 {
                    0 => alive,
                    1 => ObjectHotFlags::BUILDING.bits(),
                    _ => alive & !ObjectHotFlags::PROJECTILE.bits(),
                };
                (mover, 0.5, mask)
            })
            .collect();

        let mut scratch = Vec::new();
        let mut idx_hits = Vec::with_capacity(QUERIES);
        let t0 = Instant::now();
        for &(mover, dt, mask) in &sweep_queries {
            idx_hits.push(world.query_first_swept_hit(&mut index, &mover, dt, mask, &mut scratch));
        }
        let idx_sweep_elapsed = t0.elapsed();

        let mut brute_hits = Vec::with_capacity(QUERIES);
        let t0 = Instant::now();
        for &(mover, dt, mask) in &sweep_queries {
            brute_hits.push(brute_first_swept_hit(&world, &mover, dt, mask));
        }
        let brute_sweep_elapsed = t0.elapsed();

        let mut sweep_hit_count = 0usize;
        for (q, (got, expected)) in idx_hits.iter().zip(brute_hits.iter()).enumerate() {
            match (got, expected) {
                (None, None) => {}
                (Some(a), Some(b)) => {
                    sweep_hit_count += 1;
                    assert_eq!(a.target_id, b.target_id, "sweep {q} target mismatch");
                    assert_eq!(a.initial_overlap, b.initial_overlap, "sweep {q} overlap mismatch");
                    assert!(
                        (a.time - b.time).abs() <= 1e-5,
                        "sweep {q} time mismatch: index={} brute={}",
                        a.time,
                        b.time
                    );
                    assert!(
                        (a.point - b.point).length() <= 1e-4,
                        "sweep {q} point mismatch: index={:?} brute={:?}",
                        a.point,
                        b.point
                    );
                    assert!(
                        (a.normal - b.normal).length() <= 1e-4,
                        "sweep {q} normal mismatch: index={:?} brute={:?}",
                        a.normal,
                        b.normal
                    );
                }
                _ => panic!("sweep {q} parity mismatch: index={got:?} brute={expected:?}"),
            }
        }
        assert!(sweep_hit_count > 0, "expected mixed sweep queries to hit live objects");

        let sphere_ratio = brute_sphere_elapsed.as_secs_f64() / hot_sphere_elapsed.as_secs_f64().max(1e-9);
        let sweep_ratio = brute_sweep_elapsed.as_secs_f64() / idx_sweep_elapsed.as_secs_f64().max(1e-9);
        eprintln!(
            "world_hot_sync 1024x{QUERIES}: sync_hot cold={hot_sync_cold:?} warm={hot_sync_warm:?}; \
             sync_spatial cold={spatial_sync_cold:?} warm={spatial_sync_warm:?}; \
             sphere_xz hot={hot_sphere_elapsed:?} brute={brute_sphere_elapsed:?} ({sphere_ratio:.2}x, hits={total_sphere_hits}); \
             swept_hit index={idx_sweep_elapsed:?} brute={brute_sweep_elapsed:?} ({sweep_ratio:.2}x, hits={sweep_hit_count})"
        );
    }
}
