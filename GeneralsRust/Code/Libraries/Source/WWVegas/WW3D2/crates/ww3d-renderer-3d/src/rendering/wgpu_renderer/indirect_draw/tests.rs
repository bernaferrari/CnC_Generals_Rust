use super::*;
use std::f32::consts::FRAC_PI_3;

fn try_create_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::default(),
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .ok()?;
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
}

fn readback_pod<T: Pod>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &wgpu::Buffer,
    count: usize,
) -> Vec<T> {
    let byte_len = (count * size_of::<T>()) as u64;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("IndirectDraw Test Readback"),
        size: byte_len,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, byte_len);
    queue.submit([encoder.finish()]);

    let slice = staging.slice(..);
    slice.map_async(wgpu::MapMode::Read, |res| res.expect("map_async failed"));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll failed");
    let data = slice.get_mapped_range().expect("get_mapped_range failed");
    let out: Vec<T> = bytemuck::cast_slice(&data).to_vec();
    drop(data);
    staging.unmap();
    out
}

fn assert_naga_struct_layout(
    module: &naga::Module,
    name: &str,
    expected_span: u32,
    expected_offsets: &[(&str, u32)],
) {
    let (_, ty) = module
        .types
        .iter()
        .find(|(_, ty)| ty.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("WGSL struct `{name}` not found"));
    let naga::TypeInner::Struct { members, span } = &ty.inner else {
        panic!("`{name}` is not a struct");
    };
    assert_eq!(*span, expected_span, "{name} byte span mismatch");
    assert_eq!(members.len(), expected_offsets.len(), "{name} member count mismatch");
    for (member, (exp_name, exp_offset)) in members.iter().zip(expected_offsets.iter()) {
        assert_eq!(member.name.as_deref(), Some(*exp_name), "{name} member name mismatch");
        assert_eq!(member.offset, *exp_offset, "{name}.{exp_name} offset mismatch");
    }
}

fn assert_visible_sets_match(
    prototypes: &[GpuMeshPrototype],
    gpu_args: &[DrawIndexedIndirectArgs],
    gpu_visible: &[u32],
    cpu: &CpuCullResult,
    check_duplicates: bool,
) {
    assert_eq!(gpu_args, cpu.indirect_args.as_slice(), "GPU indirect args must match CPU reference");
    for (proto_id, proto) in prototypes.iter().enumerate() {
        let count = gpu_args[proto_id].instance_count as usize;
        let base = proto.instance_base as usize;
        let mut gpu_set = gpu_visible[base..base + count].to_vec();
        let mut cpu_set = cpu.visible_instance_indices[base..base + count].to_vec();
        gpu_set.sort_unstable();
        cpu_set.sort_unstable();
        if check_duplicates {
            let before_dedup = gpu_set.len();
            gpu_set.dedup();
            assert_eq!(gpu_set.len(), before_dedup, "bucket {proto_id} emitted duplicate instance IDs");
        }
        assert_eq!(gpu_set, cpu_set, "bucket {proto_id} visible set mismatch");
    }
}

fn lcg_next(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *state
}

fn lcg_f32(state: &mut u64, min: f32, max: f32) -> f32 {
    let unit = ((lcg_next(state) >> 40) as f32) / ((1u32 << 24) as f32);
    min + unit * (max - min)
}

fn make_test_scene(
    proto_count: usize,
    instance_count: usize,
) -> (CullUniforms, Vec<GpuMeshPrototype>, Vec<GpuObjectInstance>) {
    let cam_pos = Vec3::new(0.0, 25.0, 60.0);
    let view = glam::camera::rh::view::look_at_mat4(cam_pos, Vec3::ZERO, Vec3::Y);
    let proj = glam::camera::rh::proj::directx::perspective(FRAC_PI_3, 16.0 / 9.0, 2.0, 220.0);
    let vp = proj * view;

    let mut prototypes = Vec::with_capacity(proto_count);
    let mut instance_base = 0u32;
    for p in 0..proto_count {
        let max_instances = (instance_count as u32) + 32;
        let flags = if p == proto_count - 1 { PROTO_FLAG_HIDDEN } else { 0 };
        prototypes.push(GpuMeshPrototype::new(
            (p as u32 + 1) * 36,
            (p as u32) * 128,
            (p as i32) * 16 - 8,
            [0.0, 1.0, 0.0],
            2.5,
            max_instances,
            instance_base,
            flags,
        ));
        instance_base += max_instances;
    }

    let mut seed = 0x5EED_C0DE_1234_5678u64;
    let mut instances = Vec::with_capacity(instance_count);
    for i in 0..instance_count {
        let proto_id = (i % proto_count) as u32;
        let pos = Vec3::new(
            lcg_f32(&mut seed, -140.0, 140.0),
            lcg_f32(&mut seed, -20.0, 40.0),
            lcg_f32(&mut seed, -200.0, 90.0),
        );
        let scale = lcg_f32(&mut seed, 0.5, 3.0);
        let yaw = lcg_f32(&mut seed, -std::f32::consts::PI, std::f32::consts::PI);
        let team = ((i % 4) as u32) << 16;
        let team_flags = team | if (i % 7) != 0 { VISIBLE_BIT } else { 0 };
        instances.push(GpuObjectInstance::from_transform(
            pos,
            Quat::from_rotation_y(yaw),
            scale,
            &prototypes[proto_id as usize],
            proto_id,
            team_flags,
            [i as u32, proto_id],
        ));
    }

    let uniforms = CullUniforms::from_view_proj(
        &vp,
        cam_pos,
        Some(160.0),
        instances.len() as u32,
        prototypes.len() as u32,
    );
    (uniforms, prototypes, instances)
}

#[test]
fn wgsl_parses_validates_and_matches_rust_struct_layouts() {
    let module = naga::front::wgsl::parse_str(GPU_CULL_SHADER_SOURCE)
        .expect("gpu_cull.wgsl must parse");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .expect("gpu_cull.wgsl must validate");

    assert_naga_struct_layout(
        &module,
        "DrawIndexedIndirectArgs",
        size_of::<DrawIndexedIndirectArgs>() as u32,
        &[
            ("index_count", offset_of!(DrawIndexedIndirectArgs, index_count) as u32),
            ("instance_count", offset_of!(DrawIndexedIndirectArgs, instance_count) as u32),
            ("first_index", offset_of!(DrawIndexedIndirectArgs, first_index) as u32),
            ("base_vertex", offset_of!(DrawIndexedIndirectArgs, base_vertex) as u32),
            ("first_instance", offset_of!(DrawIndexedIndirectArgs, first_instance) as u32),
        ],
    );

    assert_naga_struct_layout(
        &module,
        "GpuMeshPrototype",
        size_of::<GpuMeshPrototype>() as u32,
        &[
            ("index_count", offset_of!(GpuMeshPrototype, index_count) as u32),
            ("first_index", offset_of!(GpuMeshPrototype, first_index) as u32),
            ("base_vertex", offset_of!(GpuMeshPrototype, base_vertex) as u32),
            ("bounding_radius", offset_of!(GpuMeshPrototype, bounding_radius) as u32),
            ("local_center", offset_of!(GpuMeshPrototype, local_center) as u32),
            ("max_instances", offset_of!(GpuMeshPrototype, max_instances) as u32),
            ("instance_base", offset_of!(GpuMeshPrototype, instance_base) as u32),
            ("flags", offset_of!(GpuMeshPrototype, flags) as u32),
            ("_pad0", offset_of!(GpuMeshPrototype, _pad) as u32),
            ("_pad1", (offset_of!(GpuMeshPrototype, _pad) + 4) as u32),
        ],
    );

    assert_naga_struct_layout(
        &module,
        "GpuObjectInstance",
        size_of::<GpuObjectInstance>() as u32,
        &[
            ("position_scale", offset_of!(GpuObjectInstance, position_scale) as u32),
            ("rot_quat", offset_of!(GpuObjectInstance, rot_quat) as u32),
            ("bounds_center_radius", offset_of!(GpuObjectInstance, bounds_center_radius) as u32),
            ("team_flags", offset_of!(GpuObjectInstance, team_flags) as u32),
            ("prototype_id", offset_of!(GpuObjectInstance, prototype_id) as u32),
            ("custom_data", offset_of!(GpuObjectInstance, custom_data) as u32),
        ],
    );

    assert_naga_struct_layout(
        &module,
        "CullUniforms",
        size_of::<CullUniforms>() as u32,
        &[
            ("planes", offset_of!(CullUniforms, planes) as u32),
            ("camera_pos_and_max_dist", offset_of!(CullUniforms, camera_pos_and_max_dist) as u32),
            ("object_count", offset_of!(CullUniforms, object_count) as u32),
            ("prototype_count", offset_of!(CullUniforms, prototype_count) as u32),
            ("enable_distance_cull", offset_of!(CullUniforms, enable_distance_cull) as u32),
            ("pad", offset_of!(CullUniforms, pad) as u32),
        ],
    );
}

#[test]
fn frustum_and_sphere_culling_edge_cases() {
    let cam_pos = Vec3::ZERO;
    let view = glam::camera::rh::view::look_at_mat4(cam_pos, Vec3::new(0.0, 0.0, -1.0), Vec3::Y);
    let proj =
        glam::camera::rh::proj::directx::perspective(std::f32::consts::FRAC_PI_2, 1.0, 10.0, 100.0);
    let vp = proj * view;

    let proto = GpuMeshPrototype::new(36, 0, 0, [0.0; 3], 1.0, 16, 0, 0);
    let make_inst = |center: [f32; 3], radius: f32, flags: u32, proto_id: u32| {
        GpuObjectInstance::with_bounds(
            [center[0], center[1], center[2], 1.0],
            [0.0, 0.0, 0.0, 1.0],
            [center[0], center[1], center[2], radius],
            flags,
            proto_id,
            [0, 0],
        )
    };

    let instances = vec![
        make_inst([0.0, 0.0, -50.0], 1.0, VISIBLE_BIT, 0),   // 0: centered inside
        make_inst([0.0, 0.0, -9.0], 1.0, VISIBLE_BIT, 0),    // 1: straddling near plane
        make_inst([0.0, 0.0, -8.5], 1.0, VISIBLE_BIT, 0),    // 2: behind near plane
        make_inst([0.0, 0.0, 10.0], 2.0, VISIBLE_BIT, 0),    // 3: behind camera
        make_inst([0.0, 0.0, -100.99], 1.0, VISIBLE_BIT, 0), // 4: straddling far plane
        make_inst([0.0, 0.0, -101.5], 1.0, VISIBLE_BIT, 0),  // 5: past far plane
        make_inst([50.0, 0.0, -50.0], 2.0, VISIBLE_BIT, 0),  // 6: straddling right plane
        make_inst([55.0, 0.0, -50.0], 2.0, VISIBLE_BIT, 0),  // 7: outside right plane
        make_inst([0.0, 0.0, -50.0], 1.0, 0, 0),             // 8: hidden flag
        make_inst([0.0, 0.0, -50.0], 1.0, VISIBLE_BIT, 99),  // 9: invalid prototype_id
        make_inst([0.0, 0.0, -80.0], 5.0, VISIBLE_BIT, 0),   // 10: distance-cull boundary
        make_inst([0.0, 0.0, -50.0], -5.0, VISIBLE_BIT, 0),  // 11: negative radius clamped to 0
    ];

    let uniforms_no_dist = CullUniforms::from_view_proj(&vp, cam_pos, None, instances.len() as u32, 1);
    let res = cull_instances_cpu(&uniforms_no_dist, &[proto], &instances);
    assert_eq!(
        &res.visible_instance_indices[..res.indirect_args[0].instance_count as usize],
        &[0, 1, 4, 6, 10, 11]
    );
    assert_eq!(res.total_visible, 6);

    // Distance cull at 75.0 keeps instance 10 (nearest=75) and drops instance 4 (nearest=99.99).
    let u_keep = CullUniforms::from_view_proj(&vp, cam_pos, Some(75.0), instances.len() as u32, 1);
    let r_keep = cull_instances_cpu(&u_keep, &[proto], &instances);
    assert_eq!(
        &r_keep.visible_instance_indices[..r_keep.indirect_args[0].instance_count as usize],
        &[0, 1, 6, 10, 11]
    );

    let u_cull = CullUniforms::from_view_proj(&vp, cam_pos, Some(74.0), instances.len() as u32, 1);
    let r_cull = cull_instances_cpu(&u_cull, &[proto], &instances);
    assert_eq!(
        &r_cull.visible_instance_indices[..r_cull.indirect_args[0].instance_count as usize],
        &[0, 1, 6, 11]
    );

    let u_neg = CullUniforms::from_view_proj(&vp, cam_pos, Some(-10.0), instances.len() as u32, 1);
    assert_eq!(cull_instances_cpu(&u_neg, &[proto], &instances).total_visible, 0);

    // Bucket overflow clamping: max_instances = 2 caps instance_count cleanly.
    let capped_proto = GpuMeshPrototype::new(36, 0, 0, [0.0; 3], 1.0, 2, 0, 0);
    let r_cap = cull_instances_cpu(&uniforms_no_dist, &[capped_proto], &instances);
    assert_eq!(r_cap.indirect_args[0].instance_count, 2);
    assert_eq!(&r_cap.visible_instance_indices, &[0, 1]);

    // Hidden prototype culls the entire bucket.
    let hidden_proto = GpuMeshPrototype::new(36, 0, 0, [0.0; 3], 1.0, 16, 0, PROTO_FLAG_HIDDEN);
    assert_eq!(cull_instances_cpu(&uniforms_no_dist, &[hidden_proto], &instances).total_visible, 0);

    // Exact half-space boundary: dist == -radius is kept, beyond is culled.
    let exact_planes = [
        [0.0, 0.0, 1.0, 100.0],
        [0.0, 0.0, -1.0, 0.0],
        [1.0, 0.0, 0.0, 100.0],
        [-1.0, 0.0, 0.0, 100.0],
        [0.0, 1.0, 0.0, 100.0],
        [0.0, -1.0, 0.0, 100.0],
    ];
    assert!(sphere_in_frustum(&exact_planes, Vec3::new(0.0, 0.0, -101.0), 1.0));
    assert!(!sphere_in_frustum(&exact_planes, Vec3::new(0.0, 0.0, -101.001), 1.0));
}

#[test]
fn from_frustum_matches_frustum_class_sign_convention() {
    let mut frustum = crate::rendering::frustum::FrustumClass::new();
    frustum.update_from_matrix(&Mat4::from_translation(Vec3::new(-5.0, 0.0, 0.0)));

    let uniforms = CullUniforms::from_frustum(&frustum, Vec3::ZERO, None, 2, 1);
    assert!(sphere_in_frustum(&uniforms.planes, Vec3::X * 5.0, 0.25));
    assert!(!sphere_in_frustum(&uniforms.planes, Vec3::ZERO, 0.25));
    assert!(sphere_in_frustum(&uniforms.planes, Vec3::X * 6.25, 0.25));
    assert!(!sphere_in_frustum(&uniforms.planes, Vec3::X * 6.5, 0.25));
    assert_eq!(normalize_plane([0.0, 0.0, 0.0, 5.0]), [0.0; 4]);
}

#[test]
fn from_transform_updates_world_bounds() {
    let proto = GpuMeshPrototype::new(12, 0, 0, [0.0, 2.0, 0.0], 3.0, 8, 0, 0);
    let rot = Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2);
    let inst = GpuObjectInstance::from_transform(
        Vec3::new(10.0, 0.0, 0.0),
        rot,
        2.0,
        &proto,
        0,
        VISIBLE_BIT,
        [7, 9],
    );
    // Local (0, 2, 0) * 2 = (0, 4, 0), rotated -90° around Z -> (4, 0, 0), + (10, 0, 0) = (14, 0, 0)
    assert!((inst.bounds_center_radius[0] - 14.0).abs() < 1e-4);
    assert!(inst.bounds_center_radius[1].abs() < 1e-4);
    assert!(inst.bounds_center_radius[2].abs() < 1e-4);
    assert!((inst.bounds_center_radius[3] - 6.0).abs() < 1e-4);
    assert_eq!(inst.custom_data, [7, 9]);
}

#[test]
fn dirty_range_tracker_coalesces_and_bounds_minimal_uploads() {
    let mut tracker = DirtyRangeTracker::new();
    assert!(tracker.is_empty());
    assert_eq!(tracker.total_dirty_elements(), 0);

    tracker.mark_range(5..5);
    tracker.mark_range(9..4);
    assert!(tracker.is_empty());

    tracker.mark_range(10..12);
    tracker.mark_range(2..4);
    assert_eq!(tracker.ranges(), &[2..4, 10..12]);

    tracker.mark_range(4..6);
    assert_eq!(tracker.ranges(), &[2..6, 10..12]);

    tracker.mark_range(5..10);
    assert_eq!(tracker.ranges(), &[2..12]);
    assert_eq!(tracker.total_dirty_elements(), 10);
    assert_eq!(
        tracker.coalesced_bytes(size_of::<GpuObjectInstance>()),
        10 * size_of::<GpuObjectInstance>()
    );

    tracker.mark_range(20..25);
    tracker.clamp_to(8);
    assert_eq!(tracker.ranges(), &[2..8]);

    assert_eq!(tracker.take(), vec![2..8]);
    assert!(tracker.is_empty());

    let mut gapped = DirtyRangeTracker::with_merge_gap(2);
    gapped.mark_range(1..3);
    gapped.mark_range(5..7); // gap of 2 -> merges
    gapped.mark_range(10..12); // gap of 3 -> stays separate
    assert_eq!(gapped.ranges(), &[1..7, 10..12]);
}

#[test]
fn gpu_cull_compute_matches_cpu_reference_on_2048_instances() {
    let Some((device, queue)) = try_create_device() else {
        eprintln!("skipping gpu_cull_compute_matches_cpu_reference_on_2048_instances: no wgpu adapter");
        return;
    };

    let (uniforms, prototypes, mut instances) = make_test_scene(8, 2048);
    let cpu = cull_instances_cpu(&uniforms, &prototypes, &instances);
    assert!(cpu.total_visible > 0, "test scene must contain visible instances");
    assert!(cpu.total_visible < instances.len() as u32, "test scene must exercise culling");

    let mut system = IndirectDrawSystem::with_capacity(&device, 8, 2048, false);
    system.upload_prototypes(&device, &queue, &prototypes);
    system.upload_instances(&device, &queue, &instances);
    system.update_uniforms(&queue, &uniforms);

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    system.dispatch_cull(&mut encoder, prototypes.len() as u32, instances.len() as u32);
    queue.submit([encoder.finish()]);

    let visible_len = required_visible_index_capacity(&prototypes);
    let gpu_args: Vec<DrawIndexedIndirectArgs> =
        readback_pod(&device, &queue, system.indirect_args_buffer(), prototypes.len());
    let gpu_visible: Vec<u32> =
        readback_pod(&device, &queue, system.visible_instance_indices_buffer(), visible_len);
    assert_eq!(gpu_args[7].instance_count, 0, "hidden prototype bucket must remain empty");
    assert_visible_sets_match(&prototypes, &gpu_args, &gpu_visible, &cpu, true);

    // Frame 2: dirty-range update resets counts (no accumulation) and preserves untouched instances.
    let reallocs_before = system.stats().buffer_reallocations;
    for inst in &mut instances[100..132] {
        inst.team_flags &= !VISIBLE_BIT;
    }
    system.update_instance_range(&device, &queue, 100, &instances[100..132]);
    let cpu2 = cull_instances_cpu(&uniforms, &prototypes, &instances);

    let mut encoder2 = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    system.dispatch_cull(&mut encoder2, prototypes.len() as u32, instances.len() as u32);
    queue.submit([encoder2.finish()]);

    let gpu_args2: Vec<DrawIndexedIndirectArgs> =
        readback_pod(&device, &queue, system.indirect_args_buffer(), prototypes.len());
    let gpu_visible2: Vec<u32> =
        readback_pod(&device, &queue, system.visible_instance_indices_buffer(), visible_len);
    assert_visible_sets_match(&prototypes, &gpu_args2, &gpu_visible2, &cpu2, false);
    assert_eq!(system.stats().buffer_reallocations, reallocs_before);

    // Frame 3: object_count == 0 zeroes instance_count while preserving indirect metadata.
    let mut uniforms_empty = uniforms;
    uniforms_empty.object_count = 0;
    system.update_uniforms(&queue, &uniforms_empty);
    let mut encoder3 = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    system.dispatch_cull(&mut encoder3, prototypes.len() as u32, 0);
    queue.submit([encoder3.finish()]);

    let gpu_args3: Vec<DrawIndexedIndirectArgs> =
        readback_pod(&device, &queue, system.indirect_args_buffer(), prototypes.len());
    for (proto_id, args) in gpu_args3.iter().enumerate() {
        assert_eq!(*args, prototypes[proto_id].initial_indirect_args());
    }
}

#[test]
fn dirty_range_grow_preserves_existing_gpu_instances() {
    let Some((device, queue)) = try_create_device() else {
        eprintln!("skipping dirty_range_grow_preserves_existing_gpu_instances: no wgpu adapter");
        return;
    };

    let make_batch = |range: Range<u32>| -> Vec<GpuObjectInstance> {
        range
            .map(|i| {
                GpuObjectInstance::with_bounds(
                    [i as f32, 0.0, -20.0, 1.0],
                    [0.0, 0.0, 0.0, 1.0],
                    [i as f32, 0.0, -20.0, 1.0],
                    VISIBLE_BIT,
                    0,
                    [i, 0],
                )
            })
            .collect()
    };

    let proto = GpuMeshPrototype::new(24, 0, 0, [0.0; 3], 1.0, 64, 0, 0);
    let mut system = IndirectDrawSystem::with_capacity(&device, 4, 4, false);
    system.upload_prototypes(&device, &queue, &[proto]);
    system.upload_instances(&device, &queue, &make_batch(0..4));
    system.update_instance_range(&device, &queue, 4, &make_batch(4..8));
    assert!(system.instance_capacity() >= 8);
    assert_eq!(system.instance_count(), 8);

    let readback: Vec<GpuObjectInstance> =
        readback_pod(&device, &queue, system.input_instances_buffer(), 8);
    for (i, inst) in readback.iter().enumerate() {
        assert_eq!(inst.custom_data, [i as u32, 0], "instance {i} corrupted across grow");
    }
}

#[test]
fn steady_state_zero_buffer_reallocations() {
    let Some((device, queue)) = try_create_device() else {
        eprintln!("skipping steady_state_zero_buffer_reallocations: no wgpu adapter");
        return;
    };

    let (uniforms, prototypes, mut instances) = make_test_scene(8, 512);
    let mut system = IndirectDrawSystem::with_capacity(&device, 8, 512, false);
    let mut tracker = DirtyRangeTracker::new();

    system.upload_prototypes(&device, &queue, &prototypes);
    system.upload_instances(&device, &queue, &instances);
    system.update_uniforms(&queue, &uniforms);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    system.dispatch_cull(&mut enc, prototypes.len() as u32, instances.len() as u32);
    queue.submit([enc.finish()]);

    let baseline_reallocs = system.stats().buffer_reallocations;
    // `make_test_scene` reserves `max_instances = 512 + 32` per bucket (8 * 544 = 4352),
    // so warm-up grows `visible_instance_indices` once (from 512 -> 4352).
    assert_eq!(baseline_reallocs, 1);

    for frame in 0..8usize {
        let idx = (frame * 17) % instances.len();
        instances[idx].position_scale[0] += 0.5;
        instances[idx].bounds_center_radius[0] += 0.5;
        tracker.mark_index(idx);

        let report = system.flush_dirty_instances(&device, &queue, &instances, &mut tracker);
        assert_eq!(report.ranges_uploaded, 1);
        assert_eq!(report.elements_uploaded, 1);
        assert_eq!(report.bytes_uploaded, size_of::<GpuObjectInstance>());

        system.update_uniforms(&queue, &uniforms);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        system.dispatch_cull(&mut encoder, prototypes.len() as u32, instances.len() as u32);
        queue.submit([encoder.finish()]);
    }

    assert_eq!(
        system.stats().buffer_reallocations,
        baseline_reallocs,
        "steady-state frames must incur zero buffer reallocations"
    );
}
