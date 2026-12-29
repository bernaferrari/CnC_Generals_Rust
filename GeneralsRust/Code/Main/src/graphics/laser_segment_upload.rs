//! Interleaved line vertices for the renderer's additive laser pass.

use crate::game_logic::host_base_defense::HostLaserLine3DSegment;
use crate::presentation_frame::{PresentationFrame, PresentationLaserBeam};

/// Floats per packed laser vertex (pos.xyz + uv.xy + color.rgba + width).
pub const LASER_VERTEX_FLOATS: usize = 10;
/// Two vertices (start + end) per Line3D segment.
pub const LASER_VERTS_PER_SEGMENT: usize = 2;
/// Bytes per Line3D segment in the upload buffer.
pub const LASER_BYTES_PER_SEGMENT: usize =
    LASER_VERTEX_FLOATS * LASER_VERTS_PER_SEGMENT * std::mem::size_of::<f32>();

/// One interleaved line vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LaserSegmentVertex {
    pub position: [f32; 3],
    /// U = tile factor along beam, V = scroll offset.
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub width: f32,
}

impl LaserSegmentVertex {
    fn to_floats(self) -> [f32; LASER_VERTEX_FLOATS] {
        [
            self.position[0],
            self.position[1],
            self.position[2],
            self.uv[0],
            self.uv[1],
            self.color[0],
            self.color[1],
            self.color[2],
            self.color[3],
            self.width,
        ]
    }
}

/// Packed line vertices ready for `Queue::write_buffer`.
#[derive(Debug, Clone, PartialEq)]
pub struct LaserSegmentUpload {
    pub vertex_bytes: Vec<u8>,
    /// Consecutive instance ranges in submission order, excluding stream holes.
    pub(super) materials: Vec<(std::ops::Range<u32>, String)>,
}

impl LaserSegmentUpload {
    pub fn empty() -> Self {
        Self {
            vertex_bytes: Vec::new(),
            materials: Vec::new(),
        }
    }

    pub fn vertex_count(&self) -> u32 {
        let count = self.vertex_bytes.len() / (LASER_BYTES_PER_SEGMENT / LASER_VERTS_PER_SEGMENT);
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    /// Pack all beams from a presentation snapshot (including projectile trails and client scene lines).
    pub fn pack_from_presentation(frame: &PresentationFrame) -> Self {
        let time_seconds = if frame.match_info.total_play_time_seconds > 0.0 {
            frame.match_info.total_play_time_seconds
        } else {
            frame.frame.0 as f32 / 30.0
        };
        Self::pack_beams_streams_and_scene_lines_at_time(
            &frame.effects.laser_beams,
            &frame.effects.projectile_streams,
            &frame.effects.scene_lines,
            time_seconds,
        )
    }

    /// Pack host lasers, projectile streams, and client scene lines at time `0.0`.
    pub fn pack_beams_streams_and_scene_lines(
        beams: &[PresentationLaserBeam],
        streams: &[crate::presentation_frame::PresentationProjectileStream],
        scene_lines: &[crate::presentation_frame::PresentationSceneLine],
    ) -> Self {
        Self::pack_beams_streams_and_scene_lines_at_time(beams, streams, scene_lines, 0.0)
    }

    /// Pack host lasers, projectile streams, and client scene lines at elapsed `time_seconds`.
    ///
    /// C++ `SegLineRendererClass::Render` (`seglinerenderer.cpp:198-206`) advances the
    /// line V coordinate by `scroll_rate * elapsed_seconds` and wraps into `[0, 1)`.
    pub fn pack_beams_streams_and_scene_lines_at_time(
        beams: &[PresentationLaserBeam],
        streams: &[crate::presentation_frame::PresentationProjectileStream],
        scene_lines: &[crate::presentation_frame::PresentationSceneLine],
        time_seconds: f32,
    ) -> Self {
        if beams.is_empty() && streams.iter().all(|s| s.points.len() < 2) && scene_lines.is_empty()
        {
            return Self::empty();
        }
        let mut floats = Vec::new();
        let mut materials: Vec<(std::ops::Range<u32>, String)> = Vec::new();
        let mut push = |host: &HostLaserLine3DSegment, color, texture: &str| {
            let index = (floats.len() / (LASER_VERTEX_FLOATS * LASER_VERTS_PER_SEGMENT)) as u32;
            if let Some((range, _)) = materials.last_mut().filter(|(_, name)| name == texture) {
                range.end += 1;
            } else {
                materials.push((index..index + 1, texture.to_owned()));
            }
            for v in segment_to_vertices(host, color) {
                floats.extend_from_slice(&v.to_floats());
            }
        };
        for beam in beams {
            for seg in &beam.segments {
                let host = HostLaserLine3DSegment {
                    start: seg.start,
                    end: seg.end,
                    width: seg.width,
                    tile_factor: seg.tile_factor,
                    scroll_offset: seg.scroll_offset,
                };

                push(&host, beam.inner_color, "");
            }
        }
        for stream in streams {
            if stream.points.len() < 2 {
                continue;
            }
            let authored = stream.has_authored_draw();
            let (color, width, tile_factor, authored_scroll) = if authored {
                // C++ W3DProjectileStreamDraw.cpp:190-195: additive sprite shader
                // with authored Width, TileFactor, and ScrollRate (no name heuristic).
                let width = stream.width.unwrap_or(1.0);
                let tile_factor = stream.tile_factor.unwrap_or(1.0).max(0.0);
                let scroll = scroll_uv_offset(stream.scroll_rate.unwrap_or(0.0), time_seconds);
                ((1.0, 1.0, 1.0, 1.0), width, tile_factor, Some(scroll))
            } else {
                let (color, width) = projectile_stream_draw_style(&stream.stream_name);
                (color, width, 1.0, None)
            };
            for i in 0..stream.points.len() - 1 {
                let start = stream.points[i];
                let end = stream.points[i + 1];
                let start_v = glam::Vec3::new(start.0, start.1, start.2);
                let end_v = glam::Vec3::new(end.0, end.1, end.2);
                if generals_sim::combat::projectile_stream::is_stream_hole(start_v)
                    || generals_sim::combat::projectile_stream::is_stream_hole(end_v)
                {
                    continue;
                }
                let host = HostLaserLine3DSegment {
                    start,
                    end,
                    width,
                    tile_factor,
                    scroll_offset: authored_scroll.unwrap_or_else(|| (i as f32) * 0.05),
                };
                push(&host, color, &stream.texture_name);
            }
        }
        for line in scene_lines {
            let host = HostLaserLine3DSegment {
                start: line.start,
                end: line.end,
                width: line.width,
                tile_factor: line.tile_factor.max(0.001),
                scroll_offset: scroll_uv_offset(line.scroll_rate, time_seconds),
            };
            push(&host, line.color, &line.texture_name);
        }
        Self {
            vertex_bytes: f32_slice_to_bytes(&floats),
            materials,
        }
    }
}

/// C++ `SegLineRendererClass::Render` (`seglinerenderer.cpp:198-206`):
/// `UVOffsetDeltaPerMS = rate * 0.001f`, wrapped to `[0, 1)`.
fn scroll_uv_offset(scroll_rate: f32, time_seconds: f32) -> f32 {
    if scroll_rate == 0.0 || !scroll_rate.is_finite() || !time_seconds.is_finite() {
        return 0.0;
    }
    let raw = scroll_rate * time_seconds;
    raw - raw.floor()
}

/// Color and width for projectile stream trails.
fn projectile_stream_draw_style(stream_name: &str) -> ((f32, f32, f32, f32), f32) {
    let n = stream_name.to_ascii_lowercase();
    if n.contains("flame") || n.contains("dragon") {
        return ((1.0, 0.45, 0.08, 0.9), 2.5);
    }
    if n.contains("toxin") {
        return ((0.35, 0.9, 0.2, 0.85), 2.0);
    }
    if n.contains("microwave") {
        return ((0.6, 0.2, 0.95, 0.8), 1.5);
    }
    if n.contains("cleanup") || n.contains("hazard") {
        return ((0.4, 0.7, 1.0, 0.75), 1.8);
    }
    ((0.9, 0.9, 0.9, 0.7), 1.2)
}

fn segment_to_vertices(
    seg: &HostLaserLine3DSegment,
    color: (f32, f32, f32, f32),
) -> [LaserSegmentVertex; 2] {
    // U spans the tile factor along the beam. V carries the scroll offset.
    let c = [color.0, color.1, color.2, color.3];
    let scroll = seg.scroll_offset + 0.0;
    [
        LaserSegmentVertex {
            position: [seg.start.0, seg.start.1, seg.start.2],
            uv: [0.0, scroll],
            color: c,
            width: seg.width.max(0.0),
        },
        LaserSegmentVertex {
            position: [seg.end.0, seg.end.1, seg.end.2],
            uv: [seg.tile_factor.max(0.0), scroll],
            color: c,
            width: seg.width.max(0.0),
        },
    ]
}

fn f32_slice_to_bytes(floats: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(floats.len() * 4);
    for f in floats {
        out.extend_from_slice(&f.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;

    #[test]
    fn cpp_scene_line_freezes_height_once_and_reaches_actual_vertex_upload() {
        let line = crate::presentation_frame::PresentationSceneLine::from_cpp_desc(
            game_engine::common::system::SceneLineDesc {
                start: game_engine::common::system::geometry::Coord3D::new(13.0, 29.0, 47.0),
                end: game_engine::common::system::geometry::Coord3D::new(17.0, 31.0, 53.0),
                width: 2.0,
                color_r: 0.25,
                color_g: 0.5,
                color_b: 0.75,
                opacity: 0.8,
                texture_name: Some("OwnedLaser.tga".into()),
                tile_factor: 3.0,
                visible: true,
                scroll_rate: 0.25,
            },
        )
        .unwrap();
        assert_eq!(line.start, (13.0, 47.0, 29.0));
        assert_eq!(line.end, (17.0, 53.0, 31.0));
        let upload = LaserSegmentUpload::pack_beams_streams_and_scene_lines(&[], &[], &[line]);
        let position = (0..3)
            .map(|axis| {
                f32::from_le_bytes(
                    upload.vertex_bytes[axis * 4..axis * 4 + 4]
                        .try_into()
                        .unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(position, [13.0, 47.0, 29.0]);
        assert_eq!(upload.vertex_count(), 2);
        assert_eq!(upload.vertex_bytes.len(), LASER_BYTES_PER_SEGMENT);
    }

    #[test]
    fn empty_frame_upload_contains_no_vertices() {
        let pack = LaserSegmentUpload::empty();
        assert!(pack.vertex_bytes.is_empty());
        assert_eq!(pack.vertex_count(), 0);
    }

    #[test]
    fn packs_projectile_stream_trail_segments() {
        use crate::presentation_frame::PresentationProjectileStream;
        let streams = vec![PresentationProjectileStream {
            shooter_id: ObjectId(1),
            stream_name: "DragonTankFlameStream".into(),
            points: vec![(1.0, 0.0, 0.0), (10.0, 0.0, 0.0), (20.0, 0.0, 5.0)],
            target_id: None,
            texture_name: String::new(),
            width: None,
            tile_factor: None,
            scroll_rate: None,
        }];
        let pack = LaserSegmentUpload::pack_beams_streams_and_scene_lines(&[], &streams, &[]);
        assert_eq!(pack.vertex_count(), 4);
        assert!(!pack.vertex_bytes.is_empty());
    }

    #[test]
    fn stream_hole_breaks_ribbon_segments() {
        use crate::presentation_frame::PresentationProjectileStream;
        let streams = vec![PresentationProjectileStream {
            shooter_id: ObjectId(1),
            stream_name: "DragonTankFlameStream".into(),
            points: vec![
                (1.0, 0.0, 0.0),
                (2.0, 0.0, 0.0),
                (0.0, 0.0, 0.0),
                (8.0, 0.0, 0.0),
                (9.0, 0.0, 0.0),
            ],
            target_id: None,
            texture_name: String::new(),
            width: None,
            tile_factor: None,
            scroll_rate: None,
        }];
        let pack = LaserSegmentUpload::pack_beams_streams_and_scene_lines(&[], &streams, &[]);
        // Two live spans (1-2 and 8-9); hole-adjacent segments are skipped.
        assert_eq!(pack.vertex_count(), 4);
    }

    fn read_vertex_float(bytes: &[u8], vertex_index: usize, float_index: usize) -> f32 {
        let offset = (vertex_index * LASER_VERTEX_FLOATS + float_index) * 4;
        f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
    }

    #[test]
    fn scene_line_scroll_rate_advances_v_coordinate_over_time() {
        let line = crate::presentation_frame::PresentationSceneLine {
            start: (0.0, 0.0, 0.0),
            end: (10.0, 0.0, 0.0),
            width: 2.0,
            color: (1.0, 0.5, 0.25, 1.0),
            texture_name: "Laser.tga".into(),
            tile_factor: 3.0,
            scroll_rate: 2.0,
        };
        let t0 = LaserSegmentUpload::pack_beams_streams_and_scene_lines_at_time(
            &[],
            &[],
            std::slice::from_ref(&line),
            0.0,
        );
        let t1 = LaserSegmentUpload::pack_beams_streams_and_scene_lines_at_time(
            &[],
            &[],
            std::slice::from_ref(&line),
            0.2,
        );
        let t2 = LaserSegmentUpload::pack_beams_streams_and_scene_lines_at_time(
            &[],
            &[],
            std::slice::from_ref(&line),
            0.7,
        );
        // V coordinate is float index 4 (pos.xyz = 0..3, uv.x = 3, uv.y = 4).
        let v0 = read_vertex_float(&t0.vertex_bytes, 0, 4);
        let v1 = read_vertex_float(&t1.vertex_bytes, 0, 4);
        let v2 = read_vertex_float(&t2.vertex_bytes, 0, 4);
        assert!((v0 - 0.0).abs() < 1e-5);
        assert!((v1 - 0.4).abs() < 1e-5);
        assert!(
            (v2 - 0.4).abs() < 1e-5,
            "2.0 * 0.7 = 1.4 wraps to 0.4 in [0, 1)"
        );
    }

    #[test]
    fn authored_projectile_stream_uses_authored_tile_scroll_and_white_additive_color() {
        use crate::presentation_frame::PresentationProjectileStream;
        let streams = vec![PresentationProjectileStream {
            shooter_id: ObjectId(7),
            stream_name: "DragonTankFlameStream".into(),
            points: vec![(1.0, 0.0, 0.0), (10.0, 0.0, 0.0)],
            target_id: None,
            texture_name: "EXFlameStream.tga".into(),
            width: Some(4.5),
            tile_factor: Some(3.5),
            scroll_rate: Some(-1.5),
        }];
        let pack =
            LaserSegmentUpload::pack_beams_streams_and_scene_lines_at_time(&[], &streams, &[], 0.5);
        assert_eq!(pack.vertex_count(), 2);
        assert_eq!(read_vertex_float(&pack.vertex_bytes, 0, 9), 4.5);
        // End vertex U = authored tile_factor (3.5), not hardcoded 1.0.
        let end_u = read_vertex_float(&pack.vertex_bytes, 1, 3);
        assert!((end_u - 3.5).abs() < 1e-5);
        // V = wrap(-1.5 * 0.5) = wrap(-0.75) = 0.25.
        let v = read_vertex_float(&pack.vertex_bytes, 0, 4);
        assert!((v - 0.25).abs() < 1e-5);
        // Color = neutral additive white (1, 1, 1, 1), not the orange "flame" heuristic.
        for c_idx in 5..9 {
            assert!((read_vertex_float(&pack.vertex_bytes, 0, c_idx) - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn debris_draw_state_shadow_type_reaches_presentation_renderable_object() {
        use crate::game_logic::host_enum_table_residual::SHADOW_DECAL;
        use crate::game_logic::object::visual::DebrisDrawState;
        use crate::game_logic::{GameLogic, Object, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;

        let mut world = GameLogic::new();
        let mut tmpl = ThingTemplate::new("GenericDebrisChunk");
        tmpl.draw.shadow_type = 0; // SHADOW_NONE on template
        let mut obj = Object::new(tmpl, ObjectId(77), Team::USA);
        obj.display.appearance.debris_draw = Some(DebrisDrawState {
            model_name: "EXDebris01".into(),
            anim_initial: String::new(),
            anim_flying: String::new(),
            anim_final: String::new(),
            fx_final: None,
            allow_model_color_change: false,
            shadow_type: SHADOW_DECAL,
        }.into());
        assert!(obj.presentation_shadows_enabled());
        world.objects.insert(ObjectId(77), obj);

        let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let ro = frame
            .objects
            .iter()
            .find(|o| o.id == ObjectId(77))
            .expect("debris object frozen");
        assert_eq!(ro.visual.shadow.type_bits, SHADOW_DECAL);
        assert!(ro.visual.shadow.enabled);
    }
}
