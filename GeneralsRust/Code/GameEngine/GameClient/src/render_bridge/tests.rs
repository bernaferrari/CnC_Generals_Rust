use super::*;
use glam::{Mat4 as GameMat4, Vec3 as GameVec3};
use ww3d_core::glam::{Mat4 as WwMat4, Vec3 as WwVec3};

fn register_test_model(bridge: &mut RenderBridge, name: &str) {
    bridge.asset_manager_mut().add_prototype(
        name.to_string(),
        Box::new(ww3d_assets::prototypes::MeshPrototype::new(
            name.to_string(),
        )),
    );
}

fn register_test_hlod(bridge: &mut RenderBridge, name: &str) {
    bridge.asset_manager_mut().add_prototype(
        name.to_string(),
        Box::new(ww3d_assets::prototypes::HlodPrototype {
            name: name.to_string(),
            hierarchy_name: "GhostTestHierarchy".to_string(),
            version: 1,
            lods: vec![ww3d_assets::prototypes::HlodLodEntry {
                max_screen_size: 0.0,
                models: Vec::new(),
            }],
            aggregates: Vec::new(),
            proxy_entries: Vec::new(),
        }),
    );
}

#[test]
fn test_render_condition_flags_from_empty() {
    crate::test_support::ensure_ambient_host();
    let flags = RenderConditionFlags::empty();
    let overrides = RenderStateOverrides::from_condition_flags(flags);
    assert!(!overrides.hidden);
    assert!(!overrides.selected);
    assert!(!overrides.apply_night_map);
    assert!(!overrides.apply_snow_map);
    assert!((overrides.damage_overlay - 0.0).abs() < f32::EPSILON);
}

#[test]
fn test_render_condition_flags_night() {
    crate::test_support::ensure_ambient_host();
    let flags = RenderConditionFlags::NIGHT;
    let overrides = RenderStateOverrides::from_condition_flags(flags);
    assert!(overrides.apply_night_map);
    assert!(!overrides.apply_snow_map);
}

#[test]
fn test_render_condition_flags_snow() {
    crate::test_support::ensure_ambient_host();
    let flags = RenderConditionFlags::SNOW;
    let overrides = RenderStateOverrides::from_condition_flags(flags);
    assert!(overrides.apply_snow_map);
    assert!(!overrides.apply_night_map);
}

#[test]
fn test_render_condition_flags_damaged() {
    crate::test_support::ensure_ambient_host();
    let flags = RenderConditionFlags::DAMAGED;
    let overrides = RenderStateOverrides::from_condition_flags(flags);
    assert!((overrides.damage_overlay - 0.5).abs() < f32::EPSILON);
}

#[test]
fn test_render_condition_flags_really_damaged() {
    crate::test_support::ensure_ambient_host();
    let flags = RenderConditionFlags::REALLY_DAMAGED;
    let overrides = RenderStateOverrides::from_condition_flags(flags);
    assert!((overrides.damage_overlay - 1.0).abs() < f32::EPSILON);
}

#[test]
fn test_render_condition_flags_awaiting_construction_hidden() {
    crate::test_support::ensure_ambient_host();
    let flags = RenderConditionFlags::AWAITING_CONSTRUCTION;
    let overrides = RenderStateOverrides::from_condition_flags(flags);
    assert!(overrides.hidden);
}

#[test]
fn test_render_condition_flags_selected() {
    crate::test_support::ensure_ambient_host();
    let flags = RenderConditionFlags::SELECTED;
    let overrides = RenderStateOverrides::from_condition_flags(flags);
    assert!(overrides.selected);
}

#[test]
fn test_render_condition_flags_aflame_emissive() {
    crate::test_support::ensure_ambient_host();
    let flags = RenderConditionFlags::AFLAME;
    let overrides = RenderStateOverrides::from_condition_flags(flags);
    assert!((overrides.emissive_tint[0] - 1.0).abs() < f32::EPSILON);
    assert!((overrides.emissive_tint[1] - 0.4).abs() < 0.01);
}

#[test]
fn test_bridge_submit_and_flush() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    register_test_model(&mut bridge, "AVComanche");
    let mut camera = Camera::perspective(
        "test".to_string(),
        60.0_f32.to_radians(),
        16.0 / 9.0,
        0.1,
        1000.0,
    );
    camera.set_position(WwVec3::new(0.0, 50.0, -100.0));
    camera.look_at(WwVec3::ZERO, WwVec3::Y);

    bridge.begin_frame(&camera, 0.016);

    let submission = DrawSubmission {
        drawable_id: DrawableId(1),
        model_name: "AVComanche".to_string(),
        world_transform: GameMat4::IDENTITY,
        condition_flags: RenderConditionFlags::PRISTINE,
        render_state: RenderStateOverrides::default(),
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 10.0),
        bounding_box: AABox::new(WwVec3::new(-5.0, 0.0, -5.0), WwVec3::new(5.0, 10.0, 5.0)),
        opaque: true,
        transparent: false,
        cast_shadow: true,
        ..Default::default()
    };
    bridge.submit(submission);

    let hidden = DrawSubmission {
        drawable_id: DrawableId(2),
        model_name: "Scaffold".to_string(),
        render_state: RenderStateOverrides {
            hidden: true,
            ..Default::default()
        },
        ..Default::default()
    };
    bridge.submit(hidden);

    bridge.flush();

    let stats = bridge.stats();
    assert_eq!(stats.submissions_received, 2);
    assert_eq!(stats.hidden, 1);
    assert_eq!(stats.culled, 0);
    assert_eq!(stats.rendered, 1);
    assert_eq!(stats.opaque_draws, 1);
}

#[test]
fn exact_w3d_ghost_adapter_requires_live_scale_and_color() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    register_test_model(&mut bridge, "GhostMesh");

    let mut camera = Camera::perspective(
        "ghost_adapter".to_string(),
        60.0_f32.to_radians(),
        16.0 / 9.0,
        0.1,
        1000.0,
    );
    camera.set_position(WwVec3::new(0.0, 0.0, -20.0));
    camera.look_at(WwVec3::ZERO, WwVec3::Y);
    bridge.begin_frame(&camera, 0.016);

    let mut submission = DrawSubmission {
        drawable_id: DrawableId(91),
        owner_object_id: Some(9001),
        model_name: "GhostMesh".to_string(),
        world_transform: GameMat4::IDENTITY,
        legacy_render_object_transform: Some(GameMat4::from_translation(GameVec3::new(
            2.0, 3.0, 4.0,
        ))),
        legacy_render_object_scale: None,
        legacy_render_object_color: Some(0x7f102030),
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 10.0),
        opaque: true,
        transparent: false,
        cast_shadow: true,
        ..Default::default()
    };
    bridge.submit(submission.clone());
    bridge.flush();

    assert!(
        bridge
            .materialize_exact_w3d_render_object_snapshot(&submission)
            .is_none(),
        "missing live scale must not fall back to 1.0"
    );

    submission.legacy_render_object_scale = Some(1.25);
    let snapshot = bridge
        .materialize_exact_w3d_render_object_snapshot(&submission)
        .expect("complete mesh source should materialize");
    assert_eq!(snapshot.render_object.name, "GhostMesh");
    assert_eq!(snapshot.render_object.scale, 1.0);
    assert_eq!(snapshot.render_object.geometry_scale, 1.25);
    assert_eq!(snapshot.render_object.color, 0x7f102030);
    assert_eq!(snapshot.render_object.class_id, RenderObjectClass::Mesh);
    assert_eq!(snapshot.render_object.sub_objects, Vec::new());
    assert_eq!(
        snapshot.render_object.transform,
        generals_sim::w3d_ghost::Matrix3x4::from_logic_matrix(
            submission.legacy_render_object_transform.unwrap()
        )
    );
}

#[test]
fn exact_hlod_ghost_adapter_remains_fail_closed_without_live_child_state() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    register_test_hlod(&mut bridge, "GhostHlod");

    let mut camera = Camera::perspective(
        "ghost_hlod_adapter".to_string(),
        60.0_f32.to_radians(),
        16.0 / 9.0,
        0.1,
        1000.0,
    );
    camera.set_position(WwVec3::new(0.0, 0.0, -20.0));
    camera.look_at(WwVec3::ZERO, WwVec3::Y);
    bridge.begin_frame(&camera, 0.016);

    let submission = DrawSubmission {
        drawable_id: DrawableId(92),
        owner_object_id: Some(9002),
        model_name: "GhostHlod".to_string(),
        world_transform: GameMat4::IDENTITY,
        legacy_render_object_transform: Some(GameMat4::from_translation(GameVec3::new(
            2.0, 3.0, 4.0,
        ))),
        legacy_render_object_scale: Some(1.25),
        legacy_render_object_color: Some(0x7f102030),
        animation_name: Some("Idle".to_string()),
        animation_time: 0.5,
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 10.0),
        opaque: true,
        transparent: false,
        cast_shadow: true,
        ..Default::default()
    };
    bridge.submit(submission.clone());
    bridge.flush();

    // The C++ ghost snapshot clones the live HLOD, restores its animation,
    // freezes every child name/visibility/transform, and disables UV and
    // muzzle state.  The active wrapper has no equivalent live child-state
    // query, so a static HLOD prototype must never be persisted as a ghost.
    assert!(
        bridge
            .materialize_exact_w3d_render_object_snapshot(&submission)
            .is_none()
    );
}

#[test]
fn exact_hlod_ghost_adapter_materializes_static_bind_pose_children() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    let mut hierarchy =
        ww3d_assets::prototypes::HierarchyPrototype::new("GhostBindHierarchy".to_string());
    hierarchy.bind_transforms = vec![
        GameMat4::IDENTITY,
        GameMat4::from_translation(GameVec3::new(2.0, 0.0, 0.0)),
    ];
    hierarchy.inverse_bind_transforms = vec![GameMat4::IDENTITY; 2];
    bridge
        .asset_manager_mut()
        .add_prototype(hierarchy.name.clone(), Box::new(hierarchy));
    bridge.asset_manager_mut().add_prototype(
        "GhostHlodChild".to_string(),
        Box::new(ww3d_assets::prototypes::MeshPrototype::new(
            "GhostHlodChild".to_string(),
        )),
    );
    bridge.asset_manager_mut().add_prototype(
        "GhostBindHlod".to_string(),
        Box::new(ww3d_assets::prototypes::HlodPrototype {
            name: "GhostBindHlod".to_string(),
            hierarchy_name: "GhostBindHierarchy".to_string(),
            version: 1,
            lods: vec![ww3d_assets::prototypes::HlodLodEntry {
                max_screen_size: 0.0,
                models: vec![ww3d_assets::prototypes::HlodSubObject {
                    name: "GhostHlodChild".to_string(),
                    bone_index: 1,
                }],
            }],
            aggregates: Vec::new(),
            proxy_entries: Vec::new(),
        }),
    );

    let mut camera = Camera::perspective(
        "ghost_hlod_bind_pose".to_string(),
        60.0_f32.to_radians(),
        16.0 / 9.0,
        0.1,
        1000.0,
    );
    camera.set_position(WwVec3::new(0.0, 0.0, -20.0));
    camera.look_at(WwVec3::ZERO, WwVec3::Y);
    bridge.begin_frame(&camera, 0.016);

    let submission = DrawSubmission {
        drawable_id: DrawableId(93),
        owner_object_id: Some(9003),
        model_name: "GhostBindHlod".to_string(),
        world_transform: GameMat4::IDENTITY,
        legacy_render_object_transform: Some(GameMat4::from_translation(GameVec3::new(
            2.0, 3.0, 4.0,
        ))),
        legacy_render_object_scale: Some(1.25),
        legacy_render_object_color: Some(0x7f102030),
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 10.0),
        opaque: true,
        transparent: false,
        cast_shadow: true,
        ..Default::default()
    };
    bridge.submit(submission.clone());
    bridge.flush();

    let snapshot = bridge
        .materialize_exact_w3d_render_object_snapshot(&submission)
        .expect("static HLOD bind pose should be exact");
    assert_eq!(snapshot.render_object.class_id, RenderObjectClass::HLod);
    assert_eq!(snapshot.render_object.sub_objects.len(), 1);
    assert_eq!(snapshot.render_object.sub_objects[0].name, "GhostHlodChild");
    assert!(snapshot.render_object.sub_objects[0].visible);
    // C++ HTree::Base_Update(root) then HLod::Update_Sub_Object_Transforms
    // installs HTree::Get_Transform(bone) on each child (hlod.cpp:3242).
    // Ghost xfer writes that world-rooted Get_Transform, never a local
    // bind pose. Parent legacy transform (2,3,4) * bind (2,0,0) = (4,3,4).
    assert_eq!(
        snapshot.render_object.sub_objects[0].transform,
        generals_sim::w3d_ghost::Matrix3x4::from_logic_matrix(
            GameMat4::from_translation(GameVec3::new(2.0, 3.0, 4.0))
                * GameMat4::from_translation(GameVec3::new(2.0, 0.0, 0.0))
        )
    );
    assert!(snapshot.uv_animations_disabled);
}

#[test]
fn exact_hlod_ghost_capture_applies_frozen_frame_visibility_and_bones() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    let mut hierarchy =
        ww3d_assets::prototypes::HierarchyPrototype::new("GhostAnimHierarchy".to_string());
    hierarchy.bind_transforms = vec![
        GameMat4::IDENTITY,
        GameMat4::from_translation(GameVec3::new(2.0, 0.0, 0.0)),
    ];
    hierarchy.inverse_bind_transforms = vec![GameMat4::IDENTITY; 2];
    bridge
        .asset_manager_mut()
        .add_prototype(hierarchy.name.clone(), Box::new(hierarchy));
    bridge.asset_manager_mut().add_prototype(
        "GhostHlodBody".to_string(),
        Box::new(ww3d_assets::prototypes::MeshPrototype::new(
            "GhostHlodBody".to_string(),
        )),
    );
    bridge.asset_manager_mut().add_prototype(
        "MUZZLEFX01".to_string(),
        Box::new(ww3d_assets::prototypes::MeshPrototype::new(
            "MUZZLEFX01".to_string(),
        )),
    );
    bridge.asset_manager_mut().add_prototype(
        "GhostAnimHlod".to_string(),
        Box::new(ww3d_assets::prototypes::HlodPrototype {
            name: "GhostAnimHlod".to_string(),
            hierarchy_name: "GhostAnimHierarchy".to_string(),
            version: 1,
            lods: vec![ww3d_assets::prototypes::HlodLodEntry {
                max_screen_size: 0.0,
                models: vec![
                    ww3d_assets::prototypes::HlodSubObject {
                        name: "GhostHlodBody".to_string(),
                        bone_index: 1,
                    },
                    ww3d_assets::prototypes::HlodSubObject {
                        name: "MUZZLEFX01".to_string(),
                        bone_index: 1,
                    },
                ],
            }],
            aggregates: Vec::new(),
            proxy_entries: Vec::new(),
        }),
    );

    let frozen = GameMat4::from_translation(GameVec3::new(4.0, 5.0, 6.0));
    let mut model_draw = ModelDrawState {
        source: ModelDrawSourceIdentity {
            runtime_draw_ordinal: 0,
            module_name: "W3DModelDraw".to_string(),
            module_tag: "W3DModelDrawTag".to_string(),
            module_tag_name_key: 17,
        },
        logic_drawable_id: 44,
        model_name: "GhostAnimHlod".to_string(),
        world_transform: GameMat4::IDENTITY,
        render_object_scale: Some(1.25),
        render_object_color: Some(0x7f10_2030),
        condition_flags_bits: 0,
        bone_overrides: vec![generals_presentation::draw::BoneOverrideState {
            bone_index: 1,
            transform: frozen,
        }],
        animation_name: Some("Idle".to_string()),
        animation_time: 0.5,
        animation_mode: 3,
        mesh_uv_overrides: Vec::new(),
        sub_object_visibility: vec![generals_presentation::draw::SubObjectVisibilityState {
            sub_object_name: "GhostHlodBody".to_string(),
            hidden: false,
        }],
        weapon_bone_bindings: ModelDrawWeaponBoneBindings::default(),
    };
    let _ = model_draw.animation_mode;
    let source = W3DGhostSnapshotCaptureSource {
        object_id: 9004,
        drawable_id: 44,
        drawable_effectively_hidden: false,
        drawable_transform: generals_sim::w3d_ghost::Matrix3x4::IDENTITY,
        drawable_scale: [1.0, 1.0, 1.0],
        model_draws: vec![model_draw],
        geometry: generals_sim::w3d_ghost::ParentGeometrySnapshot {
            geometry_type: 2,
            is_small: false,
            major_radius: 4.0,
            minor_radius: 3.0,
            position: [1.0, 2.0, 3.0],
            angle: 0.25,
        },
    };

    let capture = bridge
        .materialize_exact_mesh_w3d_ghost_capture(&source, None)
        .expect("HLOD with frozen bone frame should capture");
    assert_eq!(capture.render_objects[0].class_id, RenderObjectClass::HLod);
    assert_eq!(capture.render_objects[0].sub_objects.len(), 2);
    // BoneOverrideState matches C++ Control_Bone relative_tm
    // (pivot.cpp Capture_Update: Transform = Transform * CapTransform).
    // Bind pose child (2,0,0) * relative frozen (4,5,6) = (6,5,6).
    let expected_child = GameMat4::from_translation(GameVec3::new(2.0, 0.0, 0.0)) * frozen;
    assert_eq!(
        capture.render_objects[0].sub_objects[0].transform,
        generals_sim::w3d_ghost::Matrix3x4::from_logic_matrix(expected_child)
    );
    assert!(capture.render_objects[0].sub_objects[0].visible);
    assert!(
        !capture.render_objects[0].sub_objects[1].visible,
        "MUZZLEFX substring hide"
    );
}

fn register_animated_hlod_fixture(
    bridge: &mut RenderBridge,
    model_name: &str,
    anim_name: &str,
) {
    use ww3d_assets::prototypes::{
        AnimationChannelData, AnimationPrototype, HierarchyPrototype, HlodLodEntry,
        HlodPrototype, HlodSubObject,
    };
    use ww3d_core::{W3dPivotStruct, W3dVectorStruct};

    let mut name_bytes = [0u8; 16];
    name_bytes[..4].copy_from_slice(b"BONE");
    let mut root_name = [0u8; 16];
    root_name[..4].copy_from_slice(b"ROOT");
    let mut hierarchy = HierarchyPrototype::new("GhostAnimPoseHierarchy".to_string());
    hierarchy.pivots = vec![
        W3dPivotStruct {
            name: root_name,
            parent_idx: -1,
            translation: W3dVectorStruct {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            euler_angles: W3dVectorStruct {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        },
        W3dPivotStruct {
            name: name_bytes,
            parent_idx: 0,
            translation: W3dVectorStruct {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
            euler_angles: W3dVectorStruct {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        },
    ];
    hierarchy.num_pivots = 2;
    hierarchy.recompute_bind_transforms();
    bridge
        .asset_manager_mut()
        .add_prototype(hierarchy.name.clone(), Box::new(hierarchy));

    let mut animation =
        AnimationPrototype::new(anim_name.to_string(), "GhostAnimPoseHierarchy".to_string());
    animation.num_frames = 3;
    animation.frame_rate = 30;
    animation.channels.push(AnimationChannelData {
        first_frame: 0,
        last_frame: 2,
        vector_len: 1,
        flags: 0,
        pivot: 1,
        data: vec![0.0, 4.0, 5.0],
    });
    bridge
        .asset_manager_mut()
        .add_prototype(animation.name.clone(), Box::new(animation));

    bridge.asset_manager_mut().add_prototype(
        "GhostAnimPoseBody".to_string(),
        Box::new(ww3d_assets::prototypes::MeshPrototype::new(
            "GhostAnimPoseBody".to_string(),
        )),
    );
    bridge.asset_manager_mut().add_prototype(
        "MUZZLEFX_POSE".to_string(),
        Box::new(ww3d_assets::prototypes::MeshPrototype::new(
            "MUZZLEFX_POSE".to_string(),
        )),
    );
    bridge.asset_manager_mut().add_prototype(
        model_name.to_string(),
        Box::new(HlodPrototype {
            name: model_name.to_string(),
            hierarchy_name: "GhostAnimPoseHierarchy".to_string(),
            version: 1,
            lods: vec![HlodLodEntry {
                max_screen_size: 0.0,
                models: vec![
                    HlodSubObject {
                        name: "GhostAnimPoseBody".to_string(),
                        bone_index: 1,
                    },
                    HlodSubObject {
                        name: "MUZZLEFX_POSE".to_string(),
                        bone_index: 1,
                    },
                ],
            }],
            aggregates: Vec::new(),
            proxy_entries: Vec::new(),
        }),
    );
}

#[test]
fn exact_hlod_ghost_capture_freezes_anim_applied_pose_without_bone_override() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    register_animated_hlod_fixture(&mut bridge, "GhostAnimPoseHlod", "IdlePose");

    let expected_mid = ww3d_assets::evaluate_htree_anim_worlds(
        bridge
            .asset_manager()
            .get_hierarchy_prototype("GhostAnimPoseHierarchy")
            .expect("hierarchy"),
        bridge
            .asset_manager()
            .get_prototype_as::<ww3d_assets::prototypes::AnimationPrototype>("IdlePose")
            .expect("animation"),
        ww3d_assets::fraction_to_hanim_frame(0.5, 3).expect("frame"),
        GameMat4::IDENTITY,
    )
    .expect("scratch pose")[1];
    let bind = GameMat4::from_translation(GameVec3::new(2.0, 0.0, 0.0));
    assert_ne!(expected_mid, bind);

    let model_draw = ModelDrawState {
        source: ModelDrawSourceIdentity {
            runtime_draw_ordinal: 0,
            module_name: "W3DModelDraw".to_string(),
            module_tag: "W3DModelDrawTag".to_string(),
            module_tag_name_key: 17,
        },
        logic_drawable_id: 55,
        model_name: "GhostAnimPoseHlod".to_string(),
        world_transform: GameMat4::IDENTITY,
        render_object_scale: Some(1.25),
        render_object_color: Some(0x7f10_2030),
        condition_flags_bits: 0,
        bone_overrides: Vec::new(),
        animation_name: Some("IdlePose".to_string()),
        animation_time: 0.5,
        animation_mode: 1,
        mesh_uv_overrides: Vec::new(),
        sub_object_visibility: Vec::new(),
        weapon_bone_bindings: ModelDrawWeaponBoneBindings::default(),
    };
    let source = W3DGhostSnapshotCaptureSource {
        object_id: 9005,
        drawable_id: 55,
        drawable_effectively_hidden: false,
        drawable_transform: generals_sim::w3d_ghost::Matrix3x4::IDENTITY,
        drawable_scale: [1.0, 1.0, 1.0],
        model_draws: vec![model_draw.clone()],
        geometry: generals_sim::w3d_ghost::ParentGeometrySnapshot {
            geometry_type: 2,
            is_small: false,
            major_radius: 4.0,
            minor_radius: 3.0,
            position: [1.0, 2.0, 3.0],
            angle: 0.25,
        },
    };

    let capture = bridge
        .materialize_exact_mesh_w3d_ghost_capture(&source, None)
        .expect("anim-applied HLOD child should capture");
    assert_eq!(
        capture.render_objects[0].sub_objects[0].transform,
        generals_sim::w3d_ghost::Matrix3x4::from_logic_matrix(expected_mid)
    );
    assert!(capture.render_objects[0].sub_objects[0].visible);
    assert!(!capture.render_objects[0].sub_objects[1].visible);
    assert!(capture.render_objects[0].sub_objects[0].visible);

    let mut later = model_draw;
    later.animation_time = 1.0;
    let later_source = W3DGhostSnapshotCaptureSource {
        object_id: 9005,
        drawable_id: 55,
        drawable_effectively_hidden: false,
        drawable_transform: generals_sim::w3d_ghost::Matrix3x4::IDENTITY,
        drawable_scale: [1.0, 1.0, 1.0],
        model_draws: vec![later],
        geometry: source.geometry.clone(),
    };
    let later_capture = bridge
        .materialize_exact_mesh_w3d_ghost_capture(&later_source, None)
        .expect("later frame still materializes");
    assert_ne!(
        later_capture.render_objects[0].sub_objects[0].transform,
        capture.render_objects[0].sub_objects[0].transform
    );
    assert_eq!(
        capture.render_objects[0].sub_objects[0].transform,
        generals_sim::w3d_ghost::Matrix3x4::from_logic_matrix(expected_mid)
    );

    let animation = bridge
        .asset_manager()
        .get_prototype_as::<ww3d_assets::prototypes::AnimationPrototype>("IdlePose")
        .expect("shared animation");
    assert_eq!(animation.channels[0].data, vec![0.0, 4.0, 5.0]);
}

fn exact_mesh_ghost_model_draw(drawable_id: u32) -> ModelDrawState {
    ModelDrawState {
        source: ModelDrawSourceIdentity {
            runtime_draw_ordinal: 0,
            module_name: "W3DModelDraw".to_string(),
            module_tag: "W3DModelDrawTag".to_string(),
            module_tag_name_key: 17,
        },
        logic_drawable_id: drawable_id,
        model_name: "GhostMesh".to_string(),
        world_transform: glam::Mat4::IDENTITY,
        render_object_scale: Some(1.5),
        render_object_color: Some(0x7f10_2030),
        condition_flags_bits: 0,
        bone_overrides: Vec::new(),
        animation_name: None,
        animation_time: 0.0,
        animation_mode: 0,
        mesh_uv_overrides: Vec::new(),
        sub_object_visibility: Vec::new(),
        weapon_bone_bindings: ModelDrawWeaponBoneBindings::default(),
    }
}

fn exact_mesh_ghost_source(
    drawable_id: u32,
    model_draw: ModelDrawState,
) -> W3DGhostSnapshotCaptureSource {
    W3DGhostSnapshotCaptureSource {
        object_id: 9001,
        drawable_id,
        drawable_effectively_hidden: false,
        drawable_transform: generals_sim::w3d_ghost::Matrix3x4::IDENTITY,
        drawable_scale: [1.0, 1.0, 1.0],
        model_draws: vec![model_draw],
        geometry: generals_sim::w3d_ghost::ParentGeometrySnapshot {
            geometry_type: 2,
            is_small: false,
            major_radius: 4.0,
            minor_radius: 3.0,
            position: [1.0, 2.0, 3.0],
            angle: 0.25,
        },
    }
}

#[test]
fn exact_mesh_ghost_capture_materializes_committed_model_draw() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    register_test_model(&mut bridge, "GhostMesh");

    let source = exact_mesh_ghost_source(37, exact_mesh_ghost_model_draw(37));
    let capture = bridge
        .materialize_exact_mesh_w3d_ghost_capture(&source, None)
        .expect("complete committed Mesh state should materialize");

    assert!(!capture.drawable_effectively_hidden);
    assert_eq!(capture.render_objects.len(), 1);
    assert_eq!(capture.render_objects[0].name, "GhostMesh");
    assert_eq!(capture.render_objects[0].scale, 1.0);
    assert_eq!(capture.render_objects[0].geometry_scale, 1.5);
    assert_eq!(capture.render_objects[0].color, 0x7f10_2030);
    assert_eq!(capture.render_objects[0].class_id, RenderObjectClass::Mesh);
    assert!(capture.render_objects[0].sub_objects.is_empty());
    assert_eq!(capture.geometry.position, [1.0, 2.0, 3.0]);
}

#[test]
fn ghost_capture_uses_receiving_client_recoil() {
    crate::test_support::ensure_ambient_host();
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "ghost_capture_uses_receiving_client_recoil",
    ) {
        return;
    }
    use crate::core::game_client::GameClient;

    let mut factory = game_engine::common::thing::ThingFactory::new();
    let template = factory.new_template("GhostRecoilOwner");
    let mut owner = Box::new(GameClient::new().unwrap());
    let mut peer = Box::new(GameClient::new().unwrap());
    let owner_id = owner.create_drawable_from_template(&template).unwrap();
    let peer_id = peer.create_drawable_from_template(&template).unwrap();
    assert_eq!(owner_id, peer_id);
    owner.bind_drawable_to_object(owner_id, 9001).unwrap();
    peer.bind_drawable_to_object(peer_id, 9001).unwrap();
    let apply_recoil = |client: &mut GameClient, id, impulse| {
        let basic = client.find_drawable_by_id_mut(id).unwrap().as_any_mut()
            .downcast_mut::<crate::drawable::BasicDrawable>().unwrap();
        basic.apply_recoil_impulse(impulse, 0.0);
        basic.integrate_recoil_visual();
        basic.recoil_visual().to_glam()
    };
    let owner_recoil = apply_recoil(&mut owner, owner_id, 0.3);
    let peer_recoil = apply_recoil(&mut peer, peer_id, 0.8);
    assert_ne!(owner_recoil, glam::Mat4::IDENTITY);
    assert_ne!(owner_recoil, peer_recoil);

    let bridge = owner.render_bridge_mut();
    register_test_model(bridge, "GhostMesh");
    let mut camera = Camera::perspective(
        "ghost-recoil".to_string(), 60.0_f32.to_radians(), 16.0 / 9.0, 0.1, 100.0,
    );
    camera.set_position(WwVec3::new(0.0, 0.0, -20.0));
    camera.look_at(WwVec3::ZERO, WwVec3::Y);
    bridge.begin_frame(&camera, 1.0 / 30.0);
    let source = exact_mesh_ghost_source(owner_id.0, exact_mesh_ghost_model_draw(owner_id.0));
    let model_draw = &source.model_draws[0];
    let mut submission = DrawSubmission::default();
    submission.drawable_id = DrawableId(source.drawable_id);
    submission.owner_object_id = Some(source.object_id);
    submission.legacy_model_draw_source = Some(model_draw.source.clone());
    submission.legacy_render_object_transform = Some(model_draw.world_transform);
    submission.legacy_render_object_scale = model_draw.render_object_scale;
    submission.legacy_render_object_color = model_draw.render_object_color;
    submission.model_name = model_draw.model_name.clone();
    submission.bounding_sphere = BoundingSphere::new(WwVec3::ZERO, 4.0);
    bridge.submit(submission);
    bridge.flush();

    let expected = generals_sim::w3d_ghost::Matrix3x4::from_logic_matrix(owner_recoil);
    let captured = owner.capture_w3d_ghost_snapshot(&source).unwrap();
    assert_eq!(captured.render_objects[0].transform, expected);
    assert_ne!(captured.render_objects[0].transform,
        generals_sim::w3d_ghost::Matrix3x4::from_logic_matrix(peer_recoil));
}

#[test]
fn exact_mesh_ghost_capture_rejects_identity_and_dynamic_state() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    register_test_model(&mut bridge, "GhostMesh");

    let mismatched = exact_mesh_ghost_source(37, exact_mesh_ghost_model_draw(38));
    assert!(
        bridge
            .materialize_exact_mesh_w3d_ghost_capture(&mismatched, None)
            .is_none()
    );

    let mut animated = exact_mesh_ghost_model_draw(37);
    animated.animation_name = Some("Idle".to_string());
    let animated_source = exact_mesh_ghost_source(37, animated);
    assert!(
        bridge
            .materialize_exact_mesh_w3d_ghost_capture(&animated_source, None)
            .is_none()
    );
}

#[test]
fn capture_window_generation_is_bound_to_the_flushed_draw_submission() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    register_test_model(&mut bridge, "GhostMesh");
    let mut camera = Camera::perspective(
        "capture-window".to_string(),
        60.0_f32.to_radians(),
        16.0 / 9.0,
        0.1,
        100.0,
    );
    camera.set_position(WwVec3::new(0.0, 0.0, -20.0));
    camera.look_at(WwVec3::ZERO, WwVec3::Y);
    bridge.begin_frame(&camera, 1.0 / 30.0);

    let source = exact_mesh_ghost_source(37, exact_mesh_ghost_model_draw(37));
    let model_draw = &source.model_draws[0];
    let mut submission = DrawSubmission::default();
    submission.drawable_id = DrawableId(source.drawable_id);
    submission.owner_object_id = Some(source.object_id);
    submission.legacy_model_draw_source = Some(model_draw.source.clone());
    submission.legacy_render_object_transform = Some(model_draw.world_transform);
    submission.legacy_render_object_scale = model_draw.render_object_scale;
    submission.legacy_render_object_color = model_draw.render_object_color;
    submission.model_name = model_draw.model_name.clone();
    submission.bounding_sphere = BoundingSphere::new(WwVec3::ZERO, 4.0);
    bridge.submit(submission);
    bridge.flush();

    let drained = bridge.drain_scene_submissions();
    assert_eq!(drained.len(), 1);
    let generation = drained[0]
        .submission
        .capture_window_generation
        .expect("flushed submission receives renderer generation");
    assert_eq!(
        bridge.capture_window_generation_for_source(&source),
        Some(generation)
    );
    let capture = bridge
        .materialize_exact_mesh_w3d_ghost_capture_at(&source, generation, None)
        .expect("matching flushed submission is materializable");
    assert_eq!(capture.capture_window_generation, Some(generation));

    let mut stale = source.clone();
    stale.model_draws[0].source.runtime_draw_ordinal = 1;
    assert!(
        bridge
            .capture_window_generation_for_source(&stale)
            .is_none()
    );
    assert!(
        bridge
            .materialize_exact_mesh_w3d_ghost_capture_at(&source, generation.wrapping_add(1), None)
            .is_none()
    );
}

#[test]
fn test_bridge_frustum_culling() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    let mut camera = Camera::perspective(
        "test".to_string(),
        60.0_f32.to_radians(),
        16.0 / 9.0,
        0.1,
        100.0,
    );
    camera.set_position(WwVec3::new(0.0, 10.0, 0.0));
    camera.look_at(WwVec3::new(0.0, 10.0, 1.0), WwVec3::Y);

    bridge.begin_frame(&camera, 0.016);

    let near = DrawSubmission {
        drawable_id: DrawableId(1),
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 1.0),
        opaque: true,
        ..Default::default()
    };
    bridge.submit(near);

    let far = DrawSubmission {
        drawable_id: DrawableId(2),
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 1.0),
        world_transform: GameMat4::from_translation(GameVec3::new(0.0, 10.0, 500.0)),
        opaque: true,
        ..Default::default()
    };
    bridge.submit(far);

    bridge.flush();

    let stats = bridge.stats();
    assert_eq!(stats.submissions_received, 2);
    assert!(stats.culled >= 1);
}

#[test]
fn test_draw_submission_default() {
    crate::test_support::ensure_ambient_host();
    let s = DrawSubmission::default();
    assert_eq!(s.drawable_id, DrawableId(0));
    assert!(s.model_name.is_empty());
    assert!(!s.transparent);
    assert!(s.opaque);
}

#[test]
fn test_model_cache() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    assert!(!bridge.is_model_loaded("TestModel"));
    bridge.mark_model_loaded("TestModel");
    assert!(!bridge.is_model_loaded("TestModel"));
    assert!(!bridge.is_model_loaded("testmodel"));
    bridge.clear_model_cache();
    assert!(!bridge.is_model_loaded("TestModel"));
}

#[test]
fn drained_submissions_skip_unresolved_models_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    let mut camera = Camera::perspective(
        "fallback_scene".to_string(),
        60.0_f32.to_radians(),
        16.0 / 9.0,
        0.1,
        1000.0,
    );
    camera.set_position(WwVec3::new(0.0, 50.0, -100.0));
    camera.look_at(WwVec3::ZERO, WwVec3::Y);

    bridge.begin_frame(&camera, 0.016);
    bridge.submit(DrawSubmission {
        drawable_id: DrawableId(1),
        model_name: "MissingModel".to_string(),
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 10.0),
        opaque: true,
        ..Default::default()
    });
    bridge.flush();

    let drained = bridge.drain_scene_submissions();
    assert!(drained.is_empty());
    assert!(!bridge.is_model_loaded("MissingModel"));
}

#[test]
fn drained_submissions_identify_asset_model_resolution_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    bridge.asset_manager_mut().add_prototype(
        "realmodel".to_string(),
        Box::new(ww3d_assets::prototypes::MeshPrototype::new(
            "RealModel".to_string(),
        )),
    );

    let mut camera = Camera::perspective(
        "asset_scene".to_string(),
        60.0_f32.to_radians(),
        16.0 / 9.0,
        0.1,
        1000.0,
    );
    camera.set_position(WwVec3::new(0.0, 50.0, -100.0));
    camera.look_at(WwVec3::ZERO, WwVec3::Y);

    bridge.begin_frame(&camera, 0.016);
    bridge.submit(DrawSubmission {
        drawable_id: DrawableId(1),
        model_name: "RealModel".to_string(),
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 10.0),
        opaque: true,
        ..Default::default()
    });
    bridge.flush();

    let drained = bridge.drain_scene_submissions();
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].model_resolution, Some(ModelResolution::Asset));

    bridge.clear_model_cache();
    assert!(!bridge.is_model_loaded("RealModel"));
    bridge.begin_frame(&camera, 0.016);
    bridge.submit(DrawSubmission {
        drawable_id: DrawableId(2),
        model_name: "RealModel".to_string(),
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 10.0),
        opaque: true,
        ..Default::default()
    });
    bridge.flush();
    let drained_after_clear = bridge.drain_scene_submissions();
    assert_eq!(
        drained_after_clear[0].model_resolution,
        Some(ModelResolution::Asset)
    );
}

#[test]
fn drawable_mesh_keys_cover_requested_file_and_loaded_prototype_names() {
    crate::test_support::ensure_ambient_host();
    let mut mesh = ww3d_assets::prototypes::MeshPrototype::new("TankBody".to_string());
    let entries = vec![("GUTank_Body", &mesh)];
    let keys = drawable_mesh_keys("GUTank", std::path::Path::new("Art/GUTank.w3d"), &entries);

    assert_eq!(
        keys,
        vec![
            "gutank".to_string(),
            "gutank.w3d".to_string(),
            "gutank_body".to_string(),
            "tankbody".to_string(),
        ]
    );

    mesh.name = "GUTank".to_string();
    let entries = vec![("GUTank", &mesh)];
    let deduped = drawable_mesh_keys("GUTank", std::path::Path::new("GUTank.w3d"), &entries);
    assert_eq!(
        deduped,
        vec!["gutank".to_string(), "gutank.w3d".to_string()]
    );
}

#[test]
fn drawable_mesh_data_from_prototypes_concatenates_real_w3d_geometry() {
    crate::test_support::ensure_ambient_host();
    use ww3d_core::{W3dTexCoordStruct, W3dTriangleStruct, W3dVectorStruct};

    let mut body = ww3d_assets::prototypes::MeshPrototype::new("Body".to_string());
    body.vertices = vec![
        W3dVectorStruct {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        W3dVectorStruct {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        W3dVectorStruct {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
    ];
    body.normals = vec![
        W3dVectorStruct {
            x: 0.0,
            y: 0.0,
            z: 1.0
        };
        3
    ];
    body.stage_texcoords = vec![vec![
        W3dTexCoordStruct { u: 0.0, v: 0.0 },
        W3dTexCoordStruct { u: 1.0, v: 0.0 },
        W3dTexCoordStruct { u: 0.0, v: 1.0 },
    ]];
    body.triangles = vec![W3dTriangleStruct {
        vindex: [0, 1, 2],
        attributes: 0,
        normal: W3dVectorStruct {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        distance: 0.0,
    }];

    let mut turret = ww3d_assets::prototypes::MeshPrototype::new("Turret".to_string());
    turret.vertices = vec![
        W3dVectorStruct {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
        W3dVectorStruct {
            x: 3.0,
            y: 0.0,
            z: 0.0,
        },
        W3dVectorStruct {
            x: 2.0,
            y: 1.0,
            z: 0.0,
        },
    ];
    turret.triangles = vec![W3dTriangleStruct {
        vindex: [0, 1, 2],
        attributes: 0,
        normal: W3dVectorStruct {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        distance: 0.0,
    }];

    let entries = vec![("Body", &body), ("Turret", &turret)];
    let (vertices, indices, texture_name) =
        drawable_mesh_data_from_prototypes(&entries).expect("mesh data should convert");

    assert_eq!(vertices.len(), 6);
    assert_eq!(indices, vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(vertices[1].position, [1.0, 0.0, 0.0]);
    assert_eq!(vertices[1].normal, [0.0, 0.0, 1.0]);
    assert_eq!(vertices[1].uv, [1.0, 0.0]);
    assert_eq!(vertices[4].position, [3.0, 0.0, 0.0]);
    assert_eq!(texture_name, None);
}

#[test]
fn test_render_state_summary_for_fixed_gameplay_scene() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    register_test_model(&mut bridge, "AVTank");
    register_test_model(&mut bridge, "ABPowerPlant");
    let mut camera = Camera::perspective(
        "fixed_scene".to_string(),
        60.0_f32.to_radians(),
        16.0 / 9.0,
        0.1,
        1000.0,
    );
    camera.set_position(WwVec3::new(0.0, 80.0, -180.0));
    camera.look_at(WwVec3::new(0.0, 0.0, 0.0), WwVec3::Y);

    bridge.begin_frame(&camera, 1.0 / 30.0);

    let tank_flags = RenderConditionFlags::PRISTINE
        | RenderConditionFlags::MOVING
        | RenderConditionFlags::SELECTED
        | RenderConditionFlags::NIGHT;
    bridge.submit(DrawSubmission {
        drawable_id: DrawableId(100),
        model_name: "AVTank".to_string(),
        world_transform: GameMat4::from_translation(GameVec3::new(0.0, 0.0, 60.0)),
        condition_flags: tank_flags,
        render_state: RenderStateOverrides::from_condition_flags(tank_flags),
        mesh_uv_overrides: vec![
            MeshUvOverride {
                mesh_name_prefix: "TREADSL".to_string(),
                u_offset: 0.25,
                v_offset: 0.0,
            },
            MeshUvOverride {
                mesh_name_prefix: "TREADSR".to_string(),
                u_offset: 0.25,
                v_offset: 0.0,
            },
        ],
        sub_object_visibility: vec![
            SubObjectVisibility {
                sub_object_name: "muzzleflash01".to_string(),
                hidden: true,
            },
            SubObjectVisibility {
                sub_object_name: "payloadcrate".to_string(),
                hidden: false,
            },
        ],
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 12.0),
        bounding_box: AABox::new(WwVec3::new(-6.0, 0.0, -8.0), WwVec3::new(6.0, 8.0, 8.0)),
        opaque: true,
        transparent: false,
        cast_shadow: true,
        ..Default::default()
    });

    let damaged_flags = RenderConditionFlags::DAMAGED | RenderConditionFlags::SNOW;
    bridge.submit(DrawSubmission {
        drawable_id: DrawableId(101),
        model_name: "ABPowerPlant".to_string(),
        world_transform: GameMat4::from_translation(GameVec3::new(40.0, 0.0, 90.0)),
        condition_flags: damaged_flags,
        render_state: RenderStateOverrides::from_condition_flags(damaged_flags),
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 20.0),
        opaque: true,
        transparent: false,
        cast_shadow: true,
        ..Default::default()
    });

    bridge.flush();

    let summary = bridge.render_state_summary();
    assert_eq!(summary.stats.submissions_received, 2);
    assert_eq!(summary.stats.rendered, 2);
    assert_eq!(summary.objects.len(), 2);
    assert_eq!(summary.projectile_streams.len(), 0);
    assert_eq!(summary.objects[0].drawable_id, 100);
    assert_eq!(summary.objects[0].mesh_uv_override_count, 2);
    assert_eq!(
        summary.objects[0].mesh_uv_overrides,
        vec![
            MeshUvOverrideStateSummary {
                mesh_name_prefix: "TREADSL".to_string(),
                u_offset_bits: 0.25_f32.to_bits(),
                v_offset_bits: 0.0_f32.to_bits(),
            },
            MeshUvOverrideStateSummary {
                mesh_name_prefix: "TREADSR".to_string(),
                u_offset_bits: 0.25_f32.to_bits(),
                v_offset_bits: 0.0_f32.to_bits(),
            },
        ]
    );
    assert_eq!(summary.objects[0].sub_object_visibility_count, 2);
    assert_eq!(
        summary.objects[0].sub_object_visibility,
        vec![
            SubObjectVisibilityStateSummary {
                sub_object_name: "muzzleflash01".to_string(),
                hidden: true,
            },
            SubObjectVisibilityStateSummary {
                sub_object_name: "payloadcrate".to_string(),
                hidden: false,
            },
        ]
    );
    assert!(summary.objects[0].selected);
    assert!(summary.objects[0].night);
    assert_eq!(summary.objects[1].drawable_id, 101);
    assert!(summary.objects[1].snow);
    assert_eq!(summary.fingerprint, 0x9a2e2a9a0a0e585e);
}

#[test]
fn test_render_state_summary_tracks_hidden_shroud_and_fx_streams() {
    crate::test_support::ensure_ambient_host();
    let mut bridge = RenderBridge::new();
    register_test_model(&mut bridge, "FXExplosion");
    let mut camera = Camera::perspective(
        "fx_scene".to_string(),
        60.0_f32.to_radians(),
        4.0 / 3.0,
        0.1,
        1000.0,
    );
    camera.set_position(WwVec3::new(0.0, 40.0, -100.0));
    camera.look_at(WwVec3::new(0.0, 0.0, 0.0), WwVec3::Y);

    bridge.begin_frame(&camera, 1.0 / 30.0);

    let hidden_flags = RenderConditionFlags::AWAITING_CONSTRUCTION;
    bridge.submit(DrawSubmission {
        drawable_id: DrawableId(200),
        model_name: "ShroudCell".to_string(),
        condition_flags: hidden_flags,
        render_state: RenderStateOverrides::from_condition_flags(hidden_flags),
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 8.0),
        ..Default::default()
    });

    let fire_flags = RenderConditionFlags::AFLAME;
    bridge.submit(DrawSubmission {
        drawable_id: DrawableId(201),
        model_name: "FXExplosion".to_string(),
        world_transform: GameMat4::from_translation(GameVec3::new(-20.0, 0.0, 40.0)),
        condition_flags: fire_flags,
        render_state: RenderStateOverrides::from_condition_flags(fire_flags),
        bounding_sphere: BoundingSphere::new(WwVec3::ZERO, 6.0),
        opaque: false,
        transparent: true,
        cast_shadow: false,
        ..Default::default()
    });

    RenderBridge::submit_projectile_stream(
        &mut bridge,
        ProjectileStreamSubmission {
            drawable_id: 202,
            lines: vec![
                vec![GameVec3::new(0.0, 0.0, 0.0), GameVec3::new(8.0, 0.0, 0.0)],
                vec![GameVec3::new(8.0, 0.0, 0.0), GameVec3::new(12.0, 4.0, 0.0)],
            ],
            texture_name: "EXLaser".to_string(),
            width: 2.5,
            tile_factor: 1.25,
            scroll_rate: 0.75,
        },
    );

    bridge.flush();

    let summary = bridge.render_state_summary();
    assert_eq!(summary.stats.submissions_received, 2);
    assert_eq!(summary.stats.hidden, 1);
    assert_eq!(summary.stats.rendered, 1);
    assert_eq!(summary.stats.transparent_draws, 1);
    assert_eq!(summary.objects.len(), 1);
    assert_eq!(summary.objects[0].drawable_id, 201);
    assert!(summary.objects[0].transparent);
    assert_eq!(summary.projectile_streams.len(), 1);
    assert_eq!(summary.projectile_streams[0].drawable_id, 202);
    assert_eq!(summary.projectile_streams[0].line_count, 2);
    assert_eq!(summary.projectile_streams[0].point_count, 4);
    assert_eq!(summary.fingerprint, 0x91b4d089c7211e84);
}

#[test]
fn test_create_default_game_scene() {
    crate::test_support::ensure_ambient_host();
    let scene = create_default_game_scene();
    assert_eq!(scene.name(), "Game World");
}

#[test]
fn test_game_logic_to_wwvegas_transform_identity() {
    crate::test_support::ensure_ambient_host();
    let m = GameMat4::IDENTITY;
    assert_eq!(game_logic_to_wwvegas_transform(m), GameMat4::IDENTITY);
}

#[test]
fn test_game_logic_to_wwvegas_vec3() {
    crate::test_support::ensure_ambient_host();
    let v = GameVec3::new(1.0, 2.0, 3.0);
    let converted = game_logic_to_wwvegas_vec3(v);
    assert!((converted.x - 1.0).abs() < f32::EPSILON);
    assert!((converted.y - 2.0).abs() < f32::EPSILON);
    assert!((converted.z - 3.0).abs() < f32::EPSILON);
}

#[test]
fn ghost_scene_freeze_is_owned_stable_and_event_driven() {
    crate::test_support::ensure_ambient_host();
    use generals_sim::w3d_ghost::{
        Matrix3x4, ParentGeometrySnapshot, RenderObjectClass, RenderObjectState, W3DDrawableInfo,
    };
    use generals_sim::w3d_ghost::W3DRenderObjectSnapshot;

    let key = W3DGhostSnapshotKey {
        ghost_id: 9,
        player_index: 0,
        snapshot_index: 0,
    };
    let snapshot = FrozenW3DGhostSnapshot {
        key,
        parent_object_id: Some(77),
        drawable_info: W3DDrawableInfo {
            drawable_id: 0,
            flags: 0x20,
            shroud_status_object_id: 77,
        },
        parent_geometry: Some(ParentGeometrySnapshot {
            geometry_type: 2,
            is_small: false,
            major_radius: 4.0,
            minor_radius: 3.0,
            position: [1.0, 2.0, 3.0],
            angle: 0.5,
        }),
        render_object: W3DRenderObjectSnapshot::new(RenderObjectState {
            name: "Tank".to_string(),
            scale: 1.25,
            geometry_scale: 1.25,
            color: 0xff00ff00,
            transform: Matrix3x4::IDENTITY,
            sub_objects: Vec::new(),
            class_id: RenderObjectClass::HLod,
        }),
    };

    let mut bridge = RenderBridge::new();
    bridge.apply_ghost_scene_events([
        FrozenW3DGhostSceneEvent::RemoveParentObject {
            ghost_id: 9,
            parent_object_id: 77,
        },
        FrozenW3DGhostSceneEvent::UpsertSnapshot(snapshot.clone()),
    ]);
    let frozen = bridge.freeze_ghost_scene();
    assert_eq!(frozen.revision, 1);
    assert_eq!(frozen.snapshots, vec![snapshot]);
    assert_eq!(frozen.hidden_parent_object_ids, vec![77]);

    bridge.apply_ghost_scene_events([
        FrozenW3DGhostSceneEvent::RemoveSnapshot(key),
        FrozenW3DGhostSceneEvent::RestoreParentObject {
            ghost_id: 9,
            parent_object_id: 77,
        },
    ]);
    let removed = bridge.freeze_ghost_scene();
    assert_eq!(removed.revision, 2);
    assert!(removed.snapshots.is_empty());
    assert!(removed.hidden_parent_object_ids.is_empty());
    assert_eq!(frozen.snapshots[0].render_object.render_object.name, "Tank");
}

#[test]
fn ownerless_scene_submission_declines_without_touching_any_client() {
    use game_engine::common::system::geometry::Coord3D;
    use game_engine::common::system::scene_submission::{SceneLineDesc, SceneSubmission};
    let client = crate::core::game_client::GameClient::new().expect("client");
    let desc = SceneLineDesc {
        start: Coord3D::new(0.0, 0.0, 0.0),
        end: Coord3D::new(10.0, 0.0, 1.0),
        width: 2.0,
        color_r: 1.0,
        color_g: 0.0,
        color_b: 0.0,
        scroll_rate: 0.0,
        opacity: 1.0,
        texture_name: Some("EXLaser.tga".to_string()),
        tile_factor: 1.0,
        visible: true,
    };
    assert!(LiveClientSceneSubmission.submit_line(7, &desc).is_none());
    assert!(client.render_bridge().snapshot_visible_scene_lines().is_empty());
}
