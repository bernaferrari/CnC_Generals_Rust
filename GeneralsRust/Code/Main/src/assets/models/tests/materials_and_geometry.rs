use super::*;

#[test]
fn prelit_wrapper_selected_like_cpp_lightmap_multi_pass_mode() {
    // meshmdlio.cpp:256-293 under PRELIT_MODE_LIGHTMAP_MULTI_PASS
    // (W3DDisplay.cpp:712); read_prelit_material skips other wrappers.
    let wrappers: &[(u32, &[u32])] = &[
        (W3D_CHUNK_PRELIT_UNLIT, &[7]),
        (W3D_CHUNK_PRELIT_VERTEX, &[8]),
        (W3D_CHUNK_PRELIT_LIGHTMAP_MULTI_PASS, &[1, 2]),
        (W3D_CHUNK_PRELIT_LIGHTMAP_MULTI_TEXTURE, &[9]),
    ];
    let all = 0x0F00_0000;
    assert_eq!(
        loaded_pass_shaders(&prelit_mesh(all, wrappers)),
        vec![1, 2],
        "baked lightmap passes load as extra material passes"
    );
    assert_eq!(
        loaded_pass_shaders(&prelit_mesh(0x0100_0000 | 0x0200_0000, wrappers)),
        vec![8],
        "without the multi-pass flag the vertex-lit wrapper is next"
    );
    assert_eq!(
        loaded_pass_shaders(&prelit_mesh(0x0100_0000, wrappers)),
        vec![7],
        "unlit is the last fallback"
    );
    assert!(
        loaded_pass_shaders(&prelit_mesh(0, wrappers)).is_empty(),
        "a mesh without prelit flags reads no wrapper"
    );
}

#[test]
fn constructor_projected_decal_mesh_size_scales_source_xy() {
    let mut model = W3DLoader::new()
        .load_model_from_bytes(
            &mesh_with_vertex_influence_chunks(0x0004_0002, &[]),
            "plain",
        )
        .unwrap();
    model.meshes[0].source_object_bounds = Some(SourceMeshBounds {
        min: Vec3::new(-3.0, -7.0, 100.0),
        max: Vec3::new(2.0, 6.0, 180.0),
    });

    assert_eq!(
        model.constructor_projected_decal_size_xy("skin", 2.0),
        Some(glam::Vec2::new(10.0, 26.0))
    );
    assert_eq!(
        model.constructor_projected_decal_size_xy("plain", 2.0),
        None
    );
    model.meshes[0].source_object_bounds = None;
    assert_eq!(model.constructor_projected_decal_size_xy("skin", 2.0), None);
}

#[test]
fn constructor_projected_decal_single_hlod_mesh_uses_exact_posed_source_bounds() {
    let mut model = W3DLoader::new()
        .load_model_from_bytes(&rigid_hlod_fixture(1, &[], &[]), "single_hlod")
        .unwrap();
    model.meshes[0].source_object_bounds = Some(SourceMeshBounds {
        min: Vec3::new(-3.0, -7.0, 100.0),
        max: Vec3::new(2.0, 6.0, 180.0),
    });
    let quarter_turn = std::f32::consts::FRAC_1_SQRT_2;
    model.hierarchies[0].pivots[1].rotation = [0.0, 0.0, quarter_turn, quarter_turn];

    let size = model
        .constructor_projected_decal_size_xy("hlodroot", 2.0)
        .unwrap();
    assert!(size.abs_diff_eq(glam::Vec2::new(26.0, 10.0), 0.0001));

    // A same-leaf mesh from another authored container cannot supply the box.
    model.meshes[0].container_name = "OTHER".to_string();
    assert_eq!(
        model.constructor_projected_decal_size_xy("hlodroot", 2.0),
        None
    );
}

#[test]
fn constructor_projected_decal_named_obbox_uses_highest_lod_and_unscaled_extents() {
    let mut model = W3DLoader::new()
        .load_model_from_bytes(&rigid_hlod_fixture(2, &[], &[]), "two_lods")
        .unwrap();
    let quarter_turn = std::f32::consts::FRAC_1_SQRT_2;
    model.hierarchies[0].pivots[1].rotation = [0.0, 0.0, quarter_turn, quarter_turn];
    let name = "HLODROOT.BOUNDINGBOX";
    model.hlods[0].lods[1].subobjects.push(W3dHlodSubObject {
        name: name.to_string(),
        bone_index: 1,
    });
    model.boxes.extend([
        W3dBoxProto {
            name: "OTHER.BOUNDINGBOX".to_string(),
            attributes: super::super::w3d_primitive_protos::W3D_BOX_ATTRIBUTE_ORIENTED,
            center: [0.0; 3],
            extent: [99.0; 3],
        },
        W3dBoxProto {
            name: name.to_string(),
            attributes: super::super::w3d_primitive_protos::W3D_BOX_ATTRIBUTE_ORIENTED,
            center: [15.0, -6.0, 80.0],
            extent: [4.0, 12.0, 3.0],
        },
    ]);
    assert_eq!(
        W3DModel::cxx_constructor_selected_hlod_lod_index(&model.hlods[0]),
        Some(0)
    );
    for scale in [1.0, 2.0] {
        let size = model
            .constructor_projected_decal_size_xy("hlodroot", scale)
            .unwrap();
        assert!(size.abs_diff_eq(glam::Vec2::new(24.0, 8.0), 0.0001));
    }
    model.boxes.pop();
    assert_eq!(
        model.constructor_projected_decal_size_xy("hlodroot", 2.0),
        None
    );
}

#[test]
fn geometry_glb_actor_survives_removal_of_westwood_files() {
    use super::super::packages::Packages;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("RIG.w3d");
    std::fs::write(&source, rigid_hlod_fixture(1, &[("GUN", 1)], &[])).unwrap();
    let loader = W3DLoader {
        packages: Packages::fixture(dir.path(), false),
    };
    let model = loader.load_model_from_path(&source).unwrap();
    let bytes = companion_animation_fixture("RIG_HIER", "WALK", 2., 7.);
    let clip = loader
        .load_companion_animation_from_bytes(&bytes, "RIG_HIER.WALK")
        .unwrap();
    loader
        .packages
        .entry("clip", "RIG_HIER.WALK", || Some(source.clone()))
        .unwrap()
        .write(&clip)
        .unwrap();
    std::fs::remove_file(&source).unwrap();
    let loader = W3DLoader {
        packages: Packages::fixture(dir.path(), true),
    };
    let mut empty = crate::assets::archive::ArchiveFileSystem::new();
    let restored = loader.load_model_sync(&mut empty, "rig").unwrap();
    assert_eq!(restored.hlods, model.hlods);
    assert_eq!(restored.hierarchies[0].pivots[1].name, "AUTHORED_BONE");
    assert_eq!(restored.meshes[0].indices, model.meshes[0].indices);
    assert_eq!(
        bytemuck::cast_slice::<_, u8>(&restored.meshes[0].vertices),
        bytemuck::cast_slice::<_, u8>(&model.meshes[0].vertices)
    );
    let restored_clip = loader
        .load_companion_animation_sync(&mut empty, "rig_hier.walk")
        .unwrap();
    let W3dAnimationMotion::Raw(raw) = restored_clip.motion else {
        panic!("expected raw clip")
    };
    assert_eq!(raw.get_translation(1, 1.0).x, 7.);
    assert!(
        loader
            .load_companion_animation_sync(&mut empty, "other.walk")
            .is_err()
    );
}

#[test]
fn geometry_glb_preserves_compressed_visibility_skin_and_materials() {
    let mut actor = W3DLoader::new()
        .load_model_from_bytes(
            &mesh_with_vertex_influence_chunks(0x0002_0000, &[vec![0; 24]]),
            "skin",
        )
        .unwrap();
    actor.animations.push(
        compressed_visibility_animation(compressed_visibility_payload(
            3,
            1,
            &[2, 0x8000_0000 | 3, 5],
        ))
        .unwrap(),
    );
    actor.meshes[0].material.emissive_color = glam::Vec3::new(0.1, 0.5, 0.9);
    actor.meshes[0].per_pass_stage_texture_names = vec![vec![vec!["paint.dds".into()]]];
    let bytes = super::super::geometry_glb::encode(&actor, "test", "stamp").unwrap();
    let result: W3DModel = super::super::geometry_glb::decode(&bytes, "test", None).unwrap();
    assert_eq!(
        result.meshes[0].vertex_influences.as_ref().unwrap()[0].bone_idx,
        1
    );
    assert_eq!(
        result.meshes[0].material.emissive_color,
        actor.meshes[0].material.emissive_color
    );
    assert_eq!(
        result.meshes[0].per_pass_stage_texture_names,
        actor.meshes[0].per_pass_stage_texture_names
    );
    for frame in [0., 2.9, 3., 4.9, 5.] {
        assert_eq!(
            result.animations[0].visibility_for_pivot(1, frame),
            actor.animations[0].visibility_for_pivot(1, frame)
        );
    }
}

#[test]
fn admitted_mesh_pose_matches_independent_sampling_and_visibility() {
    let model = W3DLoader::new()
        .load_model_from_bytes(&visibility_hlod_fixture(), "visibility_hlod")
        .unwrap();
    let binding = W3dAnimationBinding::local(0);
    let turret = AuthoredDrawPrimaryTurret::default();
    let key = |frame| binding.pose_sample_key(&model, frame);
    assert_eq!(key(2.), key(2.01));
    assert_ne!(key(2.), key(3.));
    for frame in [0., 1., 2., 2.01, 3., 4.] {
        let hierarchy = model.source_controlled_hierarchy_transforms(
            Some(&binding), frame, 1., &[],
        ).unwrap();
        let pose = model.draw_mesh_pose(
            Some(&binding), frame, &turret, (0., 0.), (0., 0.), &[], Some(&hierarchy),
        );
        for i in 0..model.meshes.len() {
            assert_eq!(pose(i), model.mesh_local_transform_and_visibility_for_animation(i, Some(0), frame));
        }
    }
}
