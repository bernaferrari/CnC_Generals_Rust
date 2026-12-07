//! SpawnPointProductionExitUpdate behavior.
//!
//! Matches C++ SpawnPointProductionExitUpdate.cpp/.h.

use crate::ai::the_ai;
use crate::common::*;
use crate::helpers::{TheGameLogic, TheTerrainLogic};
use crate::modules::{
    BehaviorModule, BehaviorModuleInterface, ExitDoorType as ModuleExitDoorType,
    ExitInterface as ModuleExitInterface, UPDATE_SLEEP_FOREVER, UpdateModuleInterface,
    UpdateSleepTime,
};
use crate::object::behavior::behavior_module::xfer_update_module_base_state;
use game_engine::common::system::{Snapshotable, Xfer, XferMode};
use game_engine::common::thing::module::{Module, NameKeyType, Thing as ModuleThing};
pub use generals_sim::object::spawn_point_production_exit::SpawnPointProductionExitModuleData;
use generals_sim::object::spawn_point_production_exit::{MAX_SPAWN_POINTS, SpawnPointExitState};
use glam::EulerRot;
use std::sync::{Arc, RwLock};

/// SpawnPointProductionExitUpdate behavior.
#[derive(Debug)]
pub struct SpawnPointProductionExitBehavior {
    data: game_engine::common::thing::module::ModuleDataView<SpawnPointProductionExitModuleData>,
    owner_id: ObjectID,
    next_call_frame_and_phase: UnsignedInt,
    exit: SpawnPointExitState<(Coord3D, Real), ObjectID>,
}

impl SpawnPointProductionExitBehavior {
    pub fn new(data: SpawnPointProductionExitModuleData, owner_id: ObjectID) -> Self {
        Self::with_handle(
            game_engine::common::thing::module::ModuleDataHandle::new(data),
            owner_id,
        )
    }

    fn with_handle(
        data: game_engine::common::thing::module::ModuleDataHandle,
        owner_id: ObjectID,
    ) -> Self {
        assert!(data.is::<SpawnPointProductionExitModuleData>());
        let data = game_engine::common::thing::module::ModuleDataView::new(data, |data| {
            data.as_any()
                .downcast_ref::<SpawnPointProductionExitModuleData>()
                .expect("SpawnPointProductionExit module data")
        });
        Self {
            data,
            owner_id,
            next_call_frame_and_phase: 0,
            exit: SpawnPointExitState::default(),
        }
    }

    pub fn from_module_thing(
        thing: Arc<dyn ModuleThing>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let module_object = thing.as_object().ok_or_else(|| {
            "SpawnPointProductionExitUpdate requires an owning object".to_string()
        })?;
        Ok(Self::with_handle(
            module_data,
            module_object.get_object_id(),
        ))
    }

    fn initialize_bone_positions(&mut self) {
        let Some(owner_arc) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return;
        };
        let Ok(owner_guard) = owner_arc.read() else {
            return;
        };
        let Some(drawable) = owner_guard.get_drawable() else {
            return;
        };
        let Ok(drawable_guard) = drawable.read() else {
            return;
        };

        let data = self.data.read();
        let bone_name = data.bone_prefix();
        let transforms =
            drawable_guard.get_pristine_bone_transforms(bone_name, 1, MAX_SPAWN_POINTS);
        if transforms.is_empty() {
            return;
        }

        let poses = transforms.iter().map(|transform| {
            let world = owner_guard.convert_bone_pos_to_world_pos(None, Some(transform));
            let (_, rotation, translation) = world.to_scale_rotation_translation();
            let (_, _, yaw) = rotation.to_euler(EulerRot::XYZ);
            (Coord3D::new(translation.x, translation.y, 0.0), yaw)
        });
        self.exit.initialize(poses.collect());
    }

    fn revalidate_occupiers(&mut self) {
        let count = self.exit.poses().map_or(0, |poses| poses.len());
        let stale = std::array::from_fn(|slot| {
            slot < count
                && self
                    .exit
                    .occupants()
                    .get(slot)
                    .and_then(Option::as_ref)
                    .is_some_and(|&id| TheGameLogic::find_object_by_id(id).is_none())
        });
        self.exit.clear_stale(stale);
    }

    fn exit_object_via_door_internal(
        &mut self,
        new_obj: &Arc<RwLock<Object>>,
        door: ModuleExitDoorType,
    ) -> Result<(), String> {
        if matches!(
            door,
            ModuleExitDoorType::None | ModuleExitDoorType::NoneAvailable
        ) {
            return Ok(());
        }

        if self.exit.poses().is_none() {
            self.initialize_bone_positions();
        }
        self.revalidate_occupiers();

        let Some((position_index, &(mut create_point, create_angle))) = self.exit.first_free()
        else {
            return Ok(());
        };

        let Some(owner_arc) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return Ok(());
        };
        let Ok(owner_guard) = owner_arc.read() else {
            return Ok(());
        };
        let layer = owner_guard.get_layer();
        drop(owner_guard);

        if let Some(terrain) = TheTerrainLogic::get() {
            create_point.z = terrain.get_layer_height(create_point.x, create_point.y, layer);
        }

        {
            let mut guard = new_obj.write().map_err(|_| "Failed to lock new object")?;
            let obj_id = guard.get_id();
            self.exit
                .set_occupant(position_index, (obj_id != INVALID_ID).then_some(obj_id));
            guard.set_position(&create_point)?;
            guard.set_orientation(create_angle)?;
            guard.set_layer(layer);
            guard.set_disabled(DisabledType::Held);
        }

        let ai_store = the_ai();
        if let Ok(ai_guard) = ai_store.read() {
            if let Some(pathfinder) = ai_guard.pathfinder() {
                if let Ok(mut pf) = pathfinder.write() {
                    pf.add_object_to_map(
                        new_obj.read().map(|obj| obj.get_id()).unwrap_or(INVALID_ID),
                        &[create_point],
                        false,
                    );
                }
            }
        }

        Ok(())
    }
}

impl UpdateModuleInterface for SpawnPointProductionExitBehavior {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Ok(UPDATE_SLEEP_FOREVER)
    }
}

impl BehaviorModuleInterface for SpawnPointProductionExitBehavior {
    fn get_module_name(&self) -> &'static str {
        "SpawnPointProductionExitUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_update_exit_interface(&mut self) -> Option<&mut dyn ModuleExitInterface> {
        Some(self)
    }
}

impl ModuleExitInterface for SpawnPointProductionExitBehavior {
    fn can_exit(&self, _object_id: ObjectID) -> bool {
        true
    }

    fn exit(&mut self, _object_id: ObjectID) -> bool {
        true
    }

    fn reserve_door_for_exit(
        &mut self,
        _spawner: Option<&Object>,
        _spawn: Option<&Object>,
    ) -> ModuleExitDoorType {
        if self.exit.poses().is_none() {
            self.initialize_bone_positions();
        }
        self.revalidate_occupiers();
        if self.exit.first_free().is_some() {
            ModuleExitDoorType::Primary
        } else {
            ModuleExitDoorType::NoneAvailable
        }
    }

    fn unreserve_door_for_exit(&mut self, _door: ModuleExitDoorType) {}

    fn exit_object_via_door(
        &mut self,
        obj_id: ObjectID,
        door: ModuleExitDoorType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(obj) = crate::helpers::TheGameLogic::find_object_by_id(obj_id)
            .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(obj_id))
        else {
            return Ok(());
        };

        self.exit_object_via_door_internal(&obj, door)?;
        Ok(())
    }
}

impl game_engine::common::thing::module::ProductionExitBehavior
    for SpawnPointProductionExitBehavior
{
    fn can_exit(&self, object_id: ObjectID) -> bool {
        ModuleExitInterface::can_exit(self, object_id)
    }

    fn exit(&mut self, object_id: ObjectID) -> bool {
        ModuleExitInterface::exit(self, object_id)
    }

    fn get_rally_point(&self) -> Result<Option<Coord3D>, Box<dyn std::error::Error + Send + Sync>> {
        ModuleExitInterface::get_rally_point(self)
    }

    fn get_exit_position(&self, exit_position: &mut Coord3D) -> bool {
        ModuleExitInterface::get_exit_position(self, exit_position)
    }

    fn get_natural_rally_point(&self, rally_point: &mut Coord3D, offset: bool) -> bool {
        ModuleExitInterface::get_natural_rally_point(self, rally_point, offset)
    }

    fn reserve_door_for_exit(&mut self) -> game_engine::common::thing::module::ExitDoorType {
        // Every production implementation exposed through this seam ignores
        // the legacy borrowed spawner/spawn inputs while reserving doors.
        ModuleExitInterface::reserve_door_for_exit(self, None, None)
    }

    fn unreserve_door_for_exit(&mut self, door: game_engine::common::thing::module::ExitDoorType) {
        ModuleExitInterface::unreserve_door_for_exit(self, door)
    }

    fn exit_object_via_door(
        &mut self,
        obj_id: ObjectID,
        door: game_engine::common::thing::module::ExitDoorType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        ModuleExitInterface::exit_object_via_door(self, obj_id, door)
    }

    fn exit_object_in_a_hurry(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        ModuleExitInterface::exit_object_in_a_hurry(self, obj_id)
    }

    fn exit_object_by_budding(
        &mut self,
        obj_id: ObjectID,
        host_id: Option<ObjectID>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        ModuleExitInterface::exit_object_by_budding(self, obj_id, host_id)
    }

    fn use_spawn_rally_point(&self) -> bool {
        ModuleExitInterface::use_spawn_rally_point(self)
    }

    fn is_exit_busy(&self) -> bool {
        ModuleExitInterface::is_exit_busy(self)
    }
}

/// Glue that exposes SpawnPointProductionExitBehavior through the common Module trait.
pub struct SpawnPointProductionExitBehaviorModule {
    behavior: SpawnPointProductionExitBehavior,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl SpawnPointProductionExitBehaviorModule {
    pub fn new(
        behavior: SpawnPointProductionExitBehavior,
        module_name: &AsciiString,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut SpawnPointProductionExitBehavior {
        &mut self.behavior
    }
}

impl Snapshotable for SpawnPointProductionExitBehaviorModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.behavior.load_post_process()
    }
}

impl Module for SpawnPointProductionExitBehaviorModule {
    fn get_production_exit_behavior(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::ProductionExitBehavior> {
        Some(self.behavior_mut())
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
    }

    /// C++ `UpdateModule : Module` interface query
    /// (`Module::DynamicInterfaceCast(ModuleInterfaceType::UPDATE)`): forwards
    /// to the wrapped behavior's per-frame hooks. Replaces the former
    /// `as_any().downcast_mut::<Self>()` branch in `ModuleUpdateProxy`.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    /// Sleepy-update subset (disabled-state mask + phase hint); see
    /// `Module::get_sleepy_update_interface` for why this set is narrower than
    /// the full update interface.
    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }
}

impl Snapshotable for SpawnPointProductionExitBehavior {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.data.read().crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1).map_err(|err| {
            format!("SpawnPointProductionExitBehavior::xfer version failed: {err}")
        })?;

        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase)?;
        let mut occupants = [None; MAX_SPAWN_POINTS];
        for (slot, occupant) in occupants.iter_mut().enumerate() {
            let mut id = self
                .exit
                .occupants()
                .get(slot)
                .copied()
                .flatten()
                .unwrap_or(INVALID_ID);
            xfer.xfer_object_id(&mut id).map_err(|err| {
                format!("SpawnPointProductionExitBehavior::xfer spawn_point_occupier failed: {err}")
            })?;
            *occupant = (id != INVALID_ID).then_some(id);
        }
        if xfer.get_xfer_mode() == XferMode::Load {
            self.exit.restore(occupants.into());
        }
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.data.handle().write().load_post_process()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::system::{xfer_load::XferLoad, xfer_save::XferSave};
    use std::io::Cursor;

    #[test]
    fn spawn_point_xfer_keeps_occupant_order_and_rebuilds_poses() {
        let mut source = SpawnPointProductionExitBehavior::new(Default::default(), 1);
        source
            .exit
            .initialize(vec![(Coord3D::new(8.0, 9.0, 0.0), 0.0); MAX_SPAWN_POINTS]);
        source.exit.set_occupant(1, Some(7));
        source.exit.set_occupant(MAX_SPAWN_POINTS - 1, Some(19));
        let mut bytes = Vec::new();
        source
            .xfer(&mut XferSave::new(Cursor::new(&mut bytes), 1))
            .unwrap();

        let mut restored = SpawnPointProductionExitBehavior::new(Default::default(), 1);
        restored.exit.initialize(Vec::new());
        restored
            .xfer(&mut XferLoad::new(Cursor::new(bytes), 1))
            .unwrap();
        assert_eq!(restored.exit.occupants(), source.exit.occupants());
        assert!(restored.exit.poses().is_none());
        restored
            .exit
            .initialize(vec![(Coord3D::new(5.0, 9.0, 0.0), 1.0); MAX_SPAWN_POINTS]);
        let (slot, &(position, orientation)) = restored.exit.first_free().unwrap();
        assert_eq!(slot, 0);
        assert_eq!(position.x, 5.0);
        assert_eq!(orientation, 1.0);
    }
}
