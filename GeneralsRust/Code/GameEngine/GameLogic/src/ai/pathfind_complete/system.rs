//! Zero-logic stub `PathfindingSystem` preserving all externally referenced
//! fields and method signatures.

use super::*;
use crate::common::Region3D;
use crate::object::Object;
use crate::terrain::{Bridge, TerrainLogic};

pub struct PathfindingSystem {
    pub(crate) pathfinder: AStarPathfinder,
    pub(crate) bridges: Vec<BridgeLayer>,
    pub(crate) zones: ZoneManager,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) is_map_ready: bool,
    pub(crate) unit_goal_cells: HashMap<ObjectID, ICoord2D>,
    pub(crate) unit_pos_cells: HashMap<ObjectID, ICoord2D>,
    pub(crate) wall_pieces: Vec<ObjectID>,
    pub(crate) wall_extent: Option<crate::common::IRegion2D>,
}

impl std::fmt::Debug for PathfindingSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PathfindingSystem")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bridge_count", &self.bridges.len())
            .finish()
    }
}

impl PathfindingSystem {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            pathfinder: AStarPathfinder::new(width, height),
            bridges: Vec::new(),
            zones: ZoneManager::new(width, height),
            width,
            height,
            is_map_ready: false,
            unit_goal_cells: HashMap::new(),
            unit_pos_cells: HashMap::new(),
            wall_pieces: Vec::new(),
            wall_extent: None,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new(0, 0);
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn is_map_ready(&self) -> bool {
        self.is_map_ready
    }

    pub fn new_map(&mut self) {}
    pub fn new_map_from_classified_cells(&mut self) {}
    pub fn clear_zone_passable_flags(&mut self) {}
    pub fn set_all_zone_passable(&mut self) {}
    pub fn mark_zones_dirty(&mut self) {}
    pub fn set_zone_bridge(&mut self, _cell: GridCoord, _bridge: bool) {}
    pub fn zone_interacts_with_bridge(&self, _cell: GridCoord) -> bool {
        false
    }
    pub fn crc(&self, _crc: &mut game_engine::common::crc::WordCrc) {}
    pub fn set_debug_path_position(&mut self, _pos: Coord3D) {}
    pub fn ignore_obstacle_id(&self) -> ObjectID {
        INVALID_ID
    }

    pub fn logical_extent(&self) -> (ICoord2D, ICoord2D) {
        (ICoord2D::new(0, 0), ICoord2D::new(0, 0))
    }

    pub fn set_logical_extent(&mut self, _lo: ICoord2D, _hi: ICoord2D) {}

    pub fn queue_for_path(&mut self, _object_id: ObjectID) -> bool {
        false
    }

    pub fn process_queue_with_owner(
        &mut self,
        _max_per_frame: usize,
        _extent: Option<Region3D>,
        _do_pathfind: impl FnMut(ObjectID, &mut PathfindingSystem) -> Result<bool, String>,
    ) -> Result<usize, String> {
        Ok(0)
    }

    pub fn find_path(&mut self, _request: PathRequest) -> PathResult {
        PathResult::none()
    }

    pub fn find_closest_path(&mut self, _request: PathRequest) -> PathResult {
        PathResult::none()
    }

    pub fn find_safe_path(
        &mut self,
        _request: PathRequest,
        _repulsor_pos1: &Coord3D,
        _repulsor_pos2: &Coord3D,
        _repulsor_radius: f32,
    ) -> PathResult {
        PathResult::none()
    }

    pub fn patch_path(
        &mut self,
        _from: &Coord3D,
        _original_waypoints: &[Coord3D],
        _original_layers: &[PathfindLayerEnum],
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _unit_radius: f32,
        _blocked: bool,
        _obj_id: ObjectID,
    ) -> PathResult {
        PathResult::none()
    }

    pub fn get_move_away_from_path(
        &mut self,
        _from: &Coord3D,
        _path_to_avoid: &[Coord3D],
        _path_to_avoid2: Option<&[Coord3D]>,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _unit_radius: f32,
        _other_radius: f32,
    ) -> Option<Coord3D> {
        None
    }

    pub fn move_allies(
        &mut self,
        _obj_id: ObjectID,
        _path_waypoints: &[Coord3D],
        _path_layers: &[PathfindLayerEnum],
        _blocked_by_ally: bool,
        _unit_radius: f32,
    ) -> bool {
        false
    }

    pub fn move_allies_away_from_destination(
        &self,
        _obj_id: ObjectID,
        _from: &Coord3D,
        _destination: &Coord3D,
    ) -> Vec<ObjectID> {
        Vec::new()
    }

    pub fn get_aircraft_path(
        &self,
        _from: &Coord3D,
        _to: &Coord3D,
        _check_clips: bool,
        _avoid_object: ObjectID,
    ) -> PathResult {
        PathResult::none()
    }

    pub fn tighten_path(
        &self,
        _from: &mut Coord3D,
        _to: &Coord3D,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _unit_radius: f32,
        _ignore_obstacle_id: Option<ObjectID>,
    ) {
    }

    pub fn check_for_possible(
        &self,
        _is_crusher: bool,
        _from_zone: u16,
        _center: bool,
        _surfaces: LocomotorSurfaceTypeMask,
        _cell_x: i32,
        _cell_y: i32,
        _layer: PathfindLayerEnum,
        _dest: &mut Coord3D,
        _starting_in_obstacle: bool,
        _terrain_height: impl FnOnce(f32, f32, CommonPathfindLayerEnum) -> f32,
    ) -> bool {
        false
    }

    pub fn adjust_target_destination(
        &self,
        _dest: &mut Coord3D,
        _unit_radius: f32,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _ignore_obstacle_id: Option<ObjectID>,
        _in_range: impl Fn(&Coord3D) -> bool,
    ) -> bool {
        false
    }

    pub fn adjust_to_landing_destination_for(
        &self,
        _from: &Coord3D,
        _dest: &mut Coord3D,
        _unit_radius: f32,
        _unit_id: ObjectID,
    ) -> bool {
        false
    }

    pub fn path_destination(
        &self,
        _dest: &mut Coord3D,
        _group_dest: &Coord3D,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _unit_radius: f32,
        _is_human: bool,
    ) -> bool {
        false
    }

    pub fn snap_position(&self, pos: &Coord3D) -> Coord3D {
        *pos
    }

    pub fn goal_position(&self, _unit_id: ObjectID, _unit_radius: f32, _out: &mut Coord3D) -> bool {
        false
    }

    pub fn add_bridge(&mut self, _bounds: (GridCoord, GridCoord)) -> u32 {
        0
    }

    pub(crate) fn add_terrain_bridge(&mut self, _bridge: &Bridge, _terrain: &TerrainLogic) -> u32 {
        0
    }

    pub fn set_bridge_destroyed(&mut self, _layer_id: u32, _destroyed: bool) {}

    pub fn bridge_by_layer_id(&self, _layer_id: u32) -> Option<&BridgeLayer> {
        None
    }

    pub fn set_cell_type(&mut self, _pos: &Coord3D, _cell_type: PathfindCellType) {}

    pub fn get_cell_type(&self, _pos: &Coord3D) -> Option<PathfindCellType> {
        None
    }

    pub fn get_cell_type_at_cell(
        &self,
        _layer: PathfindLayerEnum,
        _cell_x: i32,
        _cell_y: i32,
    ) -> Option<PathfindCellType> {
        None
    }

    pub fn get_cell_type_at_layer(
        &self,
        _pos: &Coord3D,
        _layer: PathfindLayerEnum,
    ) -> Option<PathfindCellType> {
        None
    }

    pub fn set_cell_type_at_layer(
        &mut self,
        _pos: &Coord3D,
        _layer: PathfindLayerEnum,
        _cell_type: PathfindCellType,
    ) {
    }

    pub fn is_cell_obstacle_transparent(&self, _cell: GridCoord) -> bool {
        false
    }

    pub fn get_cell_obstacle_id(&self, _cell: GridCoord) -> Option<ObjectID> {
        None
    }

    pub fn refresh_pinched_for_positions(&mut self, _positions: &[Coord3D]) {}

    pub fn zones_connected_for_surfaces(
        &self,
        _surfaces: LocomotorSurfaceTypeMask,
        _from: &Coord3D,
        _to: &Coord3D,
    ) -> bool {
        false
    }

    pub fn client_safe_quick_does_path_exist(
        &self,
        _surfaces: LocomotorSurfaceTypeMask,
        _from: &Coord3D,
        _to: &Coord3D,
    ) -> bool {
        false
    }

    pub fn is_line_passable_for_surfaces_on_layer(
        &self,
        _from: &Coord3D,
        _to: &Coord3D,
        _surfaces: LocomotorSurfaceTypeMask,
        _layer: PathfindLayerEnum,
        _ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        false
    }

    pub fn is_line_passable_ex(
        &self,
        _from: &Coord3D,
        _to: &Coord3D,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _ignore_obstacle_id: Option<ObjectID>,
        _allow_pinched: bool,
    ) -> bool {
        false
    }

    pub fn segment_intersects_tall_building(
        &self,
        _from: &Coord3D,
        _to: &mut Coord3D,
        _ignore_building: ObjectID,
        _insert1: &mut Coord3D,
        _insert2: &mut Coord3D,
        _insert3: &mut Coord3D,
    ) -> bool {
        false
    }

    pub fn circle_clips_tall_building(
        &self,
        _from: &Coord3D,
        _to: &Coord3D,
        _circle_radius: f32,
        _ignore_building: ObjectID,
        _adjust_to: &mut Coord3D,
    ) -> bool {
        false
    }

    pub fn valid_locomotor_surfaces_for_cell_type(
        _cell_type: PathfindCellType,
    ) -> LocomotorSurfaceTypeMask {
        0
    }

    pub fn valid_movement_position(
        &self,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _pos: &Coord3D,
        _ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        false
    }

    pub fn classify_object_footprint(&mut self, _obj: &Object) -> Result<(), String> {
        Ok(())
    }

    pub fn classify_object_footprint_ex(
        &mut self,
        _obj: &Object,
        _insert: bool,
    ) -> Result<(), String> {
        Ok(())
    }

    pub(in crate::ai) fn refresh_completed_object_footprint(
        &mut self,
        _obj: &Object,
    ) -> Result<(), String> {
        Ok(())
    }

    pub fn add_wall_piece(&mut self, _wall_piece_id: ObjectID) {}
    pub fn remove_wall_piece(&mut self, _wall_piece_id: ObjectID) {}

    pub fn wall_piece_count(&self) -> usize {
        self.wall_pieces.len()
    }

    pub fn is_point_on_wall(&self, _pos: &Coord3D) -> bool {
        false
    }

}
