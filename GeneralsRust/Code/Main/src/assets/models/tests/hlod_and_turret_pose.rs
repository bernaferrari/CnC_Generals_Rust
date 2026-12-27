use super::*;

#[test]
fn w3d_hlod_visibility_raw_bit_channel_uses_lsb_frames_and_default_outside_range() {
    let model = W3DLoader::new()
        .load_model_from_bytes(&visibility_hlod_fixture(), "visibility_hlod")
        .expect("source-shaped raw visibility HLOD should parse");
    assert_eq!(model.animations.len(), 1);
    let W3dAnimationMotion::Raw(raw) = &model.animations[0].motion else {
        panic!("raw W3D animation");
    };
    assert!(raw.has_visibility(1));
    let visible = |frame| raw.raw_pivot_pose(1, frame).visible;
    assert!(visible(0));
    assert!(visible(2));
    assert!(!visible(3), "bit one is the second low-order bit, not MSB-first");
    assert!(visible(4));
    assert!(visible(5), "frames outside [FirstFrame, LastFrame] use DefaultVal");

    let at_default = model
        .mesh_local_transform_and_visibility_for_animation(0, Some(0), 0.0)
        .expect("exact HLOD child should resolve at default frame");
    assert!(at_default.1);
    let at_hidden = model
        .mesh_local_transform_and_visibility_for_animation(0, Some(0), 3.0)
        .expect("exact HLOD child should resolve at authored hidden frame");
    assert!(
        !at_hidden.1,
        "visibility follows the source BoneIndex, even though mesh name has _d"
    );
    let at_visible = model
        .mesh_local_transform_and_visibility_for_animation(0, Some(0), 4.0)
        .expect("exact HLOD child should resolve at authored visible frame");
    assert!(at_visible.1);
}

#[test]
fn w3d_hlod_visibility_compressed_keys_drive_the_bound_child() {
    let mut model = W3DLoader::new()
        .load_model_from_bytes(&visibility_hlod_fixture(), "visibility_hlod")
        .unwrap();
    model.animations[0] = compressed_visibility_animation(compressed_visibility_payload(
        3, 1, &[2, 0x8000_0000 | 3, 5],
    )).unwrap();
    let binding = W3dAnimationBinding::local(0);
    for (frame, expected) in [(0.0, false), (2.9, false), (3.0, true), (4.9, true), (5.0, false)] {
        let (_, visible) = model
            .mesh_local_transform_and_visibility_for_binding_and_capture_controls(
                0, Some(&binding), frame, &[],
            )
            .expect("valid compressed channel should resolve the authored HLOD child");
        assert_eq!(visible, expected, "frame {frame}");
    }
    assert_eq!(model.animations[0].visibility_for_pivot(0, 3.0), Some(true));
}

#[test]
fn w3d_hlod_visibility_malformed_compressed_keys_fail_closed() {

    for payload in [
        compressed_visibility_payload(0, 1, &[]),
        compressed_visibility_payload(2, 1, &[0x8000_0000]),
        compressed_visibility_payload(2, 1, &[3, 2]),
        vec![0, 0, 0],
    ] {
        assert!(compressed_visibility_animation(payload).is_err());
    }
}

#[test]
fn captured_hlod_pivot_alone_overrides_its_animation_visibility() {
    let mut model = hide_show_subobjects_hlod_model();
    model.animations.push(raw_animation("HIDE", "VIS_HIER", 1, 30, Vec::new(), (1..=3).map(|pivot| visibility(pivot, u8::from(true), 0, 0, vec![0])).collect()));
    let binding = W3dAnimationBinding::local(0);
    let first = Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0));
    let last = Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0));
    let controls = [(1, first), (1, last)];
    let sample = |mesh, controls: &[(i32, Mat4)]| {
        model.mesh_local_transform_and_visibility_for_binding_and_capture_controls(
            mesh, Some(&binding), 0.0, controls,
        )
    };

    assert!(!sample(0, &[]).unwrap().1);
    let controlled = sample(0, &controls).unwrap();
    assert!(controlled.1);
    assert_eq!(controlled.0, sample(0, &[(1, last)]).unwrap().0);
    assert!(sample(1, &controls).unwrap().1); // same exact source pivot
    assert!(!sample(2, &controls).unwrap().1); // descendant is not captured
    assert!(!sample(3, &controls).unwrap().1); // sibling is not captured
    assert!(!sample(0, &[(99, last)]).unwrap().1); // invalid controls use fallback
}

#[test]
fn w3d_hlod_visibility_hide_show_subobjects_apply_exact_child_bones_in_order() {
    let model = hide_show_subobjects_hlod_model();
    let directives = vec![
        AuthoredDrawSubobjectVisibility {
            // C++ first tries this complete retained HLOD child identity.
            name: "VIS_HLOD.ParentMesh".to_string(),
            hidden: true,
        },
        AuthoredDrawSubobjectVisibility {
            // This case-insensitive leaf form uses C++'s first-dot pass,
            // but only after Main has matched a retained HLOD record.
            name: "siblingmesh".to_string(),
            hidden: true,
        },
        AuthoredDrawSubobjectVisibility {
            // The descendant's later show must override the parent's hide.
            name: "CHILDMESH".to_string(),
            hidden: false,
        },
        AuthoredDrawSubobjectVisibility {
            // Unknown directives must not become a broad mesh-name rule.
            name: "not_a_retained_hlod_child".to_string(),
            hidden: true,
        },
    ];

    assert!(
        !model.mesh_visible_for_authored_subobject_directives(0, &directives),
        "the full HLOD child directive hides its direct target"
    );
    assert!(
        model.mesh_visible_for_authored_subobject_directives(1, &directives),
        "a same-bone sibling is not the directly named C++ RenderObj and must stay visible"
    );
    assert!(
        model.mesh_visible_for_authored_subobject_directives(2, &directives),
        "a later descendant ShowSubObject wins over its hidden ancestor"
    );
    assert!(
        !model.mesh_visible_for_authored_subobject_directives(3, &directives),
        "the exact leaf directive resolves only its retained sibling record"
    );
}

#[test]
fn w3d_hlod_turret_primary_controls_exact_bones_after_selected_animation() {
    let model = primary_turret_hlod_model();
    let binding = W3dAnimationBinding::local(0);
    let primary_turret = AuthoredDrawPrimaryTurret {
        // The synthetic HLOD child names are deliberately unrelated to
        // these exact source pivot names.
        yaw_bone: Some("yaw_pivot".to_string()),
        pitch_bone: Some("pitch_pivot".to_string()),
        yaw_art_angle_radians_bits: std::f32::consts::FRAC_PI_2.to_bits(),
        pitch_art_angle_radians_bits: 0.0f32.to_bits(),
        ..Default::default()
    };

    let normal_hull = model
        .mesh_local_transform_and_visibility_for_binding(0, Some(&binding), 1.0)
        .expect("selected raw HAnim should resolve the chassis");
    let normal_muzzle = model
        .mesh_local_transform_and_visibility_for_binding(3, Some(&binding), 1.0)
        .expect("selected raw HAnim should resolve the muzzle");
    let controlled_hull = model
        .mesh_local_transform_and_visibility_for_primary_turret(
            0,
            Some(&binding),
            1.0,
            &primary_turret,
            0.0,
            90.0,
            (0.0, 0.0),
        )
        .expect("exact HLOD chassis remains renderable");
    let controlled_barrel = model
        .mesh_local_transform_and_visibility_for_primary_turret(
            2,
            Some(&binding),
            1.0,
            &primary_turret,
            0.0,
            90.0,
            (0.0, 0.0),
        )
        .expect("exact HLOD pitch child remains renderable");
    let controlled_muzzle = model
        .mesh_local_transform_and_visibility_for_primary_turret(
            3,
            Some(&binding),
            1.0,
            &primary_turret,
            0.0,
            90.0,
            (0.0, 0.0),
        )
        .expect("exact HLOD pitch descendant remains renderable");
    let bind_controlled_hull = model
        .mesh_local_transform_and_visibility_for_primary_turret(
            0,
            None,
            1.0,
            &primary_turret,
            0.0,
            90.0,
            (0.0, 0.0),
        )
        .expect("bind-pose chassis remains renderable under the same control");
    let bind_controlled_muzzle = model
        .mesh_local_transform_and_visibility_for_primary_turret(
            3,
            None,
            1.0,
            &primary_turret,
            0.0,
            90.0,
            (0.0, 0.0),
        )
        .expect("bind-pose muzzle remains renderable under the same control");

    assert_eq!(normal_hull.1, controlled_hull.1);
    assert!(
        normal_hull
            .0
            .to_cols_array()
            .iter()
            .zip(controlled_hull.0.to_cols_array())
            .all(|(before, after)| (*before - after).abs() < 1.0e-5),
        "a source turret binding must not rotate the chassis/hull"
    );
    assert!(
        (normal_muzzle.0.w_axis.truncate() - controlled_muzzle.0.w_axis.truncate()).length()
            > 1.0e-3,
        "yaw/pitch controls must affect only their exact HTree descendant path"
    );
    assert!(
        (controlled_barrel.0.w_axis.truncate() - controlled_muzzle.0.w_axis.truncate()).length()
            > 1.0e-3,
        "the pitch control is installed before the next source descendant is evaluated"
    );
    assert!(
        (bind_controlled_hull
            .0
            .to_cols_array()
            .iter()
            .zip(controlled_hull.0.to_cols_array())
            .map(|(bind, selected)| (bind - selected).abs())
            .fold(0.0f32, f32::max))
            < 1.0e-5,
        "a selected HAnim that animates the yaw subtree must still leave its sibling hull equal to bind pose"
    );
    assert!(
        (bind_controlled_muzzle
            .0
            .to_cols_array()
            .iter()
            .zip(controlled_muzzle.0.to_cols_array())
            .map(|(bind, selected)| (bind - selected).abs())
            .fold(0.0f32, f32::max))
            > 1.0e-3,
        "the controlled descendant must retain the selected frame-one HAnim pose rather than reverting to bind pose"
    );

    // C++ handleClientTurretPositioning loops m_turrets[0..1]
    // with getTurretRotAndPitch(tslot). An authored alternate turret no longer
    // fails the whole binding closed; it keeps the primary pose (alt bones
    // absent here) and does not borrow any alt angle.
    let with_unbound_alt = AuthoredDrawPrimaryTurret {
        alternate_yaw_bone_present: true,
        ..primary_turret.clone()
    };
    let primary_with_unbound_alt = model
        .mesh_local_transform_and_visibility_for_primary_turret(
            3,
            Some(&binding),
            1.0,
            &with_unbound_alt,
            0.0,
            90.0,
            (33.0, 17.0),
        )
        .expect("authored alternate source keeps the primary pose");
    assert!(
        primary_with_unbound_alt
            .0
            .to_cols_array()
            .iter()
            .zip(controlled_muzzle.0.to_cols_array())
            .all(|(a, b)| (*a - b).abs() < 1.0e-5),
        "an authored AltTurret must not gate off the MAIN turret pose"
    );
}

#[test]
fn alt_turret_draw_poses_alt_bones_from_alt_angles_hq_2qedt_2_6() {
    let model = primary_turret_hlod_model();
    let binding = W3dAnimationBinding::local(0);
    let primary_only = AuthoredDrawPrimaryTurret {
        yaw_bone: Some("yaw_pivot".to_string()),
        pitch_bone: Some("pitch_pivot".to_string()),
        yaw_art_angle_radians_bits: std::f32::consts::FRAC_PI_2.to_bits(),
        ..Default::default()
    };
    // Same pivots, authored as TURRET_ALT only (AltTurret/AltTurretPitch +
    // AltTurretArtAngle), no MAIN bones.
    let alt_only = AuthoredDrawPrimaryTurret {
        alternate_yaw_bone_present: true,
        alternate_pitch_bone_present: true,
        alternate_yaw_bone: Some("yaw_pivot".to_string()),
        alternate_pitch_bone: Some("pitch_pivot".to_string()),
        alternate_yaw_art_angle_radians_bits: std::f32::consts::FRAC_PI_2.to_bits(),
        ..Default::default()
    };
    let pose = |turret: &AuthoredDrawPrimaryTurret, main: (f32, f32), alt: (f32, f32)| {
        model
            .mesh_local_transform_and_visibility_for_primary_turret(
                3,
                Some(&binding),
                1.0,
                turret,
                main.0,
                main.1,
                alt,
            )
            .expect("exact HLOD muzzle remains renderable")
            .0
    };
    let close = |a: Mat4, b: Mat4| {
        a.to_cols_array()
            .iter()
            .zip(b.to_cols_array())
            .all(|(x, y)| (*x - y).abs() < 1.0e-5)
    };
    let primary_driven = pose(&primary_only, (0.0, 90.0), (0.0, 0.0));
    let alt_driven = pose(&alt_only, (123.0, -45.0), (0.0, 90.0));
    assert!(
        close(primary_driven, alt_driven),
        "alt bones must be posed from TURRET_ALT angles + Alt art offsets exactly like MAIN"
    );
    let alt_zero = pose(&alt_only, (0.0, 90.0), (0.0, 0.0));
    assert!(
        !close(alt_zero, alt_driven),
        "the MAIN turret angle must never drive AltTurret pivots"
    );
    let bad_alt = AuthoredDrawPrimaryTurret {
        alternate_fields_valid: false,
        ..alt_only.clone()
    };
    let normal = model
        .mesh_local_transform_and_visibility_for_binding(3, Some(&binding), 1.0)
        .expect("selected raw HAnim muzzle")
        .0;
    assert!(
        close(pose(&bad_alt, (0.0, 0.0), (0.0, 90.0)), normal),
        "a malformed authored Alt art angle fails the turret binding closed"
    );
}

#[test]
fn shared_mesh_pose_retains_turret_control_when_recoil_is_invalid() {
    let model = primary_turret_hlod_model();
    let binding = W3dAnimationBinding::local(0);
    let turret = AuthoredDrawPrimaryTurret {
        yaw_bone: Some("yaw_pivot".into()),
        pitch_bone: Some("pitch_pivot".into()),
        ..Default::default()
    };
    let controls = [
        W3dWeaponVisualControl {
            recoil_pivot_index: Some(3),
            recoil_shift: 2.5,
            muzzle_flash_pivot_index: None,
            muzzle_flash_visible: false,
        },
        W3dWeaponVisualControl {
            recoil_pivot_index: Some(2),
            recoil_shift: f32::NAN,
            muzzle_flash_pivot_index: None,
            muzzle_flash_visible: false,
        },
    ];
    let early = model.draw_mesh_pose(
        Some(&binding), 0.0, &turret, (10.0, 30.0), (0.0, 0.0), &controls, None,
    );
    let late = model.draw_mesh_pose(
        Some(&binding), 1.0, &turret, (10.0, 30.0), (0.0, 0.0), &controls, None,
    );
    let reference = |mesh, frame| {
        model.mesh_local_transform_and_visibility_for_primary_turret(
            mesh, Some(&binding), frame, &turret, 10.0, 30.0, (0.0, 0.0),
        )
    };
    for mesh in 0..model.meshes.len() {
        assert_eq!(early(mesh), reference(mesh, 0.0));
        assert_eq!(late(mesh), reference(mesh, 1.0));
    }
    assert_eq!(early(0), late(0));
    assert_ne!(early(3), late(3));
}

#[test]
fn aggregate_poses_inherit_primary_turret_and_recoil_controls_in_cxx_order() {
    let model = primary_turret_hlod_model_with_barrel_aggregate();
    let binding = W3dAnimationBinding::local(0);
    let primary_turret = AuthoredDrawPrimaryTurret {
        yaw_bone: Some("yaw_pivot".to_string()),
        pitch_bone: Some("pitch_pivot".to_string()),
        yaw_art_angle_radians_bits: std::f32::consts::FRAC_PI_2.to_bits(),
        pitch_art_angle_radians_bits: 0.0f32.to_bits(),
        ..Default::default()
    };
    let weapon_controls = [W3dWeaponVisualControl {
        recoil_pivot_index: Some(3),
        recoil_shift: 2.5,
        muzzle_flash_pivot_index: None,
        muzzle_flash_visible: false,
    }];

    let parent_barrel = model
        .mesh_local_transform_and_visibility_for_primary_turret_and_weapon_controls(
            2,
            Some(&binding),
            1.0,
            &primary_turret,
            0.0,
            90.0,
            (0.0, 0.0),
            &weapon_controls,
        )
        .expect("the rigid barrel parent must retain its exact controlled pose");
    let aggregate = model
        .aggregate_attachment_poses_for_primary_turret_and_weapon_controls(
            Some(&binding),
            1.0,
            &primary_turret,
            0.0,
            90.0,
            (0.0, 0.0),
            &weapon_controls,
        )
        .expect("an aggregate on a valid parent pivot must inherit controls");
    assert_eq!(aggregate.len(), 1);
    assert_eq!(aggregate[0].name, "EXTERNAL_BARREL_ATTACHMENT");
    assert!(aggregate[0].visible);
    assert!(
        aggregate[0]
            .parent_transform
            .to_cols_array()
            .iter()
            .zip(parent_barrel.0.to_cols_array())
            .all(|(aggregate, parent)| (*aggregate - parent).abs() < 1.0e-5),
        "C++ AdditionalModels use the same final HTree transform as their parent barrel"
    );

    let bind_pose = model
        .aggregate_attachment_poses_for_binding(Some(&binding), 1.0)
        .expect("source-valid aggregate bind/HAnim pose");
    assert!(
        bind_pose[0]
            .parent_transform
            .to_cols_array()
            .iter()
            .zip(aggregate[0].parent_transform.to_cols_array())
            .any(|(before, controlled)| (*before - controlled).abs() > 1.0e-4),
        "turret/recoil controls must not be dropped from the aggregate pose"
    );
}

#[test]
fn w3d_hlod_weapon_barrel_topology_uses_all_four_bases_and_cxx_numbered_order() {
    let mut model = primary_turret_hlod_model();
    {
        let hierarchy = model
            .hierarchy
            .as_mut()
            .expect("single-HLOD fixture has an HTree");
        hierarchy.pivots[1].name = "Fx01".to_string();
        hierarchy.pivots[2].name = "Recoil01".to_string();
        hierarchy.pivots[3].name = "Muzzle01".to_string();
        hierarchy.pivots[4].name = "Launch01".to_string();
        hierarchy.pivots.push(W3dPivot {
            // A second muzzle but no second FX is the explicit C++ exception:
            // it reuses the first exact FX pivot rather than abandoning the
            // numbered barrel or inventing a bare-name lookup.
            name: "Muzzle02".to_string(),
            parent_idx: 0,
            translation: [0.0; 3],
            euler_angles: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        });
    }

    let bindings = AuthoredDrawWeaponBoneBindings {
        slots: std::sync::Arc::new([
            AuthoredDrawWeaponBoneSlot {
                fire_fx_bone_base: Some("fx".to_string()),
                recoil_bone_base: Some("recoil".to_string()),
                muzzle_flash_bone_base: Some("muzzle".to_string()),
                launch_bone_base: Some("launch".to_string()),
                projectile_hide_show_bone: None,
            },
            AuthoredDrawWeaponBoneSlot::default(),
            AuthoredDrawWeaponBoneSlot::default(),
        ]),
        source_fields_valid: true,
    };
    let topology = model
        .weapon_barrel_topology_for_authored_bindings(&bindings)
        .expect("one exact HLOD/hierarchy accepts frozen valid source bases");
    let primary = topology.slot(0).expect("PRIMARY topology");
    assert_eq!(primary.len(), 2, "01 then 02 stop at first all-missing 03");
    assert_eq!(topology.barrel_count(0), Some(2));
    assert_eq!(primary[0].fire_fx_pivot_index, Some(1));
    assert_eq!(primary[0].recoil_pivot_index, Some(2));
    assert_eq!(primary[0].muzzle_flash_pivot_index, Some(3));
    assert_eq!(primary[0].launch_pivot_index, Some(4));
    assert!(primary[0].has_recoil_or_muzzle());
    assert_eq!(
        primary[1].fire_fx_pivot_index,
        Some(1),
        "C++ reuses the previous numbered FX bone for a later muzzle-only barrel"
    );
    assert_eq!(primary[1].muzzle_flash_pivot_index, Some(5));
    assert_eq!(primary[1].recoil_pivot_index, None);
    assert_eq!(primary[1].launch_pivot_index, None);
    assert!(primary[1].has_recoil_or_muzzle());

    // No numbered `Bare*01` pivots exist, so C++ tries unadorned names
    // exactly once. It must not mix those with the numbered sequence.
    {
        let hierarchy = model
            .hierarchy
            .as_mut()
            .expect("single-HLOD fixture retains its HTree");
        hierarchy.pivots[1].name = "BareFx".to_string();
        hierarchy.pivots[2].name = "BareRecoil".to_string();
        hierarchy.pivots[3].name = "BareMuzzle".to_string();
        hierarchy.pivots[4].name = "BareLaunch".to_string();
        hierarchy.pivots.truncate(5);
    }
    let bare_bindings = AuthoredDrawWeaponBoneBindings {
        slots: std::sync::Arc::new([
            AuthoredDrawWeaponBoneSlot {
                fire_fx_bone_base: Some("barefx".to_string()),
                recoil_bone_base: Some("barerecoil".to_string()),
                muzzle_flash_bone_base: Some("baremuzzle".to_string()),
                launch_bone_base: Some("barelaunch".to_string()),
                projectile_hide_show_bone: None,
            },
            AuthoredDrawWeaponBoneSlot::default(),
            AuthoredDrawWeaponBoneSlot::default(),
        ]),
        source_fields_valid: true,
    };
    let bare = model
        .weapon_barrel_topology_for_authored_bindings(&bare_bindings)
        .expect("same valid single-HLOD accepts bare source bases");
    assert_eq!(bare.barrel_count(0), Some(1));
    assert_eq!(
        bare.slot(0).expect("PRIMARY bare topology")[0],
        W3dWeaponBarrelBinding {
            fire_fx_pivot_index: Some(1),
            recoil_pivot_index: Some(2),
            muzzle_flash_pivot_index: Some(3),
            launch_pivot_index: Some(4),
        }
    );
}

#[test]
fn w3d_hlod_weapon_barrel_topology_rejects_invalid_source_and_unsupported_hlods() {
    let model = primary_turret_hlod_model();
    let invalid_source = AuthoredDrawWeaponBoneBindings {
        source_fields_valid: false,
        ..Default::default()
    };
    assert!(
        model
            .weapon_barrel_topology_for_authored_bindings(&invalid_source)
            .is_none(),
        "malformed source WeaponSlotType data cannot fall through to an empty/guessed topology"
    );

    let mut malformed = model.clone();
    let mut second_lod = malformed.hlods[0].lods[0].clone();
    second_lod.max_screen_size = f32::NAN;
    malformed.hlods[0].lods.push(second_lod);
    assert!(
        malformed
            .weapon_barrel_topology_for_authored_bindings(&AuthoredDrawWeaponBoneBindings::default())
            .is_none(),
        "an invalid LOD threshold cannot authorize weapon controls"
    );
}

#[test]
fn presentation_regression_multi_lod_controls_share_the_tree_but_not_muzzle_children() {
    let reference = primary_turret_hlod_model();
    let mut model = reference.clone();
    let mut low = model.hlods[0].lods[0].clone();
    low.max_screen_size = 0.5;
    model.hlods[0].lods.insert(0, low);

    let bindings = AuthoredDrawWeaponBoneBindings {
        slots: std::sync::Arc::new([
            AuthoredDrawWeaponBoneSlot {
                recoil_bone_base: Some("Pitch_Pivot".into()),
                muzzle_flash_bone_base: Some("Muzzle_Pivot".into()),
                ..Default::default()
            },
            AuthoredDrawWeaponBoneSlot::default(),
            AuthoredDrawWeaponBoneSlot::default(),
        ]),
        source_fields_valid: true,
    };
    let topology = model.weapon_barrel_topology_for_authored_bindings(&bindings).unwrap();
    let barrel = &topology.slot(0).unwrap()[0];
    assert_eq!(barrel.recoil_pivot_index, Some(3));
    assert_eq!(barrel.muzzle_flash_pivot_index, Some(4));
    let controls = [W3dWeaponVisualControl {
        recoil_pivot_index: barrel.recoil_pivot_index,
        recoil_shift: 2.5,
        muzzle_flash_pivot_index: barrel.muzzle_flash_pivot_index,
        muzzle_flash_visible: false,
    }];
    let turret = AuthoredDrawPrimaryTurret {
        yaw_bone: Some("yaw_pivot".into()),
        pitch_bone: Some("pitch_pivot".into()),
        ..Default::default()
    };
    let binding = W3dAnimationBinding::local(0);
    let controlled = |asset: &W3DModel| {
        asset.mesh_local_transform_and_visibility_for_primary_turret_and_weapon_controls(
            2, Some(&binding), 1., &turret, 45., 30., (0., 0.), &controls,
        ).unwrap()
    };
    let expected = controlled(&reference);
    let resting = reference.mesh_local_transform_and_visibility_for_binding(2, Some(&binding), 1.).unwrap();
    assert_ne!(expected, resting);
    assert_eq!(controlled(&model), expected);

    // Get_Sub_Object_On_Bone(0, 4) finds the low level's FlashMesh first.
    // Removing it makes the visible high-detail child the first match.
    assert_eq!(model.muzzle_flash_visibility_override_for_mesh(3, &controls), None);
    model.hlods[0].lods[0].subobjects.remove(3);
    assert_eq!(model.muzzle_flash_visibility_override_for_mesh(3, &controls), Some(false));
}

#[test]
fn w3d_hlod_visibility_malformed_channel_fails_the_animation_like_cxx_load() {
    let mut header = Vec::new();
    header.extend_from_slice(&W3D_CURRENT_HANIM_VERSION.to_le_bytes());
    header.extend_from_slice(&fixed_name("CLIP", W3D_NAME_LEN));
    header.extend_from_slice(&fixed_name("VIS_HIER", W3D_NAME_LEN));
    header.extend_from_slice(&6u32.to_le_bytes());
    header.extend_from_slice(&30u32.to_le_bytes());
    // Frames 0..=9 need two packed bytes; the source read of one is short.
    let mut truncated = Vec::new();
    for field in [0u16, 9, 0, 1] {
        truncated.extend_from_slice(&field.to_le_bytes());
    }
    truncated.extend_from_slice(&[1, 0xFF]);
    let payload = [
        chunk(W3D_CHUNK_ANIMATION_HEADER, header, false),
        chunk(W3D_CHUNK_BIT_CHANNEL, truncated, false),
    ]
    .concat();
    assert!(
        W3DLoader::new().parse_animation_chunk(&payload).is_err(),
        "HRawAnimClass::Load_W3D fails, so no guessed visibility can be drawn"
    );
}
