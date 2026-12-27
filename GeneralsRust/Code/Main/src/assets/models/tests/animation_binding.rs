use super::*;

#[test]
fn w3d_companion_animation_external_binding_wins_over_local_clip() {
    let loader = W3DLoader::new();
    let geometry = loader
        .load_model_from_bytes(&visibility_hlod_fixture(), "geometry")
        .expect("source-shaped geometry fixture should parse");
    let companion = loader
        .load_companion_animation_from_bytes(
            &companion_animation_fixture("VIS_HIER", "EXTERNAL", 4.0, 12.0),
            "VIS_HIER.EXTERNAL",
        )
        .expect("animation-only companion should parse through HAnim path");
    let mut compressed_companion = companion.clone();
    compressed_companion.motion = W3dAnimationMotion::Compressed(
        ww3d_animation::HCompressedAnimClass::new(
            "EXTERNAL".into(), "VIS_HIER".into(), 2, 99,
            ww3d_animation::ANIM_FLAVOR_TIMECODED, 30.0,
        ),
    );
    assert!(companion.matches_draw_identity("vis_hier.external"));
    let W3dAnimationMotion::Raw(raw) = &companion.motion else {
        panic!("raw companion");
    };
    assert_eq!(
        raw.raw_pivot_pose(1, 1).translation.x, 12.0,
        "authored companion delta is retained"
    );
    assert_eq!(
        w3d_companion_animation_filename("VIS_HIER.EXTERNAL"),
        Some("EXTERNAL.w3d".to_string())
    );

    let binding = W3dAnimationBinding::companion("VIS_HIER.EXTERNAL", Arc::new(companion));
    assert!(geometry.animation_binding_is_compatible(&binding));
    let compressed_binding =
        W3dAnimationBinding::companion("VIS_HIER.EXTERNAL", Arc::new(compressed_companion));
    assert!(
        !geometry.animation_binding_is_compatible(&compressed_binding),
        "compressed channels for more pivots than the hierarchy must remain fail-closed"
    );

    let local_x = geometry
        .sample_animation(0, 1.0)
        .expect("local source clip should sample")[1][12];
    let external_x = geometry
        .sample_animation_binding(&binding, 1.0)
        .expect("exact external binding should sample")[1][12];
    assert_eq!(local_x, 3.0, "fixture local clip is only the bind pose");
    assert_eq!(
        external_x, 15.0,
        "C++ HTree composes the companion delta12 after the base pivot translation3"
    );

    let (transform, visible) = geometry
        .mesh_local_transform_and_visibility_for_binding(0, Some(&binding), 1.0)
        .expect("external companion must carry through the exact HLOD record");
    assert!(visible, "companion with no bit channel defaults to visible");
    assert!(
        (transform.w_axis.x - 15.0).abs() < 0.0001,
        "HLOD transform must retain base3 plus the selected companion delta12, got {transform:?}"
    );

    // A missing external binding becomes the source bind pose at the
    // collector boundary, not the geometry file's local animation zero.
    let bind_pose = geometry
        .mesh_local_transform_and_visibility_for_binding(0, None, 1.0)
        .expect("absent selected HAnim is a bind-pose request");
    assert!((bind_pose.0.w_axis.x - 3.0).abs() < 0.0001);
}

#[test]
fn w3d_companion_animation_retail_china_agent_asset_identity_when_available() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let candidates = [
        root.join("windows_game/extracted_big_files/W3DZH/Art/W3D/AIRNGR_ATB.W3D"),
        root.join("windows_game/extracted_big_files/W3DZH/art/w3d/AIRNGR_ATB.W3D"),
    ];
    let Some(path) = candidates.into_iter().find(|path| path.is_file()) else {
        eprintln!("skip: retail AIRNGR_ATB.W3D companion is not available on disk");
        return;
    };
    let paths = w3d_companion_animation_archive_path_variants("AIRngr_SKL.AIRngr_ATB")
        .expect("qualified retail Draw identity must yield exact companion paths");
    assert_eq!(
        w3d_companion_animation_filename("AIRngr_SKL.AIRngr_ATB"),
        Some("AIRngr_ATB.w3d".to_string())
    );
    assert!(
        paths.iter().any(|path| path == "Art/W3D/AIRNGR_ATB.W3D"),
        "case-only exact companion candidates must retain retail archive spelling: {paths:?}"
    );

    let bytes = std::fs::read(&path).expect("retail companion W3D bytes");
    let animation = W3DLoader::new()
        .load_companion_animation_from_bytes(&bytes, "AIRngr_SKL.AIRngr_ATB")
        .expect("retail China Agent companion must contain its exact HAnim");
    assert!(animation.matches_draw_identity("airngr_skl.airngr_atb"));
}

#[test]
fn htree_source_matrix_multiply_keeps_cxx_parent_local_and_capture_order() {
    let quarter_turn = std::f32::consts::FRAC_1_SQRT_2;
    let hierarchy = W3dHierarchy {
        name: "MATRIX_ORDER".to_string(),
        pivots: vec![
            W3dPivot {
                name: "ROOT".to_string(),
                parent_idx: u32::MAX,
                translation: [0.0; 3],
                euler_angles: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
            W3dPivot {
                name: "ROTATED_PARENT".to_string(),
                parent_idx: 0,
                translation: [0.0; 3],
                euler_angles: [0.0; 3],
                rotation: [0.0, 0.0, quarter_turn, quarter_turn],
            },
            W3dPivot {
                name: "LOCAL_CHILD".to_string(),
                parent_idx: 1,
                translation: [2.0, 0.0, 0.0],
                euler_angles: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
        ],
        pivot_fixups: Vec::new(),
    };
    let locals: Vec<_> = hierarchy.pivots.iter().map(mat4_from_pivot).collect();

    let globals = compute_htree_global_transforms_from_locals(&hierarchy, &locals)
        .expect("ordered affine HTree must evaluate");
    assert!(
        (Mat4::from_cols_array(&globals[2]).w_axis.truncate() - Vec3::new(0.0, 2.0, 0.0)).length()
            < 0.0001,
        "C++ Matrix3D::Multiply(parent, local) rotates the child's local translation"
    );

    let mut controls = vec![None; hierarchy.pivots.len()];
    controls[1] = Some(Mat4::from_translation(Vec3::X * 3.0).to_cols_array());
    let captured = compute_htree_global_transforms_from_locals_with_capture_controls(
        &hierarchy, &locals, &controls,
    )
    .expect("a valid C++ Capture_Bone control must evaluate");
    assert!(
        (Mat4::from_cols_array(&captured[2]).w_axis.truncate() - Vec3::new(0.0, 5.0, 0.0)).length()
            < 0.0001,
        "C++ Control_Bone post-multiplies the parent before descendants inherit it"
    );

    let loader_globals = W3DLoader::compute_global_transforms(&hierarchy)
        .expect("legacy HMODEL residual must use the same source matrix convention");
    assert!(
        (Mat4::from_cols_array(&loader_globals[2]).w_axis.truncate() - Vec3::new(0.0, 2.0, 0.0))
            .length()
            < 0.0001
    );
}

#[test]
fn raw_hanim_uses_cxx_integer_delta_postcomposition_and_duplicate_channel_rules() {
    let quarter_turn = std::f32::consts::FRAC_1_SQRT_2;
    let hierarchy = W3dHierarchy {
        name: "RAW_DELTA".to_string(),
        pivots: vec![
            W3dPivot {
                name: "ROOT".to_string(),
                parent_idx: u32::MAX,
                translation: [0.0; 3],
                euler_angles: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
            W3dPivot {
                name: "ANIMATED_PARENT".to_string(),
                parent_idx: 0,
                translation: [10.0, 0.0, 0.0],
                euler_angles: [0.0; 3],
                rotation: [0.0, 0.0, quarter_turn, quarter_turn],
            },
            W3dPivot {
                name: "CHILD".to_string(),
                parent_idx: 1,
                translation: [1.0, 0.0, 0.0],
                euler_angles: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
        ],
        pivot_fixups: Vec::new(),
    };
    let animation = raw_animation("RAW_DELTA_ANIM".to_string(), "RAW_DELTA".to_string(), 3, 30, vec![
            // C++ starts its raw node-motion loop at pivot one, so this
            // authored root channel must not affect the usable child pose.
            motion(0, 0, 0, 2, vec![100.0, 100.0, 100.0]),
            motion(1, 0, 1, 1, vec![2.0]),
            // `HRawAnimClass::add_channel` overwrites the prior X
            // pointer; the final source record is authoritative.
            motion(1, 0, 1, 1, vec![3.0]),
            motion(1, 6, 1, 1, vec![0.0, 0.0, quarter_turn, quarter_turn]),
        ], vec![visibility(1, u8::from(true), 1, 1, vec![0])]);

    let raw_one = sample_animation_local_transforms(&hierarchy, &animation, 1.25)
        .expect("fractional raw frame must use the C++ rounded integer frame");
    let raw_one_globals = compute_htree_global_transforms_from_locals(&hierarchy, &raw_one)
        .expect("valid raw HAnim hierarchy");
    assert!(
        (Mat4::from_cols_array(&raw_one_globals[2]).w_axis.truncate() - Vec3::new(9.0, 3.0, 0.0))
            .length()
            < 0.0001,
        "base Rz90 * delta Tx3 * delta Rz90 must rotate the child after preserving its bind pose"
    );
    assert_eq!(
        animation.visibility_for_pivot(1, 1.25),
        Some(false),
        "specialized Generals raw update uses the same rounded frame for visibility"
    );

    let raw_two = sample_animation_local_transforms(&hierarchy, &animation, 1.5)
        .expect("half frame rounds to the even raw frame under C++ _RC_NEAR");
    let raw_two_globals = compute_htree_global_transforms_from_locals(&hierarchy, &raw_two)
        .expect("valid raw HAnim hierarchy");
    assert!(
        (Mat4::from_cols_array(&raw_two_globals[2]).w_axis.truncate() - Vec3::new(10.0, 1.0, 0.0))
            .length()
            < 0.0001,
        "outside a raw channel range C++ supplies identity deltas rather than clamping/interpolating"
    );
    assert_eq!(animation.visibility_for_pivot(1, 1.5), Some(true));

    let wrapped = sample_animation_local_transforms(&hierarchy, &animation, 2.6)
        .expect("a raw frame at NumFrames wraps to zero");
    let wrapped_globals = compute_htree_global_transforms_from_locals(&hierarchy, &wrapped)
        .expect("valid wrapped raw HAnim hierarchy");
    assert!(
        (Mat4::from_cols_array(&wrapped_globals[2]).w_axis.truncate() - Vec3::new(10.0, 1.0, 0.0))
            .length()
            < 0.0001
    );
}

#[test]
fn htree_runtime_pose_ignores_authored_pivot_zero_pose_channels_and_visibility() {
    let mut model = W3DLoader::new()
        .load_model_from_bytes(&rigid_hlod_fixture(1, &[], &[]), "root_pose")
        .expect("source-shaped rigid HLOD fixture should parse");
    let original_bounds = (model.bounding_box_min, model.bounding_box_max);
    let hierarchy = model
        .hierarchy
        .as_mut()
        .expect("rigid HLOD fixture has an HTree");
    hierarchy.pivots[0].translation = [99.0, 88.0, 77.0];
    hierarchy.pivots[0].rotation = [0.0, 0.0, 1.0, 0.0];
    model.animations.push(raw_animation("ROOT_ONLY".to_string(), "RIG_HIER".to_string(), 2, 30, vec![
            motion(0, 0, 0, 1, vec![0.0, 500.0]),
            motion(0, 6, 0, 1, vec![0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0]),
        ], vec![visibility(0, u8::from(false), 0, 1, vec![0])]));

    let binding = W3dAnimationBinding::local(0);
    let sampled = model
        .sample_animation_binding(&binding, 1.0)
        .expect("root-local source data must not invalidate the HTree pose");
    assert_eq!(sampled[0], Mat4::IDENTITY.to_cols_array());
    assert_eq!(
        Mat4::from_cols_array(&sampled[1]).w_axis.truncate(),
        Vec3::new(10.0, 20.0, 30.0),
        "a child must inherit the external object root, not authored pivot-zero data"
    );
    assert_eq!(
        model.animations[0].visibility_for_pivot(0, 1.0),
        Some(true),
        "pivot zero is always visible even when its raw source channel is hidden or unsupported"
    );

    let (bind_transform, bind_visible) = model
        .mesh_local_transform_and_visibility_for_binding(0, None, 0.0)
        .expect("bind-pose rigid HLOD child");
    let (animated_transform, animated_visible) = model
        .mesh_local_transform_and_visibility_for_binding(0, Some(&binding), 1.0)
        .expect("animated rigid HLOD child");
    assert!(bind_visible && animated_visible);
    assert_eq!(animated_transform, bind_transform);

    let palette = model
        .animation_palette_for_binding_and_capture_controls(Some(&binding), 1.0, &[])
        .expect("selected HAnim palette must use the same HTree root rule");
    assert_eq!(palette[0], Mat4::IDENTITY);
    assert_eq!(palette[1], animated_transform);

    model.calculate_bounding_box();
    assert_eq!(
        (model.bounding_box_min, model.bounding_box_max),
        original_bounds,
        "bind-pose bounds must ignore authored pivot-zero data"
    );

    let mut root_mesh_model = model.clone();
    root_mesh_model.hlods[0].lods[0].subobjects[0].bone_index = 0;
    let (root_transform, root_visible) = root_mesh_model
        .mesh_local_transform_and_visibility_for_binding(0, Some(&binding), 1.0)
        .expect("a valid root-bound HLOD child must receive the external root");
    assert_eq!(root_transform, Mat4::IDENTITY);
    assert!(root_visible);

    let loader_globals = W3DLoader::compute_global_transforms(
        root_mesh_model
            .hierarchy
            .as_ref()
            .expect("fixture hierarchy"),
    )
    .expect("loader residual HModel path must share the HTree root rule");
    assert_eq!(loader_globals[0], Mat4::IDENTITY.to_cols_array());
    assert_eq!(
        Mat4::from_cols_array(&loader_globals[1]).w_axis.truncate(),
        Vec3::new(10.0, 20.0, 30.0)
    );
}

#[test]
fn pre30_hierarchy_and_raw_animation_insert_and_address_the_synthetic_root() {
    const PRE30_VERSION: u32 = (2 << 16) | 1;

    let mut hierarchy_header = Vec::with_capacity(36);
    hierarchy_header.extend_from_slice(&PRE30_VERSION.to_le_bytes());
    hierarchy_header.extend_from_slice(&fixed_name("LEGACY_HIER", W3D_NAME_LEN));
    hierarchy_header.extend_from_slice(&2u32.to_le_bytes());
    hierarchy_header.extend_from_slice(&[0u8; 12]);
    let hierarchy_data = [
        chunk(W3D_CHUNK_HIERARCHY_HEADER, hierarchy_header, false),
        chunk(
            W3D_CHUNK_PIVOTS,
            [
                pivot("LEGACY_ROOT", u32::MAX, [0.0, 0.0, 0.0]),
                pivot("LEGACY_CHILD", 0, [2.0, 0.0, 0.0]),
            ]
            .concat(),
            false,
        ),
    ]
    .concat();

    let mut animation_header = Vec::with_capacity(44);
    animation_header.extend_from_slice(&PRE30_VERSION.to_le_bytes());
    animation_header.extend_from_slice(&fixed_name("LEGACY_ANIM", W3D_NAME_LEN));
    animation_header.extend_from_slice(&fixed_name("LEGACY_HIER", W3D_NAME_LEN));
    animation_header.extend_from_slice(&2u32.to_le_bytes());
    animation_header.extend_from_slice(&30u32.to_le_bytes());
    let mut root_x_channel = Vec::with_capacity(20);
    root_x_channel.extend_from_slice(&0u16.to_le_bytes());
    root_x_channel.extend_from_slice(&1u16.to_le_bytes());
    root_x_channel.extend_from_slice(&1u16.to_le_bytes());
    root_x_channel.extend_from_slice(&0u16.to_le_bytes());
    root_x_channel.extend_from_slice(&0u16.to_le_bytes());
    root_x_channel.extend_from_slice(&0u16.to_le_bytes());
    root_x_channel.extend_from_slice(&0.0f32.to_le_bytes());
    root_x_channel.extend_from_slice(&7.0f32.to_le_bytes());
    let mut child_visibility = Vec::with_capacity(10);
    child_visibility.extend_from_slice(&0u16.to_le_bytes());
    child_visibility.extend_from_slice(&1u16.to_le_bytes());
    child_visibility.extend_from_slice(&0u16.to_le_bytes());
    child_visibility.extend_from_slice(&1u16.to_le_bytes());
    child_visibility.push(1);
    // Source child pivot one is visible at frame zero and hidden at one.
    child_visibility.push(0b0000_0001);
    let animation_data = [
        chunk(W3D_CHUNK_ANIMATION_HEADER, animation_header, false),
        chunk(W3D_CHUNK_ANIMATION_CHANNEL, root_x_channel, false),
        chunk(W3D_CHUNK_BIT_CHANNEL, child_visibility, false),
    ]
    .concat();

    let loader = W3DLoader::new();
    let hierarchy = loader
        .parse_hierarchy_chunk(&hierarchy_data)
        .expect("pre-3.0 hierarchy source must normalize safely");
    assert_eq!(hierarchy.pivots.len(), 3);
    assert_eq!(hierarchy.pivots[0].name, "RootTransform");
    assert_eq!(hierarchy.pivots[0].parent_idx, u32::MAX);
    assert_eq!(hierarchy.pivots[1].name, "LEGACY_ROOT");
    assert_eq!(hierarchy.pivots[1].parent_idx, 0);
    assert_eq!(hierarchy.pivots[2].name, "LEGACY_CHILD");
    assert_eq!(hierarchy.pivots[2].parent_idx, 1);

    let animation = loader
        .parse_animation_chunk(&animation_data)
        .expect("pre-3.0 raw HAnim source must normalize safely");
    let W3dAnimationMotion::Raw(raw) = &animation.motion else {
        panic!("raw W3D animation");
    };
    assert!(raw.has_x_translation(1) && !raw.has_x_translation(0));
    assert!(raw.has_visibility(2) && !raw.has_visibility(1));
    assert_eq!(animation.visibility_for_pivot(2, 0.0), Some(true));
    assert_eq!(animation.visibility_for_pivot(2, 1.0), Some(false));

    let mut model = W3DModel::new("pre30_pose".to_string());
    model.hierarchy = Some(hierarchy);
    model.animations.push(animation);
    let sampled = model
        .sample_animation_binding(&W3dAnimationBinding::local(0), 1.0)
        .expect("shifted raw HAnim channel must reach the normalized hierarchy");
    assert_eq!(sampled[0], Mat4::IDENTITY.to_cols_array());
    assert_eq!(
        sampled[1][12], 7.0,
        "source root channel shifts to pivot one"
    );
    assert_eq!(
        sampled[2][12], 9.0,
        "the source child must inherit the shifted original root, not the synthetic external root"
    );
}

#[test]
fn multi_lod_rigid_hlod_uses_cxx_constructor_selection_and_retains_attachment_metadata() {
    let mut multi_lod = W3DLoader::new()
        .load_model_from_bytes(&rigid_hlod_fixture(2, &[], &[]), "multi_lod")
        .expect("multi-LOD source fixture should parse and retain metadata");
    assert_eq!(multi_lod.hlods[0].lods.len(), 2);

    // C++ `Calculate_Cost_Value_Arrays(1.0f, ...)` uses a strict `<`.
    // A level whose authored maximum is exactly one pixel remains the
    // constructor-selected minimum level.
    multi_lod.hlods[0].lods[0].max_screen_size = 1.0;
    multi_lod.hlods[0].lods[1].max_screen_size = f32::MAX;
    assert_eq!(
        W3DModel::cxx_constructor_selected_hlod_lod_index(&multi_lod.hlods[0]),
        Some(0)
    );

    // Once the first level is strictly below one, C++ raises CurLod to the
    // second level. Make only that selected level name the flattened mesh
    // so the transform proof cannot accidentally draw both source groups.
    multi_lod.hlods[0].lods[0].max_screen_size = 0.999_999;
    multi_lod.hlods[0].lods[0].subobjects[0].name = "HLODROOT.LOW_ONLY".to_string();
    assert_eq!(
        W3DModel::cxx_constructor_selected_hlod_lod_index(&multi_lod.hlods[0]),
        Some(1)
    );
    assert!(
        multi_lod
            .mesh_local_transform_for_animation(0, 0, 0.0)
            .is_some(),
        "only the C++ constructor-selected HLOD level may resolve a rigid child"
    );
    assert!(
        !multi_lod.mesh_visible_for_authored_subobject_directives(
            0,
            &[AuthoredDrawSubobjectVisibility {
                name: "RIGID".to_string(),
                hidden: true,
            }],
        ),
        "HideSubObject must resolve only within that same selected source level"
    );

    // If all levels are below one pixel, C++ clamps to the final (highest
    // detail) level rather than wrapping or choosing a guessed default.
    multi_lod.hlods[0].lods[1].max_screen_size = 0.5;
    assert_eq!(
        W3DModel::cxx_constructor_selected_hlod_lod_index(&multi_lod.hlods[0]),
        Some(1)
    );

    // A malformed threshold is not a license to render an arbitrary
    // source level in Main's bounded implementation.
    multi_lod.hlods[0].lods[0].max_screen_size = f32::NAN;
    assert!(
        multi_lod
            .mesh_local_transform_for_animation(0, 0, 0.0)
            .is_none(),
        "malformed HLOD thresholds must fail closed"
    );

    let aggregate = W3DLoader::new()
        .load_model_from_bytes(
            &rigid_hlod_fixture(
                1,
                &[("ATTACHED_MODEL", 1), ("SECOND_ATTACHMENT", 0)],
                &[("SPAWN_POINT", 1), ("RALLY_PROXY", 0)],
            ),
            "aggregate_hlod",
        )
        .expect("source-shaped attachment arrays should parse");
    let aggregate_hlod = &aggregate.hlods[0];
    assert_eq!(
        aggregate_hlod.aggregates.as_ref(),
        Some(&W3dHlodAttachmentArray {
            max_screen_size: 0.0,
            subobjects: vec![
                W3dHlodSubObject {
                    name: "ATTACHED_MODEL".to_string(),
                    bone_index: 1,
                },
                W3dHlodSubObject {
                    name: "SECOND_ATTACHMENT".to_string(),
                    bone_index: 0,
                }
            ],
        })
    );
    assert_eq!(
        aggregate_hlod.proxies.as_ref(),
        Some(&W3dHlodAttachmentArray {
            max_screen_size: 0.0,
            subobjects: vec![
                W3dHlodSubObject {
                    name: "SPAWN_POINT".to_string(),
                    bone_index: 1,
                },
                W3dHlodSubObject {
                    name: "RALLY_PROXY".to_string(),
                    bone_index: 0,
                }
            ],
        })
    );
    assert!(aggregate_hlod.has_unrendered_aggregates);
    assert!(!aggregate_hlod.has_invalid_trailing_records);
    let aggregate_poses = aggregate
        .aggregate_attachment_poses_for_binding(None, 0.0)
        .expect("a source-valid aggregate HLOD must expose exact parent-bone poses");
    assert_eq!(aggregate_poses.len(), 2);
    assert_eq!(aggregate_poses[0].name, "ATTACHED_MODEL");
    assert_eq!(aggregate_poses[0].bone_index, 1);
    assert!(aggregate_poses[0].visible);
    assert_eq!(
        aggregate_poses[0].parent_transform.w_axis.truncate(),
        Vec3::new(10.0, 30.0, 20.0),
        "aggregate pose must use the parent HTree bone in the same render basis as rigid children"
    );
    assert_eq!(aggregate_poses[1].name, "SECOND_ATTACHMENT");
    assert_eq!(aggregate_poses[1].bone_index, 0);
    let controlled_poses = aggregate
        .aggregate_attachment_poses_for_binding_and_capture_controls(
            None,
            0.0,
            &[(1, Mat4::from_translation(Vec3::new(-2.0, 0.0, 0.0)))],
        )
        .expect("valid source capture controls must update aggregate parent poses");
    assert_eq!(
        controlled_poses[0].parent_transform.w_axis.truncate(),
        Vec3::new(8.0, 30.0, 20.0),
        "C++ controls post-multiply the aggregate's HTree parent pivot before child rendering"
    );
    let mut authored_root_offset = aggregate.clone();
    authored_root_offset
        .hierarchy
        .as_mut()
        .expect("synthetic aggregate hierarchy")
        .pivots[0]
        .translation = [99.0, 88.0, 77.0];
    let root_ignored_poses = authored_root_offset
        .aggregate_attachment_poses_for_binding(None, 0.0)
        .expect("HTree root handling must remain valid");
    assert_eq!(
        root_ignored_poses[0].parent_transform.w_axis.truncate(),
        Vec3::new(10.0, 30.0, 20.0),
        "HTree overwrites pivot zero with the parent object root; W3D pivot-zero bind data must not leak into the child attachment pose"
    );
    assert!(
        aggregate
            .mesh_local_transform_for_animation(0, 0, 0.0)
            .is_some(),
        "C++ keeps the selected parent LOD visible while each aggregate is resolved or skipped independently"
    );

    let proxy_only = W3DLoader::new()
        .load_model_from_bytes(
            &rigid_hlod_fixture(1, &[], &[("SPAWN_POINT", 1)]),
            "proxy_hlod",
        )
        .expect("source-shaped proxy array should parse");
    assert!(!proxy_only.hlods[0].has_unrendered_aggregates);
    assert!(!proxy_only.hlods[0].has_invalid_trailing_records);
    assert!(
        proxy_only
            .aggregate_attachment_poses_for_binding(None, 0.0)
            .is_none(),
        "proxies remain source application records, not implicit aggregate render objects"
    );
    assert!(
        proxy_only
            .mesh_local_transform_for_animation(0, 0, 0.0)
            .is_some(),
        "C++ proxies are non-rendering application records and must not hide the parent HLOD"
    );

    let mut malformed_proxy = rigid_hlod_fixture(1, &[], &[("SPAWN_POINT", 1)]);
    let proxy_chunk_type = W3D_CHUNK_HLOD_PROXY_ARRAY.to_le_bytes();
    let proxy_offset = malformed_proxy
        .windows(proxy_chunk_type.len())
        .position(|window| window == proxy_chunk_type)
        .expect("synthetic fixture must contain its proxy chunk");
    let raw_size_offset = proxy_offset + proxy_chunk_type.len();
    let raw_size = u32::from_le_bytes(
        malformed_proxy[raw_size_offset..raw_size_offset + 4]
            .try_into()
            .expect("proxy chunk must carry a raw size"),
    );
    malformed_proxy[raw_size_offset..raw_size_offset + 4]
        .copy_from_slice(&(raw_size & 0x7FFF_FFFF).to_le_bytes());
    let malformed_proxy = W3DLoader::new()
        .load_model_from_bytes(&malformed_proxy, "malformed_proxy_hlod")
        .expect("malformed trailing metadata must safely retain the outer HLOD record");
    assert!(malformed_proxy.hlods[0].has_invalid_trailing_records);
    assert!(
        malformed_proxy
            .mesh_local_transform_for_animation(0, 0, 0.0)
            .is_none(),
        "a malformed source attachment record must not be treated as safe rigid topology"
    );
}
