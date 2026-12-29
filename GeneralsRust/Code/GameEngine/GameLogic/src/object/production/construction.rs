//! Construction system for building placement and dozer construction
//!
//! Faithful port of C++ DozerAIUpdate construction logic from DozerAIUpdate.cpp

use crate::ai::the_ai;
use crate::common::*;
use crate::helpers::TheThingFactory;
use crate::object::collide::collision_geometry::{
    GeometryInfo as CollisionGeometry, GeometryType as SimGeomType,
};
use crate::object::collide::partition_distance::DistanceCalculationType::FromBoundingSphere2D;
use crate::system::engine_stores::WorldServices;
use crate::system::shroud_manager::ShroudState;
use game_engine::common::system::GeometryType;
use generals_game_domain::math::PortableMath as _;
use std::collections::HashSet;
use std::sync::Arc;

#[inline]
fn placement_maximum_pathfind_extent(terrain: &crate::terrain::TerrainLogic) -> Region3D {
    let extent = terrain.get_maximum_pathfind_extent();
    if extent.hi.x > extent.lo.x && extent.hi.y > extent.lo.y {
        return extent;
    }
    let border_extent = terrain.get_extent_including_border();
    if border_extent.hi.x > border_extent.lo.x && border_extent.hi.y > border_extent.lo.y {
        border_extent
    } else {
        placement_empty_terrain_fallback_extent()
    }
}

#[inline]
fn placement_empty_terrain_fallback_extent() -> Region3D {
    Region3D::new(
        Coord3D::new(0.0, 0.0, 0.0),
        Coord3D::new(50000.0, 50000.0, 0.0),
    )
}

#[inline]
fn placement_destination_layer(
    terrain: &crate::terrain::TerrainLogic,
    position: &Coord3D,
) -> PathfindLayerEnum {
    PathfindLayerEnum::from_u32(terrain.get_layer_for_destination(position) as u32)
}

/// Resolve the pathfinder owned by the same Core runtime as this world. Main
/// service worlds deliberately do not synthesize one: their type has no
/// `EngineStores`/`AI` owner, and using whichever pathfinder is process-active
/// would cross worlds.
fn exact_world_pathfinder(
    world: &crate::system::engine_stores::WorldServices,
) -> Option<Arc<std::sync::RwLock<crate::ai::Pathfinder>>> {
    // Legacy GameLogic callers run while their owning logic mutex is held. If
    // that same logic's Core services are the active publication, resolve the
    // pathfinder from the Core owner directly; pointer equality is the proof
    // that this is not a foreign process-active substitution.
    if let Some(core) = crate::system::engine_stores::published_core_for_game_logic() {
        if Arc::as_ptr(core.services()) == world as *const _ {
            if let Some(pathfinder) = core.ai().read().ok().and_then(|ai| ai.pathfinder()) {
                return Some(pathfinder);
            }
        }
    }

    let logic = world.object_registry().owning_logic()?;
    logic.try_lock().ok()?.owned_pathfinder_handle()
}

/// Construction state for a building
/// Matches C++ Object construction status from Object.h
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstructionState {
    /// Not under construction (complete or not started)
    None,
    /// Awaiting dozer to start construction
    /// Matches C++ MODELCONDITION_AWAITING_CONSTRUCTION
    AwaitingConstruction,
    /// Being actively constructed by a dozer
    /// Matches C++ MODELCONDITION_ACTIVELY_BEING_CONSTRUCTED
    ActivelyBeingConstructed,
    /// Partially constructed but dozer left
    /// Matches C++ MODELCONDITION_PARTIALLY_CONSTRUCTED
    PartiallyConstructed,
    /// Construction complete, finalizing
    Complete,
}

/// Foundation placement validator
/// Matches C++ BuildAssistant::isLocationLegalToBuild
pub struct FoundationValidator {
    /// Whether to check terrain restrictions
    check_terrain: bool,
    /// Whether to check clear path
    check_clear_path: bool,
    /// Whether to check object overlap
    check_object_overlap: bool,
    /// Whether overlap checks only block enemies
    overlap_enemy_only: bool,
    /// Whether to ignore stealthed objects during overlap checks
    ignore_stealthed: bool,
    /// Whether to fail without feedback when blocked by stealth
    fail_stealthed_without_feedback: bool,
    /// Whether to check shroud revealed
    check_shroud_revealed: bool,
}

impl FoundationValidator {
    /// Create a new validator with all checks enabled
    /// Matches C++ BuildAssistant flags from DozerAIUpdate.cpp lines 1652-1656
    pub fn new_strict() -> Self {
        Self {
            check_terrain: true,
            check_clear_path: true,
            check_object_overlap: true,
            overlap_enemy_only: false,
            ignore_stealthed: false,
            fail_stealthed_without_feedback: false,
            check_shroud_revealed: true,
        }
    }

    /// Validate a foundation placement through the currently published world.
    ///
    /// This is the compatibility entry retained for GameLogic callers that are
    /// still driven through legacy active-world free functions. Production
    /// GameClient placement uses [`Self::validate_placement_in_world`] so a
    /// receiving world is explicit rather than whichever world is active.
    pub fn validate_placement(
        &self,
        position: &Coord3D,
        template_name: &str,
        angle: f32,
        player_id: ObjectID,
        builder_id: Option<ObjectID>,
    ) -> Result<(), String> {
        let world = crate::system::engine_stores::active_services();
        self.validate_placement_in_world(
            &world,
            position,
            template_name,
            angle,
            player_id,
            builder_id,
        )
    }

    /// Validate a foundation placement against one receiving logic world.
    ///
    /// C++ `BuildAssistant::isLocationLegalToBuild` reads `TheTerrainLogic`,
    /// `TheThingFactory`, `ThePartitionManager`, `ThePlayerList`, and the
    /// partition shroud of its single game instance. Rust keeps those owners
    /// on `WorldServices`; every lookup below uses the supplied world and never
    /// falls back to a foreign active world. Clear-path lookup is exact when
    /// the world belongs to a Core `EngineStores` (the owner that has `TheAI`).
    /// Main `WorldServices` intentionally has no Core AI slot, so a missing
    /// owner pathfinder is the same no-check result as the prior missing
    /// process-active pathfinder, never a foreign-pathfinder substitution.
    pub fn validate_placement_in_world(
        &self,
        world: &crate::system::engine_stores::WorldServices,
        position: &Coord3D,
        template_name: &str,
        angle: f32,
        player_id: ObjectID,
        builder_id: Option<ObjectID>,
    ) -> Result<(), String> {
        // Approximate BuildAssistant::isLocationLegalToBuild with available systems.
        let terrain_guard = world.terrain().try_read().ok();
        let terrain = terrain_guard.as_deref();
        let pathfind_extent = terrain
            .map(placement_maximum_pathfind_extent)
            .unwrap_or_else(placement_empty_terrain_fallback_extent);

        // C++ rejects off-map builds before option-specific shroud, object, or
        // terrain checks. This stays unconditional even for relaxed callers.
        if position.x < pathfind_extent.lo.x
            || position.x > pathfind_extent.hi.x
            || position.y < pathfind_extent.lo.y
            || position.y > pathfind_extent.hi.y
        {
            return Err("Location outside playable area".to_string());
        }

        let template = TheThingFactory::find_template_in(world.common(), template_name);

        if self.check_terrain
            && let Some(terrain) = terrain
        {
            Self::validate_terrain(world, terrain, position, template.as_deref(), angle)?;
        }
        if self.check_shroud_revealed
            && player_id != INVALID_OBJECT_ID
            && (player_id as u32) < MAX_PLAYER_COUNT as u32
        {
            let player_index = player_id as u32;
            let shroud_guard = world
                .shroud()
                .lock()
                .map_err(|_| "Failed to lock shroud manager".to_string())?;
            if shroud_guard.has_shroud_grid() {
                let state = shroud_guard.get_shroud_state(player_index, position);
                if state != ShroudState::Visible {
                    return Err("Location not visible".to_string());
                }
            }
        }
        if self.check_clear_path
            && let Some(id) = builder_id
        {
            Self::validate_builder_path(world, id, position)?;
        }
        if self.check_object_overlap {
            self.validate_overlap(world, position, template.as_deref(), angle, player_id)?;
        }
        if let Some(template) = template.as_deref()
            && template.is_kind_of(KindOf::CannotBuildNearSupplies)
        {
            Self::validate_supply_border(world, position, template, angle)?;
        }
        Ok(())
    }

    fn validate_surface(
        terrain: &crate::terrain::TerrainLogic,
        x: f32,
        y: f32,
    ) -> Result<(), String> {
        if terrain.is_underwater(x, y, None, None) {
            return Err("Location underwater".to_string());
        }

        if terrain.is_cliff_cell(x, y) {
            return Err("Location on cliff".to_string());
        }

        Ok(())
    }

    fn validate_terrain(
        world: &WorldServices,
        terrain: &crate::terrain::TerrainLogic,
        position: &Coord3D,
        template: Option<&dyn crate::common::ThingTemplate>,
        angle: f32,
    ) -> Result<(), String> {
        let extent = placement_maximum_pathfind_extent(terrain);

        // C++ BuildAssistant.cpp:1006-1009: a single
        // getLayerForDestination(worldPos) != LAYER_GROUND test at the
        // click point. The per-sample callback (:472-523) has no layer
        // test, so a footprint edge reaching a bridge stays legal.
        if placement_destination_layer(terrain, position) != PathfindLayerEnum::Ground {
            return Err("Location on bridge".to_string());
        }

        Self::validate_surface(terrain, position.x, position.y)?;
        let Some(template) = template else {
            return Ok(());
        };
        let geom = template.get_template_geometry_info();
        let width = (geom.bounds().max.x - geom.bounds().min.x).abs();
        let depth = (geom.bounds().max.y - geom.bounds().min.y).abs();
        let (half_width, half_depth, is_circular) = match template
            .get_template_geometry_type()
            .unwrap_or(GeometryType::Cylinder)
        {
            GeometryType::Box => (width * 0.5, depth * 0.5, false),
            GeometryType::Sphere | GeometryType::Cylinder => {
                let radius = width.max(depth) * 0.5;
                (radius, radius, true)
            }
        };

        // C++ BuildAssistant.cpp:479-488: the first per-sample test is
        // the terrain tile's restrict-construction flag, resolved
        // through `TheTerrainVisual->getTerrainTile` (texture class
        // name) and `TheTerrainTypes->findTerrain`. A missing tile or
        // unknown type is a null terrain pointer — no restriction.
        let sample_world_defs = world.common().ini.world_defs.read();
        let sample_terrain_types = &sample_world_defs.terrain_types;
        // C++ BuildAssistant.cpp:472-523 checkSampleBuildLocation also
        // rejects pathfind CELL_WATER/CELL_CLIFF/CELL_IMPASSABLE (or a
        // missing cell) at LAYER_GROUND and the
        // m_MinDistFromEdgeOfMapForBuild margin inside the terrain
        // extent. Resolve the world pathfinder once for all samples.
        let sample_pathfinder = exact_world_pathfinder(world);
        let sample_pf_guard = sample_pathfinder.as_ref().and_then(|pf| pf.read().ok());
        let map_region = terrain.get_extent();
        let edge_margin = world
            .common()
            .system
            .runtime_global_data
            .read_arc()
            .economy.min_dist_from_edge_of_map_for_build;

        let sample = |sample_x: f32, sample_y: f32, hi_z: &mut f32, lo_z: &mut f32| {
            if let Some(tile_name) = terrain.terrain_texture_name_at(sample_x, sample_y)
                && let Some(terrain_type) = sample_terrain_types.find_terrain(
                    &game_engine::common::ascii_string::AsciiString::from(tile_name),
                )
                && terrain_type.restrict_construction
            {
                return Err("Location on restricted terrain".to_string());
            }

            Self::validate_surface(terrain, sample_x, sample_y)?;
            if let Some(pf) = sample_pf_guard.as_ref() {
                let cell_pos = Coord3D::new(sample_x, sample_y, 0.0);
                let cell_type = pf.get_cell_type_at_layer(
                    &cell_pos,
                    generals_sim::pathfinding::PathfindLayerEnum::Ground,
                );
                match cell_type {
                    None => {
                        return Err("Location outside pathfinding grid".to_string());
                    }
                    Some(
                        generals_sim::pathfinding::PathfindCellType::Water
                        | generals_sim::pathfinding::PathfindCellType::Cliff
                        | generals_sim::pathfinding::PathfindCellType::Impassable,
                    ) => {
                        return Err("Location on impassable terrain".to_string());
                    }
                    _ => {}
                }
            }
            if edge_margin > 0.0
                && (sample_x < map_region.lo.x + edge_margin
                    || sample_x > map_region.hi.x - edge_margin
                    || sample_y < map_region.lo.y + edge_margin
                    || sample_y > map_region.hi.y - edge_margin)
            {
                return Err("Location too close to map edge".to_string());
            }
            let z = terrain.get_ground_height(sample_x, sample_y, None);
            *hi_z = hi_z.max(z);
            *lo_z = lo_z.min(z);
            Ok(())
        };

        let allowed_variation = world
            .common()
            .system
            .runtime_global_data
            .read_arc()
            .economy.allowed_height_variation_for_building;

        let sample_resolution = MAP_XY_FACTOR;
        for &resolution in &[sample_resolution * 3.0, sample_resolution] {
            let mut hi_z = extent.lo.z;
            let mut lo_z = extent.hi.z;
            let mut y = -half_depth;
            while y < half_depth + resolution {
                if y > half_depth {
                    y = half_depth;
                }
                let mut x = -half_width;
                while x < half_width + resolution {
                    if x > half_width {
                        x = half_width;
                    }

                    if is_circular && (x * x + y * y).sqrt() > half_width {
                        x += resolution;
                        continue;
                    }

                    let cos_angle = angle.p_cos();
                    let sin_angle = angle.p_sin();
                    let sample_x = position.x + x * cos_angle - y * sin_angle;
                    let sample_y = position.y + x * sin_angle + y * cos_angle;
                    sample(sample_x, sample_y, &mut hi_z, &mut lo_z)?;

                    x += resolution;
                }
                y += resolution;
            }

            if hi_z - lo_z > allowed_variation {
                return Err("Location not flat enough".to_string());
            }
        }

        Ok(())
    }

    // BuildAssistant.cpp:975-990. Only mobile builders require a route.
    fn validate_builder_path(
        world: &WorldServices,
        id: ObjectID,
        position: &Coord3D,
    ) -> Result<(), String> {
        let Some(builder) = world.object_registry().get_object(id) else {
            return Ok(());
        };
        let Ok(builder_guard) = builder.read() else {
            return Ok(());
        };
        if builder_guard.is_kind_of(KindOf::Immobile) {
            return Ok(());
        }
        // C++: no AI interface means it can never move there.
        let path_available = builder_guard
            .get_ai()
            .and_then(|ai| ai.lock().ok().map(|g| g.is_quick_path_available(position)))
            .unwrap_or(false);
        if !path_available {
            return Err("No clear path to build location".to_string());
        }

        Ok(())
    }

    fn removable(obj: &crate::object::Object) -> bool {
        obj.is_kind_of(KindOf::Shrubbery)
            || obj.is_kind_of(KindOf::ClearedByBuild)
            || obj.is_effectively_dead()
    }

    fn concealed(obj: &crate::object::Object) -> bool {
        let stealthed = obj.is_stealthed();
        let detected = obj.is_detected();
        let disguised = obj.test_status(ObjectStatusTypes::Disguised);
        stealthed && !detected && !disguised
    }

    fn validate_overlap(
        &self,
        world: &WorldServices,
        position: &Coord3D,
        template: Option<&dyn crate::common::ThingTemplate>,
        angle: f32,
        player_id: ObjectID,
    ) -> Result<(), String> {
        // C++ BuildAssistant::isLocationClearOfObjects (BuildAssistant.cpp:642-756):
        // candidates come from iteratePotentialCollisions — objects whose shapes
        // exactly overlap the template geometry at the placement angle
        // (PartitionFilterWouldCollide, PartitionManager.cpp:5149-5179), including
        // the vertical-overlap precondition inside geomCollidesWithGeom — not
        // centers inside the template bounding circle.
        let build_geom = template.map(|t| t.get_template_geometry_info());
        // C++ iteratePotentialCollisions (PartitionManager.cpp:3605-3627) queries
        // bounding-sphere radius * 1.1 slop, distances measured boundary-to-boundary
        // in 2D so the object's own extent reaches the candidate set.
        let mut radius = 20.0;
        if let Some(geom) = build_geom.as_ref() {
            let sphere_radius = geom.get_bounding_sphere_radius() * 1.1;
            if sphere_radius > 0.0 {
                radius = sphere_radius;
            }
        }
        let radius = radius.max(1.0);

        let Ok(partition) = world.logic_managers().partition.read() else {
            return Ok(());
        };
        let nearby =
            partition.find_objects_in_radius_dc(position, radius, &[], FromBoundingSphere2D);
        if !nearby.is_empty() {
            let builder_player = world.players().read().ok().and_then(|list| {
                list.iter().find_map(|player| {
                    let matches = player
                        .read()
                        .map(|guard| guard.get_player_index() == player_id as Int)
                        .unwrap_or(false);
                    matches.then(|| Arc::clone(player))
                })
            });

            let build_geom_sim = build_geom
                .as_ref()
                .map(|geom| CollisionGeometry::from_engine_geometry(&geom.shape));

            for object_id in nearby {
                let act = world.object_registry().with_object(object_id, |obj_guard| {
                    // PartitionFilterWouldCollide: only exact shape overlap
                    // (xy shape test behind the vertical z gate) can block.
                    // A missing template has no authored geometry at all —
                    // C++ cannot even run isLocationClearOfObjects then — so
                    // the boundary-admitted candidate keeps the pre-exactness
                    // residual and counts as overlapping.
                    let overlaps = match build_geom_sim.as_ref() {
                        Some(build_geom_sim) => {
                            let obj_geom_sim = CollisionGeometry::from_engine_geometry(
                                &obj_guard.get_geometry_info().shape,
                            );
                            let obj_pos = *obj_guard.get_position();
                            let obj_angle = obj_guard.get_orientation();
                            partition.geom_collides_with_geom(
                                position,
                                build_geom_sim,
                                angle,
                                &obj_pos,
                                &obj_geom_sim,
                                obj_angle,
                            )
                        }
                        None => true,
                    };
                    if !overlaps {
                        return None;
                    }

                    // C++: builderObject->getRelationship(them), NEUTRAL
                    // when there is no builder. Own-team objects are ALLIES.
                    let obj_player_id = obj_guard.get_controlling_player_id();
                    let rel = if obj_player_id.map(|id| id as ObjectID) == Some(player_id) {
                        Relationship::Allies
                    } else {
                        match (builder_player.as_ref(), obj_player_id) {
                            (Some(builder_arc), Some(other_id)) => {
                                let other_player = world.players().read().ok().and_then(|list| {
                                    other_id
                                        .try_into()
                                        .ok()
                                        .and_then(|index| list.get_player(index).cloned())
                                });
                                match (builder_arc.read(), other_player) {
                                    (Ok(builder_guard), Some(other_arc)) => {
                                        match other_arc.read() {
                                            Ok(other_guard) => {
                                                builder_guard.get_relationship(&other_guard)
                                            }
                                            Err(_) => Relationship::Neutral,
                                        }
                                    }
                                    _ => Relationship::Neutral,
                                }
                            }
                            _ => Relationship::Neutral,
                        }
                    };

                    // C++ BuildAssistant.cpp:664-679 IGNORE_STEALTHED:
                    // unseen stealthed non-allies are skipped, or block
                    // without feedback under FAIL_STEALTHED_WITHOUT_FEEDBACK.

                    let hidden = self.ignore_stealthed
                        && rel != Relationship::Allies
                        && Self::concealed(obj_guard);
                    if hidden && !self.fail_stealthed_without_feedback {
                        return None;
                    }
                    let block_error =
                        |msg: &str| Some(if hidden { "Location blocked" } else { msg }.to_string());
                    // C++ BuildAssistant.cpp:683-688 (patch 1.01): an allied
                    // unit using an ability or with a busy AI cannot be
                    // scooted out of the way, so it hard-blocks.
                    if rel == Relationship::Allies {
                        let using_ability =
                            obj_guard.test_status(ObjectStatusTypes::IsUsingAbility);
                        let ai_busy = obj_guard
                            .get_ai()
                            .map(|ai| ai.try_lock().map(|guard| guard.is_busy()).unwrap_or(false))
                            .unwrap_or(false);
                        if using_ability || ai_busy {
                            return Some("Location blocked by object".to_string());
                        }
                    }

                    // C++ BuildAssistant.cpp:692-695 + 1331-1358
                    // isRemovableForConstruction: shrubbery, cleared-by-build
                    // and effectively-dead objects are bulldozed at place
                    // time, so they never block.

                    if Self::removable(obj_guard) {
                        return None;
                    }

                    // C++ BuildAssistant.cpp:697-701: mines and inert things
                    // (radiation fields, pings, projectile streams) can be
                    // built on top of.
                    if obj_guard.is_kind_of(KindOf::Mine) || obj_guard.is_kind_of(KindOf::Inert) {
                        return None;
                    }

                    // C++ BuildAssistant.cpp:704-717: immobile objects block
                    // regardless of ownership; NO_ENEMY_OBJECT_OVERLAP only
                    // excuses non-enemy immobile objects.
                    if obj_guard.is_kind_of(KindOf::Immobile) {
                        if self.overlap_enemy_only
                            && builder_player.is_some()
                            && rel != Relationship::Enemies
                        {
                            return None;
                        }
                        return block_error("Location blocked by immobile object");
                    }

                    // C++ BuildAssistant.cpp:719-732: disabled objects cannot
                    // move out of the way, so they block whatever the team.
                    if obj_guard.is_disabled() {
                        return block_error("Location blocked by disabled object");
                    }

                    // C++ BuildAssistant.cpp:734-747: enemies block. Mobile
                    // allied/neutral objects do not — moveObjectsForConstruction
                    // shoves them aside at place time.
                    if builder_player.is_some() && rel == Relationship::Enemies {
                        return block_error("Location blocked by enemy object");
                    }

                    None
                });

                if let Some(Some(msg)) = act {
                    return Err(msg);
                }
            }
        }
        // C++ BuildAssistant.cpp:750-875: second nearby-structure query
        // over expanded bounds and factory exit rectangles, reached only
        // by the NO_OBJECT_OVERLAP flavor — the NO_ENEMY_OBJECT_OVERLAP
        // path returns LBC_OK before it (:746-748).

        if !self.overlap_enemy_only
            && let Some(template) = template
        {
            self.validate_factory_exits(world, &partition, position, template, angle, player_id)?;
        }
        Ok(())
    }

    // BuildAssistant.cpp:773-782,822-828. For an existing box, the original
    // expands the minor radius with the candidate's extra width.
    fn expanded_bounds(
        mut bounds: CollisionGeometry,
        major_extra: f32,
        minor_extra: f32,
    ) -> CollisionGeometry {
        bounds.set_major_radius(bounds.get_major_radius() + major_extra);
        if bounds.get_geom_type() != SimGeomType::Box {
            let size = bounds.get_major_radius() * 2.0;
            CollisionGeometry::new_box(size, size, false).with_z_height(40.0)
        } else {
            bounds.set_minor_radius(bounds.get_minor_radius() + minor_extra);
            bounds
        }
    }

    fn factory_exit_position(
        mut center: Coord3D,
        facing: f32,
        radius: f32,
        width: f32,
    ) -> (bool, Coord3D) {
        if width > 0.0 {
            let offset = radius + width / 2.0;
            center.x += facing.p_cos() * offset;
            center.y += facing.p_sin() * offset;
            (true, center)
        } else {
            (false, center)
        }
    }

    fn validate_factory_exits(
        &self,
        world: &WorldServices,
        partition: &crate::object::collide::partition_manager::PartitionManager,
        position: &Coord3D,
        template: &dyn crate::common::ThingTemplate,
        angle: f32,
        player_id: ObjectID,
    ) -> Result<(), String> {
        let build_geom_sim =
            CollisionGeometry::from_engine_geometry(&template.get_template_geometry_info().shape);
        let mut my_factory_exit_width = template.get_factory_exit_width();
        let mut my_extra_width = template.get_factory_extra_bib_width();

        // C++ BuildAssistant.cpp:762-770: a skirmish-AI player
        // widens the candidate's own bib so it cannot build
        // itself into a corner.
        let placer_is_skirmish_ai = world
            .players()
            .read()
            .ok()
            .map(|list| {
                list.iter().any(|player| {
                    player
                        .read()
                        .map(|guard| {
                            guard.get_player_index() == player_id as Int && guard.is_skirmish_ai()
                        })
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);
        if placer_is_skirmish_ai {
            let minimum = 3.0 * generals_sim::pathfinding::PATHFIND_CELL_SIZE_F;
            if my_extra_width < minimum {
                my_extra_width = minimum;
                my_factory_exit_width -= my_extra_width;
                if my_factory_exit_width < 0.0 {
                    my_factory_exit_width = 0.0;
                }
            }
        }

        let orig_major = build_geom_sim.get_major_radius();
        let my_bounds = Self::expanded_bounds(build_geom_sim, my_extra_width, my_extra_width);
        // C++ BuildAssistant.cpp:783-795: the candidate's own exit
        // rectangle, offset along the placement facing.
        let mut my_geom = build_geom_sim;
        if my_geom.get_geom_type() != SimGeomType::Box {
            my_geom.set_minor_radius(orig_major);
        }
        my_geom.set_major_radius(my_factory_exit_width / 2.0);
        let (check_my_exit, my_exit_pos) =
            Self::factory_exit_position(*position, angle, orig_major, my_factory_exit_width);
        let range = 2.0 * (build_geom_sim.get_major_radius() + build_geom_sim.get_minor_radius());
        let structures =
            partition.find_objects_in_radius_dc(position, range, &[], FromBoundingSphere2D);
        for object_id in structures {
            let exit_block = world.object_registry().with_object(object_id, |obj_guard| {
                if !obj_guard.is_kind_of(KindOf::Structure) {
                    return false;
                }
                // C++ BuildAssistant.cpp:801-812: unseen
                // stealthed non-allies are skipped in this
                // query regardless of FAIL_STEALTHED_WITHOUT_FEEDBACK.
                let obj_player_id = obj_guard.get_controlling_player_id();
                let rel_allies = obj_player_id
                    .map(|id| id as ObjectID == player_id)
                    .unwrap_or(false);

                if self.ignore_stealthed && !rel_allies && Self::concealed(obj_guard) {
                    return false;
                }
                if Self::removable(obj_guard) {
                    return false;
                }
                let them_template = obj_guard.get_template();
                let them_factory_exit_width = them_template.get_factory_exit_width();
                let his_extra_width = them_template.get_factory_extra_bib_width();
                let his_geom_orig =
                    CollisionGeometry::from_engine_geometry(&obj_guard.get_geometry_info().shape);
                let his_orig_major = his_geom_orig.get_major_radius();

                let his_bounds =
                    Self::expanded_bounds(his_geom_orig, his_extra_width, my_extra_width);
                // C++ BuildAssistant.cpp:829-843: the existing
                // structure's exit rectangle along its facing.
                let mut his_geom = his_geom_orig;
                his_geom.set_major_radius(them_factory_exit_width / 2.0);
                if his_geom.get_geom_type() != SimGeomType::Box {
                    his_geom.set_minor_radius(his_orig_major);
                }
                let center = *obj_guard.get_position();
                let them_angle = obj_guard.get_orientation();
                let (check_his_exit, his_exit_pos) = Self::factory_exit_position(
                    center,
                    them_angle,
                    his_orig_major,
                    them_factory_exit_width,
                );
                let them_pos = *obj_guard.get_position();
                // C++ BuildAssistant.cpp:844-848: expanded
                // bounds collision blocks any structure.
                if partition.geom_collides_with_geom(
                    &them_pos,
                    &his_bounds,
                    them_angle,
                    position,
                    &my_bounds,
                    angle,
                ) {
                    return true;
                }
                if !check_my_exit
                    && !check_his_exit
                    && his_extra_width == 0.0
                    && my_extra_width == 0.0
                {
                    return false;
                }
                // C++ BuildAssistant.cpp:856-875: exit
                // rectangle overlap only obstructs against
                // immobile structures.
                if obj_guard.is_kind_of(KindOf::Immobile) {
                    if check_my_exit
                        && partition.geom_collides_with_geom(
                            &them_pos,
                            &his_bounds,
                            them_angle,
                            &my_exit_pos,
                            &my_geom,
                            angle,
                        )
                    {
                        return true;
                    }
                    if check_his_exit
                        && partition.geom_collides_with_geom(
                            &his_exit_pos,
                            &his_geom,
                            them_angle,
                            position,
                            &my_bounds,
                            angle,
                        )
                    {
                        return true;
                    }
                    if check_my_exit
                        && check_his_exit
                        && partition.geom_collides_with_geom(
                            &his_exit_pos,
                            &his_geom,
                            them_angle,
                            &my_exit_pos,
                            &my_geom,
                            angle,
                        )
                    {
                        return true;
                    }
                }
                false
            });
            if exit_block.unwrap_or(false) {
                return Err("Location blocked by structure exit area".to_string());
            }
        }

        Ok(())
    }

    fn validate_supply_border(
        world: &WorldServices,
        position: &Coord3D,
        template: &dyn crate::common::ThingTemplate,
        angle: f32,
    ) -> Result<(), String> {
        // C++ BuildAssistant.cpp:944-968: CANNOT_BUILD_NEAR_SUPPLIES templates
        // collide-test their geometry against the closest supply source's
        // footprint expanded by m_SupplyBuildBorder.
        let border = world
            .common()
            .system
            .runtime_global_data
            .read_arc()
            .economy.supply_build_border;

        if !(border > 0.0) {
            return Ok(());
        }
        let build_geom = template.get_template_geometry_info();
        let range = build_geom.get_bounding_circle_radius() + border * 2.0;

        let Ok(partition) = world.logic_managers().partition.read() else {
            return Ok(());
        };
        let candidates =
            partition.find_objects_in_radius_dc(position, range, &[], FromBoundingSphere2D);
        // C++ getClosestObject: only the closest supply source is tested.
        let mut closest: Option<(f32, ObjectID)> = None;
        for object_id in candidates {
            world.object_registry().with_object(object_id, |obj_guard| {
                if !obj_guard.is_kind_of(KindOf::SupplySource) {
                    return;
                }
                let obj_geom_sim =
                    CollisionGeometry::from_engine_geometry(&obj_guard.get_geometry_info().shape);
                let dist = crate::object::collide::partition_distance::distance_from_position(
                    position,
                    obj_guard.get_position(),
                    &obj_geom_sim,
                    FromBoundingSphere2D,
                );
                if closest.map(|(best, _)| dist < best).unwrap_or(true) {
                    closest = Some((dist, object_id));
                }
            });
        }
        if let Some((_, closest_id)) = closest {
            let too_close = world
                .object_registry()
                .with_object(closest_id, |obj_guard| {
                    let mut expanded_shape = obj_guard.get_geometry_info().shape;
                    expanded_shape.expand_footprint(border);
                    let expanded_sim = CollisionGeometry::from_engine_geometry(&expanded_shape);
                    let build_geom_sim = CollisionGeometry::from_engine_geometry(&build_geom.shape);
                    partition.geom_collides_with_geom(
                        position,
                        &build_geom_sim,
                        angle,
                        obj_guard.get_position(),
                        &expanded_sim,
                        obj_guard.get_orientation(),
                    )
                });
            if too_close.unwrap_or(false) {
                return Err("Location too close to supplies".to_string());
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod foundation_placement_tests {
    use super::*;

    #[test]
    fn existing_box_uses_candidate_margin_on_minor_axis() {
        let original = CollisionGeometry::new_box(18.0, 8.0, false).with_z_height(27.0);
        let bounds = FoundationValidator::expanded_bounds(original, 3.0, 7.0);
        assert_eq!(bounds.get_major_radius(), 12.0);
        assert_eq!(bounds.get_minor_radius(), 11.0);
        assert_eq!(bounds.get_height(), 27.0);

        let circle = CollisionGeometry::new_cylinder(9.0, 27.0, false);
        let bounds = FoundationValidator::expanded_bounds(circle, 3.0, 7.0);
        assert_eq!(bounds.get_geom_type(), SimGeomType::Box);
        assert_eq!(bounds.get_major_radius(), 12.0);
        assert_eq!(bounds.get_minor_radius(), 12.0);
        assert_eq!(bounds.get_height(), 40.0);
    }

    #[test]
    fn exit_offset_follows_facing_and_preserves_height() {
        let origin = Coord3D::new(2.0, 3.0, 4.0);
        let (check, exit) = FoundationValidator::factory_exit_position(origin, 0.0, 8.0, 6.0);
        assert!(check);
        assert_eq!((exit.x, exit.y, exit.z), (13.0, 3.0, 4.0));
        let (check, exit) = FoundationValidator::factory_exit_position(origin, 0.0, 8.0, 0.0);
        assert!(!check);
        assert_eq!((exit.x, exit.y, exit.z), (2.0, 3.0, 4.0));
    }
}

/// Construction progress tracker
/// Tracks construction percent and health restoration
#[derive(Debug, Clone)]
pub struct ConstructionProgress {
    /// Current construction percentage (0.0 to 100.0)
    /// Matches C++ Object::m_constructionPercent
    pub percent_complete: f32,
    /// Current health during construction
    /// Matches C++ BodyModule health during construction
    pub current_health: f32,
    /// Maximum health when complete
    pub max_health: f32,
    /// Frames spent under construction
    /// Matches C++ ProductionEntry::m_framesUnderConstruction line 139
    pub frames_under_construction: u32,
}

impl ConstructionProgress {
    /// Create new construction progress starting at 0%
    /// Matches C++ Object::setConstructionPercent(0.0) from DozerAIUpdate.cpp line 1704
    pub fn new(max_health: f32) -> Self {
        Self {
            percent_complete: 0.0,
            current_health: 1.0, // Start at 1 HP like C++ line 1708
            max_health,
            frames_under_construction: 0,
        }
    }

    /// Update construction by one frame
    /// Matches C++ DozerAIUpdate.cpp lines 515-527
    pub fn update_frame(&mut self, total_build_frames: u32) -> bool {
        self.frames_under_construction += 1;

        // Calculate percent progress this frame
        // C++ line 516: percentProgressThisFrame = 100.0f / framesToBuild;
        let percent_progress_this_frame = 100.0 / (total_build_frames as f32);
        self.percent_complete += percent_progress_this_frame;

        // Calculate health increase this frame
        // C++ lines 520-526: increase health proportionally
        let health_this_frame = self.max_health / (total_build_frames as f32);
        self.current_health = (self.current_health + health_this_frame).min(self.max_health);

        // Check if complete
        // C++ line 536: if( goalObject->getConstructionPercent() >= 100.0f )
        self.percent_complete >= 100.0
    }

    /// Check if construction is complete
    pub fn is_complete(&self) -> bool {
        self.percent_complete >= 100.0
    }

}

/// Dozer construction task
/// Manages a dozer building a structure
#[derive(Debug, Clone)]
pub struct DozerConstructionTask {
    /// Object being constructed
    pub building_id: ObjectID,
    /// Dozer doing the construction
    pub dozer_id: ObjectID,
    /// Construction progress
    pub progress: ConstructionProgress,
    /// Total frames needed to build
    /// Calculated from ThingTemplate::calcTimeToBuild
    pub total_build_frames: u32,
    /// Whether this is a rebuild (free, no cost)
    /// Matches C++ DozerAIUpdate::m_isRebuild line 144
    pub is_rebuild: bool,
    /// Dock point where dozer should stand
    /// Matches C++ DozerAIUpdate dock points lines 1433-1439
    pub dock_point: Option<Coord3D>,
}

impl DozerConstructionTask {
    /// Create a new construction task
    /// Matches C++ DozerAIUpdate::construct lines 1608-1721
    pub fn new(
        building_id: ObjectID,
        dozer_id: ObjectID,
        max_health: f32,
        total_build_frames: u32,
        is_rebuild: bool,
    ) -> Self {
        Self {
            building_id,
            dozer_id,
            progress: ConstructionProgress::new(max_health),
            total_build_frames,
            is_rebuild,
            dock_point: None,
        }
    }

    pub fn update_construction_frame(&mut self) -> bool {
        self.progress.update_frame(self.total_build_frames)
    }

    /// Check if construction is complete
    pub fn is_complete(&self) -> bool {
        self.progress.is_complete()
    }

}

/// Construction manager for tracking all ongoing construction
/// Manages multiple dozers building multiple structures
#[derive(Debug)]
pub struct ConstructionManager {
    /// Active construction tasks
    active_tasks: Vec<DozerConstructionTask>,
    /// Buildings currently under construction (set of IDs)
    buildings_under_construction: HashSet<ObjectID>,
    /// Dozers currently constructing (set of IDs)
    dozers_busy: HashSet<ObjectID>,
}

impl ConstructionManager {
    /// Create a new construction manager
    pub fn new() -> Self {
        Self {
            active_tasks: Vec::new(),
            buildings_under_construction: HashSet::new(),
            dozers_busy: HashSet::new(),
        }
    }

    /// Start a new construction task
    /// Matches C++ DozerAIUpdate::construct lines 1608-1721
    pub fn start_construction(
        &mut self,
        building_id: ObjectID,
        dozer_id: ObjectID,
        max_health: f32,
        total_build_frames: u32,
        is_rebuild: bool,
    ) -> Result<(), String> {
        // Check if building already being constructed
        if self.buildings_under_construction.contains(&building_id) {
            return Err("Building already under construction".to_string());
        }

        // Check if dozer already busy
        if self.dozers_busy.contains(&dozer_id) {
            return Err("Dozer already constructing".to_string());
        }

        // Create task
        let task = DozerConstructionTask::new(
            building_id,
            dozer_id,
            max_health,
            total_build_frames,
            is_rebuild,
        );

        // Track
        self.buildings_under_construction.insert(building_id);
        self.dozers_busy.insert(dozer_id);
        self.active_tasks.push(task);

        Ok(())
    }

    /// Update all construction tasks by one frame
    /// Returns list of completed building IDs
    pub fn update_frame(&mut self) -> Vec<ObjectID> {
        let mut completed_buildings = Vec::new();
        let mut completed_dozers = Vec::new();

        // Update each task
        for task in &mut self.active_tasks {
            if task.update_construction_frame() {
                completed_buildings.push(task.building_id);
                completed_dozers.push(task.dozer_id);
            }
        }

        // Remove completed tasks
        self.active_tasks
            .retain(|task| !completed_buildings.contains(&task.building_id));

        // Update tracking sets
        for building_id in &completed_buildings {
            self.buildings_under_construction.remove(building_id);
        }

        for dozer_id in &completed_dozers {
            self.dozers_busy.remove(dozer_id);
        }

        completed_buildings
    }

    /// Check if a building is under construction
    pub fn is_under_construction(&self, building_id: ObjectID) -> bool {
        self.buildings_under_construction.contains(&building_id)
    }

    /// Get all active construction tasks
    pub fn active_tasks(&self) -> &[DozerConstructionTask] {
        &self.active_tasks
    }
}

impl Default for ConstructionManager {
    fn default() -> Self {
        Self::new()
    }
}
