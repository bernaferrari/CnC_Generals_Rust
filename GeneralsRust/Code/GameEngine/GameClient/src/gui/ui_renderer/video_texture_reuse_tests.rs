use super::*;
use wgpu::{TextureDescriptor, TextureDimension, TextureUsages, TextureViewDescriptor};

fn test_device_and_queue() -> Option<(Arc<Device>, Arc<Queue>)> {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        ..Default::default()
    }))
    .ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("ui-video-texture-reuse-test"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::downlevel_defaults(),
        memory_hints: wgpu::MemoryHints::default(),
        trace: wgpu::Trace::Off,
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
    }))
    .ok()?;
    Some((Arc::new(device), Arc::new(queue)))
}

#[test]
fn construction_label_snaps_to_native_pixels_on_retained_and_projected_frames() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = test_device_and_queue() else {
        return;
    };
    let mut ui = UIRenderer::new(device, queue, TextureFormat::Bgra8Unorm).unwrap();
    ui.set_screen_size(2560, 1440);
    ui.draw_construction_label(Vec2::new(2151., 710.), "Building: 42%");
    ui.finish_client_presentation();
    for (scale, projected) in [(1.0_f32, false), (2., true), (1.5, true), (2., false)] {
        ui.begin_presentation_overlay_frame();
        if projected {
            ui.begin_window_projection();
            ui.project_windows(|_| panic!("world-space label projected as a window"));
        }
        ui.prepare_construction_labels(((2560. * scale) as u32, (1440. * scale) as u32));
        let buffers = &ui.frame_buffers;
        assert_eq!(buffers.queued_draws.len(), 2);
        assert!(
            buffers
                .queued_draws
                .iter()
                .all(|draw| draw.texture.is_some())
        );
        for v in &buffers.queued_vertices {
            for coordinate in &v.position[..2] {
                let pixel = coordinate * scale;
                assert!((pixel - pixel.round()).abs() < 0.001);
            }
        }
        for axis in 0..2 {
            let start = buffers.queued_vertices[0];
            let end = buffers.queued_vertices[2];
            let texels =
                (end.tex_coord[axis] - start.tex_coord[axis]) * text_atlas::PAGE_SIZE as f32;
            let pixels = (end.position[axis] - start.position[axis]) * scale;
            assert!(
                (pixels - texels).abs() < 0.001,
                "each label texel must map to one display pixel"
            );
        }
        let left = buffers.queued_vertices[0].position[0];
        let right = buffers.queued_vertices[2].position[0];
        assert!(((left + right) * 0.5 - 2151.).abs() < 4.);
        assert!((40.0..160.0).contains(&(right - left)));
        ui.end_frame();
    }
    assert_eq!(
        ui.text_cache_stats().1,
        3,
        "reuse glyphs at matching densities"
    );
}

#[test]
fn client_presentation_survives_render_only_frames_without_replaying_windows() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = test_device_and_queue() else {
        return;
    };
    let mut ui = UIRenderer::new(device, queue, TextureFormat::Bgra8Unorm).unwrap();
    ui.draw_text_simple("Building: 42%", Vec2::new(140., 90.), 12., [1.; 4])
        .unwrap();
    let label = ui.frame_buffers.queued_vertices.clone();
    assert!(!label.is_empty());
    ui.finish_client_presentation();
    for _ in 0..5 {
        ui.begin_presentation_overlay_frame();
        assert_eq!(ui.queued_draw_command_count(), 1);
        assert_eq!(
            ui.frame_buffers.queued_vertices[0].position,
            label[0].position
        );
        assert_eq!(
            ui.frame_buffers.queued_vertices[0].tex_coord,
            label[0].tex_coord
        );
        ui.begin_window_projection();
        ui.draw_rect(UIRect::new(0., 0., 20., 20.), [1.; 4], 0.);
        ui.project_windows(|_| true);
        assert_eq!(ui.queued_draw_command_count(), 1);
        ui.end_frame();
    }
    ui.finish_client_presentation();
    ui.begin_presentation_overlay_frame();
    assert_eq!(ui.queued_draw_command_count(), 0);
    ui.end_frame();

    for backend in [Some(8), None, Some(8), Some(9)] {
        ui.draw_rect(UIRect::new(0., 0., 20., 20.), [1.; 4], 0.);
        ui.finish_client_presentation();
        ui.set_screen_hud_projection(backend);
        ui.begin_presentation_overlay_frame();
        assert_eq!(
            ui.queued_draw_command_count(),
            0,
            "stale HUD after switch to {backend:?}"
        );
        ui.end_frame();
    }
}

#[test]
fn cinematic_layers_project_after_hud_in_display_order_with_authored_font() {
    use crate::core::game_client::NativeDisplayOverlay;
    use crate::display::display_fx::{CopyrightOverlay, DisplayFxState};

    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = test_device_and_queue() else {
        return;
    };
    let mut ui = UIRenderer::new(device, queue, TextureFormat::Bgra8Unorm).unwrap();
    ui.set_screen_size(800, 600);
    ui.begin_overlay_frame();
    ui.begin_window_projection();
    assert!(ui.mark_projected_control(31));
    let mut fx = DisplayFxState::default();
    fx.store_movie_frame(2, 2, vec![255; 16]);
    fx.set_copyright_overlay(Some(CopyrightOverlay {
        text: "Copyright".into(),
        width: 64.,
        height: 12.,
        font_size: 12.,
    }));
    fx.set_letterbox_enabled(true);
    NativeDisplayOverlay {
        fx: &mut fx,
        fade: 0.5,
        caption: Some(("Location", Some("Times New Roman - Size:16 [Bold]"))),
    }
    .draw(&mut ui, true);

    let mut sequence = Vec::new();
    ui.project_windows(|output| {
        match output {
            WindowOutput::Image(..) => panic!("unexpected image"),
            WindowOutput::Control(31) => sequence.push("hud"),
            WindowOutput::Control(id) => panic!("unexpected control {id}"),
            WindowOutput::Paint(draw) => {
                if let Some((w, h, bytes)) = draw.video {
                    assert_eq!((w, h, bytes.len()), (2, 2, 16));
                    sequence.push("movie");
                } else if let Some((layout, family, bold)) = draw.text {
                    if layout.text == "Copyright" {
                        sequence.push("copyright");
                    } else {
                        assert_eq!(layout.text, "Location");
                        assert_eq!((family, bold), ("Times New Roman", true));
                        assert_eq!((layout.bounds.width, layout.bounds.y), (780., 540.));
                        assert!(layout.word_wrap);
                        sequence.push("caption");
                    }
                } else {
                    assert_eq!(
                        draw.vertices[draw.indices[0] as usize].color,
                        [0., 0., 0., 0.5]
                    );
                    sequence.push("bar");
                }
            }
        }
        true
    });
    assert_eq!(
        sequence,
        ["hud", "movie", "copyright", "bar", "bar", "caption"]
    );
    assert_eq!(ui.queued_draw_command_count(), 0);
}

#[test]
fn screen_hud_keeps_clipped_text_and_cursor_across_repaints_until_update_or_world_change() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = test_device_and_queue() else {
        return;
    };
    let mut ui = UIRenderer::new(device, queue, TextureFormat::Bgra8Unorm).unwrap();
    let rect = UIRect::new(10., 20., 60., 30.);
    let paint = |renderer: &mut UIRenderer| {
        renderer
            .draw_text_simple_named_with_scissor(
                "Objective",
                Vec2::ZERO,
                12.,
                [1.; 4],
                "Times New Roman",
                true,
                rect,
            )
            .unwrap();
        renderer.draw_rect(rect, [0.5; 4], 0.);
        renderer
            .draw_text_simple("01:05", Vec2::ZERO, 10., [1.; 4])
            .unwrap();
    };
    ui.set_screen_hud_projection(Some(2));
    ui.draw_rect(rect, [1.; 4], 0.);
    ui.paint_screen_hud(paint);
    ui.draw_rect(rect, [1.; 4], 0.);
    for expected_world_draws in [2, 0] {
        ui.set_screen_hud_projection(Some(2));
        ui.begin_overlay_frame();
        ui.begin_window_projection();
        assert!(ui.mark_projected_control(31));
        let mut sequence = Vec::new();
        ui.project_windows(|output| {
            match output {
                WindowOutput::Paint(draw) => {
                    if let Some((layout, family, bold)) = draw.text {
                        assert_eq!(family, if bold { "Times New Roman" } else { "Arial" });
                        assert_eq!(bold, layout.text == "Objective");
                        assert_eq!(draw.clip, bold.then_some(rect));
                        sequence.push(layout.text.clone());
                    } else {
                        assert_eq!(draw.vertices[draw.indices[0] as usize].color, [0.5; 4]);
                        sequence.push("cursor".into());
                    }
                }
                WindowOutput::Image(..) => panic!("unexpected image"),
                WindowOutput::Control(id) => sequence.push(id.to_string()),
            }
            true
        });
        assert_eq!(sequence, ["Objective", "cursor", "01:05", "31"]);
        assert_eq!(ui.queued_draw_command_count(), expected_world_draws);
        ui.end_frame();
    }
    ui.paint_screen_hud(|_| {});
    ui.begin_window_projection();
    ui.project_windows(|_| panic!("expired HUD still visible"));
    ui.paint_screen_hud(paint);
    ui.set_screen_hud_projection(Some(3));
    ui.begin_window_projection();
    ui.project_windows(|_| panic!("old world HUD still visible"));
    ui.set_screen_hud_projection(None);
    ui.paint_screen_hud(|renderer| renderer.draw_rect(rect, [1.; 4], 0.));
    ui.begin_window_projection();
    ui.project_windows(|_| panic!("classic HUD should stay on WGPU"));
    assert_eq!(ui.queued_draw_command_count(), 1);
    ui.end_frame();
}

#[test]
fn projected_images_keep_clip_rotation_and_only_tessellate_on_rejection() {
    use crate::display::DrawImageMode;
    use crate::display::display_fx::{DisplayDrawFacts, queue_draw_image_mesh_on};

    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = test_device_and_queue() else {
        return;
    };
    let mut ui = UIRenderer::new(device, queue, TextureFormat::Bgra8Unorm).unwrap();
    let texture = ui.create_texture_from_rgba(1, 1, &[255; 4]);
    let display = DisplayDrawFacts {
        clip_region: Some([10., 0., 40., 10.]),
        ..Default::default()
    };
    let paint = |ui: &mut UIRenderer, rotated| {
        assert!(queue_draw_image_mesh_on(
            ui,
            &display,
            texture.clone(),
            0.,
            0.,
            40.,
            20.,
            0.,
            0.,
            1.,
            1.,
            [1., 1., 1., 0.5],
            DrawImageMode::Alpha,
            rotated,
        ));
    };
    ui.begin_overlay_frame();
    ui.begin_window_projection();
    paint(&mut ui, false);
    assert!(ui.mark_projected_control(7));
    paint(&mut ui, true);
    assert!(ui.frame_buffers.queued_vertices.is_empty());
    let mut order = Vec::new();
    ui.project_windows(|output| match output {
        WindowOutput::Image(image, _, None) => {
            assert_eq!(image.rect, UIRect::new(10., 0., 30., 10.));
            assert_eq!(image.color[3], 0.5);
            if image.rotated {
                assert_eq!(image.uv, UIRect::new(0.5, 0.25, 0.5, 0.75));
            } else {
                assert_eq!(image.uv, UIRect::new(0.25, 0., 0.75, 0.5));
            }
            order.push(if image.rotated { 2 } else { 1 });
            !image.rotated
        }
        WindowOutput::Control(id) => {
            order.push(id);
            true
        }
        _ => panic!("unexpected draw"),
    });
    assert_eq!(order, [1, 7, 2]);
    assert_eq!(ui.queued_draw_command_count(), 1);
    assert_eq!(ui.frame_buffers.queued_vertices.len(), 4);
    assert_eq!(ui.frame_buffers.queued_vertices[0].tex_coord, [1., 0.25]);
    assert_eq!(ui.frame_buffers.queued_vertices[2].tex_coord, [0.5, 1.]);
    ui.end_frame();
    ui.begin_overlay_frame();
    paint(&mut ui, true);
    assert_eq!(ui.frame_buffers.queued_vertices.len(), 6);
    ui.end_frame();
}

#[test]
fn projection_keeps_world_annotations_and_only_consumes_accepted_window_draws() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = test_device_and_queue() else {
        return;
    };
    let mut ui = UIRenderer::new(device, queue, TextureFormat::Bgra8Unorm).unwrap();
    ui.begin_overlay_frame();
    let rect = UIRect::new(10., 20., 60., 30.);
    ui.draw_rect(rect, [1.; 4], 0.);
    ui.begin_window_projection();
    ui.draw_rect(rect, [0.5; 4], 0.);
    // Background art precedes LeftHUD, foreground art and labels follow.
    let mut windows = crate::gui::window_manager::WindowManager::new();
    let left = windows.test_create_window(None, 0, 0, 100, 100).unwrap();
    left.borrow_mut().set_radar_draw_callback();
    let command = windows.test_create_window(None, 0, 0, 100, 100).unwrap();
    let above = windows.test_create_window(None, 0, 0, 100, 100).unwrap();
    above
        .borrow_mut()
        .set_status(crate::gui::game_window::WindowStatus::ABOVE);
    left.borrow_mut()
        .set_status(crate::gui::game_window::WindowStatus::BELOW);
    let ids = [
        left.borrow().get_id(),
        command.borrow().get_id(),
        above.borrow().get_id(),
    ];
    let mut button = crate::gui::gadgets::button::PushButton::new(ids[1] as u32, 0, 0, 100, 100);
    button.set_inverse_clock(37, crate::gui::gadgets::Color::RED);
    command
        .borrow_mut()
        .set_widget(crate::gui::game_window::WindowWidget::PushButton(button));
    let clock_armed = || {
        matches!(
            command.borrow().widget(),
            Some(crate::gui::game_window::WindowWidget::PushButton(button))
                if button.clock_request().is_some()
        )
    };
    assert!(clock_armed());
    windows.draw_all(&mut crate::gui::window_draw_context::WindowDrawContext {
        delegated_windows: &ids,
        renderer: Some(&mut ui),
        ..Default::default()
    });
    ui.draw_text_simple_named_with_scissor(
        "Build",
        Vec2::ZERO,
        12.,
        [1.; 4],
        "Generals",
        true,
        rect,
    )
    .unwrap();
    ui.draw_rect(rect, [0.7; 4], 0.);
    assert!(!clock_armed());
    assert!(ui.mark_projected_control(99));
    let mut positions = Vec::new();
    let mut count = 0;
    ui.project_windows(|output| {
        let draw = match output {
            WindowOutput::Image(..) => panic!("unexpected image"),
            WindowOutput::Control(id) => {
                positions.push((count, id));
                return true;
            }
            WindowOutput::Paint(draw) => draw,
        };
        count += 1;
        if count == 2 {
            let (label, family, bold) = draw.text.unwrap();
            assert_eq!(family, "Arial");
            assert_eq!(label.text, "Build");
            assert!(bold);
            assert_eq!(draw.clip, Some(rect));
        }
        count != 3
    });
    assert_eq!(count, 3);
    assert_eq!(positions, [(1, ids[0]), (1, ids[1]), (1, ids[2]), (3, 99)]);
    assert_eq!(ui.queued_draw_command_count(), 2);
    ui.end_frame();
    ui.begin_overlay_frame();
    ui.begin_window_projection();
    ui.project_windows(|_| panic!("prior frame leaked"));
    ui.end_frame();
}

#[test]
fn update_or_create_rgba_reuses_matching_texture_and_reallocates_on_resize() {
    let Some((device, queue)) = test_device_and_queue() else {
        return;
    };
    let default_tex = device.create_texture(&TextureDescriptor {
        label: Some("default"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let default_view = Arc::new(default_tex.create_view(&TextureViewDescriptor::default()));
    let upload = UiTextureUpload {
        device: &device,
        queue: &queue,
        default_texture: &default_view,
    };

    let mut slot: Option<Arc<TextureView>> = None;
    let frame_a = vec![0x22u8; 4 * 4 * 4];
    let frame_b = vec![0x88u8; 4 * 4 * 4];
    let frame_big = vec![0xEEu8; 8 * 4 * 4];

    let first = upload.update_or_create_rgba(&mut slot, 4, 4, &frame_a);
    let second = upload.update_or_create_rgba(&mut slot, 4, 4, &frame_b);
    assert!(
        Arc::ptr_eq(&first, &second),
        "same-size refresh must update the resident GPU texture in place"
    );

    let resized = upload.update_or_create_rgba(&mut slot, 8, 4, &frame_big);
    assert!(
        !Arc::ptr_eq(&second, &resized),
        "size change must allocate a fresh GPU texture with the new extent"
    );
    assert_eq!(resized.texture().size().width, 8);
    assert_eq!(resized.texture().size().height, 4);
}
