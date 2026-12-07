//! TerrainLogic's standalone water effects and its simulation-owned regions.

use super::*;
use generals_sim::terrain::TerrainRegions;
use crate::helpers::TerrainWaterUpdate;
use crate::system::engine_stores::{WorldServices, try_active_services};

impl TerrainLogic {
    pub fn regions(&self) -> &TerrainRegions {
        &self.map.regions
    }

    pub fn regions_mut(&mut self) -> &mut TerrainRegions {
        &mut self.map.regions
    }

    /// Check if point is underwater
    pub fn is_underwater(
        &self,
        x: f32,
        y: f32,
        water_z: Option<&mut f32>,
        terrain_z: Option<&mut f32>,
    ) -> bool {
        let Some(column) = self.map.regions.water_column_at(x, y, self.height_map()) else {
            // TerrainLogic.cpp:2128–2133 still reports an explicitly requested
            // terrain height on dry ground. Predicate-only callers can stop here.
            if let Some(tz) = terrain_z {
                *tz = self.get_ground_height(x, y, None);
            }
            return false;
        };

        if let Some(wz) = water_z {
            *wz = column.surface;
        }

        if let Some(tz) = terrain_z {
            *tz = column.ground;
        }
        column.submerged_height().is_some()
    }

    /// Check if cell is cliff
    pub fn is_cliff_cell(&self, x: f32, y: f32) -> bool {
        self.map.geometry.height_map.is_cliff_cell(x, y)
    }

    /// Terrain type name of the texture class at world position, matching C++
    /// `TheTerrainVisual->getTerrainTile` name resolution
    /// (`WorldHeightMap::getTerrainNameAt`). `None` when the map carries no
    /// BlendTileData or the tile resolves to no texture class — the same
    /// outcome as C++ returning a null `TerrainType`.
    pub fn terrain_texture_name_at(&self, x: f32, y: f32) -> Option<&str> {
        self.map.terrain_texture_name_at(x, y)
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
            let services = try_active_services();
            self.apply_standalone_water_change(change);
            if let Some(services) = services {
                services.deliver_terrain_water(TerrainWaterUpdate::Simulation(
                    self.map.regions.water_grid_state(),
                ));
            }
        }
    }

    pub(super) fn update_dynamic_water(&mut self) {
        let frame = crate::helpers::TheGameLogic::get_frame();
        let services = try_active_services();
        self.update_dynamic_water_with_owner_and_legacy(None, services.as_deref(), true, frame);
    }

    pub(super) fn update_dynamic_water_with_owner(
        &mut self,
        owner_pathfinder: Option<&Arc<RwLock<crate::ai::Pathfinder>>>,
        services: &WorldServices,
        frame: u32,
    ) {
        self.update_dynamic_water_with_owner_and_legacy(
            owner_pathfinder,
            Some(services),
            false,
            frame,
        );
    }

    fn update_dynamic_water_with_owner_and_legacy(
        &mut self,
        owner_pathfinder: Option<&Arc<RwLock<crate::ai::Pathfinder>>>,
        services: Option<&WorldServices>,
        allow_legacy_owner: bool,
        frame: u32,
    ) {
        for index in (0..self.dynamic_water_count()).rev() {
            if let Some((change, terminal)) = self.map.regions.advance_dynamic_water(index, frame) {
                self.apply_standalone_water_change_with_owner(
                    change,
                    owner_pathfinder,
                    allow_legacy_owner,
                );
                if let Some(services) = services {
                    services.deliver_terrain_water(TerrainWaterUpdate::Simulation(
                        self.map.regions.water_grid_state(),
                    ));
                }
                self.map.regions.finish_dynamic_water(index, terminal);
            }
        }
    }

    /// Get water handle at location
    pub fn get_water_handle(&self, x: f32, y: f32) -> Option<&WaterHandle> {
        self.map.regions.get_water_handle(x, y)
    }

    /// Get water handle by name
    pub fn get_water_handle_by_name(&self, name: &AsciiString) -> Option<&WaterHandle> {
        self.map.regions.get_water_handle_by_name(name)
    }

    pub fn mutate_named_water_height(
        &mut self,
        name: &AsciiString,
        height: f32,
        damage: f32,
        force: bool,
    ) -> Option<WaterHeightChange> {
        self.map.regions
            .mutate_named_water_height(name, height, damage, force)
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
        self.map.regions.change_water_height_over_time(
            water_name,
            final_height,
            transition_time_seconds,
            damage_amount,
        )
    }

    pub fn snapshot_dynamic_water_entries(&self) -> Vec<TerrainDynamicWaterSnapshotEntry> {
        self.map.regions.snapshot_dynamic_water_entries()
    }

    pub fn restore_dynamic_water_entries(
        &mut self,
        entries: Vec<TerrainDynamicWaterSnapshotEntry>,
    ) -> Result<(), String> {
        self.map.regions.restore_dynamic_water_entries(entries)
    }

    pub fn dynamic_water_count(&self) -> usize {
        self.map.regions.dynamic_water_count()
    }
}
