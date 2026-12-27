use super::{
    DRAG_RECT_COLOR, DragSelectRect, MarqueeMode, RMB_SCROLL_ANCHOR_DROP_COLOR,
    RMB_SCROLL_ANCHOR_MAIN_COLOR, RmbScrollAnchorOverlay, drag_rect_screen_vertices,
    rmb_scroll_anchor_screen_vertices,
};
use glam::Vec2;

#[test]
fn drag_marquee_is_a_two_pixel_screen_space_open_rectangle() {
    let vertices = drag_rect_screen_vertices(&DragSelectRect {
        mode: MarqueeMode::Classic,
        start: Vec2::new(100.0, 50.0),
        end: Vec2::new(300.0, 150.0),
        window_width: 400.0,
        window_height: 200.0,
    });
    // Four border quads × [bounds, rgba].
    assert_eq!(vertices.len(), 4 * 8);
    assert_eq!(&vertices[4..8], &DRAG_RECT_COLOR);
    assert!(vertices.iter().all(|value| value.is_finite()));

    // The first quad is the bottom 2px border.  In a 400×200 viewport,
    // its half-thickness is 0.005 NDC horizontally and 0.01 vertically.
    assert!((vertices[0] - -0.505).abs() < f32::EPSILON);
    assert!((vertices[1] - -0.51).abs() < f32::EPSILON);
    assert!((vertices[2] - 0.505).abs() < f32::EPSILON);
    assert!((vertices[3] - -0.49).abs() < f32::EPSILON);
}

#[test]
fn modern_marquee_draws_a_light_fill_and_an_on_screen_edit_sign() {
    for mode in [MarqueeMode::Replace, MarqueeMode::Add, MarqueeMode::Remove] {
        for end in [Vec2::ZERO, Vec2::new(400., 200.)] {
            let vertices = drag_rect_screen_vertices(&DragSelectRect {
                mode,
                start: Vec2::new(200., 100.),
                end,
                window_width: 400.,
                window_height: 200.,
            });
            let rects: Vec<_> = vertices.chunks_exact(8).collect();
            assert!(rects[0][7] > 0. && rects[0][7] <= 0.1);
            assert!(rects[1][7] > 0.8);
            if mode == MarqueeMode::Replace {
                assert_eq!(rects.len(), 5);
                continue;
            }
            for quad in &rects[5..] {
                assert!(quad[..4].iter().all(|v| (-1.0..=1.0).contains(v)));
            }
            let wide = |r: &[f32]| (r[2] - r[0]) * 400. > (r[3] - r[1]) * 200.;
            assert!(wide(rects[6]));
            if mode == MarqueeMode::Add {
                assert!(!wide(rects[7]));
            } else {
                assert_eq!(rects.len(), 7);
            }
        }
    }
}

#[test]
fn active_drag_marquee_draws_after_the_cursor_returns_inside_tolerance() {
    // SelectionXlat keeps sending hints after an active drag shrinks.
    let tiny = DragSelectRect {
        mode: MarqueeMode::Classic,
        start: Vec2::new(100.0, 50.0),
        end: Vec2::new(104.0, 50.0),
        window_width: 400.0,
        window_height: 200.0,
    };
    assert_eq!(drag_rect_screen_vertices(&tiny).len(), 4 * 8);
}

#[test]
fn rmb_scroll_anchor_matches_cpp_four_rect_green_black_cross() {
    let anchor = RmbScrollAnchorOverlay::from_active_rmb_scroll(
        true,
        true,
        Some((100.0, 125.0)),
        (400.0, 300.0),
    )
    .expect("active RMB scroll has an anchor");
    let vertices = rmb_scroll_anchor_screen_vertices(&anchor);

    // Four C++ fill rectangles × [bounds, rgba].
    assert_eq!(vertices.len(), 4 * 8);
    assert_eq!(&vertices[4..8], &RMB_SCROLL_ANCHOR_DROP_COLOR);
    assert_eq!(&vertices[12..16], &RMB_SCROLL_ANCHOR_DROP_COLOR);
    assert_eq!(&vertices[20..24], &RMB_SCROLL_ANCHOR_MAIN_COLOR);
    assert_eq!(&vertices[28..32], &RMB_SCROLL_ANCHOR_MAIN_COLOR);

    // C++ first black horizontal rect: x=91, y=122, width=19, height=7.
    assert!((vertices[0] - -0.545).abs() < f32::EPSILON);
    assert!((vertices[1] - 0.14).abs() < f32::EPSILON);
    assert!((vertices[2] - -0.45).abs() < f32::EPSILON);
    assert!((vertices[3] - 0.186_666_67).abs() < 0.000_001);
}

#[test]
fn rmb_scroll_anchor_requires_the_enabled_active_gesture() {
    let display_size = (400.0, 300.0);
    assert!(
        RmbScrollAnchorOverlay::from_active_rmb_scroll(
            false,
            true,
            Some((100.0, 125.0)),
            display_size,
        )
        .is_none()
    );
    assert!(
        RmbScrollAnchorOverlay::from_active_rmb_scroll(
            true,
            false,
            Some((100.0, 125.0)),
            display_size,
        )
        .is_none()
    );
    assert!(
        RmbScrollAnchorOverlay::from_active_rmb_scroll(true, true, None, display_size,).is_none()
    );
    assert!(
        RmbScrollAnchorOverlay::from_active_rmb_scroll(
            true,
            true,
            Some((f32::NAN, 125.0)),
            display_size,
        )
        .is_none()
    );
}

/// World-space unit circles are the allowed wgpu representation
/// change. C++ `W3DInGameUI::drawSelectionRegion` color `0x9933FF33` and
/// 2px width stay on the 2D drag marquee; do not rewrite the overlay.
#[test]
fn selection_overlay_preserves_cpp_drag_color_and_documents_wgpu_circles() {
    assert_eq!(super::DRAG_RECT_COLOR, [0.2, 1.0, 0.2, 0.6]);
    assert_eq!(super::DRAG_RECT_LINE_WIDTH_PX, 2.0);
}
