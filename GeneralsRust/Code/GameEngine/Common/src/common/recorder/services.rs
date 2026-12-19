use std::sync::Mutex;

use super::Recorder;
use crate::common::message_stream::{GameMessage, GameMessageArgumentType, get_message_stream};

/// C++ `RecorderClass::playbackFile` / `stopPlayback` append
/// `MSG_NEW_GAME` / `MSG_CLEAR_GAME_DATA` to **TheMessageStream**
/// (Recorder.cpp:447, 1123-1134), not TheCommandList.
pub(super) fn append_game_message_to_the_message_stream(msg: &GameMessage) {
    let stream_lock = get_message_stream();
    let Ok(mut stream) = stream_lock.write() else {
        return;
    };
    let dest = stream.append_message(msg.get_type().clone());
    dest.set_player_index(msg.get_player_index());
    for arg in msg.get_arguments() {
        match &arg.data {
            GameMessageArgumentType::Integer(v) => dest.append_integer_argument(*v),
            GameMessageArgumentType::Real(v) => dest.append_real_argument(*v),
            GameMessageArgumentType::Boolean(v) => dest.append_boolean_argument(*v),
            GameMessageArgumentType::ObjectID(v) => dest.append_object_id_argument(*v),
            GameMessageArgumentType::DrawableID(v) => dest.append_drawable_id_argument(*v),
            GameMessageArgumentType::TeamID(v) | GameMessageArgumentType::SquadID(v) => {
                dest.append_team_id_argument(*v)
            }
            GameMessageArgumentType::Location(v) => dest.append_location_argument(v.clone()),
            GameMessageArgumentType::Pixel(v) => dest.append_pixel_argument(v.clone()),
            GameMessageArgumentType::PixelRegion(v) => dest.append_pixel_region_argument(v.clone()),
            GameMessageArgumentType::Timestamp(v) => dest.append_timestamp_argument(*v),
            GameMessageArgumentType::WideChar(v) => dest.append_wide_char_argument(*v),
            GameMessageArgumentType::String(v) => dest.append_string_argument(v.clone()),
        }
    }
}

fn ensure_recorder_mutex_in(
    services: &std::sync::Arc<crate::common::common_services::CommonServices>,
) -> std::sync::Arc<Mutex<Recorder>> {
    let mut slot = services.system.recorder.lock();
    if slot.is_none() {
        log::info!("Recorder initialized");
    }
    std::sync::Arc::clone(
        slot.get_or_insert_with(|| std::sync::Arc::new(Mutex::new(Recorder::new()))),
    )
}

fn ensure_recorder_mutex() -> std::sync::Arc<Mutex<Recorder>> {
    ensure_recorder_mutex_in(&crate::common::common_services::common_services())
}

/// Initialize and obtain the instance recorder
/// Matches C++ TheRecorder and createRecorder() from Recorder.cpp:335-336, 1593-1595
pub fn init_recorder() -> std::sync::Arc<Mutex<Recorder>> {
    ensure_recorder_mutex()
}

/// Get the instance recorder (creates if needed)
pub fn get_recorder() -> std::sync::Arc<Mutex<Recorder>> {
    init_recorder()
}

/// Execute a closure with mutable access to the recorder owned by `services`.
pub fn with_recorder_mut_in<R>(
    services: &std::sync::Arc<crate::common::common_services::CommonServices>,
    f: impl FnOnce(&mut Recorder) -> R,
) -> Option<R> {
    let slot = services.system.recorder.lock();
    let recorder = slot.as_ref()?;
    recorder.lock().ok().map(|mut guard| f(&mut *guard))
}

/// Execute a closure with shared access to the recorder owned by `services`.
pub fn with_recorder_in<R>(
    services: &std::sync::Arc<crate::common::common_services::CommonServices>,
    f: impl FnOnce(&Recorder) -> R,
) -> Option<R> {
    let slot = services.system.recorder.lock();
    let recorder = slot.as_ref()?;
    recorder.lock().ok().map(|guard| f(&*guard))
}

/// Execute a closure with mutable access to the instance recorder
pub fn with_recorder_mut<R>(f: impl FnOnce(&mut Recorder) -> R) -> Option<R> {
    with_recorder_mut_in(&crate::common::common_services::common_services(), f)
}

/// Execute a closure with shared access to the instance recorder
pub fn with_recorder<R>(f: impl FnOnce(&Recorder) -> R) -> Option<R> {
    with_recorder_in(&crate::common::common_services::common_services(), f)
}
