//! Zero-logic stub `PathfindingSystem` preserving all externally referenced
//! fields and method signatures.

use super::*;
use crate::common::Region3D;
use crate::object::Object;
use crate::path::pathfind_layer_classify::WallFootprint;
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
    pub fn force_map_recalculation(&mut self) {}
    pub fn clean_open_and_closed_lists(&mut self) {}
    pub fn clear_zone_passable_flags(&mut self) {}
    pub fn set_all_zone_passable(&mut self) {}
    pub fn mark_zones_dirty(&mut self) {}
    pub fn set_zone_bridge(&mut self, _cell: GridCoord, _bridge: bool) {}
    pub fn zone_interacts_with_bridge(&self, _cell: GridCoord) -> bool {
        false
    }
    pub(crate) fn expand_cliff_cells_like_cpp(&mut self) {}

    pub fn crc(&self, _crc: &mut game_engine::common::crc::WordCrc) {}
    pub fn set_debug_path(&mut self, _path: Option<PathResult>) {}
    pub fn set_debug_path_position(&mut self, _pos: Coord3D) {}
    pub fn set_ignore_obstacle_id(&mut self, _id: ObjectID) {}
    pub fn ignore_obstacle_id(&self) -> ObjectID {
        INVALID_ID
    }

    pub fn logical_extent(&self) -> (ICoord2D, ICoord2D) {
        (ICoord2D::new(0, 0), ICoord2D::new(0, 0))
    }

    pub fn set_logical_extent(&mut self, _lo: ICoord2D, _hi: ICoord2D) {}

    pub fn queue_path_request(&mut self, _request: PathRequest) -> Result<(), String> {
        Ok(())
    }

    pub(crate) fn pending_path_request_count(&self) -> usize {
        0
    }

    pub fn queue_for_path(&mut self, _object_id: ObjectID) -> bool {
        false
    }

    pub fn process_queue_with_ai(
        &mut self,
        _max_per_frame: usize,
        _do_pathfind: impl FnMut(&mut dyn crate::modules::AIUpdateInterface, &mut PathfindingSystem),
    ) -> usize {
        0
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

    pub(crate) fn find_path_with_observations(
        &mut self,
        _request: PathRequest,
        _downhill_only: Option<bool>,
        _observations: Option<&PathfindObservations>,
    ) -> Result<PathResult, String> {
        Ok(PathResult::none())
    }

    pub(crate) fn find_path_internal_with_observations(
        &mut self,
        _request: PathRequest,
        _downhill_policy: Option<bool>,
        _observations: Option<&PathfindObservations>,
    ) -> Result<PathResult, String> {
        Ok(PathResult::none())
    }

    pub fn find_closest_path(&mut self, _request: PathRequest) -> PathResult {
        PathResult::none()
    }

    pub(crate) fn find_closest_path_with_movement_policy(
        &mut self,
        _request: PathRequest,
        _downhill_only: Option<bool>,
        _aircraft_goal_only: Option<bool>,
    ) -> PathResult {
        PathResult::none()
    }

    pub(crate) fn find_closest_path_with_observations(
        &mut self,
        _request: PathRequest,
        _downhill_only: Option<bool>,
        _aircraft_goal_only: Option<bool>,
        _observations: Option<&PathfindObservations>,
    ) -> Result<PathResult, String> {
        Ok(PathResult::none())
    }

    pub(crate) fn find_ground_approach_path_with_observations(
        &mut self,
        _request: PathRequest,
        _downhill_only: bool,
        _observations: &PathfindObservations,
        _requested_destination: &mut Coord3D,
        _blocked_and_stuck: bool,
    ) -> Result<PathResult, String> {
        Ok(PathResult::none())
    }

    pub fn find_ground_path(
        &mut self,
        _from: Coord3D,
        _to: Coord3D,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _unit_radius: f32,
        _allow_partial: bool,
        _move_allies: bool,
        _ignore_obstacle_id: Option<ObjectID>,
    ) -> PathResult {
        PathResult::none()
    }

    pub fn find_attack_path_range(
        &mut self,
        _from: &Coord3D,
        _victim_pos: &Coord3D,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _unit_radius: f32,
        _attack_range: f32,
        _obj_id: ObjectID,
        _check_los: bool,
    ) -> PathResult {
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

    pub(crate) fn find_safe_path_with_movement_policy(
        &mut self,
        _request: PathRequest,
        _repulsor_pos1: &Coord3D,
        _repulsor_pos2: &Coord3D,
        _repulsor_radius: f32,
        _downhill_only: Option<bool>,
    ) -> PathResult {
        PathResult::none()
    }

    pub(crate) fn find_safe_path_with_observations(
        &mut self,
        _request: PathRequest,
        _repulsor_pos1: &Coord3D,
        _repulsor_pos2: &Coord3D,
        _repulsor_radius: f32,
        _downhill_only: Option<bool>,
        _observations: Option<&PathfindObservations<'_>>,
    ) -> Result<PathResult, String> {
        Ok(PathResult::none())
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

    pub fn get_move_away_from_path_result(
        &mut self,
        _from: &Coord3D,
        _path_to_avoid: &[Coord3D],
        _path_to_avoid2: Option<&[Coord3D]>,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _unit_radius: f32,
        _other_radius: f32,
        _obj_id: ObjectID,
        _is_human: bool,
    ) -> PathResult {
        PathResult::none()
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

    pub fn build_ground_path(
        &mut self,
        _from: &Coord3D,
        _grid_path: &[GridCoord],
        _is_crusher: bool,
        _center: bool,
        _path_diameter: i32,
    ) -> PathResult {
        PathResult::none()
    }

    pub fn build_hierarchical_path(
        &mut self,
        _from: &Coord3D,
        _grid_path: &[GridCoord],
    ) -> PathResult {
        PathResult::none()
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

    pub fn slow_does_path_exist_ex(
        &mut self,
        _start: &Coord3D,
        _end: &Coord3D,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _ignore_obstacle_id: Option<ObjectID>,
        _object_id: ObjectID,
    ) -> bool {
        false
    }

    pub(crate) fn adjust_destination_from_with_observations(
        &self,
        _from: Option<&Coord3D>,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _dest: &mut Coord3D,
        _unit_radius: f32,
        _ignore_obstacle_id: Option<ObjectID>,
        _observations: Option<&PathfindObservations<'_>>,
        _owner: Option<&AdjustmentOwner<'_>>,
    ) -> bool {
        false
    }

    pub fn check_for_movement(&self, _obj_id: ObjectID, _info: &mut CheckMovementInfo) -> bool {
        false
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

    pub(crate) fn adjust_to_possible_destination_with_observations(
        &self,
        _start: &Coord3D,
        _dest: &mut Coord3D,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _unit_radius: f32,
        _observations: Option<&PathfindObservations<'_>>,
        _owner: &AdjustmentOwner<'_>,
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

    pub(crate) fn snap_closest_goal_position_with_owner(
        &self,
        _surfaces: LocomotorSurfaceTypeMask,
        _is_crusher: bool,
        _pos: &mut Coord3D,
        _unit_radius: f32,
        _unit_id: ObjectID,
        _ignore_obstacle_id: Option<ObjectID>,
        _aircraft_goal_only: Option<bool>,
        _source: Option<&Object>,
        _observations: Option<&PathfindObservations<'_>>,
    ) {
    }

    pub fn snap_position(&self, pos: &Coord3D) -> Coord3D {
        *pos
    }

    pub fn snap_position_for_radius(&self, pos: &Coord3D, _unit_radius: f32) -> Coord3D {
        *pos
    }

    pub fn goal_position(&self, _unit_id: ObjectID, _unit_radius: f32, _out: &mut Coord3D) -> bool {
        false
    }

    pub(crate) fn goal_position_for_cell_with_observations(
        &self,
        _cell: ICoord2D,
        _unit_radius: f32,
        _out: &mut Coord3D,
        _observations: Option<&PathfindObservations<'_>>,
    ) -> bool {
        false
    }

    pub fn update_aircraft_goal(
        &mut self,
        _goal_pos: &Coord3D,
        _unit_id: ObjectID,
        _radius: i32,
        _center_in_cell: bool,
    ) {
    }

    pub fn update_goal(
        &mut self,
        _cell: GridCoord,
        _unit_id: ObjectID,
        _layer: PathfindLayerEnum,
        _radius: i32,
        _center_in_cell: bool,
        _interacts_with_bridge_end: bool,
    ) {
    }

    pub fn update_pos(
        &mut self,
        _cell: GridCoord,
        _unit_id: ObjectID,
        _layer: PathfindLayerEnum,
        _radius: i32,
        _center_in_cell: bool,
        _interacts_with_bridge_end: bool,
    ) {
    }

    pub fn remove_pos(
        &mut self,
        _unit_id: ObjectID,
        _radius: i32,
        _center_in_cell: bool,
        _layer: PathfindLayerEnum,
    ) {
    }

    pub fn remove_unit_from_pathfind_map(
        &mut self,
        _unit_id: ObjectID,
        _radius: i32,
        _center_in_cell: bool,
        _layer: PathfindLayerEnum,
    ) {
    }

    pub(crate) fn update_unit_position_after_movement(
        &mut self,
        _object: &Object,
        _previous: &Coord3D,
        _current_cell: &mut ICoord2D,
        _ground_movement: bool,
        _interacts_with_bridge_end: bool,
    ) -> Result<(), String> {
        Ok(())
    }

    pub(crate) fn set_goal_cells(
        &mut self,
        _unit_id: ObjectID,
        _center_cell: ICoord2D,
        _radius: i32,
        _center_in_cell: bool,
        _layer: PathfindLayerEnum,
        _do_ground: bool,
        _do_layer: bool,
    ) {
    }

    pub(crate) fn clear_pos_cells(
        &mut self,
        _unit_id: ObjectID,
        _center_cell: ICoord2D,
        _radius: i32,
        _center_in_cell: bool,
        _layer: PathfindLayerEnum,
        _clear_ground: bool,
        _clear_layer: bool,
    ) {
    }

    pub(crate) fn clear_goal_cells(
        &mut self,
        _unit_id: ObjectID,
        _center_cell: ICoord2D,
        _radius: i32,
        _center_in_cell: bool,
        _layer: PathfindLayerEnum,
        _clear_ground: bool,
        _clear_layer: bool,
    ) {
    }

    pub(crate) fn set_aircraft_goal_cells(
        &mut self,
        _unit_id: ObjectID,
        _center_cell: ICoord2D,
        _radius: i32,
        _center_in_cell: bool,
    ) {
    }

    pub(crate) fn clear_aircraft_goal_cells(
        &mut self,
        _unit_id: ObjectID,
        _center_cell: ICoord2D,
        _radius: i32,
        _center_in_cell: bool,
    ) {
    }

    pub(crate) fn compute_radius_and_center(_unit_radius: f32) -> (i32, bool) {
        (0, true)
    }

    pub fn add_bridge(&mut self, _bounds: (GridCoord, GridCoord)) -> u32 {
        0
    }

    pub fn add_bridge_ex(
        &mut self,
        _bounds: (GridCoord, GridCoord),
        _bridge_object_id: ObjectID,
        _start_cell: GridCoord,
        _end_cell: GridCoord,
    ) -> u32 {
        0
    }

    pub(crate) fn add_terrain_bridge(&mut self, _bridge: &Bridge, _terrain: &TerrainLogic) -> u32 {
        0
    }

    pub(crate) fn classify_terrain_bridges(&mut self, _terrain: &TerrainLogic) {}

    pub fn set_bridge_destroyed(&mut self, _layer_id: u32, _destroyed: bool) {}

    pub(crate) fn set_terrain_bridge_destroyed(
        &mut self,
        _layer_id: u32,
        _destroyed: bool,
        _bridge: &Bridge,
        _terrain: &TerrainLogic,
    ) {
    }

    pub fn find_broken_bridge_layer(&self, _from: &Coord3D, _to: &Coord3D) -> Option<ObjectID> {
        None
    }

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

    pub fn is_unpinched_cliff_at_layer(&self, _pos: &Coord3D, _layer: PathfindLayerEnum) -> bool {
        false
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

    pub(crate) fn client_safe_quick_does_path_exist_ignoring(
        &self,
        _surfaces: LocomotorSurfaceTypeMask,
        _from: &Coord3D,
        _to: &Coord3D,
        _ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        false
    }

    pub(crate) fn client_safe_quick_does_path_exist_with_observations(
        &self,
        _surfaces: LocomotorSurfaceTypeMask,
        _from: &Coord3D,
        _to: &Coord3D,
        _ignore_obstacle_id: Option<ObjectID>,
        _observations: Option<&PathfindObservations<'_>>,
    ) -> bool {
        false
    }

    pub(crate) fn client_safe_quick_does_path_exist_with_terrain(
        &self,
        _surfaces: LocomotorSurfaceTypeMask,
        _from: &Coord3D,
        _to: &Coord3D,
        _ignore_obstacle_id: Option<ObjectID>,
        _terrain: Option<&TerrainLogic>,
    ) -> bool {
        false
    }

    pub fn client_safe_quick_does_path_exist_for_ui(
        &self,
        _surfaces: LocomotorSurfaceTypeMask,
        _from: &Coord3D,
        _to: &Coord3D,
    ) -> bool {
        false
    }

    pub fn is_line_clear_between(&self, _from: &Coord3D, _to: &Coord3D) -> bool {
        false
    }

    pub fn is_line_passable_for_surfaces(
        &self,
        _from: &Coord3D,
        _to: &Coord3D,
        _surfaces: LocomotorSurfaceTypeMask,
        _ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        false
    }

    pub(crate) fn is_line_passable_for_surfaces_with_observations(
        &self,
        _from: &Coord3D,
        _to: &Coord3D,
        _surfaces: LocomotorSurfaceTypeMask,
        _ignore: Option<ObjectID>,
        _observations: Option<&PathfindObservations>,
    ) -> bool {
        false
    }

    pub(crate) fn is_line_passable_on_layer_with_cells(
        &self,
        _from: &Coord3D,
        _to: &Coord3D,
        _surfaces: LocomotorSurfaceTypeMask,
        _layer: PathfindLayerEnum,
        _cells: Option<&HashSet<GridCoord>>,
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

    pub fn is_attack_view_blocked_by_obstacle(
        &self,
        _attacker_id: ObjectID,
        _attacker_pos: &Coord3D,
        _victim_id: Option<ObjectID>,
        _victim_pos: &Coord3D,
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

    pub fn valid_movement_terrain(
        &self,
        _layer: PathfindLayerEnum,
        _surfaces: LocomotorSurfaceTypeMask,
        _pos: &Coord3D,
    ) -> bool {
        false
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

    pub(crate) fn removal_reaches_wall_side_effects(_obj: &Object) -> bool {
        false
    }

    pub fn add_wall_piece(&mut self, _wall_piece_id: ObjectID) {}
    pub fn remove_wall_piece(&mut self, _wall_piece_id: ObjectID) {}

    pub(crate) fn wall_layer_is_allocated(&self) -> bool {
        false
    }

    pub(crate) fn wall_piece_ids(&self) -> &[ObjectID] {
        &self.wall_pieces
    }

    pub(in crate::ai) fn allocate_wall_cells(&mut self, _pieces: &[WallFootprint]) {}
    pub(in crate::ai) fn classify_allocated_wall_cells(&mut self, _pieces: &[WallFootprint]) {}

    pub(crate) fn reclassify_wall_cells_from_footprints(&mut self, _pieces: &[WallFootprint]) {}

    pub fn wall_piece_count(&self) -> usize {
        self.wall_pieces.len()
    }

    pub fn is_point_on_wall(&self, _pos: &Coord3D) -> bool {
        false
    }

    pub fn update_layer_for_object(
        &self,
        desired_layer: PathfindLayerEnum,
        _interacts_with_bridge_layer: bool,
    ) -> PathfindLayerEnum {
        desired_layer
    }

    pub fn get_stored_cell_type_at_layer(
        &self,
        _pos: &Coord3D,
        _layer: PathfindLayerEnum,
    ) -> Option<PathfindCellType> {
        None
    }

    pub fn iterate_cells_along_line_world<F>(
        &self,
        _start_world: &Coord3D,
        _end_world: &Coord3D,
        _layer: PathfindLayerEnum,
        _proc: F,
    ) -> i32
    where
        F: FnMut(Option<GridCoord>, GridCoord, i32, i32) -> i32,
    {
        0
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn set_pos_cells(
        &mut self,
        _unit_id: ObjectID,
        _center_cell: ICoord2D,
        _radius: i32,
        _center_in_cell: bool,
        _layer: PathfindLayerEnum,
        _do_ground: bool,
        _do_layer: bool,
    ) {
    }

    pub(crate) fn get_goal_unit(&self, _coord: GridCoord, _layer: PathfindLayerEnum) -> ObjectID {
        INVALID_ID
    }

    pub(crate) fn pos_unit_at(&self, _cell: GridCoord, _layer: PathfindLayerEnum) -> ObjectID {
        INVALID_ID
    }
}
