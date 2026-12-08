//! Renderer-owned HLOD live-child capture for fog ghosts.
//!
//! C++ `W3DGhostObject.cpp:64-128`:
//! - `update` Clone()s the live RenderObj; child vis/transforms are whatever
//!   the live hierarchy currently shows after this frame's anim/bone apply.
//! - HLOD anim is frozen via Peek_Animation_And_Info / Set_Animation(frame)
//!   (mode/mult discarded → MANUAL).
//! - `disableUVAnimations` walks live HLOD children: MESH +
//!   `MAPPER_ID_LINEAR_OFFSET` → UV pin; name contains `"MUZZLEFX"` → hidden.
//!
//! This adapter walks a live `HlodInstance` read-only. UV-disable is recorded
//! on the captured state only — shared prototypes are never mutated.

use crate::render_bridge::{BoneOverride, DrawSubmission, SubObjectVisibility};
use gamelogic::object::draw::w3d_model_draw::{HlodGhostChildCapturePath, HlodLiveChildState};
use generals_sim::w3d_ghost::{Matrix3x4, RenderSubObjectSnapshot};
use ww3d_assets::AssetManager;
use ww3d_assets::hlod_anim_pose::{child_world_from_anim_bones, resolve_hlod_anim_applied_bones};
use ww3d_assets::prototypes::{HlodInstance, MeshPrototype};

/// C++ `TextureMapperClass::MAPPER_ID_LINEAR_OFFSET` (`mapper.h:29`).
pub const MAPPER_ID_LINEAR_OFFSET: u32 = 1;

pub fn child_name_is_muzzle_fx(name: &str) -> bool {
    name.contains("MUZZLEFX")
}

pub fn mesh_has_linear_offset_mapper(assets: &AssetManager, child_name: &str) -> bool {
    let Some(mesh) = assets.get_prototype_as::<MeshPrototype>(child_name) else {
        return false;
    };
    mesh.vertex_mapper_configs.iter().any(|config| {
        mapper_is_linear_offset(config.stage0.as_ref())
            || mapper_is_linear_offset(config.stage1.as_ref())
    })
}

fn mapper_is_linear_offset(mapper: Option<&ww3d_assets::prototypes::MapperDefinition>) -> bool {
    mapper.is_some_and(|definition| definition.mapper_type == MAPPER_ID_LINEAR_OFFSET)
}

/// C++ `doHideShowBoneSubObjs` (`#if 1`, `W3DModelDraw.cpp:2253-2276`).
/// Step to the parent first, then compare. `Get_Parent_Index` returns 0 for a
/// null parent, and that 0 can equal the hidden mesh's bone. A mesh already on
/// bone 0 is not its own child (`while (parentBoneIndex != 0)` never enters).
fn bone_descends_from(parents: &[i32], bone_index: i32, ancestor: i32) -> bool {
    if parents.is_empty() || bone_index <= 0 {
        return false;
    }
    let mut current = bone_index;
    for _ in 0..parents.len() {
        if current == 0 {
            return false;
        }
        let parent = parents.get(current as usize).copied().unwrap_or(0);
        let parent = if parent < 0 { 0 } else { parent };
        if parent == ancestor {
            return true;
        }
        if parent == 0 {
            return false;
        }
        current = parent;
    }
    false
}

fn hierarchy_parent_indices(assets: &AssetManager, hlod: &HlodInstance) -> Vec<i32> {
    assets
        .get_hierarchy_prototype(hlod.hierarchy_name())
        .map(|hierarchy| hierarchy.pivots.iter().map(|pivot| pivot.parent_idx).collect())
        .unwrap_or_default()
}

/// Last visibility write wins, including a show that must unhide children.
fn hidden_from_subobject_visibility(
    name: &str,
    bone_index: i32,
    visibility: &[SubObjectVisibility],
    named_bones: &[(&str, i32)],
    parents: &[i32],
) -> bool {
    let mut hidden = false;
    for entry in visibility {
        let Some((_, named_bone)) = named_bones
            .iter()
            .find(|(entry_name, _)| entry_name.eq_ignore_ascii_case(&entry.sub_object_name))
        else {
            continue;
        };
        let named = entry.sub_object_name.eq_ignore_ascii_case(name);
        if named || bone_descends_from(parents, bone_index, *named_bone) {
            hidden = entry.hidden;
        }
    }
    hidden
}

/// Snapshot live per-child name / visibility / transform / UV-disable.
///
/// Bone overrides stay a read-time overlay (C++ `Control_Bone` after
/// `Anim_Update`). Children missing from `bone_overrides` use the scratch
/// HAnim pose at `animation_time` when that clip can be resolved; otherwise
/// the instance current transform (bind pose after propagate). Shared
/// prototypes are never mutated.
pub fn capture_hlod_live_child_states(
    hlod: &HlodInstance,
    assets: &AssetManager,
    bone_overrides: &[BoneOverride],
    visibility: &[SubObjectVisibility],
    animation_name: Option<&str>,
    animation_time: f32,
) -> Option<Vec<HlodLiveChildState>> {
    let animation_requested = animation_name.is_some() || animation_time != 0.0;
    let anim_bones = animation_name
        .and_then(|name| resolve_hlod_anim_applied_bones(assets, hlod, name, animation_time));
    if animation_requested && anim_bones.is_none() && bone_overrides.is_empty() {
        return None;
    }
    let lod = hlod.current_lod()?;
    let extra = hlod
        .aggregates()
        .iter()
        .flat_map(|aggregate| aggregate.models().iter());
    let models: Vec<_> = lod.models().iter().chain(extra).collect();
    let parents = hierarchy_parent_indices(assets, hlod);
    let named_bones: Vec<(&str, i32)> = models
        .iter()
        .map(|model| (model.name.as_str(), model.bone_index))
        .collect();
    let mut states = Vec::new();
    for model in models {
        let Some(object) = model.object.as_deref() else {
            // C++ clones the live HLOD as-is: children that never instantiated
            // are absent, while every instantiated sibling still snapshots.
            continue;
        };
        if model.name.trim().is_empty() {
            return None;
        }
        let mut transform = if let Some(bones) = anim_bones.as_deref() {
            child_world_from_anim_bones(model.bone_index, bones)?
        } else if animation_requested {
            return None;
        } else {
            *object.get_transform()
        };
        if let Some(bone) = bone_overrides
            .iter()
            .find(|bone| bone.bone_index == model.bone_index)
        {
            if !bone.transform.is_finite() {
                return None;
            }
            transform *= bone.transform;
        }
        if !transform.is_finite() {
            return None;
        }
        let hidden_by_submission = hidden_from_subobject_visibility(
            &model.name,
            model.bone_index,
            visibility,
            &named_bones,
            &parents,
        );
        states.push(HlodLiveChildState {
            name: model.name.clone(),
            hidden: hidden_by_submission || child_name_is_muzzle_fx(&model.name),
            local_transform: transform,
            uv_animations_disabled: mesh_has_linear_offset_mapper(assets, &model.name),
        });
    }
    Some(states)
}

/// Prefer a live hierarchy walk (HAnim freeze + bone overlay); fall back to
/// bone-override reconstruction when the scratch pose cannot be resolved.
pub fn materialize_hlod_ghost_children(
    hlod: &HlodInstance,
    submission: &DrawSubmission,
    assets: &AssetManager,
) -> Option<(Vec<RenderSubObjectSnapshot>, HlodGhostChildCapturePath)> {
    if let Some(live) = capture_hlod_live_child_states(
        hlod,
        assets,
        &submission.bone_overrides,
        &submission.sub_object_visibility,
        submission.animation_name.as_deref(),
        submission.animation_time,
    ) {
        let mut sub_objects = Vec::with_capacity(live.len());
        for child in live {
            if child.name.trim().is_empty() || !child.local_transform.is_finite() {
                return None;
            }
            sub_objects.push(RenderSubObjectSnapshot {
                name: child.name.clone(),
                visible: !child.hidden,
                transform: Matrix3x4::from_logic_matrix(child.local_transform),
            });
        }
        log::debug!(
            "hlod ghost child capture path=LiveHierarchy model={} children={}",
            submission.model_name,
            sub_objects.len()
        );
        return Some((sub_objects, HlodGhostChildCapturePath::LiveHierarchy));
    }

    let reconstructed = reconstruct_hlod_children_from_submission(hlod, submission, assets)?;
    log::debug!(
        "hlod ghost child capture path=BoneOverridesFallback model={} children={}",
        submission.model_name,
        reconstructed.len()
    );
    Some((
        reconstructed,
        HlodGhostChildCapturePath::BoneOverridesFallback,
    ))
}

fn reconstruct_hlod_children_from_submission(
    hlod: &HlodInstance,
    submission: &DrawSubmission,
    assets: &AssetManager,
) -> Option<Vec<RenderSubObjectSnapshot>> {
    let animation_requested =
        submission.animation_name.is_some() || submission.animation_time != 0.0;
    if animation_requested && submission.bone_overrides.is_empty() {
        return None;
    }

    let lod = hlod.current_lod()?;
    let extra = hlod
        .aggregates()
        .iter()
        .flat_map(|aggregate| aggregate.models().iter());
    let models: Vec<_> = lod.models().iter().chain(extra).collect();
    let parents = hierarchy_parent_indices(assets, hlod);
    let named_bones: Vec<(&str, i32)> = models
        .iter()
        .map(|model| (model.name.as_str(), model.bone_index))
        .collect();
    let mut sub_objects = Vec::new();
    for model in models {
        let Some(object) = model.object.as_deref() else {
            continue;
        };
        if model.name.trim().is_empty() {
            return None;
        }
        let mut transform = *object.get_transform();
        if let Some(bone) = submission
            .bone_overrides
            .iter()
            .find(|bone| bone.bone_index == model.bone_index)
        {
            if !bone.transform.is_finite() {
                return None;
            }
            transform *= bone.transform;
        } else if animation_requested {
            return None;
        }
        if !transform.is_finite() {
            return None;
        }
        // C++ `disableUVAnimations` (W3DGhostObject.cpp:84-88) hides MUZZLEFX
        // children on the cloned render object regardless of the capture path.
        let hidden = hidden_from_subobject_visibility(
            &model.name,
            model.bone_index,
            &submission.sub_object_visibility,
            &named_bones,
            &parents,
        ) || child_name_is_muzzle_fx(&model.name);
        sub_objects.push(RenderSubObjectSnapshot {
            name: model.name.clone(),
            visible: !hidden,
            transform: Matrix3x4::from_logic_matrix(transform),
        });
    }
    Some(sub_objects)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww3d_assets::assets::RenderObj;
    use ww3d_assets::prototypes::{HlodLodEntry, HlodPrototype, HlodSubObject};

    fn hlod_with_one_missing_child() -> (AssetManager, Box<dyn RenderObj>) {
        let mut assets = AssetManager::new();
        assets.add_prototype(
            "PRESENT_CHILD".into(),
            Box::new(MeshPrototype::new("PRESENT_CHILD".into())),
        );
        assets.add_prototype(
            "GHOST_HLOD".into(),
            Box::new(HlodPrototype {
                name: "GHOST_HLOD".into(),
                hierarchy_name: "MISSING_HIERARCHY".into(),
                version: 1,
                lods: vec![HlodLodEntry {
                    max_screen_size: f32::MAX,
                    models: vec![
                        HlodSubObject {
                            name: "PRESENT_CHILD".into(),
                            bone_index: 0,
                        },
                        HlodSubObject {
                            name: "MISSING_CHILD".into(),
                            bone_index: 1,
                        },
                    ],
                }],
                aggregates: Vec::new(),
                proxy_entries: Vec::new(),
            }),
        );
        let object = assets.create_instance("GHOST_HLOD").expect("HLOD instance");
        (assets, object)
    }

    #[test]
    fn live_capture_keeps_instantiated_siblings_when_one_child_is_missing() {
        let (assets, object) = hlod_with_one_missing_child();
        let hlod = object
            .as_any()
            .downcast_ref::<HlodInstance>()
            .expect("HLOD instance type");

        let states = capture_hlod_live_child_states(hlod, &assets, &[], &[], None, 0.0)
            .expect("partial live child capture");

        assert_eq!(states.len(), 1);
        assert_eq!(states[0].name, "PRESENT_CHILD");
    }

    #[test]
    fn reconstruction_keeps_instantiated_siblings_when_one_child_is_missing() {
        let (assets, object) = hlod_with_one_missing_child();
        let hlod = object
            .as_any()
            .downcast_ref::<HlodInstance>()
            .expect("HLOD instance type");
        let submission = DrawSubmission::default();

        let children = reconstruct_hlod_children_from_submission(hlod, &submission, &assets)
            .expect("partial reconstructed child capture");

        assert_eq!(children.len(), 1);
        assert_eq!(children[0].name, "PRESENT_CHILD");
    }
}
