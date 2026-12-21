//! W3DModelDraw Shadow = SHADOW_DECAL on the receiving terrain and draw roster.
use super::*;
use crate::game_logic::{host_enum_table_residual::SHADOW_DECAL, object::Object};
use crate::graphics::render_item::RenderItemOwner;
use crate::presentation_frame::RenderableObject;
use game_client::terrain::terrain_visual::ProjectedUnitShadow;
use game_engine::common::fast_hash::{FxHashMap, FxHashSet};
use glam::Vec2;
use ww3d_renderer_3d::rendering::wgpu_main_renderer::{FramePhase, ScopedNativePass};

fn live_shadow_object<'a>(
    world: &'a crate::game_logic::GameLogic,
    unit: &RenderableObject,
    allow_contact: bool,
) -> Option<&'a Object> {
    if !crate::graphics::selection_renderer::shadow_visible_through_shroud(
        unit.drawable_shroud,
        unit.fow_visibility,
    ) {
        return None;
    }
    let object = world.host_object(unit.id)?;
    if !unit.shadows_enabled
        && !(allow_contact && object.sinking_infantry_contact(unit.shadow_type_bits))
    {
        return None;
    }
    if unit.destroyed && object.slow_death.is_none() {
        return None;
    }
    let identity = unit.draw_playback_identity.as_ref()?;
    world
        .matches_live_draw_playback_identity(object, identity)
        .then_some(object)
}

fn shadow_layer_height(
    world: &crate::game_logic::GameLogic,
    object: &Object,
    unit: &RenderableObject,
) -> Option<Option<f32>> {
    use generals_sim::pathfinding::PathfindLayerEnum;

    let layer = PathfindLayerEnum::from_u32(object.pathfind_layer.into());
    if layer == PathfindLayerEnum::Ground {
        return Some(None);
    }
    let terrain = world.world_services.terrain().read().ok()?;
    Some(Some(
        world
            .pathfinding_system
            .grid
            .receiving_surface_height(&terrain, unit.position, layer),
    ))
}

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
    unit: &RenderableObject,
    frame: u32,
    module_index: Option<u32>,
    texture_name: &str,
    size: Vec2,
    offset: Vec2,
    layer_height: Option<f32>,
) -> ProjectedUnitShadow {
    let infantry =
        unit.stride_from_speed && unit.kind_of.contains(&crate::game_logic::KindOf::Infantry);
    ProjectedUnitShadow {
        opacity: unit.drawable_opacity(frame),
        contact_only: !unit.shadows_enabled,
        infantry_height: infantry.then_some(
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
        layer_height,
    }
}

impl RenderPipeline {
    pub(crate) fn admit_native_projected_shadows(
        &mut self,
        world: &crate::game_logic::GameLogic,
        use_shadow_decals: bool,
        read_texture: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> HashSet<u32> {
        let Some(terrain) = self.native_terrain.as_mut() else {
            return HashSet::new();
        };
        let mut shadows = Vec::new();
        let mut handled = HashSet::new();
        if use_shadow_decals && let Some(frame) = self.presentation_frame.as_ref() {
            for direct in &frame.direct_host_drawables {
                let unit = &direct.object;
                if unit.shadow_type_bits == crate::game_logic::host_enum_table_residual::SHADOW_VOLUME {
                    continue;
                }
                // A tree Draw queues its own shared decal from the terrain
                // roster. A missing decal asset cannot become a model disc.
                if direct
                    .receiving_client_template
                    .as_ref()
                    .is_some_and(|template| template.has_only_tree_draws())
                {
                    handled.insert(unit.id.0);
                    continue;
                }
                let Some((texture_name, size, offset)) = direct
                    .receiving_client_template
                    .as_ref()
                    .and_then(|template| template.projected_model_decal())
                else {
                    continue;
                };
                let Some(source) = direct.receiving_visual_draw_models.as_ref() else {
                    continue;
                };
                let mut modules = source.model_draw_shadow_module_indices().peekable();
                if modules.peek().is_none() || !direct.resident {
                    continue;
                }
                let Some(object) = live_shadow_object(world, unit, true) else {
                    continue;
                };
                // This source path owns DECAL even without a render object or
                // resident texture. C++ does not substitute a round blob.
                handled.insert(unit.id.0);
                if !size.is_finite() || size.min_element() < 0.0 || !offset.is_finite() {
                    continue;
                }
                let Some(layer_height) = shadow_layer_height(world, object, unit) else {
                    continue;
                };
                for module_index in modules {
                    shadows.push(projected_caster(
                        unit,
                        frame.frame.0,
                        Some(module_index),
                        texture_name,
                        size,
                        offset,
                        layer_height,
                    ));
                }
            }
            for unit in frame.drawable_objects() {
                if unit.shadow_type_bits != SHADOW_DECAL || handled.contains(&unit.id.0) {
                    continue;
                }
                let Some(object) = live_shadow_object(world, unit, false) else {
                    continue;
                };
                let template = &object.thing().template;
                let Some(texture_name) = template
                    .shadow_texture
                    .as_deref()
                    .filter(|name| !name.is_empty())
                else {
                    continue;
                };
                let size = Vec2::new(template.shadow_size_x, template.shadow_size_y);
                let offset = Vec2::new(template.shadow_offset_x, template.shadow_offset_y);
                if !size.is_finite() || size.min_element() <= 0.0 || !offset.is_finite() {
                    continue;
                }
                let Some(layer_height) = shadow_layer_height(world, object, unit) else {
                    continue;
                };
                shadows.push(projected_caster(
                    unit,
                    frame.frame.0,
                    None,
                    texture_name,
                    size,
                    offset,
                    layer_height,
                ));
            }
        }
        let resident = terrain.admit_projected_unit_shadows(shadows, read_texture);
        if !resident.is_empty() {
            self.forward_pass.renderer.enqueue_scoped_native_pass(
                FramePhase::DecalShadows,
                ScopedNativePass::ProjectedDecalShadows,
            );
        }
        handled.extend(resident);
        handled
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
        let mut visible_modules = FxHashSet::default();
        for item in &self.render_items {
            if item.sea_mirror_only || item.presentation_opacity <= 0.0 {
                continue;
            }
            if let RenderItemOwner::Object(id) = item.owner {
                visible.entry(id.0).or_insert(item.world_matrix);
                if let Some(module_index) = item.native_projected_shadow_module_index {
                    visible_modules.insert((id.0, module_index));
                }
            }
        }
        let poses = &mut self.native_draw_world.drawable_visual_states;
        let interpolation = &self.interpolation;
        terrain.resolve_posed_shadow_casters(|shadow, retail_infantry| {
            let Some(module_index) = shadow.module_index else {
                return Some((*visible.get(&shadow.object_id)?, shadow.size, None));
            };
            if !visible_modules.contains(&(shadow.object_id, module_index)) {
                return None;
            }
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
                pose.infantry_contacts(world)
            } else {
                None
            };
            Some((world, projected_size(shadow.size, bounds)?, contacts))
        });
    }
}
