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

