//! Host airfield geometry, stall/runway bone poses, and aircraft predicates.

use generals_game_domain::math::PortableMath as _;
use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct HostAirfieldPPInfo {
    pub(super) parking_space: glam::Vec3,
    pub(super) parking_orientation: f32,
    pub(super) runway_prep: glam::Vec3,
    pub(super) runway_start: glam::Vec3,
    pub(super) runway_end: glam::Vec3,
    pub(super) runway_approach: glam::Vec3,
    pub(super) hangar_internal: glam::Vec3,
    pub(super) hangar_internal_orient: f32,
    pub(super) runway_takeoff_dist: f32,
}

fn std_angle_diff(a: f32, b: f32) -> f32 {
    let mut d = a - b;
    while d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    }
    while d < -std::f32::consts::PI {
        d += std::f32::consts::TAU;
    }
    d
}

/// C++ `JetAIUpdate.cpp:499-508` taxi corner (host Y-up: XZ ground).
pub(super) fn taxi_intermediate_point(info: &HostAirfieldPPInfo) -> Option<glam::Vec3> {
    let heading = (info.runway_prep.z - info.parking_space.z)
        .p_atan2(info.runway_prep.x - info.parking_space.x);
    if std_angle_diff(heading, info.parking_orientation).abs() <= std::f32::consts::PI / 128.0 {
        return None;
    }
    let ax = info.parking_space.x;
    let az = info.parking_space.z;
    let ao = info.parking_orientation;
    let cx = info.runway_prep.x;
    let cz = info.runway_prep.z;
    let co = info.parking_orientation + std::f32::consts::FRAC_PI_2;
    let bx = ax + ao.p_cos();
    let bz = az + ao.p_sin();
    let dx = cx + co.p_cos();
    let dz = cz + co.p_sin();
    let denom = (bx - ax) * (dz - cz) - (bz - az) * (dx - cx);
    if denom.abs() < 1.0e-6 {
        return None;
    }
    let r = ((az - cz) * (dx - cx) - (ax - cx) * (dz - cz)) / denom;
    Some(glam::Vec3::new(
        ax + r * (bx - ax),
        (info.parking_space.y + info.runway_prep.y) * 0.5,
        az + r * (bz - az),
    ))
}

pub(super) fn horiz_dist_sq(a: glam::Vec3, b: glam::Vec3) -> f32 {
    let dx = a.x - b.x;
    let dz = a.z - b.z;
    dx * dx + dz * dz
}

impl GameLogic {
    #[inline]
    pub(super) fn is_aircraft(object: &Object) -> bool {
        object.is_kind_of(KindOf::Aircraft) || object.identity.object_type == ObjectType::Aircraft
    }

    /// C++ `KINDOF_PRODUCED_AT_HELIPAD` — authored KindOf bit only.
    pub(crate) fn template_is_produced_at_helipad(
        template: &crate::game_logic::ThingTemplate,
    ) -> bool {
        template.is_kind_of(crate::game_logic::KindOf::ProducedAtHelipad)
    }

    pub(crate) fn object_is_produced_at_helipad(object: &Object) -> bool {
        object.is_kind_of(crate::game_logic::KindOf::ProducedAtHelipad)
            || Self::template_is_produced_at_helipad(&object.thing().template)
    }

    /// C++ ParkingPlaceBehavior::buildInfo allocates stalls in row-major order.
    fn airfield_space_row_col(
        index: usize,
        metadata: &crate::game_logic::ParkingPlaceMetadata,
    ) -> Option<(usize, usize)> {
        let cols = usize::try_from(metadata.num_cols).ok().filter(|&c| c > 0)?;
        Some((index / cols, index % cols))
    }

    fn fallback_airfield_bone_pose(
        origin: glam::Vec3,
        forward: glam::Vec3,
        right: glam::Vec3,
        col: usize,
        row: usize,
        num_cols: usize,
        num_rows: usize,
        deck: f32,
        along: f32,
        across_scale: f32,
    ) -> (glam::Vec3, f32) {
        use crate::game_logic::host_dock_contain_exit_heal::PARKING_PLACE_RUNWAY_PREP_SPACING;
        let col_center = col as f32 - (num_cols.saturating_sub(1) as f32 * 0.5);
        let row_center = row as f32 - (num_rows.saturating_sub(1) as f32 * 0.5);
        let pos = origin
            + right * (col_center * PARKING_PLACE_RUNWAY_PREP_SPACING)
            + forward * (along + row_center * PARKING_PLACE_RUNWAY_PREP_SPACING * across_scale);
        (
            glam::Vec3::new(pos.x, origin.y + deck, pos.z),
            forward.x.p_atan2(forward.z),
        )
    }

    /// C++ `calcPPInfo` from stall/runway bones + `wasInLine` start override.
    pub(super) fn calc_airfield_pp_info(
        &self,
        airfield_id: ObjectId,
        jet_id: ObjectId,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
    ) -> Option<HostAirfieldPPInfo> {
        use crate::game_logic::host_dock_contain_exit_heal::{
            PARKING_PLACE_RUNWAY_APPROACH_DIST, PARKING_PLACE_RUNWAY_PREP_SPACING,
        };
        let airfield = self.objects.get(&airfield_id)?;
        let metadata = airfield.thing().template.docking.parking_place.as_ref()?;
        let spaces = self.logistics.airfields.parking.stalls(airfield_id)?;
        let index = spaces
            .iter()
            .position(|space| space.object_id == Some(jet_id))?;
        let (row, col) = Self::airfield_space_row_col(index, metadata)?;
        let num_cols = usize::try_from(metadata.num_cols).ok().filter(|&c| c > 0)?;
        let num_rows = usize::try_from(metadata.num_rows).ok().filter(|&r| r > 0)?;
        let ((hangar, hangar_orient), (parking, parking_orient), prep, runway_start, runway_end) =
            if let Some(assets) = assets {
                let fallback = (airfield.get_position(), airfield.get_orientation());
                let pose = |bone: &str| {
                    self.query_pristine_world_bone_poses(airfield, Some(assets), bone, 0, 1, 0, 0)
                        .map(|poses| poses.into_iter().next().unwrap_or(fallback))
                        .map_err(|error| {
                            log::warn!("{} logical bone {bone}: {error}", airfield.identity.template_name);
                        })
                        .ok()
                };
                let runway = col + 1;
                let stall = row + 1;
                let hangar = pose(&format!("Runway{runway}Park{stall}Han"))?;
                let parking = pose(&format!("Runway{runway}Parking{stall}"))?;
                let (prep, _) = pose(&format!("Runway{runway}Prep{stall}"))?;
                let (start, end) = if metadata.has_runways {
                    (
                        pose(&format!("RunwayStart{runway}"))?.0,
                        pose(&format!("RunwayEnd{runway}"))?.0,
                    )
                } else {
                    (parking.0, parking.0)
                };
                (hangar, parking, prep, start, end)
            } else {
                let origin = airfield.get_position();
                let mut forward = airfield.thing().get_direction_vector();
                forward.y = 0.0;
                if forward.length_squared() < 1.0e-6 {
                    forward = glam::Vec3::new(0.0, 0.0, -1.0);
                } else {
                    forward = forward.normalize();
                }
                let right = glam::Vec3::new(forward.z, 0.0, -forward.x);
                let deck = metadata.landing_deck_height_offset;
                let (hangar, hangar_orient) = Self::fallback_airfield_bone_pose(
                    origin,
                    forward,
                    right,
                    col,
                    row,
                    num_cols,
                    num_rows,
                    deck,
                    -PARKING_PLACE_RUNWAY_PREP_SPACING,
                    0.25,
                );
                let (parking, parking_orient) = Self::fallback_airfield_bone_pose(
                    origin, forward, right, col, row, num_cols, num_rows, deck, 0.0, 0.25,
                );
                let (prep, _) = Self::fallback_airfield_bone_pose(
                    origin,
                    forward,
                    right,
                    col,
                    row,
                    num_cols,
                    num_rows,
                    deck,
                    PARKING_PLACE_RUNWAY_PREP_SPACING * 0.5,
                    0.0,
                );
                let (runway_start, _) = Self::fallback_airfield_bone_pose(
                    origin, forward, right, col, 0, num_cols, 1, deck, 0.0, 0.0,
                );
                let (runway_end, _) = Self::fallback_airfield_bone_pose(
                    origin,
                    forward,
                    right,
                    col,
                    0,
                    num_cols,
                    1,
                    deck,
                    PARKING_PLACE_RUNWAY_PREP_SPACING * 2.0,
                    0.0,
                );
                (
                    (hangar, hangar_orient),
                    (parking, parking_orient),
                    prep,
                    runway_start,
                    runway_end,
                )
            };
        let park_in_hangars = metadata.park_in_hangars;
        let mut info = HostAirfieldPPInfo {
            parking_space: if park_in_hangars { hangar } else { parking },
            parking_orientation: if park_in_hangars {
                hangar_orient
            } else {
                parking_orient
            },
            runway_prep: prep,
            runway_start,
            runway_end,
            runway_approach: runway_end
                + (runway_end - runway_start) * PARKING_PLACE_RUNWAY_APPROACH_DIST,
            hangar_internal: hangar,
            hangar_internal_orient: hangar_orient,
            runway_takeoff_dist: runway_start.distance(runway_end),
        };
        info.runway_approach.y =
            runway_end.y + metadata.approach_height + metadata.landing_deck_height_offset;
        if self.logistics.airfields.runways.slots(airfield_id).get(col)
            .is_some_and(|slot| slot.was_in_line && slot.occupant == Some(jet_id))
        {
            info.runway_start = info.runway_prep;
        }
        Some(info)
    }

    pub(super) fn heli_park01_pose(&self, airfield_id: ObjectId) -> Option<glam::Vec3> {
        let airfield = self.objects.get(&airfield_id)?;
        let deck = airfield
            .thing()
            .template
            .docking.parking_place
            .as_ref()
            .map(|metadata| metadata.landing_deck_height_offset)
            .unwrap_or(0.0);
        let mut pos = airfield.get_position();
        pos.y += deck;
        Some(pos)
    }

    /// A parking controller captured before position callbacks is a lifetime,
    /// not merely an ObjectId. Queued-dead controllers retain that lifetime.
    pub(super) fn airfield_producer_is_current(&self, id: ObjectId, birth: &std::sync::Weak<()>) -> bool {
        self.objects.get(&id).is_some_and(|object| {
            std::sync::Weak::ptr_eq(
                birth,
                &std::sync::Arc::downgrade(&object.display.visual_draw_identity_token),
            )
        })
    }

    pub(super) fn locomotor_surfaces_at(&self, pos: glam::Vec3) -> u32 {
        let grid = &self.pathfinding_system.grid;
        let cell = grid.world_to_grid(pos);
        if !grid.is_valid_pos(cell) {
            return 0;
        }
        crate::game_logic::locomotor_bootstrap::valid_locomotor_surfaces_for_cell_type(
            grid.cell_type(cell),
        )
    }
}
