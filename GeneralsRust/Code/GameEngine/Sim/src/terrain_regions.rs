//! A receiving map's ordered trigger regions and logical water continuations.

use crate::terrain_height_map::TerrainHeightMap;
use crate::terrain_water::{
    WaterGridSettings, WaterGridState, WaterSurface, select_water_surface, water_grid_setting_index,
};
use crate::water_transitions::{
    WATER_GRID_NAME_CPP, WaterTransition, WaterTransitions, is_grid_water_name,
};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_game_data::GlobalData;
use game_engine::polygon_trigger::{PolygonTrigger, PolygonTriggerList, PolygonWaterElevations};
use generals_game_domain::primitives::{Coord3D, ICoord3D, Int, Region3D};
use std::collections::HashMap;
use std::sync::Arc;

/// Water handle for dynamic water management
#[derive(Debug, Clone)]
pub struct WaterHandle {
    name: AsciiString,
    current_height: f32,
    bounds: Region3D,
}

impl WaterHandle {
    pub fn new(name: AsciiString, height: f32, bounds: Region3D) -> Self {
        Self {
            name,
            current_height: height,
            bounds,
        }
    }

    pub fn get_name(&self) -> &AsciiString {
        &self.name
    }

    pub fn get_current_height(&self) -> f32 {
        self.current_height
    }

    fn set_height(&mut self, height: f32) {
        self.current_height = height;
    }

    pub fn get_bounds(&self) -> &Region3D {
        &self.bounds
    }
}

/// Positional save data for the receiving timed water transitions.
pub type TerrainDynamicWaterSnapshotEntry = WaterTransition<AsciiString>;

/// Effects of one completed in-place water-height mutation.
#[derive(Debug, Clone, Copy)]
pub struct WaterHeightChange {
    pub affected_region: Region3D,
    pub reclassify: bool,
    pub damage_amount: f32,
}

/// Ground and the selected logical water surface at one position.
#[derive(Debug, Clone, Copy)]
pub struct WaterColumn {
    pub ground: f32,
    pub surface: f32,
}

impl WaterColumn {
    pub fn submerged_height(self) -> Option<f32> {
        (self.ground < self.surface).then_some(self.surface)
    }
}

/// The trigger list owns lookup order. Its water handles are indexed by trigger ID.
pub struct TerrainRegions {
    trigger_areas: Arc<PolygonTriggerList>,
    water_handles_by_trigger_id: Arc<HashMap<Int, WaterHandle>>,
    grid_water_handle: WaterHandle,
    water_grid: WaterGridState,
    /// The map requests grid water when it admits WaveGuide1. A usable grid
    /// also needs matching definitions, so its enabled state is separate.
    grid_requested: bool,
    water_to_update: WaterTransitions<AsciiString>,
    /// Monotonic revision bumped whenever water triggers or water heights change.
    /// Allows simulation passes to skip re-testing stationary objects against
    /// water polygons when neither the object nor water moved.
    water_revision: u64,
}

impl Default for TerrainRegions {
    fn default() -> Self {
        Self {
            trigger_areas: PolygonTriggerList::new().into(),
            water_handles_by_trigger_id: Arc::default(),
            grid_water_handle: WaterHandle::new(
                WATER_GRID_NAME_CPP.into(),
                0.0,
                Region3D::default(),
            ),
            water_grid: WaterGridState::default(),
            grid_requested: false,
            water_to_update: WaterTransitions::default(),
            water_revision: 1,
        }
    }
}

impl TerrainRegions {
    #[inline]
    pub fn water_revision(&self) -> u64 {
        self.water_revision
    }

    #[inline]
    fn bump_water_revision(&mut self) {
        self.water_revision = self.water_revision.wrapping_add(1).max(1);
    }

    pub fn clear_triggers(&mut self) {
        self.triggers_mut().clear();
        self.water_handles_by_trigger_id = Arc::default();
        self.bump_water_revision();
    }

    pub fn replace_triggers(&mut self, triggers: impl IntoIterator<Item = PolygonTrigger>) {
        self.clear_triggers();
        for trigger in triggers {
            self.add_trigger(trigger);
        }
    }

    pub fn add_trigger(&mut self, trigger: PolygonTrigger) {
        Self::cache_polygon_water_handle(
            &trigger,
            self.grid_water_handle.get_current_height(),
            Arc::make_mut(&mut self.water_handles_by_trigger_id),
        );
        self.triggers_mut().add(trigger);
        self.bump_water_revision();
    }

    pub fn triggers(&self) -> &PolygonTriggerList {
        &self.trigger_areas
    }

    pub fn triggers_mut(&mut self) -> &mut PolygonTriggerList {
        Arc::make_mut(&mut self.trigger_areas)
    }

    pub fn reset(&mut self) {
        self.clear_triggers();
        self.water_to_update.clear();
        self.grid_requested = false;
        self.water_grid = WaterGridState::default();
    }

    /// Apply a receiving map's explicit definitions. Visual delivery is separate.
    pub fn configure_map_grid(
        &mut self,
        enable: bool,
        map_name: &str,
        definitions: Option<&GlobalData>,
    ) -> bool {
        self.grid_requested = enable;
        if !enable {
            self.water_grid.enabled = false;
            return true;
        }
        let Some(global) = definitions else {
            return false;
        };
        let map_name = map_name.trim();
        if map_name.is_empty() {
            return false;
        }
        let Some(i) = water_grid_setting_index(map_name, &global.water.vertex_water_available_maps)
        else {
            log::error!(
                "!!!!!! Deformable water won't work because there was no group of vertex water data defined in GameData.INI for this map name '{}' !!!!!! (C. Day)",
                map_name
            );
            return false;
        };

        self.water_grid.apply_settings(WaterGridSettings {
            height_clamps: (
                global.water.vertex_water_height_clamp_low[i],
                global.water.vertex_water_height_clamp_hi[i],
            ),
            position: Coord3D::new(
                global.water.vertex_water_x_position[i],
                global.water.vertex_water_y_position[i],
                global.water.vertex_water_z_position[i],
            ),
            angle: global.water.vertex_water_angle[i],
            resolution: (
                global.water.vertex_water_x_grid_cells[i] as f32,
                global.water.vertex_water_y_grid_cells[i] as f32,
                global.water.vertex_water_grid_size[i],
            ),
            attenuation: (
                global.water.vertex_water_attenuation_a[i],
                global.water.vertex_water_attenuation_b[i],
                global.water.vertex_water_attenuation_c[i],
                global.water.vertex_water_attenuation_range[i],
            ),
        });
        true
    }

    pub fn grid_requested(&self) -> bool {
        self.grid_requested
    }

    pub fn admit_grid_handle(&mut self, height: Option<f32>, bounds: Region3D) {
        let height = height.unwrap_or(self.grid_water_handle.get_current_height());
        self.grid_water_handle = WaterHandle::new(WATER_GRID_NAME_CPP.into(), height, bounds);
    }

    fn cache_polygon_water_handle(
        trigger: &PolygonTrigger,
        fallback_height: f32,
        handles: &mut HashMap<Int, WaterHandle>,
    ) {
        if trigger.is_water_area() {
            handles.entry(trigger.get_id()).or_insert_with(|| {
                let height = trigger
                    .get_point(0)
                    .map_or(fallback_height, |point| point.z as f32);
                WaterHandle::new(
                    trigger.get_trigger_name().clone(),
                    height,
                    Self::water_bounds_from_trigger(trigger, height),
                )
            });
        }
    }

    fn rebuild_polygon_water_handles(&mut self) {
        let mut handles = HashMap::new();
        let fallback = self.grid_water_handle.get_current_height();
        for trigger in self.trigger_areas.get_triggers() {
            Self::cache_polygon_water_handle(trigger, fallback, &mut handles);
        }
        self.water_handles_by_trigger_id = Arc::new(handles);
    }

    /// Sample the authoritative logical water height in one search.
    pub fn water_height_at_location(&self, x: f32, y: f32) -> Option<f32> {
        logical_height_at(
            &self.trigger_areas,
            &self.water_handles_by_trigger_id,
            Some(&self.water_grid),
            x,
            y,
        )
    }

    /// Share the ordered polygons and their handles until the next edit.
    /// Only the enabled grid's height inputs belong to a logical observation.
    pub fn observe_water(&self) -> WaterObservation {
        let grid = &self.water_grid;
        WaterObservation {
            polygons: self.water_polygons(),
            handles: Arc::clone(&self.water_handles_by_trigger_id),
            grid: grid.enabled.then(|| {
                Arc::new(WaterGridState {
                    enabled: true,
                    transform: grid.transform,
                    resolution: grid.resolution,
                    height_deltas: grid.height_deltas.clone(),
                    ..Default::default()
                })
            }),
        }
    }

    /// Observe the selected water and exact receiving ground under one borrow.
    pub fn water_column_at(
        &self,
        x: f32,
        y: f32,
        height_map: &TerrainHeightMap,
    ) -> Option<WaterColumn> {
        let surface = self.water_height_at_location(x, y)?;
        Some(WaterColumn {
            ground: height_map.get_ground_height(x, y, None),
            surface,
        })
    }

    pub fn underwater_height_at(
        &self,
        x: f32,
        y: f32,
        height_map: &TerrainHeightMap,
    ) -> Option<f32> {
        self.water_column_at(x, y, height_map)?.submerged_height()
    }

    /// Get water handle at location
    pub fn get_water_handle(&self, x: f32, y: f32) -> Option<&WaterHandle> {
        match select_at(&self.trigger_areas, x, y, || self.water_grid.height_at(x, y))? {
            WaterSurface::Grid(_) => Some(&self.grid_water_handle),
            WaterSurface::Polygon { trigger_id, .. } => {
                self.water_handles_by_trigger_id.get(&trigger_id)
            }
        }
    }

    pub fn water_polygons(&self) -> WaterPolygons {
        WaterPolygons(self.trigger_areas.clone())
    }

    /// The W3D wake uses the receiving polygon table and the rendered water grid.
    /// It needs the selected surface height, without a ground height lookup.
    pub fn water_surface_height_with_visual_grid(
        &self,
        x: f32,
        y: f32,
        visual_grid_height: impl FnOnce() -> Option<f32>,
    ) -> Option<f32> {
        self.water_polygons().water_surface_height_with_visual_grid(x, y, visual_grid_height)
    }

    /// Get water handle by name
    pub fn get_water_handle_by_name(&self, name: &AsciiString) -> Option<&WaterHandle> {
        if is_grid_water_name(name.as_str()) {
            return Some(&self.grid_water_handle);
        }

        let trigger_id = self.resolve_water_trigger_id(name);
        if trigger_id >= 0 {
            return self.water_handles_by_trigger_id.get(&trigger_id);
        }

        None
    }

    fn water_bounds_from_trigger(trigger: &PolygonTrigger, height: f32) -> Region3D {
        let bounds = trigger.get_bounds();
        Region3D::new(
            Coord3D::new(bounds.lo.x as f32, bounds.lo.y as f32, height),
            Coord3D::new(bounds.hi.x as f32, bounds.hi.y as f32, height),
        )
    }

    fn resolve_water_height_for_entry(
        &self,
        trigger_id: Int,
        water_name: &AsciiString,
    ) -> Option<f32> {
        if is_grid_water_name(water_name.as_str()) {
            return Some(self.grid_water_handle.get_current_height());
        }

        if trigger_id >= 0 {
            if let Some(handle) = self.water_handles_by_trigger_id.get(&trigger_id) {
                return Some(handle.get_current_height());
            }
            if let Some(trigger) = self.trigger_areas.get_by_id(trigger_id)
                && trigger.is_water_area()
                && let Some(point) = trigger.get_point(0)
            {
                return Some(point.z as f32);
            }
        }

        None
    }

    fn update_polygon_water_height_by_id(
        &mut self,
        trigger_id: Int,
        height: f32,
    ) -> Option<(AsciiString, Region3D)> {
        let trigger = self.triggers_mut().get_by_id_mut(trigger_id)?;
        if !trigger.is_water_area() {
            return None;
        }

        let point_count = trigger.get_num_points();
        for idx in 0..point_count {
            if let Some(mut point) = trigger.get_point(idx).cloned() {
                point.z = height as Int;
                trigger.set_point(point, idx);
            }
        }

        let trigger_name = trigger.get_trigger_name().clone();
        let bounds = Self::water_bounds_from_trigger(trigger, height);
        Some((trigger_name, bounds))
    }

    fn update_polygon_water_height_by_name(
        &mut self,
        water_name: &AsciiString,
        height: f32,
    ) -> Option<(Int, AsciiString, Region3D)> {
        let trigger = self.triggers_mut().get_by_name_mut(water_name.as_str())?;
        if !trigger.is_water_area() {
            return None;
        }
        let trigger_id = trigger.get_id();

        let point_count = trigger.get_num_points();
        for idx in 0..point_count {
            if let Some(mut point) = trigger.get_point(idx).cloned() {
                point.z = height as Int;
                trigger.set_point(point, idx);
            }
        }

        let trigger_name = trigger.get_trigger_name().clone();
        let bounds = Self::water_bounds_from_trigger(trigger, height);
        Some((trigger_id, trigger_name, bounds))
    }

    fn sync_water_handle_for_trigger(
        &mut self,
        trigger_id: Int,
        trigger_name: &AsciiString,
        height: f32,
        bounds: Region3D,
    ) {
        let handles = Arc::make_mut(&mut self.water_handles_by_trigger_id);
        if let Some(handle) = handles.get_mut(&trigger_id) {
            handle.name = trigger_name.clone();
            handle.set_height(height);
            handle.bounds = bounds;
        } else {
            handles.insert(
                trigger_id,
                WaterHandle::new(trigger_name.clone(), height, bounds),
            );
        }
    }

    /// Mutate only this terrain. The driving world classifies its own pathfinder
    /// before admitting damage (TerrainLogic.cpp:2331-2381).
    fn mutate_water_height(
        &mut self,
        trigger_id: Int,
        water_name: &AsciiString,
        height: f32,
        damage_amount: f32,
        force_pathfind_update: bool,
    ) -> Option<WaterHeightChange> {
        let previous = self.resolve_water_height_for_entry(trigger_id, water_name)?;
        let (height, affected_region) = if is_grid_water_name(water_name.as_str()) {
            let previous = self.water_grid.transform.w_axis.z;
            self.water_grid.set_height(height);
            self.grid_water_handle.set_height(height);
            if previous != height {
                self.bump_water_revision();
            }
            let (lo, hi) = self.water_grid.bounds();
            return Some(WaterHeightChange {
                affected_region: Region3D::new(lo, hi),
                reclassify: force_pathfind_update || previous != height,
                damage_amount: if damage_amount > 0.0 && height > previous {
                    damage_amount
                } else {
                    0.0
                },
            });
        } else {
            // PolygonTrigger stores integer Z; compare and cache the actual
            // height, not the requested fractional accumulator.
            let actual = (height as Int) as f32;
            let (id, name, bounds) = if trigger_id >= 0 {
                let (name, bounds) = self.update_polygon_water_height_by_id(trigger_id, actual)?;
                (trigger_id, name, bounds)
            } else {
                self.update_polygon_water_height_by_name(water_name, actual)?
            };
            self.sync_water_handle_for_trigger(id, &name, actual, bounds);
            if previous != actual {
                self.bump_water_revision();
            }
            (actual, bounds)
        };
        Some(WaterHeightChange {
            affected_region,
            reclassify: force_pathfind_update || previous != height,
            damage_amount: if damage_amount > 0.0 && height > previous {
                damage_amount
            } else {
                0.0
            },
        })
    }

    pub fn mutate_named_water_height(
        &mut self,
        name: &AsciiString,
        height: f32,
        damage: f32,
        force: bool,
    ) -> Option<WaterHeightChange> {
        self.mutate_water_height(
            self.resolve_water_trigger_id(name),
            name,
            height,
            damage,
            force,
        )
    }

    pub fn water_grid_state(&self) -> &WaterGridState {
        &self.water_grid
    }

    pub fn water_grid_state_mut(&mut self) -> &mut WaterGridState {
        self.bump_water_revision();
        &mut self.water_grid
    }

    pub fn restore_water_grid_state(&mut self, state: WaterGridState) {
        self.grid_requested = state.enabled;
        self.grid_water_handle.set_height(state.transform.w_axis.z);
        self.water_grid = state;
        self.bump_water_revision();
    }

    fn resolve_named_water_handle_identity(
        &self,
        water_name: &AsciiString,
    ) -> Option<(Int, &WaterHandle)> {
        if is_grid_water_name(water_name.as_str()) {
            return Some((-1, &self.grid_water_handle));
        }
        let trigger_id = self.resolve_water_trigger_id(water_name);
        if trigger_id >= 0 {
            return self
                .water_handles_by_trigger_id
                .get(&trigger_id)
                .map(|handle| (trigger_id, handle));
        }
        None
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
        // C++ checks the fixed capacity before resolving a handle or removing duplicates.
        if self.water_to_update.is_full() {
            return;
        }
        let Some((trigger_id, handle)) = self.resolve_named_water_handle_identity(water_name)
        else {
            return;
        };
        let name = handle.get_name().clone();
        let current_height = if is_grid_water_name(name.as_str()) {
            self.water_grid.transform.w_axis.z
        } else {
            handle.get_current_height()
        };
        self.water_to_update.schedule(
            trigger_id,
            name,
            current_height,
            final_height,
            transition_time_seconds,
            damage_amount,
        );
    }

    fn resolve_water_trigger_id(&self, water_name: &AsciiString) -> Int {
        for trigger in self.trigger_areas.get_triggers() {
            if trigger.is_water_area() && trigger.get_trigger_name() == water_name {
                return trigger.get_id();
            }
        }
        -1
    }

    pub fn snapshot_dynamic_water_entries(&self) -> Vec<TerrainDynamicWaterSnapshotEntry> {
        self.water_to_update
            .entries()
            .iter()
            .map(|entry| {
                let mut entry = entry.clone();
                if entry.trigger_id < 0 {
                    entry.trigger_id = self.resolve_water_trigger_id(&entry.water_name);
                }
                entry
            })
            .collect()
    }

    pub fn restore_dynamic_water_entries(
        &mut self,
        entries: Vec<TerrainDynamicWaterSnapshotEntry>,
    ) -> Result<(), String> {
        let candidate = WaterTransitions::from_snapshot(entries, |entry| {
            self.validate_restored_water_transition(entry)
        })?;
        self.water_to_update = candidate;
        Ok(())
    }

    /// Restore polygon geometry and its queued continuations as one terrain
    /// operation. Candidate admission never reenacts a damaging water rise.
    pub fn restore_saved_water(
        &mut self,
        elevations: &[PolygonWaterElevations],
        entries: Vec<TerrainDynamicWaterSnapshotEntry>,
    ) -> Result<(), String> {
        let transitions = WaterTransitions::from_snapshot(entries, |entry| {
            self.validate_restored_water_transition(entry)
        })?;
        let changed = self.triggers_mut().restore_water_elevations(elevations)?;
        if changed {
            self.rebuild_polygon_water_handles();
            self.bump_water_revision();
        }
        self.water_to_update = transitions;
        Ok(())
    }

    fn validate_restored_water_transition(
        &self,
        entry: &mut TerrainDynamicWaterSnapshotEntry,
    ) -> Result<(), String> {
        if entry.trigger_id >= 0 {
            let trigger = self
                .trigger_areas
                .get_by_id(entry.trigger_id)
                .ok_or_else(|| {
                    format!(
                        "TerrainLogic::restore_dynamic_water_entries missing trigger id '{}'",
                        entry.trigger_id
                    )
                })?;
            if trigger.get_water_handle().is_none() {
                return Err(format!(
                    "TerrainLogic::restore_dynamic_water_entries trigger '{}' has no water handle",
                    entry.trigger_id
                ));
            }
            if !self
                .water_handles_by_trigger_id
                .contains_key(&entry.trigger_id)
            {
                return Err(format!(
                    "TerrainLogic::restore_dynamic_water_entries missing water handle for trigger id '{}'",
                    entry.trigger_id
                ));
            }
            entry.water_name = trigger.get_trigger_name().clone();
        }

        if entry.water_name.is_empty() {
            return Err(
                "TerrainLogic::restore_dynamic_water_entries missing water handle name".to_string(),
            );
        }

        let is_grid_name = is_grid_water_name(entry.water_name.as_str())
            || entry.water_name == *self.grid_water_handle.get_name();

        if !is_grid_name
            && entry.trigger_id < 0
            && self.get_water_handle_by_name(&entry.water_name).is_none()
        {
            return Err(format!(
                "TerrainLogic::restore_dynamic_water_entries missing water handle '{}'",
                entry.water_name
            ));
        }
        Ok(())
    }

    pub fn dynamic_water_count(&self) -> usize {
        self.water_to_update.entries().len()
    }

    /// One bounded original update phase. Terminal removal happens only after
    /// the driving world has classified and delivered this change's damage.
    pub fn advance_dynamic_water(
        &mut self,
        index: usize,
        frame: u32,
    ) -> Option<(WaterHeightChange, bool)> {
        let step = self.water_to_update.advance(index, frame)?;
        self.mutate_water_height(
            step.trigger_id,
            &step.name,
            step.height,
            step.damage,
            step.terminal,
        )
        .map(|change| (change, step.terminal))
    }

    pub fn finish_dynamic_water(&mut self, index: usize, terminal: bool) {
        self.water_to_update.finish(index, terminal);
    }
}

/// Logical water at one publication. Clones share the same immutable inputs.
#[derive(Clone)]
pub struct WaterObservation {
    polygons: WaterPolygons,
    handles: Arc<HashMap<Int, WaterHandle>>,
    grid: Option<Arc<WaterGridState>>,
}

impl WaterObservation {
    pub fn water_height_at_location(&self, x: f32, y: f32) -> Option<f32> {
        logical_height_at(&self.polygons.0, &self.handles, self.grid.as_deref(), x, y)
    }

    pub fn water_polygons(&self) -> WaterPolygons {
        self.polygons.clone()
    }
}

fn logical_height_at(
    areas: &PolygonTriggerList,
    handles: &HashMap<Int, WaterHandle>,
    grid: Option<&WaterGridState>,
    x: f32,
    y: f32,
) -> Option<f32> {
    match select_at(areas, x, y, || grid?.height_at(x, y))? {
        WaterSurface::Grid(height) => Some(height),
        WaterSurface::Polygon { trigger_id, .. } => {
            handles.get(&trigger_id).map(WaterHandle::get_current_height)
        }
    }
}

/// Immutable polygon table for the visual grid. No transition timers, water
/// simulation or mutable world handles cross the frame boundary.
#[derive(Clone)]
pub struct WaterPolygons(Arc<PolygonTriggerList>);

impl WaterPolygons {
    /// The W3D wake uses the receiving polygon table and the rendered water grid.
    /// It needs the selected surface height, without a ground height lookup.
    pub fn water_surface_height_with_visual_grid(
        &self,
        x: f32,
        y: f32,
        visual_grid_height: impl FnOnce() -> Option<f32>,
    ) -> Option<f32> {
        let height = match select_at(&self.0, x, y, visual_grid_height)? {
            WaterSurface::Grid(height) | WaterSurface::Polygon { height, .. } => height,
        };
        Some(height)
    }

}

fn select_at(
    areas: &PolygonTriggerList,
    x: f32,
    y: f32,
    grid_height: impl FnOnce() -> Option<f32>,
) -> Option<WaterSurface> {
    let query = ICoord3D::new((x + 0.5).floor() as Int, (y + 0.5).floor() as Int, 0);
    // Point-in-polygon tests cost per trigger per query; with no water
    // areas at all the polygon select below is exactly the grid fallback.
    if !areas.get_triggers().iter().any(|t| t.is_water_area()) {
        return select_water_surface(std::iter::empty(), grid_height);
    }
    let polygons = areas.get_triggers().iter().filter_map(|trigger| {
        if trigger.is_water_area() && trigger.point_in_trigger_int(&query) {
            let point = trigger.get_point(0)?;
            Some((trigger.get_id(), point.z as f32))
        } else {
            None
        }
    });
    select_water_surface(polygons, grid_height)
}

#[cfg(test)]
mod water_observation_tests {
    use super::*;
    use glam::{Mat4, Vec3};

    #[test]
    fn enabled_grid_keeps_only_logical_heights_after_the_live_grid_changes() {
        let mut regions = TerrainRegions::default();
        let grid = regions.water_grid_state_mut();
        grid.transform = Mat4::from_translation(Vec3::new(100., 200., 7.25));
        grid.resolution = (4., 4., 10.);
        grid.height_deltas.insert((1, 2), 3.5);
        grid.mesh_motion.insert((1, 2), Default::default());
        let disabled = regions.observe_water();
        assert!(disabled.grid.is_none());

        regions.water_grid_state_mut().enabled = true;
        let shown = regions.observe_water();
        assert!(shown.grid.as_ref().unwrap().mesh_motion.is_empty());
        for (x, y, expected) in [
            (115., 225., Some(10.75)),
            (130., 230., Some(7.25)),
            (131., 230., None),
        ] {
            assert_eq!(regions.water_height_at_location(x, y), expected);
            assert_eq!(shown.water_height_at_location(x, y), expected);
        }
        regions.water_grid_state_mut().height_deltas.clear();
        assert_eq!(regions.water_height_at_location(115., 225.), Some(7.25));
        assert_eq!(shown.water_height_at_location(115., 225.), Some(10.75));
        assert_eq!(disabled.water_height_at_location(115., 225.), None);
    }

    #[test]
    fn polygon_handles_stay_exact_and_the_grid_wins_a_geometric_tie() {
        let mut regions = TerrainRegions::default();
        let name: AsciiString = "Pond".into();
        let mut pond = PolygonTrigger::new(
            7,
            name.clone(),
            vec![
                ICoord3D::new(0, 0, 12),
                ICoord3D::new(30, 0, 12),
                ICoord3D::new(30, 30, 12),
                ICoord3D::new(0, 30, 12),
            ],
        );
        pond.set_water_area(true);
        regions.add_trigger(pond);
        // Make logical handle precision observable independently of polygon Z.
        regions.sync_water_handle_for_trigger(7, &name, 12.75, Region3D::default());
        let grid = regions.water_grid_state_mut();
        grid.enabled = true;
        grid.resolution = (4., 4., 10.);
        grid.transform = Mat4::from_translation(Vec3::new(0., 0., 12.));
        grid.height_deltas.insert((1, 1), -0.25);
        let shown = regions.observe_water();
        for (at, expected) in [(5., 12.), (15., 12.75)] {
            assert_eq!(regions.water_height_at_location(at, at), Some(expected));
            assert_eq!(shown.water_height_at_location(at, at), Some(expected));
        }

        regions.mutate_named_water_height(&name, 18.5, 0., false).unwrap();
        let edited = regions.observe_water();
        regions.reset();
        assert_eq!(regions.water_height_at_location(15., 15.), None);
        assert_eq!(edited.water_height_at_location(15., 15.), Some(18.));
        assert_eq!(shown.water_height_at_location(15., 15.), Some(12.75));
        let visual = shown.water_polygons();
        assert_eq!(visual.water_surface_height_with_visual_grid(15., 15., || None), Some(12.));
    }
}
