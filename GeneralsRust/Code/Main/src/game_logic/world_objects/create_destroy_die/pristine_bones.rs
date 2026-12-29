//! Pristine source-local and world-space bone queries for `GameLogic`.

use generals_game_domain::math::PortableMath as _;
use super::*;

/// Resolve pristine source-local C++ Z-up bone transforms from this world's
/// receiving Draw definitions and immutable asset service.
fn query_pristine_local_bones(
    world: &GameLogic,
    parent: &Object,
    assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
    prefix: &str,
    start: i32,
    limit: usize,
    condition_clear: u128,
    condition_set: u128,
) -> Result<Vec<glam::Mat4>, String> {
    if !parent.display.visuals.has_drawable {
        return Ok(Vec::new());
    }
    let assets = assets.ok_or("receiving pristine asset service unavailable")?;
    let name = crate::presentation_frame::current_object_visual_template(parent);
    let drawings = world
        .definitions.templates
        .get(&name)
        .and_then(|template| template.receiving_draw_models_ref())
        .or_else(|| {
            (name == parent.get_template().name)
                .then(|| parent.get_template().receiving_draw_models_ref())
                .flatten()
        })
        .ok_or("receiving pristine Draw definitions unavailable")?;
    let local_team = world
        .local_player_id()
        .and_then(|id| world.get_player(id))
        .map(|player| player.team)
        .filter(|team| *team != Team::Neutral)
        .unwrap_or(Team::USA);
    let first_detected = parent
        .contained_unit_ids()
        .first()
        .and_then(|id| world.host_object(*id))
        .is_some_and(|object| object.status.detected);
    let hide = parent
        .work.building_data
        .as_ref()
        .is_some_and(|building| building.hide_garrisoned_state)
        && !first_detected
        && parent.team != local_team;
    let occupancy = world
        .host_authoritative_occupant_count(parent.id)
        .unwrap_or_else(|| {
            parent
                .work.building_data
                .as_ref()
                .map_or(parent.transit.occupants.len(), |building| {
                    building.garrisoned_units.len()
                })
                .min(u16::MAX as usize) as u16
        });
    let weather = (
        world.weather_state().is_snowy() && world.lighting_rules().force_models_to_follow_weather,
        matches!(
            world.lighting_rules().time_of_day,
            game_engine::common::ini::ini_game_data::TimeOfDay::Night
        ),
    );
    let facts = crate::presentation_frame::object_native_draw_observation(
        parent,
        world.timing.frame,
        weather,
        hide,
        occupancy,
    );
    let source = crate::assets::pristine_bones::PristineBoneSource {
        drawings,
        condition_bits: (facts.condition_bits & !condition_clear) | condition_set,
        mesh_scale: parent.display.appearance.drawable_instance_scale,
    };
    assets.pristine_bones_for_draws(&source, prefix, start, limit)
}

impl GameLogic {
    /// Source-local pristine bone transforms, in the original Z-up basis.
    pub(crate) fn query_pristine_local_bone_transforms(
        &self,
        parent: &Object,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
        prefix: &str,
        start: i32,
        limit: usize,
        condition_clear: u128,
        condition_set: u128,
    ) -> Result<Vec<glam::Mat4>, String> {
        query_pristine_local_bones(
            self,
            parent,
            assets,
            prefix,
            start,
            limit,
            condition_clear,
            condition_set,
        )
    }

    /// C++ Object::getSingleLogicalBonePosition and Drawable pristine bone
    /// queries. Empty means a genuine miss (or no Drawable); unavailable
    /// receiving content is an error. The caller chooses whether a miss uses
    /// the original Object pose, as Object.cpp:5997-6003 specifies.
    pub(crate) fn query_pristine_world_bone_poses(
        &self,
        parent: &Object,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
        prefix: &str,
        start: i32,
        limit: usize,
        condition_clear: u128,
        condition_set: u128,
    ) -> Result<Vec<(Vec3, f32)>, String> {
        let transforms = query_pristine_local_bones(
            self,
            parent,
            assets,
            prefix,
            start,
            limit,
            condition_clear,
            condition_set,
        )?;
        let world = parent.get_transform_matrix();
        Ok(transforms
            .into_iter()
            .map(|local| {
                // C++ is Z-up; Main is Y-up. Conjugating the full local matrix
                // by the Y/Z basis swap gives these position and first-column
                // vectors. Get_Z_Rotation uses atan2(Row[1][0], Row[0][0]).
                let point = local.w_axis;
                let axis = local.x_axis;
                let position = world.transform_point3(Vec3::new(point.x, point.z, point.y));
                let x_axis = world.transform_vector3(Vec3::new(axis.x, axis.z, axis.y));
                (position, x_axis.z.p_atan2(x_axis.x))
            })
            .collect())
    }

    /// Optional gameplay attachments use their caller's fallback when the
    /// receiving Drawable or model has no usable pose for the requested bone.
    pub(in crate::game_logic) fn optional_pristine_world_bone_positions(
        &self,
        parent: &Object,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
        prefix: &str,
        start: i32,
        limit: usize,
        (condition_clear, condition_set): (u128, u128),
    ) -> Option<Vec<Vec3>> {
        let assets = assets?;
        match self.query_pristine_world_bone_poses(
            parent,
            Some(assets),
            prefix,
            start,
            limit,
            condition_clear,
            condition_set,
        ) {
            Ok(poses) => Some(poses.into_iter().map(|(position, _)| position).collect()),
            Err(error) => {
                log::debug!("{}: pristine bone {prefix}: {error}", parent.identity.template_name);
                None
            }
        }
    }

    pub(in crate::game_logic) fn optional_pristine_world_bone_position(
        &self,
        parent: &Object,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
        bone: &str,
    ) -> Option<Vec3> {
        if bone.is_empty() {
            return None;
        }
        self.optional_pristine_world_bone_positions(parent, assets, bone, 0, 1, (0, 0))?
            .into_iter()
            .next()
    }
}
