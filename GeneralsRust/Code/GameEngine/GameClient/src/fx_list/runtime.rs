//! Runs an effect list against a world, one nugget at a time.

use std::sync::Arc;

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_fx_list::{
    CameraShakeType, FXList, FXNugget, ParticleSystemEffect, ScorchType,
};
use glam::{Mat3, Vec3};

use super::{Coord3D, DisplayLightPulse, Matrix3D};

/// C++ `FXList::doFXPos` or `FXList::doFXObj`.
#[derive(Clone, Copy)]
pub enum FxSource {
    Position {
        primary: Option<Coord3D>,
        matrix: Option<Matrix3D>,
        secondary: Option<Coord3D>,
        speed: f32,
        radius: f32,
    },
    Objects {
        primary: u32,
        secondary: Option<u32>,
    },
}

#[derive(Clone, Copy)]
pub struct FxObservation {
    pub primary: Option<Coord3D>,
    pub matrix: Option<Matrix3D>,
    pub secondary: Option<Coord3D>,
    pub speed: f32,
    pub radius: f32,
    /// The object playing the effect, and the one that caused it.
    pub object: Option<generals_presentation::fx::HostFxObjectPose>,
    pub secondary_object: Option<generals_presentation::fx::HostFxObjectPose>,
}

pub struct FxTracerRequest<'a> {
    pub template: &'a str,
    pub primary: Coord3D,
    pub secondary: Coord3D,
    pub speed: f32,
    pub length: f32,
    pub width: f32,
    pub color: [f32; 3],
    pub decay_at: f32,
    pub frame: u32,
}

pub struct FxRayRequest<'a> {
    pub template: &'a str,
    pub primary: Coord3D,
    pub secondary: Coord3D,
}

/// What an effect needs from the world it plays in. Each call ends its borrow
/// before the next nugget observes the world again.
pub trait GameClientFxRuntime {
    fn find_list(&mut self, name: &str) -> Option<Arc<FXList>>;
    fn observe(&mut self, source: FxSource) -> FxObservation;
    fn visible(&mut self, observation: &FxObservation) -> bool;
    fn random_real(&mut self, low: f32, high: f32) -> f32;
    fn random_u32(&mut self) -> u32;
    fn frame(&self) -> u32;
    fn sound(&mut self, name: &str, observation: &FxObservation) -> Result<(), String>;
    fn particles(
        &mut self,
        effect: &ParticleSystemEffect<AsciiString>,
        observation: &FxObservation,
        basis: Option<Mat3>,
    ) -> Result<(), String>;
    fn light(&mut self, pulse: DisplayLightPulse) -> Result<(), String>;
    fn shake(&mut self, position: Coord3D, kind: CameraShakeType);
    fn scorch(&mut self, position: Coord3D, radius: f32, kind: i32);
    fn tracer(&mut self, request: &FxTracerRequest<'_>) -> Result<(), String>;
    fn ray(&mut self, request: &FxRayRequest<'_>) -> Result<(), String>;
    fn bones(
        &mut self,
        object: u32,
        name: &str,
        start: i32,
        limit: usize,
    ) -> Result<Vec<Matrix3D>, String>;
}

/// Nested lists may name each other; stop well before the stack does.
const MAX_NESTED_LISTS: usize = 128;
/// C++ `FXListAtBonePosFXNugget::MAX_BONE_POINTS`.
const MAX_BONE_POINTS: usize = 40;

/// Play the list `name`. Returns whether the list and its object exist;
/// an effect the local player cannot see counts as played.
pub fn execute_fx_with_runtime(
    runtime: &mut dyn GameClientFxRuntime,
    name: &str,
    source: FxSource,
) -> Result<bool, String> {
    let Some(list) = runtime.find_list(name) else {
        return Ok(false);
    };
    let observation = runtime.observe(source);
    if matches!(source, FxSource::Objects { .. }) && observation.object.is_none() {
        return Ok(false);
    }
    if runtime.visible(&observation) {
        play_list(runtime, &list, source, 0)?;
    }
    Ok(true)
}

pub(super) fn play_list(
    runtime: &mut dyn GameClientFxRuntime,
    list: &FXList,
    source: FxSource,
    depth: usize,
) -> Result<(), String> {
    if depth >= MAX_NESTED_LISTS {
        return Err("recursive FX list exceeds receiving execution stack".into());
    }
    for nugget in &list.nuggets {
        play_nugget(runtime, nugget, source, depth)?;
    }
    Ok(())
}

fn play_nugget(
    runtime: &mut dyn GameClientFxRuntime,
    nugget: &FXNugget,
    source: FxSource,
    depth: usize,
) -> Result<(), String> {
    // An earlier nugget may have moved or destroyed the object, so look again.
    let input = runtime.observe(source);
    if let FXNugget::Sound { name } = nugget {
        return runtime.sound(name.as_str(), &input);
    }
    let Some(primary) = input.primary else {
        return Ok(());
    };
    match nugget {
        FXNugget::Sound { .. } => unreachable!("played above"),
        FXNugget::ParticleSystem(effect) => {
            runtime.particles(effect, &input, particle_basis(effect.ricochet, primary, &input))
        }
        FXNugget::LightPulse {
            color,
            radius,
            radius_as_percent_of_object_size: percent,
            increase_frames,
            decrease_frames,
        } => runtime.light(DisplayLightPulse {
            pos: primary.to_array(),
            color: (*color).into(),
            inner_radius: 1.0,
            outer_radius: input
                .object
                .filter(|_| *percent > 0.0)
                .map_or(*radius, |object| object.bounding_circle_radius * percent),
            increase_frames: *increase_frames,
            decay_frames: *decrease_frames,
        }),
        FXNugget::ViewShake { shake_type } => {
            runtime.shake(primary, *shake_type);
            Ok(())
        }
        FXNugget::TerrainScorch {
            scorch_type,
            radius,
        } => {
            let kind = match scorch_type {
                ScorchType::Random => (runtime.random_u32() % 4) as i32,
                fixed => *fixed as i32,
            };
            runtime.scorch(primary, *radius, kind);
            Ok(())
        }
        FXNugget::Tracer {
            name,
            speed,
            decay_at,
            length,
            width,
            color,
            probability,
            bone_name: _,
        } => {
            if *probability <= runtime.random_real(0.0, 1.0) {
                return Ok(());
            }
            let Some(secondary) = input.secondary else {
                return Ok(());
            };
            runtime.tracer(&FxTracerRequest {
                template: name.as_str(),
                primary,
                secondary,
                speed: if *speed == 0.0 { input.speed } else { *speed },
                length: *length,
                width: *width,
                color: (*color).into(),
                decay_at: *decay_at,
                frame: runtime.frame(),
            })
        }
        FXNugget::RayEffect {
            name,
            primary_offset,
            secondary_offset,
        } => {
            let Some(secondary) = input.secondary else {
                return Ok(());
            };
            runtime.ray(&FxRayRequest {
                template: name.as_str(),
                primary: primary + Vec3::from(*primary_offset),
                secondary: secondary + Vec3::from(*secondary_offset),
            })
        }
        FXNugget::FXListAtBonePos {
            fx_name,
            bone_name,
            orient_to_bone: _,
        } => match input.object {
            Some(object) if !bone_name.as_str().is_empty() => {
                play_at_bones(runtime, fx_name, bone_name, object.id, source, depth)
            }
            _ => Ok(()),
        },
    }
}

/// Ricochets leave along the line of the shot; other particles follow the object.
fn particle_basis(ricochet: bool, primary: Coord3D, input: &FxObservation) -> Option<Mat3> {
    let shooter = input.secondary.filter(|_| ricochet && input.object.is_some());
    match shooter {
        Some(shooter) => {
            let shot = primary - shooter;
            Some(Mat3::from_rotation_z(shot.y.atan2(shot.x)))
        }
        None => input.matrix.map(Mat3::from_mat4),
    }
}

/// C++ `FXListAtBonePosFXNugget::doFxAtBones` for the plain bone name, then the numbered ones.
fn play_at_bones(
    runtime: &mut dyn GameClientFxRuntime,
    list: &AsciiString,
    bone: &AsciiString,
    object: u32,
    source: FxSource,
    depth: usize,
) -> Result<(), String> {
    let Some(nested) = runtime.find_list(list.as_str()) else {
        return Err(format!("nested FX '{}' unavailable", list.as_str()));
    };
    for start in [0, 1] {
        for bone in runtime.bones(object, bone.as_str(), start, MAX_BONE_POINTS)? {
            let Some(object) = runtime.observe(source).object else {
                continue;
            };
            let matrix = object.transform * bone;
            let at_bone = FxSource::Position {
                primary: Some(matrix.w_axis.truncate()),
                matrix: Some(matrix),
                secondary: None,
                speed: 0.0,
                radius: 0.0,
            };
            let observation = runtime.observe(at_bone);
            if runtime.visible(&observation) {
                play_list(runtime, &nested, at_bone, depth + 1)?;
            }
        }
    }
    Ok(())
}
