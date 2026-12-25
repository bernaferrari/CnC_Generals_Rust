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
