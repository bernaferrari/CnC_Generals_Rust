use super::*;
use glam::{Mat4, Vec3};

// HTreeClass::Anim_Update(HRawAnimClass*) selects a single integer pose.
// Compare the actual compacted headers and resident matrices to the direct
// draw palette. Atomic compaction does not guarantee submission order.
#[test]
#[ignore = "requires a native GPU adapter"]
fn raw_skin_crowd_matches_direct_poses_after_growth_and_reuse() {
    let gpu = tests::test_gpu().expect("native GPU required for raw pose readback");
    let device = gpu.wgpu_device();
    let clip = RawSkinClip::new(
        (0..8)
            .map(|frame| {
                Arc::new(
                    (0..3)
                        .map(|bone| {
                            Mat4::from_translation(Vec3::new(frame as f32, bone as f32, 1.))
                        })
                        .collect(),
                )
            })
            .collect(),
    )
    .unwrap();
    let mut system = GpuIndirectDrawSystem::new();
    // A nonzero batch base distinguishes absolute addresses from shader offsets.
    const BASE: usize = 4;
    for (count, shift) in [(16, 0), (1024, 0), (1024, 3), (1024, 3)] {
        let mut plan = system.begin_plan([0., 0., 512., 512.]);
        plan.clips.push(clip.clone());
        plan.clip_matrices = clip.len();
        plan.header_matrices = BASE + 2 * count;
        plan.args.push(DrawIndexedIndirectArgs {
            index_count: 3,
            instance_count: 0,
            first_index: 0,
            base_vertex: 0,
            first_instance: 0,
        });
        let phases = [-0.5, 0., 0.5, 0.51, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7., 7.49];
        let sample = |id: usize| clip.sample(phases[(id + shift) % phases.len()]).unwrap();
        for id in 0..count {
            let mut world = Mat4::from_translation(Vec3::X * id as f32);
            let mut normal = Mat4::IDENTITY;
            normal.w_axis.y = 2.;
            let flags = sample(id).pack_sample(&mut world, &mut normal, clip.len());
            plan.pack(GpuInstanceInput {
                world: world.to_cols_array_2d(),
                normal_and_anim: normal.to_cols_array_2d(),
                local_sphere: [0.; 4],
                batch_meta: [0, BASE as u32, flags | 3, 0],
            });
        }
        plan.finish_packing();
        let mut encoder = device.create_command_encoder(&Default::default());
        system.record_cull_pass(&gpu, &mut encoder, &plan, &Mat4::IDENTITY, 0.5, None);
        system.finish_plan(&mut plan);
        let visible = system.visible_buffer().unwrap();
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("raw clip and compacted crowd headers"),
            size: visible.size() + 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(visible, 0, &readback, 0, visible.size());
        encoder.copy_buffer_to_buffer(
            system.indirect_buffer().unwrap(),
            4,
            &readback,
            visible.size(),
            4,
        );
        gpu.queue().submit([encoder.finish()]);
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| tx.send(result).unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range().unwrap();
        let (bytes, instances) = data.split_at(visible.size() as usize);
        assert_eq!(
            u32::from_ne_bytes(instances.try_into().unwrap()) as usize,
            count
        );
        let matrices: &[[f32; 16]] = bytemuck::cast_slice(bytes);
        let mut seen = vec![false; count];
        for header in matrices[BASE..plan.header_matrices].chunks_exact(2) {
            let id = header[0][12] as usize;
            assert!(!std::mem::replace(&mut seen[id], true));
            assert_eq!(
                header[0],
                Mat4::from_translation(Vec3::new(id as f32, 1., 0.)).to_cols_array()
            );
            let address = BASE + header[1][15] as usize;
            for (bone, expected) in sample(id).palette().iter().enumerate() {
                assert_eq!(
                    matrices[address + bone],
                    expected.to_cols_array(),
                    "actor {id} bone {bone}"
                );
            }
        }
    }
}
