//! TerrainLogic bridges behavior.

use super::*;

impl TerrainLogic {

    /// Visit every live bridge (C++ TerrainLogic bridge list walk).
    pub fn for_each_bridge<F: FnMut(&Bridge)>(&self, f: F) {
        self.map.geometry.bridges.iter().for_each(f);
    }

    /// Visit every live bridge mutably.
    pub fn for_each_bridge_mut<F: FnMut(&mut Bridge)>(&mut self, f: F) {
        self.map.geometry.bridges.for_each_mut(f);
    }

    /// C++ Bridge::updateDamageState live writeback — set leftover rubble/pristine.
    pub fn set_bridge_damage_state_for_object(
        &mut self,
        object_id: ObjectID,
        state: BodyDamageType,
    ) {
        if self.map.geometry.bridges.write_damage_state(object_id, state)
            && let Some(radar) = crate::helpers::TheRadar::get() {
                radar.queue_terrain_refresh();
            }
    }

    /// CPP TerrainLogic::update clears this gate after the early script pass.
    /// Querying a named bridge does not consume the previous frame's event.
    pub fn begin_host_bridge_frame(&mut self) {
        self.map.geometry.bridges.begin_damage_frame();
    }

    /// One original Bridge::updateDamageState observation. Effects run after
    /// this borrow ends, before the driving owner observes the next record.
    pub fn observe_host_bridge_body(
        &mut self,
        object_id: ObjectID,
        state: Option<BodyDamageType>,
    ) -> Option<(ObjectID, BodyDamageType, BodyDamageType)> {
        self.map.geometry.bridges.observe_body(object_id, state)
    }

    /// CPP updateBridgeDamageStates sets the gate even on an unchanged scan.
    pub fn finish_host_bridge_damage_scan(&mut self) {
        self.map.geometry.bridges.finish_damage_scan();
    }

    pub fn bridge_damage_states_changed(&self) -> bool {
        self.map.geometry.bridges.damage_states_changed()
    }

    /// Find bridge at location
    pub fn find_bridge_at(&self, location: &Coord3D) -> Option<&Bridge> {
        self.map.geometry.bridges.find_at(location)
    }

    /// Unlink first, before the caller disables its layer and destroys its
    /// object (CPP TerrainLogic.cpp:1981-2031). No registry or AI selection.
    pub fn detach_bridge_at(&mut self, location: &Coord3D) -> Option<Box<Bridge>> {
        self.map.geometry.bridges
            .detach_first(|bridge| bridge.is_point_on_bridge(location))
    }

    /// Same exact identity unlink for post-load orphan cleanup.
    pub fn detach_bridge_by_object_id(&mut self, id: ObjectID) -> Option<Box<Bridge>> {
        self.map.geometry.bridges
            .detach_first(|bridge| bridge.get_bridge_info().bridge_object_id == id)
    }
    /// Unlink the particular drawable bridge, including when several spans
    /// share both a pathfinder layer and an object position.
    pub fn detach_bridge_by_index(&mut self, index: i32) -> Option<Box<Bridge>> {
        self.map.geometry.bridges
            .detach_first(|bridge| bridge.get_bridge_info().bridge_index == index)
    }

    /// Unlink a landmark by its original placed-map-object index.
    pub fn detach_bridge_by_map_object_index(&mut self, index: usize) -> Option<Box<Bridge>> {
        self.map.geometry.bridges
            .detach_first(|bridge| bridge.get_bridge_info().source_map_object_index == Some(index))
    }

    /// Find bridge at layer
    pub(crate) fn find_bridge_layer_at(
        &self,
        location: &Coord3D,
        layer: PathfindLayerEnum,
        clip: bool,
    ) -> Option<&Bridge> {
        if layer == PathfindLayerEnum::Ground {
            return None;
        }

        self.map.geometry.bridges.iter().find(|&bridge| bridge.get_layer() == layer && (!clip || bridge.is_point_on_bridge(location))).map(|v| v as _)
    }

    /// The admission owner assigns the one canonical layer; no Core pathfinder.
    pub fn prepend_bridge_on_layer(
        &mut self,
        info: BridgeInfo,
        template: AsciiString,
        layer: PathfindLayerEnum,
    ) {
        self.map.geometry.bridges
            .prepend(Box::new(Bridge::new(info, template, layer)), layer);
    }

    /// Checks if the specified bridge object has just been repaired.
    pub fn is_bridge_repaired(&self, bridge_id: ObjectID) -> bool {
        if bridge_id == crate::common::INVALID_ID {
            return false;
        }
        for bridge in self.map.geometry.bridges.iter() {
            let info = bridge.get_bridge_info();
            if info.bridge_object_id == bridge_id {
                return info.damage_state_changed
                    && info.cur_damage_state != BodyDamageType::Rubble;
            }
        }
        false
    }

    /// Checks if the specified bridge object has just broken (entered rubble state).
    pub fn is_bridge_broken(&self, bridge_id: ObjectID) -> bool {
        if bridge_id == crate::common::INVALID_ID {
            return false;
        }
        for bridge in self.map.geometry.bridges.iter() {
            let info = bridge.get_bridge_info();
            if info.bridge_object_id == bridge_id {
                return info.damage_state_changed
                    && info.cur_damage_state == BodyDamageType::Rubble;
            }
        }
        false
    }
}
