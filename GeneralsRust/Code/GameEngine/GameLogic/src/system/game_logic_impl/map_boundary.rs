//! Original TerrainLogic::setActiveBoundary, driven by the receiving match.
use super::*;
use crate::scripting::engine::{ScriptExecutionDriver, ScriptWorldRequest};
use crate::system::engine_stores::WorldServices;
use crate::system::shroud_manager::ShroudManager;
use crate::system::world_ctx::ModuleCtx;
use game_engine::common::system::radar::{
    CellShroudStatus, Coord3D as RadarCoord, RADAR_CELL_HEIGHT, RADAR_CELL_WIDTH, RadarSystem,
    sample_radar_map_grid,
};

fn lock_or_recover<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn read_or_recover<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn write_or_recover<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl GameLogic {
    /// TerrainLogic.cpp:2545–2615. The largest pathfinder grid stays resident.
    pub(super) fn switch_active_map_boundary(&mut self, boundary: Int) -> Result<(), String> {
        let world = self
            .owning_world_services()
            .ok_or("boundary change requires a world")?;
        let (previous, next) = {
            let terrain = world.terrain().read().map_err(|e| e.to_string())?;
            if boundary == terrain.get_active_boundary() {
                return Ok(());
            }
            let Some(next) = terrain.extent_for_saved_boundary(boundary) else {
                return Ok(());
            };
            (terrain.get_extent(), next)
        };
        let width = next.hi.x - next.lo.x;
        let height = next.hi.y - next.lo.y;
        let old_width = previous.hi.x - previous.lo.x;
        let old_height = previous.hi.y - previous.lo.y;

        let ids = self.get_all_object_ids();
        let pathfinder = if ids.is_empty() {
            None
        } else {
            let core = self
                .pathfinding_owner
                .as_ref()
                .ok_or("boundary actors require a Core AI")?;
            let ai = core
                .ai()
                .try_read()
                .map_err(|e| format!("boundary AI: {e}"))?;
            Some(
                ai.pathfinder()
                    .ok_or("boundary actors require a pathfinder")?,
            )
        };
        let mut pathfinder = pathfinder
            .as_ref()
            .map(|pathfinder| {
                pathfinder
                    .try_write()
                    .map_err(|e| format!("boundary pathfinder: {e}"))
            })
            .transpose()?;
        let cell_size = world
            .common()
            .system
            .global_data
            .lock()
            .map_err(|e| e.to_string())?
            .as_ref()
            .map(|data| data.read().partition_cell_size.max(1.0))
            .unwrap_or_else(PartitionManager::partition_cell_size);
        let replacement =
            ShroudManager::prepare_shroud_grid([next.lo.x, next.lo.y], width, height, cell_size)?;
        let min = RadarCoord::new(next.lo.x, next.lo.y, next.lo.z);
        let max = RadarCoord::new(next.hi.x, next.hi.y, next.hi.z);
        let heights = {
            let terrain = world.terrain().read().map_err(|e| e.to_string())?;
            sample_radar_map_grid(
                min,
                width / RADAR_CELL_WIDTH as f32,
                height / RADAR_CELL_HEIGHT as f32,
                |x, y| {
                    let mut z = 0.0;
                    let water = terrain.is_underwater(x, y, None, Some(&mut z));
                    Some((z, water))
                },
            )
        };
        let radar = boundary_radar(&world);
        let paint = world
            .common()
            .system
            .radar_hooks
            .lock()
            .paint_source
            .clone();
        let local_player = read_or_recover(world.players()).get_local_player().cloned();

        let mut saved = {
            let mut shroud = world.shroud().lock().map_err(|e| e.to_string())?;
            let mut saved = shroud
                .has_shroud_grid()
                .then(|| shroud.prepare_boundary_shroud_store())
                .transpose()?;
            shroud.process_entire_pending_undo_shroud_reveal_queue();
            if let Some(saved) = &mut saved {
                shroud.capture_boundary_fogged_cells(saved)?;
            }
            saved
        };
        // C++ map resize flushes the undo-reveal queue before touching cells
        // (processEntirePendingUndoShroudRevealQueue). The object-id slice
        // borrows self for the rest of this pass, so clone the shared handle
        // rather than borrowing partition_manager_mut.
        let partition_arc = self.partition.clone();
        write_or_recover(&partition_arc).process_entire_pending_undo_shroud_reveal_queue();
        let fogged = self.partition_manager().capture_boundary_shroud(
            old_width,
            old_height,
            CellShroudStatus::Fogged,
        );
        world
            .terrain()
            .write()
            .map_err(|e| e.to_string())?
            .restore_active_boundary_from_snapshot(boundary);

        let mut ghost_stores = world.ghosts().write();
        ghost_stores.ghost_objects.release_partition_data();
        ghost_stores.w3d_ghost_objects.release_partition_data();
        for id in ids {
            write_or_recover(&self.objects[id]).detach_map_boundary_observations();
        }

        if let Some(saved) = &mut saved {
            lock_or_recover(world.shroud()).store_boundary_permanently_revealed_cells(saved)?;
        }
        let revealed = {
            let mut partition = write_or_recover(&self.partition);
            let revealed =
                partition.capture_boundary_shroud(old_width, old_height, CellShroudStatus::Clear);
            partition.reset_host_boundary_index();
            revealed
        };
        lock_or_recover(world.shroud()).install_prepared_shroud_grid(replacement);
        write_or_recover(&radar).new_map_owned_with_paint(min, max, &heights, paint.as_deref());
        if let Some(saved) = &saved {
            lock_or_recover(world.shroud()).restore_boundary_permanently_revealed_cells(saved)?;
        }
        write_or_recover(&self.partition).restore_boundary_shroud(revealed, width, height, false);

        ghost_stores.ghost_objects.lock_ghost_objects(true);
        ghost_stores.w3d_ghost_objects.set_lock_ghost_objects(true);
        let ctx = ModuleCtx {
            partition: &self.partition,
            shroud: world.shroud(),
            objects: world.objects(),
            players: world.players(),
            frame: self.frame,
            unlook_persist_frames: world
                .common()
                .system
                .runtime_global_data
                .read()
                .unlook_persist_duration,
        };
        let mut notification = Ok(());
        for id in ids {
            let mut object = write_or_recover(&self.objects[id]);
            let pos = *object.get_position();
            write_or_recover(&self.partition).add_object(*id, (pos.x, pos.y, pos.z));
            object.restore_map_boundary_radar(
                &mut write_or_recover(&radar),
                local_player.as_ref(),
            );
            if let Some(pathfinder) = pathfinder.as_deref_mut() {
                let result = pathfinder.add_object_to_pathfind_map(&object);
                notification = notification.and(result);
            }
            ctx.maintain_partition_cell(&mut object);
            object.refresh_off_map_status(&next);
        }
        drop(pathfinder);

        let restored_fog = if let Some(saved) = &saved {
            lock_or_recover(world.shroud()).restore_boundary_fogged_cells(saved)
        } else {
            Ok(())
        };
        self.partition_manager_mut()
            .restore_boundary_shroud(fogged, width, height, true);
        ghost_stores.ghost_objects.restore_partition_data();
        ghost_stores.ghost_objects.lock_ghost_objects(false);
        ghost_stores.w3d_ghost_objects.restore_partition_data();
        ghost_stores.w3d_ghost_objects.set_lock_ghost_objects(false);
        drop(ghost_stores);

        if let Some(recalc) = world.client_visuals().recalc_camera_constraints.get() {
            recalc();
        }
        notification.and(restored_fog)
    }

    /// ScriptActions.cpp:4909–4937 brackets the resize with observer vision.
    pub(crate) fn switch_script_map_boundary(
        &mut self,
        boundary: Int,
    ) -> crate::GameLogicResult<()> {
        let world = self.owning_world_services().ok_or_else(|| {
            crate::GameLogicError::Configuration("boundary script requires a world".into())
        })?;
        let (observer, local) = {
            let players = read_or_recover(world.players());
            let observer = players
                .find_player_by_name("ReplayObserver")
                .map(|player| read_or_recover(&player).get_player_index());
            (observer, players.get_local_player_index())
        };
        let shroud = world.shroud();
        if let Some(observer) = observer {
            lock_or_recover(shroud)
                .undo_reveal_map_for_player_permanently(observer as u32)
                .map_err(crate::GameLogicError::Configuration)?;
        }
        let change = self.switch_active_map_boundary(boundary);
        let mut shroud = lock_or_recover(shroud);
        if let Some(observer) = observer {
            shroud
                .reveal_map_for_player_permanently(observer as u32)
                .map_err(crate::GameLogicError::Configuration)?;
        }
        if local != crate::player::PLAYER_INDEX_INVALID {
            let radar = boundary_radar(&world);
            let mut radar = write_or_recover(&radar);
            shroud.refresh_radar_shroud_for_player_into(local as u32, self.frame, &mut radar);
        }
        change.map_err(crate::GameLogicError::Configuration)
    }
}

fn boundary_radar(world: &WorldServices) -> Arc<RwLock<RadarSystem>> {
    let mut slot = lock_or_recover(&world.common().system.radar_system);
    Arc::clone(slot.get_or_insert_with(|| Arc::new(RwLock::new(RadarSystem::new()))))
}

/// The regular Core script phase already has the only mutable GameLogic loan.
pub(super) struct CoreBoundaryScriptDriver<'a>(pub(super) &'a mut GameLogic);

impl ScriptExecutionDriver for CoreBoundaryScriptDriver<'_> {
    fn world(&mut self, request: ScriptWorldRequest<'_>) -> Option<crate::GameLogicResult<()>> {
        match request {
            ScriptWorldRequest::MapSwitchBoundary(boundary) => {
                Some(self.0.switch_script_map_boundary(boundary))
            }
            _ => None,
        }
    }

    fn set_named_cave_index(
        &mut self,
        name: &str,
        index: i32,
        this_object: Option<ObjectID>,
    ) -> Option<()> {
        let world = self.0.owning_world_services()?;
        let object_id = if name == generals_sim::scripting::program::THIS_OBJECT {
            this_object?
        } else {
            world.scripts().named_objects().get_object_id(name).ok()??
        };
        let object = world.object_registry().get_object(object_id)?;
        let contain = object.read().ok()?.get_contain()?;
        let mut contain = contain.lock().ok()?;
        contain
            .try_to_set_cave_index(index, &mut self.0.cave_system)
            .ok()?;
        Some(())
    }

    fn set_show_behind_building_markers(
        &mut self,
        enabled: bool,
    ) -> Option<crate::GameLogicResult<()>> {
        self.0.set_show_behind_building_markers(enabled);
        Some(Ok(()))
    }

    fn after_action(&mut self) -> crate::GameLogicResult<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
