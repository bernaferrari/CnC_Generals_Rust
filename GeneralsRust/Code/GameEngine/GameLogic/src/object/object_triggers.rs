//! Split-out inherent `triggers, position, transform, pathfind layer` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.


use super::*;
use generals_game_domain::math::PortableMath as _;

// Matrix3D.cpp:226 / WWMath::Atan2 promotes both float components to the
// double libm call and casts its result back to float. atan2f can differ by
// one ULP even at the signed -PI boundary.

// Common/System/GameCommon.cpp27-42: -PI belongs to the +PI boundary.
// Callers admitting saved input validate finite/canonical angles first.

impl ObjectPose {
    pub(super) fn new(geometry: GeometryInfo) -> Self {
        Self {
            matrix: Matrix3D::from_translation(geometry.position)
                * Matrix3D::from_rotation_z(geometry.angle),
            geometry,
            health_box_offset: Coord3D::new(0.0, 0.0, 0.0),
            layer: PathfindLayerEnum::Ground,
        }
    }
}

impl Object {
    /// Get unit direction vector in 2D (x, y) based on the object's facing angle.
    /// Returns (cos(angle), sin(angle)) representing the forward direction.
    /// C++ Reference: Object::getUnitDirectionVector2D
    pub(crate) fn get_unit_direction_vector_2d(&self) -> (f32, f32) {
        let angle = self.pose.geometry.angle;
        (angle.p_cos(), angle.p_sin())
    }

    /// Inert factory construction: install pose without admitting effects.
    pub(crate) fn set_prepared_position(&mut self, position: &Coord3D) {
        self.pose.matrix.w_axis = position.extend(1.0);
        self.pose.geometry.position = *position;
    }

    /// Get object position
    pub fn get_position(&self) -> &Coord3D {
        &self.pose.geometry.position
    }

    /// Get object orientation (radians)
    pub fn get_orientation(&self) -> Real {
        self.pose.geometry.angle
    }

    /// Tiny fudge so "on ground" (z ~= layer height) is not treated as airborne.
    /// C++ Thing::isAboveTerrain uses `getHeightAboveTerrain() > 0.0f`.
    pub(crate) const ABOVE_TERRAIN_SLOP: Real = 0.0;

    /// Get height above the terrain.
    pub(crate) fn get_height_above_terrain(&self) -> Real {
        self.pose.geometry.height_above_terrain
    }

    /// C++ Object::calculateHeightAboveTerrain (Object.cpp:2751).
    pub(crate) fn calculate_height_above_terrain(&self) -> Real {
        let pos = self.get_position();
        let Some(world) = self.observation_services() else {
            return pos.z;
        };
        let Ok(terrain) = world.terrain().try_read() else {
            // A terrain callback can hold this world's write loan. Reuse the
            // actor's last accepted sample until that callback releases it.
            return self.get_height_above_terrain();
        };
        let ground = crate::helpers::TheTerrainLogic::get_layer_height_in(
            &terrain,
            pos.x,
            pos.y,
            self.pose.layer,
        );
        pos.z - ground
    }

    /// Returns true if the object is well above the ground plane. Matches the C++ helper used
    /// by crates to prevent airborne pickups.
    pub(crate) fn is_significantly_above_terrain(&self) -> bool {
        crate::object::die::is_significantly_above_terrain_height(
            self.get_height_above_terrain(),
            crate::object::die::current_gravity(),
        )
    }

    /// Returns true if the object is currently treated as airborne.
    /// C++ Object.cpp:3336 — current AI locomotor legal AIR surfaces, never
    /// the AirborneTarget altitude/status bit.
    pub fn is_using_airborne_locomotor(&self) -> bool {
        self.get_ai_update_interface()
            .and_then(|ai| {
                ai.lock().ok().map(|guard| {
                    crate::object::contain::transport_contain::selected_locomotor_is_airborne(
                        &*guard,
                    )
                })
            })
            .unwrap_or(false)
    }

    /// C++ `Object::isOffMap` — the private OFF_MAP status bit, updated by
    /// the transform paths and `friend_notifyOfNewMapBoundary`.
    pub(crate) fn is_off_map(&self) -> bool {
        self.flags.private & (ObjectPrivateStatusBits::OffMap as u8) != 0
    }

    //=========================================================================
    // Object API helpers used by behaviors
    //=========================================================================

    /// Check if object is above terrain (not on ground).
    ///
    /// C++ Thing.h: `isAboveTerrain() { return getHeightAboveTerrain() > 0.0f; }`
    /// Object overrides height via layer (bridges): `z > ground/layer height + slop`.
    pub fn is_above_terrain(&self) -> bool {
        self.calculate_height_above_terrain() > Self::ABOVE_TERRAIN_SLOP
    }

    //=========================================================================
    // Object API helpers used by modules
    //=========================================================================

    /// C++ `Object::getLayer` (Object.h:380).
    pub(crate) fn get_layer(&self) -> PathfindLayerEnum {
        self.pose.layer
    }
}

#[cfg(test)]
mod observation_tests {
    use super::*;
    use crate::system::engine_stores::{new_world_services, with_world_services};
    use std::sync::atomic::Ordering;

    #[test]
    fn same_id_peer_cannot_supply_trigger_time_terrain_or_visibility() {
        let owner = new_world_services();
        let peer = new_world_services();
        let mut object = Object::new_raw(
            Arc::new(DefaultThingTemplate::new("Observer".to_owned())),
            41,
            ObjectStatusMaskType::none(),
            None,
        );
        object.bind_owner_world_for_test(&owner);
        owner.shroud().lock().unwrap().mark_host_object_seen(1, 41);
        peer.shroud().lock().unwrap().mark_host_object_seen(2, 41);
        let zone = PolygonTrigger::new(
            7,
            "OwnerZone".into(),
            vec![
                ICoord3D::new(0, 0, 0),
                ICoord3D::new(10, 0, 0),
                ICoord3D::new(10, 10, 0),
                ICoord3D::new(0, 10, 0),
            ],
        );
        owner
            .terrain()
            .write()
            .unwrap()
            .regions_mut()
            .add_trigger(zone.clone());
        owner
            .session_flags()
            .in_update_frame_plus_one
            .store(8, Ordering::Relaxed);
        object.set_prepared_position(&Coord3D::new(5., 5., 0.));
        with_world_services(&peer, || {
            let mut changes = Vec::new();
            object.set_trigger_area_flags_with_context(None, &mut |id| changes.push(id));
            assert_eq!(changes, [41]);
            assert!(object.did_enter(&zone));
            owner
                .session_flags()
                .in_update_frame_plus_one
                .store(10, Ordering::Relaxed);
            assert!(!object.did_enter(&zone));
            object.update_visibility_for_all_players(0).unwrap();
            assert!(object.is_visible_to_player(1));
            assert!(!object.is_visible_to_player(2));
            drop(owner);
            assert!(object.set_position(&Coord3D::new(20., 20., 0.)).is_err());
            assert_eq!(*object.get_position(), Coord3D::new(5., 5., 0.));
            assert!(object.update_visibility_for_all_players(10).is_err());
            assert!(!object.did_enter_or_exit());
        });
    }
}
