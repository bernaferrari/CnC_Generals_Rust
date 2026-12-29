//! Native raw events already have one receiving camera owner in Main.
use super::*;
use game_engine::common::message_stream::{WindowInputDispatch, WindowInputDispatchResult};

#[test]
fn native_pipeline_does_not_repeat_raw_camera_actions_through_core_look_at() {
    crate::test_support::ensure_ambient_host();
    let mut native =
        GameClient::new_with_input_authority(ClientInputAuthority::NativeHosted).unwrap();
    let mut core = GameClient::new().unwrap();
    native.init_message_translators().unwrap();
    core.init_message_translators().unwrap();
    let native_count = native.message_stream().translator_count();
    assert_eq!(native_count + 1, core.message_stream().translator_count());
    native.init_message_translators().unwrap();
    assert_eq!(native.message_stream().translator_count(), native_count);

    for message in [
        GameMessageType::RawMouseWheel(1),
        GameMessageType::FrameTick(1),
    ] {
        native
            .input
            .message_stream
            .append_message_value(GameMessage::new(message));
    }
    let mut ui = InGameUISubsystem::default();
    let mut camera_requests = 0;
    let mut dispatch = |request, _: &mut Vec<GameMessage>, _: &mut dyn std::any::Any| {
        if matches!(request, WindowInputDispatch::Camera(_)) {
            camera_requests += 1;
        }
        None::<WindowInputDispatchResult>
    };
    native
        .input
        .message_stream
        .propagate_messages_with_context(&mut dispatch, &mut ui)
        .unwrap();
    assert_eq!(
        camera_requests, 0,
        "native wheel/frame already belongs to Main camera input"
    );
    assert_eq!(core.input.authority, ClientInputAuthority::StandaloneCore);
}
