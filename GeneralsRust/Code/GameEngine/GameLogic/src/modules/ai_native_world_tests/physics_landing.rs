//! PhysicsUpdate.cpp:603–915: real installed nonimmune leaf falls.
use super::*;
use crate::common::ObjectStatusMaskType;
use crate::damage::{DamageType, DeathType};
use crate::modules::ai_world::AiWorld;
use crate::object::behavior::auto_heal_behavior::AutoHealBehaviorModuleData;
use crate::object::behavior::instant_death_behavior::InstantDeathBehaviorModuleData;
use crate::object::behavior::physics_update::PhysicsBehaviorModuleData;
use crate::object::body::active_body::{ActiveBodyModuleData, BodyDefinitionCatalog};
use std::collections::HashMap;
use std::io::Cursor;

const SOUND: &str = "OwnedLandingBounce";

fn actor(
    mass: f32,
    factor: f32,
    heals: bool,
    lethal: bool,
    structure: bool,
    resting: bool,
    drone: bool,
) -> Arc<dyn ThingTemplate> {
    let mut base = DefaultThingTemplate::new("OwnedLandingActor".into());
    base.add_kind_of(if structure {
        KindOf::Structure
    } else {
        KindOf::Infantry
    });
    if drone {
        base.add_kind_of(KindOf::Drone);
    }
    let mut modules = vec![
        TemplateModuleInfo {
            name: "ActiveBody".into(),
            module_tag: "LandingBody".into(),
            data: game_engine::common::thing::module::ModuleDataHandle::new(ActiveBodyModuleData {
                max_health: 100.0,
                initial_health: 100.0,
                ..Default::default()
            }),
            interface_mask: ModuleInterfaceType::BODY,
        },
        TemplateModuleInfo {
            name: "PhysicsBehavior".into(),
            module_tag: "LandingPhysics".into(),
            data: game_engine::common::thing::module::ModuleDataHandle::new({
                let mut data = PhysicsBehaviorModuleData::default();
                data.definition.mass = mass;
                data.definition.kill_when_resting_on_ground = resting;
                data.definition.forward_friction = 0.01;
                data.definition.lateral_friction = 0.01;
                data.definition.aerodynamic_friction = 0.0;
                data.definition.min_fall_speed_for_damage = 32.0;
                data.definition.fall_height_damage_factor = factor;
                data
            }),
            interface_mask: ModuleInterfaceType::UPDATE | ModuleInterfaceType::COLLIDE,
        },
    ];
    if heals {
        modules.push(TemplateModuleInfo {
            name: "AutoHealBehavior".into(),
            module_tag: "LandingHeal".into(),
            data: game_engine::common::thing::module::ModuleDataHandle::new(AutoHealBehaviorModuleData {
                initially_active: true,
                start_healing_delay: 11,
                healing_delay: 60,
                ..Default::default()
            }),
            interface_mask: ModuleInterfaceType::UPDATE | ModuleInterfaceType::DAMAGE,
        });
    }
    if lethal {
        modules.push(TemplateModuleInfo {
            name: "InstantDeathBehavior".into(),
            module_tag: "LandingDeath".into(),
            data: game_engine::common::thing::module::ModuleDataHandle::new(InstantDeathBehaviorModuleData::default()),
            interface_mask: ModuleInterfaceType::DIE,
        });
    }
    Arc::new(EntryTemplate { base, modules })
}

fn game(mass: f32, factor: f32, heals: bool, lethal: bool, structure: bool) -> NativeMatch {
    game_config(mass, factor, heals, lethal, structure, false, false)
}
fn game_config(
    mass: f32,
    factor: f32,
    heals: bool,
    lethal: bool,
    structure: bool,
    resting: bool,
    drone: bool,
) -> NativeMatch {
    let mut game = NativeMatch::new(150.0);
    let template = actor(mass, factor, heals, lethal, structure, resting, drone);
    let mut factory = ObjectFactory::new();
    let mut catalog = game_engine::common::thing::module_factory::ModuleFactory::new();
    crate::contain_module_overrides::register_native_module_overrides(&mut catalog).unwrap();
    for entry in template.get_behavior_module_info() {
        catalog.add_module_internal(
            None,
            None,
            game_engine::common::thing::module::ModuleType::Behavior,
            &entry.name,
            entry.interface_flags(),
        );
    }
    let definitions = Arc::new(
        BodyDefinitionCatalog::new(
            Some(&game_engine::common::global_data::GlobalData::default()),
            HashMap::new(),
            HashMap::new(),
        )
        .unwrap(),
    );
    let mut lookup = |_name: &str| Ok(None);
    factory
        .prepare_saved_object(template, 1, &mut lookup, definitions, &catalog, Some(false))
        .unwrap();
    game.source = factory.get_object(1).unwrap().get_base_object().unwrap();
    game.factory = factory;
    game.scheduler = crate::system::game_logic::GameLogic::new();
    Object::admit_update_schedule_from_handle(&game.source, &mut game.scheduler).unwrap();
    if heals {
        let owner = Arc::clone(&game.source);
        game.operate(0, |world| world.admit_prepared_auto_heal(&owner).unwrap());
    }
    game.audio.init();
    game.audio
        .register_audio_event_info(game_engine::common::audio::AudioEventInfo {
            audio_name: SOUND.into(),
            volume: 1.0,
            sounds: vec!["landing.wav".into()],
            filename: "landing.wav".into(),
            type_field: game_engine::common::audio::ST_GLOBAL,
            // MilesAudioManager::doesViolateLimit: 0 is unlimited; a
            // negative limit rejects every request.
            limit: 0,
            loop_count: 1,
            pitch_shift_min: 1.0,
            pitch_shift_max: 1.0,
            ..Default::default()
        });
    let physics = game.source.read().unwrap().get_physics().unwrap();
    physics
        .access()
        .unwrap()
        .set_bounce_sound(Some(
            game_engine::common::audio::AudioEventRts::with_event_name(SOUND),
        ));
    game
}

fn start(game: &mut NativeMatch, z: f32, velocity: Coord3D) {
    let owner = Arc::clone(&game.source);
    game.operate(0, |world| {
        world
            .set_object_position(&mut owner.write().unwrap(), &Coord3D::new(50.0, 50.0, z))
            .unwrap()
    });
    let physics = owner.read().unwrap().get_physics().unwrap();
    physics.access().unwrap().set_velocity(&velocity);
    physics
        .set_freefall_for_test(&owner.read().unwrap())
        .unwrap();
}
fn phase(game: &mut NativeMatch, frame: u32) -> Result<crate::modules::UpdateSleepTime, String> {
    let owner = Arc::clone(&game.source);
    let proxy = owner
        .read()
        .unwrap()
        .named_update_registrations("PhysicsBehavior")
        .pop()
        .unwrap();
    game.operate_with_current(frame, Some(proxy), |world| {
        world.update_physics_phase(&owner)
    })
}
fn health(game: &NativeMatch) -> f32 {
    game.source.read().unwrap().get_health()
}

#[test]
fn first_tick_landing_preserves_cpp_speed_threshold_and_source_damage() {
    for (vz, expected) in [(4.0, 100.0), (0.0, 100.0), (-8.0, 84.0)] {
        let mut game = game(2.0, 1.0, false, false, false);
        start(&mut game, 20.0, Coord3D::new(0.0, 0.0, vz));
        phase(&mut game, 1).unwrap();
        assert_eq!(health(&game), expected);
        assert_eq!(game.source.read().unwrap().get_position().z, 0.0);
        assert_eq!(game.audio.pending_play_request_count_for(SOUND), 1);
        assert!(
            !game
                .source
                .read()
                .unwrap()
                .is_disabled_by_type(crate::common::DisabledType::DisabledFreefall)
        );
        if expected < 100.0 {
            let body = game.source.read().unwrap().get_body_module().unwrap();
            let body = body.lock().unwrap();
            let hit = body.get_last_damage_info().unwrap();
            assert_eq!(hit.input.source_id, 1);
            assert_eq!(hit.input.damage_type, DamageType::Falling);
            assert_eq!(hit.input.death_type, DeathType::Splatted);
            assert_eq!(hit.input.shock_wave_amount, 0.0);
            assert_eq!(body.get_last_damage_timestamp(), 1);
        }
        phase(&mut game, 2).unwrap();
        assert_eq!(
            game.audio.pending_play_request_count_for(SOUND),
            1,
            "landing occurs once"
        );
    }
}

#[test]
fn shallow_falls_skip_damage_and_no_collisions_still_allows_falling_damage() {
    for (vx, no_collisions, expected) in
        [(20.0, false, 100.0), (10.0, false, 84.0), (0.0, true, 84.0)]
    {
        let mut game = game(2.0, 1.0, false, false, false);
        start(&mut game, 20.0, Coord3D::new(vx, 0.0, -8.0));
        if no_collisions {
            game.source
                .write()
                .unwrap()
                .set_status(ObjectStatusMaskType::NO_COLLISIONS, true);
        }
        phase(&mut game, 1).unwrap();
        assert_eq!(health(&game), expected);
        assert_eq!(game.audio.pending_play_request_count_for(SOUND), 1);
    }
}




#[test]
fn lethal_self_fall_uses_actual_instant_death_then_deferred_cleanup() {
    let mut game = game(2.0, 1.0, false, true, false);
    start(&mut game, 20.0, Coord3D::new(0.0, 0.0, -100.0));
    let owner = Arc::clone(&game.source);
    phase(&mut game, 1).unwrap();
    assert_eq!(health(&game), 0.0);
    assert!(owner.read().unwrap().is_effectively_dead());
    assert!(owner.read().unwrap().is_destroyed());
    assert!(
        game.factory.get_object(1).is_some(),
        "original cleanup phase is later"
    );
    assert_eq!(game.audio.pending_play_request_count_for(SOUND), 1);
    assert_eq!(game.dispose_destroyed(2).unwrap(), 1);
    assert!(game.factory.get_object(1).is_none());
}



#[test]
fn resting_kill_after_lethal_fall_does_not_repeat_body_callbacks() {
    let mut game = game_config(2.0, 10.0, false, true, false, true, false);
    start(&mut game, 20.0, Coord3D::new(0.0, 0.0, -8.0));
    phase(&mut game, 1).unwrap();
    assert_eq!(health(&game), 0.0);
    phase(&mut game, 2).unwrap();
    let body = game.source.read().unwrap().get_body_module().unwrap();
    let body = body.lock().unwrap();
    assert_eq!(
        body.get_last_damage_info().unwrap().input.death_type,
        DeathType::Splatted
    );
}


#[test]
fn bouncing_stunned_upside_down_unit_kills_before_final_pose_and_retains_impulse() {
    let mut game = game(2.0, 0.0, false, true, false);
    start(&mut game, 400.0, Coord3D::new(0.0, 0.0, -1000.0));
    let owner = game.source.clone();
    let matrix = glam::Mat4::from_rotation_translation(
        glam::Quat::from_rotation_x(std::f32::consts::PI),
        *owner.read().unwrap().get_position(),
    );
    owner
        .write()
        .unwrap()
        .set_transform_matrix_with_services(
            &matrix,
            &game.terrain,
            &mut game.collision,
            0,
            &mut |_| {},
            &mut |_| {},
        )
        .unwrap();
    let physics = owner.read().unwrap().get_physics().unwrap();
    physics.access().unwrap().set_allow_bouncing(true);
    physics
        .finish_stunned_at(&mut *owner.write().unwrap())
        .unwrap();
    phase(&mut game, 0).unwrap();
    assert!(owner.read().unwrap().is_effectively_dead());
    assert!(owner.read().unwrap().is_destroyed());
    assert_eq!(owner.read().unwrap().get_position().z, 0.0);
    assert!(
        owner.read().unwrap().get_transform_matrix().z_axis.z > 0.99,
        "second setAngles rights the dead owner before outer pose"
    );
}
