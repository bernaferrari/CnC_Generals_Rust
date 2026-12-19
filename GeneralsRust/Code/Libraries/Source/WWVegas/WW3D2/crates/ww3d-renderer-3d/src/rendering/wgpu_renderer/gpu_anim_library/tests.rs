use super::*;
use std::sync::Arc;

fn test_device_queue() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("gpu-anim-library-test"),
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .ok()?;
    Some((device, queue))
}

fn max_mat4_diff(a: Mat4, b: Mat4) -> f32 {
    a.to_cols_array()
        .into_iter()
        .zip(b.to_cols_array())
        .map(|(x, y)| (x - y).abs())
        .fold(0.0f32, f32::max)
}

fn readback_mat4s(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &wgpu::Buffer,
    count: usize,
    label: &str,
) -> Vec<Mat4> {
    let byte_len = (count * std::mem::size_of::<Mat4>()) as u64;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: byte_len,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, byte_len);
    queue.submit([encoder.finish()]);
    map_readback_mat4s(device, &staging)
}

fn map_readback_mat4s(device: &wgpu::Device, staging: &wgpu::Buffer) -> Vec<Mat4> {
    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll gpu anim readback");
    rx.recv().expect("recv").expect("map ok");
    let raw = slice.get_mapped_range().expect("mapped range");
    let out: Vec<Mat4> = bytemuck::cast_slice(&raw).to_vec();
    drop(raw);
    staging.unmap();
    out
}

fn build_soldier_clip(
    parents: &[i32],
    frame_count: u32,
    angle_scale: f32,
    offset: Vec3,
) -> Vec<GpuBonePose> {
    let bone_count = parents.len();
    let mut poses = Vec::with_capacity(frame_count as usize * bone_count);
    for f in 0..frame_count {
        let t = f as f32 / frame_count.max(1) as f32;
        for b in 0..bone_count {
            let phase = (t * std::f32::consts::TAU) + b as f32 * 0.35;
            let tr = if b == 0 {
                offset + Vec3::new(0.0, 0.0, phase.sin() * 0.1)
            } else {
                Vec3::new(0.25 + b as f32 * 0.05, 0.0, 0.4)
            };
            let rot = Quat::from_rotation_z(phase.sin() * angle_scale)
                * Quat::from_rotation_x(phase.cos() * angle_scale * 0.5);
            poses.push(GpuBonePose::from_trs(tr, rot, 1.0));
        }
    }
    poses
}

#[test]
fn gpu_skin_sample_shader_validates_with_naga() {
    let src = include_str!("../../shader_system/gpu_skin_sample.wgsl");
    let module = naga::front::wgsl::parse_str(src).expect("gpu_skin_sample.wgsl parses");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .expect("gpu_skin_sample.wgsl validates");
}

#[test]
fn struct_layouts_and_packed_team_recoil_roundtrip() {
    assert_eq!(std::mem::size_of::<DispatchUniforms>(), 32);
    assert_eq!(std::mem::size_of::<GpuClipHeader>(), 32);
    assert_eq!(std::mem::size_of::<GpuBonePose>(), 32);
    assert_eq!(std::mem::size_of::<AnimInstanceParams>(), 128);
    assert_eq!(std::mem::offset_of!(AnimInstanceParams, aim_yaw_pitch), 104);

    let packed = pack_team_and_reaction(0x1234, 0.5, 7);
    assert_eq!(unpack_team_id(packed), 0x1234);
    assert!((unpack_recoil(packed) - 0.5).abs() <= 1.0 / 255.0);
    assert_eq!(unpack_reaction(packed), 7);
    assert_eq!(unpack_recoil(pack_team_and_reaction(0, -1.0, 0)), 0.0);
    assert_eq!(unpack_recoil(pack_team_and_reaction(0, 9.0, 0)), 1.0);
}

#[test]
fn clip_and_parent_registration_deduplicate_by_content() {
    let parents = [-1, 0, 1, 2];
    let poses_a = build_soldier_clip(&parents, 6, 0.4, Vec3::ZERO);
    let poses_b = build_soldier_clip(&parents, 6, 0.9, Vec3::new(0.1, 0.0, 0.0));

    let mut lib = GpuAnimLibrary::new();
    let desc_a = AnimClipDesc {
        parents: &parents,
        poses: &poses_a,
        bone_count: 4,
        frame_count: 6,
        fps: 30.0,
        loop_mode: LOOP_MODE_LOOP,
        aim_bone_index: 2,
        recoil_bone_index: 3,
    };
    let id_a1 = lib.register_clip(&desc_a).expect("register clip A");
    let id_a2 = lib
        .register_clip(&desc_a)
        .expect("register duplicate clip A");
    let id_b = lib
        .register_clip(&AnimClipDesc {
            poses: &poses_b,
            ..desc_a
        })
        .expect("register clip B with shared skeleton");

    assert_eq!(id_a1, id_a2);
    assert_ne!(id_a1, id_b);
    assert_eq!(lib.clip_count(), 2);
    assert_eq!(lib.pose_count(), poses_a.len() + poses_b.len());
    // Skeleton parent table uploaded only once across both clips.
    assert_eq!(lib.parent_count(), parents.len());
    assert_eq!(
        lib.clip_headers()[id_a1 as usize].parent_offset,
        lib.clip_headers()[id_b as usize].parent_offset
    );
}

#[test]
fn phase_math_handles_clamp_loop_and_ping_pong() {
    let clamped_end = resolve_frame_sample(4, 30.0, LOOP_MODE_CLAMP, 10.0, 1.0);
    assert_eq!(
        clamped_end,
        FrameSample {
            frame0: 3,
            frame1: 3,
            alpha: 0.0
        }
    );
    let clamped_neg = resolve_frame_sample(4, 30.0, LOOP_MODE_CLAMP, -5.0, 1.0);
    assert_eq!(
        clamped_neg,
        FrameSample {
            frame0: 0,
            frame1: 1,
            alpha: 0.0
        }
    );

    // At frame 3.5 of a 4-frame loop, blend wraps smoothly from frame 3 to frame 0.
    let looped = resolve_frame_sample(4, 1.0, LOOP_MODE_LOOP, 3.5, 1.0);
    assert_eq!(looped.frame0, 3);
    assert_eq!(looped.frame1, 0);
    assert!((looped.alpha - 0.5).abs() < 1e-6);

    let looped_neg = resolve_frame_sample(4, 1.0, LOOP_MODE_LOOP, -0.25, 1.0);
    assert_eq!(looped_neg.frame0, 3);
    assert_eq!(looped_neg.frame1, 0);
    assert!((looped_neg.alpha - 0.75).abs() < 1e-6);

    // 4-frame ping-pong period is 6.0: frame 4.5 reflects back to 1.5.
    let pong = resolve_frame_sample(4, 1.0, LOOP_MODE_PING_PONG, 4.5, 1.0);
    assert_eq!(pong.frame0, 1);
    assert_eq!(pong.frame1, 2);
    assert!((pong.alpha - 0.5).abs() < 1e-6);
}

#[test]
fn cpu_cross_fade_aim_and_recoil_behave_as_specified() {
    let parents = [-1, 0, 1];
    let pose_a = vec![
        GpuBonePose::from_trs(Vec3::ZERO, Quat::IDENTITY, 1.0),
        GpuBonePose::from_trs(Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY, 1.0),
        GpuBonePose::from_trs(Vec3::new(2.0, 0.0, 0.0), Quat::IDENTITY, 1.0),
    ];
    let pose_b = vec![
        GpuBonePose::from_trs(Vec3::ZERO, Quat::IDENTITY, 1.0),
        GpuBonePose::from_trs(Vec3::new(3.0, 0.0, 0.0), Quat::from_rotation_z(1.0), 1.0),
        GpuBonePose::from_trs(Vec3::new(2.0, 0.0, 0.0), Quat::IDENTITY, 1.0),
    ];
    let mut lib = GpuAnimLibrary::new();
    let clip_a = lib
        .register_clip(&AnimClipDesc {
            parents: &parents,
            poses: &pose_a,
            bone_count: 3,
            frame_count: 1,
            fps: 30.0,
            loop_mode: LOOP_MODE_CLAMP,
            aim_bone_index: 1,
            recoil_bone_index: 2,
        })
        .expect("clip A");
    let clip_b = lib
        .register_clip(&AnimClipDesc {
            parents: &parents,
            poses: &pose_b,
            bone_count: 3,
            frame_count: 1,
            fps: 30.0,
            loop_mode: LOOP_MODE_CLAMP,
            aim_bone_index: NO_INDEX,
            recoil_bone_index: NO_INDEX,
        })
        .expect("clip B");

    let blended = lib.sample_instance_cpu(
        &AnimInstanceParams {
            clip_id: clip_a,
            blend_clip_id: clip_b,
            blend_weight: 0.5,
            ..Default::default()
        },
        true,
        0,
        3,
    );
    assert!((blended[1].w_axis.x - 2.0).abs() < 1e-5);

    let posed = lib.sample_instance_cpu(
        &AnimInstanceParams {
            clip_id: clip_a,
            aim_yaw_pitch: [std::f32::consts::FRAC_PI_2, 0.0],
            team_and_reaction: pack_team_and_reaction(1, 1.0, 2),
            ..Default::default()
        },
        true,
        0,
        3,
    );
    // Bone 1 rotated +90 deg around Z -> local +X child offset points along +Y,
    // and full recoil shifts bone 2 along its local -X by RECOIL_MAX_TRANSLATION.
    assert!((posed[2].w_axis.x - 1.0).abs() < 1e-4);
    assert!((posed[2].w_axis.y - (2.0 - RECOIL_MAX_TRANSLATION)).abs() < 1e-4);
}

#[test]
fn gpu_compute_matches_cpu_for_1024_instances_and_reuses_buffers() {
    let Some((device, queue)) = test_device_queue() else {
        return;
    };

    const BONES: usize = 8;
    const FRAMES: u32 = 12;
    const INSTANCES: usize = 1024;
    let parents = [-1, 0, 1, 2, 1, 4, 0, 6];
    let poses_walk = build_soldier_clip(&parents, FRAMES, 0.6, Vec3::ZERO);
    let poses_aim = build_soldier_clip(&parents, FRAMES, 1.1, Vec3::new(0.05, -0.02, 0.1));

    let mut lib = GpuAnimLibrary::new();
    let walk_id = lib
        .register_clip(&AnimClipDesc {
            parents: &parents,
            poses: &poses_walk,
            bone_count: BONES as u32,
            frame_count: FRAMES,
            fps: 30.0,
            loop_mode: LOOP_MODE_LOOP,
            aim_bone_index: 2,
            recoil_bone_index: 3,
        })
        .expect("register walk");
    let aim_id = lib
        .register_clip(&AnimClipDesc {
            parents: &parents,
            poses: &poses_aim,
            bone_count: BONES as u32,
            frame_count: FRAMES,
            fps: 24.0,
            loop_mode: LOOP_MODE_PING_PONG,
            aim_bone_index: 2,
            recoil_bone_index: 3,
        })
        .expect("register aim");

    let header_slots = (INSTANCES * 2) as u32;
    let total_output_bones = header_slots + (INSTANCES * BONES) as u32;
    let instances: Vec<AnimInstanceParams> = (0..INSTANCES)
        .map(|i| {
            let f = i as f32;
            let world = Mat4::from_scale_rotation_translation(
                Vec3::new(1.0 + (i % 3) as f32 * 0.25, 1.0, 0.9),
                Quat::from_rotation_z(f * 0.07),
                Vec3::new(f * 0.5, (f * 0.13).sin() * 4.0, 0.0),
            );
            let has_blend = i % 3 == 0;
            AnimInstanceParams {
                world: world.to_cols_array_2d(),
                normal_row_opacity: [0.0, 0.0, 0.0, 0.4 + (i % 7) as f32 * 0.1],
                clip_id: if i % 2 == 0 { walk_id } else { aim_id },
                phase: f * 0.031,
                speed: 0.75 + (i % 5) as f32 * 0.2,
                blend_clip_id: if has_blend { aim_id } else { NO_INDEX },
                blend_weight: if has_blend { (i % 10) as f32 * 0.1 } else { 0.0 },
                team_and_reaction: pack_team_and_reaction(
                    (i % 8) as u16,
                    (i % 11) as f32 * 0.1,
                    (i % 4) as u8,
                ),
                aim_yaw_pitch: [(f * 0.05).sin() * 0.6, (f * 0.09).cos() * 0.3],
                bone_output_offset: header_slots + (i * BONES) as u32,
                blend_phase: f * 0.017,
                blend_speed: 1.25,
                flags: if i % 4 == 0 {
                    ANIM_FLAG_INDEPENDENT_BLEND_TIME
                } else {
                    0
                },
            }
        })
        .collect();

    // First dispatch allocates grow-only buffers; snapshot before second dispatch overwrites them.
    let mut encoder1 = device.create_command_encoder(&Default::default());
    let out1 = lib
        .dispatch(&device, &queue, &mut encoder1, &instances, total_output_bones, true)
        .expect("dispatch 1")
        .expect("output 1");
    let byte_len = total_output_bones as u64 * std::mem::size_of::<Mat4>() as u64;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("gpu-anim-readback"),
        size: byte_len,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder1.copy_buffer_to_buffer(&out1.bones_buffer, 0, &readback, 0, byte_len);
    queue.submit([encoder1.finish()]);

    let reallocs_after_first = lib.buffer_reallocations();
    let gen_after_first = out1.buffer_generation;

    // Second steady-state dispatch with the same capacity must perform 0 reallocations.
    let mut encoder2 = device.create_command_encoder(&Default::default());
    let out2 = lib
        .dispatch(&device, &queue, &mut encoder2, &instances, total_output_bones, true)
        .expect("dispatch 2")
        .expect("output 2");
    queue.submit([encoder2.finish()]);
    assert_eq!(lib.buffer_reallocations(), reallocs_after_first);
    assert_eq!(out2.buffer_generation, gen_after_first);
    assert!(Arc::ptr_eq(&out1.bones_buffer, &out2.bones_buffer));

    let gpu_mats = map_readback_mat4s(&device, &readback);
    assert_eq!(gpu_mats.len(), total_output_bones as usize);

    let mut worst_diff = 0.0f32;
    for (i, inst) in instances.iter().enumerate() {
        let expected_header = GpuAnimLibrary::instance_header_cpu(inst, 0);
        worst_diff = worst_diff.max(max_mat4_diff(gpu_mats[i * 2], expected_header[0]));
        worst_diff = worst_diff.max(max_mat4_diff(gpu_mats[i * 2 + 1], expected_header[1]));

        let expected_bones = lib.sample_instance_cpu(inst, true, 0, total_output_bones);
        let base = inst.bone_output_offset as usize;
        for (b, expected) in expected_bones.iter().enumerate().take(BONES) {
            let d = max_mat4_diff(gpu_mats[base + b], *expected);
            assert!(
                d < 1e-3,
                "instance {i} bone {b} mismatch: max diff {d}\nGPU: {:?}\nCPU: {:?}",
                gpu_mats[base + b],
                expected
            );
            worst_diff = worst_diff.max(d);
        }
    }
    assert!(worst_diff < 1e-3, "worst diff across 1024 instances: {worst_diff}");

    // Also verify headerless world-space root multiplication matches CPU.
    let world_inst = AnimInstanceParams {
        bone_output_offset: 0,
        flags: ANIM_FLAG_APPLY_WORLD,
        ..instances[7]
    };
    let mut encoder3 = device.create_command_encoder(&Default::default());
    let out3 = lib
        .dispatch(&device, &queue, &mut encoder3, &[world_inst], BONES as u32, false)
        .expect("dispatch 3")
        .expect("output 3");
    queue.submit([encoder3.finish()]);
    assert_eq!(lib.buffer_reallocations(), reallocs_after_first);

    let gpu_world_mats =
        readback_mat4s(&device, &queue, &out3.bones_buffer, BONES, "gpu-anim-world-readback");
    let expected_world = lib.sample_instance_cpu(&world_inst, false, 0, BONES as u32);
    for (b, expected) in expected_world.iter().enumerate().take(BONES) {
        let d = max_mat4_diff(gpu_world_mats[b], *expected);
        assert!(d < 1e-3, "world-space bone {b} diff {d}");
    }
}
