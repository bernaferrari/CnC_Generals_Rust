#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unused_mut,
    unused_assignments,
    clippy::all
)]
use super::*;

mod bridge_and_ghosts;
mod model_loading;
mod sort_and_passes;
mod unit_collection;

pub(crate) use model_loading::FailedModelResolutions;
pub(super) use model_loading::stamp_skinned_hierarchy_bind_pose;
use model_loading::{object_definition_is_audio_only, real_w3d_name_resolved};

/// Only a confirmed failure of a visible gameplay model qualifies. Deliberately
/// empty Draw states, hidden units, deferred loads and fog memories stay empty.
fn beacon_radius(
    kind: crate::presentation_frame::PresentationObjectType,
    selection_radius: f32,
    visible: bool,
    destroyed: bool,
) -> Option<f32> {
    use crate::presentation_frame::PresentationObjectType::*;
    (visible && !destroyed && selection_radius.is_finite() && selection_radius > 0.
        && matches!(kind, Infantry | Vehicle | Aircraft | Building))
        .then(|| (selection_radius * 0.65).clamp(3., 10.))
}

#[test]
fn unit_beacon_excludes_hidden_dead_and_non_unit_art() {
    use crate::presentation_frame::PresentationObjectType::*;
    assert_eq!(beacon_radius(Vehicle, 10., true, false), Some(6.5));
    assert_eq!(beacon_radius(Infantry, 1., true, false), Some(3.));
    assert_eq!(beacon_radius(Building, 80., true, false), Some(10.));
    assert_eq!(beacon_radius(Aircraft, 10., false, false), None);
    assert_eq!(beacon_radius(Infantry, 10., true, true), None);
    assert_eq!(beacon_radius(Neutral, 10., true, false), None);
    assert_eq!(beacon_radius(Projectile, 10., true, false), None);
}

/// Decide once for all the actor's draws. A missing-art marker represents
/// the same direct Drawable as the original mesh. Diagnostic cubes do not.
fn drawn_scene_candidate(
    items: &[RenderItem],
    sidecar: &HashMap<ObjectID, FrozenDirectDrawableShroudState>,
    host_epoch: Option<u64>,
    object_id: ObjectID,
    facts: crate::presentation_frame::PresentationDrawableShroudFacts,
) -> Option<FrozenDirectDrawableSceneCandidate> {
    if !items
        .iter()
        .any(|item| !GraphicsSystem::is_fallback_model(&item.model_name))
    {
        return None;
    }
    frozen_direct_scene_candidate(sidecar, host_epoch, object_id, facts)
}

#[test]
fn missing_art_beacon_obeys_the_final_hidden_drawable_decision() {
    use crate::graphics::graphics_system::UNIT_BEACON;
    use crate::presentation_frame::{
        PresentationDrawableShroudFacts, PresentationObjectShroudStatus,
    };

    let id = ObjectID(5);
    let state = FrozenDirectDrawableShroudState {
        host_epoch: 3,
        object_id: id,
        drawable_id: 8,
        binding_generation: 2,
        scene_effectively_hidden: false,
        fully_obscured: false,
    };
    let sidecar = HashMap::from([(id, state)]);
    let facts = PresentationDrawableShroudFacts::direct_host_object(
        PresentationObjectShroudStatus::Clear,
        false,
    );
    let mut items = vec![RenderItem::new(
        id,
        UNIT_BEACON.into(),
        0,
        Vec3::ZERO,
        Mat4::IDENTITY,
        &crate::assets::W3DMaterial::default(),
        RenderPass::ForwardOpaque,
    )];
    let epoch = Some(state.host_epoch);
    let candidate = drawn_scene_candidate(&items, &sidecar, epoch, id, facts).unwrap();
    let hidden = FrozenDirectDrawableSceneDecision {
        host_epoch: state.host_epoch,
        object_id: id,
        drawable_id: state.drawable_id,
        binding_generation: state.binding_generation,
        outcome: FrozenDirectDrawableSceneOutcome::HiddenDirectDrawable,
    };
    apply_frozen_direct_scene_decisions_to_render_items(
        &mut items,
        &sidecar,
        epoch,
        &[candidate],
        [hidden],
    );
    assert!(items.is_empty());
    assert!(drawn_scene_candidate(&items, &sidecar, epoch, id, facts).is_none());
}

/// The fence or the scaffolding that came with the old game. Ours stands in
/// for it, so nothing of the old one may show: not during the work, and not in
/// the act that folds it up when the building is done.
fn only_for_construction(unit: &crate::presentation_frame::UnitRenderInput, module: u32) -> bool {
    unit.receiving_draw_models.as_deref().is_some_and(|m| m.only_for_construction(module))
}

/// Borrow the selected source modules, creating an owned row only for the
/// legacy model-key fallback.
fn selected_draw_models_for_collection<'a>(
    draw_models: &'a [crate::assets::AuthoredDrawModel],
    model_key: &str,
) -> std::borrow::Cow<'a, [crate::assets::AuthoredDrawModel]> {
    if draw_models.is_empty() && !model_key.trim().is_empty() {
        std::borrow::Cow::Owned(vec![crate::assets::AuthoredDrawModel {
            module_index: 0,
            model_key: model_key.to_owned(),
            ..Default::default()
        }])
    } else {
        std::borrow::Cow::Borrowed(draw_models)
    }
}

#[cfg(test)]
mod w3d_live_path_tests {
    use super::*;

    #[test]
    fn skin_meshes_stamp_hierarchy_bind_pose_not_identity_pad() {
        // C++ `MeshClass::Render` (`mesh.cpp:746-771`) deforms SKIN through
        // `Container->Get_HTree()`. Collect must stamp HierarchyBindPose so
        // the renderer does not upload the identity 64-mat pad.
        let mut skin = crate::assets::W3DMesh::new("skin".to_string());
        skin.vertex_influences = Some(vec![ww3d_core::w3d_format::W3dVertInfStruct {
            bone_idx: 1,
            pad: [0; 6],
        }]);
        let mut item = RenderItem::new(
            crate::game_logic::ObjectId(1),
            "SkinModel".to_string(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &crate::assets::W3DMaterial::default(),
            RenderPass::ForwardOpaque,
        );
        stamp_skinned_hierarchy_bind_pose(&mut item, &skin);
        assert_eq!(
            item.bone_palette_source,
            RenderItemBonePaletteSource::HierarchyBindPose
        );

        let rigid = crate::assets::W3DMesh::new("rigid".to_string());
        let mut rigid_item = RenderItem::new(
            crate::game_logic::ObjectId(2),
            "RigidModel".to_string(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &crate::assets::W3DMaterial::default(),
            RenderPass::ForwardOpaque,
        );
        stamp_skinned_hierarchy_bind_pose(&mut rigid_item, &rigid);
        assert_ne!(
            rigid_item.bone_palette_source,
            RenderItemBonePaletteSource::HierarchyBindPose
        );
    }

    #[test]
    fn w3d_hlod_visibility_bridge_uses_frozen_animation_identity_and_fraction() {
        let mut model = crate::assets::W3DModel::new("bridge_probe".to_string());
        model
            .animations
            .push(crate::assets::models::test_animation::raw_animation(
                "BridgeClip".to_string(),
                "BridgeHier".to_string(),
                10,
                30,
                Vec::new(),
                Vec::new(),
            ));

        model.hierarchy = Some(crate::assets::W3dHierarchy {
            name: "BridgeHier".to_string(),
            pivots: Vec::new(),
            pivot_fixups: Vec::new(),
        });

        let (binding, frame) =
            RenderPipeline::bridge_draw_animation(None, &model, Some("bridgehier.bridgeclip"), 0.5);
        assert!(matches!(
            binding,
            Some(crate::assets::W3dAnimationBinding::Local { index: 0 })
        ));
        assert_eq!(
            frame, 4.5,
            "the bridge fraction maps to the selected clip's source frame range"
        );
        let (missing_binding, missing_frame) =
            RenderPipeline::bridge_draw_animation(None, &model, Some("different.clip"), 0.5);
        assert!(
            missing_binding.is_none() && missing_frame == 0.0,
            "an unresolved named clip must not substitute animation zero"
        );
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn bridge_render_items_retain_exact_draw_module_weapon_topology() {
        let mut item = RenderItem::new(
            crate::game_logic::ObjectId(41),
            "BridgeTopology".to_string(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &crate::assets::W3DMaterial::default(),
            RenderPass::ForwardOpaque,
        );
        let source = generals_presentation::draw::ModelDrawSourceIdentity {
            runtime_draw_ordinal: 3,
            module_name: "W3DModelDraw".to_string(),
            module_tag: "Turret".to_string(),
            module_tag_name_key: 0x1234,
        };
        let mut bindings = generals_presentation::draw::ModelDrawWeaponBoneBindings::default();
        bindings.fire_fx[0] = "WeaponFireFXBone".to_string();
        bindings.recoil[0] = "WeaponRecoilBone".to_string();
        bindings.muzzle_flash[0] = "WeaponMuzzleFlash".to_string();
        bindings.launch[0] = "WeaponLaunchBone".to_string();

        let mut submission = game_client::render_bridge::DrawSubmission::default();
        submission.legacy_model_draw_source = Some(source.clone());
        submission.legacy_weapon_bone_bindings = Some(bindings.clone());
        RenderPipeline::attach_bridge_draw_metadata(&mut item, &submission);

        assert_eq!(item.legacy_model_draw_source, Some(source.clone()));
        assert_eq!(item.legacy_weapon_bone_bindings, Some(bindings.clone()));

        // Aggregate render objects remain children of this exact DrawModule;
        // the typed source metadata survives the child-item handoff without
        // enabling any recoil/event behavior.
        let mut child = RenderItem::new_unbound_client_drawable(
            99,
            "BridgeTopologyChild".to_string(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &crate::assets::W3DMaterial::default(),
            RenderPass::ForwardOpaque,
        );
        child.copy_frozen_presentation_visuals_from(&item);
        assert_eq!(child.legacy_model_draw_source, Some(source));
        assert_eq!(child.legacy_weapon_bone_bindings, Some(bindings));
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn bridge_applies_cpp_placement_ghost_opacity_and_illegal_tint() {
        // C++ InGameUI.cpp:77-78, 1466, 3041 — setDrawableOpacity(0.45) + colorTint red.
        let mut item = RenderItem::new_unbound_client_drawable(
            0x504C_4143,
            "AmericaBarracks".to_string(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &crate::assets::W3DMaterial::default(),
            RenderPass::ForwardTransparent,
        );
        item.material.opacity = 0.8;
        let mut submission = game_client::render_bridge::DrawSubmission::default();
        submission.render_state.opacity = 0.45;
        submission.render_state.construction_tint = Some([1.0, 0.0, 0.0]);
        RenderPipeline::attach_bridge_draw_metadata(&mut item, &submission);
        assert!(
            (item.presentation_opacity - 0.45).abs() < 1e-5,
            "placement ghost must use C++ placementOpacity 0.45"
        );
        assert!(
            (item.material.opacity - 0.8).abs() < 1e-5,
            "authored material opacity must not absorb drawable opacity"
        );
        assert!(
            (item.fow_visibility.visibility_alpha - 1.0).abs() < 1e-5,
            "placement opacity is not FOW"
        );
        assert!(item.material.diffuse_color.x > item.material.diffuse_color.y);
        assert!(item.material.diffuse_color.y.abs() < 1e-5);
    }

    #[test]
    fn real_w3d_name_does_not_count_as_fallback_cube() {
        assert!(real_w3d_name_resolved("avdozer"));
        assert!(!real_w3d_name_resolved("__fallback_cube__"));
        assert!(!real_w3d_name_resolved(""));
    }
}

#[cfg(test)]
mod failed_model_resolution_cache_tests {
    use super::*;

    #[test]
    fn failed_resolution_is_cached_per_pipeline_until_invalidated() {
        let mut cache = FailedModelResolutions::default();
        let key = "zzz_failed_resolution_cache_probe";
        assert!(!cache.contains(key), "fresh key must not start cached");

        cache.record(key);
        assert!(
            cache.contains(key),
            "the next frame must short-circuit on the pipeline negative cache"
        );
        // Presentation keys can arrive with path or extension decoration;
        // canonicalization must still hit the cached failure.
        assert!(cache.contains(&format!("Art/W3D/{key}.w3d")));

        // Late-provider invalidation must allow a re-attempt.
        cache.clear();
        assert!(
            !cache.contains(key),
            "provider install must clear the failed-resolution cache"
        );
    }

    #[test]
    fn failed_resolution_state_isolated_between_pipeline_owners() {
        let mut first = FailedModelResolutions::default();
        let second = FailedModelResolutions::default();
        let key = "zzz_pipeline_isolation_probe";
        first.record(key);
        assert!(first.contains("Art/W3D/ZZZ_PIPELINE_ISOLATION_PROBE.w3d"));
        assert!(
            !second.contains(key),
            "another pipeline must retry its own model resolution"
        );
    }

    #[test]
    fn invalidating_one_pipeline_retains_other_pipeline_failures() {
        let mut first = FailedModelResolutions::default();
        let mut second = FailedModelResolutions::default();
        let key = "zzz_pipeline_invalidation_probe";
        first.record(key);
        second.record(key);
        first.clear();
        assert!(!first.contains(key));
        assert!(
            second.contains(key),
            "provider recovery cannot reset another pipeline"
        );
    }

    #[test]
    fn audio_only_definitions_are_detected_without_a_model() {
        use crate::assets::ObjectDefinition;

        let mut ambient_only = ObjectDefinition::new("Amb_TestEmitter".to_string());
        ambient_only
            .attributes
            .insert("SoundAmbient".to_string(), "Amb_TestLoop".to_string());
        assert!(
            object_definition_is_audio_only(&ambient_only),
            "no model + ambient loop is the seeded audio-only host template case"
        );

        let mut with_model = ObjectDefinition::new("VisualUnit".to_string());
        with_model.model_name = Some("avleopard".to_string());
        with_model
            .attributes
            .insert("SoundAmbient".to_string(), "Amb_TestLoop".to_string());
        assert!(
            !object_definition_is_audio_only(&with_model),
            "a definition with a real model is not audio-only"
        );

        let mut nosound = ObjectDefinition::new("SilentTemplate".to_string());
        nosound
            .attributes
            .insert("SoundAmbient".to_string(), "NoSound".to_string());
        assert!(
            !object_definition_is_audio_only(&nosound),
            "SoundAmbient = NoSound is not an ambient loop"
        );
    }
}

#[cfg(test)]
#[path = "draw_model_collection_tests.rs"]
mod owned_draw_model_collection_tests;

#[cfg(all(test, feature = "game_client"))]
impl RenderPipeline {
    /// Test loan to the actual collection operation; no state or lifecycle is synthesized.
    pub(crate) fn collect_native_retirement_acceptance_frame(
        &mut self,
        graphics: &mut GraphicsSystem,
        object: u32,
    ) -> (usize, usize) {
        let eye = Vec3::new(0., 30., 60.);
        let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        let projection = Mat4::perspective_rh(1.2, 1., 0.1, 1000.);
        let mut budget = usize::MAX;
        let mut candidates = Vec::new();
        self.collect_render_items(
            graphics,
            &view,
            &projection,
            eye,
            true,
            &mut budget,
            1. / 30.,
            &mut candidates,
            #[cfg(feature = "game_client")]
            super::native_frame_receiver::NativeCollectSource::FrozenPreview,
            #[cfg(not(feature = "game_client"))]
            None,
        )
        .unwrap();
        let installed = self
            .native_draw_world
            .drawable_visual_states
            .iter()
            .filter(|((id, _), state)| {
                *id == NativeDrawOwnerId::Actor(object) && state.identity.is_some()
            })
            .count();
        let items = self
            .render_items
            .iter()
            .filter(|item| item.owner == RenderItemOwner::Object(ObjectID(object)))
            .count();
        (installed, items)
    }
}
