use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum FramePaletteKind {
    FrozenDraw,
    HierarchyBind,
    HmodelBind(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum FramePaletteClip<'a> {
    None,
    Local(usize),
    Companion(usize, &'a str),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FramePaletteKey<'a> {
    model: &'a str,
    kind: FramePaletteKind,
    clip: FramePaletteClip<'a>,
    sample: Option<u32>,
}

struct ControlledPaletteEntry<'a> {
    key: FramePaletteKey<'a>,
    controls: Vec<(i32, [u32; 16])>,
    palette: Option<Arc<Vec<Mat4>>>,
}

#[derive(Default)]
pub(super) struct FramePaletteCache<'a> {
    plain: game_engine::common::fast_hash::FxHashMap<FramePaletteKey<'a>, Option<Arc<Vec<Mat4>>>>,
    controlled: game_engine::common::fast_hash::FxHashMap<u64, Vec<ControlledPaletteEntry<'a>>>,
}

// Companion clips already carry the motion. Use the exact HTree sample
// without a model lookup on cache hits. Local clips require the model to
// distinguish raw from interpolated data, so preserve their timestamp bits.
fn palette_sample(item: &RenderItem) -> Option<u32> {
    match &item.animation_binding {
        Some(crate::assets::W3dAnimationBinding::Companion { animation, .. }) => {
            animation.pose_sample_key(item.animation_frame)
        }
        Some(_) => Some(item.animation_frame.to_bits()),
        None => None,
    }
}

fn frame_palette_clip(
    binding: Option<&crate::assets::W3dAnimationBinding>,
) -> FramePaletteClip<'_> {
    use crate::assets::W3dAnimationBinding;
    match binding {
        None => FramePaletteClip::None,
        Some(W3dAnimationBinding::Local { index }) => FramePaletteClip::Local(*index),
        Some(W3dAnimationBinding::Companion {
            identity,
            animation,
        }) => FramePaletteClip::Companion(Arc::as_ptr(animation) as usize, identity.as_str()),
    }
}

fn controls_match_bits(raw: &[(i32, Mat4)], bits: &[(i32, [u32; 16])]) -> bool {
    raw.len() == bits.len()
        && raw
            .iter()
            .zip(bits.iter())
            .all(|((ri, rm), (bi, bm))| ri == bi && rm.to_cols_array().map(f32::to_bits) == *bm)
}

impl<'a> FramePaletteCache<'a> {
    pub(super) fn resolve<'model, F>(
        &mut self,
        item: &'a RenderItem,
        resolve_model: F,
    ) -> Option<Arc<Vec<Mat4>>>
    where
        F: FnMut(&str) -> Option<&'model crate::assets::W3DModel>,
    {
        let (key, use_controls) = match &item.bone_palette_source {
            RenderItemBonePaletteSource::HmodelBindPose {
                source_model_cache_key,
                hmodel_index,
            } => (
                FramePaletteKey {
                    model: source_model_cache_key.as_str(),
                    kind: FramePaletteKind::HmodelBind(*hmodel_index),
                    clip: FramePaletteClip::None,
                    sample: None,
                },
                false,
            ),
            RenderItemBonePaletteSource::FrozenDrawState => {
                if item.animation_binding.is_none() && item.capture_bone_controls.is_empty() {
                    return None;
                }
                (
                    FramePaletteKey {
                        model: item.model_name.as_str(),
                        kind: FramePaletteKind::FrozenDraw,
                        clip: frame_palette_clip(item.animation_binding.as_ref()),
                        sample: palette_sample(item),
                    },
                    !item.capture_bone_controls.is_empty(),
                )
            }
            RenderItemBonePaletteSource::HierarchyBindPose => (
                FramePaletteKey {
                    model: item.model_name.as_str(),
                    kind: FramePaletteKind::HierarchyBind,
                    clip: frame_palette_clip(item.animation_binding.as_ref()),
                    sample: palette_sample(item),
                },
                !item.capture_bone_controls.is_empty(),
            ),
        };
        if !use_controls {
            return match self.plain.entry(key) {
                std::collections::hash_map::Entry::Occupied(hit) => hit.get().clone(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let computed = ForwardPass::sample_bone_palette_for_item_with_model_resolver(
                        item,
                        resolve_model,
                    ).map(Arc::new);
                    let out = computed.clone();
                    slot.insert(computed);
                    out
                }
            };
        }
        use std::hash::{BuildHasher, Hash, Hasher};
        let mut hasher = game_engine::common::fast_hash::FxBuildHasher::default().build_hasher();
        key.hash(&mut hasher);
        item.capture_bone_controls.len().hash(&mut hasher);
        for (idx, mat) in &item.capture_bone_controls {
            idx.hash(&mut hasher);
            for value in mat.to_cols_array() {
                value.to_bits().hash(&mut hasher);
            }
        }
        let bucket = hasher.finish();
        let entries = self.controlled.entry(bucket).or_default();
        if let Some(hit) = entries.iter().find(|entry| {
            entry.key == key && controls_match_bits(&item.capture_bone_controls, &entry.controls)
        }) {
            return hit.palette.clone();
        }
        let computed =
            ForwardPass::sample_bone_palette_for_item_with_model_resolver(item, resolve_model).map(Arc::new);
        let controls = item
            .capture_bone_controls
            .iter()
            .map(|(idx, mat)| (*idx, mat.to_cols_array().map(f32::to_bits)))
            .collect();
        entries.push(ControlledPaletteEntry {
            key,
            controls,
            palette: computed.clone(),
        });
        computed
    }
}

impl ForwardPass {
    /// Produce the GPU palette from the exact binding frozen on the render
    /// item. This compatibility helper can only resolve the item's own model;
    /// an HMODEL source key that differs from `item.model_name` fails closed.
    /// The live forward path uses
    /// [`Self::sample_bone_palette_for_item_with_model_resolver`] so a strict
    /// child mesh can retain a separately owned HMODEL palette source.
    #[cfg(test)]
    pub(in super::super) fn sample_bone_palette_for_item(
        w3d_model: &crate::assets::W3DModel,
        item: &RenderItem,
    ) -> Option<Vec<Mat4>> {
        match &item.bone_palette_source {
            RenderItemBonePaletteSource::FrozenDrawState => w3d_model
                .animation_palette_for_binding_and_capture_controls(
                    item.animation_binding.as_ref(),
                    item.animation_frame,
                    &item.capture_bone_controls,
                ),
            RenderItemBonePaletteSource::HierarchyBindPose => w3d_model
                .animation_palette_for_binding_and_capture_controls(
                    item.animation_binding.as_ref(),
                    item.animation_frame,
                    &item.capture_bone_controls,
                )
                .or_else(|| sample_resolved_hierarchy_bind_pose_palette(w3d_model)),
            RenderItemBonePaletteSource::HmodelBindPose {
                source_model_cache_key,
                hmodel_index,
            } => (source_model_cache_key == &item.model_name)
                .then(|| w3d_model.hmodel_bind_pose_palette(*hmodel_index))
                .flatten(),
        }
    }

    /// Resolve the exact model whose source owns this item's palette.
    ///
    /// This is deliberately keyed by the explicit `RenderItem` palette
    /// source, not by the draw mesh's model. An HMODEL SKIN_NODE can resolve a
    /// strict mesh token from another source file while its C++ `MeshClass`
    /// container remains the HMODEL's own named/default HTree.
    pub(in super::super) fn sample_bone_palette_for_item_with_model_resolver<'model, F>(
        item: &RenderItem,
        mut resolve_model: F,
    ) -> Option<Vec<Mat4>>
    where
        F: FnMut(&str) -> Option<&'model crate::assets::W3DModel>,
    {
        match &item.bone_palette_source {
            RenderItemBonePaletteSource::FrozenDrawState => {
                let w3d_model = resolve_model(&item.model_name)?;
                w3d_model.animation_palette_for_binding_and_capture_controls(
                    item.animation_binding.as_ref(),
                    item.animation_frame,
                    &item.capture_bone_controls,
                )
            }
            RenderItemBonePaletteSource::HierarchyBindPose => {
                let w3d_model = resolve_model(&item.model_name)?;
                w3d_model
                    .animation_palette_for_binding_and_capture_controls(
                        item.animation_binding.as_ref(),
                        item.animation_frame,
                        &item.capture_bone_controls,
                    )
                    .or_else(|| sample_resolved_hierarchy_bind_pose_palette(w3d_model))
            }
            RenderItemBonePaletteSource::HmodelBindPose {
                source_model_cache_key,
                hmodel_index,
            } => resolve_model(source_model_cache_key)?.hmodel_bind_pose_palette(*hmodel_index),
        }
    }

    /// Validate the final renderer mesh against an HMODEL-owned palette.
    /// Collection already validates the immutable W3D source mesh; this last
    /// check also rejects a stale or incompatible prebuilt `MeshModelClass`
    /// instead of letting its fallback bone data render with a wrong palette.
    pub(super) fn hmodel_skin_mesh_matches_palette(
        mesh_model: &MeshModelClass,
        palette: &[Mat4],
    ) -> bool {
        !palette.is_empty()
            && mesh_model.is_skinned()
            && mesh_model.vertex_influences().is_some_and(|influences| {
                !influences.is_empty()
                    && influences
                        .iter()
                        .all(|influence| usize::from(influence.bone_idx) < palette.len())
            })
    }
}

/// C++ `HTreeClass::Base_Update` for the HLOD-named HTree, converted to the
/// same render basis `W3DModel` uses for rigid children and HAnim palettes.
///
/// `animation_palette_for_binding_and_capture_controls` deliberately returns
/// `None` for a bind-pose Draw state so rigid items do not upload clip zero.
/// SKIN items stamp [`RenderItemBonePaletteSource::HierarchyBindPose`] and
/// fall through here instead of the renderer's identity 64-mat pad.
pub(super) fn sample_resolved_hierarchy_bind_pose_palette(
    w3d_model: &crate::assets::W3DModel,
) -> Option<Vec<Mat4>> {
    if w3d_model.hlod_parse_failed {
        return None;
    }
    let hierarchy = match w3d_model.hlods.len() {
        0 => w3d_model.hierarchy.as_ref()?,
        1 => {
            let hlod = w3d_model.hlods.first()?;
            if hlod.has_invalid_trailing_records || hlod.hierarchy_name.is_empty() {
                return None;
            }
            w3d_model
                .hierarchies
                .iter()
                .find(|hierarchy| {
                    hierarchy
                        .name
                        .eq_ignore_ascii_case(hlod.hierarchy_name.as_str())
                })
                .or_else(|| {
                    w3d_model.hierarchy.as_ref().filter(|hierarchy| {
                        hierarchy
                            .name
                            .eq_ignore_ascii_case(hlod.hierarchy_name.as_str())
                    })
                })?
        }
        _ => {
            let first_name = w3d_model.hlods.first()?.hierarchy_name.as_str();
            if first_name.is_empty()
                || w3d_model.hlods.iter().any(|hlod| {
                    hlod.has_invalid_trailing_records
                        || !hlod.hierarchy_name.eq_ignore_ascii_case(first_name)
                })
            {
                return None;
            }
            w3d_model
                .hierarchies
                .iter()
                .find(|hierarchy| hierarchy.name.eq_ignore_ascii_case(first_name))
                .or_else(|| {
                    w3d_model
                        .hierarchy
                        .as_ref()
                        .filter(|hierarchy| hierarchy.name.eq_ignore_ascii_case(first_name))
                })?
        }
    };
    if hierarchy.pivots.is_empty() || hierarchy.pivots[0].parent_idx != u32::MAX {
        return None;
    }

    let mut globals = Vec::with_capacity(hierarchy.pivots.len());
    globals.push(Mat4::IDENTITY);
    for (pivot_index, pivot) in hierarchy.pivots.iter().enumerate().skip(1) {
        let parent_index = usize::try_from(pivot.parent_idx).ok()?;
        if parent_index >= pivot_index {
            return None;
        }
        let global = globals[parent_index] * pivot_local_transform(pivot);
        globals.push(global);
    }
    for global in &mut globals {
        *global = w3d_source_transform_to_render_basis(*global);
    }
    Some(globals)
}

fn pivot_local_transform(pivot: &crate::assets::W3dPivot) -> Mat4 {
    let x = pivot.rotation[0];
    let y = pivot.rotation[1];
    let z = pivot.rotation[2];
    let w = pivot.rotation[3];
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;
    Mat4::from_cols_array(&[
        1.0 - 2.0 * (yy + zz),
        2.0 * (xy + wz),
        2.0 * (xz - wy),
        0.0,
        2.0 * (xy - wz),
        1.0 - 2.0 * (xx + zz),
        2.0 * (yz + wx),
        0.0,
        2.0 * (xz + wy),
        2.0 * (yz - wx),
        1.0 - 2.0 * (xx + yy),
        0.0,
        pivot.translation[0],
        pivot.translation[1],
        pivot.translation[2],
        1.0,
    ])
}

pub(super) fn w3d_source_transform_to_render_basis(transform: Mat4) -> Mat4 {
    // Conjugating by the Y/Z swap permutation matrix swaps rows 1/2 and cols 1/2.
    let c = transform.to_cols_array();
    Mat4::from_cols_array(&[
        c[0], c[2], c[1], c[3], c[8], c[10], c[9], c[11], c[4], c[6], c[5], c[7], c[12], c[14],
        c[13], c[15],
    ])
}
