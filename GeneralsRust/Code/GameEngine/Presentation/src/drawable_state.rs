//! Save continuation values shared by drawable owners and the client archive.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DrawableModuleState {
    Model(ModelDrawContinuation),
    DependencyModel {
        model: ModelDrawContinuation,
        dependency_cleared: bool,
    },
    Rope(RopeDrawState),
    Debris(DebrisDrawState),
    Laser(LaserUpdateState),
    Beacon(BeaconUpdateState),
    Sway(SwayUpdateState),
}

impl DrawableModuleState {
    /// The Drawable template buckets distinguish draw and client update modules.
    pub fn module_type_index(&self) -> u16 {
        match self {
            Self::Model(_) | Self::DependencyModel { .. } | Self::Rope(_) | Self::Debris(_) => 0,
            Self::Laser(_) | Self::Beacon(_) | Self::Sway(_) => 1,
        }
    }

    pub fn is_valid(&self) -> bool {
        fn finite(values: &[f32]) -> bool {
            values.iter().all(|value| value.is_finite())
        }

        match self {
            Self::Model(model) | Self::DependencyModel { model, .. } => {
                model.sub_objects.len() <= usize::from(u8::MAX)
                    && model.animation_percent.is_none_or(f32::is_finite)
                    && model.recoil.iter().all(|slot| {
                        slot.len() <= usize::from(u8::MAX)
                            && slot.iter().all(|barrel| {
                                barrel.phase <= 3 && finite(&[barrel.shift, barrel.recoil_rate])
                            })
                    })
            }
            Self::Rope(state) => finite(&[
                state.cur_len,
                state.max_len,
                state.width,
                state.cur_speed,
                state.max_speed,
                state.accel,
                state.wobble_len,
                state.wobble_amp,
                state.wobble_rate,
                state.cur_wobble_phase,
                state.cur_z_offset,
            ]),
            Self::Debris(state) => state.state <= 2,
            Self::Laser(state) => {
                finite(&state.start_pos)
                    && finite(&state.end_pos)
                    && state.current_width_scalar.is_finite()
            }
            Self::Beacon(_) => true,
            Self::Sway(state) => finite(&[
                state.cur_value,
                state.cur_angle,
                state.cur_delta,
                state.cur_angle_limit,
                state.lean_angle,
            ]),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelDrawContinuation {
    pub recoil: [Vec<BarrelRecoilState>; 3],
    pub sub_objects: Vec<SubObjectVisibility>,
    pub animation_percent: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BarrelRecoilState {
    pub phase: u8,
    pub shift: f32,
    pub recoil_rate: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubObjectVisibility {
    pub name: String,
    pub hide: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RopeDrawState {
    pub cur_len: f32,
    pub max_len: f32,
    pub width: f32,
    pub cur_speed: f32,
    pub max_speed: f32,
    pub accel: f32,
    pub wobble_len: f32,
    pub wobble_amp: f32,
    pub wobble_rate: f32,
    pub cur_wobble_phase: f32,
    pub cur_z_offset: f32,
    pub color: [u8; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DebrisDrawState {
    pub model_name: String,
    pub model_color: i32,
    pub anim_initial: String,
    pub anim_flying: String,
    pub anim_final: String,
    pub state: u8,
    pub state_frame_count: u32,
    pub final_stopped: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LaserUpdateState {
    pub start_pos: [f32; 3],
    pub end_pos: [f32; 3],
    pub dirty: bool,
    pub particle_system_id: Option<u32>,
    pub target_particle_system_id: Option<u32>,
    pub widening: bool,
    pub widen_start_frame: u32,
    pub widen_finish_frame: u32,
    pub current_width_scalar: f32,
    pub decaying: bool,
    pub decay_start_frame: u32,
    pub decay_finish_frame: u32,
    pub parent_id: Option<u32>,
    pub target_id: Option<u32>,
    pub parent_bone_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BeaconUpdateState {
    pub particle_system_id: Option<u32>,
    pub last_radar_pulse: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SwayUpdateState {
    pub cur_value: f32,
    pub cur_angle: f32,
    pub cur_delta: f32,
    pub cur_angle_limit: f32,
    pub lean_angle: f32,
    pub cur_version: i16,
    pub swaying: bool,
}
