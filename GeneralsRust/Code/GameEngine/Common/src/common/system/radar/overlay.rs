//! Radar coordinate math, event markers, object overlay texture, hero reticles, and view box.

use generals_game_domain::math::PortableMath as _;
use super::*;

/// Check whether a radar coordinate lies inside the fixed C++ radar cell grid.
///
/// Matches `legalRadarPoint` in `W3DRadar.cpp`.
pub fn legal_radar_point(px: i32, py: i32) -> bool {
    px >= 0 && py >= 0 && px < RADAR_CELL_WIDTH as i32 && py < RADAR_CELL_HEIGHT as i32
}

/// Convert a radar-cell coordinate to a drawn radar pixel coordinate.
///
/// This intentionally preserves the C++ W3D radar Y inversion:
/// `((RADAR_CELL_HEIGHT - 1 - radar.y) * radarHeight / RADAR_CELL_HEIGHT) + upperLeftY`.
pub fn radar_to_pixel(
    radar: &ICoord2D,
    radar_upper_left_x: i32,
    radar_upper_left_y: i32,
    radar_width: i32,
    radar_height: i32,
) -> ICoord2D {
    ICoord2D {
        x: (radar.x * radar_width / RADAR_CELL_WIDTH as i32) + radar_upper_left_x,
        y: (((RADAR_CELL_HEIGHT as i32 - 1 - radar.y) * radar_height) / RADAR_CELL_HEIGHT as i32)
            + radar_upper_left_y,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadarHeroReticleRect {
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadarViewBoxLine {
    pub start: ICoord2D,
    pub end: ICoord2D,
    pub start_color: RGBAColorInt,
    pub end_color: RGBAColorInt,
}

/// Compute the screen rectangle used to draw the radar without distorting map aspect ratio.
///
/// Matches `W3DRadar::draw`/`findDrawPositions`: the returned points are upper-left and
/// lower-right corners inside the requested radar window.
pub fn radar_draw_positions(
    start_x: i32,
    start_y: i32,
    width: i32,
    height: i32,
    extent: Region3D,
) -> (ICoord2D, ICoord2D) {
    if width <= 0 || height <= 0 || extent.width() <= 0.0 || extent.height() <= 0.0 {
        return (
            ICoord2D::new(start_x, start_y),
            ICoord2D::new(start_x + width.max(0), start_y + height.max(0)),
        );
    }

    let ratio_width = extent.width() / width as f32;
    let ratio_height = extent.height() / height as f32;
    let mut ul = ICoord2D::new(0, 0);
    let mut lr = ICoord2D::new(0, 0);

    if ratio_width >= ratio_height {
        let radar_x = extent.width() / ratio_width;
        let radar_y = extent.height() / ratio_width;
        ul.x = 0;
        ul.y = ((height as f32 - radar_y) / 2.0) as i32;
        lr.x = radar_x as i32;
        lr.y = height - ul.y;
    } else {
        let radar_x = extent.width() / ratio_height;
        let radar_y = extent.height() / ratio_height;
        ul.x = ((width as f32 - radar_x) / 2.0) as i32;
        ul.y = 0;
        lr.x = width - ul.x;
        lr.y = radar_y as i32;
    }

    ul.x += start_x;
    ul.y += start_y;
    lr.x += start_x;
    lr.y += start_y;
    (ul, lr)
}

/// Shade an RGB color by terrain height using the exact W3D radar interpolation constants.
///
/// Matches `W3DRadar::interpolateColorForHeight`: heights above `mid_z` move toward a
/// near-white target, heights below `mid_z` move toward a dark target, and degenerate
/// flat-map ranges are nudged before interpolation.
pub fn interpolate_color_for_height(
    mut color: [f32; 3],
    height: f32,
    mut hi_z: f32,
    mid_z: f32,
    mut lo_z: f32,
) -> [f32; 3] {
    const HOW_BRIGHT: f32 = 0.95;
    const HOW_DARK: f32 = 0.60;

    if hi_z == mid_z {
        hi_z = mid_z + 0.1;
    }
    if mid_z == lo_z {
        lo_z = mid_z - 0.1;
    }
    if hi_z == lo_z {
        hi_z = lo_z + 0.2;
    }

    let (t, target) = if height >= mid_z {
        (
            (height - mid_z) / (hi_z - mid_z),
            [
                color[0] + (1.0 - color[0]) * HOW_BRIGHT,
                color[1] + (1.0 - color[1]) * HOW_BRIGHT,
                color[2] + (1.0 - color[2]) * HOW_BRIGHT,
            ],
        )
    } else {
        (
            (mid_z - height) / (mid_z - lo_z),
            [
                color[0] + (0.0 - color[0]) * HOW_DARK,
                color[1] + (0.0 - color[1]) * HOW_DARK,
                color[2] + (0.0 - color[2]) * HOW_DARK,
            ],
        )
    };

    for channel in 0..3 {
        color[channel] = (color[channel] + (target[channel] - color[channel]) * t).clamp(0.0, 1.0);
    }
    color
}

/// W3D radar event marker sizing/spin variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadarEventMarkerKind {
    Beacon,
    Generic,
}

/// Screen-space geometry and faded colors for one W3D radar event marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadarEventMarker {
    pub points: [ICoord2D; 3],
    pub color1: RGBAColorInt,
    pub color2: RGBAColorInt,
    pub size: i32,
}

/// Build the C++ W3D rotating triangular radar event marker.
///
/// Matches `W3DRadar::drawSingleBeaconEvent` and `drawSingleGenericEvent` for
/// marker size, spin direction, radar-to-pixel conversion, and fade alpha.
pub fn radar_event_marker(
    event: &RadarEvent,
    current_frame: u32,
    pixel_x: i32,
    pixel_y: i32,
    width: i32,
    height: i32,
    kind: RadarEventMarkerKind,
) -> RadarEventMarker {
    const SHRINK_FRAMES: f32 = 30.0 * 1.5;
    const THIRD_TURN: f32 = std::f32::consts::TAU / 3.0;

    let frame_diff = current_frame.saturating_sub(event.create_frame) as f32;
    let max_event_size = match kind {
        RadarEventMarkerKind::Beacon => width as f32 / 10.0,
        RadarEventMarkerKind::Generic => width as f32 / 2.0,
    };
    let size = (max_event_size * (1.0 - frame_diff / SHRINK_FRAMES))
        .trunc()
        .max(6.0) as i32;
    let add_angle = match kind {
        RadarEventMarkerKind::Beacon => -std::f32::consts::TAU * (frame_diff / SHRINK_FRAMES),
        RadarEventMarkerKind::Generic => std::f32::consts::TAU * (frame_diff / SHRINK_FRAMES),
    };

    let points = [0.0, THIRD_TURN, -THIRD_TURN].map(|base_angle| {
        let angle = base_angle - add_angle;
        let radar_point = ICoord2D::new(
            (angle.p_cos() * size as f32 + event.radar_loc.x as f32).trunc() as i32,
            (angle.p_sin() * size as f32 + event.radar_loc.y as f32).trunc() as i32,
        );
        radar_to_pixel(&radar_point, pixel_x, pixel_y, width, height)
    });

    RadarEventMarker {
        points,
        color1: fade_event_color(
            event.color1,
            current_frame,
            event.fade_frame,
            event.die_frame,
        ),
        color2: fade_event_color(
            event.color2,
            current_frame,
            event.fade_frame,
            event.die_frame,
        ),
        size,
    }
}

fn fade_event_color(
    mut color: RGBAColorInt,
    current_frame: u32,
    fade_frame: u32,
    die_frame: u32,
) -> RGBAColorInt {
    if current_frame > fade_frame && die_frame > fade_frame {
        let fade_span = (die_frame - fade_frame) as f32;
        let fade_progress = (current_frame - fade_frame) as f32 / fade_span;
        let alpha = (color.a as f32 * (1.0 - fade_progress)).clamp(0.0, 255.0);
        color.a = alpha.trunc() as u8;
    }
    color
}

fn radar_object_blip_cells(radar_point: ICoord2D) -> [ICoord2D; 4] {
    [
        radar_point,
        ICoord2D::new(radar_point.x, radar_point.y + 1),
        ICoord2D::new(radar_point.x + 1, radar_point.y + 1),
        ICoord2D::new(radar_point.x + 1, radar_point.y),
    ]
}

fn argb_to_rgba_bytes(color: u32) -> [u8; 4] {
    [
        ((color >> 16) & 0xFF) as u8,
        ((color >> 8) & 0xFF) as u8,
        (color & 0xFF) as u8,
        ((color >> 24) & 0xFF) as u8,
    ]
}

fn radar_stealth_blip_alpha(current_frame: u32) -> u8 {
    const FRAMES_FOR_TRANSITION: u32 = 30;
    const MIN_ALPHA: f32 = 32.0;

    let alpha_scale =
        (current_frame % FRAMES_FOR_TRANSITION) as f32 / (FRAMES_FOR_TRANSITION as f32 / 2.0);
    let alpha = if alpha_scale > 0.0 {
        ((alpha_scale - 1.0) * (255.0 - MIN_ALPHA)) + MIN_ALPHA
    } else {
        (alpha_scale * (255.0 - MIN_ALPHA)) + MIN_ALPHA
    };

    alpha.clamp(0.0, 255.0).trunc() as u8
}

pub fn should_refresh_w3d_object_overlay(current_frame: u32) -> bool {
    current_frame % W3D_RADAR_OVERLAY_REFRESH_RATE == 0
}

pub(super) fn radar_view_box_top_color() -> RGBAColorInt {
    RGBAColorInt::new(225, 225, 0, 255)
}

pub(super) fn radar_view_box_bottom_color() -> RGBAColorInt {
    RGBAColorInt::new(158, 158, 0, 255)
}

pub fn clip_line_to_rect(
    mut start: ICoord2D,
    mut end: ICoord2D,
    clip_x: i32,
    clip_y: i32,
    clip_width: i32,
    clip_height: i32,
) -> Option<(ICoord2D, ICoord2D)> {
    const LEFT: u8 = 1;
    const RIGHT: u8 = 2;
    const BOTTOM: u8 = 4;
    const TOP: u8 = 8;

    if clip_width <= 0 || clip_height <= 0 {
        return None;
    }

    let x_min = clip_x;
    let y_min = clip_y;
    let x_max = clip_x + clip_width;
    let y_max = clip_y + clip_height;

    let compute_code = |point: ICoord2D| -> u8 {
        let mut code = 0;
        if point.x < x_min {
            code |= LEFT;
        } else if point.x > x_max {
            code |= RIGHT;
        }
        if point.y < y_min {
            code |= TOP;
        } else if point.y > y_max {
            code |= BOTTOM;
        }
        code
    };

    let mut start_code = compute_code(start);
    let mut end_code = compute_code(end);

    loop {
        if start_code | end_code == 0 {
            return Some((start, end));
        }
        if start_code & end_code != 0 {
            return None;
        }

        let out_code = if start_code != 0 {
            start_code
        } else {
            end_code
        };
        let dx = (end.x - start.x) as f32;
        let dy = (end.y - start.y) as f32;
        let mut x = 0.0;
        let mut y = 0.0;

        if out_code & TOP != 0 {
            if dy.abs() <= f32::EPSILON {
                return None;
            }
            x = start.x as f32 + dx * (y_min - start.y) as f32 / dy;
            y = y_min as f32;
        } else if out_code & BOTTOM != 0 {
            if dy.abs() <= f32::EPSILON {
                return None;
            }
            x = start.x as f32 + dx * (y_max - start.y) as f32 / dy;
            y = y_max as f32;
        } else if out_code & RIGHT != 0 {
            if dx.abs() <= f32::EPSILON {
                return None;
            }
            y = start.y as f32 + dy * (x_max - start.x) as f32 / dx;
            x = x_max as f32;
        } else if out_code & LEFT != 0 {
            if dx.abs() <= f32::EPSILON {
                return None;
            }
            y = start.y as f32 + dy * (x_min - start.x) as f32 / dx;
            x = x_min as f32;
        }

        let clipped = ICoord2D::new(x.trunc() as i32, y.trunc() as i32);
        if out_code == start_code {
            start = clipped;
            start_code = compute_code(start);
        } else {
            end = clipped;
            end_code = compute_code(end);
        }
    }
}

/// Borrow either the live map or one completed UI frame. Projection never
/// reads mutable event state or allocates a new copy of the terrain.
pub struct RadarProjection<'a> {
    pub(super) map_extent: Region3D,
    pub(super) x_sample: f32,
    pub(super) y_sample: f32,
    pub(super) terrain_average_z: f32,
    pub(super) terrain_samples: &'a [RadarTerrainSample],
    pub(super) local_object_list: &'a [RadarObject],
}

impl RadarProjection<'_> {
    fn world_to_radar_unclamped(&self, world: &Coord3D) -> Option<ICoord2D> {
        if self.x_sample <= f32::EPSILON || self.y_sample <= f32::EPSILON {
            return None;
        }

        Some(ICoord2D {
            x: ((world.x - self.map_extent.lo.x) / self.x_sample) as i32,
            y: ((world.y - self.map_extent.lo.y) / self.y_sample) as i32,
        })
    }

    /// Translate radar coordinates to world coordinates (matches C++ Radar::radarToWorld)
    pub fn radar_to_world(&self, radar: &ICoord2D) -> Option<Coord3D> {
        let x = radar.x.clamp(0, (RADAR_CELL_WIDTH - 1) as i32);
        let y = radar.y.clamp(0, (RADAR_CELL_HEIGHT - 1) as i32);

        Some(Coord3D {
            x: self.map_extent.lo.x + x as f32 * self.x_sample,
            y: self.map_extent.lo.y + y as f32 * self.y_sample,
            z: if self.terrain_samples.len() == (RADAR_CELL_WIDTH * RADAR_CELL_HEIGHT) as usize {
                self.terrain_samples[(y as u32 * RADAR_CELL_WIDTH + x as u32) as usize].height
            } else {
                self.terrain_average_z
            },
        })
    }

    /// Translate world coordinates to radar coordinates (matches C++ Radar::worldToRadar)
    #[inline]
    pub fn world_to_radar(&self, world: &Coord3D) -> Option<ICoord2D> {
        let point = self.world_to_radar_unclamped(world)?;
        Some(ICoord2D {
            x: point.x.clamp(0, RADAR_CELL_WIDTH as i32 - 1),
            y: point.y.clamp(0, RADAR_CELL_HEIGHT as i32 - 1),
        })
    }

    pub fn build_hero_reticle_object_ids(&self) -> Vec<u32> {
        self.local_object_list
            .iter()
            .filter(|obj| obj.is_hero && !obj.is_temporarily_hidden())
            .map(|obj| obj.object_id)
            .collect()
    }

    pub fn build_hero_reticle_rects_for_objects(
        &self,
        object_ids: &[u32],
        pixel_x: i32,
        pixel_y: i32,
        width: i32,
        height: i32,
        icon_width: i32,
        icon_height: i32,
    ) -> Vec<RadarHeroReticleRect> {
        object_ids
            .iter()
            .filter_map(|object_id| {
                self.local_object_list
                    .iter()
                    .find(|obj| obj.object_id == *object_id)
            })
            .filter_map(|obj| {
                let radar_point = self.world_to_radar(&obj.world_pos)?;
                let offset_screen = radar_to_pixel(&radar_point, pixel_x, pixel_y, width, height);
                let x1 = offset_screen.x - (icon_width / 2) + 1;
                let y1 = offset_screen.y - (icon_height / 2);
                Some(RadarHeroReticleRect {
                    x1,
                    y1,
                    x2: x1 + icon_width,
                    y2: y1 + icon_height,
                })
            })
            .collect()
    }

    pub fn build_view_box_lines(
        &self,
        origin_world: Coord3D,
        corner_world: [Coord3D; 4],
        pixel_x: i32,
        pixel_y: i32,
        width: i32,
        height: i32,
        clip_x: i32,
        clip_y: i32,
        clip_width: i32,
        clip_height: i32,
    ) -> Vec<RadarViewBoxLine> {
        let Some(ul_radar) = self.world_to_radar_unclamped(&origin_world) else {
            return Vec::new();
        };

        let mut corners = [ICoord2D::new(0, 0); 4];
        for (index, world) in corner_world.iter().enumerate() {
            let Some(radar) = self.world_to_radar_unclamped(world) else {
                return Vec::new();
            };
            corners[index] = radar;
        }

        let mut view_box_offsets = [ICoord2D::new(0, 0); 4];
        for index in 1..4 {
            view_box_offsets[index] = ICoord2D::new(
                corners[index].x - corners[index - 1].x,
                corners[index].y - corners[index - 1].y,
            );
        }

        let top_color = radar_view_box_top_color();
        let bottom_color = radar_view_box_bottom_color();
        let mut lines = Vec::with_capacity(4);
        let mut start = radar_to_pixel(&ul_radar, pixel_x, pixel_y, width, height);
        let mut radar = ICoord2D::new(
            ul_radar.x + view_box_offsets[1].x,
            ul_radar.y + view_box_offsets[1].y,
        );
        let mut end = radar_to_pixel(&radar, pixel_x, pixel_y, width, height);

        let mut push_line =
            |start: ICoord2D, end: ICoord2D, start_color: RGBAColorInt, end_color: RGBAColorInt| {
                if let Some((start, end)) =
                    clip_line_to_rect(start, end, clip_x, clip_y, clip_width, clip_height)
                {
                    lines.push(RadarViewBoxLine {
                        start,
                        end,
                        start_color,
                        end_color,
                    });
                }
            };

        push_line(start, end, top_color, top_color);

        start = end;
        radar.x += view_box_offsets[2].x;
        radar.y += view_box_offsets[2].y;
        end = radar_to_pixel(&radar, pixel_x, pixel_y, width, height);
        push_line(start, end, top_color, bottom_color);

        start = end;
        radar.x += view_box_offsets[3].x;
        radar.y += view_box_offsets[3].y;
        end = radar_to_pixel(&radar, pixel_x, pixel_y, width, height);
        push_line(start, end, bottom_color, bottom_color);

        start = end;
        end = radar_to_pixel(&ul_radar, pixel_x, pixel_y, width, height);
        push_line(start, end, bottom_color, top_color);

        lines
    }
}

impl RadarSystem {
    pub fn projection(&self) -> RadarProjection<'_> {
        RadarProjection {
            map_extent: self.map_extent,
            x_sample: self.x_sample,
            y_sample: self.y_sample,
            terrain_average_z: self.terrain_average_z,
            terrain_samples: &self.terrain_samples,
            local_object_list: &self.local_object_list,
        }
    }

    pub fn radar_to_world(&self, radar: &ICoord2D) -> Option<Coord3D> {
        self.projection().radar_to_world(radar)
    }

    pub fn world_to_radar(&self, world: &Coord3D) -> Option<ICoord2D> {
        self.projection().world_to_radar(world)
    }

    /// Build the W3D radar object overlay as RGBA pixels.
    ///
    /// Matches the core `W3DRadar::renderObjectList` raster shape: each visible
    /// object draws four legal radar-cell pixels in a 2x2 block before the texture
    /// is scaled into the HUD radar rectangle.
    pub fn build_object_overlay_texture_rgba(&self) -> Vec<u8> {
        self.build_object_overlay_texture_rgba_at_frame(self.current_frame)
    }

    pub fn build_object_overlay_texture_rgba_at_frame(&self, current_frame: u32) -> Vec<u8> {
        let expected_len = (RADAR_CELL_WIDTH * RADAR_CELL_HEIGHT) as usize;
        let mut texture = vec![0; expected_len * 4];

        // C++ W3DRadar draws the regular list first, then the local list so
        // local blips overwrite enemy blips on a shared cell.
        for obj in self.object_list.iter().chain(self.local_object_list.iter()) {
            if !self.should_render_object_overlay_blip(obj) {
                continue;
            }

            let Some(radar_point) = self.world_to_radar(&obj.world_pos) else {
                continue;
            };
            let mut color = argb_to_rgba_bytes(obj.color);
            if obj.is_stealth {
                color[3] = radar_stealth_blip_alpha(current_frame);
            }

            for point in radar_object_blip_cells(radar_point) {
                if legal_radar_point(point.x, point.y) {
                    let idx = ((point.y as u32 * RADAR_CELL_WIDTH + point.x as u32) * 4) as usize;
                    texture[idx..idx + 4].copy_from_slice(&color);
                }
            }
        }

        texture
    }

    fn should_render_object_overlay_blip(&self, obj: &RadarObject) -> bool {
        if obj.is_temporarily_hidden_for_player(self.local_player_active)
            || !obj.priority.is_visible()
        {
            return false;
        }
        // C++ W3DRadar.cpp:647-650 — LOCAL_UNIT_ONLY skip only while local is active.
        if obj.priority == RadarPriorityType::LocalUnitOnly
            && !obj.is_local
            && self.local_player_active
        {
            return false;
        }
        self.object_shroud_allows_overlay_blip(obj)
    }

    /// C++ `getShroudedStatus(playerIndex) > OBJECTSHROUD_PARTIAL_CLEAR` skip.
    fn object_shroud_allows_overlay_blip(&self, obj: &RadarObject) -> bool {
        match obj.object_shroud {
            ObjectShroudStatus::Invalid | ObjectShroudStatus::InvalidButPreviousValid => {
                self.get_shroud_level_at_world(&obj.world_pos) == CellShroudStatus::Clear
            }
            status => (status as u32) <= (ObjectShroudStatus::PartialClear as u32),
        }
    }
}
