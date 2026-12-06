//! TerrainLogic's standalone water effects and its simulation-owned regions.

use super::*;
use generals_sim::terrain::TerrainRegions;

impl TerrainLogic {
    pub fn regions(&self) -> &TerrainRegions {
        &self.regions
    }

    pub fn regions_mut(&mut self) -> &mut TerrainRegions {
        &mut self.regions
    }

    /// Check if point is underwater
    pub fn is_underwater(
        &self,
        x: f32,
        y: f32,
        water_z: Option<&mut f32>,
        terrain_z: Option<&mut f32>,
    ) -> bool {
        let Some(w_z) = self.water_height_at_location(x, y) else {
            // TerrainLogic.cpp:2128–2133 still reports an explicitly requested
            // terrain height on dry ground. Predicate-only callers can stop here.
            if let Some(tz) = terrain_z {
                *tz = self.get_ground_height(x, y, None);
            }
            return false;
        };

        if let Some(wz) = water_z {
            *wz = w_z;
        }

        let terrain_height = self.get_ground_height(x, y, None);
        if let Some(tz) = terrain_z {
            *tz = terrain_height;
        }
        terrain_height < w_z
    }

    /// Check if cell is cliff
    pub fn is_cliff_cell(&self, x: f32, y: f32) -> bool {
        self.height_map.is_cliff_cell(x, y)
    }

    /// Get water height
    pub fn get_water_height(&self, water: &WaterHandle) -> f32 {
        water.get_current_height()
    }

    fn apply_water_rise_damage(&self, affected_region: &Region3D, damage_amount: f32) {
        if damage_amount <= 0.0 {
            return;
        }

        let center = Coord3D::new(
            (affected_region.lo.x + affected_region.hi.x) * 0.5,
            (affected_region.lo.y + affected_region.hi.y) * 0.5,
            0.0,
        );
        let width = affected_region.hi.x - affected_region.lo.x;
        let height = affected_region.hi.y - affected_region.lo.y;
        let max_dist = (width * width + height * height).sqrt();

        let Some(partition) = crate::helpers::ThePartitionManager::get() else {
            return;
        };

        for object_id in partition.get_objects_in_range(&center, max_dist) {
            let underwater = OBJECT_REGISTRY.with_object(object_id, |obj_guard| {
                let pos = *obj_guard.get_position();
                self.is_underwater(pos.x, pos.y, None, None)
            });
            if underwater != Some(true) {
                continue;
            }
            let _ = OBJECT_REGISTRY.with_object_mut(object_id, |obj_guard| {
                let mut damage = DamageInfo::with_simple(
                    damage_amount,
                    crate::common::INVALID_ID,
                    DamageType::Water,
                    DeathType::Normal,
                );
                let _ = obj_guard.attempt_damage(&mut damage);
            });
        }
    }

    fn request_pathfind_recalculation(&self) {
        let ai_store = the_ai();
        let pathfinder = ai_store
            .read()
            .ok()
            .and_then(|ai_guard| ai_guard.pathfinder());
        self.rebuild_pathfinder(pathfinder.as_ref());
    }

    fn rebuild_pathfinder(&self, pathfinder: Option<&Arc<RwLock<crate::ai::Pathfinder>>>) {
        let Some(pathfinder) = pathfinder else {
            return;
        };
        let mut pathfinder_guard = match pathfinder.write() {
            Ok(guard) => guard,
            Err(_) => return,
        };
        pathfinder_guard.rebuild_from_terrain(self);
    }

    fn apply_standalone_water_change(&self, change: WaterHeightChange) {
        self.apply_standalone_water_change_with_owner(change, None, true);
    }

    fn apply_standalone_water_change_with_owner(
        &self,
        change: WaterHeightChange,
        owner_pathfinder: Option<&Arc<RwLock<crate::ai::Pathfinder>>>,
        allow_legacy_owner: bool,
    ) {
        if change.reclassify {
            if allow_legacy_owner {
                self.request_pathfind_recalculation();
            } else {
                self.rebuild_pathfinder(owner_pathfinder);
            }
        }
        self.apply_water_rise_damage(&change.affected_region, change.damage_amount);
        crate::terrain_water::publish_water_grid(self.regions.water_grid_state());
    }

    /// Set water height
    pub fn set_water_height(
        &mut self,
        water_name: &AsciiString,
        height: f32,
        damage_amount: f32,
        force_pathfind_update: bool,
    ) {
        if let Some(change) =
            self.mutate_named_water_height(water_name, height, damage_amount, force_pathfind_update)
        {
            self.apply_standalone_water_change(change);
        }
    }

    pub(super) fn update_dynamic_water(&mut self) {
        let frame = crate::helpers::TheGameLogic::get_frame();
        self.update_dynamic_water_with_owner_and_legacy(None, true, frame);
    }

    pub(super) fn update_dynamic_water_with_owner(
        &mut self,
        owner_pathfinder: Option<&Arc<RwLock<crate::ai::Pathfinder>>>,
        frame: u32,
    ) {
        self.update_dynamic_water_with_owner_and_legacy(owner_pathfinder, false, frame);
    }

    fn update_dynamic_water_with_owner_and_legacy(
        &mut self,
        owner_pathfinder: Option<&Arc<RwLock<crate::ai::Pathfinder>>>,
        allow_legacy_owner: bool,
        frame: u32,
    ) {
        for index in (0..self.dynamic_water_count()).rev() {
            if let Some((change, terminal)) = self.regions.advance_dynamic_water(index, frame) {
                self.apply_standalone_water_change_with_owner(
                    change,
                    owner_pathfinder,
                    allow_legacy_owner,
                );
                self.regions.finish_dynamic_water(index, terminal);
            }
        }
    }

    /// Sample the authoritative logical water height in one search.
    pub fn water_height_at_location(&self, x: f32, y: f32) -> Option<f32> {
        self.regions.water_height_at_location(x, y)
    }

    /// Get water handle at location
    pub fn get_water_handle(&self, x: f32, y: f32) -> Option<&WaterHandle> {
        self.regions.get_water_handle(x, y)
    }

    /// The W3D wake uses the receiving polygon table and the rendered water grid.
    /// It needs the selected surface height, without a ground height lookup.
    pub fn water_surface_height_with_visual_grid(
        &self,
        x: f32,
        y: f32,
        visual_grid_height: impl FnOnce() -> Option<f32>,
    ) -> Option<f32> {
        self.regions
            .water_surface_height_with_visual_grid(x, y, visual_grid_height)
    }

    /// Get water handle by name
    pub fn get_water_handle_by_name(&self, name: &AsciiString) -> Option<&WaterHandle> {
        self.regions.get_water_handle_by_name(name)
    }

    pub fn mutate_named_water_height(
        &mut self,
        name: &AsciiString,
        height: f32,
        damage: f32,
        force: bool,
    ) -> Option<WaterHeightChange> {
        self.regions
            .mutate_named_water_height(name, height, damage, force)
    }

    pub fn water_grid_state(&self) -> &generals_sim::terrain::WaterGridState {
        self.regions.water_grid_state()
    }

    pub fn water_grid_state_mut(&mut self) -> &mut generals_sim::terrain::WaterGridState {
        self.regions.water_grid_state_mut()
    }

    pub fn restore_water_grid_state(&mut self, state: generals_sim::terrain::WaterGridState) {
        self.regions.restore_water_grid_state(state)
    }

    /// Schedule the original float accumulator; even a zero duration completes
    /// on the next terrain phase, never inside the requesting script action.
    pub fn change_water_height_over_time(
        &mut self,
        water_name: &AsciiString,
        final_height: f32,
        transition_time_seconds: f32,
        damage_amount: f32,
    ) {
        self.regions.change_water_height_over_time(
            water_name,
            final_height,
            transition_time_seconds,
            damage_amount,
        )
    }

    pub fn snapshot_dynamic_water_entries(&self) -> Vec<TerrainDynamicWaterSnapshotEntry> {
        self.regions.snapshot_dynamic_water_entries()
    }

    pub fn restore_dynamic_water_entries(
        &mut self,
        entries: Vec<TerrainDynamicWaterSnapshotEntry>,
    ) -> Result<(), String> {
        self.regions.restore_dynamic_water_entries(entries)
    }

    pub fn dynamic_water_count(&self) -> usize {
        self.regions.dynamic_water_count()
    }
}
