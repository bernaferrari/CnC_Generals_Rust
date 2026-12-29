//! W3DLeftHUDDraw / W3DRadar::draw for the GPUI host. WND and native HUD share one projection.
//! Use the final render camera and the receiving UI's event receipt sink.
use crate::graphics::ui_radar::NativeRadarFrame;
use crate::game_logic::GameMode;
use game_client::gui::{WindowStatus, window_manager::WindowManager};
use game_engine::common::system::radar::{
    ICoord2D, RADAR_CELL_HEIGHT, RADAR_CELL_WIDTH, RGBAColorInt, RadarEventMarkerKind,
    RadarEventType, RadarHeroReticleRect, RadarViewBoxLine, Region3D, clip_line_to_rect,
    radar_draw_positions, radar_event_marker, W3D_RADAR_OVERLAY_REFRESH_RATE,
};
use gpui_kit::{
    Div, ObjectFit, PathBuilder, RenderImage, Window, canvas, div, img, linear_color_stop,
    linear_gradient, point, prelude::*, px, rgb, rgba,
};
use std::sync::Arc;

type Image = Arc<RenderImage>;

#[derive(Clone, Copy, Default, PartialEq)]
struct Rect(i32, i32, i32, i32);

impl Rect {
    fn layer(self, sx: f32, sy: f32) -> Div {
        div()
            .absolute()
            .left(px(self.0 as f32 * sx))
            .top(px(self.1 as f32 * sy))
            .w(px(self.2 as f32 * sx))
            .h(px(self.3 as f32 * sy))
    }
}

/// The radar stores its southern row first. GPUI stores its northern row first
/// and consumes BGRA. Do both conversions only when a texture changes.
#[cfg(test)]
fn texture(bytes: &[u8]) -> Option<Image> {
    texture_owned(bytes.to_vec(), false)
}

fn texture_owned(bytes: Vec<u8>, mirror_x: bool) -> Option<Image> {
    let mut pixels = image::RgbaImage::from_raw(RADAR_CELL_WIDTH, RADAR_CELL_HEIGHT, bytes)?;
    if mirror_x {
        image::imageops::rotate180_in_place(&mut pixels);
    } else {
        image::imageops::flip_vertical_in_place(&mut pixels);
    }
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

fn terrain_chart(mode: GameMode) -> bool {
    matches!(mode, GameMode::Skirmish | GameMode::Multiplayer | GameMode::Lan | GameMode::Internet)
}

// Keep the mask opaque above the blip layer. Only static terrain contributes
// to the chart, never a building, resource marker or last-known contact.
fn chart_color(pixel: &[u8]) -> [u8; 4] {
    let [r, g, b, a] = [pixel[0], pixel[1], pixel[2], pixel[3]];
    let luma = (3 * u16::from(r) + 6 * u16::from(g) + u16::from(b)) / 10;
    let shade = 12 + (luma * 3 / 10).min(54) as u8;
    if a == 0 {
        [14, 19, 24, 255]
    } else if b > r.saturating_add(16) && b > g {
        [shade / 2, shade.saturating_sub(3), shade + 9, 255]
    } else {
        [shade, shade + 5, shade + 9, 255]
    }
}

// The displayed light may lag a retreat. Cover any non-clear cell with
// the frozen terrain itself so the fade can never uncover a stale blip.
fn paint_chart(mask: &mut [u8], chart: &[[u8; 4]], light: &[u8]) {
    for ((cell, terrain), &level) in mask.as_chunks_mut::<4>().0.iter_mut().zip(chart).zip(light) {
        let dark = chart_color(terrain);
        if cell[3] == 0 {
            cell.copy_from_slice(&dark);
            cell[3] = 255 - level;
        } else {
            let t = u16::from(level);
            for c in 0..3 {
                cell[c] = ((u16::from(terrain[c]) * t + u16::from(dark[c]) * (255 - t) + 127) / 255) as u8;
            }
            cell[3] = 255;
        }
    }
}

#[derive(Default)]
pub(crate) struct Radar {
    pub(crate) hero_reticle: Option<Image>,
    owner: Option<Arc<()>>,
    extent: Region3D,
    bounds: Rect,
    map: Rect,
    // Native camera looks toward +Z with +Y up, so screen right is -X.
    // Keep the legacy window-backed radar in its original coordinates.
    mirror_x: bool,
    layers: [Option<Image>; 3],
    terrain_generation: u64,
    shroud_revision: u64,
    chart: Vec<[u8; 4]>,
    fog: game_client::terrain::terrain_visual::FogField,
    sight: Vec<u8>,
    overlay_frame: u32,
    overlay_rgba: Vec<u8>,
    heroes: Vec<u32>,
    reticles: Vec<RadarHeroReticleRect>,
    lines: Vec<RadarViewBoxLine>,
    retired: Vec<Image>,
    dirty: bool,
    pub(in crate::cnc_game_engine) pan_button: Option<gpui_kit::MouseButton>,
}

impl Radar {
    pub(crate) fn is_empty(&self) -> bool {
        self.owner.is_none()
    }

    pub(crate) fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub(crate) fn release_retired(&mut self, window: &mut Window) {
        for image in self.retired.drain(..) {
            let _ = window.drop_image(image);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.pan_button = None;
        self.chart.clear();
        self.dirty |= self.owner.take().is_some();
        self.retired
            .extend(self.layers.iter_mut().filter_map(Option::take));
        self.overlay_rgba.clear();
        self.heroes.clear();
        self.reticles.clear();
        self.lines.clear();
    }

    /// A hidden radar can reuse the hero artwork. A detached host cannot.
    pub(crate) fn reset(&mut self) {
        self.clear();
        if let Some(icon) = self.hero_reticle.take() {
            self.retired.push(icon);
        }
    }

    pub(crate) fn update(
        &mut self,
        frame: &NativeRadarFrame,
        windows: &WindowManager,
    ) -> Option<i32> {
        let result = self.capture(frame, windows);
        if result.is_none() {
            self.clear();
        }
        result
    }

    fn replace(&mut self, index: usize, data: &[u8]) -> Option<()> {
        self.replace_owned(index, data.to_vec())
    }

    fn replace_owned(&mut self, index: usize, data: Vec<u8>) -> Option<()> {
        let next = texture_owned(data, self.mirror_x)?;
        if let Some(previous) = self.layers[index].replace(next) {
            self.retired.push(previous);
        }
        self.dirty = true;
        Some(())
    }

    fn capture(&mut self, frame: &NativeRadarFrame, windows: &WindowManager) -> Option<i32> {
        frame.presentation().filter(|r| r.is_radar_shown())?;
        let left = windows.find_window_by_name("ControlBar.wnd:LeftHUD")?;
        let left = left.borrow();
        // The LeftHUD draw callback checks for a readable movie before
        // emitting the radar marker. A handle can exist between decoded frames.
        // A replaced callback still owns its draw. Visible children are
        // independent and keep their usual positions above the radar.
        if !left.has_radar_draw_callback()
            || left.is_hidden()
            || left.get_status().contains(WindowStatus::SEE_THRU)
        {
            return None;
        }
        let mut parent = left.get_parent();
        while let Some(node) = parent {
            let node = node.borrow();
            if node.is_hidden() {
                return None;
            }
            parent = node.get_parent();
        }
        let (x, y) = left.get_screen_position();
        let (w, h) = left.get_size();
        self.capture_rect(frame, Rect(x, y, w, h), false)?;
        Some(left.get_id())
    }

    fn capture_rect(
        &mut self,
        frame: &NativeRadarFrame,
        Rect(x, y, w, h): Rect,
        use_chart: bool,
    ) -> Option<()> {
        let radar = frame.presentation()?;
        if w <= 2 || h <= 2 {
            return None;
        }
        let bounds = Rect(x + 1, y + 1, w - 2, h - 2);
        let extent = radar.map_extent();
        let (ul, lr) = radar_draw_positions(bounds.0, bounds.1, bounds.2, bounds.3, extent);
        let (mw, mh) = (lr.x - ul.x, lr.y - ul.y);
        if mw <= 0 || mh <= 0 {
            return None;
        }
        let map = Rect(ul.x, ul.y, mw, mh);
        self.dirty |= self.bounds != bounds || self.map != map;
        self.bounds = bounds;
        self.map = map;
        let fresh = self.extent != extent
            || !self
                .owner
                .as_ref()
                .is_some_and(|owner| Arc::ptr_eq(owner, radar.identity()));
        if fresh {
            self.pan_button = None;
        }
        if fresh || self.terrain_generation != radar.terrain_generation() {
            self.replace(0, radar.get_terrain_texture())?;
            self.terrain_generation = radar.terrain_generation();
        }
        let tick = radar.current_frame();
        // W3DRadar.cpp:1373 samples every sixth client frame. A GPUI
        // repaint can span several simulation frames (seek, fast forward,
        // window resize). Consume the newest completed interval once even
        // when no repaint landed on the exact multiple of six.
        if fresh || tick < self.overlay_frame
            || tick / W3D_RADAR_OVERLAY_REFRESH_RATE
                != self.overlay_frame / W3D_RADAR_OVERLAY_REFRESH_RATE
        {
            // The six-frame sample also updates hero membership. A stationary
            // blip layer can keep its GPUI texture while the markers animate.
            let pixels = radar.build_object_overlay_texture_rgba();
            if fresh || self.overlay_rgba != pixels {
                self.replace(1, pixels)?;
                self.overlay_rgba.clear();
                self.overlay_rgba.extend_from_slice(pixels);
            }
            self.overlay_frame = tick;
            self.heroes = radar.build_hero_reticle_object_ids();
        }
        let had_chart = !self.chart.is_empty();
        let changed = fresh || use_chart != had_chart;
        if changed {
            self.chart.clear();
            if use_chart {
                // Freeze the background for this radar owner. Later terrain
                // repaints (e.g. a destroyed bridge) cannot update unseen cells.
                self.chart.extend(radar.get_terrain_texture().as_chunks::<4>().0.iter().map(|p| [p[0], p[1], p[2], p[3]]));
            }
        }
        let revised = changed || self.shroud_revision != radar.shroud_revision();
        let mask = radar.build_shroud_texture_rgba();
        if use_chart {
            if revised {
                self.sight.clear();
                self.sight.extend(mask.as_chunks::<4>().0.iter().map(|p| 255 - p[3]));
                if self.sight.len() != (RADAR_CELL_WIDTH * RADAR_CELL_HEIGHT) as usize {
                    return None;
                }
                if changed {
                    self.fog.reset(RADAR_CELL_WIDTH, RADAR_CELL_HEIGHT, &self.sight);
                } else {
                    self.fog.retarget(&self.sight, [0, 0, RADAR_CELL_WIDTH, RADAR_CELL_HEIGHT]);
                }
            }
            let dt = self.fog.frame_seconds();
            if self.fog.advance(dt).is_some() || revised {
                let mut painted = mask.to_vec();
                paint_chart(&mut painted, &self.chart, self.fog.texels());
                self.replace_owned(2, painted)?;
            }
        } else if revised {
            self.replace(2, mask)?;
        }
        self.shroud_revision = radar.shroud_revision();
        self.extent = extent;
        self.owner = Some(radar.identity().clone());

        // W3DRadar::drawIcons is optional. A missing or still-decoding icon
        // must not discard terrain, blips, shroud or event animations.
        let mut reticles = if let Some(icon) = self
            .hero_reticle
            .as_ref()
            .filter(|_| !self.heroes.is_empty())
        {
            let size = icon.size(0);
            radar.build_hero_reticle_rects_for_objects(
                &self.heroes,
                ul.x,
                ul.y,
                mw,
                mh,
                size.width.into(),
                size.height.into(),
            )
        } else {
            Vec::new()
        };
        if self.mirror_x {
            for rect in &mut reticles {
                (rect.x1, rect.x2) = (ul.x + lr.x - rect.x2, ul.x + lr.x - rect.x1);
            }
        }
        self.dirty |= self.reticles != reticles;
        self.reticles = reticles;

        let mut lines = Vec::with_capacity(radar.draw_events().len() * 3 + 4);
        for event in radar.draw_events() {
            let kind = if event.event_type == RadarEventType::BeaconPulse {
                RadarEventMarkerKind::Beacon
            } else {
                RadarEventMarkerKind::Generic
            };
            let marker = radar_event_marker(event, tick, ul.x, ul.y, mw, mh, kind);
            let [a, b, c] = marker.points;
            for (p, q) in [(a, b), (b, c), (c, a)] {
                if let Some((start, end)) = clip_line_to_rect(p, q, ul.x, ul.y, mw, mh) {
                    lines.push(RadarViewBoxLine {
                        start,
                        end,
                        start_color: marker.color1,
                        end_color: marker.color2,
                    });
                }
            }
        }
        if let Some(view) = frame.view_box() {
            lines.extend(radar.build_view_box_lines(
                view.origin_world,
                view.corners,
                ul.x,
                ul.y,
                mw,
                mh,
                x,
                y,
                w,
                h,
            ));
        }
        if self.mirror_x {
            for line in &mut lines {
                line.start.x = ul.x + lr.x - line.start.x;
                line.end.x = ul.x + lr.x - line.end.x;
            }
        }
        lines.retain(|line| line.start != line.end);
        self.dirty |= self.lines != lines;
        self.lines = lines;
        Some(())
    }

    pub(in crate::cnc_game_engine) fn update_native(
        &mut self,
        engine: &mut super::super::CnCGameEngine,
        visible: bool,
        window: &mut Window,
    ) -> bool {
        use crate::graphics::radar_view::RadarCamera;
        self.mirror_x = true;
        if visible && engine.native_bar_visible() {
            let camera = RadarCamera::capture(
                &engine.game_logic.view.session_view,
                engine.game_logic.radar().terrain_average_z(),
            ).with_matrices(
                engine.displayed_view_matrix(),
                engine.game_logic.view.session_view.camera.projection_matrix,
            );
            let frame = NativeRadarFrame::capture(
                camera,
                engine.game_logic.radar(),
                engine.control.game_client.in_game_ui_subsystem(),
            );
            self.hero_reticle = engine.application.gpui_menu.as_ref()
                .and_then(|host| host.surface.radar.hero_reticle.clone());
            let [_, _, w, h] = engine.native_radar_rect(window).map(|v| v as i32);
            let observer = engine.native_radar_observer();
            if let Some(radar) = frame.presentation()
                .filter(|r| r.is_radar_shown() || (observer && !r.is_radar_hidden()))
                && self.capture_rect(&frame, Rect(0, 0, w, h), terrain_chart(engine.game_logic.game_mode())).is_some()
            {
                NativeRadarFrame::admit(radar, engine.control.game_client.in_game_ui_subsystem_mut());
            } else {
                self.clear();
            }
        } else {
            self.clear();
            // The shared HUD owns this atlas image and retires it at teardown.
            self.hero_reticle = None;
        }
        self.release_retired(window);
        self.take_dirty()
    }

    pub(in crate::cnc_game_engine) fn native_hit(&self, x: i32, y: i32) -> bool {
        let Rect(mx, my, mw, mh) = self.map;
        !self.is_empty() && x >= mx && x < mx + mw && y >= my && y < my + mh
    }

    // Reuse the radar textures, including shroud. The preview has no independent
    // access to world objects and cannot reveal contacts through fog.
    fn detail_rect(&self, position: glam::Vec3, w: f32, h: f32) -> Option<Rect> {
        let lo = self.extent.lo;
        let hi = self.extent.hi;
        let (dx, dz) = (hi.x - lo.x, hi.y - lo.y);
        if self.is_empty() || dx <= 0. || dz <= 0. || !position.is_finite() {
            return None;
        }
        let scale = w / (dx.max(dz) * 0.26).clamp(180., 800.);
        let x = if self.mirror_x { hi.x - position.x } else { position.x - lo.x };
        Some(Rect(
            (w * 0.5 - x * scale).round() as i32,
            (h * 0.5 - (hi.y - position.z) * scale).round() as i32,
            (dx * scale).round() as i32,
            (dz * scale).round() as i32,
        ))
    }

    pub(in crate::cnc_game_engine) fn damage_preview(
        &self, position: glam::Vec3, w: f32, h: f32,
    ) -> Option<Div> {
        let rect = self.detail_rect(position, w, h)?;
        let mut map = rect.layer(1., 1.);
        for image in &self.layers {
            map = map.child(img(image.as_ref()?.clone()).absolute().inset_0()
                .size_full().aspect_ratio(rect.2 as f32 / rect.3 as f32)
                .object_fit(ObjectFit::Fill));
        }
        Some(div().relative().w(px(w)).h(px(h)).overflow_hidden()
            .bg(rgb(0x071321)).child(map)
            .children((-3..=3).map(|i| div().absolute().top_0().h_full()
                .left(px(w * 0.5 + i as f32 * 20.)).w(px(1.)).bg(rgba(0x99def933))))
            .children((-1..=1).map(|i| div().absolute().left_0().w_full()
                .top(px(h * 0.5 + i as f32 * 20.)).h(px(1.)).bg(rgba(0x99def933))))
            .child(div().absolute().left(px(w * 0.5 - 10.)).top(px(h * 0.5 - 10.))
                .size(px(20.)).rounded_full().border_2().border_color(rgb(0xff9859)))
            .child(div().absolute().left(px(w * 0.5 - 2.)).top(px(h * 0.5 - 2.))
                .size(px(4.)).rounded_full().bg(rgb(0xffefe4))))
    }

    pub(crate) fn paint(&self, mut layer: Div, sx: f32, sy: f32) -> Div {
        if self.is_empty() {
            return layer;
        }
        let Rect(x, y, w, h) = self.bounds;
        let Rect(mx, my, mw, mh) = self.map;
        layer = layer.child(self.bounds.layer(sx, sy).bg(rgb(0)));
        for edge in [
            (mx > x, Rect(mx, y, 1, h)),
            (mx + mw < x + w, Rect(mx + mw + 1, y, 1, h)),
            (my > y, Rect(x, my, w, 1)),
            (my + mh < y + h, Rect(x, my + mh + 1, w, 1)),
        ] {
            if edge.0 {
                layer = layer.child(edge.1.layer(sx, sy).bg(rgb(0x323232)));
            }
        }
        let picture = |image: &Image, rect: Rect| img(image.clone()).absolute().inset_0()
            .size_full().aspect_ratio((rect.2 as f32 * sx).max(1.) / (rect.3 as f32 * sy).max(1.))
            .object_fit(ObjectFit::Fill);
        for image in self.layers.iter().flatten() {
            layer = layer.child(self.map.layer(sx, sy).child(picture(image, self.map)));
        }
        if let Some(icon) = &self.hero_reticle {
            for r in &self.reticles {
                let rect = Rect(r.x1, r.y1, r.x2 - r.x1, r.y2 - r.y1);
                layer = layer.child(rect.layer(sx, sy).child(picture(icon, rect)));
            }
        }
        if self.lines.is_empty() {
            return layer;
        }
        let lines = self.lines.clone();
        layer.child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let pos = |p: ICoord2D| {
                        point(
                            bounds.origin.x + px(p.x as f32 * sx),
                            bounds.origin.y + px(p.y as f32 * sy),
                        )
                    };
                    let color = |c: RGBAColorInt| rgba(u32::from_be_bytes([c.r, c.g, c.b, c.a]));
                    for line in lines {
                        let mut path = PathBuilder::stroke(px(sx.min(sy).max(0.5)));
                        path.move_to(pos(line.start));
                        path.line_to(pos(line.end));
                        let dx = (line.end.x - line.start.x) as f32 * sx;
                        let dy = (line.end.y - line.start.y) as f32 * sy;
                        if let Ok(path) = path.build() {
                            window.paint_path(
                                path,
                                linear_gradient(
                                    dx.atan2(-dy).to_degrees(),
                                    linear_color_stop(color(line.start_color), 0.),
                                    linear_color_stop(color(line.end_color), 1.),
                                ),
                            );
                        }
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::radar_view::RadarCamera;
    use game_client::core::subsystems::InGameUISubsystem;
    use game_client::gui::{
        game_window::WindowEventEffects, window_draw_context::WindowDrawContext,
    };
    use game_engine::common::system::radar::{
        Coord3D, RadarObject, RadarPriorityType, RadarSystem,
    };

    #[test]
    fn terrain_only_chart_preserves_visibility_and_campaign_blackout() {
        for mode in [GameMode::Skirmish, GameMode::Multiplayer, GameMode::Lan, GameMode::Internet] {
            assert!(terrain_chart(mode));
        }
        for mode in [GameMode::SinglePlayer, GameMode::Shell, GameMode::Replay, GameMode::None] {
            assert!(!terrain_chart(mode));
        }
        let hill = chart_color(&[190, 180, 140, 255]);
        let water = chart_color(&[40, 70, 105, 255]);
        assert!(hill[0] > water[0] && hill[2] < 80);
        assert!(water[2] > water[0]);
        let mut mask = [0, 0, 0, 0, 0, 0, 0, 127, 0, 0, 0, 255];
        let terrain = [[190, 180, 140, 255], [190, 180, 140, 255], [40, 70, 105, 255]];
        paint_chart(&mut mask, &terrain, &[255, 128, 0]);
        assert_eq!(mask[3], 0);
        assert_eq!(mask[7], 255);
        assert!(mask[4] > hill[0] && mask[4] < terrain[1][0]);
        assert_eq!(mask[8..], water);
        assert_eq!(mask[11], 255, "unseen contacts must stay fully covered");
        paint_chart(&mut mask, &terrain, &[255; 3]);
        assert_eq!(mask[8..], terrain[2], "a retreat hides contacts even before the fade begins");
    }

    #[test]
    fn native_radar_without_windows_rejects_letterbox_and_reuses_layers_on_resize() {
        let mut owner = RadarSystem::new();
        owner.new_map_owned(Coord3D::new(0., 0., 0.), Coord3D::new(256., 128., 0.), &[]);
        owner.force_on(true);
        let mut ui = InGameUISubsystem::default();
        ui.set_radar_presentation(Arc::new(owner.presentation()));
        let camera = RadarCamera::capture(&crate::presentation_frame::SessionView::default(), 0.);
        let frame = NativeRadarFrame::capture(camera, &owner, Some(&ui));
        let mut radar = Radar::default();
        radar.mirror_x = true;
        radar.capture_rect(&frame, Rect(0, 0, 130, 130), true).unwrap();
        // North is up. Ground coordinates use X/Z, altitude has no influence.
        let pos = glam::Vec3::new(64., 91., 96.);
        let Rect(x, y, w, h) = radar.detail_rect(pos, 180., 80.).unwrap();
        assert_eq!((x + 3 * w / 4, y + h / 4), (90, 40));
        assert!(Radar::default().detail_rect(pos, 180., 80.).is_none());
        assert!(radar.native_hit(65, 65));
        assert!(!radar.native_hit(65, 8));
        assert!(!radar.native_hit(130, 65));
        let original = radar.layers.clone();
        radar.capture_rect(&frame, Rect(0, 0, 512, 130), true).unwrap();
        assert!(original == radar.layers);
        assert!(radar.native_hit(255, 65));
        assert!(!radar.native_hit(65, 65));
        radar.clear();
        assert!(!radar.native_hit(255, 65));
    }

    #[test]
    fn map_bottom_is_first_source_row_and_channels_keep_alpha() {
        let mut rgba = vec![0; (RADAR_CELL_WIDTH * RADAR_CELL_HEIGHT * 4) as usize];
        rgba[..4].copy_from_slice(&[255, 192, 16, 123]);
        let image = texture(&rgba).unwrap();
        let offset = ((RADAR_CELL_HEIGHT - 1) * RADAR_CELL_WIDTH * 4) as usize;
        assert_eq!(
            &image.as_bytes(0).unwrap()[offset..offset + 4],
            &[16, 192, 255, 123]
        );
        assert_eq!(&image.as_bytes(0).unwrap()[..4], &[0; 4]);
        let native = texture_owned(rgba, true).unwrap();
        let bytes = native.as_bytes(0).unwrap();
        assert_eq!(&bytes[bytes.len() - 4..], &[16, 192, 255, 123]);
        assert!(texture(&[]).is_none());
    }

    #[test]
    fn only_teardown_retires_the_shared_hero_icon_once() {
        let mut radar = Radar::default();
        radar.hero_reticle = texture(&vec![
            0;
            (RADAR_CELL_WIDTH * RADAR_CELL_HEIGHT * 4) as usize
        ]);
        radar.clear();
        assert!(radar.hero_reticle.is_some());
        radar.reset();
        radar.reset();
        assert!(radar.hero_reticle.is_none());
        assert_eq!(radar.retired.len(), 1);
    }

    #[test]
    fn marker_rotation_fade_and_expiry_are_independent_of_object_uploads() {
        let mut owner = RadarSystem::new();
        owner.new_map_owned(Coord3D::new(0., 0., 0.), Coord3D::new(256., 256., 0.), &[]);
        owner.force_on(true);
        owner.observe_frame(1);
        owner.create_event(
            &Coord3D::new(128., 128., 0.),
            RadarEventType::Information,
            1.,
        );
        let mut ui = InGameUISubsystem::default();
        let mut windows = WindowManager::new();
        let left = WindowEventEffects::with_standalone(|effects| {
            windows.create_window(None, 0, 0, 130, 130, effects).unwrap()
        });
        left.borrow_mut().set_name("ControlBar.wnd:LeftHUD");
        left.borrow_mut().set_radar_draw_callback();
        let camera = RadarCamera::capture(&crate::presentation_frame::SessionView::default(), 0.);
        let mut radar = Radar::default();
        let mut show = |radar: &mut Radar, owner: &mut RadarSystem, tick| {
            owner.update_owned(tick);
            ui.set_radar_presentation(Arc::new(owner.presentation()));
            let frame = NativeRadarFrame::capture(camera, owner, Some(&ui));
            assert_eq!(radar.update(&frame, &windows), Some(left.borrow().get_id()));
            assert!(radar.take_dirty());
            ui.admit_radar_draw(frame.presentation().unwrap())
        };
        assert_eq!(show(&mut radar, &mut owner, 1), 1);
        let initial = radar.lines.clone();
        let layers = radar.layers.clone();
        assert!(initial.len() >= 3);
        assert_eq!(show(&mut radar, &mut owner, 6), 0);
        assert_ne!(initial[0].start, radar.lines[0].start);
        assert_eq!(show(&mut radar, &mut owner, 24), 0);
        assert!(radar.lines[0].start_color.a < initial[0].start_color.a);
        assert_eq!(show(&mut radar, &mut owner, 32), 0);
        assert_eq!(radar.lines.len() + 3, initial.len());
        assert!(radar.layers == layers);
        assert!(radar.retired.is_empty());

        let mut unit = RadarObject::new(1);
        unit.priority = RadarPriorityType::Unit;
        unit.world_pos = Coord3D::new(64., 64., 0.);
        unit.is_local = true;
        unit.object_shroud = game_engine::common::game_common::ObjectShroudStatus::PartialClear;
        owner.add_object(unit);
        // Frames 33 through 36 were skipped. A renderer that only samples
        // exact multiples of six would leave the unit absent at frame 37.
        assert_eq!(show(&mut radar, &mut owner, 37), 0);
        assert!(radar.layers[1] != layers[1]);
        assert_eq!(radar.retired.len(), 1);
    }

    #[test]
    fn only_visible_owned_radar_admits_events_and_reuses_unchanged_textures() {
        let mut owner = RadarSystem::new();
        owner.new_map_owned(Coord3D::new(0., 0., 0.), Coord3D::new(256., 128., 0.), &[]);
        owner.force_on(true);
        let mut hero = RadarObject::new(12);
        hero.priority = RadarPriorityType::Unit;
        hero.world_pos = Coord3D::new(128., 64., 0.);
        hero.is_local = true;
        hero.is_hero = true;
        owner.add_object(hero);
        owner.create_event(
            &Coord3D::new(128., 64., 0.),
            RadarEventType::BeaconPulse,
            1.,
        );
        let mut ui = InGameUISubsystem::default();
        ui.set_radar_presentation(Arc::new(owner.presentation()));
        let camera = RadarCamera::capture(&crate::presentation_frame::SessionView::default(), 0.);
        let frame = NativeRadarFrame::capture(camera, &owner, Some(&ui));
        let mut windows = WindowManager::new();
        let (parent, left) = WindowEventEffects::with_standalone(|effects| {
            let parent = windows
                .create_window(None, 0, 0, 200, 200, effects)
                .unwrap();
            let left = windows
                .create_window(Some(&parent), 0, 0, 130, 130, effects)
                .unwrap();
            (parent, left)
        });
        parent.borrow_mut().set_status(WindowStatus::HIDDEN);
        left.borrow_mut().set_name("ControlBar.wnd:LeftHUD");
        left.borrow_mut().set_radar_draw_callback();
        let mut radar = Radar::default();
        assert_eq!(radar.update(&frame, &windows), None);
        assert!(ui.take_radar_acknowledgments().is_empty());
        parent.borrow_mut().clear_status(WindowStatus::HIDDEN);
        let id = left.borrow().get_id();
        // A child overlay cannot replace the GPUI radar, suppress a movie
        // or get swallowed by the native marker.
        let child_draws = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = child_draws.clone();
        WindowEventEffects::with_standalone(|effects| {
            let child = windows.create_window(Some(&left), 5, 6, 10, 10, effects).unwrap();
            child.borrow_mut().set_draw_callback(move |_, _, _| count.set(count.get() + 1));
        });
        assert_eq!(radar.update(&frame, &windows), Some(id));
        assert_eq!(radar.map.2, 128);
        assert_eq!(radar.map.3, 64);
        assert!(radar.take_dirty());
        assert!(ui.take_radar_acknowledgments().is_empty());
        let ids = [id];
        let mut draw = WindowDrawContext {
            delegated_windows: &ids,
            ..Default::default()
        };
        use game_client::video_buffer::{SoftwareVideoBuffer, VideoBufferHandle, VideoBufferType};
        let movie = VideoBufferHandle::new(SoftwareVideoBuffer::new(VideoBufferType::X8R8G8B8));
        left.borrow_mut().set_video_buffer(Some(movie.clone()));
        assert!(movie.lock().allocate(2, 2));
        assert_eq!(radar.update(&frame, &windows), Some(id));
        frame.draw_windows(&mut windows, &mut draw, Some(&mut ui));
        assert!(ui.take_radar_acknowledgments().is_empty());
        assert_eq!(child_draws.get(), 1);
        movie.lock().free();
        assert_eq!(radar.update(&frame, &windows), Some(id));
        frame.draw_windows(&mut windows, &mut draw, Some(&mut ui));
        assert_eq!(ui.take_radar_acknowledgments().len(), 1);
        assert_eq!(child_draws.get(), 2);
        left.borrow_mut().set_video_buffer(None);
        assert_eq!(radar.update(&frame, &windows), Some(id));
        frame.draw_windows(&mut windows, &mut draw, Some(&mut ui));
        assert!(ui.take_radar_acknowledgments().is_empty());
        assert!(!radar.take_dirty());
        assert!(radar.retired.is_empty());
        let original = radar.layers.clone();
        assert_eq!(radar.heroes, [12]);
        assert!(radar.reticles.is_empty());
        radar.hero_reticle = Some(Arc::new(RenderImage::new([image::Frame::new(
            image::RgbaImage::new(20, 10),
        )])));
        assert_eq!(radar.update(&frame, &windows), Some(id));
        assert_eq!(radar.reticles.len(), 1);
        assert!(radar.take_dirty());
        assert!(radar.layers == original);
        owner.clear_terrain_texture_rgba();
        ui.set_radar_presentation(Arc::new(owner.presentation()));
        let frame = NativeRadarFrame::capture(camera, &owner, Some(&ui));
        assert_eq!(radar.update(&frame, &windows), Some(id));
        assert!(radar.take_dirty());
        assert!(radar.layers[0] != original[0]);
        assert!(radar.layers[1..] == original[1..]);
        assert_eq!(radar.retired.len(), 1);
        left.borrow_mut().set_draw_callback(|_, _, _| {});
        assert_eq!(radar.update(&frame, &windows), None);
        assert!(radar.is_empty());
        assert_eq!(radar.retired.len(), 4);
        assert!(radar.take_dirty());
        radar.clear();
        assert!(!radar.take_dirty());
    }
}
