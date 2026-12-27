use super::*;

#[test]
fn fallback_shadow_rotates_with_actor_and_tracks_altitude() {
    let slope = Vec2::new(0.5, 0.);
    let GroundEffect::Cast {
        along,
        across,
        shift,
    } = cast_footprint(std::f32::consts::FRAC_PI_2, 8., 4., 10., slope)
    else {
        panic!("expected projected fallback")
    };
    assert!(along.x.abs() < 0.001);
    assert!(along.dot(across).abs() < 0.001);
    assert_eq!(shift, Vec2::new(6., 0.));
}

#[test]
fn ground_effects_share_one_indexed_quad_layout() {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for effect in [GroundEffect::Shadow, GroundEffect::Radius] {
        SelectionRenderer::append_ground_circle(
            &mut vertices,
            &mut indices,
            &GroundCircle {
                effect,
                position: Vec3::new(10.0, 8.0, 14.0),
                radius: 5.0,
                color: [0.0, 0.0, 0.0, 0.4],
            },
        );
    }
    let line = [1., 2., 3., 1., 1., 1., 1., 9., 4., 3., 1., 1., 1., 1.];
    SelectionRenderer::append_order_line_segments(&mut vertices, &mut indices, &line);
    assert_eq!(vertices.len(), 12 * GROUND_FLOATS);
    assert_eq!(indices.len(), 18);
    for (i, vertex) in vertices.chunks_exact(GROUND_FLOATS).enumerate() {
        assert_eq!(vertex[9], (i / 4) as f32);
        assert_eq!(vertex[8].abs(), 1.0);
        if i < 8 {
            assert_eq!(vertex[0], 10.0 + 5.0 * vertex[7]);
            assert_eq!(vertex[2], 14.0 + 5.0 * vertex[8]);
        } else {
            assert_eq!(vertex[1], if i < 10 { 2.7 } else { 4.7 });
        }
    }
    for (i, quad) in indices.chunks_exact(6).enumerate() {
        assert!(quad.iter().all(|&index| index as usize / 4 == i));
    }
}

#[test]
fn gpu_resources_reuse_one_device_and_rebuild_for_another() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("headless GPU adapter");
    let make_device = || {
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("headless GPU device");
        (Arc::new(device), Arc::new(queue))
    };

    let (device_a, queue_a) = make_device();
    let mut cache = SelectionRendererCache::default();
    assert_eq!(cache.creation_count(), 0);
    let first = cache.get_or_create(Arc::clone(&device_a), Arc::clone(&queue_a));
    for _ in 0..100 {
        let reused = cache.get_or_create(Arc::clone(&device_a), Arc::clone(&queue_a));
        assert!(Arc::ptr_eq(&first, &reused));
    }
    assert_eq!(cache.creation_count(), 1);
    assert!(cache.build_time() > Duration::ZERO);

    let (device_b, queue_b) = make_device();
    let second = cache.get_or_create(Arc::clone(&device_b), Arc::clone(&queue_b));
    assert!(!Arc::ptr_eq(&first, &second));
    assert!(Arc::ptr_eq(&second.device, &device_b));
    assert_eq!(cache.creation_count(), 2);
    // The queued callback's old Arc still retains its original resources.
    assert!(Arc::ptr_eq(&first.device, &device_a));
    eprintln!(
        "selection renderer: 2 GPU resource builds in {:?}",
        cache.build_time()
    );
}
