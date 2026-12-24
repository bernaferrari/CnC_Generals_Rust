//! W3DModelDraw Shadow = SHADOW_DECAL on the receiving terrain and draw roster.
use super::*;
use crate::graphics::render_item::RenderItemOwner;
use crate::presentation_frame::{ShadowSource, UnitRenderInput};
use game_client::terrain::terrain_visual::ProjectedUnitShadow;
use game_engine::common::fast_hash::FxHashMap;
use glam::Vec2;
use ww3d_renderer_3d::rendering::wgpu_main_renderer::{FramePhase, ScopedNativePass};

fn projected_size(authored: Vec2, bounds: Option<Vec2>) -> Option<Vec2> {
    let mut size = authored;
    if size.x == 0.0 {
        size.x = bounds?.x;
    }
    if size.y == 0.0 {
        size.y = bounds?.y;
    }
    (size.is_finite() && size.min_element() > 0.0).then_some(size)
}

fn projected_caster(
    unit: &UnitRenderInput,
    module_index: Option<u32>,
    texture_name: &str,
    size: Vec2,
    offset: Vec2,
) -> ProjectedUnitShadow {
    ProjectedUnitShadow {
        opacity: unit.presentation_opacity,
        contact_only: unit.shadow.contact_only,
        infantry_height: unit.shadow.infantry.then_some(
            unit.max_height_above_position
                .max(0.6 * size.min_element())
                .max(1.),
        ),
        joints: None,
        object_id: unit.id.0,
        module_index,
        texture_name: texture_name.to_owned(),
        size,
        offset,
        transform: Mat4::from_translation(unit.position),
        layer_height: unit.shadow.layer_height,
    }
}

impl RenderPipeline {
    pub(crate) fn admit_native_projected_shadows(
        &mut self,
        use_shadow_decals: bool,
        read_texture: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> bool {
        let Some(terrain) = self.native_terrain.as_mut() else {
            return false;
        };
        let mut shadows = Vec::new();
        if use_shadow_decals && let Some(frame) = self.presentation_frame.as_ref() {
            let inputs = frame.unit_render_inputs_shared();
            for unit in inputs.iter() {
                let ShadowSource::Decal(decal) = &unit.shadow.source else {
                    continue;
                };
                let mut queue = |module| {
                    shadows.push(projected_caster(
                        unit,
                        module,
                        &decal.texture,
                        decal.size,
                        decal.offset,
                    ))
                };
                if decal.modules.is_empty() {
                    queue(None);
                } else {
                    for &module in &decal.modules {
                        queue(Some(module));
                    }
                }
            }
        }
        if !terrain
            .stage_projected_unit_shadows(shadows, read_texture)
            .is_empty()
        {
            self.forward_pass.renderer.enqueue_scoped_native_pass(
                FramePhase::DecalShadows,
                ScopedNativePass::ProjectedDecalShadows,
            );
        }
        true
    }

    pub(super) fn synchronize_native_projected_shadow_casters(&mut self) {
        let Some(terrain) = self
            .native_terrain
            .as_mut()
            .filter(|terrain| terrain.has_projected_unit_shadow_inputs())
        else {
            return;
        };
        // Wait for the final receiver-side direct scene decisions. A source
        // model removed there cannot cast through a sibling module, debug
        // fallback, or later RenderBridge/ghost item with the same actor ID.
        let mut visible = FxHashMap::default();
        for item in &self.render_items {
            if item.sea_mirror_only || item.presentation_opacity <= 0.0 {
                continue;
            }
            if let RenderItemOwner::Object(id) = item.owner {
                visible.entry((id.0, None)).or_insert(item);
                if let Some(module) = item.native_projected_shadow_module_index {
                    visible.entry((id.0, Some(module))).or_insert(item);
                }
            }
        }
        let poses = &mut self.native_draw_world.drawable_visual_states;
        let interpolation = &self.interpolation;
        let soldiers = &self.soldiers;
        terrain.resolve_posed_shadow_casters(|shadow, retail_infantry| {
            let item = visible.get(&(shadow.object_id, shadow.module_index))?;
            // The displayed model owns camouflage, material and retirement fades.
            shadow.opacity = item.presentation_opacity;
            let Some(module_index) = shadow.module_index else {
                return Some((item.world_matrix, shadow.size, None));
            };
            let state =
                poses.get_mut(&(NativeDrawOwnerId::Actor(shadow.object_id), module_index))?;
            let installed_draw_pose::InstalledDrawObject::Ready(pose) =
                &mut state.installed_draw_pose
            else {
                return None;
            };
            let bounds = (shadow.size.x == 0.0 || shadow.size.y == 0.0)
                .then(|| pose.constructor_projected_decal_size())
                .flatten();
            // W3DProjectedShadowManager::queueDecal reads Get_Transform()
            // from the displayed object. Apply the same root correction as
            // the visible meshes without advancing the stored animation pose.
            let world =
                interpolation.projected_shadow_world(ObjectID(shadow.object_id), pose.world);
            let contacts = if shadow.infantry_height.is_some()
                || (retail_infantry && shadow.offset == Vec2::ZERO)
            {
                soldiers.contacts((ObjectID(shadow.object_id), module_index))
                    .or_else(|| pose.infantry_contacts(world))
            } else {
                None
            };
            Some((world, projected_size(shadow.size, bounds)?, contacts))
        });
    }
}
