//! The 8 standalone `W3D*DrawModuleData` structs.

use crate::common::ascii_string::AsciiString;
use crate::common::ini::{FieldParse, INI, INIError};
use crate::common::thing::module::{DrawModuleData, ModuleData, NameKeyType};
use generals_game_domain::primitives::{Color, Int, LOGICFRAMES_PER_SECOND, Real, UnsignedInt};
use std::any::Any;

fn parse_field_value<'a>(tokens: &'a [&str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)
}

#[derive(Debug, Clone)]
pub struct W3DTreeDrawModuleData {
    pub module_tag_name_key: NameKeyType,
    pub model_name: AsciiString,
    pub texture_name: AsciiString,

    // Push aside parameters
    pub frames_to_move_outward: u32,
    pub frames_to_move_inward: u32,
    pub max_outward_movement: Real,
    pub darkening: Real,

    // Topple parameters
    pub topple_fx: Option<AsciiString>,
    pub bounce_fx: Option<AsciiString>,
    pub stump_name: AsciiString,
    pub initial_velocity_percent: Real,
    pub initial_accel_percent: Real,
    pub bounce_velocity_percent: Real,
    pub minimum_topple_speed: Real,
    pub kill_when_toppled: bool,
    pub do_topple: bool,
    pub sink_frames: u32,
    pub sink_distance: Real,

    pub do_shadow: bool,
}

impl W3DTreeDrawModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            model_name: AsciiString::new(),
            texture_name: AsciiString::new(),
            // C++ defaults from W3DTreeDrawModuleData::W3DTreeDrawModuleData.
            frames_to_move_outward: 1,
            frames_to_move_inward: 1,
            max_outward_movement: 1.0,
            darkening: 0.0,
            topple_fx: None,
            bounce_fx: None,
            stump_name: AsciiString::new(),
            initial_velocity_percent: 0.2,
            initial_accel_percent: 0.01,
            bounce_velocity_percent: 0.3,
            minimum_topple_speed: 0.5,
            kill_when_toppled: true,
            do_topple: false,
            sink_frames: 10 * LOGICFRAMES_PER_SECOND,
            sink_distance: 20.0,
            do_shadow: false,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, W3D_TREE_DRAW_FIELDS)
    }
}

fn parse_tree_model_name(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = INI::parse_ascii_string(parse_field_value(tokens)?)?;
    data.model_name = AsciiString::from(value.as_str());
    Ok(())
}

fn parse_tree_texture_name(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = INI::parse_ascii_string(parse_field_value(tokens)?)?;
    data.texture_name = AsciiString::from(value.as_str());
    Ok(())
}

fn parse_move_outward_time(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.frames_to_move_outward = INI::parse_duration_unsigned_int(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_move_inward_time(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.frames_to_move_inward = INI::parse_duration_unsigned_int(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_move_outward_distance_factor(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_outward_movement = INI::parse_real(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_darkening_factor(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.darkening = INI::parse_real(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_topple_fx(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let name = INI::parse_ascii_string(parse_field_value(tokens)?)?;
    data.topple_fx = if name.is_empty() {
        None
    } else {
        Some(AsciiString::from(name.as_str()))
    };
    Ok(())
}

fn parse_bounce_fx(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let name = INI::parse_ascii_string(parse_field_value(tokens)?)?;
    data.bounce_fx = if name.is_empty() {
        None
    } else {
        Some(AsciiString::from(name.as_str()))
    };
    Ok(())
}

fn parse_stump_name(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = INI::parse_ascii_string(parse_field_value(tokens)?)?;
    data.stump_name = AsciiString::from(value.as_str());
    Ok(())
}

fn parse_kill_when_finished_toppling(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.kill_when_toppled = INI::parse_bool(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_do_topple(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.do_topple = INI::parse_bool(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_initial_velocity_percent(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.initial_velocity_percent = INI::parse_percent_to_real(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_initial_accel_percent(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.initial_accel_percent = INI::parse_percent_to_real(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_bounce_velocity_percent(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.bounce_velocity_percent = INI::parse_percent_to_real(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_minimum_topple_speed(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = INI::parse_real(parse_field_value(tokens)?)?;
    if value <= 0.0 {
        return Err(INIError::InvalidData);
    }
    data.minimum_topple_speed = value;
    Ok(())
}

fn parse_sink_distance(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = INI::parse_real(parse_field_value(tokens)?)?;
    if value <= 0.0 {
        return Err(INIError::InvalidData);
    }
    data.sink_distance = value;
    Ok(())
}

fn parse_sink_time(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.sink_frames = INI::parse_duration_unsigned_int(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_do_shadow(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.do_shadow = INI::parse_bool(parse_field_value(tokens)?)?;
    Ok(())
}

const W3D_TREE_DRAW_FIELDS: &[FieldParse<W3DTreeDrawModuleData>] = &[
    FieldParse {
        token: "ModelName",
        parse: parse_tree_model_name,
    },
    FieldParse {
        token: "TextureName",
        parse: parse_tree_texture_name,
    },
    FieldParse {
        token: "MoveOutwardTime",
        parse: parse_move_outward_time,
    },
    FieldParse {
        token: "MoveInwardTime",
        parse: parse_move_inward_time,
    },
    FieldParse {
        token: "MoveOutwardDistanceFactor",
        parse: parse_move_outward_distance_factor,
    },
    FieldParse {
        token: "DarkeningFactor",
        parse: parse_darkening_factor,
    },
    FieldParse {
        token: "ToppleFX",
        parse: parse_topple_fx,
    },
    FieldParse {
        token: "BounceFX",
        parse: parse_bounce_fx,
    },
    FieldParse {
        token: "StumpName",
        parse: parse_stump_name,
    },
    FieldParse {
        token: "KillWhenFinishedToppling",
        parse: parse_kill_when_finished_toppling,
    },
    FieldParse {
        token: "DoTopple",
        parse: parse_do_topple,
    },
    FieldParse {
        token: "InitialVelocityPercent",
        parse: parse_initial_velocity_percent,
    },
    FieldParse {
        token: "InitialAccelPercent",
        parse: parse_initial_accel_percent,
    },
    FieldParse {
        token: "BounceVelocityPercent",
        parse: parse_bounce_velocity_percent,
    },
    FieldParse {
        token: "MinimumToppleSpeed",
        parse: parse_minimum_topple_speed,
    },
    FieldParse {
        token: "SinkDistance",
        parse: parse_sink_distance,
    },
    FieldParse {
        token: "SinkTime",
        parse: parse_sink_time,
    },
    FieldParse {
        token: "DoShadow",
        parse: parse_do_shadow,
    },
];

impl Default for W3DTreeDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DTreeDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl DrawModuleData for W3DTreeDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone)]
pub struct W3DLaserDrawModuleData {
    pub module_tag_name_key: NameKeyType,
    pub inner_color: Color,
    pub outer_color: Color,
    pub inner_beam_width: Real,
    pub outer_beam_width: Real,
    pub scroll_rate: Real,
    pub tile: bool,
    pub num_beams: u32,
    pub max_intensity_frames: u32,
    pub fade_frames: u32,
    pub texture_name: AsciiString,
    pub segments: u32,
    pub arc_height: Real,
    pub segment_overlap_ratio: Real,
    pub tiling_scalar: Real,
}

impl W3DLaserDrawModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            inner_color: Color::new(0, 0, 0, 0),
            outer_color: Color::new(0, 0, 0, 0),
            inner_beam_width: 0.0,
            outer_beam_width: 1.0,
            scroll_rate: 0.0,
            tile: false,
            num_beams: 1,
            max_intensity_frames: 0,
            fade_frames: 0,
            texture_name: AsciiString::new(),
            segments: 1,
            arc_height: 0.0,
            segment_overlap_ratio: 0.0,
            tiling_scalar: 1.0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, W3D_LASER_DRAW_FIELDS)
    }
}

impl Default for W3DLaserDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_unsigned_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    let parsed = INI::parse_unsigned_int(value)?;
    data.num_beams = parsed;
    Ok(())
}

fn parse_inner_width_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.inner_beam_width = INI::parse_real(value)?;
    Ok(())
}

fn parse_outer_width_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.outer_beam_width = INI::parse_real(value)?;
    Ok(())
}

fn parse_color_tokens(tokens: &[&str]) -> Result<Color, INIError> {
    let mut r = None;
    let mut g = None;
    let mut b = None;
    let mut values = Vec::new();
    let mut i = 0;

    while i < tokens.len() {
        let token = tokens[i];
        if token == "=" {
            i += 1;
            continue;
        }
        if let Some((left, right)) = token.split_once(':') {
            let value = if right.is_empty() {
                i += 1;
                if i >= tokens.len() {
                    return Err(INIError::InvalidData);
                }
                tokens[i]
            } else {
                right
            };
            let parsed: i32 = value.parse().map_err(|_| INIError::InvalidData)?;
            if !(0..=255).contains(&parsed) {
                return Err(INIError::InvalidData);
            }
            match left.to_ascii_uppercase().as_str() {
                "R" => r = Some(parsed),
                "G" => g = Some(parsed),
                "B" => b = Some(parsed),
                _ => {}
            }
        } else {
            let parsed: i32 = token.parse().map_err(|_| INIError::InvalidData)?;
            values.push(parsed);
        }
        i += 1;
    }

    if r.is_none() || g.is_none() || b.is_none() {
        if values.len() >= 3 {
            r = Some(values[0]);
            g = Some(values[1]);
            b = Some(values[2]);
        }
    }

    let r = r.ok_or(INIError::InvalidData)?;
    let g = g.ok_or(INIError::InvalidData)?;
    let b = b.ok_or(INIError::InvalidData)?;

    if !(0..=255).contains(&r) || !(0..=255).contains(&g) || !(0..=255).contains(&b) {
        return Err(INIError::InvalidData);
    }

    Ok(Color::new(r as u8, g as u8, b as u8, 255))
}

fn parse_inner_color_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.inner_color = parse_color_tokens(tokens)?;
    Ok(())
}

fn parse_outer_color_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.outer_color = parse_color_tokens(tokens)?;
    Ok(())
}

fn parse_duration_frames(value: &str) -> Result<UnsignedInt, INIError> {
    INI::parse_duration_unsigned_int(value)
}

fn parse_max_intensity_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.max_intensity_frames = parse_duration_frames(value)?;
    Ok(())
}

fn parse_fade_frames_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.fade_frames = parse_duration_frames(value)?;
    Ok(())
}

fn parse_laser_texture_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.texture_name = AsciiString::from(&INI::parse_ascii_string(value)?);
    Ok(())
}

fn parse_laser_scroll_rate_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.scroll_rate = INI::parse_real(value)?;
    Ok(())
}

fn parse_tile_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.tile = INI::parse_bool(value)?;
    Ok(())
}

fn parse_segments_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.segments = INI::parse_unsigned_int(value)?;
    Ok(())
}

fn parse_arc_height_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.arc_height = INI::parse_real(value)?;
    Ok(())
}

fn parse_segment_overlap_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.segment_overlap_ratio = INI::parse_real(value)?;
    Ok(())
}

fn parse_tiling_scalar_field(
    _ini: &mut INI,
    data: &mut W3DLaserDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.tiling_scalar = INI::parse_real(value)?;
    Ok(())
}

const W3D_LASER_DRAW_FIELDS: &[FieldParse<W3DLaserDrawModuleData>] = &[
    FieldParse {
        token: "NumBeams",
        parse: parse_unsigned_field,
    },
    FieldParse {
        token: "InnerBeamWidth",
        parse: parse_inner_width_field,
    },
    FieldParse {
        token: "OuterBeamWidth",
        parse: parse_outer_width_field,
    },
    FieldParse {
        token: "InnerColor",
        parse: parse_inner_color_field,
    },
    FieldParse {
        token: "OuterColor",
        parse: parse_outer_color_field,
    },
    FieldParse {
        token: "MaxIntensityLifetime",
        parse: parse_max_intensity_field,
    },
    FieldParse {
        token: "FadeLifetime",
        parse: parse_fade_frames_field,
    },
    FieldParse {
        token: "Texture",
        parse: parse_laser_texture_field,
    },
    FieldParse {
        token: "ScrollRate",
        parse: parse_laser_scroll_rate_field,
    },
    FieldParse {
        token: "Tile",
        parse: parse_tile_field,
    },
    FieldParse {
        token: "Segments",
        parse: parse_segments_field,
    },
    FieldParse {
        token: "ArcHeight",
        parse: parse_arc_height_field,
    },
    FieldParse {
        token: "SegmentOverlapRatio",
        parse: parse_segment_overlap_field,
    },
    FieldParse {
        token: "TilingScalar",
        parse: parse_tiling_scalar_field,
    },
];

impl ModuleData for W3DLaserDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl DrawModuleData for W3DLaserDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone)]
pub struct W3DProjectileStreamDrawModuleData {
    pub module_tag_name_key: NameKeyType,
    pub texture_name: AsciiString,
    pub width: Real,
    pub tile_factor: Real,
    pub scroll_rate: Real,
    pub max_segments: Int,
}

impl W3DProjectileStreamDrawModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            texture_name: AsciiString::new(),
            width: 0.0,
            tile_factor: 0.0,
            scroll_rate: 0.0,
            max_segments: 0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, PROJECTILE_STREAM_DRAW_FIELDS)
    }
}

impl Default for W3DProjectileStreamDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_stream_texture_field(
    _ini: &mut INI,
    data: &mut W3DProjectileStreamDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    let parsed = INI::parse_ascii_string(value)?;
    data.texture_name = AsciiString::from(parsed.as_str());
    Ok(())
}

fn parse_stream_width_field(
    _ini: &mut INI,
    data: &mut W3DProjectileStreamDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.width = INI::parse_real(value)?;
    Ok(())
}

fn parse_stream_tile_factor_field(
    _ini: &mut INI,
    data: &mut W3DProjectileStreamDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.tile_factor = INI::parse_real(value)?;
    Ok(())
}

fn parse_stream_scroll_rate_field(
    _ini: &mut INI,
    data: &mut W3DProjectileStreamDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.scroll_rate = INI::parse_real(value)?;
    Ok(())
}

fn parse_stream_max_segments_field(
    _ini: &mut INI,
    data: &mut W3DProjectileStreamDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = parse_field_value(tokens)?;
    data.max_segments = INI::parse_int(value)?;
    Ok(())
}

const PROJECTILE_STREAM_DRAW_FIELDS: &[FieldParse<W3DProjectileStreamDrawModuleData>] = &[
    FieldParse {
        token: "Texture",
        parse: parse_stream_texture_field,
    },
    FieldParse {
        token: "Width",
        parse: parse_stream_width_field,
    },
    FieldParse {
        token: "TileFactor",
        parse: parse_stream_tile_factor_field,
    },
    FieldParse {
        token: "ScrollRate",
        parse: parse_stream_scroll_rate_field,
    },
    FieldParse {
        token: "MaxSegments",
        parse: parse_stream_max_segments_field,
    },
];

impl ModuleData for W3DProjectileStreamDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl DrawModuleData for W3DProjectileStreamDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone, Default)]
pub struct W3DPropDrawModuleData {
    pub module_tag_name_key: NameKeyType,
    pub model_name: AsciiString,
}

impl W3DPropDrawModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            model_name: AsciiString::new(),
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        loop {
            ini.read_line()?;
            if ini.is_eof() {
                return Err(INIError::EndOfFile);
            }
            let tokens = ini
                .get_line_tokens()
                .into_iter()
                .map(|t| t.to_string())
                .collect::<Vec<_>>();
            let Some(key) = tokens.first().cloned() else {
                continue;
            };
            if key.eq_ignore_ascii_case("End") {
                break;
            }
            let values = tokens
                .iter()
                .map(String::as_str)
                .skip(1)
                .filter(|t| *t != "=")
                .collect::<Vec<_>>();
            match key.to_ascii_uppercase().as_str() {
                "MODELNAME" => {
                    let parsed = INI::parse_ascii_string(
                        values.first().copied().ok_or(INIError::InvalidData)?,
                    )?;
                    self.model_name = AsciiString::from(parsed.as_str())
                }
                _ => return Err(INIError::UnknownToken),
            }
        }
        Ok(())
    }
}

impl ModuleData for W3DPropDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl DrawModuleData for W3DPropDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone, Default)]
pub struct W3DDefaultDrawModuleData {
    pub module_tag_name_key: NameKeyType,
}

impl W3DDefaultDrawModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        loop {
            ini.read_line()?;
            if ini.is_eof() {
                return Err(INIError::EndOfFile);
            }
            let tokens = ini
                .get_line_tokens()
                .into_iter()
                .map(|token| token.to_string())
                .collect::<Vec<_>>();
            let Some(key) = tokens.first() else {
                continue;
            };
            if key.eq_ignore_ascii_case("End") {
                break;
            }
            return Err(INIError::UnknownToken);
        }
        Ok(())
    }
}

impl ModuleData for W3DDefaultDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl DrawModuleData for W3DDefaultDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone)]
pub struct W3DTracerDrawModuleData {
    pub module_tag_name_key: NameKeyType,
    // No additional data, tracer parameters set at runtime
}

impl W3DTracerDrawModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
        }
    }
}

impl Default for W3DTracerDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DTracerDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl DrawModuleData for W3DTracerDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone)]
pub struct W3DRopeDrawModuleData {
    pub module_tag_name_key: NameKeyType,
}

impl W3DRopeDrawModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
        }
    }
}

impl Default for W3DRopeDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DRopeDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl DrawModuleData for W3DRopeDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone)]
pub struct W3DDebrisDrawModuleData {
    pub module_tag_name_key: NameKeyType,
    // No template data, all set at runtime
}

impl W3DDebrisDrawModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
        }
    }
}

impl Default for W3DDebrisDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DDebrisDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl DrawModuleData for W3DDebrisDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod laser_parse_tests {
    use super::parse_duration_frames;

    #[test]
    fn parse_duration_frames_matches_cpp_scan_unsigned_int() {
        // C++ INI::parseDurationUnsignedInt (INI.cpp:1693-1697) uses scanUnsignedInt ("%u"):
        // "1.5s" scans 1 ms -> ceil(1 * 30 / 1000) == 1 frame.
        assert_eq!(parse_duration_frames("1.5s").expect("duration"), 1);
    }

    #[test]
    fn parse_duration_frames_accepts_fractional_milliseconds() {
        assert_eq!(parse_duration_frames("250.0ms").expect("duration"), 8);
    }
}
