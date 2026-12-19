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
    let metadata = window.get_user_data::<LoadScreenMapPreview>()?.metadata.as_ref()?;
    let extent = metadata.extent;
    if width <= 0 || height <= 0 || extent.hi.x <= extent.lo.x || extent.hi.y <= extent.lo.y {
        return None;
    }
    let (ul, lr) = find_draw_positions(0, 0, width, height, extent);
    (lr.x > ul.x && lr.y > ul.y).then_some((ul.x, ul.y, lr.x - ul.x, lr.y - ul.y))
}

pub(super) fn draw_skinny_border(
    pixel_x: i32,
    pixel_y: i32,
    width: i32,
    height: i32,
    draw_context: &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
) {
    pub(super) const BORDER_LINE_SIZE: i32 = 5;
    pub(super) const SIZE: i32 = 5;
    pub(super) const HALF_SIZE: i32 = SIZE / 2;
    pub(super) const OFFSET: i32 = 2;
    pub(super) const OFFSET_LOWER: i32 = 5;

    let max_x = pixel_x + width;
    let max_y = pixel_y + height;

    crate::gui::window_draw_context::with_draw_manager(draw_context.manager, |manager| {
        let top = manager.win_find_image("FrameT");
        let bottom = manager.win_find_image("FrameB");
        if let (Some(top), Some(bottom)) = (top, bottom) {
            let top_y = pixel_y - OFFSET;
            let bottom_y = max_y - OFFSET_LOWER;
            let mut x = pixel_x + 3;
            let x_limit = max_x - (OFFSET_LOWER + SIZE);
            while x <= x_limit {
                manager.win_draw_image(
                    &top,
                    x,
                    top_y,
                    x + SIZE,
                    top_y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                manager.win_draw_image(
                    &bottom,
                    x,
                    bottom_y,
                    x + SIZE,
                    bottom_y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                x += SIZE;
            }
            let border_end = max_x - SIZE;
            if (border_end - x) >= (BORDER_LINE_SIZE / 2) {
                manager.win_draw_image(
                    &top,
                    x,
                    top_y,
                    x + HALF_SIZE,
                    top_y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                manager.win_draw_image(
                    &bottom,
                    x,
                    bottom_y,
                    x + HALF_SIZE,
                    bottom_y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                x += BORDER_LINE_SIZE / 2;
            }
            if x < border_end {
                let adjust = (BORDER_LINE_SIZE / 2) - (((border_end - x) + 1) & !1);
                x -= adjust;
                manager.win_draw_image(
                    &top,
                    x,
                    top_y,
                    x + HALF_SIZE,
                    top_y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                manager.win_draw_image(
                    &bottom,
                    x,
                    bottom_y,
                    x + HALF_SIZE,
                    bottom_y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
            }
        }

        let left = manager.win_find_image("FrameL");
        let right = manager.win_find_image("FrameR");
        if let (Some(left), Some(right)) = (left, right) {
            let left_x = pixel_x - OFFSET;
            let right_x = max_x - OFFSET_LOWER;
            let mut y = pixel_y + 3;
            let y_limit = max_y - (OFFSET_LOWER + SIZE);
            while y <= y_limit {
                manager.win_draw_image(
                    &left,
                    left_x,
                    y,
                    left_x + SIZE,
                    y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                manager.win_draw_image(
                    &right,
                    right_x,
                    y,
                    right_x + SIZE,
                    y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                y += SIZE;
            }
            let border_end = max_y - OFFSET_LOWER;
            if (border_end - y) >= (BORDER_LINE_SIZE / 2) {
                manager.win_draw_image(
                    &left,
                    left_x,
                    y,
                    left_x + SIZE,
                    y + HALF_SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                manager.win_draw_image(
                    &right,
                    right_x,
                    y,
                    right_x + SIZE,
                    y + HALF_SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                y += BORDER_LINE_SIZE / 2;
            }
            if y < border_end {
                let adjust = (BORDER_LINE_SIZE / 2) - (((border_end - y) + 1) & !1);
                y -= adjust;
                manager.win_draw_image(
                    &left,
                    left_x,
                    y,
                    left_x + SIZE,
                    y + HALF_SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                manager.win_draw_image(
                    &right,
                    right_x,
                    y,
                    right_x + SIZE,
                    y + HALF_SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
            }
        }

        for (name, x, y) in [
            ("FrameCornerUL", pixel_x - 2, pixel_y - 2),
            ("FrameCornerUR", max_x - 5, pixel_y - 2),
            ("FrameCornerLL", pixel_x - 2, max_y - 5),
            ("FrameCornerLR", max_x - 5, max_y - 5),
        ] {
            if let Some(image) = manager.win_find_image(name) {
                manager.win_draw_image(
                    &image,
                    x,
                    y,
                    x + SIZE,
                    y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
            }
        }
    });
}

pub fn w3d_draw_map_preview(
    window: &GameWindow,
    inst_data: &WindowInstanceData,
    draw_context: &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
) {
    let (x, y) = window.get_screen_position();
    let (w, h) = window.get_size();
    if w <= 0 || h <= 0 {
        return;
    }

    let load_preview = window.get_user_data::<LoadScreenMapPreview>();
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
        let image = window
            .get_enabled_draw_data(0)
            .and_then(|data| data.image)
            .filter(|_| window.get_status().contains(WindowStatus::IMAGE));
        if let Some(image) = image {
            let draw_image = |draw: &mut WindowDrawContext<'_>| {
                manager.win_draw_image(&image, ul.x, ul.y, lr.x, lr.y, WIN_COLOR_UNDEFINED, draw);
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

    pub(super) const SUPPLY_TECH_SIZE: i32 = 15;
    let supply_and_tech = get_supply_and_tech_image_locations();
    let overlay = match supply_and_tech.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    crate::gui::window_draw_context::with_draw_manager(draw_context.manager, |manager| {
        if let Some(image) = manager.win_find_image("TecBuilding") {
            for pos in &overlay.tech_positions {
                manager.win_draw_image(
                    &image,
                    x + pos.x,
                    y + pos.y,
                    x + pos.x + SUPPLY_TECH_SIZE,
                    y + pos.y + SUPPLY_TECH_SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
            }
        }
        if let Some(image) = manager.win_find_image("Cash") {
            for pos in &overlay.supply_positions {
                manager.win_draw_image(
                    &image,
                    x + pos.x,
                    y + pos.y,
                    x + pos.x + SUPPLY_TECH_SIZE,
                    y + pos.y + SUPPLY_TECH_SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
            }
        }
    });

    draw_skinny_border(x - 1, y - 1, w + 2, h + 2, draw_context);
}
