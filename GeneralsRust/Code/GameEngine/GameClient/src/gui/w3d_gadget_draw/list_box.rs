use super::*;
use crate::gui::gadgets::{ListBox, ListBoxItem, ListBoxItemData};
use crate::gui::game_window::{Image, WindowDrawData, WindowTextColors, WindowWidget};
use crate::gui::window_draw_context::{WindowDrawContext, with_draw_manager};

pub(super) fn list_box_selected_images(draw_data: &[WindowDrawData]) -> Option<[&Image; 4]> {
    let image = |slot: usize| draw_data.get(slot)?.image.as_ref();
    Some([image(1)?, image(2)?, image(3)?, image(4)?])
}

pub(super) fn list_box_selected_image_rect(
    x: i32,
    draw_y: i32,
    width: i32,
    item_height: i32,
    list_clip: &IRegion2D,
) -> Option<(i32, i32, i32, i32)> {
    let start_x = x + 1;
    let mut start_y = draw_y;
    let end_x = x + width;
    let mut end_y = draw_y + item_height + 1;

    if end_y > region_bottom(list_clip) {
        end_y = region_bottom(list_clip);
    }
    if start_y < list_clip.y {
        start_y = list_clip.y;
    }

    if start_y >= end_y || start_x >= end_x {
        None
    } else {
        Some((start_x, start_y, end_x, end_y))
    }
}

pub(super) fn draw_list_box_selected_image_bar(
    draw_data: &[crate::gui::game_window::WindowDrawData],
    x: i32,
    draw_y: i32,
    width: i32,
    item_height: i32,
    list_clip: &IRegion2D,
    draw_context: &mut WindowDrawContext<'_>,
) {
    let Some([left, right, center, small_center]) = list_box_selected_images(draw_data) else {
        return;
    };
    let Some((start_x, start_y, end_x, end_y)) =
        list_box_selected_image_rect(x, draw_y, width, item_height, list_clip)
    else {
        return;
    };

    draw_listbox_hilite_bar(
        left,
        right,
        center,
        small_center,
        start_x,
        start_y,
        end_x,
        end_y,
        draw_context,
    );
}

pub(super) fn list_box_solid_content_width(width: i32, slider: Option<(i32, bool)>) -> i32 {
    match slider {
        Some((slider_width, false)) => (width - slider_width - 3).max(0),
        _ => width,
    }
}

pub(super) fn list_box_solid_frame_and_content_widths(
    width: i32,
    slider: Option<(i32, bool)>,
) -> (i32, i32) {
    (width, list_box_solid_content_width(width, slider))
}

pub(super) fn list_box_image_content_width(width: i32, slider_width: Option<i32>) -> i32 {
    match slider_width {
        Some(slider_width) => (width - slider_width).max(0),
        None => width,
    }
}

enum ListBoxBackground {
    Solid,
    Image,
}

pub fn w3d_gadget_list_box_draw(
    window: &GameWindow,
    inst_data: &WindowInstanceData,
    draw_context: &mut WindowDrawContext<'_>,
) {
    draw_list_box(window, inst_data, ListBoxBackground::Solid, draw_context);
}

pub fn w3d_gadget_list_box_image_draw(
    window: &GameWindow,
    inst_data: &WindowInstanceData,
    draw_context: &mut WindowDrawContext<'_>,
) {
    draw_list_box(window, inst_data, ListBoxBackground::Image, draw_context);
}

fn draw_list_box(
    window: &GameWindow,
    inst_data: &WindowInstanceData,
    background: ListBoxBackground,
    draw_context: &mut WindowDrawContext<'_>,
) {
    let (draw_data, text_colors) =
        DrawBank::for_state(inst_data.state, window.is_enabled()).data(inst_data);
    let back = &draw_data[0];

    let (x, frame_y) = window.get_screen_position();
    let (width, mut height) = window.get_size();
    let mut y = frame_y;
    let slider = window
        .listbox_links()
        .and_then(|links| window.find_child_by_id(links.slider))
        .map(|slider| {
            let slider = slider.borrow();
            (slider.get_size().0, slider.is_hidden())
        });

    // W3D paints an image behind the title, but the solid frame below it.
    let (frame_width, content_width) = match background {
        ListBoxBackground::Solid => list_box_solid_frame_and_content_widths(width, slider),
        ListBoxBackground::Image => {
            let width = list_box_image_content_width(width, slider.map(|(width, _)| width));
            draw_image_background(back, inst_data, x, y, width, height, draw_context);
            (width, width)
        }
    };
    let title_height = draw_list_box_title(inst_data, text_colors, x, y, draw_context);
    y += title_height;
    height -= title_height;

    if matches!(background, ListBoxBackground::Solid) {
        draw_solid_background(back, x, y, frame_width, height, draw_context);
    }

    let Some(WindowWidget::ListBox(listbox)) = window.widget() else {
        return;
    };
    let top = match background {
        ListBoxBackground::Solid => y,
        ListBoxBackground::Image => y.max(frame_y + listbox.content_top_inset() as i32),
    };
    let rows = ListBoxRows {
        inst_data,
        draw_data,
        text_colors,
        status: window.get_status(),
        clip: region_from_corners(x + 1, y - 3, x + content_width - 1, y + height - 1),
    };
    let area = IRegion2D {
        x,
        y: top + 4,
        width: content_width,
        height: y + height - (top + 4),
    };
    rows.draw(
        listbox,
        area,
        matches!(slider, Some((_, true))),
        draw_context,
    );
}

fn draw_list_box_title(
    inst_data: &WindowInstanceData,
    text_colors: &WindowTextColors,
    x: i32,
    y: i32,
    draw_context: &mut WindowDrawContext<'_>,
) -> i32 {
    let font_height = with_draw_manager(draw_context.manager, |manager| {
        inst_data
            .font
            .as_ref()
            .map(|font| manager.win_font_height(font))
            .unwrap_or(12)
    });

    if let Some(title) = inst_data.display_text.as_ref() {
        let mut title = title.borrow_mut();
        if title.get_text_length() > 0 {
            if let Some(font) = inst_data.font.as_ref() {
                title.set_font(font);
            }
            title.draw(
                x + 1,
                y,
                text_colors.color,
                text_colors.border_color,
                draw_context,
            );
            return font_height + 1;
        }
    }
    0
}

fn draw_image_background(
    back: &WindowDrawData,
    inst_data: &WindowInstanceData,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    draw_context: &mut WindowDrawContext<'_>,
) {
    if let Some(image) = &back.image {
        with_draw_manager(draw_context.manager, |manager| {
            manager.win_draw_image(
                image,
                x + inst_data.image_offset.x,
                y + inst_data.image_offset.y,
                x + inst_data.image_offset.x + width,
                y + inst_data.image_offset.y + height,
                WIN_COLOR_UNDEFINED,
                draw_context,
            );
        });
        draw_context.note_shipped_ui_draw_commands(1);
    } else {
        draw_visible_fill(
            x,
            y,
            width,
            height,
            FALLBACK_FILL,
            Some(FALLBACK_BORDER),
            draw_context,
        );
    }
}

fn draw_solid_background(
    back: &WindowDrawData,
    x: i32,
    y: i32,
    frame_width: i32,
    height: i32,
    draw_context: &mut WindowDrawContext<'_>,
) {
    if back.border_color != WIN_COLOR_UNDEFINED {
        with_draw_manager(draw_context.manager, |manager| {
            manager.win_open_rect(
                back.border_color,
                1.0,
                x,
                y,
                x + frame_width,
                y + height,
                draw_context,
            );
        });
        draw_context.note_shipped_ui_draw_commands(1);
    }
    if back.color != WIN_COLOR_UNDEFINED && color_alpha(back.color) > 16 {
        with_draw_manager(draw_context.manager, |manager| {
            manager.win_fill_rect(
                back.color,
                1.0,
                x + 1,
                y + 1,
                x + frame_width - 1,
                y + height - 1,
                draw_context,
            );
        });
        draw_context.note_shipped_ui_draw_commands(1);
    } else {
        draw_visible_fill(
            x,
            y,
            frame_width,
            height,
            FALLBACK_FILL,
            Some(FALLBACK_BORDER),
            draw_context,
        );
    }
}

struct ListBoxRows<'a> {
    inst_data: &'a WindowInstanceData,
    draw_data: &'a [WindowDrawData],
    text_colors: &'a WindowTextColors,
    status: WindowStatus,
    clip: IRegion2D,
}

impl ListBoxRows<'_> {
    fn draw(
        &self,
        listbox: &ListBox,
        area: IRegion2D,
        slider_hidden: bool,
        draw_context: &mut WindowDrawContext<'_>,
    ) {
        let mut widths = listbox.column_widths_for_width(area.width as u32);
        if slider_hidden && let [width] = widths.as_mut_slice() {
            *width = width.saturating_sub(3);
        }
        let mut y = area.y;
        for (idx, item) in listbox
            .items()
            .iter()
            .enumerate()
            .skip(listbox.scroll_offset())
        {
            if y > region_bottom(&area) {
                break;
            }
            let height = listbox.row_height(idx) as i32;
            if listbox.selected_indices().contains(&idx) {
                draw_list_box_selected_image_bar(
                    self.draw_data,
                    area.x,
                    y,
                    area.width,
                    height,
                    &self.clip,
                    draw_context,
                );
            }
            let mut x = area.x;
            for (column, &width) in widths.iter().enumerate() {
                let width = width as i32;
                if width <= 0 {
                    continue;
                }
                self.draw_cell(
                    item,
                    column,
                    IRegion2D {
                        x,
                        y,
                        width,
                        height,
                    },
                    draw_context,
                );
                x += width;
            }
            y += height + 1;
        }
    }

    fn draw_cell(
        &self,
        item: &ListBoxItem,
        column: usize,
        cell: IRegion2D,
        draw_context: &mut WindowDrawContext<'_>,
    ) {
        let left = cell.x.max(self.clip.x);
        let top = cell.y.max(self.clip.y);
        let clip = region_from_corners(
            left,
            top,
            (left + cell.width).min(region_right(&self.clip)),
            (top + cell.height).min(region_bottom(&self.clip)),
        );
        let column_color =
            gadget_color_opt_to_win_color(item.column_colors.get(column).copied().flatten());
        let text = match item.column_data.get(column) {
            Some(ListBoxItemData::Text(text)) => text,
            Some(ListBoxItemData::Image {
                name,
                width,
                height,
                ..
            }) => {
                let (x, y, right, bottom) =
                    list_box_cell_image_rect(&cell, self.clip.x, column, *width, *height);
                draw_mapped_image_clipped(
                    name,
                    x,
                    y,
                    right,
                    bottom,
                    &clip,
                    column_color.unwrap_or(WIN_COLOR_UNDEFINED),
                    draw_context,
                );
                return;
            }
            _ if column == 0 => &item.text,
            _ => return,
        };

        let mut display = DisplayString::new();
        display.set_text(text.to_owned());
        if let Some(font) = self.inst_data.font.as_ref() {
            display.set_font(font);
        }
        display.set_word_wrap(if self.status.contains(WindowStatus::ONE_LINE) {
            0
        } else {
            cell.width - 7
        });
        display.set_clip_region(Some(clip));
        let color = column_color
            .or_else(|| gadget_color_opt_to_win_color(item.text_color))
            .unwrap_or(self.text_colors.color);
        display.draw(
            cell.x + 5,
            cell.y,
            color,
            self.text_colors.border_color,
            draw_context,
        );
        draw_context.note_shipped_ui_draw_commands(1);
    }
}

pub(super) fn list_box_cell_image_rect(
    cell: &IRegion2D,
    left: i32,
    column: usize,
    width: u32,
    height: u32,
) -> (i32, i32, i32, i32) {
    let width = if width == 0 { cell.width as u32 } else { width };
    let width = width.saturating_sub(u32::from(column == 0)) as i32;
    let height = if height == 0 {
        cell.height
    } else {
        height as i32
    };
    let x = (cell.x + (cell.width - width).max(0) / 2).max(left);
    let y = cell.y + (cell.height - height).max(0) / 2 + 1;
    (x, y, x + width, y + height)
}

pub(super) fn draw_listbox_hilite_bar(
    left: &crate::gui::game_window::Image,
    right: &crate::gui::game_window::Image,
    center: &crate::gui::game_window::Image,
    small_center: &crate::gui::game_window::Image,
    start_x: i32,
    start_y: i32,
    end_x: i32,
    end_y: i32,
    draw_context: &mut WindowDrawContext<'_>,
) {
    let mut bar_width = (end_x - start_x).max(0);
    let bar_height = (end_y - start_y).max(0);
    let min_width = left.width + right.width;
    if bar_width < min_width {
        bar_width = min_width;
    }

    let left_w = left.width.max(1);
    let right_w = right.width.max(1);
    let center_w = center.width.max(1);
    let small_w = small_center.width.max(1);

    let left_end_x = start_x + left_w;
    let right_start_x = start_x + bar_width - right_w;
    let center_clip = region_from_corners(left_end_x, start_y, right_start_x, start_y + bar_height);

    let mut x = left_end_x;
    while x + center_w <= right_start_x {
        let sx = x;
        let ex = sx + center_w;
        draw_window_image_clipped(
            center,
            sx,
            start_y,
            ex,
            start_y + bar_height,
            &center_clip,
            draw_context,
        );
        x += center_w;
    }

    while x < right_start_x {
        let sx = x;
        let ex = (sx + small_w).min(right_start_x);
        draw_window_image_clipped(
            small_center,
            sx,
            start_y,
            ex,
            start_y + bar_height,
            &center_clip,
            draw_context,
        );
        x += small_w;
    }

    with_draw_manager(draw_context.manager, |manager| {
        manager.win_draw_image(
            left,
            start_x,
            start_y,
            left_end_x,
            start_y + bar_height,
            WIN_COLOR_UNDEFINED,
            draw_context,
        );
        manager.win_draw_image(
            right,
            right_start_x,
            start_y,
            right_start_x + right_w,
            start_y + bar_height,
            WIN_COLOR_UNDEFINED,
            draw_context,
        );
    });
}

pub(super) fn draw_mapped_image_clipped(
    image_name: &str,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
    clip_region: &IRegion2D,
    color: u32,
    draw_context: &mut WindowDrawContext<'_>,
) {
    if x2 <= x1 || y2 <= y1 {
        return;
    }
    let ix1 = x1.max(clip_region.x);
    let iy1 = y1.max(clip_region.y);
    let ix2 = x2.min(region_right(clip_region));
    let iy2 = y2.min(region_bottom(clip_region));
    if ix2 <= ix1 || iy2 <= iy1 {
        return;
    }

    let dest_w = (x2 - x1) as f32;
    let dest_h = (y2 - y1) as f32;
    let left_frac = (ix1 - x1) as f32 / dest_w;
    let right_frac = (ix2 - x1) as f32 / dest_w;
    let top_frac = (iy1 - y1) as f32 / dest_h;
    let bottom_frac = (iy2 - y1) as f32 / dest_h;

    let rect = UIRect::new(
        ix1 as f32,
        iy1 as f32,
        (ix2 - ix1) as f32,
        (iy2 - iy1) as f32,
    );

    let _ = draw_context.with_renderer(|renderer, _| {
        let collection = get_mapped_image_collection();
        let texture = |mapped: &crate::display::image::Image| {
            let gpu = mapped.get_gpu_texture()?;
            let uv = mapped.get_uv();
            Some((
                Arc::new(gpu.view().clone()),
                UIRect::new(uv.min.x, uv.min.y, uv.width(), uv.height()),
            ))
        };
        // The common case needs only one lookup and a shared borrow. Release
        // the read guard before uploading a missing texture or submitting a draw.
        let cached = {
            let Some(images) = collection.try_read() else {
                return;
            };
            let Some(mapped) = images.find_image_by_name(image_name) else {
                return;
            };
            texture(mapped)
        };
        let texture = cached.or_else(|| {
            let mut images = collection.write();
            let mapped = images.find_image_by_name_mut(image_name)?;
            mapped
                .create_gpu_texture(renderer.device(), renderer.queue())
                .ok()?;
            texture(mapped)
        });
        if let Some((texture, tex_rect)) = texture {
            let uv_x = tex_rect.x + tex_rect.width * left_frac;
            let uv_y = tex_rect.y + tex_rect.height * top_frac;
            let uv_w = tex_rect.width * (right_frac - left_frac);
            let uv_h = tex_rect.height * (bottom_frac - top_frac);
            let tex_rect = UIRect::new(uv_x, uv_y, uv_w, uv_h);
            let color = if color != WIN_COLOR_UNDEFINED {
                crate::gui::game_window::color_to_rgba(color)
            } else {
                [1.0, 1.0, 1.0, 1.0]
            };
            renderer.draw_textured_rect(rect, texture, color, Some(tex_rect), 0.0);
        }
    });
}

pub(super) fn draw_window_image_clipped(
    image: &crate::gui::game_window::Image,
    start_x: i32,
    start_y: i32,
    end_x: i32,
    end_y: i32,
    clip_region: &IRegion2D,
    draw_context: &mut WindowDrawContext<'_>,
) {
    draw_mapped_image_clipped(
        &image.name,
        start_x,
        start_y,
        end_x,
        end_y,
        clip_region,
        WIN_COLOR_UNDEFINED,
        draw_context,
    );
}
