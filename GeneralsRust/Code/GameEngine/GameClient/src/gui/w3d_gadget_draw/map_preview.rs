use super::*;
use crate::display::image::ImageCollection;
use crate::gui::window_draw_context::WindowDrawContext;
use parking_lot::RwLock;
use std::sync::Arc;

pub(crate) struct LoadScreenMapPreview {
    pub(crate) metadata: Option<MapMetaData>,
    // The loading layout outlives the world scope that registered the preview.
    pub(crate) images: Option<Arc<RwLock<ImageCollection>>>,
}

/// The image rectangle in preview-local pixels, excluding the WND letterbox.
/// Keep alternate renderers aligned with the exact map extent retained by
/// the loading layout, even when a different world is already being admitted.
pub fn load_screen_map_rect(window: &GameWindow) -> Option<(i32, i32, i32, i32)> {
    let (width, height) = window.get_size();
    let metadata = window
        .get_user_data::<LoadScreenMapPreview>()?
        .metadata
        .as_ref()?;
    let extent = metadata.extent;
    if width <= 0 || height <= 0 || extent.hi.x <= extent.lo.x || extent.hi.y <= extent.lo.y {
        return None;
    }
    let (ul, lr) = find_draw_positions(0, 0, width, height, extent);
    (lr.x > ul.x && lr.y > ul.y).then_some((ul.x, ul.y, lr.x - ul.x, lr.y - ul.y))
}

const TILE: i32 = 5;

/// W3D's frame art repeats every two pixels. The last half tile may extend
/// one pixel under the corner, which is painted after both edges.
fn tile_edge(mut start: i32, end: i32, mut draw: impl FnMut(i32, i32)) {
    while start <= end - TILE {
        draw(start, TILE);
        start += TILE;
    }
    let half = TILE / 2;
    if end - start >= half {
        draw(start, half);
        start += half;
    }
    if start < end {
        draw(start, half);
    }
}

fn draw_skinny_border(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    draw_context: &mut WindowDrawContext<'_>,
) {
    let left = x - 2;
    let top = y - 2;
    let right = x + width - TILE;
    let bottom = y + height - TILE;

    crate::gui::window_draw_context::with_draw_manager(draw_context.manager, |manager| {
        if let (Some(upper), Some(lower)) = (
            manager.win_find_image("FrameT"),
            manager.win_find_image("FrameB"),
        ) {
            tile_edge(left + TILE, right, |x, length| {
                for (image, y) in [(&upper, top), (&lower, bottom)] {
                    manager.win_draw_image(
                        image,
                        x,
                        y,
                        x + length,
                        y + TILE,
                        WIN_COLOR_UNDEFINED,
                        draw_context,
                    );
                }
            });
        }
        if let (Some(lhs), Some(rhs)) = (
            manager.win_find_image("FrameL"),
            manager.win_find_image("FrameR"),
        ) {
            tile_edge(top + TILE, bottom, |y, length| {
                for (image, x) in [(&lhs, left), (&rhs, right)] {
                    manager.win_draw_image(
                        image,
                        x,
                        y,
                        x + TILE,
                        y + length,
                        WIN_COLOR_UNDEFINED,
                        draw_context,
                    );
                }
            });
        }
        for (name, x, y) in [
            ("FrameCornerUL", left, top),
            ("FrameCornerUR", right, top),
            ("FrameCornerLL", left, bottom),
            ("FrameCornerLR", right, bottom),
        ] {
            if let Some(image) = manager.win_find_image(name) {
                manager.win_draw_image(
                    &image,
                    x,
                    y,
                    x + TILE,
                    y + TILE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
            }
        }
    });
}

pub fn draw_skirmish_map_preview(
    window: &GameWindow,
    inst_data: &WindowInstanceData,
    draw_context: &mut WindowDrawContext<'_>,
) {
    let draw = &window.instance_data().enabled_draw_data[0];
    draw_preview(
        window,
        inst_data,
        draw_context,
        None,
        draw.color,
        0xFFFF_FFFF,
    );
}

pub fn w3d_draw_map_preview(
    window: &GameWindow,
    inst_data: &WindowInstanceData,
    draw_context: &mut WindowDrawContext<'_>,
) {
    draw_preview(
        window,
        inst_data,
        draw_context,
        window.get_user_data::<LoadScreenMapPreview>(),
        WIN_COLOR_UNDEFINED,
        WIN_COLOR_UNDEFINED,
    );
}

fn draw_preview(
    window: &GameWindow,
    inst_data: &WindowInstanceData,
    draw_context: &mut WindowDrawContext<'_>,
    load_preview: Option<&LoadScreenMapPreview>,
    image_color: u32,
    marker_color: u32,
) {
    let (x, y) = window.get_screen_position();
    let (w, h) = window.get_size();
    if w <= 0 || h <= 0 {
        return;
    }

    let meta = match load_preview {
        Some(preview) => preview.metadata.as_ref(),
        None => window
            .get_user_data::<Option<MapMetaData>>()
            .and_then(Option::as_ref),
    };
    let Some(meta) = meta else {
        crate::gui::game_window::default_draw_callback(window, inst_data, draw_context);
        draw_skinny_border(x - 1, y - 1, w + 2, h + 2, draw_context);
        return;
    };

    let (ul, lr) = find_draw_positions(x, y, w, h, meta.extent);
    let fill_color: u32 = 0xFF000000;
    let line_color: u32 = 0xFF323232;

    crate::gui::window_draw_context::with_draw_manager(draw_context.manager, |manager| {
        let map_ratio = (meta.extent.hi.x - meta.extent.lo.x) / (w as f32).max(1.0);
        let window_ratio = (meta.extent.hi.y - meta.extent.lo.y) / (h as f32).max(1.0);
        if map_ratio >= window_ratio {
            manager.win_fill_rect(fill_color, 1.0, x, y, x + w, ul.y - 1, draw_context);
            manager.win_fill_rect(fill_color, 1.0, x, lr.y + 1, x + w, y + h, draw_context);
            manager.win_draw_line(line_color, 1.0, x, ul.y, x + w, ul.y, draw_context);
            manager.win_draw_line(line_color, 1.0, x, lr.y + 1, x + w, lr.y + 1, draw_context);
        } else {
            manager.win_fill_rect(fill_color, 1.0, x, y, ul.x - 1, y + h, draw_context);
            manager.win_fill_rect(fill_color, 1.0, lr.x + 1, y, x + w, y + h, draw_context);
            manager.win_draw_line(line_color, 1.0, ul.x, y, ul.x, y + h, draw_context);
            manager.win_draw_line(line_color, 1.0, lr.x + 1, y, lr.x + 1, y + h, draw_context);
        }
    });

    crate::gui::window_draw_context::with_draw_manager(draw_context.manager, |manager| {
        let image = window.instance_data().enabled_draw_data[0]
            .image
            .as_ref()
            .filter(|_| window.get_status().contains(WindowStatus::IMAGE));
        if let Some(image) = image {
            let draw_image = |draw: &mut WindowDrawContext<'_>| {
                manager.win_draw_image(image, ul.x, ul.y, lr.x, lr.y, image_color, draw);
            };
            if let Some(images) = load_preview.and_then(|preview| preview.images.as_ref()) {
                let mut images = images.write();
                if images.find_image_by_name(&image.name).is_some() {
                    let mut preview_draw = WindowDrawContext::new(
                        draw_context.renderer.as_deref_mut(),
                        draw_context.display.clone(),
                    );
                    preview_draw.set_receiving_images(&mut images);
                    draw_image(&mut preview_draw);
                    draw_context.win_draw_image_commands += preview_draw.win_draw_image_commands;
                    return;
                }
            } else {
                draw_image(draw_context);
                return;
            }
        }
        manager.win_fill_rect(line_color, 1.0, ul.x, ul.y, lr.x, lr.y, draw_context);
    });

    draw_markers(x, y, marker_color, draw_context);
    draw_skinny_border(x - 1, y - 1, w + 2, h + 2, draw_context);
}

fn draw_markers(x: i32, y: i32, color: u32, draw_context: &mut WindowDrawContext<'_>) {
    const SUPPLY_TECH_SIZE: i32 = 15;
    let supply_and_tech = get_supply_and_tech_image_locations();
    let overlay = supply_and_tech.lock().unwrap_or_else(|e| e.into_inner());
    crate::gui::window_draw_context::with_draw_manager(draw_context.manager, |manager| {
        for (name, positions) in [
            ("TecBuilding", &overlay.tech_positions),
            ("Cash", &overlay.supply_positions),
        ] {
            let Some(image) = manager.win_find_image(name) else {
                continue;
            };
            for pos in positions {
                let (x, y) = (x + pos.x, y + pos.y);
                manager.win_draw_image(
                    &image,
                    x,
                    y,
                    x + SUPPLY_TECH_SIZE,
                    y + SUPPLY_TECH_SIZE,
                    color,
                    draw_context,
                );
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::tile_edge;

    #[test]
    fn map_preview_border_tiles_cover_every_remainder_and_stop_under_the_corner() {
        for (length, expected) in [
            (-1, &[][..]),
            (0, &[]),
            (1, &[(7, 2)]),
            (2, &[(7, 2)]),
            (3, &[(7, 2), (9, 2)]),
            (4, &[(7, 2), (9, 2)]),
            (5, &[(7, 5)]),
            (11, &[(7, 5), (12, 5), (17, 2)]),
        ] {
            let mut tiles = Vec::new();
            tile_edge(7, 7 + length, |start, size| tiles.push((start, size)));
            assert_eq!(tiles, expected, "edge length {length}");
        }
    }
}
