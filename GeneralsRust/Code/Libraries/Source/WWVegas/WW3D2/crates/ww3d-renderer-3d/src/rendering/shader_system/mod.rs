pub mod shader;

pub use shader::*;

pub(crate) const OPAQUE_MESH_SOURCE: &str = concat!(
    include_str!("mesh_common.wgsl"),
    include_str!("opaque.wgsl"),
    include_str!("material_layers.wgsl"),
    include_str!("highlight_rolloff.wgsl"),
    include_str!("surface_lighting.wgsl"),
);

pub(crate) const ALPHA_MESH_SOURCE: &str = concat!(
    include_str!("mesh_common.wgsl"),
    include_str!("alpha.wgsl"),
    include_str!("material_layers.wgsl"),
    include_str!("highlight_rolloff.wgsl"),
    include_str!("surface_lighting.wgsl"),
);

pub(crate) const SKINNED_MESH_SOURCE: &str = concat!(
    include_str!("mesh_common.wgsl"),
    include_str!("skinned.wgsl"),
    include_str!("material_layers.wgsl"),
    include_str!("highlight_rolloff.wgsl"),
    include_str!("surface_lighting.wgsl"),
);

pub(crate) const ADDITIVE_MESH_SOURCE: &str =
    concat!(include_str!("mesh_common.wgsl"), include_str!("additive.wgsl"));

pub(crate) const DECAL_MESH_SOURCE: &str =
    concat!(include_str!("mesh_common.wgsl"), include_str!("decal.wgsl"));

#[cfg(test)]
mod highlight_rolloff_tests {
    fn validate(source: &str) {
        let module = naga::front::wgsl::parse_str(source).expect("mesh shader parses");
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .expect("mesh shader validates");
    }

    #[test]
    fn mesh_shaders_with_highlight_rolloff_validate() {
        for source in [super::OPAQUE_MESH_SOURCE, super::ALPHA_MESH_SOURCE, super::SKINNED_MESH_SOURCE,
            super::ADDITIVE_MESH_SOURCE, super::DECAL_MESH_SOURCE] {
            validate(source);
        }
    }

    #[test]
    fn highlight_rolloff_runs_only_on_the_enhanced_surface_path() {
        // Classic meshes never take the `enhanced` branch, so they keep the
        // original per-channel clip at the 8-bit target.
        let lighting = include_str!("surface_lighting.wgsl");
        let call = lighting.find("highlight_rolloff(").expect("rolloff is applied");
        assert_eq!(lighting.matches("highlight_rolloff(").count(), 1);
        let guard = lighting[..call].rfind("if ").unwrap();
        assert!(lighting[guard..call].starts_with("if enhanced {"));
        assert!(lighting.contains("let enhanced = enhanced_surface();"));
    }

    /// Evaluate the shipped WGSL curve on the GPU for each input colour.
    fn evaluate(curve: &str, inputs: &[[f32; 4]]) -> Vec<[f32; 4]> {
        use wgpu::util::DeviceExt;
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let source = concat!(
            include_str!("highlight_rolloff.wgsl"),
            "@group(0) @binding(0) var<storage, read_write> data: array<vec4f>;\n",
            "@compute @workgroup_size(1) fn main(@builtin(global_invocation_id) id: vec3u) {\n",
            "    data[id.x] = vec4f(CURVE(data[id.x].rgb), 1.0);\n}\n",
        ).replace("CURVE", curve);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None, source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None, layout: None, module: &module, entry_point: Some("main"),
            compilation_options: Default::default(), cache: None,
        });
        let bytes: &[u8] = bytemuck::cast_slice(inputs);
        let data = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None, contents: bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: None, size: bytes.len() as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None, layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: data.as_entire_binding() }],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(inputs.len() as u32, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&data, 0, &readback, 0, bytes.len() as u64);
        queue.submit([encoder.finish()]);
        readback.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let out = bytemuck::cast_slice(&readback.slice(..).get_mapped_range().unwrap()).to_vec();
        readback.unmap();
        out
    }

    #[test]
    #[ignore = "requires a native WGPU device"]
    fn fire_light_keeps_its_hue_and_ordinary_colours_pass_unchanged() {
        let inputs = [
            [0.2, 0.5, 0.8, 1.],   // below the knee
            [0.88, 0.4, 0.1, 1.],  // exactly at the knee
            [1.5, 0.9, 0.3, 1.],   // fire light on bright paint
            [1.0, 1.0, 1.0, 1.],   // sunlit white
            [3.0, 1.2, 0.4, 1.],   // explosion flash
        ];
        let out = evaluate("highlight_rolloff", &inputs);
        for i in 0..2 {
            assert_eq!(out[i][..3], inputs[i][..3], "untouched below the knee");
        }
        for output in out.iter().skip(2) {
            let peak = output[0].max(output[1]).max(output[2]);
            assert!(peak <= 1.0 && peak > 0.88, "soft shoulder within range: {output:?}");
        }
        // Per-channel clipping would give (1, 0.9, 0.3): yellow. Keep it orange.
        let [r, g, b, _] = out[2];
        assert!(g / r < 0.75 && b / r < 0.26, "fire stays orange: {:?}", out[2]);
        assert!(g / r > 0.6, "but bleaches a little toward hot: {:?}", out[2]);
        // Sunlit white remains neutral and only slightly below full scale.
        assert!(out[3][0] == out[3][1] && out[3][1] == out[3][2] && out[3][0] > 0.95);
        // Brighter light never makes the result darker.
        assert!(out[4][0] >= out[2][0]);
    }

    #[test]
    #[ignore = "requires a native WGPU device"]
    fn overlapping_local_lights_keep_their_hue_without_washing_out_paint() {
        let inputs = [
            [0.0, 0.0, 0.0, 1.0],
            [0.2, 0.65, 0.1, 1.0],
            [1.0, 0.5, 0.125, 1.0],
            [4.0, 2.0, 0.5, 1.0],
            [32.0, 16.0, 4.0, 1.0],
        ];
        let out = evaluate("local_light_rolloff", &inputs);
        assert_eq!(&out[..2], &inputs[..2]);
        let mut peak = 0.65;
        for [r, g, b, _] in out.into_iter().skip(2) {
            assert!(r > peak && r < 1.65);
            assert!((g / r - 0.5).abs() < 1e-5);
            assert!((b / r - 0.125).abs() < 1e-5);
            peak = r;
        }
    }
}
