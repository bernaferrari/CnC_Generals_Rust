//! Receiving PartitionManager::init phase; no process configuration selection.
use super::*;

impl GameLogic {
    /// TerrainLogic::setActiveBoundary, driven by this session's owners.
    pub(crate) fn switch_owned_map_boundary(
        &mut self,
        boundary: i32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<(), String> {
        let terrain_owner = self.services.world_services.terrain().clone();
        let target_extent = {
            let terrain = terrain_owner
                .read()
                .map_err(|_| "receiving terrain owner is poisoned")?;
            if boundary == terrain.get_active_boundary() {
                None
            } else {
                Some(terrain.extent_for_saved_boundary(boundary)
                    .ok_or("requested map boundary is missing or invalid")?)
            }
        };
        // Allocate before undoing observer reveal, selecting the boundary or
        // detaching any objects. A failed allocation must leave this owner intact.
        let prepared_grid = if let Some(extent) = target_extent {
            let width = extent.hi.x - extent.lo.x;
            let height = extent.hi.y - extent.lo.y;
            if width.abs() <= f32::EPSILON || height.abs() <= f32::EPSILON {
                return Err("boundary has invalid radar extent".into());
            }
            let cell_size = self
                .view.session_view
                .camera
                .movement_policy
                .current()
                .partition_cell_size;
            Some(
                generals_sim::shroud::ShroudManager::prepare_shroud_grid(
                    [extent.lo.x, extent.lo.y],
                    width,
                    height,
                    cell_size,
                )?,
            )
        } else {
            None
        };
        let shroud_owner = self.services.world_services.shroud().clone();
        let prepared = if let Some(grid) = prepared_grid {
            let store = shroud_owner
                .lock()
                .map_err(|_| "receiving shroud owner is poisoned")?
                .prepare_boundary_shroud_store()?;
            Some((grid, store))
        } else {
            None
        };
        let observer = self
            .roster.players
            .values()
            .find(|player| player.script_identity() == Some("ReplayObserver"))
            .map(|player| player.id);
        if let Some(observer) = observer {
            shroud_owner
                .lock()
                .map_err(|_| "receiving shroud owner is poisoned")?
                .undo_reveal_map_for_player_permanently(observer)?;
        }
        if let Some((prepared_grid, mut saved)) = prepared {
            {
                let mut shroud = shroud_owner
                    .lock()
                    .map_err(|_| "receiving shroud owner is poisoned")?;
                shroud.process_entire_pending_undo_shroud_reveal_queue();
                shroud.capture_boundary_fogged_cells(&mut saved)?;
            }
            terrain_owner
                .write()
                .map_err(|_| "receiving terrain owner is poisoned")?
                .restore_active_boundary_from_snapshot(boundary);
            // TerrainLogic::setActiveBoundary moves TheTerrainLogic extent with
            // the boundary, so every consumer of world bounds (camera clamping,
            // off-map checks, flight edges) follows the new active rectangle.
            if let Some(extent) = target_extent {
                self.battle.bounds.world_min = Vec3::new(extent.lo.x, extent.lo.z, extent.lo.y);
                self.battle.bounds.world_max = Vec3::new(extent.hi.x, extent.hi.z, extent.hi.y);
                self.battle.bounds.world_width = (extent.hi.x - extent.lo.x).max(1.0);
                self.battle.bounds.world_height = (extent.hi.y - extent.lo.y).max(1.0);
            }
            self.partition_manager.release_ghost_partition_links();
            let ids = self.objects.ordered_ids().to_vec();
            for id in &ids {
                self.host_radar_remove_object(*id);
                self.partition_manager.unregister_object(id.0);
                self.objects
                    .get_mut(id)
                    .ok_or_else(|| {
                        format!("boundary object {} disappeared before detachment", id.0)
                    })?
                    .forget_retired_partition_scalar_receipt();
            }
            shroud_owner
                .lock()
                .map_err(|_| "receiving shroud owner is poisoned")?
                .store_boundary_permanently_revealed_cells(&mut saved)?;
            self.install_receiving_partition_grid(prepared_grid, false)?;
            let (min, max) = self.receiving_partition_extent();
            if !self.host_radar_new_map_with_extent(min, max) {
                return Err("boundary has invalid radar extent".into());
            }
            shroud_owner
                .lock()
                .map_err(|_| "receiving shroud owner is poisoned")?
                .restore_boundary_permanently_revealed_cells(&saved)?;
            self.partition_manager.fog_scene_mut().set_lock_ghost_objects(true);
            // Always restore fog and ghost links after a notification error.
            let notification_result = ids.into_iter().try_for_each(|id| {
                let missing =
                    || format!("boundary object {} disappeared during notification", id.0);
                let actor = self.objects.handle(id).ok_or_else(missing)?;
                let object = self.objects.resolve_mut(&actor).ok_or_else(missing)?;
                self.partition_manager.attach_receiving_object(object);
                self.host_radar_add_object_with_effects(id, effects);
                self.readmit_boundary_pathfinder_object(id)?;
                self.relook_boundary_object(id)?;
                let object = self.objects.resolve_mut(&actor).ok_or_else(missing)?;
                object.handle_partition_cell_maintenance_with_partition_owner(
                    &mut self.partition_manager,
                );
                self.partition_manager.refresh_object_map_status(object);
                Ok::<_, String>(())
            });
            if notification_result.is_ok() {
                self.update_main_crate_vision();
            }
            let fog_result = shroud_owner
                .lock()
                .map_err(|_| "receiving shroud owner is poisoned".to_owned())
                .and_then(|mut shroud| shroud.restore_boundary_fogged_cells(&saved));
            let ghost_result = self.restore_host_fog_ghost_links();
            notification_result?;
            fog_result?;
            ghost_result?;
            self.view.session_view.camera.constraints.invalidate();
        }
        if let Some(observer) = observer {
            shroud_owner
                .lock()
                .map_err(|_| "receiving shroud owner is poisoned")?
                .reveal_map_for_player_permanently(observer)?;
        }
        if let Some(player) = self.local_player_id() {
            let mut shroud = shroud_owner
                .lock()
                .map_err(|_| "receiving shroud owner is poisoned")?;
            shroud.refresh_radar_shroud_for_player_into(player, self.timing.frame, &mut self.view.radar);
        }
        Ok(())
    }
    /// Object::friend_notifyOfNewMapBoundary re-adds the object to this
    /// session's existing pathfinder; preparation deliberately did not remove it.
    fn readmit_boundary_pathfinder_object(&mut self, id: ObjectId) -> Result<(), String> {
        let Some(object) = self.objects.get(&id) else {
            return Err("boundary pathfinder object disappeared".into());
        };
        let terrain = self
            .services.world_services
            .terrain()
            .read()
            .map_err(|_| "receiving terrain owner is poisoned")?;
        let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            terrain.geometry(),
            self.scenario.map_load.map_loaded,
            self.battle.terrain.as_ref(),
            &self.pathfinding_system.grid,
        );
        self.pathfinding_system
            .classify_and_pinch_object(object, &ground);
        Ok(())
    }

    /// Validate against the saved boundary without changing the receiving world.
    pub(crate) fn validate_saved_partition_geometry(
        &self,
        snapshot: &generals_sim::shroud::ShroudSnapshot,
        boundary: i32,
    ) -> Result<(), String> {
        let terrain = self.services.world_services.terrain();
        let terrain = terrain
            .read()
            .map_err(|_| "receiving terrain owner is poisoned")?;
        let shroud = self.services.world_services.shroud();
        let shroud = shroud
            .lock()
            .map_err(|_| "receiving shroud owner is poisoned")?;
        if !terrain.has_height_map() || snapshot.grid.is_none() {
            return shroud.validate_snapshot_geometry(snapshot);
        }
        let extent = terrain
            .extent_for_saved_boundary(boundary)
            .ok_or("saved terrain boundary does not exist")?;
        let cell_size = shroud.grid_dimensions().map(|(_, _, size)| size).unwrap_or(
            self.view.session_view
                .camera
                .movement_policy
                .current()
                .partition_cell_size,
        );
        shroud.validate_snapshot_for_extent(
            snapshot,
            [extent.lo.x, extent.lo.y],
            extent.hi.x - extent.lo.x,
            extent.hi.y - extent.lo.y,
            cell_size,
        )
    }

    /// Prepare the saved boundary's grid after preflight and before shroud xfer.
    pub(crate) fn prepare_saved_partition_boundary(&mut self, boundary: i32) -> Result<(), String> {
        let terrain = self.services.world_services.terrain().clone();
        let extent = {
            let mut terrain = terrain
                .write()
                .map_err(|_| "receiving terrain owner is poisoned")?;
            if !terrain.has_height_map() || terrain.get_active_boundary() == boundary {
                return Ok(());
            }
            let extent = terrain
                .extent_for_saved_boundary(boundary)
                .ok_or("saved terrain boundary does not exist")?;
            terrain.restore_active_boundary_from_snapshot(boundary);
            extent
        };
        // TerrainLogic::xfer re-selects the saved boundary through
        // setActiveBoundary, so world bounds follow the restored rectangle.
        self.battle.bounds.world_min = Vec3::new(extent.lo.x, extent.lo.z, extent.lo.y);
        self.battle.bounds.world_max = Vec3::new(extent.hi.x, extent.hi.z, extent.hi.y);
        self.battle.bounds.world_width = (extent.hi.x - extent.lo.x).max(1.0);
        self.battle.bounds.world_height = (extent.hi.y - extent.lo.y).max(1.0);
        self.initialize_receiving_partition_grid()
    }
    /// The active terrain boundary is distinct from the full map or path grid.
    fn receiving_partition_extent(&self) -> (Vec3, Vec3) {
        let extent = {
            let terrain = self.services.world_services.terrain();
            let terrain = crate::read_or_recover(terrain);
            terrain.has_height_map().then(|| terrain.get_extent())
        };
        extent.map_or((self.battle.bounds.world_min, self.battle.bounds.world_max), |extent| {
            (
                Vec3::new(extent.lo.x, extent.lo.z, extent.lo.y),
                Vec3::new(extent.hi.x, extent.hi.z, extent.hi.y),
            )
        })
    }

    pub(crate) fn sync_receiving_map_extent(&mut self) {
        let (min, max) = self.receiving_partition_extent();
        self.partition_manager.set_map_extent(min, max);
    }

    pub(crate) fn rebuild_receiving_partition_terrain(&mut self) {
        let terrain = crate::read_or_recover(self.services.world_services.terrain());
        self.partition_manager.rebuild_terrain_high(terrain.height_map());
    }

    /// C++ Object::friend_notifyOfNewMapBoundary refreshes every live object.
    pub(crate) fn refresh_receiving_object_map_status(&mut self) {
        self.sync_receiving_map_extent();
        for (_, object) in self.objects.registered_mut() {
            self.partition_manager.refresh_object_map_status(object);
        }
    }
    /// The existing private GameData policy captures startup and ordered map
    /// overrides. PM alone clamps it; the camera retains the raw source rule.
    pub(crate) fn initialize_receiving_partition_grid(&mut self) -> Result<(), String> {
        let cell_size = self
            .view.session_view
            .camera
            .movement_policy
            .current()
            .partition_cell_size;
        let (min, max) = self.receiving_partition_extent();
        let prepared = generals_sim::shroud::ShroudManager::prepare_shroud_grid(
            [min.x, min.z],
            max.x - min.x,
            max.z - min.z,
            cell_size,
        )?;
        self.install_receiving_partition_grid(prepared, true)
    }

    pub(in crate::game_logic) fn ensure_sight_terrain(
        &self,
        shroud: &mut generals_sim::shroud::ShroudManager,
    ) {
        if shroud.needs_sight_terrain()
            && matches!(
                self.game_mode(),
                GameMode::Skirmish | GameMode::SinglePlayer | GameMode::Replay
            )
        {
        let terrain = crate::read_or_recover(self.services.world_services.terrain());
        let map = terrain.height_map();
            if map.has_height_map() {
                shroud.sample_sight_terrain(|x, z| {
                    (map.get_ground_height(x, z, None), map.is_cliff_cell(x, z))
                });
            }
        }
    }

    fn install_receiving_partition_grid(
        &mut self,
        prepared: generals_sim::shroud::PreparedShroudGrid,
        refresh_objects: bool,
    ) -> Result<(), String> {
        self.objects
            .retire_owned_scalar_stamps(&mut self.partition_manager);
        let mut shroud = self
            .services.world_services
            .shroud()
            .lock()
            .map_err(|_| "receiving shroud owner is poisoned".to_string())?;
        shroud.install_prepared_shroud_grid(prepared);
        self.ensure_sight_terrain(&mut shroud);
        self.partition_manager.configure_grid_from_shroud(&shroud);
        drop(shroud);
        {
            let terrain = crate::read_or_recover(self.services.world_services.terrain());
            self.partition_manager.rebuild_terrain_high(terrain.height_map());
        }
        // These receipts describe counters in the retired grid, not object
        // state. Reusing them would suppress the first look on the new grid
        // for stationary objects with unchanged owner, position and range.
        self.battle.vision.sightings.clear();
        if refresh_objects {
            self.refresh_receiving_object_map_status();
        } else {
            self.sync_receiving_map_extent();
        }
        Ok(())
    }

    pub(crate) fn snapshot_object_sightings(&self) -> generals_sim::shroud::ObjectSightingsSnapshot {
        self.battle.vision.sightings.snapshot()
    }

    pub(crate) fn restore_receiving_partition_grid(
        &mut self,
        snapshot: &generals_sim::shroud::ShroudSnapshot,
        object_sightings: &generals_sim::shroud::ObjectSightingsSnapshot,
        frame: u32,
    ) -> Result<(), String> {
        self.objects
            .retire_owned_scalar_stamps(&mut self.partition_manager);
        let mut shroud = self
            .services.world_services
            .shroud()
            .lock()
            .map_err(|_| "receiving shroud owner is poisoned".to_string())?;
        shroud.replace_state_owned(snapshot, frame)?;
        self.ensure_sight_terrain(&mut shroud);
        // The saved grid already includes these writes. Install their receipts
        // without applying them again, so later movement can undo them exactly.
        self.battle.vision.sightings = object_sightings.restore();
        self.partition_manager.configure_grid_from_shroud(&shroud);
        // C++ PartitionManager::xfer version 2 restores the SightingInfo
        // queue with the cells (PartitionManager.cpp:4629-4645): the
        // compatibility partition mirror must fire the same delayed unlooks
        // after load, or its looker counters never drain.
        let mirror_entries: Vec<gamelogic::object::collide::partition_shroud::PendingUndoShroudReveal> =
            snapshot
                .partition_grid_pending_undo_reveals
                .iter()
                .map(|entry| {
                    gamelogic::object::collide::partition_shroud::PendingUndoShroudReveal {
                        x: entry.where_pos[0],
                        y: entry.where_pos[1],
                        radius: entry.how_far,
                        player_mask: entry.for_whom,
                        apply_frame: entry.expiration_frame,
                    }
                })
                .collect();
        self.services.world_services
            .restore_partition_pending_undo_reveals(&mirror_entries)?;
        drop(shroud);
        {
            let terrain = crate::read_or_recover(self.services.world_services.terrain());
            self.partition_manager.rebuild_terrain_high(terrain.height_map());
        }
        self.sync_receiving_map_extent();
        Ok(())
    }
}
