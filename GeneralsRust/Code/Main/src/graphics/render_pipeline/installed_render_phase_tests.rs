use super::*;
use crate::assets::AuthoredDrawAnimationMode as Mode;
use crate::assets::models::test_animation::{motion, raw_animation, visibility};
fn animated_owner(
    mode: Mode,
    start: f32,
    last_sync: u32,
    count: u32,
    rate: f32,
    mult: f32,
) -> ObjectVisualState {
    let mut model = model_with_camera([0.; 3], [0., 0., 0., 1.]);
    model.animations.push(raw_animation(
        "MOVE",
        "TREE",
        count,
        30,
        Vec::new(),
        Vec::new(),
    ));
    let mut owner = state(model, Some(crate::assets::W3dAnimationBinding::local(0)));
    owner.animation = Some(ObjectAnimationState {
        animation_binding_key: Some(crate::assets::W3dAnimationBindingKey::Local(0)),
        animation_identity: "TREE.MOVE".into(),
        current_frame: start,
        frame_rate: rate,
        num_frames: count,
        mode: mode.clone(),
        playback_mode: mode.clone(),
        last_sync_ms: last_sync,
        previous_frame: -99.,
        frame_rate_multiplier: mult,
        direction: ObjectAnimationState::initial_direction(&mode),
    });
    owner
}
#[test]
fn actual_parent_render_matches_original_render_then_hierarchy_double_progress() {
    let modes = [
        Mode::Manual,
        Mode::Loop,
        Mode::Once,
        Mode::LoopPingPong,
        Mode::LoopBackwards,
        Mode::OnceBackwards,
    ];
    let mut count = 0;
    for row in include_str!("installed_render_cpp.csv").lines().skip(1) {
        let c: Vec<_> = row.split(',').collect();
        let u = |i: usize| c[i].parse::<u32>().unwrap();
        let f = |i: usize| c[i].parse::<f32>().unwrap();
        let mode = modes[u(0) as usize].clone();
        let mut owner = animated_owner(
            mode.clone(),
            f(3),
            u(4),
            if count % 8 == 6 { 1 } else { 12 },
            f(1),
            f(2),
        );
        let peer = owner.clone();
        let frame = owner.admit_parent_render_hierarchy(u(5)).unwrap();
        let animation = owner.animation.as_ref().unwrap();
        assert_eq!(frame.to_bits(), u(6), "Render+Update frame {row}");
        assert_eq!(animation.direction.to_bits(), u(8), "direction {row}");
        if !matches!(mode, Mode::Manual) {
            assert_eq!(animation.previous_frame.to_bits(), u(7), "previous {row}");
            assert_eq!(animation.last_sync_ms, u(9));
        } else {
            assert_eq!(
                animation.last_sync_ms,
                u(4),
                "manual hierarchy skips SingleAnimProgress"
            );
        }
        let frozen = owner.clone();
        let _ = owner
            .installed_camera_pose(u(5).wrapping_add(33), "CAMERA")
            .unwrap();
        assert_eq!(
            owner, frozen,
            "valid hierarchy cameraquery cannot recompute or advance"
        );
        assert_eq!(peer.animation.as_ref().unwrap().current_frame, f(3));
        count += 1;
    }
    assert_eq!(count, 48);
}
#[test]
fn camera_before_draw_and_render_are_distinct_owner_observation_phases() {
    let mut owner = animated_owner(Mode::LoopPingPong, 0., 100, 12, 30., 1.);
    owner.installed_camera_pose(1100, "CAMERA").unwrap();
    // Exact original Compute_Current_Frame/Single_Anim_Progress output,
    // extracted C++ Update→Render case, clang O0/O2: 30f * 0.001f
    // retains its source rounding before the ping-pong reflection.
    assert_eq!(
        owner.animation.as_ref().unwrap().current_frame.to_bits(),
        3238002690
    );
    let camera_observed = owner.clone();
    // A cached camera observation leaves the original current-sync result.
    owner.installed_camera_pose(1100, "CAMERA").unwrap();
    assert_eq!(owner, camera_observed);
    // Actual Render executes even when the camera validated this same Sync.
    let frozen_frame = owner.admit_parent_render_hierarchy(1100).unwrap();
    assert_eq!(frozen_frame.to_bits(), 1090519042);
    assert_eq!(owner.animation.as_ref().unwrap().direction, 1.);
    assert_ne!(owner, camera_observed);
    let rendered = owner.clone();
    owner.installed_camera_pose(1133, "CAMERA").unwrap();
    assert_eq!(
        owner, rendered,
        "new Sync alone does not dirty installed HTree"
    );
}

#[test]
fn identical_pose_samples_share_bones_but_never_world_transforms_or_clocks() {
    let mut first = animated_owner(Mode::Manual, 1., 0, 5, 30., 1.);
    let mut second = first.clone();
    let mut samples = FramePoses::default();
    let InstalledDrawObject::Ready(pose) = &mut second.installed_draw_pose else { panic!() };
    pose.install_transform(Mat4::from_translation(Vec3::X));
    first.admit_parent_with_samples(10, Some(&mut samples)).unwrap();
    second.admit_parent_with_samples(10, Some(&mut samples)).unwrap();
    let InstalledDrawObject::Ready(a) = &first.installed_draw_pose else { panic!() };
    let InstalledDrawObject::Ready(b) = &mut second.installed_draw_pose else { panic!() };
    assert_ne!(a.world, b.world);
    assert!(Arc::ptr_eq(&a.hierarchy_transforms, &b.hierarchy_transforms));
    let clip = a.animation_binding.as_ref();
    let palette = samples.skin(&a.model, clip, 1.).unwrap();
    let reference = a.model.animation_palette_for_binding_and_capture_controls(clip, 1., &[]).unwrap();
    assert_eq!(palette.palette().as_slice(), reference.as_slice());
    assert!(Arc::ptr_eq(palette.palette(), samples.skin(&b.model, clip, 1.125).unwrap().palette()));
    assert!(samples.skin(&a.model, clip, 2.).is_none());
    assert!(samples.skin(&a.model, None, 1.).is_none());
    assert!(samples.skin(&Arc::new((*a.model).clone()), clip, 1.).is_none());
    b.hierarchy_valid = false;
    second.animation.as_mut().unwrap().current_frame = 2.;
    second.admit_parent_with_samples(20, Some(&mut samples)).unwrap();
    assert_eq!(samples.samples.len(), 2);
    assert_eq!(a.sampled_frame, 1.);
}

#[test]
fn raw_skin_pages_follow_the_exact_htree_across_boundaries_wrap_and_eviction() {
    let mut model = model_with_camera([0.; 3], [0., 0., 0., 1.]);
    model.animations.push(raw_animation(
        "MOVE", "TREE", 12, 30,
        vec![motion(1, 0, 0, 11, (0..12).map(|i| i as f32 * 2.).collect())],
        Vec::new(),
    ));
    let binding = crate::assets::W3dAnimationBinding::local(0);
    let mut owner = state(model, Some(binding.clone()));
    let InstalledDrawObject::Ready(pose) = &mut owner.installed_draw_pose else { panic!() };
    let mut samples = FramePoses::default();
    let mut retained = None;
    for frame in [2.5, 3.5, 7.49, 7.5, 8., 8.5, 9.5, 11.5, 2.] {
        samples.begin_collection();
        pose.sampled_frame = frame;
        samples.sample(pose).unwrap();
        let reference = pose.model.source_controlled_hierarchy_transforms(
            Some(&binding), frame, 1., &[],
        ).unwrap();
        assert_eq!(&*pose.hierarchy_transforms, reference.as_slice());
        let skin = samples.skin(&pose.model, Some(&binding), frame).unwrap();
        assert!(matches!(skin, AdmittedSkin::Raw(_)));
        assert_eq!(skin.palette().as_slice(), crate::assets::W3DModel::render_skin_palette(&reference));
        if frame == 2.5 {
            retained = Some(skin.palette().clone());
        } else if frame == 2. {
            assert!(Arc::ptr_eq(skin.palette(), retained.as_ref().unwrap()));
        }
    }
    assert_eq!(samples.pages.len(), 2);
    for _ in 0..61 {
        samples.begin_collection();
    }
    assert!(samples.pages.is_empty());
    assert!(samples.skin(&pose.model, Some(&binding), 2.).is_none());
    pose.controls.push((1, Mat4::from_translation(Vec3::Y)));
    samples.sample(pose).unwrap();
    assert!(samples.skin(&pose.model, Some(&binding), 2.).is_none());
}
