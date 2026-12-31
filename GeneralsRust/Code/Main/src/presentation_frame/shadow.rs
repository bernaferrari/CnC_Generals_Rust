//! Shadow ownership follows the same frozen drawable that supplies the mesh.
//! W3DModelDraw::allocateShadows, Drawable::setShadowsEnabled.
use super::{PresentationDirectHostDrawable, PresentationObjectShroudStatus, RenderableObject};
use crate::game_logic::host_enum_table_residual::{SHADOW_DECAL, SHADOW_NONE, SHADOW_VOLUME};
use glam::Vec2;
use std::sync::Arc;

/// Additional receiver facts that are not part of the saved Drawable.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ShadowReceiver {
    pub layer_height: Option<f32>,
    pub slow_death: bool,
    pub contact_only: bool,
    pub named: Option<Arc<ShadowDecal>>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct ShadowDecal {
    pub modules: Box<[u32]>,
    pub texture: String,
    pub size: Vec2,
    pub offset: Vec2,
}

impl ShadowDecal {
    pub fn from_template(template: &crate::game_logic::ThingTemplate) -> Option<Arc<Self>> {
        let name = template
            .draw.shadow_texture
            .as_deref()
            .filter(|s| !s.is_empty())?;
        let size = Vec2::new(template.draw.shadow_size_x, template.draw.shadow_size_y);
        let offset = Vec2::new(template.draw.shadow_offset_x, template.draw.shadow_offset_y);
        (size.is_finite() && size.min_element() > 0. && offset.is_finite()).then(|| {
            Arc::new(Self {
                modules: Box::default(),
                texture: name.to_owned(),
                size,
                offset,
            })
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum ShadowSource {
    #[default]
    Hidden,
    Volume,
    TerrainTree,
    Decal(Arc<ShadowDecal>),
    Footprint,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct UnitShadow {
    pub source: ShadowSource,
    pub layer_height: Option<f32>,
    pub contact_only: bool,
    pub infantry: bool,
}

/// C++ `W3DVolumetricShadowManager::addShadow` (`W3DVolumetricShadow.cpp:3868`):
/// `ShadowSizeX` on a `SHADOW_VOLUME` object is the minimum sun elevation angle
/// in degrees (`m_shadowLengthScale = tan(deg * PI / 180)`).
fn shadow_length_scale_for_degrees(degrees: f32) -> f32 {
    if degrees.is_finite() && degrees > 0.0 && degrees < 89.9 {
        degrees.to_radians().tan()
    } else if degrees.is_finite() && degrees >= 89.9 {
        89.9_f32.to_radians().tan()
    } else {
        0.0
    }
}

/// Objects whose meshes cast stencil shadow volumes this frame (live,
/// shadows enabled, not fogged or shrouded, template `SHADOW_VOLUME`),
/// mapped to their C++ `m_shadowLengthScale` (`tan(ShadowSizeX_deg)`).
pub(super) fn volume_shadow_caster_ids(
    inputs: &[super::UnitRenderInput],
) -> std::collections::HashMap<crate::game_logic::ObjectId, f32> {
    inputs
        .iter()
        .filter(|u| matches!(u.shadow.source, ShadowSource::Volume))
        .map(|u| (u.id, shadow_length_scale_for_degrees(u.shadow_size_x)))
        .collect()
}

/// Templates repeat throughout a formation. Compile texture, geometry and
/// module order once per receiving definition within this frame.
#[derive(Default)]
pub(super) struct ShadowCatalog<'a> {
    models: game_engine::common::fast_hash::FxHashMap<
        &'a str,
        (&'a PresentationDirectHostDrawable, Option<ShadowSource>),
    >,
}

fn direct_source(row: &PresentationDirectHostDrawable) -> Option<ShadowSource> {
    let template = row.receiving_client_template.as_ref()?;
    if template.has_only_tree_draws() {
        return Some(if template.has_only_shadowless_tree_draws() {
            ShadowSource::Hidden
        } else {
            ShadowSource::TerrainTree
        });
    }
    #[cfg(feature = "game_client")]
    {
        let (texture, size, offset) = template.projected_model_decal()?;
        let modules: Box<[_]> = row
            .receiving_visual_draw_models
            .as_ref()?
            .model_draw_shadow_module_indices()
            .collect();
        if modules.is_empty() {
            return None;
        }
        // Zero dimensions are supplied later by the installed model bounds.
        if !size.is_finite() || size.min_element() < 0.0 || !offset.is_finite() {
            return Some(ShadowSource::Hidden);
        }
        Some(ShadowSource::Decal(Arc::new(ShadowDecal {
            modules,
            texture: texture.to_owned(),
            size,
            offset,
        })))
    }
    #[cfg(not(feature = "game_client"))]
    None
}

impl<'a> ShadowCatalog<'a> {
    fn model(&mut self, row: &'a PresentationDirectHostDrawable) -> Option<ShadowSource> {
        let (owner, source) = self
            .models
            .entry(&row.visual_template_name)
            .or_insert_with(|| (row, direct_source(row)));
        // Editor/preview rows can share a name with a different definition.
        if owner.receiving_client_template != row.receiving_client_template
            || owner.receiving_visual_draw_models.as_ref().map(Arc::as_ptr)
                != row.receiving_visual_draw_models.as_ref().map(Arc::as_ptr)
        {
            return direct_source(row);
        }
        source.clone()
    }

    pub(super) fn resolve(
        &mut self,
        object: &RenderableObject,
        direct: Option<&'a PresentationDirectHostDrawable>,
        opacity: f32,
    ) -> UnitShadow {
        let receiver = &object.visual.shadow.receiver;
        let shroud = object.vision.drawable_shroud;
        let bits = object.visual.shadow.type_bits;
        let enhanced = object.motion.stride_from_speed;
        let sinking_hull = enhanced && object.motion.buoyancy.sink_since.is_some();
        // GameClient.cpp:694 hides shadows from Fogged onward.
        if bits == SHADOW_NONE
            || (!object.visual.shadow.enabled && !receiver.contact_only)
            || opacity <= 0.
            || (object.destroyed && !receiver.slow_death && !sinking_hull)
            || (shroud.lifetime.is_direct_host_object()
                && shroud.raw_status as u8 >= PresentationObjectShroudStatus::Fogged as u8)
            || object.vision.fow_visibility.fully_obscures_drawable()
        {
            return UnitShadow::default();
        }
        let source = if bits & SHADOW_VOLUME != 0 {
            if !object.visual.shadow.enabled || (object.destroyed && !sinking_hull) {
                return UnitShadow::default();
            }
            ShadowSource::Volume
        } else if let Some(source) = direct.and_then(|row| self.model(row)) {
            source
        } else if receiver.contact_only {
            return UnitShadow::default();
        } else if bits == SHADOW_DECAL
            && let Some(named) = &receiver.named
        {
            ShadowSource::Decal(Arc::clone(named))
        } else {
            ShadowSource::Footprint
        };
        UnitShadow {
            source,
            layer_height: receiver.layer_height,
            contact_only: receiver.contact_only,
            infantry: enhanced
                && object
                    .kind_of
                    .contains(&crate::game_logic::KindOf::Infantry),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, KindOf, ObjectId, Team, ThingTemplate};
    use crate::presentation_frame::{PresentationFrame, PresentationObjectShroudStatus};
    use generals_sim::pathfinding::PathfindLayerEnum;
    use glam::Vec3;

    fn wall_frame(height: f32, texture: &str) -> (GameLogic, PresentationFrame, ObjectId) {
        let mut world = GameLogic::new();
        let grid = &mut world.pathfinding_system.grid;
        *grid = crate::game_logic::pathfinding::PathfindingGrid::new(100., 100., 10.);
        grid.set_wall_height(height);
        grid.add_wall_piece(1, Vec3::new(50., 0., 50.), 0., 40., 40.);
        grid.allocate_and_classify_wall_layer();
        let mut template = ThingTemplate::new("Watchman");
        template.set_health(50.);
        template.add_kind_of(KindOf::Infantry);
        template.draw.shadow_type = SHADOW_DECAL;
        template.draw.shadow_texture = Some(texture.into());
        template.draw.shadow_size_x = 8.;
        template.draw.shadow_size_y = 6.;
        world.definitions.templates.insert(template.name.clone(), template);
        let id = world
            .create_object("Watchman", Team::USA, Vec3::new(50., height, 50.))
            .unwrap();
        world.host_object_mut(id).unwrap().motion.pathfind_layer = PathfindLayerEnum::Wall as u8;
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let actor = frame.objects.iter_mut().find(|o| o.id == id).unwrap();
        actor.vision.fow_visibility = crate::fow_rendering::ObjectVisibility::FULLY_VISIBLE;
        actor.vision.drawable_shroud.raw_status = PresentationObjectShroudStatus::Clear;
        (world, frame, id)
    }

    #[test]
    fn shadow_binding_survives_world_replacement_without_crossing_floors() {
        let (mut first, frame, id) = wall_frame(21., "first");
        let (_, second, peer_id) = wall_frame(35., "second");
        assert_eq!(id, peer_id);
        first.pathfinding_system.grid.set_wall_height(99.);
        first.host_object_mut(id).unwrap().motion.pathfind_layer = PathfindLayerEnum::Ground as u8;
        drop(first);
        for (frozen, height, texture) in [
            (&frame, 21., "first"),
            (&second, 35., "second"),
            (&frame, 21., "first"),
        ] {
            let rows = frozen.unit_render_inputs();
            let unit = rows.iter().find(|u| u.id == id).unwrap();
            assert_eq!(unit.shadow_ground_y, height);
            assert_eq!(unit.shadow.layer_height, Some(height));
            let ShadowSource::Decal(source) = &unit.shadow.source else {
                panic!("missing decal")
            };
            assert_eq!(source.texture, texture);
        }
    }

    #[test]
    fn hidden_or_retired_mesh_cannot_leave_a_second_caster_in_the_direct_roster() {
        let (_, mut frame, id) = wall_frame(21., "retired");
        let actor = frame.objects.iter_mut().find(|o| o.id == id).unwrap();
        actor.visual.opacity.explicit_opacity = 0.;
        let rows = frame.unit_render_inputs();
        assert_eq!(rows.iter().filter(|r| r.id == id).count(), 1);
        assert_eq!(
            rows.iter().find(|r| r.id == id).unwrap().shadow.source,
            ShadowSource::Hidden
        );
        let actor = frame.objects.iter_mut().find(|o| o.id == id).unwrap();
        actor.visual.opacity.explicit_opacity = 1.;
        actor.vision.drawable_shroud.raw_status = PresentationObjectShroudStatus::Fogged;
        let rows = frame.unit_render_inputs();
        assert_eq!(
            rows.iter().find(|r| r.id == id).unwrap().shadow.source,
            ShadowSource::Hidden
        );
    }
}
