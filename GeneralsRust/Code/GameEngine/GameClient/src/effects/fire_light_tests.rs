//! Enhanced fire and explosion light on smoke and dust: the shipped WGSL
//! validates, the classic sprite path never receives it, and the shared
//! highlight rolloff keeps lit smoke below white without shifting its hue.

use super::particle_renderer::PARTICLE_ALPHA_SHADER;

fn validate(source: &str) -> naga::Module {
    let module = naga::front::wgsl::parse_str(source).expect("particle alpha shader parses");
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("particle alpha shader validates");
    module
}

fn body<'a>(source: &'a str, entry: &str) -> &'a str {
    let start = source.find(&format!("fn {entry}(")).unwrap_or_else(|| panic!("{entry} exists"));
    let rest = &source[start..];
    &rest[..rest[1..].find("\nfn ").or_else(|| rest[1..].find("\n@fragment")).map_or(rest.len(), |i| i + 1)]
}

#[test]
fn lit_smoke_shader_validates() {
    validate(PARTICLE_ALPHA_SHADER);
}

#[test]
fn classic_sprites_receive_no_fire_light_or_rolloff() {
    let classic = body(PARTICLE_ALPHA_SHADER, "fs_main");
    assert!(!classic.contains("incident(") && !classic.contains("light_rolloff("), "{classic}");
}

#[test]
fn enhanced_smoke_rolls_off_fire_light_and_favours_its_underside() {
    for entry in ["fs_plume", "fs_grit", "cloud_lobe"] {
        let shade = body(PARTICLE_ALPHA_SHADER, entry);
        assert!(shade.contains("light_rolloff("), "{entry} rolls its fire light off");
        let underside = if entry == "fs_grit" {
            "underside_light(2. * dot(p, input.sky_dir))"
        } else {
            assert!(shade.contains("suspended(input,"));
            assert!(body(PARTICLE_ALPHA_SHADER, "suspended").contains("underside_light(height)"));
            ".underside"
        };
        assert!(shade.contains(underside), "{entry} lights its underside");
    }
}

/// Evaluate the shipped `light_rolloff` on the GPU for a few colours.
fn rolloff_on_gpu(pairs: &[([f32; 3], [f32; 3])]) -> Vec<[f32; 3]> {
    use wgpu::util::DeviceExt;
    let source = concat!(
        include_str!("../shaders/light_rolloff.wgsl"),
        "@group(0) @binding(0) var<storage, read_write> data: array<vec4f>;\n",
        "@compute @workgroup_size(1) fn main(@builtin(global_invocation_id) id: vec3u) {\n",
        "    let i = id.x * 2u;\n",
        "    data[i] = vec4f(light_rolloff(data[i].xyz, data[i + 1u].xyz), 1.);\n",
        "}\n",
    );
    validate_compute(source);
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let input: Vec<[f32; 4]> = pairs.iter()
        .flat_map(|(unlit, lit)| [[unlit[0], unlit[1], unlit[2], 0.], [lit[0], lit[1], lit[2], 0.]])
        .collect();
    let storage = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None, contents: bytemuck::cast_slice(&input),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None, size: storage.size(),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None, source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None, layout: None, module: &module, entry_point: Some("main"),
        compilation_options: Default::default(), cache: None,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None, layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: storage.as_entire_binding() }],
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(pairs.len() as u32, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&storage, 0, &readback, 0, storage.size());
    queue.submit([encoder.finish()]);
    readback.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let mapped = readback.slice(..).get_mapped_range().unwrap();
    let out: Vec<[f32; 4]> = bytemuck::cast_slice(&mapped).to_vec();
    out.chunks_exact(2).map(|pair| [pair[0][0], pair[0][1], pair[0][2]]).collect()
}

fn validate_compute(source: &str) {
    let module = naga::front::wgsl::parse_str(source).expect("rolloff probe parses");
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("rolloff probe validates");
}

#[test]
fn rolloff_probe_validates() {
    validate_compute(concat!(
        include_str!("../shaders/light_rolloff.wgsl"),
        "@compute @workgroup_size(1) fn main() { _ = light_rolloff(vec3f(0.5), vec3f(2.)); }\n",
    ));
}

#[test]
#[ignore = "requires a native WGPU adapter"]
fn fire_light_warms_without_clipping_and_unlit_colour_is_exact() {
    let grey = [0.45, 0.43, 0.40];
    let pale = [0.95, 0.93, 0.90];
    let orange = |k: f32| [grey[0] + 1.0 * k, grey[1] + 0.45 * k, grey[2] + 0.12 * k];
    let out = rolloff_on_gpu(&[
        (grey, grey), (pale, pale), (grey, orange(0.3)), (grey, orange(1.5)), (grey, orange(8.)),
    ]);
    // No light: exact, including colours brighter than the knee.
    assert_eq!(out[0], grey);
    assert_eq!(out[1], pale);
    // A gentle light below the knee passes unchanged.
    let gentle = orange(0.3);
    assert!(out[2].iter().zip(gentle).all(|(a, b)| (a - b).abs() < 1e-6));
    let mut last = 0.;
    for c in &out[3..] {
        assert!(c[0] <= 1. && c[0] >= last && c[1] < 0.8, "monotone, never white: {c:?}");
        assert!(c[0] - c[2] > 0.25, "stays warm instead of bleaching: {c:?}");
        last = c[0];
    }
}
