//! GPUI backend for winRepaint. Let the original callbacks advance once, then
//! submit their ordered geometry, atlas crops and text to the host window.
use super::{
    hud::{Hud, gpui_image, image_opacity},
    radar::Radar,
};
use crate::graphics::ui_radar::NativeRadarFrame;
use game_client::{
    core::subsystems::InGameUISubsystem,
    display::image::ImageCollection,
    gui::{
        ui_renderer::{
            TextAlignment, TextLayout, UIBlendMode, UIRect, UIRenderer, VerticalAlignment,
            WindowOutput, WindowPaint,
        },
        GameWindow, WindowStatus, game_window::WindowState,
        window_manager::WindowManager,
    },
};
use gpui_kit::{
    Bounds, Div, FontWeight, ObjectFit, PathBuilder, RenderImage, SharedString, Window, canvas, div, img, point, size,
    linear_color_stop, linear_gradient, prelude::*, px, rgba,
};
use parking_lot::RwLock;
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};
use wgpu::TextureView;

type Art = Arc<RenderImage>;
type Images = RwLock<ImageCollection>;
type SpriteKey = (TextureView, [u32; 4], bool, [u8; 3]);

#[derive(PartialEq)]
enum Paint {
    Radar,
    Control(i32),
    Rect(UIRect, u32),
    Triangle([[f32; 2]; 3], u32),
    LineQuad([[f32; 2]; 4], u32, u32),
    Image(UIRect, Art, bool, f32),
    Label(TextLayout, SharedString, bool),
}

// Retail loading screens tile the same grid over the whole window. Keep
// adjacent copies in one canvas without crossing clips, fades or other draws.
fn same_canvas(a: &(Option<UIRect>, Paint), b: &(Option<UIRect>, Paint)) -> bool {
    match (&a.1, &b.1) {
        (Paint::LineQuad(..), Paint::LineQuad(..)) => a.0 == b.0,
        (Paint::Image(_, first, gray, 1.), Paint::Image(_, next, next_gray, 1.)) => {
            a.0 == b.0 && gray == next_gray && Arc::ptr_eq(first, next)
        }
        _ => false,
    }
}

#[derive(Default)]
pub(crate) struct Surface {
    pub(crate) radar: Radar,
    ids: Vec<i32>,
    radar_id: Option<i32>,
    reset_cover: Option<(i32, UIRect, u32)>,
    size: (u32, u32),
    // Never keep the previous world's image collection alive between draws.
    images: Option<Weak<Images>>,
    prepared: bool,
    names: HashMap<TextureView, String>,
    sprites: HashMap<SpriteKey, Art>,
    current: Vec<(Option<UIRect>, Paint)>,
    next: Vec<(Option<UIRect>, Paint)>,
    video: Vec<Art>,
    retired: Vec<Art>,
    dirty: bool,
}

fn color(c: [f32; 4]) -> u32 {
    u32::from_be_bytes(c.map(|v| (v.clamp(0., 1.) * 255.).round() as u8))
}

// Match UIRenderer::render_with_target_size. Round outwards in backing pixels,
// then return logical coordinates so the cropped child's origin stays put.
fn scissor(rect: UIRect, size: (u32, u32), sx: f32, sy: f32) -> Option<UIRect> {
    fn axis(start: f32, length: f32, limit: u32, scale: f32) -> Option<(f32, f32)> {
        let lo = start.max(0.);
        let hi = (start + length).min(limit as f32);
        if !start.is_finite() || !length.is_finite() || hi <= lo || scale <= 0. {
            return None;
        }
        let left = (lo * scale).floor();
        let right = (hi * scale).ceil();
        Some((left / scale, (right - left) / scale))
    }
    let (x, w) = axis(rect.x, rect.width, size.0, sx)?;
    let (y, h) = axis(rect.y, rect.height, size.1, sy)?;
    Some(UIRect::new(x, y, w, h))
}

fn bounds(points: impl Iterator<Item = [f32; 2]>) -> UIRect {
    let (mut x, mut y, mut r, mut b) = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    for [u, v] in points {
        x = x.min(u);
        y = y.min(v);
        r = r.max(u);
        b = b.max(v);
    }
    UIRect::new(x, y, r - x, b - y)
}

// The retail command bars bake a second rounded bevel into the scanlines
// beneath the command grid. Extend the clean interior to the metal trim on
// the GPUI cache copy only. Coordinates are in the original 1024 x 256 atlas.
pub(super) fn flatten_command_well(file: &str, top: u32, image: &mut image::DynamicImage) {
    let Some(pixels) = image.as_mut_rgba8() else { return };
    let file = file.rsplit(['/', '\\']).next().unwrap_or_default();
    let (left, right) = match (top, pixels.dimensions()) {
        (64, (799, 191)) if file.eq_ignore_ascii_case("SACommandBar.tga") => (220, 608),
        (71, (799, 184)) if file.eq_ignore_ascii_case("SNCommandBar.tga") => (224, 606),
        (55, (799, 200)) if file.eq_ignore_ascii_case("SUCommandBar.tga") => (219, 604),
        _ => return,
    };
    for y in 146..250 {
        // Keep alternating light/dark rows in phase, including China's odd rows.
        let source = (y & !1).clamp(156, 240) + (y & 1);
        for x in left..right {
            let interior = x.clamp(left + 10, right - 10);
            if interior != x || source != y {
                let sample = *pixels.get_pixel(interior, source - top);
                pixels.put_pixel(x, y - top, sample);
            }
        }
    }
}

fn crop(page: &image::DynamicImage, file: &str, uv: UIRect, rotated: bool, tint: [u8; 3]) -> Option<Art> {
    let coord = |n: f32, size: u32| (n.clamp(0., 1.) * size as f32).round() as u32;
    let x = coord(uv.x, page.width());
    let y = coord(uv.y, page.height());
    let w = coord(uv.x + uv.width, page.width()).checked_sub(x)?;
    let h = coord(uv.y + uv.height, page.height()).checked_sub(y)?;
    if w == 0 || h == 0 {
        return None;
    }
    let mut image = page.crop_imm(x, y, w, h);
    if !rotated && x == 0 && (page.width(), page.height()) == (1024, 256) {
        flatten_command_well(file, y, &mut image);
    }
    if rotated {
        image = image.rotate270();
    }
    if tint != [255; 3] {
        let mut pixels = image.into_rgba8();
        for p in pixels.pixels_mut() {
            for (v, c) in p.0.iter_mut().zip(tint) {
                *v = ((u16::from(*v) * u16::from(c) + 127) / 255) as u8;
            }
        }
        image = image::DynamicImage::ImageRgba8(pixels);
    }
    Some(gpui_image(image))
}

// GameEngine::reset and GameLogic::prepareNewGame clear IMAGE *after*
// creating BlankWindow. Read the active bank at repaint, not at load time.
// A single quad is equivalent only when the inset and border are identical.
fn reset_cover(win: &GameWindow) -> Option<(i32, UIRect, u32)> {
    let data = win.instance_data();
    if win.is_hidden()
        || !win.children().is_empty()
        || data.video_buffer.is_some()
        || win.get_status().intersects(WindowStatus::IMAGE | WindowStatus::SEE_THRU | WindowStatus::BORDER)
    {
        return None;
    }
    let entry = if !win.is_enabled() || data.state.contains(WindowState::DISABLED) {
        &data.disabled_draw_data[0]
    } else if data.state.contains(WindowState::HILITED) {
        &data.hilite_draw_data[0]
    } else {
        &data.enabled_draw_data[0]
    };
    let (x, y) = win.get_screen_position();
    let (w, h) = win.get_size();
    if w <= 2 || h <= 2 || entry.color != entry.border_color || entry.color >> 24 != 255 {
        return None;
    }
    let rect = UIRect::new(x as f32, y as f32, w as f32, h as f32);
    Some((win.get_id(), rect, entry.color.rotate_left(8)))
}

// ReplayControls.cpp supplies an input-only tree. A mod can make even a
// deeply nested child visible, so check the entire tree before skipping paint.
fn transparent_tree(win: &GameWindow) -> bool {
    win.get_status().contains(WindowStatus::SEE_THRU)
        && win.children().iter().all(|child| transparent_tree(&child.borrow()))
}

impl Surface {
    pub(crate) fn prepare(&mut self, ids: &[i32]) {
        // Use the same mapped atlas as win_find_image for this WND repaint.
        self.start_frame(
            ids,
            Some(&game_client::display::image::get_mapped_image_collection()),
        );
    }

    fn start_frame(&mut self, ids: &[i32], images: Option<&Arc<Images>>) {
        let next = images.map(Arc::downgrade);
        if let Some(previous) = &self.images
            && !next.as_ref().is_some_and(|next| previous.ptr_eq(next))
        {
            self.reset();
        }
        self.images = next;
        self.ids.clear();
        self.radar_id = None;
        self.reset_cover = None;
        self.ids.extend_from_slice(ids);
        self.prepared = true;
    }

    fn retire_sprites(&mut self) {
        // Both caches have strong GPU view keys, even after their atlas is gone.
        self.names.clear();
        self.retired
            .extend(self.sprites.drain().map(|(_, image)| image));
    }

    fn reset(&mut self) {
        self.dirty |= !self.current.is_empty();
        self.current.clear();
        self.next.clear();
        self.ids.clear();
        self.radar_id = None;
        self.reset_cover = None;
        self.images = None;
        self.retired.append(&mut self.video);
        self.retire_sprites();
        self.radar.reset();
        self.prepared = false;
    }

    pub(crate) fn begin(
        &mut self,
        frame: Option<&NativeRadarFrame>,
        windows: &WindowManager,
        ui: Option<&mut InGameUISubsystem>,
    ) -> &[i32] {
        // QuitFull and QuitNoSave can expose their roots during winRepaint,
        // after the menu snapshot. The GPUI pause view owns these layouts
        // through both transitions. Never draw the underlying WND buttons
        // on the battlefield while they are changing visibility.
        for root in windows.get_window_list() {
            let root = root.borrow();
            match root.get_name() {
                "QuitMenu.wnd:QuitMenuParent" | "QuitNoSave.wnd:QuitMenuParent" => {
                    self.ids.push(root.get_id());
                }
                "BlankWindow.wnd:BlankWindow" if self.reset_cover.is_none() => {
                    if let Some(cover) = reset_cover(&root) {
                        self.ids.push(cover.0);
                        self.reset_cover = Some(cover);
                    }
                }
                "ReplayControl.wnd:ParentReplayControl" if transparent_tree(&root) => {
                    self.ids.push(root.get_id());
                }
                _ => {}
            }
        }
        if let (Some(frame), Some(_)) = (frame, ui) {
            if let Some(id) = self.radar.update(frame, windows) {
                self.radar_id = Some(id);
                self.ids.push(id);
            }
        } else {
            self.radar.clear();
        }
        &self.ids
    }

    fn sprite(
        &mut self,
        texture: &TextureView,
        uv: UIRect,
        rotated: bool,
        tint: [u8; 3],
        indexed: &mut bool,
    ) -> Option<Art> {
        let key = (
            texture.clone(),
            [uv.x, uv.y, uv.width, uv.height].map(f32::to_bits),
            rotated,
            tint,
        );
        if let Some(image) = self.sprites.get(&key) {
            return Some(image.clone());
        }
        let owner = self.images.as_ref()?.upgrade()?;
        let images = owner.read();
        // Match by the GPU view that this instance actually used. An atlas can
        // be shared by multiple art definitions with distinct texture regions.
        if !*indexed && !self.names.contains_key(texture) {
            *indexed = true;
            self.names.clear();
            for name in images.get_image_names() {
                if let Some(gpu) = images
                    .find_image_by_name(name)
                    .and_then(|i| i.get_gpu_texture())
                {
                    self.names.insert(gpu.view().clone(), name.clone());
                }
            }
        }
        let atlas = images.find_image_by_name(self.names.get(texture)?)?;
        let art = crop(atlas.get_image_data()?, atlas.get_filename(), uv, rotated, tint)?;
        self.sprites.insert(key, art.clone());
        Some(art)
    }

    fn push(&mut self, draw: &WindowPaint<'_>, indexed: &mut bool) -> Option<()> {
        // GPUI composites images with source-over alpha. WGPU's additive
        // pass needs the actual destination and cannot be baked into a sprite.
        if draw.blend == UIBlendMode::Additive {
            return None;
        }
        let clip = draw.clip;
        if let Some((label, family, bold)) = draw.text {
            let mut label = label.clone();
            if label.single_line && label.text.contains(['\r', '\n']) {
                label.text = label.text.replace('\r', "").replace('\n', " ");
            }
            self.next.push((clip, Paint::Label(label, family.into(), bold)));
            return Some(());
        }
        let vertex = |i: u32| &draw.vertices[i as usize];
        let pos = |i: u32| {
            let [x, y, _] = vertex(i).position;
            [x, y]
        };
        if let Some(texture) = draw.texture {
            if !draw.indices.len().is_multiple_of(6) {
                return None;
            }
            for group in draw.indices.as_chunks::<6>().0 {
                let first = vertex(group[0]);
                let box_ = bounds(group.iter().copied().map(pos));
                let uv = bounds(group.iter().map(|i| vertex(*i).tex_coord));
                let rotated = first.tex_coord[0] > vertex(group[1]).tex_coord[0];
                let art = if let Some((w, h, bytes)) = draw.video {
                    let image = image::RgbaImage::from_raw(w, h, bytes.to_vec())?;
                    let art = gpui_image(image::DynamicImage::ImageRgba8(image));
                    self.video.push(art.clone());
                    art
                } else {
                    let [r, g, b, _] = color(first.color).to_be_bytes();
                    self.sprite(texture, uv, rotated, [r, g, b], indexed)?
                };
                let gray = draw.blend == UIBlendMode::Grayscale;
                self.next.push((
                    clip,
                    Paint::Image(box_, art, gray, image_opacity(first.color[3], gray)),
                ));
            }
        } else {
            for quad in draw.indices.chunks(6) {
                let c = color(vertex(quad[0]).color);
                if quad.len() == 6 {
                    let [a, b, d, e] = [quad[0], quad[1], quad[2], quad[5]].map(pos);
                    let end = color(vertex(quad[2]).color);
                    let aligned = (a[0] == b[0] && b[1] == d[1] && d[0] == e[0] && e[1] == a[1])
                        || (a[1] == b[1] && b[0] == d[0] && d[1] == e[1] && e[0] == a[0]);
                    // draw_line_gradient supplies two vertices per endpoint.
                    // Preserve the full strip to avoid a translucent diagonal seam.
                    if (!aligned || c != end) && quad[0] == quad[3] && quad[2] == quad[4] {
                        self.next.push((clip, Paint::LineQuad([a, b, d, e], c, end)));
                        continue;
                    }
                    if aligned {
                        self.next
                            .push((clip, Paint::Rect(bounds([a, b, d, e].into_iter()), c)));
                        continue;
                    }
                }
                for tri in quad.as_chunks::<3>().0 {
                    self.next.push((
                        clip,
                        Paint::Triangle([pos(tri[0]), pos(tri[1]), pos(tri[2])], c),
                    ));
                }
            }
        }
        Some(())
    }

    fn push_control(&mut self, id: i32) {
        let paint = if let Some((_, rect, rgba)) = self.reset_cover.filter(|cover| cover.0 == id) {
            Paint::Rect(rect, rgba)
        } else if Some(id) == self.radar_id {
            Paint::Radar
        } else {
            Paint::Control(id)
        };
        self.next.push((None, paint));
    }

    pub(crate) fn collect(&mut self, renderer: &mut UIRenderer) {
        self.dirty |= self.size != renderer.screen_size();
        self.size = renderer.screen_size();
        self.retired.append(&mut self.video);
        if self.sprites.len() > 512 {
            self.retire_sprites();
        }
        let mut indexed = false;
        let mut missed = 0;
        let mut direct = 0;
        renderer.project_windows(|output| {
            let draw = match output {
                WindowOutput::Image(image, texture, clip) => {
                    let [r, g, b, _] = color(image.color).to_be_bytes();
                    let Some(art) = self.sprite(texture, image.uv, image.rotated, [r, g, b], &mut indexed) else {
                        missed += 1;
                        return false;
                    };
                    let gray = image.blend == UIBlendMode::Grayscale;
                    let opacity = image_opacity(image.color[3], gray);
                    self.next.push((clip, Paint::Image(image.rect, art, gray, opacity)));
                    direct += 1;
                    return true;
                }
                WindowOutput::Control(id) => {
                    self.push_control(id);
                    return true;
                }
                WindowOutput::Paint(draw) => draw,
            };
            let checkpoint = self.next.len();
            if self.push(&draw, &mut indexed).is_some() {
                return true;
            }
            self.next.truncate(checkpoint);
            log::trace!(
                "GPU resource retained {:?}, {} indices, first {:?}, mapped {:?}",
                draw.texture.map(|t| t.texture().size()),
                draw.indices.len(),
                draw.indices.first().map(|i| draw.vertices[*i as usize]),
                draw.texture.and_then(|t| self.names.get(t))
            );
            missed += 1;
            false
        });
        if log::log_enabled!(log::Level::Trace) {
            log::trace!(
                "GPUI winRepaint {} primitives, {missed} GPU-only draws, {direct} direct images",
                self.next.len()
            );
        }
        self.publish();
    }

    fn publish(&mut self) {
        self.prepared = false;
        if self.next != self.current {
            self.dirty = true;
            std::mem::swap(&mut self.current, &mut self.next);
        }
        self.next.clear();
        if self.current.is_empty() {
            self.retired.append(&mut self.video);
            self.retire_sprites();
        }
    }

    fn finish_frame(&mut self, enabled: bool) -> bool {
        // A rate-limited tick never prepared a frame. Keep the displayed UI.
        // A prepared draw without a collection was interrupted. Discard it.
        if !enabled || self.prepared {
            self.reset();
        }
        self.radar.take_dirty() | std::mem::take(&mut self.dirty)
    }

    pub(crate) fn finish(&mut self, window: &mut Window, enabled: bool) -> bool {
        let changed = self.finish_frame(enabled);
        self.radar.release_retired(window);
        for art in self.retired.drain(..) {
            let _ = window.drop_image(art);
        }
        changed
    }

    pub(crate) fn render(&self, window: &Window) -> Option<Div> {
        self.render_with_hud(window, None)
    }

    pub(crate) fn render_with_hud(&self, window: &Window, hud: Option<&Hud>) -> Option<Div> {
        if (self.current.is_empty() && hud.is_none_or(|hud| !hud.has_standalone_overlay()))
            || self.size.0 == 0 || self.size.1 == 0
        {
            return None;
        }
        let sx = f32::from(window.viewport_size().width) / self.size.0 as f32;
        let sy = f32::from(window.viewport_size().height) / self.size.1 as f32;
        let mut layer = div().absolute().inset_0().overflow_hidden();
        let rect = |r: UIRect, x: f32, y: f32| {
            div()
                .absolute()
                .left(px((r.x - x) * sx))
                .top(px((r.y - y) * sy))
                .w(px(r.width * sx))
                .h(px(r.height * sy))
        };
        let scale = window.scale_factor();
        for run in self.current.chunk_by(same_canvas) {
            let (mask, paint) = &run[0];
            let mask = if let Some(mask) = mask {
                let Some(clip) = scissor(*mask, self.size, sx * scale, sy * scale) else {
                    continue;
                };
                Some(clip)
            } else {
                None
            };
            let (x, y) = mask.map_or((0., 0.), |r| (r.x, r.y));
            let child = match paint {
                Paint::Control(id) => {
                    if let Some(hud) = hud {
                        layer = hud.paint_control(layer, window, *id);
                    }
                    continue;
                }
                Paint::Radar => {
                    layer = self.radar.paint(layer, sx, sy);
                    continue;
                }
                Paint::Rect(r, c) => rect(*r, x, y).bg(rgba(*c)),
                Paint::Image(_, art, gray, _) if run.len() > 1 => {
                    let art = art.clone();
                    let gray = *gray;
                    let tiles: Vec<_> = run.iter().map(|(_, paint)| {
                        let Paint::Image(r, ..) = paint else { unreachable!() };
                        (point(px((r.x - x) * sx), px((r.y - y) * sy)),
                         size(px(r.width * sx), px(r.height * sy)))
                    }).collect();
                    if tiles.len() > 128 {
                        log::trace!("GPUI tiled artwork: {} quads in one canvas", tiles.len());
                    }
                    div().absolute().inset_0().child(canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            for &(offset, extent) in &tiles {
                                let dest = Bounds::new(bounds.origin + offset, extent);
                                if let Err(err) = window.paint_image(
                                    dest, dest, Default::default(), art.clone(), 0, gray,
                                ) {
                                    log::warn!("Could not paint WND tile: {err}");
                                    break;
                                }
                            }
                        },
                    ).size_full())
                }
                Paint::Image(r, art, gray, alpha) => {
                    rect(*r, x, y).opacity(alpha.clamp(0., 1.)).child(
                        // GPUI derives an intrinsic aspect ratio before ObjectFit runs.
                        // Size to the authored quad, including nonuniform HUD scaling.
                        img(art.clone())
                            .absolute().inset_0()
                            .size_full()
                            .aspect_ratio((r.width * sx).max(1.) / (r.height * sy).max(1.))
                            .object_fit(ObjectFit::Fill)
                            .grayscale(*gray),
                    )
                }
                Paint::LineQuad(..) => {
                    // One canvas per uninterrupted run, including all 16 segments
                    // of an order marker. Keep each segment's own alpha and clip.
                    let lines: Vec<_> = run.iter().map(|(_, paint)| {
                        let Paint::LineQuad(v, start, end) = paint else { unreachable!() };
                        let points = v.map(|[a, b]| point(px((a - x) * sx), px((b - y) * sy)));
                        (points, *start, *end)
                    }).collect();
                    div().absolute().inset_0().child(canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            for (points, start, end) in lines {
                                let mut path = PathBuilder::fill();
                                path.move_to(bounds.origin + points[0]);
                                for p in &points[1..] {
                                    path.line_to(bounds.origin + *p);
                                }
                                path.close();
                                let Ok(path) = path.build() else { continue };
                                if start == end {
                                    window.paint_path(path, rgba(start));
                                } else {
                                    let axis = points[2] - points[1];
                                    let angle = f32::from(axis.x).atan2(-f32::from(axis.y)).to_degrees();
                                    window.paint_path(path, linear_gradient(
                                        angle, linear_color_stop(rgba(start), 0.),
                                        linear_color_stop(rgba(end), 1.),
                                    ));
                                }
                            }
                        },
                    ).size_full())
                }
                Paint::Triangle(v, c) => {
                    let points = v.map(|[a, b]| point(px((a - x) * sx), px((b - y) * sy)));
                    let c = *c;
                    div().absolute().inset_0().child(
                        canvas(
                            |_, _, _| (),
                            move |b, _, w, _| {
                                let mut path = PathBuilder::fill();
                                path.move_to(b.origin + points[0]);
                                path.line_to(b.origin + points[1]);
                                path.line_to(b.origin + points[2]);
                                path.close();
                                if let Ok(path) = path.build() {
                                    w.paint_path(path, rgba(c));
                                }
                            },
                        )
                        .size_full(),
                    )
                }
                Paint::Label(label, family, bold) => {
                    let font = label.font_size * sy;
                    let mut el = rect(label.bounds, x, y)
                        .flex()
                        .text_size(px(font))
                        .line_height(px(font * 1.2))
                        .text_color(rgba(color(label.color)));
                    if !family.is_empty() {
                        el = el.font_family(family);
                    }
                    if *bold {
                        el = el.font_weight(FontWeight::BOLD);
                    }
                    if label.single_line || !label.word_wrap {
                        el = el.whitespace_nowrap();
                    } else {
                        // WND wrapped text is limited to the authored canvas.
                        el = el.overflow_hidden();
                    }
                    el = match label.alignment {
                        TextAlignment::Center => el.justify_center().text_center(),
                        TextAlignment::Right => el.justify_end().text_right(),
                        _ => el,
                    };
                    el = match label.vertical_alignment {
                        VerticalAlignment::Top => el,
                        VerticalAlignment::Middle => el.items_center(),
                        VerticalAlignment::Bottom => el.items_end(),
                    };
                    el.child(label.text.clone())
                }
            };
            layer = layer.child(if let Some(r) = mask {
                rect(r, 0., 0.).overflow_hidden().child(child)
            } else {
                child
            });
        }
        if let Some(hud) = hud {
            layer = hud.paint_placement(layer, window);
            layer = hud.paint_damage(layer, sx, sy);
            if let Some(banner) = &hud.outcome {
                layer = banner.paint(layer, sx, sy);
            }
            layer = hud.paint_pointer(layer, window);
        }
        Some(layer)
    }
}

#[cfg(test)]
pub(super) fn check_retail_surface(script: &std::path::Path, replay: bool) {
    use game_client::gui::game_window::WindowEventEffects;
    let mut manager = WindowManager::new();
    let (layout, _) = WindowEventEffects::with_standalone(|effects| {
        manager.create_layout_with_windows(script.to_str().unwrap(), effects).unwrap()
    });
    layout.borrow().hide(&mut manager, false);
    let root = layout.borrow().get_first_window().unwrap();
    let id = root.borrow().get_id();
    let mut surface = Surface::default();
    surface.start_frame(&[], None);
    if replay {
        assert!(surface.begin(None, &manager, None).contains(&id));
        assert_eq!(root.borrow().children().len(), 5);
        root.borrow().children()[0].borrow_mut().clear_status(WindowStatus::SEE_THRU);
        surface.start_frame(&[], None);
        assert!(!surface.begin(None, &manager, None).contains(&id));
    } else {
        assert!(!surface.begin(None, &manager, None).contains(&id));
        root.borrow_mut().clear_status(WindowStatus::IMAGE);
        surface.start_frame(&[], None);
        assert!(surface.begin(None, &manager, None).contains(&id));
        surface.push_control(72);
        surface.push_control(id);
        surface.push_control(73);
        assert!(matches!(surface.next.as_slice(), [
            (_, Paint::Control(72)), (_, Paint::Rect(_, 0x020202ff)), (_, Paint::Control(73))
        ]));
        surface.start_frame(&[], None);
        assert!(surface.reset_cover.is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::gui::ui_renderer::UIVertex;

    fn sample_video_frame(surface: &mut Surface, images: &Arc<Images>) {
        surface.start_frame(&[21], Some(images));
        let image = gpui_image(image::DynamicImage::new_rgba8(2, 2));
        surface.video.push(image.clone());
        surface.next.push((
            None,
            Paint::Image(UIRect::new(0., 0., 2., 2.), image, false, 1.),
        ));
        surface.publish();
        assert!(surface.finish_frame(true));
    }

    #[test]
    fn image_collection_change_retires_old_world_even_after_owner_drops() {
        let mut surface = Surface::default();
        let old = Arc::new(Images::default());
        sample_video_frame(&mut surface, &old);
        let previous = Arc::downgrade(&old);
        drop(old);
        assert!(previous.upgrade().is_none());
        let new = Arc::new(Images::default());
        surface.start_frame(&[42], Some(&new));
        assert_eq!(surface.ids, [42]);
        assert!(surface.video.is_empty() && surface.current.is_empty());
        assert_eq!(surface.retired.len(), 1);
        surface.publish();
        assert!(surface.finish_frame(true));
    }

    #[test]
    fn empty_repaint_discards_previous_video_exactly_once() {
        let mut surface = Surface::default();
        let images = Arc::new(Images::default());
        sample_video_frame(&mut surface, &images);
        for changed in [true, false] {
            surface.start_frame(&[], Some(&images));
            surface.publish();
            assert_eq!(surface.finish_frame(true), changed);
            assert!(surface.current.is_empty() && surface.video.is_empty());
            assert_eq!(surface.retired.len(), 1);
        }
    }

    #[test]
    fn skipped_ticks_preserve_paint_but_abandoned_and_disabled_frames_do_not() {
        let mut surface = Surface::default();
        let images = Arc::new(Images::default());
        for enabled in [true, false] {
            sample_video_frame(&mut surface, &images);
            assert!(!surface.finish_frame(true));
            assert_eq!(surface.current.len(), 1);
            if enabled {
                surface.start_frame(&[21], Some(&images));
            }
            assert!(surface.finish_frame(enabled));
            assert!(surface.current.is_empty() && surface.video.is_empty());
            assert!(surface.images.is_none() && surface.ids.is_empty());
            assert_eq!(surface.retired.len(), 1);
            surface.retired.clear();
            assert!(!surface.finish_frame(enabled));
        }
    }

    #[test]
    fn additive_blending_keeps_the_destination_aware_wgpu_pass() {
        let mut surface = Surface::default();
        let draw = WindowPaint {
            vertices: &[], indices: &[], texture: None, video: None,
            text: None, blend: UIBlendMode::Additive, clip: None,
        };
        assert!(surface.push(&draw, &mut false).is_none());
        assert!(surface.next.is_empty());
    }

    #[test]
    fn single_line_labels_cannot_escape_their_row_through_line_breaks() {
        let label = TextLayout {
            text: "Cold Fusion\r\nReactor".into(),
            font_size: 12.,
            color: [1.; 4],
            bounds: UIRect::new(10., 20., 140., 16.),
            alignment: TextAlignment::Center,
            vertical_alignment: VerticalAlignment::Middle,
            word_wrap: false,
            single_line: true,
        };
        let mut surface = Surface::default();
        let draw = WindowPaint {
            vertices: &[],
            indices: &[],
            texture: None,
            video: None,
            text: Some((&label, "Times New Roman", true)),
            blend: UIBlendMode::Alpha,
            clip: Some(label.bounds),
        };
        surface.push(&draw, &mut false).unwrap();
        let (clip, Paint::Label(projected, family, true)) = &surface.next[0] else {
            panic!("expected bold label")
        };
        assert_eq!(*clip, Some(label.bounds));
        assert_eq!(family.as_str(), "Times New Roman");
        assert_eq!(projected.text, "Cold Fusion Reactor");
        assert_eq!(label.text, "Cold Fusion\r\nReactor");
    }

    #[test]
    fn scissors_round_in_attachment_pixels_and_reject_empty_regions() {
        let clip = |r| scissor(r, (200, 150), 2., 1.25);
        assert_eq!(
            clip(UIRect::new(-4.25, 4.1, 12.5, 2.)),
            Some(UIRect::new(0., 4., 8.5, 2.4))
        );
        assert_eq!(
            clip(UIRect::new(199.8, 0., 12., 8.)),
            Some(UIRect::new(199.5, 0., 0.5, 8.))
        );
        assert!(clip(UIRect::new(2.2, 2., 0., 1.)).is_none());
        assert!(clip(UIRect::new(200., 10., 12., 1.)).is_none());
        assert!(clip(UIRect::new(-20., 0., 10., 1.)).is_none());
    }

    #[test]
    fn clipped_quads_keep_their_extent_and_paths_keep_triangle_order() {
        let vertex = |x, y| UIVertex {
            position: [x, y, 0.],
            tex_coord: [0.; 2],
            color: [1., 0.5, 0., 1.],
        };
        let vertices = [
            vertex(2., 4.),
            vertex(12., 4.),
            vertex(12., 9.),
            vertex(2., 9.),
        ];
        let clip = UIRect::new(3., 4., 7., 5.);
        let paint = |indices| WindowPaint {
            vertices: &vertices,
            indices,
            texture: None,
            video: None,
            text: None,
            blend: UIBlendMode::Alpha,
            clip: Some(clip),
        };
        let mut surface = Surface::default();
        surface
            .push(&paint(&[0, 1, 2, 0, 2, 3]), &mut false)
            .unwrap();
        surface.push(&paint(&[2, 1, 0]), &mut false).unwrap();
        assert_eq!(surface.next.len(), 2);
        assert_eq!(surface.next[0].0, Some(clip));
        assert!(surface.next[0].1 == Paint::Rect(UIRect::new(2., 4., 10., 5.), 0xff8000ff));
        assert!(surface.next[1].1 == Paint::Triangle([[12., 9.], [12., 4.], [2., 4.]], 0xff8000ff));
    }

    #[test]
    fn pause_roots_stay_with_the_menu_during_the_hud_handoff() {
        crate::game_logic::ensure_world_ambient();
        let mut manager = WindowManager::new();
        let mut surface = Surface::default();
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            let mut make = |name: &str, hidden: bool| {
                let root = manager.create_window(None, 0, 0, 160, 40, effects).unwrap();
                root.borrow_mut().set_name(name);
                root.borrow_mut().hide(hidden, &mut manager).unwrap();
                root.borrow().get_id()
            };
            let full = make("QuitMenu.wnd:QuitMenuParent", false);
            let replay = make("QuitNoSave.wnd:QuitMenuParent", true);
            let dialog = make("QuitMessageBox.wnd:Parent", false);
            surface.start_frame(&[17], None);
            let ids = surface.begin(None, &manager, None);
            assert!(ids.contains(&17) && ids.contains(&full) && ids.contains(&replay));
            assert!(!ids.contains(&dialog));
        });
    }

    #[test]
    fn animated_lines_preserve_both_endpoints_and_clip_boundaries() {
        let mut surface = Surface::default();
        let mut vertices = [[0., 1.], [1., 0.], [5., 4.], [4., 5.]].map(|[x, y]| UIVertex {
            position: [x, y, 0.],
            tex_coord: [0.; 2],
            color: [1., 0., 0., 0.5],
        });
        let clip = UIRect::new(1., 1., 5., 5.);
        for mask in [None, None, Some(clip)] {
            surface.push(&WindowPaint {
                vertices: &vertices, indices: &[0, 1, 2, 0, 2, 3],
                texture: None, video: None, text: None,
                blend: UIBlendMode::Alpha, clip: mask,
            }, &mut false).unwrap();
            for v in &mut vertices[2..] {
                v.color = [0., 1., 0., 0.];
            }
        }
        assert!(matches!(surface.next[0].1, Paint::LineQuad(_, 0xff000080, 0xff000080)));
        assert!(matches!(surface.next[1].1, Paint::LineQuad(_, 0xff000080, 0x00ff0000)));
        assert_eq!(surface.next.chunk_by(same_canvas).map(<[_]>::len).collect::<Vec<_>>(), [2, 1]);
        assert_eq!(surface.next[2].0, Some(clip));
    }

    #[test]
    fn foreground_stays_above_delegated_cameos_and_below_later_controls() {
        let mut surface = Surface::default();
        surface.start_frame(&[17, 19], None);
        surface.radar_id = Some(18);
        let rect = UIRect::new(0., 0., 128., 128.);
        surface.next.push((None, Paint::Rect(rect, 0x101010ff)));
        surface.push_control(17);
        surface.push_control(18);
        surface.next.push((None, Paint::Rect(rect, 0xffffff40)));
        surface.push_control(19);
        surface.publish();
        assert!(matches!(
            surface.current.as_slice(),
            [
                (_, Paint::Rect(_, 0x101010ff)),
                (_, Paint::Control(17)),
                (_, Paint::Radar),
                (_, Paint::Rect(_, 0xffffff40)),
                (_, Paint::Control(19))
            ]
        ));
        // A restored window tree may reuse the old radar ID for a button.
        surface.start_frame(&[18], None);
        surface.push_control(18);
        surface.publish();
        assert!(matches!(
            surface.current.as_slice(),
            [(_, Paint::Control(18))]
        ));
    }

    #[test]
    fn repeated_tiles_never_cross_a_clip_tint_fade_or_control() {
        let art = gpui_image(image::DynamicImage::new_rgba8(2, 2));
        let rect = UIRect::new(0., 0., 16., 16.);
        let tile = |x, clip, gray, opacity| {
            (clip, Paint::Image(UIRect { x, ..rect }, art.clone(), gray, opacity))
        };
        let paints = [
            tile(0., None, false, 1.), tile(16., None, false, 1.),
            tile(32., Some(rect), false, 1.), tile(48., Some(rect), true, 1.),
            tile(64., Some(rect), true, 0.5), tile(80., Some(rect), true, 0.5),
            (None, Paint::Control(7)), tile(96., None, false, 1.),
            (None, Paint::Image(rect, gpui_image(image::DynamicImage::new_rgba8(2, 2)), false, 1.)),
        ];
        assert_eq!(paints.chunk_by(same_canvas).map(<[_]>::len).collect::<Vec<_>>(),
            [2, 1, 1, 1, 1, 1, 1, 1]);
    }

    #[test]
    fn command_well_keeps_scanline_phase_trim_and_custom_atlases() {
        for (file, top, left, right) in [
            ("sacommandbar.tga", 64, 220, 608),
            ("SNCommandBar.tga", 71, 224, 606),
            ("SUCommandBar.tga", 55, 219, 604),
        ] {
            let mut art = image::DynamicImage::new_rgba8(799, 255 - top);
            let pixels = art.as_mut_rgba8().unwrap();
            for y in 156..=241 {
                for x in [left + 10, 400, right - 10] {
                    pixels.put_pixel(x, y - top, image::Rgba([y as u8, 0, 0, 255]));
                }
            }
            let original = art.clone();
            flatten_command_well("custom.tga", top, &mut art);
            assert_eq!(art, original);
            flatten_command_well(file, top, &mut art);
            let value = |x, y| art.as_rgba8().unwrap().get_pixel(x, y - top)[0];
            assert_eq!((value(left, 146), value(right - 1, 147)), (156, 157));
            assert_eq!((value(left - 1, 180), value(right, 180)), (0, 0));
            assert_eq!((value(400, 249), value(400, 250)), (241, 0));
        }
    }

    #[test]
    fn projected_atlas_honors_crop_rotation_tint_and_bgra() {
        let mut sheet = image::RgbaImage::new(4, 1);
        sheet.put_pixel(1, 0, image::Rgba([200, 40, 20, 255]));
        sheet.put_pixel(2, 0, image::Rgba([10, 80, 90, 100]));
        let page = image::DynamicImage::ImageRgba8(sheet);
        let image = crop(&page, "", UIRect::new(0.25, 0., 0.5, 1.), true, [128, 255, 255]).unwrap();
        assert_eq!(
            image.as_bytes(0).unwrap(),
            &[90, 80, 5, 100, 20, 40, 100, 255]
        );
        assert!(crop(&page, "", UIRect::new(1., 0., 0., 1.), false, [255; 3]).is_none());
    }
}
