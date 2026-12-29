use super::replay_logic_step_count;
use crate::cnc_game_engine::CnCGameEngine;
use crate::command_line::CommandLineArgs;
use crate::game_logic::{
    BuildingData, BuildingType, GameLogic, KindOf, ObjectId, ProductionItem, ProductionKind,
    Resources, Team, ThingTemplate,
};
use glam::Vec3;
use std::sync::Arc;
use winit::{event_loop::EventLoop, window::WindowAttributes};

fn replay_factory_template() -> ThingTemplate {
    let mut factory = ThingTemplate::new("ReplayFastForwardFactory");
    factory.set_health(500.0);
    factory.add_kind_of(KindOf::Structure);
    factory.add_kind_of(KindOf::FSBarracks);
    // QueueProductionExitUpdate.cpp:196-206 advances integer delay only
    // for an Object that actually declares this update module.
    factory.construction.production_exit_metadata = Some(crate::game_logic::ProductionExitMetadata {
        style: crate::game_logic::ProductionExitStyle::Queue,
        unit_create_point: [0.0; 3],
        natural_rally_point: [0.0; 3],
        exit_delay_frames: 9,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    factory
}

#[cfg(test)]
#[test]
fn replay_factory_declares_queue_exit_before_counting_integer_delay() {
    let template = replay_factory_template();
    let metadata = template
        .construction.production_exit_metadata
        .expect("authored Queue exit module");
    assert!(metadata.is_queue());
    assert_eq!(metadata.exit_delay_frames, 9);
    assert_eq!(metadata.initial_burst, 0);
    let mut object = crate::game_logic::Object::new(template, ObjectId(1), Team::USA);
    object.queue_exit_record(&metadata);
    object.tick_queue_exit(&metadata);
    assert_eq!(object.work.production.production_exit_state.delay_frames, 8);
}

#[cfg(test)]
#[test]
fn replay_fast_forward_runs_shadow_queue_per_actual_fixed_step() {
    // The full regression runs through the `internal` probe binary because
    // macOS requires winit event loops on the process main thread, while
    // Rust's unit-test harness executes tests on worker threads.
    assert_eq!(replay_logic_step_count(false), 1);
    assert_eq!(replay_logic_step_count(true), 4);
}
