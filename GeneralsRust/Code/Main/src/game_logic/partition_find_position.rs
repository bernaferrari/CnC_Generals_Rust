//! PartitionManager.cpp3677-3941: exact Parachute opening query, receiving owner.
use generals_game_domain::math::PortableMath as _;
use super::*;
use glam::Vec3;

use crate::read_or_recover;
/// Original five-unit rings and ping-pong angular order. Caller supplies the
/// actual session's start angle and original tryPosition observations.
fn find_position_around(
    center: Vec3,
    min: f32,
    max: f32,
    start: f32,
    mut try_position: impl FnMut(Vec3, f32) -> Option<Vec3>,
) -> Option<Vec3> {
    let tau = std::f32::consts::TAU;
    let mut distance = min;
    while distance <= max {
        let spacing = if distance == min {
            tau
        } else {
            (5. / (distance + 1.)) * (tau / 6.)
        };
        // PartitionManager.cpp:3906 REAL_TO_INT_CEIL: an exact integral
        // quotient takes one more sample than f32::ceil.
        let samples = game_engine::base_type::real_to_int_ceil((tau / spacing) / 2.);
        let mut probe = |angle: f32| {
            let pos = Vec3::new(
                distance * angle.p_cos() + center.x,
                0.,
                distance * angle.p_sin() + center.z,
            );
            try_position(pos, angle)
        };
        for i in 0..samples {
            let offset = spacing * i as f32;
            if let Some(found) = probe(start + offset) {
                return Some(found);
            }
            if i != 0
                && let Some(found) = probe(start - offset)
            {
                return Some(found);
            }
        }
        distance += 5.;
    }
    None
}

/// The placement modes actually issued by the simulation. Dock and attack
/// probes exclude their source, while the first crate search ignores allies.
#[derive(Clone, Copy)]
enum Placement<'a> {
    Ground,
    HighestLayer,
    Approach {
        source: ObjectId,
        ignore: Option<ObjectId>,
    },
    Crate(&'a Object),
}

impl GameLogic {
    fn placement_off_map(&self, center: Vec3) -> bool {
        let bounds = &self.battle.bounds;
        center.x < bounds.world_min.x
            || center.x > bounds.world_max.x
            || center.z < bounds.world_min.z
            || center.z > bounds.world_max.z
    }

    fn placement_angle(&self) -> f32 {
        std::f32::consts::TAU * (self.timing.logic_random.next_u32() as f32 / u32::MAX as f32)
    }

    /// Scripted off-map positions escape before terrain checks and the RNG draw.
    fn ground_search_angle(
        &self,
        center: Vec3,
        purpose: &str,
    ) -> generals_sim::GameLogicResult<Option<f32>> {
        if self.placement_off_map(center) {
            return Ok(None);
        }
        if self.scenario.map_load.map_loaded
            && !read_or_recover(self.services.world_services.terrain()).has_height_map()
            && self.battle.terrain.is_none()
        {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Partition {purpose} query lacks receiving terrain"
            )));
        }
        Ok(Some(self.placement_angle()))
    }

    pub(crate) fn quick_path_exists_in_world(&self, from: Vec3, to: Vec3, surfaces: u32) -> bool {
        let owner = self.services.world_services.terrain();
        let terrain = read_or_recover(owner);
        let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            terrain.geometry(), self.scenario.map_load.map_loaded, self.battle.terrain.as_ref(), &self.pathfinding_system.grid,
        );
        self.pathfinding_system.client_safe_quick_does_path_exist(
            from, to, surfaces, &ground,
        )
    }

    /// A stationary body can fit beside a wall yet have no room to
    /// turn out of the yard. Check the swept disc against the same cells
    /// used by steering, both before and after destination snapping.
    fn departure_room(&self, point: Vec3, radius: f32) -> bool {
        if !self.rules.motion_rules.enhanced() { return true; }
        let grid = &self.pathfinding_system.grid;
        let reach = radius + 0.5 * grid.grid_size();
        let lo = grid.world_to_grid(point - Vec3::splat(reach));
        let hi = grid.world_to_grid(point + Vec3::splat(reach));
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let cell = crate::game_logic::pathfinding::GridPos { x, y };
                if !grid.is_valid_pos(cell) || grid.is_static_blocked(cell) {
                    return false;
                }
            }
        }
        true
    }

    /// GameLogic.cpp places each starting unit using the receiving partition,
    /// with the starting building's radius and an instance-owned random angle.
    pub(crate) fn find_owned_starting_unit_position(
        &self,
        center: Vec3,
        building_radius: f32,
        unit_name: &str,
    ) -> Option<Vec3> {
        // Retain C++ ring order and its single random draw. The original
        // five-unit probe alone can leave the back of a dozer inside a wall
        // if the final grid adjustment cannot find a reachable cell.
        let vehicle = self
            .definitions
            .templates
            .get(unit_name)
            .filter(|template| {
                template.is_kind_of(KindOf::Vehicle)
                    && !template.is_kind_of(KindOf::Aircraft)
                    && !template.is_kind_of(KindOf::NoCollide)
                    && template.geometry.geometry_info.authored
            });
        let start = self.placement_angle();
        let mut fallback = None;
        find_position_around(
            center,
            building_radius * 0.7,
            building_radius * 1.3,
            start,
            |candidate, angle| {
                let point =
                    self.try_owned_position(candidate, center.y, angle, Placement::Ground)?;
                let Some(t) = vehicle else { return Some(point) };
                if !self.vehicle_placement_clear(&t.geometry.geometry_info, point, None) { return None; }
                fallback.get_or_insert(point);
                self.departure_room(point, t.geometry.geometry_info.bounding_circle_radius()).then_some(point)
            },
        ).or(fallback)
    }

    /// Check the actual newborn again after snapping. Rounded cells near a
    /// diagonal fence can be closer to the structure than the original point.
    pub(in crate::game_logic) fn adjust_starter_destination(
        &self,
        id: ObjectId,
        position: Vec3,
    ) -> Option<Vec3> {
        let mover = self.objects.get(&id)?;
        let owner = self.services.world_services.terrain();
        let terrain = read_or_recover(owner);
        let grid = &self.pathfinding_system.grid;
        let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            terrain.geometry(), self.scenario.map_load.map_loaded, self.battle.terrain.as_ref(), grid,
        );
        grid.adjust_destination_where(
            mover,
            self.objects.read().with_players(&self.roster.players).with_team_factory(&self.team_factory),
            position,
            &ground,
            |point| self.vehicle_dock_clear(id, point)
                && (!mover.is_kind_of(KindOf::Vehicle)
                    || self.departure_room(point, mover.geometry_info().bounding_circle_radius())),
        )
    }

    /// Source ParachuteContain: min0/max100/FPF_NONE/no relation or path source.
    /// Failure preserves the original target, as the C++ in/out argument does.
    pub(crate) fn find_owned_parachute_landing_position(
        &self,
        center: Vec3,
    ) -> generals_sim::GameLogicResult<Vec3> {
        Ok(self
            .find_owned_unfiltered_position_around(center, 100.)?
            .unwrap_or(center))
    }

    /// ChinookTakeoffOrLandingState::onEnter (ChinookAIUpdate.cpp:233-240):
    /// `options.maxRadius = boundingCircleRadius * 100`, FPF_NONE, then
    /// `adjustToLandingDestination` only when a position was found.
    pub(crate) fn find_owned_chinook_landing_position(
        &self,
        center: Vec3,
        bounding_circle_radius: f32,
    ) -> generals_sim::GameLogicResult<Option<Vec3>> {
        self.find_owned_unfiltered_position_around(center, bounding_circle_radius * 100.0)
    }

    /// `PartitionManager::findPositionAround` with min radius 0, no ignore /
    /// relationship / path source, and the random start angle. An off-map
    /// center is a scripted setup and returns itself (PartitionManager.cpp:3862).
    fn find_owned_unfiltered_position_around(
        &self,
        center: Vec3,
        max_radius: f32,
    ) -> generals_sim::GameLogicResult<Option<Vec3>> {
        let Some(start) = self.ground_search_angle(center, "landing")? else {
            return Ok(Some(center));
        };
        Ok(find_position_around(
            center,
            0.,
            max_radius,
            start,
            |candidate, angle| {
                self.try_owned_position(candidate, center.y, angle, Placement::Ground)
            },
        ))
    }

    /// C++ ObjectCreationList.cpp:1371-1378 (`SpreadFormation`):
    /// `PartitionManager::findPositionAround` with `FPF_USE_HIGHEST_LAYER`.
    pub(crate) fn find_owned_spread_formation_position(
        &self,
        center: Vec3,
        min_radius: f32,
        max_radius: f32,
    ) -> Vec3 {
        if self.placement_off_map(center) {
            return center;
        }
        find_position_around(
            center,
            min_radius,
            max_radius,
            self.placement_angle(),
            |candidate, angle| {
                self.try_owned_position(candidate, center.y, angle, Placement::HighestLayer)
            },
        )
        .unwrap_or(center)
    }

    /// CreateCrateDie.cpp:181–203. The tight query ignores friendly vehicles
    /// and infantry. The wide fallback uses a separate random start angle.
    pub(crate) fn find_owned_crate_drop_position(
        &self,
        victim: &Object,
    ) -> generals_sim::GameLogicResult<Option<Vec3>> {
        use generals_sim::pathfinding::PathfindLayerEnum;

        let center = victim.get_position();
        if victim.motion.pathfind_layer != PathfindLayerEnum::Ground as u8 {
            return Ok(Some(center));
        }
        {
            let terrain = read_or_recover(self.services.world_services.terrain());
            let point = glam::Vec3::new(center.x, center.z, center.y);
            let extent = if terrain.has_height_map() {
                terrain.get_maximum_pathfind_extent()
            } else {
                if self.scenario.map_load.map_loaded && self.battle.terrain.is_none() {
                    return Err(generals_sim::GameLogicError::Configuration(
                        "Crate placement requires the receiving terrain".into(),
                    ));
                }
                let lo = glam::Vec3::new(self.battle.bounds.world_min.x, self.battle.bounds.world_min.z, self.battle.bounds.world_min.y);
                let hi = glam::Vec3::new(self.battle.bounds.world_max.x, self.battle.bounds.world_max.z, self.battle.bounds.world_max.y);
                generals_game_domain::primitives::Region3D::new(lo, hi)
            };
            // Region3D::isInRegionNoZ excludes the boundary itself.
            if !extent.is_in_region_no_z(&point) {
                return Ok(Some(center));
            }
        }
        for (max, mode) in [(5., Placement::Crate(victim)), (125., Placement::Ground)] {
            let angle = self
                .timing
                .logic_random
                .next_real(0., std::f32::consts::TAU);
            let found = find_position_around(center, 0., max, angle, |candidate, angle| {
                self.try_owned_position(candidate, center.y, angle, mode)
            });
            if found.is_some() {
                return Ok(found);
            }
        }
        Ok(None)
    }

    /// PartitionManager.cpp:3677–3839. All placement modes test the same
    /// five-unit body after choosing the supporting layer.
    fn try_owned_position(
        &self,
        mut candidate: Vec3,
        center_height: f32,
        angle: f32,
        mode: Placement<'_>,
    ) -> Option<Vec3> {
        use generals_sim::pathfinding::{PathfindCellType, PathfindLayerEnum};

        let owner = self.services.world_services.terrain();
        let grid = &self.pathfinding_system.grid;
        let terrain = super::world_tick::FlightTerrainView {
            logical: Some(owner.as_ref()),
            grid,
            terrain: self.battle.terrain.as_ref(),
        };
        let ground = PathfindLayerEnum::Ground as u8;
        let raw = terrain.raw_ground(candidate, 0.);
        let (layer, height) = if matches!(mode, Placement::HighestLayer) {
            terrain.support_below(Vec3::new(candidate.x, 99_999., candidate.z), raw, false)
        } else {
            (ground, raw)
        };
        if (height - center_height).abs() > 1e10
            || (layer == ground && self.terrain_is_cliff_at(candidate))
        {
            return None;
        }
        candidate.y = height;
        let cell = grid.world_to_grid(candidate);
        if !grid.is_valid_pos(cell) {
            return None;
        }
        let kind = if layer == ground {
            grid.cell_type(cell)
        } else {
            grid.layer_cell_type(layer, cell)?
        };
        if kind == PathfindCellType::Impassable
            || (layer == ground && self.is_underwater_at(candidate))
        {
            return None;
        }
        (!self.placement_blocked(candidate, angle, mode)).then_some(candidate)
    }

    fn placement_blocked(&self, candidate: Vec3, angle: f32, mode: Placement<'_>) -> bool {
        let query = HostGeometryInfo {
            geom_type: HostGeometryType::Sphere,
            is_small: true,
            height: 5.,
            major_radius: 5.,
            minor_radius: 5.,
            authored: true,
        };
        self.partition_manager
            .any_in_radius_buckets(candidate.x, candidate.z, 5.5, |raw| {
                let id = ObjectId(raw);
                if let Placement::Approach { source, ignore } = mode
                    && (id == source || Some(id) == ignore)
                {
                    return false;
                }
                let Some(object) = self.objects.get(&id) else {
                    return false;
                };
                if let Placement::Crate(owner) = mode
                    && (object.is_kind_of(KindOf::Infantry) || object.is_kind_of(KindOf::Vehicle))
                    && self.object_relationship(owner, object)
                        != game_engine::common::game_common::Relationship::Enemies
                {
                    return false;
                }
                crate::game_logic::partition_geometry::object_would_collide_2d(
                    candidate,
                    &query,
                    angle,
                    object.get_position(),
                    &object.geometry_info(),
                    object.get_orientation(),
                )
            })
    }

    /// DockUpdate::computeApproachPosition: query the receiving partition,
    /// ignoring the source and, for airborne locomotors, the dock.
    pub(crate) fn find_owned_dock_approach_position(
        &self, dock_id: ObjectId, source_id: ObjectId, center: Vec3,
    ) -> generals_sim::GameLogicResult<Vec3> {
        let source = self.objects.get(&source_id)
            .ok_or(generals_sim::GameLogicError::InvalidObject(source_id.0))?;
        let Some(start) = self.ground_search_angle(center, "dock")? else {
            return Ok(center);
        };
        let ignore = source.selected_locomotor_is_airborne().then_some(dock_id);
        Ok(self.find_approach_position(
            source,
            center,
            start,
            ignore,
            source.has_ai_update_interface(),
        ))
    }

    fn find_approach_position(
        &self,
        source: &Object,
        center: Vec3,
        start: f32,
        ignore: Option<ObjectId>,
        require_path: bool,
    ) -> Vec3 {
        let mode = Placement::Approach {
            source: source.id,
            ignore,
        };
        let from = source.get_position();
        let surfaces = source.ground_surfaces();
        find_position_around(center, 0., 100., start, |candidate, angle| {
            let position = self.try_owned_position(candidate, center.y, angle, mode)?;
            (!require_path || self.quick_path_exists_in_world(from, position, surfaces))
                .then_some(position)
        })
        .unwrap_or(center)
    }

    /// AIUpdate::privateAttackPosition: a contact weapon must be able to
    /// reach the goal. If it cannot, use PartitionManager's same 0..100 ring
    /// search, ignoring the source and checking the source's locomotor path.
    pub(crate) fn resolve_contact_attack_position(
        &self,
        source_id: ObjectId,
        center: Vec3,
    ) -> generals_sim::GameLogicResult<Vec3> {
        let Some(source) = self.host_object(source_id) else {
            return Err(generals_sim::GameLogicError::InvalidObject(source_id.0));
        };
        if self.quick_path_exists_in_world(source.get_position(), center, source.ground_surfaces())
        {
            return Ok(center);
        }
        let Some(start) = self.ground_search_angle(center, "contact attack")? else {
            return Ok(center);
        };
        Ok(self.find_approach_position(source, center, start, None, true))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_ring_search_uses_five_units_and_pingpong_order() {
        let mut visits = Vec::new();
        let result = find_position_around(Vec3::ZERO, 0., 5., 0., |position, angle| {
            visits.push((position, angle));
            None
        });
        assert!(result.is_none());
        assert_eq!(visits[0].0, Vec3::ZERO);
        assert_eq!(visits[1].0, Vec3::X * 5.);
        assert_eq!(visits[2].1, -visits[3].1);
        assert_eq!(visits[2].0.x, visits[3].0.x);
        assert!((visits[2].0.z + visits[3].0.z).abs() < 1e-5);
    }
    #[test]
    fn actual_receiving_partition_rejects_occupied_center_after_same_id_peer_drop() {
        fn fixture(blocker: Vec3) -> (GameLogic, ObjectId) {
            let mut world = GameLogic::new();
            world.battle.bounds.world_min = Vec3::ZERO;
            world.battle.bounds.world_max = Vec3::splat(640.);
            world.pathfinding_system.grid = PathfindingGrid::new(640., 640., 10.);
            let mut template = ThingTemplate::new("LandingObstacle");
            template.add_kind_of(KindOf::Vehicle);
            template.geometry.geometry_info = HostGeometryInfo {
                geom_type: HostGeometryType::Box,
                is_small: false,
                height: 40.,
                major_radius: 20.,
                minor_radius: 20.,
                authored: true,
            };
            world.definitions.templates.insert(template.name.clone(), template);
            let id = world
                .create_object("LandingObstacle", Team::USA, blocker)
                .unwrap();
            // New objects enter the partition as dirty; the native update
            // phase installs their collision cells before spatial queries.
            world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
            assert!(world.object_ids_near(blocker, 5.5).contains(&id));
            let geometry = world.objects[&id].geometry_info();
            assert_eq!(geometry.geom_type, HostGeometryType::Box);
            assert_eq!((geometry.major_radius, geometry.minor_radius, geometry.height), (20., 20., 40.));
            (world, id)
        }
        let center = Vec3::new(100., 80., 100.);
        let (world, id) = fixture(Vec3::new(100., 0., 100.));
        let (peer, other) = fixture(Vec3::new(500., 0., 500.));
        assert_eq!(id, other);
        drop(peer);
        assert!(
            world
                .try_owned_position(Vec3::new(100., 0., 100.), 80., 0., Placement::Ground)
                .is_none()
        );
        let random = &world.timing.logic_random;
        let expected =
            game_engine::common::random_value::SessionRandom::from_state(random.snapshot());
        expected.next_u32();
        let found = world.find_owned_parachute_landing_position(center).unwrap();
        assert_eq!(
            random.snapshot(),
            expected.snapshot(),
            "one angle for the entire ring search"
        );
        assert_eq!(found.y, 0.);
        assert!((found.x - 100.).abs() > 20. || (found.z - 100.).abs() > 20.);
    }
    #[test]
    fn dock_search_ignores_source_but_avoids_other_receiving_objects() {
        let mut world = GameLogic::new();
        world.battle.bounds.world_min = Vec3::ZERO;
        world.battle.bounds.world_max = Vec3::splat(640.);
        world.pathfinding_system.grid = PathfindingGrid::new(640., 640., 10.);
        let mut template = ThingTemplate::new("DockSearchObject");
        template.add_kind_of(KindOf::Vehicle);
        template.geometry.geometry_info = HostGeometryInfo {
            geom_type: HostGeometryType::Box, is_small: false, height: 40.,
            major_radius: 20., minor_radius: 20., authored: true,
        };
        world.definitions.templates.insert(template.name.clone(), template);
        let center = Vec3::new(100., 0., 100.);
        let source = world.create_object("DockSearchObject", Team::USA, center).unwrap();
        let dock = world.create_object("DockSearchObject", Team::USA, Vec3::new(500., 0., 500.)).unwrap();
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        assert!(world.object_ids_near(center, 5.5).contains(&source));
        assert_eq!(world.find_owned_dock_approach_position(dock, source, center).unwrap(), center);
        let blocker = world.create_object("DockSearchObject", Team::USA, center).unwrap();
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        assert!(world.object_ids_near(center, 5.5).contains(&blocker));
        let geometry = world.objects[&blocker].geometry_info();
        assert_eq!(geometry.geom_type, HostGeometryType::Box);
        assert_eq!((geometry.major_radius, geometry.minor_radius, geometry.height), (20., 20., 40.));
        let found = world.find_owned_dock_approach_position(dock, source, center).unwrap();
        assert!((found.x - center.x).abs() > 20. || (found.z - center.z).abs() > 20.);
    }

    #[test]
    fn scripted_offmap_target_preserves_original_height() {
        let world = GameLogic::new();
        let outside = Vec3::new(
            world.battle.bounds.world_max.x + 10.,
            81.,
            world.battle.bounds.world_max.z + 10.,
        );
        let before = world.timing.logic_random.snapshot();
        assert_eq!(
            world
                .find_owned_parachute_landing_position(outside)
                .unwrap(),
            outside
        );
        assert_eq!(
            world.find_owned_spread_formation_position(outside, 5., 25.),
            outside
        );
        assert_eq!(world.timing.logic_random.snapshot(), before);
    }
}
