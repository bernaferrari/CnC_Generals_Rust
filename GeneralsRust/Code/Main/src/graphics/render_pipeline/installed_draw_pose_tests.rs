use super::*;
use crate::assets::models::test_animation::{motion, raw_animation, visibility};
use crate::assets::{W3dAnimation, W3dHierarchy, W3dPivot};

fn pivot(name: &str, parent_idx: u32, translation: [f32; 3], rotation: [f32; 4]) -> W3dPivot {
    W3dPivot {
        name: name.into(),
        parent_idx,
        translation,
        euler_angles: [0.; 3],
        rotation,
    }
}
fn model_with_camera(translation: [f32; 3], rotation: [f32; 4]) -> W3DModel {
    let mut model = W3DModel::new("CameraModel".into());
    model.hierarchy = Some(W3dHierarchy {
        name: "TREE".into(),
        pivot_fixups: Vec::new(),
        pivots: vec![
            pivot("ROOT", u32::MAX, [0.; 3], [0., 0., 0., 1.]),
            pivot("CAMERA", 0, translation, rotation),
        ],
    });
    model.hlods.push(crate::assets::W3dHlod {
        version: 0x0001_0000,
        name: "CAMERA_MODEL".into(),
        hierarchy_name: "TREE".into(),
        lods: vec![crate::assets::W3dHlodLod {
            max_screen_size: f32::MAX,
            subobjects: Vec::new(),
        }],
        aggregates: None,
        proxies: None,
        has_unrendered_aggregates: false,
        has_invalid_trailing_records: false,
    });
    model
}
fn state(
    model: W3DModel,
    binding: Option<crate::assets::W3dAnimationBinding>,
) -> ObjectVisualState {
    ObjectVisualState {
        installed_draw_pose: InstalledDrawObject::Ready(InstalledDrawPose::created(
            Arc::new(model),
            Mat4::IDENTITY,
            &crate::assets::AuthoredDrawModel::default(),
            binding,
        )),
        ..Default::default()
    }
}
#[test]
fn installed_camera_pose_matches_extracted_cpp_full_transform_projection() {
    let data: serde_json::Value =
        serde_json::from_str(include_str!("slave_basis_cpp.json")).unwrap();
    let swap = Mat4::from_cols_array(&[
        1., 0., 0., 0., 0., 0., 1., 0., 0., 1., 0., 0., 0., 0., 0., 1.,
    ]);
    let projection = Mat4::from_cols_array(&[
        1.,
        0.,
        0.,
        0.,
        0.,
        4. / 3.,
        0.,
        0.,
        0.,
        0.,
        -100. / 98.,
        -1.,
        0.,
        0.,
        -200. / 98.,
        0.,
    ]);
    let mut cases = 0;
    for row in data["records"].as_array().unwrap() {
        let values = |key: &str| {
            row[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_f64().unwrap() as f32)
                .collect::<Vec<_>>()
        };
        let r = values("source_rotation_row_major");
        let t = values("source_translation");
        let rotation = glam::Quat::from_mat3(&glam::Mat3::from_cols(
            Vec3::new(r[0], r[3], r[6]),
            Vec3::new(r[1], r[4], r[7]),
            Vec3::new(r[2], r[5], r[8]),
        ));
        let mut owner = state(
            model_with_camera([t[0], t[1], t[2]], rotation.to_array()),
            None,
        );
        let camera = owner.installed_camera_pose(999, "camera").unwrap();
        assert!(
            camera.determinant() < 0.,
            "world basis reflection must survive camera commitment"
        );
        let source_point = values("source_world_point");
        let host = swap * glam::Vec4::new(source_point[0], source_point[1], source_point[2], 1.);
        let mut receiving_view = crate::presentation_frame::SessionView::default();
        assert!(receiving_view.commit_native_slave_world(camera));
        let camera_point = receiving_view.camera.view_matrix * host;
        let expected = values("cpp_projected_gl");
        if row["cpp_result"].as_u64().unwrap() == 2 {
            assert!(camera_point.z > -2.);
        } else {
            let clip = projection * camera_point;
            let ndc = clip.truncate() / clip.w;
            let want = Vec3::new(expected[0], expected[1], 0.5 * expected[2] + 0.5);
            assert!(
                (ndc - want).abs().max_element() < 3.0e-5,
                "{ndc:?} != {want:?}"
            );
        }
        cases += 1;
    }
    assert_eq!(cases, 24);
}
#[test]
fn installed_named_bones_are_scoped_to_their_render_object() {
    let mut first = state(model_with_camera([1., 2., 3.], [0., 0., 0., 1.]), None);
    let mut second = state(model_with_camera([4., 5., 6.], [0., 0., 0., 1.]), None);
    let mut third = state(model_with_camera([7., 8., 9.], [0., 0., 0., 1.]), None);

    let sample = |owner: &mut ObjectVisualState| {
        owner
            .installed_client_bone_transform(0, "CAMERA")
            .unwrap()
            .unwrap()
            .w_axis
            .truncate()
    };
    assert_eq!(sample(&mut first), Vec3::new(1., 2., 3.));
    assert_eq!(sample(&mut second), Vec3::new(4., 5., 6.));
    assert_eq!(sample(&mut third), Vec3::new(7., 8., 9.));

    assert_eq!(
        second.installed_client_bone_transform(0, "missing"),
        Ok(None)
    );
    let InstalledDrawObject::Ready(pose) = &mut first.installed_draw_pose else {
        panic!()
    };
    pose.supported_controls = false;
    assert_eq!(
        first.installed_client_bone_transform(0, "CAMERA"),
        Err(NativeCameraPoseUnavailable::UnsupportedSourceControls)
    );
    assert_eq!(
        first.installed_client_bone_transform(0, "missing"),
        Ok(None),
        "Get_Bone_Index does not require a supported animated pose"
    );
    assert_eq!(sample(&mut second), Vec3::new(4., 5., 6.));
    assert_eq!(sample(&mut third), Vec3::new(7., 8., 9.));
}

#[test]
fn missing_bone_is_full_source_identity_without_hierarchy_or_animation_advance() {
    let mut owner = state(model_with_camera([10., 20., 30.], [0., 0., 0., 1.]), None);
    let before = owner.clone();
    let swap = Mat4::from_cols_array(&[
        1., 0., 0., 0., 0., 0., 1., 0., 0., 1., 0., 0., 0., 0., 0., 1.,
    ]);
    for name in ["", "ROOT", "missing"] {
        assert_eq!(owner.installed_camera_pose(200, name).unwrap(), swap);
        assert_eq!(owner, before);
    }
    assert_eq!(
        ObjectVisualState::default().installed_camera_pose(0, "CAMERA"),
        Err(NativeCameraPoseUnavailable::UnadmittedDrawableLifecycle)
    );
    let mut absent = ObjectVisualState {
        installed_draw_pose: InstalledDrawObject::NoRenderObject,
        ..Default::default()
    };
    assert_eq!(
        absent.installed_camera_pose(0, "CAMERA"),
        Err(NativeCameraPoseUnavailable::NoRenderObject)
    );
}
#[test]
fn installed_hierarchy_validity_controls_lazy_sync_not_refresh_or_sync_identity() {
    let mut model = model_with_camera([0.; 3], [0., 0., 0., 1.]);
    model.animations.push(raw_animation(
        "MOVE",
        "TREE",
        4,
        1,
        vec![motion(1, 0, 0, 3, vec![0., 10., 20., 30.])],
        Vec::new(),
    ));
    let mut owner = state(model, Some(crate::assets::W3dAnimationBinding::local(0)));
    owner.animation = Some(ObjectAnimationState {
        animation_binding_key: Some(crate::assets::W3dAnimationBindingKey::Local(0)),
        animation_identity: "TREE.MOVE".into(),
        current_frame: 0.,
        frame_rate: 1.,
        num_frames: 4,
        mode: crate::assets::AuthoredDrawAnimationMode::Loop,
        playback_mode: crate::assets::AuthoredDrawAnimationMode::Loop,
        last_sync_ms: 0,
        previous_frame: 0.,
        frame_rate_multiplier: 1.,
        direction: 1.,
    });
    let first = owner.installed_camera_pose(500, "CAMERA").unwrap();
    // Actual raw HTree update observes Float_To_Long(0.5), not a
    // compressed-channel interpolation: ties-even selects raw key zero.
    assert_eq!(owner.animation.as_ref().unwrap().current_frame, 0.5);
    assert_eq!(first.w_axis.x, 0.);
    let InstalledDrawObject::Ready(pose) = &owner.installed_draw_pose else {
        panic!()
    };
    let first_hierarchy = pose.hierarchy_transforms.as_ptr();
    let observed = owner.clone();
    assert_eq!(owner.installed_camera_pose(1000, "CAMERA").unwrap(), first);
    assert_eq!(
        owner, observed,
        "new Sync alone does not invalidate a valid HTree"
    );
    let InstalledDrawObject::Ready(pose) = &mut owner.installed_draw_pose else {
        panic!()
    };
    assert_eq!(pose.hierarchy_transforms.as_ptr(), first_hierarchy);
    pose.install_transform(Mat4::IDENTITY); // equal Set_Transform still invalidates
    let second = owner.installed_camera_pose(1000, "CAMERA").unwrap();
    assert!((second.w_axis.x - 10.).abs() < 1.0e-5);
    let InstalledDrawObject::Ready(pose) = &owner.installed_draw_pose else {
        panic!()
    };
    assert_ne!(pose.hierarchy_transforms.as_ptr(), first_hierarchy);
    assert_eq!(owner.installed_camera_pose(1000, "CAMERA").unwrap(), second);
}

#[test]
fn retained_hanim_survives_animationless_draw_and_is_saved_as_actual_motion() {
    let mut model = model_with_camera([0.; 3], [0., 0., 0., 1.]);
    model.animations.push(raw_animation(
        "MOVE",
        "TREE",
        4,
        1,
        vec![motion(1, 0, 0, 3, vec![0., 10., 20., 30.])],
        Vec::new(),
    ));
    let mut owner = state(model, Some(crate::assets::W3dAnimationBinding::local(0)));
    owner.identity = Some(FrozenVisualDrawIdentity {
        source_template_name: "CameraObject".into(),
        model_key: "CameraModel".into(),
        selected_condition_state_index: 2,
        animation: None,
    });
    owner.animation = Some(ObjectAnimationState {
        animation_binding_key: Some(crate::assets::W3dAnimationBindingKey::Local(0)),
        animation_identity: "TREE.MOVE".into(),
        current_frame: 0.5,
        frame_rate: 1.,
        num_frames: 4,
        mode: crate::assets::AuthoredDrawAnimationMode::Loop,
        playback_mode: crate::assets::AuthoredDrawAnimationMode::Loop,
        last_sync_ms: 500,
        previous_frame: 0.,
        frame_rate_multiplier: 1.,
        direction: 1.,
    });
    let (binding, frame) = owner
        .advance_retained_motion_at_draw(1000, true)
        .expect("m_which=-1 does not remove installed HAnim");
    assert_eq!(
        binding.state_key(),
        crate::assets::W3dAnimationBindingKey::Local(0)
    );
    assert_eq!(frame, 0.5, "doDraw Peek does not advance the animation");
    assert_eq!(owner.admit_parent_render_hierarchy(1000).unwrap(), 1.);
    let saved =
        super::super::pipeline_drawable_state::snapshot_from_visual_state(42, 0, &owner).unwrap();
    let motion = saved.animation.as_ref().unwrap();
    assert_eq!(motion.hierarchy_animation, "TREE.MOVE");
    assert_eq!(motion.frame, 1.);
    assert_eq!(
        motion.mode,
        crate::save_load::snapshot::ClientDrawableAnimationMode::Loop
    );
    assert!(
        super::super::pipeline_drawable_state::visual_identity_matches_snapshot(
            owner.identity.as_ref().unwrap(),
            &saved
        )
    );
    let mut malformed = saved;
    malformed.animation.as_mut().unwrap().frame = f32::NAN;
    assert!(
        !super::super::pipeline_drawable_state::visual_identity_matches_snapshot(
            owner.identity.as_ref().unwrap(),
            &malformed
        )
    );
}

#[path = "installed_render_phase_tests.rs"]
mod render_phase_tests;

/// C++ W3DModelDraw::setModelState rebuilds the render object/turret pivot
/// lookup per ModelConditionInfo (m_turrets[0] AND m_turrets[1]); a condition
/// that differs only by AltTurret/AltTurretPitch must not reuse a pose cached
/// for another ALT bone set.
#[test]
fn alt_bone_change_invalidates_installed_pose_reuse_hq_2qedt_107() {
    let model = Arc::new(model_with_camera([0.; 3], [0., 0., 0., 1.]));
    let mut a = crate::assets::AuthoredDrawModel::default();
    a.primary_turret.yaw_bone = Some("turret".into());
    a.primary_turret.alternate_yaw_bone_present = true;
    a.primary_turret.alternate_yaw_bone = Some("turret02".into());
    a.primary_turret.alternate_pitch_bone_present = true;
    a.primary_turret.alternate_pitch_bone = Some("turretpitch02".into());
    let pose = InstalledDrawPose::created(model.clone(), Mat4::IDENTITY, &a, None);
    assert!(
        pose.can_reuse_for(model.as_ref(), &a),
        "same MAIN+ALT bones reuse"
    );
    let mut b = a.clone();
    b.primary_turret.alternate_yaw_bone = Some("turret03".into());
    assert!(
        !pose.can_reuse_for(model.as_ref(), &b),
        "ALT yaw differs: no reuse"
    );
    let mut c = a.clone();
    c.primary_turret.alternate_pitch_bone = None;
    c.primary_turret.alternate_pitch_bone_present = false;
    assert!(
        !pose.can_reuse_for(model.as_ref(), &c),
        "ALT pitch differs: no reuse"
    );
}

#[cfg(feature = "game_client")]
#[test]
fn retained_supply_child_writes_follow_last_applicable_ancestor() {
    use crate::assets::{AuthoredDrawModel, AuthoredDrawSubobjectVisibility};

    let model = Arc::new(crate::assets::models::tests::hide_show_subobjects_hlod_model());
    let owner = ObjectVisualState {
        native_supply_draw: true,
        ..Default::default()
    };
    let first = AuthoredDrawModel {
        subobject_visibility: vec![AuthoredDrawSubobjectVisibility {
            name: "SiblingMesh".into(),
            hidden: true,
        }],
        ..Default::default()
    };
    let mut pose =
        owner.create_installed_draw_pose(Arc::clone(&model), Mat4::IDENTITY, &first, None);
    let visibility = |pose: &InstalledDrawPose| {
        [0, 1, 2, 3].map(|index| {
            pose.model.mesh_visible_for_authored_subobject_directives(
                index,
                &pose.supply_child_visibility,
            )
        })
    };

    pose.write_supply_child_visibility("ParentMesh", true);
    pose.write_supply_child_visibility("ChildMesh", true);
    assert_eq!(visibility(&pose), [false, true, false, false]);
    let next = AuthoredDrawModel {
        // Fully qualified name resolves to the same parent as the earlier
        // leaf. Its later Show also wins over the child's own previous Hide.
        subobject_visibility: vec![AuthoredDrawSubobjectVisibility {
            name: "vis_hlod.PARENTMESH".into(),
            hidden: false,
        }],
        ..Default::default()
    };
    pose.apply_supply_condition_visibility(&next);
    assert_eq!(visibility(&pose), [true, true, true, false]);
    assert_eq!(pose.supply_child_visibility.len(), 3);

    let clean = AuthoredDrawModel::default();
    pose.apply_supply_condition_visibility(&clean);
    assert_eq!(visibility(&pose), [true, true, true, false]);
    let new_pose = owner.create_installed_draw_pose(model, Mat4::IDENTITY, &clean, None);
    assert_eq!(visibility(&new_pose), [true; 4]);
    assert!(new_pose.supply_child_visibility.is_empty());
}

#[test]
fn admitted_mesh_pose_excludes_scaled_invalid_and_captured_hierarchies() {
    let model = model_with_camera([2., 3., 4.], [0., 0., 0., 1.]);
    let mut visual = state(model, None);
    assert!(visual.admitted_mesh_transforms().is_none());
    visual.admit_parent_with_samples(0, Some(&mut FramePoses::default())).unwrap();
    assert_eq!(visual.admitted_mesh_transforms().unwrap().len(), 2);
    let InstalledDrawObject::Ready(pose) = &mut visual.installed_draw_pose else { panic!() };
    pose.asset_scale = 2.;
    assert!(visual.admitted_mesh_transforms().is_none());
    let InstalledDrawObject::Ready(pose) = &mut visual.installed_draw_pose else { panic!() };
    pose.asset_scale = 1.;
    pose.install_controls(vec![(1, Mat4::IDENTITY)]);
    visual.admit_parent_with_samples(0, None).unwrap();
    assert!(visual.admitted_mesh_transforms().is_none());
}
