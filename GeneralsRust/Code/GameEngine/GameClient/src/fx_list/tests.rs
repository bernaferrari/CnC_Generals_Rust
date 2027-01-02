use std::sync::Arc;

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_fx_list::{
    CameraShakeType, FXList, FXListStore, FXNugget, ParticleSystemEffect, ScorchType,
};
use generals_presentation::fx::HostFxObjectPose;
use glam::{Mat3, Mat4, Vec3};

use super::*;
use crate::effects::particle_manager::{ParticleSystemManager, ParticleSystemTemplate};

/// A world with one tank, writing down everything an effect asks of it.
struct Recorder {
    lists: FXListStore,
    tank: HostFxObjectPose,
    bones: Vec<Mat4>,
    hidden_beyond: f32,
    random: f32,
    log: Vec<String>,
}

const TANK: u32 = 7;
const SHOOTER: Vec3 = Vec3::new(10.0, -10.0, 0.0);

impl Recorder {
    fn new(source: &str) -> Self {
        let mut lists = FXListStore::new();
        lists.apply_source(source).unwrap();
        let position = Vec3::new(10.0, 20.0, 30.0);
        Self {
            lists,
            tank: HostFxObjectPose {
                id: TANK,
                position,
                transform: Mat4::from_translation(position),
                player_index: 2,
                bounding_circle_radius: 50.0,
                is_shrouded: false,
            },
            bones: Vec::new(),
            hidden_beyond: f32::MAX,
            random: 0.5,
            log: Vec::new(),
        }
    }

    fn play(&mut self, source: FxSource) -> Result<bool, String> {
        execute_fx_with_runtime(self, "Effect", source)
    }

    fn play_at_tank(&mut self) -> Vec<String> {
        let source = FxSource::Objects {
            primary: TANK,
            secondary: Some(1),
        };
        assert_eq!(self.play(source), Ok(true));
        std::mem::take(&mut self.log)
    }
}

fn at(position: Vec3) -> FxSource {
    FxSource::Position {
        primary: Some(position),
        matrix: None,
        secondary: Some(Vec3::ZERO),
        speed: 12.0,
        radius: 0.0,
    }
}

impl GameClientFxRuntime for Recorder {
    fn find_list(&mut self, name: &str) -> Option<Arc<FXList>> {
        self.lists.find_fx_list(name).cloned()
    }
    fn observe(&mut self, source: FxSource) -> FxObservation {
        match source {
            FxSource::Position {
                primary,
                matrix,
                secondary,
                speed,
                radius,
            } => FxObservation {
                primary,
                matrix,
                secondary,
                speed,
                radius,
                object: None,
                secondary_object: None,
            },
            FxSource::Objects { primary, secondary } => {
                let object = Some(self.tank).filter(|tank| tank.id == primary);
                FxObservation {
                    primary: object.map(|tank| tank.position),
                    matrix: object.map(|tank| tank.transform),
                    secondary: secondary.map(|_| SHOOTER),
                    speed: 0.0,
                    radius: 0.0,
                    object,
                    secondary_object: None,
                }
            }
        }
    }
    fn visible(&mut self, observation: &FxObservation) -> bool {
        observation.object.is_none_or(|tank| !tank.is_shrouded)
            && observation.primary.unwrap().x < self.hidden_beyond
    }
    fn random_real(&mut self, _: f32, _: f32) -> f32 {
        self.random
    }
    fn random_u32(&mut self) -> u32 {
        6
    }
    fn frame(&self) -> u32 {
        100
    }
    fn sound(&mut self, name: &str, input: &FxObservation) -> Result<(), String> {
        if name == "Missing" {
            return Err(name.into());
        }
        let player = input.object.map(|tank| tank.player_index);
        self.log
            .push(format!("sound {name} {:?} {player:?}", input.primary));
        // The world may change while a list plays.
        self.tank.position.z += 1.0;
        Ok(())
    }
    fn particles(
        &mut self,
        effect: &ParticleSystemEffect<AsciiString>,
        _: &FxObservation,
        basis: Option<Mat3>,
    ) -> Result<(), String> {
        let forward = basis.map(|basis| basis.x_axis.round());
        self.log
            .push(format!("particles {} {forward:?}", effect.name.as_str()));
        Ok(())
    }
    fn light(&mut self, pulse: DisplayLightPulse) -> Result<(), String> {
        self.log.push(format!(
            "light {} {}/{}",
            pulse.outer_radius, pulse.increase_frames, pulse.decay_frames
        ));
        Ok(())
    }
    fn shake(&mut self, position: Coord3D, kind: CameraShakeType) {
        self.log.push(format!("shake {position} {kind:?}"));
    }
    fn scorch(&mut self, _: Coord3D, radius: f32, kind: i32) {
        self.log.push(format!("scorch {kind} {radius}"));
    }
    fn tracer(&mut self, request: &FxTracerRequest<'_>) -> Result<(), String> {
        self.log.push(format!(
            "tracer {} {} -> {} speed {} frame {}",
            request.template, request.primary, request.secondary, request.speed, request.frame
        ));
        Ok(())
    }
    fn ray(&mut self, request: &FxRayRequest<'_>) -> Result<(), String> {
        self.log.push(format!(
            "ray {} {} -> {}",
            request.template, request.primary, request.secondary
        ));
        Ok(())
    }
    fn bones(
        &mut self,
        object: u32,
        name: &str,
        start: i32,
        _: usize,
    ) -> Result<Vec<Matrix3D>, String> {
        self.log.push(format!("bones {object} {name} from {start}"));
        Ok(if start == 0 { self.bones.clone() } else { Vec::new() })
    }
}

#[test]
fn an_object_plays_every_nugget_in_order_and_is_looked_at_again_for_each() {
    let mut world = Recorder::new(
        "FXList Effect
           Sound
             Name = Bang
           End
           ViewShake
             Type = STRONG
           End
           LightPulse
             Radius = 30
             RadiusAsPercentOfObjectSize = 200%
             IncreaseTime = 100
             DecreaseTime = 500
           End
           TerrainScorch
             Type = RANDOM
             Radius = 9
           End
           TerrainScorch
             Type = SCORCH_2
             Radius = 8
           End
           ParticleSystem
             Name = Smoke
           End
           ParticleSystem
             Name = Sparks
             Ricochet = Yes
           End
         End",
    );
    assert_eq!(
        world.play_at_tank(),
        [
            "sound Bang Some(Vec3(10.0, 20.0, 30.0)) Some(2)",
            "shake [10, 20, 31] Strong",
            "light 100 3/15",
            "scorch 2 9",
            "scorch 1 8",
            "particles Smoke Some(Vec3(1.0, 0.0, 0.0))",
            "particles Sparks Some(Vec3(-0.0, 1.0, 0.0))",
        ]
    );
}

#[test]
fn a_position_has_no_object_size_and_no_bones() {
    let mut world = Recorder::new(
        "FXList Effect
           LightPulse
             Radius = 30
             RadiusAsPercentOfObjectSize = 200%
           End
           ParticleSystem
             Name = Sparks
             Ricochet = Yes
           End
           FXListAtBonePos
             FX = Nested
             BoneName = Muzzle
           End
         End",
    );
    assert_eq!(world.play(at(Vec3::X)), Ok(true));
    assert_eq!(world.log, ["light 30 0/0", "particles Sparks None"]);
}

#[test]
fn tracers_and_rays_join_both_points() {
    let mut world = Recorder::new(
        "FXList Effect
           Tracer
             TracerName = Shot
             Probability = 0.6
           End
           Tracer
             TracerName = Unlikely
             Probability = 0.5
           End
           RayEffect
             Name = Beam
             PrimaryOffset = X:1 Y:0 Z:0
             SecondaryOffset = X:0 Y:2 Z:0
           End
         End",
    );
    assert_eq!(world.play(at(Vec3::new(5.0, 0.0, 0.0))), Ok(true));
    assert_eq!(
        world.log,
        [
            "tracer Shot [5, 0, 0] -> [0, 0, 0] speed 12 frame 100",
            "ray Beam [6, 0, 0] -> [0, 2, 0]",
        ]
    );
}

const AT_BONES: &str = "FXList Effect
       FXListAtBonePos
         FX = Nested
         BoneName = Muzzle
       End
     End
     FXList Nested
       Sound
         Name = Puff
       End
     End";

#[test]
fn bones_play_the_nested_list_where_the_player_can_see_it() {
    let mut world = Recorder::new(AT_BONES);
    world.bones = [1.0, 90.0]
        .map(|x| Mat4::from_translation(Vec3::new(x, 0.0, 0.0)))
        .to_vec();
    world.hidden_beyond = 50.0;
    assert_eq!(
        world.play_at_tank(),
        [
            "bones 7 Muzzle from 0",
            "sound Puff Some(Vec3(11.0, 20.0, 30.0)) None",
            "bones 7 Muzzle from 1",
        ]
    );
}

#[test]
fn hidden_effects_count_as_played_and_unknown_ones_do_not() {
    let mut world = Recorder::new("FXList Effect\n Sound\n Name = Bang\n End\nEnd");
    world.tank.is_shrouded = true;
    assert!(world.play_at_tank().is_empty());
    let gone = FxSource::Objects {
        primary: 99,
        secondary: None,
    };
    assert_eq!(world.play(gone), Ok(false));
    assert_eq!(
        execute_fx_with_runtime(&mut world, "Unknown", at(Vec3::ZERO)),
        Ok(false)
    );
    assert!(world.log.is_empty());
}

#[test]
fn missing_content_is_an_error_after_the_nuggets_before_it() {
    let mut world = Recorder::new(
        "FXList Effect\n ViewShake\n End\n Sound\n Name = Missing\n End\n ViewShake\n End\nEnd",
    );
    assert_eq!(world.play(at(Vec3::ZERO)), Err("Missing".into()));
    assert_eq!(world.log, ["shake [0, 0, 0] Normal"]);

    let mut world = Recorder::new(AT_BONES.split("FXList Nested").next().unwrap());
    let source = FxSource::Objects {
        primary: TANK,
        secondary: None,
    };
    assert!(world.play(source).unwrap_err().contains("Nested"));
}

#[test]
fn a_list_that_names_itself_stops() {
    let mut world = Recorder::new("");
    let mut list = FXList::new("Effect".into());
    list.add_nugget(FXNugget::TerrainScorch {
        scorch_type: ScorchType::Scorch1,
        radius: 1.0,
    });
    world.lists.add_fx_list(list.clone());
    assert!(runtime::play_list(&mut world, &list, at(Vec3::ZERO), 128).is_err());
}

fn impact() -> ParticleSystemEffect<AsciiString> {
    let mut lists = FXListStore::new();
    lists
        .apply_source("FXList Effect\n ParticleSystem\n Name = Impact\n End\nEnd")
        .unwrap();
    let FXNugget::ParticleSystem(effect) = &lists.find_fx_list("Effect").unwrap().nuggets[0]
    else {
        panic!("one particle nugget");
    };
    effect.clone()
}

fn particles() -> ParticleSystemManager {
    let mut manager = ParticleSystemManager::new();
    manager.register_template(Arc::new(ParticleSystemTemplate::new("Impact".into())));
    manager
}

#[test]
fn particles_start_on_the_ground_after_their_delay() {
    let mut manager = particles();
    let effect = ParticleSystemEffect {
        count: 2,
        offset: (2.0, 3.0, 4.0),
        create_at_ground_height: true,
        initial_delay: 100.0.into(),
        ..impact()
    };
    let spawn = ParticleSpawn {
        position: Vec3::new(10.0, 20.0, 30.0),
        ..Default::default()
    };
    spawn_particle_effect(&effect, spawn, &mut manager, &mut |low, _| low, &mut |_| {
        Some(71.0)
    });
    assert_eq!(manager.active_system_count(), 2);
    for system in manager.all_particle_systems() {
        assert_eq!(system.position(), Vec3::new(12.0, 23.0, 71.0));
        assert_eq!(system.initial_delay_left(), 3);
    }
}

#[test]
fn attached_particles_take_the_objects_orientation() {
    let mut manager = particles();
    let effect = ParticleSystemEffect {
        attach_to_object: true,
        orient_to_object: true,
        ..impact()
    };
    let basis = Mat3::from_rotation_z(0.5);
    let spawn = ParticleSpawn {
        position: Vec3::new(50.0, 60.0, 70.0),
        basis: Some(basis),
        object: Some(900),
        radius: 0.0,
    };
    spawn_particle_effect(&effect, spawn, &mut manager, &mut |low, _| low, &mut |_| None);
    let system = manager.all_particle_systems().next().unwrap();
    assert_eq!(system.attached_object_id(), 900);
    assert_eq!(system.local_transform(), basis);
    assert!(!system.is_stopped());
}
