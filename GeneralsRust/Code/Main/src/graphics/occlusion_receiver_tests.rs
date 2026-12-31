use super::*;
use glam::Mat4;
use std::time::Duration;
use ww3d_core::w3d_format::{W3dTriangleStruct, W3dVectorStruct};
use ww3d_renderer_3d::rendering::{camera_system::CameraClass, mesh_system::MeshModelClass};

fn mesh(name: &str, positions: &[[f32; 3]], faces: &[[u32; 3]]) -> Arc<MeshClass> {
    let mut model = MeshModelClass::new(name);
    model.vertices = positions
        .iter()
        .map(|&[x, y, z]| W3dVectorStruct { x, y, z })
        .collect();
    model.triangles = faces
        .iter()
        .map(|&vindex| W3dTriangleStruct {
            vindex,
            attributes: 0,
            normal: W3dVectorStruct {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            distance: 0.0,
        })
        .collect();
    model.vertex_count = positions.len() as u32;
    model.index_count = (faces.len() * 3) as u32;
    let mut mesh = MeshClass::new();
    mesh.model = Some(Arc::new(model));
    Arc::new(mesh)
}

#[test]
#[ignore = "requires a native GPU device"]
fn native_building_marker_tints_only_the_occluded_unit_mesh() {
    const SIZE: u32 = 64;
    const ROW: u32 = SIZE * 4;
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: SIZE,
        height: SIZE,
        ..Default::default()
    })
    .expect("headless WGPU");
    let (device, color, depth) = {
        let engine = engine.lock();
        (
            engine.device(),
            engine.color_format(),
            engine.depth_format().unwrap(),
        )
    };
    let gpu = Arc::new(OcclusionOverlayPipeline::new(
        Arc::clone(&device),
        color,
        depth,
    ));
    let mut color_bindings = OcclusionColorBindGroupCache::default();
    let mut renderer = WgpuMainRenderer::from_engine(engine, Default::default()).unwrap();
    let primitive = [[0, 1, 2], [0, 2, 3]];
    let terrain_back = mesh(
        "terrain behind unit",
        &[
            [-1., -1., 0.88],
            [0., -1., 0.88],
            [0., 1., 0.88],
            [-1., 1., 0.88],
        ],
        &primitive,
    );
    let terrain_near = mesh(
        "terrain in front of unit",
        &[
            [0., -1., 0.40],
            [1., -1., 0.40],
            [1., 1., 0.40],
            [0., 1., 0.40],
        ],
        &primitive,
    );
    let building = mesh(
        "command center wall",
        &[
            [-0.8, -0.7, 0.20],
            [0., -0.7, 0.20],
            [0., 0.7, 0.20],
            [-0.8, 0.7, 0.20],
        ],
        &primitive,
    );
    let unit = mesh(
        "dozer silhouette",
        &[
            [-0.66, -0.55, 0.70],
            [0.65, -0.55, 0.70],
            [-0.02, 0.55, 0.70],
        ],
        &[[0, 1, 2]],
    );

    // Left half is visible against the ground. Right half is behind terrain.
    let selected = mesh(
        "selected vehicle",
        &[
            [-0.5, 0.75, 0.5],
            [0.5, 0.75, 0.5],
            [0.5, 0.9375, 0.5],
            [-0.5, 0.9375, 0.5],
        ],
        &primitive,
    );
    let mut paint = |markers: bool, outline: Option<Edge>, compact: bool, bounded: bool| {
        renderer.begin_frame().unwrap();
        let handle = renderer.renderer_handle();
        {
            let mut renderer = handle.lock().unwrap();
            let mut camera = CameraClass::new();
            camera.set_view_matrix(Mat4::IDENTITY);
            camera.set_projection_matrix(Mat4::IDENTITY);
            if compact {
                camera.set_viewport(glam::Vec2::ZERO, glam::Vec2::new(1., 0.5));
            }
            renderer.set_camera(camera);
            for mesh in [&terrain_back, &terrain_near, &building, &unit, &selected] {
                renderer.queue_mesh(Arc::clone(mesh)).unwrap();
            }
        }
        let viewport = (Vec2::ZERO, Vec2::new(1., if compact { 0.5 } else { 1. }));
        if markers {
            let mut overlay = OcclusionFrame {
                roles: Arc::new([
                    (ObjectId(1), Role::Building),
                    (ObjectId(2), Role::Unit { marker: Some(0), edge: None }),
                ].into_iter().collect()),
                buildings: Vec::new(),
                hover: EdgeGroup::default(),
                selection: EdgeGroup::default(),
                selection_color: Edge::Selected.color(),
                units: vec![Unit {
                    id: ObjectId(2),
                    distance: 1.0,
                    coverage: Coverage::EMPTY,
                    color: [0., 0., 1., 0.5],
                    meshes: Vec::new(),
                }],
                gpu: Arc::clone(&gpu),
            };
            for (id, mesh) in [(1, &building), (2, &unit)] {
                let mut lo = Vec3::splat(f32::INFINITY);
                let mut hi = Vec3::splat(f32::NEG_INFINITY);
                for v in &mesh.model.as_ref().unwrap().vertices {
                    let position = Vec3::new(v.x, v.y, v.z);
                    lo = lo.min(position);
                    hi = hi.max(position);
                }
                let role = OcclusionRole(overlay.roles[&ObjectId(id)]);
                overlay.push(role, Arc::clone(mesh), Mat4::IDENTITY,
                    bounded.then_some(((lo + hi) * 0.5, (hi - lo) * 0.5)));
            }
            overlay.enqueue(&mut renderer, &mut color_bindings, viewport);
        } else {
            // Accepted unit meshes without a building, then a building without
            // accepted unit meshes, must both fail before binding allocation.
            for (buildings, units) in [
                (
                    Vec::new(),
                    vec![Unit {
                        id: ObjectId(2),
                        distance: 1.0,
                        coverage: Coverage::FULL,
                        color: [0., 0., 1., 0.5],
                        meshes: vec![Arc::clone(&unit)],
                    }],
                ),
                (
                    vec![(Arc::clone(&building), Coverage::FULL)],
                    vec![Unit {
                        id: ObjectId(2),
                        distance: 1.0,
                        coverage: Coverage::FULL,
                        color: [0., 0., 1., 0.5],
                        meshes: Vec::new(),
                    }],
                ),
            ] {
                OcclusionFrame {
                    roles: Default::default(),
                    buildings,
                    hover: EdgeGroup::default(),
                    selection: EdgeGroup::default(),
                    selection_color: Edge::Selected.color(),
                    units,
                    gpu: Arc::clone(&gpu),
                }
                .enqueue(&mut renderer, &mut color_bindings, viewport);
            }
        }

        if let Some(edge) = outline {
            let mut edge_group = EdgeGroup::default();
            edge_group.coverage = Coverage::project(
                Mat4::IDENTITY,
                (Vec3::new(0., 0.84375, 0.5), Vec3::new(0.5, 0.09375, 0.)),
                &[],
            );
            if !bounded {
                edge_group.coverage = Coverage::FULL;
            }
            edge_group.meshes.push(Arc::clone(&selected));
            OcclusionFrame {
                roles: Default::default(),
                buildings: Vec::new(),
                units: Vec::new(),
                hover: if edge == Edge::Hover {
                    std::mem::take(&mut edge_group)
                } else {
                    EdgeGroup::default()
                },
                selection: edge_group,
                selection_color: Edge::Selected.color(),
                gpu: Arc::clone(&gpu),
            }
            .enqueue(&mut renderer, &mut color_bindings, viewport);
        }

        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("behind-building witness"),
            size: u64::from(ROW * SIZE),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        renderer
            .end_frame_with_post_render(Some(&mut |frame| {
                let (texture, encoder) = frame.color_texture_and_encoder();
                encoder.copy_texture_to_buffer(
                    texture.as_image_copy(),
                    wgpu::TexelCopyBufferInfo {
                        buffer: &readback,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(ROW),
                            rows_per_image: Some(SIZE),
                        },
                    },
                    wgpu::Extent3d {
                        width: SIZE,
                        height: SIZE,
                        depth_or_array_layers: 1,
                    },
                );
                Ok(())
            }))
            .unwrap();
        let slice = readback.slice(..);
        let (sent, received) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            sent.send(result).unwrap()
        });
        device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(10)),
            })
            .unwrap();
        received
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
            .unwrap();
        let pixels = slice.get_mapped_range().unwrap().to_vec();
        readback.unmap();
        (pixels, color_bindings.creation_count())
    };
    let (baseline, creations_after_baseline) = paint(false, None, false, true);
    assert_eq!(
        creations_after_baseline, 0,
        "empty marker frames allocate no color bindings"
    );
    let (marked, creations_after_first_marked_frame) = paint(true, None, false, true);
    assert_eq!(creations_after_first_marked_frame, 1);
    let (marked_again, creations_after_second_marked_frame) = paint(true, None, false, true);
    assert_eq!(
        creations_after_second_marked_frame, 1,
        "same typed player color reuses its cached uniform binding"
    );
    assert_eq!(
        marked, marked_again,
        "cached binding preserves exact pixels"
    );
    let (outlined, _) = paint(true, Some(Edge::Selected), false, true);
    let (full, _) = paint(true, Some(Edge::Selected), false, false);
    assert_eq!(
        outlined, full,
        "bounded stencil must match whole-attachment resolve"
    );
    let (hovered, _) = paint(true, Some(Edge::Hover), false, true);
    let (deselected, _) = paint(true, None, false, true);
    assert_eq!(marked, deselected, "deselecting clears the stroke");
    // A HUD reduces the tactical viewport. At half height the top
    // rectangle occupies rows 1..4 and its left edge must follow it.
    let (compact, _) = paint(false, None, true, true);
    let (compact_edge, _) = paint(false, Some(Edge::Selected), true, true);
    let (full, _) = paint(false, Some(Edge::Selected), true, false);
    assert_eq!(
        compact_edge, full,
        "tactical viewport must retain all edge pixels"
    );
    for index in 0..=MAX_CACHED_OCCLUSION_COLORS {
        color_bindings.get_or_create(
            &gpu.device,
            &gpu.color_layout,
            [index as f32 / 32.0, 0.25, 0.75, OCCLUDED_COLOR_ALPHA],
        );
    }
    assert_eq!(
        color_bindings.entry_count(),
        MAX_CACHED_OCCLUSION_COLORS,
        "color bindings remain bounded under changing typed colors"
    );
    let at = |pixels: &[u8], x: usize, y: usize| -> [u8; 4] {
        let offset = y * ROW as usize + x * 4;
        pixels[offset..offset + 4].try_into().unwrap()
    };
    assert_ne!(at(&compact_edge, 15, 2), at(&compact, 15, 2));
    assert_eq!(at(&compact_edge, 15, 6), at(&compact, 15, 6));
    let contrast = |pixels: &[u8]| {
        let base = at(&marked, 15, 5);
        let edge = at(pixels, 15, 5);
        (0..3).map(|i| edge[i].abs_diff(base[i])).max().unwrap()
    };
    assert!(contrast(&hovered) > 0 && contrast(&hovered) < contrast(&outlined));
    assert_eq!(at(&hovered, 16, 5), at(&marked, 16, 5));
    assert_ne!(at(&outlined, 15, 5), at(&marked, 15, 5), "outer edge");
    for (x, y) in [(14, 5), (16, 5), (22, 5), (48, 5), (21, 39)] {
        assert_eq!(
            at(&outlined, x, y), at(&marked, x, y),
            "stroke must spare interiors, distant pixels, terrain and building tint at {x},{y}"
        );
    }
    assert_ne!(
        at(&baseline, 21, 39),
        at(&marked, 21, 39),
        "a real unit fragment behind the building must tint the wall"
    );
    assert_eq!(
        at(&baseline, 37, 39),
        at(&marked, 37, 39),
        "even where terrain is in front of the unit, it cannot receive its behind-building tint"
    );
    assert_eq!(
        at(&baseline, 14, 20),
        at(&marked, 14, 20),
        "pixels on a building outside the actual unit silhouette stay unchanged"
    );
}

#[test]
fn depth_tiles_reject_walls_behind_the_unit_but_keep_intersecting_poses() {
    let projection = Mat4::perspective_rh(1., 1., 0.5, 1000.);
    let at = |distance: f32, x: f32| Coverage::project(
        projection * Mat4::from_translation(Vec3::new(x, 0., -distance)),
        (Vec3::ZERO, Vec3::splat(1.)), &[],
    );
    let mut walls = DepthMask::default();
    let far_wall = at(90., 0.);
    walls.add(far_wall);
    walls.add(at(10., 4.));
    assert!(!walls.intersects(at(20., 0.)));
    assert!(walls.intersects(at(89., 0.)));
    assert!(walls.intersects(at(120., 0.)));
    let mut targets = DepthMask::default();
    targets.add(at(20., 0.).reversed_depth());
    assert!(!targets.intersects(far_wall.reversed_depth()));
    assert!(targets.intersects(at(10., 0.).reversed_depth()));
    assert!(targets.intersects(Coverage::FULL));
}

#[test]
fn scissor_accounts_for_offset_viewports_and_edge_padding() {
    let viewport = (Vec2::new(0.25, 0.125), Vec2::new(0.75, 0.625));
    let point = Vec3::new(0.25, 0.5, 0.5);
    let area = Coverage {
        min: point,
        max: point,
    };
    assert_eq!(
        area.scissor(viewport, (320, 240), 4.),
        Some([176, 56, 8, 8])
    );
    assert_eq!(
        Coverage::FULL.scissor(viewport, (320, 240), 1.),
        Some([0, 0, 320, 240])
    );
    assert_eq!(Coverage::EMPTY.scissor(viewport, (320, 240), 4.), None);
}

#[test]
fn retained_occlusion_reuses_membership_but_refreshes_camera_hover_and_publication() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("MarkerUnit");
    template.set_health(80.);
    template.add_kind_of(KindOf::Infantry);
    template.add_kind_of(KindOf::Score);
    logic.definitions.templates.insert("MarkerUnit".into(), template);
    let id = logic.create_object("MarkerUnit", Team::USA, Vec3::X * 3.).unwrap();
    let mut published = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let row = published.objects.iter_mut().find(|o| o.id == id).unwrap();
    row.vision.safe_occlusion_frame = 0;
    row.vision.fow_visibility = crate::fow_rendering::ObjectVisibility::VISIBLE;
    row.visual.team_color = [1., 0.5, 0., 1.];
    let position = row.position;
    let frame = Arc::new(published);
    let hover = Some(id.0);
    let mut cache = None;
    let roster = roster_for_draw(&mut cache, &frame, Some(0.5), true, hover);
    assert!(roster.active);
    let original = Arc::clone(&roster.roles);
    assert_eq!(original[&id], Role::Unit { marker: Some(0), edge: Some(Edge::Hover) });
    let mut units = roster.units(position);
    assert_eq!(units[0].distance, 0.);
    assert_eq!(units[0].color, [0.5, 0.25, 0., 0.5]);
    units[0].coverage = Coverage::FULL;
    units[0].meshes.push(Arc::new(MeshClass::new()));

    logic.set_fixture_object_position(id, position + Vec3::Z * 100.);
    let retained = roster_for_draw(&mut cache, &frame, Some(0.5), true, hover);
    assert!(Arc::ptr_eq(&original, &retained.roles));
    let moved = retained.units(position + Vec3::X * 5.);
    assert_eq!(moved[0].distance, 25.);
    assert_eq!(moved[0].coverage.min, Coverage::EMPTY.min);
    assert!(moved[0].meshes.is_empty());

    let off = roster_for_draw(&mut cache, &frame, Some(0.5), true, None);
    assert!(!off.active, "no building and no outline");
    assert_eq!(off.roles[&id], Role::Unit { marker: Some(0), edge: None });
    let brighter = roster_for_draw(&mut cache, &frame, Some(1.), true, None);
    assert_eq!(brighter.markers[0].color, [1., 0.5, 0., 0.5]);
    let outline = roster_for_draw(&mut cache, &frame, None, true, hover);
    assert_eq!(outline.roles[&id], Role::Unit { marker: None, edge: Some(Edge::Hover) });
    let no_outline = roster_for_draw(&mut cache, &frame, Some(1.), false, hover);
    assert_eq!(no_outline.roles[&id], Role::Unit { marker: Some(0), edge: None });

    let mut next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(next.frame, frame.frame);
    next.objects.iter_mut().find(|o| o.id == id).unwrap().drawable_hidden = true;
    let hidden = Arc::new(next);
    let refreshed = roster_for_draw(&mut cache, &hidden, Some(1.), false, hover);
    assert!(!refreshed.roles.contains_key(&id));
    assert!(refreshed.markers.is_empty());
    let expired = Arc::downgrade(&hidden);
    drop(hidden);
    assert!(expired.upgrade().is_none(), "the cache must not retain a world");
    let mut destroyed = frame.as_ref().clone();
    destroyed.objects.iter_mut().find(|o| o.id == id).unwrap().destroyed = true;
    let empty = roster_for_draw(&mut cache, &Arc::new(destroyed), Some(0.5), true, hover);
    assert!(!empty.active && empty.roles.is_empty());
    let old_again = roster_for_draw(&mut cache, &frame, Some(0.5), true, hover);
    assert_eq!(old_again.roles, original);
}
