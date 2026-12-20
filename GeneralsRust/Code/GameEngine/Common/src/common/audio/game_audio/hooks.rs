//! Hook registration, session play-failure reporting, and audio locality/affect helpers.

use super::*;

// AUDIO_VIEW_RESOLVER → SystemStores.audio_hooks.view_resolver

pub fn register_audio_view_resolver(resolver: Arc<dyn AudioViewResolver>) -> bool {
    let services = crate::common::common_services::common_services();
    let mut hooks = services.system.audio_hooks.lock();
    let first = hooks.view_resolver.is_none();
    hooks.view_resolver = Some(resolver);
    first
}

pub fn register_sound_playback_hook(hook: Arc<dyn SoundPlaybackHook>) -> bool {
    let services = crate::common::common_services::common_services();
    let mut hooks = services.system.audio_hooks.lock();
    let first = hooks.sound_playback_hook.is_none();
    hooks.sound_playback_hook = Some(hook);
    first
}

pub fn sound_playback_hook_registered() -> bool {
    crate::common::common_services::common_services()
        .system
        .audio_hooks
        .lock()
        .sound_playback_hook
        .is_some()
}

pub fn register_audio_locality_resolver(resolver: Arc<dyn AudioLocalityResolver>) -> bool {
    let services = crate::common::common_services::common_services();
    let mut hooks = services.system.audio_hooks.lock();
    let first = hooks.locality_resolver.is_none();
    hooks.locality_resolver = Some(resolver);
    first
}

pub(crate) fn with_sound_playback_hook<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&dyn SoundPlaybackHook) -> R,
{
    let hook = crate::common::common_services::common_services()
        .system
        .audio_hooks
        .lock()
        .sound_playback_hook
        .clone();
    hook.map(|hook| f(hook.as_ref()))
}

// Session-wide play-failure reports (event name -> reason).
//
// C++ surfaced missing audio with `DEBUG_ASSERTLOG("Missing Audio File:
// '%s'")` at `AudioFileCache::openFile` (MilesAudioManager.cpp:3134). The
// Rust play path previously discarded `hook.play` Err strings and unresolved
// addAudioEvent handles, so a fully mute game was log-identical to a working
// one. Each failing event name logs once per session (rate limit) instead of
// once per frame.
//
/// Report a TheAudio play failure for `event_name`, rate-limited to one
/// `warn!` per event name per session. Returns true when this call logged.
pub(super) fn report_play_failure_once(event_name: &str, reason: &str) -> Bool {
    report_play_failure_once_in(
        &crate::common::common_services::common_services(),
        event_name,
        reason,
    )
}

pub(super) fn report_play_failure_once_in(
    services: &crate::common::common_services::CommonServices,
    event_name: &str,
    reason: &str,
) -> Bool {
    let mut reports = services.system.play_failure_reports.lock();
    if reports.contains_key(event_name) {
        return false;
    }
    reports.insert(event_name.to_string(), reason.to_string());
    log::warn!("TheAudio play failed {event_name}: {reason}");
    true
}

#[cfg(test)]
pub(super) fn reset_play_failure_reports_for_tests() {
    crate::common::common_services::common_services()
        .system
        .play_failure_reports
        .lock()
        .clear();
}

#[cfg(test)]
pub(super) fn play_failure_report_reason_for_tests(event_name: &str) -> Option<AsciiString> {
    crate::common::common_services::common_services()
        .system
        .play_failure_reports
        .lock()
        .get(event_name)
        .cloned()
}

pub(super) fn audio_view_resolver() -> Option<Arc<dyn AudioViewResolver>> {
    crate::common::common_services::common_services()
        .system
        .audio_hooks
        .lock()
        .view_resolver
        .clone()
}

/// C++ `AudioManager::shouldPlayLocally` (GameAudio.cpp:988-1051).
///
/// Music and missing player-restriction bits default Everyone. `ST_PLAYER` +
/// `ST_UI` with no owner plays. Else owning player must match / be ally / be enemy.
pub fn should_play_locally_for_players(
    type_field: u32,
    is_music: bool,
    owning_player_index: Int,
    owning_player_exists: bool,
    local_player_index: Option<Int>,
    local_player_active: bool,
    observer_look_at: Option<Int>,
    local_exists_and_has_team: bool,
    relationship_to_local: AudioLocalityRelationship,
) -> Bool {
    if is_music {
        return true;
    }
    let player_restriction_mask = ST_PLAYER | ST_ALLIES | ST_ENEMIES | ST_EVERYONE;
    if (type_field & player_restriction_mask) == 0 {
        return true;
    }
    if (type_field & ST_EVERYONE) != 0 {
        return true;
    }
    if (type_field & ST_PLAYER) != 0 && (type_field & ST_UI) != 0 && !owning_player_exists {
        return true;
    }
    if !owning_player_exists {
        return false;
    }
    let mut local = match local_player_index {
        Some(index) => index,
        None => return false,
    };
    if !local_player_active {
        local = match observer_look_at {
            Some(index) => index,
            None => return false,
        };
    }
    if !local_exists_and_has_team {
        return false;
    }
    if (type_field & ST_PLAYER) != 0 {
        return owning_player_index == local;
    }
    if (type_field & ST_ALLIES) != 0 {
        return owning_player_index != local
            && relationship_to_local == AudioLocalityRelationship::Allies;
    }
    if (type_field & ST_ENEMIES) != 0 {
        return relationship_to_local == AudioLocalityRelationship::Enemies;
    }
    false
}

#[inline]
pub(super) fn affect_has(mask: AudioAffect, flag: AudioAffect) -> bool {
    mask.has(flag)
}

pub(super) fn event_matches_audio_affect(event: &AudioEventRts, which: AudioAffect) -> bool {
    let event_affect = match event.get_audio_event_info().map(|info| info.sound_type) {
        Some(AudioType::Music) => AudioAffect::Music,
        Some(AudioType::Streaming) => AudioAffect::Speech,
        _ => {
            if event.is_positional_audio() {
                AudioAffect::Sound3D
            } else {
                AudioAffect::Sound
            }
        }
    };

    affect_has(which, event_affect)
}

/// C++ `MilesAudioManager::playStream` sets `INFINITE_LOOP_COUNT` for `AT_Music`.
#[must_use]
pub fn music_repeats_source_infinitely(event: &AudioEventRts) -> bool {
    event
        .get_audio_event_info()
        .is_some_and(|info| info.sound_type == AudioType::Music)
}
