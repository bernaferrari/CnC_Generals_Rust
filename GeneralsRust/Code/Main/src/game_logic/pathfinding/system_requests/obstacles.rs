//! Structure footprints, live wall pieces and classification.
use super::*;

impl PathfindingSystem {
    /// Rebuild structure static obstacles from live objects (map load / bulk sync).
    /// Does not clear terrain slope blocks — only ORs structure footprints.
    /// C++ `addObjectToPathfindMap` includes scaffolds (DozerAIUpdate.cpp:1698-1699).
    pub fn apply_structure_static_blocks(
        &mut self,
        objects: HostObjectRead<'_>,
        wall_height: f32,
        ground_source: &PathfindingGround<'_>,
    ) {
        let mut lo = GridPos::new(i32::MAX, i32::MAX);
        let mut hi = GridPos::new(i32::MIN, i32::MIN);
        let mut did = false;
        for obj in objects.registered_values() {
            let rubble = PathfindingGrid::object_is_pathfind_rubble(obj);
            let blast_crater = obj.is_kind_of(KindOf::BlastCrater);
            // C++ classifyObjectFootprint(!insert) returns for BLAST_CRATER.
            if !obj.is_alive() && !rubble && !blast_crater {
                continue;
            }
            // Enhanced: a ruin is open ground.
            if rubble && self.grid.courtesy && obj.is_kind_of(KindOf::Structure) && !obj.is_kind_of(KindOf::Bridge) && !blast_crater {
                continue;
            }
            if rubble && obj.is_kind_of(KindOf::Structure) && !blast_crater {
                if let Some((a, b)) = self
                    .grid
                    .classify_object_footprint(obj, true, ground_source)
                {
                    PathfindingGrid::expand_stamp_bounds(&mut lo, &mut hi, a);
                    PathfindingGrid::expand_stamp_bounds(&mut lo, &mut hi, b);
                    did = true;
                }
                continue;
            }
            if !obj.is_alive() && !blast_crater {
                continue;
            }
            if let Some((a, b)) = self
                .grid
                .classify_object_footprint(obj, false, ground_source)
            {
                PathfindingGrid::expand_stamp_bounds(&mut lo, &mut hi, a);
                PathfindingGrid::expand_stamp_bounds(&mut lo, &mut hi, b);
                did = true;
            }
        }
        self.grid
            .restamp_permanent_blast_craters(&mut lo, &mut hi, &mut did);
        if did {
            self.grid.refresh_pinched_bounds(lo, hi);
        }
        // C++ newMap/classifyMap: calculateZones now, clearing any pending recalculation.
        self.grid.rebuild_path_zones();
        self.path_schedule.clear_zone_deadline();
        self.sync_wall_pieces_from_objects(objects, wall_height);
    }

    /// Player.cpp1653 removes the old scaffold footprint before re-admission.
    pub(crate) fn refresh_completed_structure_footprint(
        &mut self,
        object: &Object,
        ground_source: &PathfindingGround<'_>,
    ) {
        self.unclassify_and_pinch_object(object, ground_source);
        self.classify_and_pinch_object(object, ground_source);
    }

    pub(in crate::game_logic) fn unclassify_and_pinch_object(
        &mut self,
        object: &Object,
        ground_source: &PathfindingGround<'_>,
    ) {
        if let Some((lo, hi)) = self.grid.classify_object_footprint_change(
            object,
            false,
            ground_source,
            false,
        ) {
            self.grid.refresh_pinched_bounds(lo, hi);
            self.mark_zones_dirty();
        }
    }

    /// Incremental leftover classify + pinch for one live structure (dozer place).
    pub fn classify_and_pinch_object(
        &mut self,
        obj: &Object,
        ground_source: &PathfindingGround<'_>,
    ) {
        if let Some((lo, hi)) = self.grid.classify_object_footprint(
            obj,
            PathfindingGrid::object_is_pathfind_rubble(obj),
            ground_source,
        ) {
            self.grid.refresh_pinched_bounds(lo, hi);
            // C++ internal_classifyObjectFootprint: markZonesDirty; existing
            // cells keep their zone until processPathfindQueue recalculates.
            self.mark_zones_dirty();
        }
    }

    /// C++ `Pathfinder::createAWallFromMyFootprint` — trains are mobile vehicles.
    pub fn create_wall_from_object(&mut self, obj: &Object) {
        if self.grid.create_wall_from_object(obj).is_some() {
            self.mark_zones_dirty();
        }
    }

    /// C++ `Pathfinder::removeWallFromMyFootprint`.
    pub fn remove_wall_from_object(&mut self, obj: &Object) {
        if self.grid.remove_wall_from_object(obj).is_some() {
            self.mark_zones_dirty();
        }
    }

    /// C++ `Pathfinder::addWallPiece` from a live host object.
    pub fn add_wall_piece_from_object(&mut self, obj: &Object, wall_height: f32) {
        // CPP wall elevation is the admitted AIData value, including zero;
        // the object's geometry controls its footprint, not this layer height.
        if self.grid.wall_height <= 0.0 {
            self.grid.wall_height = wall_height;
        }
        let piece = Self::live_wall_piece(obj);
        self.grid.add_wall_piece(
            piece.id,
            obj.get_position(),
            piece.orientation,
            piece.major,
            piece.minor,
        );
    }

    fn live_wall_piece(obj: &Object) -> HostWallPiece {
        let geom = obj.geometry_info();
        let major = if geom.authored && geom.major_radius > 0.0 {
            geom.major_radius
        } else {
            obj.display.selection_radius.max(1.0)
        };
        let minor = if geom.authored {
            if matches!(geom.geom_type, crate::game_logic::HostGeometryType::Sphere) {
                major
            } else {
                geom.minor_radius.max(0.1)
            }
        } else {
            major
        };
        HostWallPiece::new(obj.id.0, obj.get_position(), obj.get_orientation(), major, minor)
    }

    pub fn remove_wall_piece(&mut self, id: ObjectId) {
        self.grid.remove_wall_piece(id.0);
    }

    pub(crate) fn unregister_wall_piece(&mut self, id: ObjectId) {
        self.grid.unregister_wall_piece(id.0);
    }

    pub(crate) fn retire_detached_wall_piece(&mut self, object: &Object) {
        if !object.is_kind_of(KindOf::WalkOnTopOfWall) {
            return;
        }
        // The destructor cannot look up this ID. Ignore all remaining
        // registrations for the retired ID, even in older queued saves.
        self.grid.wall_pieces.retain(|piece| piece.id != object.id.0);
        if Self::participates_in_wall_footprint_removal(object) && self.grid.wall_cells.bounds().is_some() {
            self.reclassify_wall_after_footprint_removal();
        }
    }

    fn participates_in_wall_footprint_removal(object: &Object) -> bool {
        let fence = object.thing().template.geometry.fence_width > 0.0
            && !object.is_kind_of(KindOf::DefensiveWall);
        object.is_kind_of(KindOf::WalkOnTopOfWall)
            && !fence
            && !object.is_kind_of(KindOf::Mine)
            && !object.is_kind_of(KindOf::Projectile)
            && !object.is_kind_of(KindOf::BridgeTower)
            && !object.is_kind_of(KindOf::BlastCrater)
    }

    /// C++ AIPathfind.cpp:4126 removes membership before falling damage.
    /// The live object remains addressable until the Player callback returns.
    pub(crate) fn begin_live_wall_footprint_removal(&mut self, wall: &Object) -> bool {
        if self.grid.wall_cells.bounds().is_none() || !Self::participates_in_wall_footprint_removal(wall) {
            return false;
        }
        self.grid.wall_pieces.retain(|piece| piece.id != wall.id.0);
        true
    }

    pub(crate) fn live_wall_footprint_contains(wall: &Object, position: Vec3) -> bool {
        PathfindingGrid::wall_piece_contains(&Self::live_wall_piece(wall), position.x, position.z)
    }

    pub(crate) fn reclassify_wall_after_footprint_removal(&mut self) {
        self.grid.classify_wall_layer();
    }

    pub fn is_point_on_wall(&self, pos: Vec3) -> bool {
        self.grid.is_point_on_wall(pos)
    }

    pub fn set_wall_height(&mut self, h: f32) {
        self.grid.set_wall_height(h);
    }

    pub fn wall_height(&self) -> f32 {
        self.grid.wall_height()
    }

    /// Rebuild wall pieces from live `WALK_ON_TOP_OF_WALL` objects.
    pub fn sync_wall_pieces_from_objects(&mut self, objects: HostObjectRead<'_>, wall_height: f32) {
        if self.grid.wall_cells.bounds().is_some() {
            self.crate_astar = None;
        }
        self.grid.wall_pieces.clear();
        self.grid.wall_cells.clear();
        for obj in objects.registered_values() {
            if obj.is_alive() && obj.is_kind_of(KindOf::WalkOnTopOfWall) {
                self.add_wall_piece_from_object(obj, wall_height);
            }
        }
        if !self.grid.wall_map_initialized {
            self.grid.allocate_and_classify_wall_layer();
            self.grid.wall_map_initialized = true;
        } else {
            self.grid.classify_wall_layer();
        }
        if self.grid.wall_pieces.is_empty() {
            self.grid.terrain_gen = self.grid.terrain_gen.wrapping_add(1);
        }
    }
}
