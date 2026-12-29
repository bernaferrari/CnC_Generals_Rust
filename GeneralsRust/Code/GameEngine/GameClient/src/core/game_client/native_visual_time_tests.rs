use crate::message_stream::message_stream::get_message_stream;
// Receiving native prefix facts are observed at the original late UI boundary.
use super::*;
use crate::test_support::with_receiving_ui;

fn client(frame: u32) -> GameClient {
    let mut client = GameClient::new().unwrap();
    client.initialized = true;
    client.set_frame(frame);
    client
}
fn frames(frame: u32) -> NativeParticleFrames {
    NativeParticleFrames {
        logic_frame: frame,
        client_frame: frame,
    }
}

fn install_script_engine(world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>) {
    let engine = gamelogic::scripting::engine::ScriptEngine::new_with_services(world).unwrap();
    *world.scripts().engine().write().unwrap() = Some(engine);
}

fn set_script_freeze(
    world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
    script: bool,
) {
    let mut slot = world.scripts().engine().write().unwrap();
    let engine = slot.as_mut().expect("fixture script engine");
    if script {
        engine.do_freeze_time();
    } else {
        engine.do_unfreeze_time();
    }
}

#[test]
fn legacy_visual_time_observation_prefers_bound_world_script_freeze() {
    crate::test_support::ensure_ambient_host();
    let owner = gamelogic::system::engine_stores::new_world_services();
    let foreign = gamelogic::system::engine_stores::new_world_services();
    install_script_engine(&owner);
    install_script_engine(&foreign);
    let mut receiver = client(501);
    receiver.bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(
        std::sync::Arc::clone(&owner),
    ));

    set_script_freeze(&owner, true);
    set_script_freeze(&foreign, false);
    assert!(receiver.legacy_visual_time_observation().frozen);

    set_script_freeze(&owner, false);
    set_script_freeze(&foreign, true);
    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        assert!(
            !receiver.legacy_visual_time_observation().frozen,
            "foreign active script freeze must not freeze the bound owner observation"
        );
    });
}
#[test]
fn native_visual_time_is_instance_scoped_and_repeated_frame_is_consumed_once() {
    crate::test_support::ensure_ambient_host();
    let mut a = client(71);
    let mut b = client(71);
    assert_eq!(
        a.admit_visual_time(NativeVisualTime {
            frozen: false,
            visual_speed: 2.5
        })
        .unwrap(),
        (false, 2.5)
    );
    assert_eq!(
        b.admit_visual_time(NativeVisualTime {
            frozen: true,
            visual_speed: 0.5
        })
        .unwrap(),
        (true, 0.5)
    );
    assert_eq!(
        a.admit_visual_time(NativeVisualTime {
            frozen: false,
            visual_speed: 3.
        })
        .unwrap(),
        (true, 3.)
    );
    a.set_frame(72);
    assert_eq!(
        a.admit_visual_time(NativeVisualTime {
            frozen: false,
            visual_speed: 3.
        })
        .unwrap(),
        (false, 3.)
    );
    b.set_frame(72);
    assert_eq!(
        b.admit_visual_time(NativeVisualTime {
            frozen: false,
            visual_speed: -1.
        })
        .unwrap(),
        (false, -1.)
    );
}
#[test]
fn invalid_visual_speed_does_not_consume_receiving_frame() {
    crate::test_support::ensure_ambient_host();
    let mut client = client(93);
    let before = client.render.last_visual_time_frame;
    for speed in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(
            client
                .admit_visual_time(NativeVisualTime {
                    frozen: false,
                    visual_speed: speed
                })
                .is_err()
        );
        assert_eq!(client.render.last_visual_time_frame, before);
    }
    assert_eq!(
        client
            .admit_visual_time(NativeVisualTime {
                frozen: false,
                visual_speed: 1.
            })
            .unwrap(),
        (false, 1.)
    );
}
#[path = "tests/native_visual_time_delta.rs"]
mod delta_drawable;

#[test]
fn receiving_freeze_admission_matches_extracted_cpp_truth_repeat_and_unsigned_wrap_trace() {
    crate::test_support::ensure_ambient_host();
    let corpus = include_str!("native_visual_time_tests/fixtures/client_freeze_cpp.csv");
    let mut client = GameClient::new().unwrap();
    let mut rows = 0;
    for line in corpus.lines().skip(1) {
        let fields: Vec<_> = line.split(',').collect();
        assert_eq!(fields.len(), 9);
        let frame = fields[2].parse::<u32>().unwrap();
        let flag = |index: usize| match fields[index] {
            "0" => false,
            "1" => true,
            value => panic!("invalid oracle boolean {value}"),
        };
        let frozen = (flag(3) && !flag(4)) || flag(5) || flag(6) || flag(7);
        client.set_frame(frame);
        let (actual, speed) = client
            .admit_visual_time(NativeVisualTime {
                frozen,
                visual_speed: 1.,
            })
            .unwrap();
        assert_eq!(
            actual,
            flag(8),
            "original CPP {} case{} frame{}",
            fields[0],
            fields[1],
            frame
        );
        assert_eq!(speed, 1.);
        assert_eq!(client.render.last_visual_time_frame, frame);
        rows += 1;
    }
    assert_eq!(
        rows, 75,
        "all original oracle offers must execute in one continuous trace"
    );
}

