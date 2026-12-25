//! Object vision / shroud / map-boundary helpers (C++ Object.cpp).
//!
//! Split from `object_vision.rs` so new C++-parity logic does not grow that
//! file and `object.rs` only needs `mod vision`.

#![allow(unused_imports)]

use super::object_impl_imports::*;
use super::*;
use crate::common::RadarPriorityType;

impl Object {
    /// C++ `Object::getShroudClearingRange` (Object.cpp:5128-5156).
    pub fn get_shroud_clearing_range(&self) -> Real {
        if self.test_status(ObjectStatusTypes::UnderConstruction) {
            return self.get_geometry_info().get_bounding_circle_radius();
        }
        self.shroud_clearing_range
    }

    /// C++ `Object::setShroudClearingRange` (Object.cpp:5159-5191).
    pub fn set_shroud_clearing_range(&mut self, range: Real) {
        let range = range.max(0.0);
        if range == self.shroud_clearing_range {
            return;
        }
        self.shroud_clearing_range = range;
        let pos = *self.get_position();
        if pos.x != 0.0 || pos.y != 0.0 || pos.z != 0.0 {
            self.handle_partition_cell_maintenance();
        }
    }

    /// The saved C++ private bit is updated at transform and boundary phases.
    pub(crate) fn refresh_off_map_status(&mut self, extent: &crate::common::Region3D) {
        if extent.is_in_region_no_z(self.get_position()) {
            self.private_status &= !(ObjectPrivateStatusBits::OffMap as u8);
        } else {
            self.private_status |= ObjectPrivateStatusBits::OffMap as u8;
        }
    }

    /// C++ `Object::getShroudedStatus` (Object.cpp:1778-1788).
    pub fn get_shrouded_status(&self, player_index: i32) -> ObjectShroudStatus {
        if self.is_kind_of(KindOf::AlwaysVisible) {
            return ObjectShroudStatus::Clear;
        }
        // C++ garrisoned / unregistered objects have no PartitionData → CLEAR.
        if self.get_container_id().is_some() {
            return ObjectShroudStatus::Clear;
        }
        if let Some(data) = &self.partition_data {
            return data.get_shrouded_status(player_index, self);
        }
        ObjectShroudStatus::Clear
    }

    /// C++ `getControllingPlayer()->getRelationship(currentPlayer->getDefaultTeam())`.
    pub(super) fn controller_relationship_to_player_default_team(
        controller: &Player,
        current_player: &Player,
    ) -> Relationship {
        match current_player.get_default_team() {
            Some(team) => match team.read() {
                Ok(team_guard) => controller.get_relationship_with_team(&team_guard),
                Err(_) => Relationship::Neutral,
            },
            None => Relationship::Neutral,
        }
    }
}
