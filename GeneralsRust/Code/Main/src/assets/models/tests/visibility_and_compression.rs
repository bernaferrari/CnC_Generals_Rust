use super::*;

#[test]
fn retail_america_command_center_hlod_retains_rigid_bone_records_when_available() {
    let Some(path) = find_filesystem_w3d("ABBtCmdHQ") else {
        eprintln!("skip: retail ABBtCmdHQ.W3D is not available on disk");
        return;
    };
    let model = W3DLoader::new()
        .load_model_from_path(&path)
        .expect("retail AmericaCommandCenter W3D should parse");
    let hlod = model
        .hlods
        .iter()
        .find(|hlod| hlod.name.eq_ignore_ascii_case("ABBTCMDHQ"))
        .expect("ABBtCmdHQ must retain its HLOD header");
    let fan = hlod.lods[0]
        .subobjects
        .iter()
        .find(|subobject| subobject.name.eq_ignore_ascii_case("ABBTCMDHQ.FAN03"))
        .expect("retail Command Center HLOD must retain FAN03 source identity");
    assert_eq!(fan.bone_index, 2);

    let fan_mesh_index = model
        .meshes
        .iter()
        .position(|mesh| {
            mesh.name.eq_ignore_ascii_case("FAN03")
                && mesh.container_name.eq_ignore_ascii_case("ABBTCMDHQ")
        })
        .expect("retail Command Center must include FAN03 mesh with source ContainerName");
    assert!(
        model
            .mesh_local_transform_for_animation(fan_mesh_index, 0, 0.0)
            .is_some(),
        "retail FAN03 must bind through the authored HLOD record"
    );
}

#[test]
fn w3d_hlod_visibility_hide_show_subobjects_retail_scorpion_maps_exact_hlod_child_when_available() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let ini_path =
        root.join("windows_game/extracted_big_files/INIZH/Data/INI/Object/GC_Chem_GLAUnits.ini");
    let Some(w3d_path) = find_filesystem_w3d("UVLiteTank") else {
        eprintln!("skip: retail UVLiteTank.W3D is not available on disk");
        return;
    };
    let Ok(ini_content) = std::fs::read_to_string(&ini_path) else {
        eprintln!(
            "skip: retail Scorpion Object INI is not available at {}",
            ini_path.display()
        );
        return;
    };

    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(&ini_content, "GC_Chem_GLAUnits.ini")
        .expect("parse retail Scorpion source Draw state");
    let scorpion = parser
        .get_definition("GC_Chem_GLATankScorpion")
        .expect("retail Chem Scorpion definition");
    let upgrade_bit_index =
        crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(
            "WEAPONSET_PLAYER_UPGRADE",
        )
        .expect("retail player-upgrade condition bit");
    let upgrade_bits = 1u128
        .checked_shl(u32::try_from(upgrade_bit_index).expect("condition bit index fits u32"))
        .expect("condition bit fits retained bank");
    let default_draw = scorpion
        .select_draw_models_for_conditions(0)
        .expect("retail pristine Scorpion draw state")
        .into_iter()
        .find(|draw| draw.model_key.eq_ignore_ascii_case("UVLiteTank"))
        .expect("retail pristine Scorpion selects UVLiteTank");
    let upgraded_draw = scorpion
        .select_draw_models_for_conditions(upgrade_bits)
        .expect("retail upgraded Scorpion draw state")
        .into_iter()
        .find(|draw| draw.model_key.eq_ignore_ascii_case("UVLiteTank"))
        .expect("retail upgraded Scorpion retains UVLiteTank");

    assert!(
        default_draw
            .subobject_visibility
            .iter()
            .any(|directive| directive.name == "misslerack01" && directive.hidden),
        "retail DefaultConditionState hides the misspelled source rack leaf"
    );
    assert!(
        upgraded_draw
            .subobject_visibility
            .iter()
            .any(|directive| directive.name == "misslerack01" && !directive.hidden),
        "retail upgrade state overwrites the inherited rack directive in place"
    );

    let model = W3DLoader::new()
        .load_model_from_path(&w3d_path)
        .expect("retail UVLiteTank W3D should parse");
    let rack_mesh_index = model
        .meshes
        .iter()
        .position(|mesh| {
            mesh.name.eq_ignore_ascii_case("MISSLERACK01")
                && mesh.container_name.eq_ignore_ascii_case("UVLITETANK")
        })
        .expect("retail UVLiteTank mesh must retain exact HLOD child identity");
    assert!(
        !model.mesh_visible_for_authored_subobject_directives(
            rack_mesh_index,
            &default_draw.subobject_visibility,
        ),
        "pristine Scorpion hides only the source-authored exact rack child"
    );
    assert!(
        model.mesh_visible_for_authored_subobject_directives(
            rack_mesh_index,
            &upgraded_draw.subobject_visibility,
        ),
        "upgrade state shows that same source-authored rack child"
    );
}

#[test]
fn w3d_hlod_turret_retail_scorpion_retains_exact_primary_turret_binding_when_available() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let ini_path =
        root.join("windows_game/extracted_big_files/INIZH/Data/INI/Object/GC_Chem_GLAUnits.ini");
    let Some(w3d_path) = find_filesystem_w3d("UVLiteTank") else {
        eprintln!("skip: retail UVLiteTank.W3D is not available on disk");
        return;
    };
    let Ok(ini_content) = std::fs::read_to_string(&ini_path) else {
        eprintln!(
            "skip: retail Scorpion Object INI is not available at {}",
            ini_path.display()
        );
        return;
    };

    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(&ini_content, "GC_Chem_GLAUnits.ini")
        .expect("parse retail Chem Scorpion Draw states");
    let scorpion = parser
        .get_definition("GC_Chem_GLATankScorpion")
        .expect("retail Chem Scorpion definition");
    let draw = scorpion
        .select_draw_models_for_conditions(0)
        .expect("retail pristine Scorpion draw state")
        .into_iter()
        .find(|draw| draw.model_key.eq_ignore_ascii_case("UVLiteTank"))
        .expect("retail pristine Scorpion selects UVLiteTank");
    assert_eq!(draw.primary_turret.yaw_bone.as_deref(), Some("turret01"));
    assert_eq!(draw.primary_turret.pitch_bone, None);
    assert!(!draw.primary_turret.has_alternate_turret());

    let model = W3DLoader::new()
        .load_model_from_path(&w3d_path)
        .expect("retail UVLiteTank W3D should parse");
    let (hlod, lod, hierarchy) = model
        .static_hlod_parent_context()
        .expect("retail Scorpion body must use the currently supported single HLOD path");
    let turret_pivot_index = W3DModel::primary_turret_pivot_index(hierarchy, "turret01")
        .expect("retail source Turret01 must resolve to a non-root exact HTree pivot");
    let turret_child = lod
        .subobjects
        .iter()
        .find(|child| child.bone_index == turret_pivot_index as u32)
        .expect("retail source HLOD must retain a child owned by Turret01");
    let turret_mesh_index = model
        .meshes
        .iter()
        .position(|mesh| {
            mesh.container_name.eq_ignore_ascii_case(hlod.name.as_str())
                && format!("{}.{}", mesh.container_name, mesh.name)
                    .eq_ignore_ascii_case(turret_child.name.as_str())
        })
        .expect("retail Turret01 HLOD child must map to an exact flattened Main mesh");
    assert!(
        model
            .mesh_local_transform_and_visibility_for_primary_turret(
                turret_mesh_index,
                None,
                0.0,
                &draw.primary_turret,
                0.0,
                0.0,
                (0.0, 0.0),
            )
            .is_some(),
        "retail Scorpion's exact Turret01 binding must carry through the active rigid-HLOD path"
    );
}

#[test]
fn w3d_hlod_visibility_retail_boss_airfield_binds_redlight_bone() {
    let Some(path) = find_filesystem_w3d("NBAirfield_DS") else {
        eprintln!("skip: retail NBAirfield_DS.W3D is not available on disk");
        return;
    };
    let model = W3DLoader::new()
        .load_model_from_path(&path)
        .expect("retail Boss airfield W3D should parse");
    let animation_index = model
        .find_animation_index_for_draw_identity("nbairfield_ds.nbairfield_ds")
        .expect("retail Draw Animation identity must resolve exactly");
    let animation = &model.animations[animation_index];
    let W3dAnimationMotion::Raw(raw) = &animation.motion else {
        panic!("retail airfield animation is raw");
    };
    assert!(raw.has_visibility(15), "retail airfield retains raw pivot-15 visibility source");
    let mesh_index = model
        .meshes
        .iter()
        .position(|mesh| {
            mesh.name.eq_ignore_ascii_case("REDLIGHT06")
                && mesh.container_name.eq_ignore_ascii_case("NBAIRFIELD_DS")
        })
        .expect("retail airfield red light retains exact source mesh identity");
    let before = model
        .mesh_local_transform_and_visibility_for_animation(mesh_index, Some(animation_index), 0.0)
        .expect("retail red light should resolve through source HLOD bone");
    let hidden = model
        .mesh_local_transform_and_visibility_for_animation(mesh_index, Some(animation_index), 20.0)
        .expect("retail red light should sample authored bit channel");
    assert!(before.1, "before FirstFrame, DefaultVal is visible");
    assert!(!hidden.1, "retail frame 20 is authored hidden for pivot 15");
}

#[test]
fn sample_w3d_still_loads_via_from_path_when_present() {
    let path = find_filesystem_w3d("AmericaCommandCenter")
        .or_else(|| find_filesystem_w3d("ABBtCmdHQ"))
        .or_else(|| find_filesystem_w3d("airanger_s"));
    let Some(path) = path else {
        eprintln!("skip: no sample W3D on disk");
        // Candidate list is still the archive contract when bytes are absent.
        let paths = w3d_archive_path_variants("AmericaCommandCenter");
        assert!(paths.iter().any(|p| p == "Art/W3D/ABBtCmdHQ.W3D"));
        return;
    };
    let model = W3DLoader::new()
        .load_model_from_path(&path)
        .expect("sample W3D should parse");
    assert!(
        !model.meshes.is_empty(),
        "sample W3D at {} parsed with zero meshes",
        path.display()
    );
}

#[test]
fn canonical_compressed_main_adaptive_random_seeks_and_independent_players() {
    use canonical_compressed_fixture as fixture;
    let animation = W3DLoader::new().load_companion_animation_from_bytes(
        &fixture::adaptive_animation(), "TEST.CLIP",
    ).unwrap();
    assert!(
        matches!(animation.motion, W3dAnimationMotion::Compressed(_)),
        "compressed data must not be densified into raw channels"
    );
    let mut model = canonical_compressed_model();
    // Exercise both the local and companion binding consumers.
    model.animations.push(animation.clone());
    let first = W3dAnimationBinding::companion("TEST.CLIP", Arc::new(animation));
    let second = first.clone();
    assert!(model.animation_binding_is_compatible(&first));
    for frame in [0.0, 1.0, 2.0, 15.5, 16.0, 31.5, 32.0, 1.5, 17.5, 0.5] {
        let before = model.sample_animation_binding(&first, frame).unwrap();
        let other_frame = 32.0 - frame;
        let other = model.sample_animation_binding(&second, other_frame).unwrap();
        fixture::assert_pose(Mat4::from_cols_array(&before[1]), fixture::adaptive_expected(frame), frame);
        fixture::assert_pose(Mat4::from_cols_array(&other[1]), fixture::adaptive_expected(other_frame), other_frame);
        assert_eq!(before, model.sample_animation_binding(&first, frame).unwrap());
        assert_eq!(before, model.sample_animation(0, frame).unwrap());
        assert_eq!(first.animation(&model).unwrap().visibility_for_pivot(1, frame), Some(fixture::visible(frame)));
    }
    for frame in 0..33 {
        let sequential = model.sample_animation_binding(&first, frame as f32).unwrap();
        model.sample_animation_binding(&second, 32.0).unwrap();
        assert_eq!(sequential, model.sample_animation_binding(&second, frame as f32).unwrap());
    }
}

#[test]
fn canonical_compressed_main_steps_fractional_antipodal_and_bits() {
    use canonical_compressed_fixture as fixture;
    let animation = W3DLoader::new().load_companion_animation_from_bytes(
        &fixture::timecoded_animation(), "TEST.CLIP",
    ).unwrap();
    let mut model = canonical_compressed_model();
    let binding = W3dAnimationBinding::companion("TEST.CLIP", Arc::new(animation));
    for frame in [0.0, 0.5, 2.0, 2.999, 3.0, 3.999, 4.0, 4.5, 5.0, 7.5, 8.0, 20.0] {
        let pose = model.sample_animation_binding(&binding, frame).unwrap();
        fixture::assert_pose(Mat4::from_cols_array(&pose[1]), fixture::timecoded_expected(frame), frame);
        assert_eq!(binding.animation(&model).unwrap().visibility_for_pivot(1, frame), Some(fixture::visible(frame)));
    }
    assert!(model.sample_animation_binding(&binding, f32::NAN).is_none());
    assert!(model.sample_animation_binding(&binding, -1.0).is_none());
    let base_q = glam::Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let pivot = &mut model.hierarchy.as_mut().unwrap().pivots[1];
    pivot.rotation = base_q.to_array();
    pivot.translation = [3.0, 4.0, 5.0];
    let (translation, rotation) = fixture::timecoded_expected(0.5);
    let expected = Mat4::from_rotation_translation(base_q, Vec3::new(3.0, 4.0, 5.0))
        * Mat4::from_rotation_translation(rotation, translation);
    let actual = model.sample_animation_binding(&binding, 0.5).unwrap();
    assert!(Mat4::from_cols_array(&actual[1]).abs_diff_eq(expected, 0.00002),
        "compressed HTree must compose Base * T * Q");
}

#[test]
fn canonical_compressed_main_rejects_malformed_loads() {
    for (index, bytes) in canonical_compressed_fixture::malformed_animations().iter().enumerate() {
        assert!(W3DLoader::new().load_companion_animation_from_bytes(bytes, "TEST.CLIP").is_err(),
            "malformed fixture {index}");
    }
}

#[test]
fn canonical_compressed_main_single_frame_needs_no_delta_packet() {
    let animation = W3DLoader::new().load_companion_animation_from_bytes(
        &canonical_compressed_fixture::single_frame_animation(), "TEST.CLIP",
    ).unwrap();
    let mut model = canonical_compressed_model();
    model.animations.push(animation);
    for frame in [0.0, 0.5, 20.0] {
        let pose = model.sample_animation(0, frame).unwrap();
        assert_eq!(&pose[1][12..15], &[2.5, 0.0, 0.0]);
    }
}
