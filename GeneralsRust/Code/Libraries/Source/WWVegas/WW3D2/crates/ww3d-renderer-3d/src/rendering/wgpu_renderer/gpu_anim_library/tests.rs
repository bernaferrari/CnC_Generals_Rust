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

