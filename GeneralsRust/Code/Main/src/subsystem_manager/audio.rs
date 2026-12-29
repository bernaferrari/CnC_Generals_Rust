use super::SubsystemInterface;
#[cfg(test)]
use super::SubsystemManager;
use anyhow::{Result, anyhow};
use log::{debug, info, warn};
use std::collections::HashMap;
use ww3d_engine::FrameTiming;

use crate::lock_or_recover;

/// One synchronous delivery borrows the receiving presentation's audio stream.
struct ReceivingAudioSelection<'a> {
    audio: &'a mut game_engine::common::random_value::RandomState,
}
impl game_engine::common::audio::audio_event_rts::AudioEventSelection
    for ReceivingAudioSelection<'_>
{
    fn index(&mut self, _logical: bool, count: usize) -> usize {
        if count <= 1 {
            return 0;
        }
        // Queued native presentation creates non-logical AudioEventRts values.
        // Actual logical sound producers select synchronously before this queue.
        let value = self.audio.next_u32();
        value as usize % count
    }
    fn real(&mut self, low: f32, high: f32) -> f32 {
        self.audio.next_real(low, high)
    }
}

struct RecentWorldSound {
    name: String,
    position: glam::Vec3,
    time: std::time::Instant,
    gain: f32,
}

/// A short release keeps consecutive salvos from pumping the music or
/// dialogue buses. Only the gain of new, ordinary world samples changes.
#[derive(Default)]
struct BattleMix {
    mode: i32,
    last: Option<std::time::Instant>,
    last_callout: Option<std::time::Instant>,
    last_impact: Option<(std::time::Instant, f32)>,
    load: f32,
    listener: glam::Vec3,
    sliders: game_engine::common::audio::audio_event_rts::MilesVolumeSliders,
    recent: std::collections::VecDeque<RecentWorldSound>,
}

impl BattleMix {
    // AudioEventInfo.h ST_VOICE. Some mods instead use streaming speech or
    // only mark the response on the command that emitted it.
    const VOICE: u32 = 0x10;

    fn set_listener(&mut self, pos: game_engine::common::audio::Coord3D) {
        // Common stores C++ Z-up, but requests and repeat history are Y-up.
        self.listener = game_engine::common::system::geometry::cpp_zup_to_host_yup(pos).into();
    }

    fn cinematic_impact(
        event: &crate::game_logic::AudioEventRequest,
        info: &game_engine::common::audio::AudioEventInfo,
    ) -> bool {
        use game_engine::common::audio::audio_event_rts::{AC_LOOP, AudioType, ST_WORLD};
        let level = event.volume.filter(|v| *v != -1.).unwrap_or(info.volume);
        !event.stop && !event.is_looping && info.control & AC_LOOP == 0
            && !event.unit_response && event.variation_memory_key.is_none()
            && info.sound_type == AudioType::SoundEffect
            && info.type_field & (ST_WORLD | Self::VOICE) == ST_WORLD
            && event.position.is_some_and(|p| p.is_finite())
            && level.is_finite() && level > 0.
            && ["ExplosionNeutron", "ExplosionMiniNuke", "ExplosionMOAB",
                "BuildingCollapse1", "BuildingCollapse2", "BuildingCollapse3"]
                .iter().any(|name| event.event_type.eq_ignore_ascii_case(name))
    }

    fn impact_cutoff_hz(
        &self,
        event: &crate::game_logic::AudioEventRequest,
        info: &game_engine::common::audio::AudioEventInfo,
    ) -> Option<f32> {
        if self.mode == 0 || !Self::cinematic_impact(event, info) {
            return None;
        }
        let gain = self.audibility(event, info);
        // Preserve the sharp attack inside the authored near range. Farther
        // out, high frequencies recede and the recording's rumble carries.
        (gain > 0. && gain < 1.).then(|| 520. + 15_480. * gain * gain)
    }

    fn impact_gain(&self, now: std::time::Instant) -> f32 {
        let Some((start, strength)) = self.last_impact else { return 1. };
        let t = (now.saturating_duration_since(start).as_secs_f32() / 0.65).min(1.);
        1. - 0.35 * strength * (1. - t).powi(2)
    }

    // Match the backend's distance model for estimating crowding only.
    // The sink still applies positional attenuation exactly once.
    fn audibility(
        &self,
        event: &crate::game_logic::AudioEventRequest,
        info: &game_engine::common::audio::AudioEventInfo,
    ) -> f32 {
        use game_engine::common::audio::audio_event_rts::{
            ST_WORLD, miles_positional_gain, miles_positional_ranges,
        };
        let Some(position) = event.position.filter(|_| info.type_field & ST_WORLD != 0) else {
            return 1.;
        };
        let (min, max) = miles_positional_ranges(
            Some(info), self.sliders.global_min_range, self.sliders.global_max_range,
        );
        if max <= 0. || !max.is_finite() || !position.is_finite() {
            return 1.;
        }
        miles_positional_gain(position.distance(self.listener), min, max)
    }

    // Co-located copies of a sample can stack almost coherently. Ease back
    // those repeats, leaving another part of the map free to sound distinct.
    fn repeat_gain(
        &mut self,
        now: std::time::Instant,
        event: &crate::game_logic::AudioEventRequest,
        gain: f32,
    ) -> f32 {
        const WINDOW: f32 = 0.14;
        const RADIUS: f32 = 64.;
        const LIMIT: usize = 32;
        let Some(position) = event.position.filter(|p| p.is_finite()) else {
            return 1.;
        };
        let age = |sound: &RecentWorldSound| now.saturating_duration_since(sound.time).as_secs_f32();
        while self.recent.front().is_some_and(|sound| age(sound) >= WINDOW) {
            self.recent.pop_front();
        }
        let mut overlap = 0.;
        for sound in &self.recent {
            if sound.name.eq_ignore_ascii_case(&event.event_type) {
                let near = (1. - position.distance_squared(sound.position) / RADIUS.powi(2)).max(0.);
                overlap += near * (1. - age(sound) / WINDOW) * sound.gain;
            }
        }
        let mut name = if self.recent.len() >= LIMIT {
            self.recent.pop_front().map(|sound| sound.name).unwrap_or_default()
        } else {
            String::new()
        };
        name.clone_from(&event.event_type);
        self.recent.push_back(RecentWorldSound {
            name,
            position,
            time: now,
            gain,
        });
        (1. + overlap * 1.5).sqrt().recip().max(0.35)
    }

    fn callout(
        event: &crate::game_logic::AudioEventRequest,
        info: &game_engine::common::audio::AudioEventInfo,
    ) -> bool {
        use game_engine::common::audio::audio_event_rts::{AC_LOOP, AudioPriority, AudioType};
        let level = event.volume.filter(|v| *v != -1.).unwrap_or(info.volume);
        !event.stop
            && !event.is_looping
            && info.control & AC_LOOP == 0
            && info.sound_type != AudioType::Music
            && level.is_finite()
            && level > 0.
            && (event.unit_response
                || event.variation_memory_key.is_some()
                || info.type_field & Self::VOICE != 0
                || info.sound_type == AudioType::Streaming
                || info.priority == AudioPriority::Critical)
    }

    fn callout_gain(&self, now: std::time::Instant) -> f32 {
        let Some(start) = self.last_callout else { return 1. };
        // Keep the first syllable clear, then smoothly release over 600 ms.
        // Only new one-shots change. No live channel or bus is faded.
        let elapsed = now.saturating_duration_since(start).as_secs_f32();
        let t = ((elapsed - 0.3) / 0.6).clamp(0., 1.);
        let depth = if self.mode == 2 { 0.55 } else { 0.32 };
        1. - depth * (1. - t * t * (3. - 2. * t))
    }

    fn volume(
        &mut self,
        now: std::time::Instant,
        event: &crate::game_logic::AudioEventRequest,
        info: &game_engine::common::audio::AudioEventInfo,
    ) -> Option<f32> {
        use game_engine::common::audio::audio_event_rts::{AC_LOOP, AudioPriority, AudioType, ST_WORLD};
        if self.mode == 0 || event.is_looping || info.control & AC_LOOP != 0
            || event.stop || event.unit_response
            || event.variation_memory_key.is_some()
            || info.sound_type != AudioType::SoundEffect
            || info.type_field & (ST_WORLD | Self::VOICE) != ST_WORLD
            || matches!(info.priority, AudioPriority::High | AudioPriority::Critical)
        {
            return event.volume;
        }
        let level = event.volume.filter(|v| *v != -1.).unwrap_or(info.volume);
        if level <= 0. || !level.is_finite() {
            return event.volume;
        }
        let audible = self.audibility(event, info);
        if audible <= 0. {
            return event.volume;
        }
        let contribution = level.min(1.) * audible;
        let repeats = self.repeat_gain(now, event, contribution);
        let elapsed = self.last.replace(now)
            .map_or(1., |last| now.saturating_duration_since(last).as_secs_f32());
        self.load = if elapsed >= 1. { 0. } else { self.load * (-elapsed / 0.16).exp() };
        // Let quieter, low-priority ambience yield before normal gameplay
        // cues when many effects arrive together.
        let pressure = self.load * match info.priority {
            AudioPriority::Lowest => 2.,
            AudioPriority::Low => 1.5,
            _ => 1.,
        };
        self.load = (self.load + contribution).min(12.);
        let reduced = if self.mode == 2 {
            // Compress peaks gently above the knee, preserving quiet ambience.
            (level.min(0.3) + (level - 0.3).max(0.) * 0.25) / (1. + pressure * 0.55).sqrt()
        } else {
            level / (1. + pressure * 0.27).sqrt()
        };
        // A collapse should leave room for its own attack. Overlapping
        // dialogue takes precedence without stacking two reductions.
        let impact = if Self::cinematic_impact(event, info) { 1. } else { self.impact_gain(now) };
        let reduced = reduced * repeats * self.callout_gain(now).min(impact);
        (reduced < level).then_some(reduced).or(event.volume)
    }
}

#[cfg(test)]
#[test]
fn battle_mix_cinematic_impact_keeps_near_attacks_and_distant_bass() {
    use game_engine::common::audio::audio_event_rts::{AudioPriority, AudioType, Coord3D, ST_WORLD};
    let info = game_engine::common::audio::AudioEventInfo {
        sound_type: AudioType::SoundEffect,
        priority: AudioPriority::Normal,
        type_field: ST_WORLD,
        min_distance: 100.,
        max_distance: 1000.,
        volume: 1.,
        ..Default::default()
    };
    let mut mix = BattleMix::default();
    mix.set_listener(Coord3D::new(250., 1800., 35.));
    let sound = |name: &str, offset: f32| crate::game_logic::AudioEventRequest::new(name)
        .with_position(glam::Vec3::new(250. + offset, 35., 1800.));
    let far = sound("ExplosionNeutron", 800.);
    assert_eq!(mix.impact_cutoff_hz(&far, &info), None);
    mix.mode = 1;
    assert_eq!(mix.audibility(&far, &info), 0.125);
    assert_eq!(mix.impact_cutoff_hz(&sound("ExplosionNeutron", 0.), &info), None);
    assert_eq!(mix.impact_cutoff_hz(&sound("ExplosionNeutron", 1000.), &info), None);
    assert_eq!(mix.impact_cutoff_hz(&sound("Other", 800.), &info), None);
    let middle = mix.impact_cutoff_hz(&sound("BuildingCollapse1", 200.), &info).unwrap();
    let distant = mix.impact_cutoff_hz(&far, &info).unwrap();
    assert!(distant > 500. && distant < middle);
    let now = std::time::Instant::now();
    mix.last_impact = Some((now, 1.));
    assert_eq!(mix.volume(now, &far, &info), None);
    assert!(mix.volume(now, &sound("Other", 0.), &info).unwrap() < 0.7);
    assert_eq!(mix.impact_gain(now + std::time::Duration::from_secs(1)), 1.);
}

#[cfg(test)]
#[test]
fn battle_mix_recovers_between_bursts_and_protects_world_voices() {
    use game_engine::common::audio::audio_event_rts::{AudioPriority, AudioType, ST_WORLD};
    let mut mix = BattleMix { mode: 1, ..Default::default() };
    let mut info = game_engine::common::audio::AudioEventInfo::default();
    info.sound_type = AudioType::SoundEffect;
    info.priority = AudioPriority::Normal;
    info.type_field = ST_WORLD;
    info.volume = 0.9;
    let event = crate::game_logic::AudioEventRequest::new("Test");
    let now = std::time::Instant::now();
    assert_eq!(mix.volume(now, &event, &info), None);
    let overlap = mix.volume(now, &event, &info).unwrap();
    assert!(overlap > 0. && overlap < 0.9);
    info.priority = AudioPriority::Critical;
    assert_eq!(mix.volume(now, &event, &info), None);
    info.priority = AudioPriority::Normal;
    info.type_field |= 0x10;
    assert_eq!(mix.volume(now, &event, &info), None);
    info.type_field = ST_WORLD;
    let later = now + std::time::Duration::from_secs(2);
    assert_eq!(mix.volume(later, &event, &info), None);
    mix.mode = 2;
    assert!(mix.volume(later, &event, &info).unwrap() < overlap);
}

#[cfg(test)]
#[test]
fn battle_mix_prioritizes_callouts_and_releases_without_muting_the_world() {
    use game_engine::common::audio::audio_event_rts::{AC_LOOP, AudioPriority, AudioType, ST_WORLD};
    let mut info = game_engine::common::audio::AudioEventInfo::default();
    info.sound_type = AudioType::SoundEffect;
    info.priority = AudioPriority::Normal;
    info.type_field = ST_WORLD;
    info.volume = 0.8;
    let now = std::time::Instant::now();
    let mut event = crate::game_logic::AudioEventRequest::new("World");
    assert!(!BattleMix::callout(&event, &info));
    event.unit_response = true;
    assert!(BattleMix::callout(&event, &info));
    event.unit_response = false;
    info.type_field |= BattleMix::VOICE;
    assert!(BattleMix::callout(&event, &info));
    event.volume = Some(0.);
    assert!(!BattleMix::callout(&event, &info));
    event.volume = None;
    info.control |= AC_LOOP;
    assert!(!BattleMix::callout(&event, &info));
    info.type_field = ST_WORLD;
    info.control = 0;
    let mix = || BattleMix { mode: 1, last_callout: Some(now), ..Default::default() };
    let during = mix().volume(now, &event, &info).unwrap();
    let release = mix().volume(now + std::time::Duration::from_millis(600), &event, &info).unwrap();
    assert!(0. < during && during < release && release < info.volume);
    assert_eq!(mix().volume(now + std::time::Duration::from_secs(1), &event, &info), None);
    let mut original = BattleMix::default();
    assert_eq!(original.volume(now, &event, &info), None);
    info.priority = AudioPriority::Critical;
    assert!(BattleMix::callout(&event, &info));
    assert_eq!(mix().volume(now, &event, &info), None);
}

#[cfg(test)]
#[test]
fn battle_mix_weights_audible_nearby_repeats_without_double_falloff() {
    use game_engine::common::audio::audio_event_rts::{AudioPriority, AudioType, ST_WORLD};
    let info = game_engine::common::audio::AudioEventInfo {
        sound_type: AudioType::SoundEffect,
        priority: AudioPriority::Normal,
        type_field: ST_WORLD,
        min_distance: 100.,
        max_distance: 500.,
        volume: 1.,
        ..Default::default()
    };
    let now = std::time::Instant::now();
    let position = glam::Vec3::new(1000., 0., 0.);
    let sound = |name: &str, offset: f32| crate::game_logic::AudioEventRequest::new(name)
        .with_position(position + glam::Vec3::X * offset);
    let mix = || BattleMix { mode: 1, listener: position, ..Default::default() };
    let next = |first, name| {
        let mut mix = mix();
        assert_eq!(mix.volume(now, &sound("Impact", first), &info), None);
        mix.volume(now, &sound(name, 0.), &info).unwrap_or(1.)
    };
    assert_eq!(next(501., "Impact"), 1.);
    assert!(next(200., "Impact") > next(80., "Impact"));
    assert_eq!(next(80., "Impact"), next(0., "Debris"));
    assert!(next(0., "impact") < next(80., "Impact"));
    let mut mix = mix();
    for _ in 0..100 {
        mix.volume(now, &sound("Impact", 0.), &info);
    }
    assert_eq!(mix.recent.len(), 32);
    let later = now + std::time::Duration::from_secs(1);
    assert_eq!(mix.volume(later, &sound("Impact", 0.), &info), None);
    assert_eq!(mix.recent.len(), 1);
}

/// Audio Manager subsystem - handles all audio
pub struct AudioManagerSubsystem {
    battle_mix: BattleMix,
    audio_manager: Option<crate::assets::audio::AudioManager>,
    music_allowed: bool,
    _sounds_on: bool,
    _speech_on: bool,
    pub(super) queued_events: Vec<crate::game_logic::audio_dispatch_impl::AdmittedAudioRequest>,
    /// Object ids with active presentation FireSound loops (stop residual).
    /// Leftover TheAudio handles so C++ `removeAudioEvent` can stop the sink.
    pub(super) looping_object_audio: HashMap<u32, Vec<(String, u32)>>,
    pub(super) sound_effects_table: Option<crate::assets::SoundEffectsTable>,
    /// Explicit app device capability, bound once; receipts remain per world.
    common_audio_device:
        Option<std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>>,
    audio_instance: game_engine::common::audio::AudioInstance,
    pub(super) common_audio_handles: Vec<u32>,
    /// C++ template-owned `AudioEventRTS::m_playingAudioIndex` persistence
    /// (`CommandXlat.cpp:687-688`): `template\x1fslot` -> last played variation.
    voice_variation_indexes: HashMap<String, i32>,
}

impl Default for AudioManagerSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioManagerSubsystem {
    pub(crate) fn set_battle_mix(&mut self, mode: i32) {
        if mode != self.battle_mix.mode {
            self.battle_mix = BattleMix { mode, ..Default::default() };
        }
    }

    pub fn new() -> Self {
        Self {
            audio_manager: None,
            music_allowed: true,
            _sounds_on: true,
            _speech_on: true,
            queued_events: Vec::new(),
            looping_object_audio: HashMap::new(),
            sound_effects_table: None,
            common_audio_device: None,
            audio_instance: game_engine::common::audio::AudioInstance::default(),
            voice_variation_indexes: HashMap::new(),
            battle_mix: BattleMix::default(),
            common_audio_handles: Vec::new(),
        }
    }

    pub(crate) fn bind_common_audio_device(
        &mut self,
        device: std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>,
    ) {
        assert!(
            self.common_audio_device.is_none(),
            "native audio device binds only once"
        );
        self.common_audio_device = Some(device);
    }

    pub(crate) fn toggle_music(&mut self) {
        self.update_music_mute(|muted| !muted);
    }

    /// Startup flags take precedence over both native and queued controls.
    /// Change only this listener's gain, leaving scripted pause ownership intact.
    fn update_music_mute(&mut self, update: impl FnOnce(bool) -> bool) {
        if !self.music_allowed {
            return;
        }
        if let Some(device) = &self.common_audio_device {
            let mut device = lock_or_recover(device);
            if !device.is_on(generals_game_domain::audio::AudioAffect::Music) {
                return;
            }
            let muted = update(device.music_muted_for_instance(&self.audio_instance));
            device.set_music_muted_for_instance(&self.audio_instance, muted);
        } else if let Some(assets) = &mut self.audio_manager {
            if update(!assets.is_music_playing()) {
                assets.pause_audio(crate::assets::AudioAffect::Music);
            } else {
                assets.resume_audio(crate::assets::AudioAffect::Music);
            }
        }
    }

    /// Clone one event's immutable metadata from the receiving device. The
    /// mutex guard ends here, before any locality or shroud callback runs.
    pub(crate) fn receiving_audio_event_info(
        &self,
        event_name: &str,
    ) -> Option<game_engine::common::audio::AudioEventInfo> {
        let device = self.common_audio_device.as_ref()?;
        let audio = device.lock().ok()?;
        audio
            .find_audio_event_info(event_name)
            .map(|info| (*info).clone())
    }

    pub(crate) fn receiving_audio_parts(
        &mut self,
    ) -> Option<(
        &std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>,
        &game_engine::common::audio::AudioInstance,
        &mut Vec<u32>,
        &mut Vec<crate::game_logic::audio_dispatch_impl::AdmittedAudioRequest>,
    )> {
        self.common_audio_device.as_ref().map(|device| {
            (
                device,
                &self.audio_instance,
                &mut self.common_audio_handles,
                &mut self.queued_events,
            )
        })
    }
    pub(crate) fn audio_instance(&self) -> &game_engine::common::audio::AudioInstance {
        &self.audio_instance
    }
    pub(crate) fn receiving_audio_device(
        &self,
    ) -> Option<std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>> {
        self.common_audio_device.as_ref().map(std::sync::Arc::clone)
    }
    pub(crate) fn extend_audio_receipts_and_queued(
        &mut self,
        receipts: Vec<u32>,
        queued: Vec<crate::game_logic::audio_dispatch_impl::AdmittedAudioRequest>,
    ) {
        self.common_audio_handles.extend(receipts);
        self.queued_events.extend(queued);
    }
    fn retire_common_audio_receipts(&mut self) {
        if let Some(device) = &self.common_audio_device {
            lock_or_recover(device).retire_audio_handles(&self.common_audio_handles);
        }
        self.common_audio_handles.clear();
    }

    /// Install the real audio delivery queue into a test-owned manager.
    /// Device initialization is unnecessary for checking logic-to-audio delivery.
    #[cfg(test)]
    pub(crate) fn install_test_queue(manager: &mut SubsystemManager) {
        manager.add_subsystem(Self::new());
    }

    #[cfg(test)]
    pub(crate) fn take_test_queue(
        manager: &mut SubsystemManager,
    ) -> Vec<crate::game_logic::AudioEventRequest> {
        manager
            .get_mut::<Self>()
            .expect("installed audio subsystem")
            .drain_events()
    }

    /// Resolve all admitted cues against one listener pose. Never hold
    /// the mixer lock while traversing terrain or the spatial partition.
    pub(crate) fn capture_acoustics(&mut self, world: &crate::game_logic::GameLogic) {
        if !world.rules.motion_rules.enhanced() || self.queued_events.is_empty() {
            return;
        }
        let events = &mut self.queued_events;
        let Some(device) = &self.common_audio_device else {
            return;
        };
        let ear = {
            let manager = lock_or_recover(device);
            game_engine::common::system::geometry::cpp_zup_to_host_yup(*manager.get_listener_position())
                .into()
        };
        for (at, event) in events.iter_mut()
            .filter(|e| !e.stop && !e.unit_response && !e.is_looping && e.variation_memory_key.is_none())
            .filter_map(|e| Some((e.acoustic_origin()?, e)))
            .take(96)
        {
            event.acoustic_path = world.acoustic_path(at, ear);
        }
    }

    pub(crate) fn queue_admitted_event(
        &mut self,
        event: crate::game_logic::audio_dispatch_impl::AdmittedAudioRequest,
    ) {
        self.queued_events.push(event);
    }

    #[cfg(test)]
    pub fn queue_event(&mut self, event: crate::game_logic::AudioEventRequest) {
        if let Some(event) =
            crate::game_logic::audio_dispatch_impl::admit_audio_request(event, None, &mut |_, _| {
                false
            })
        {
            self.queue_admitted_event(event);
        }
    }

    #[cfg(test)]
    pub(super) fn drain_events(&mut self) -> Vec<crate::game_logic::AudioEventRequest> {
        self.queued_events
            .drain(..)
            .map(|event| event.into_request())
            .collect()
    }

    /// C++ removeAudioEvent(handle)/removePlayingAudio(name), bound to this
    /// receiver's actual device and original accepted receipts only.
    pub(super) fn stop_leftover_looping_audio(&mut self, object_id: Option<u32>, event_name: &str) {
        self.stop_looping_audio(object_id, event_name, true);
    }

    /// `allow_name_fallback` preserves the generic by-name stop for legacy
    /// callers; exact-object loop stops disable it so an untracked object never
    /// cancels a same-name receipt belonging to another object.
    fn stop_looping_audio(
        &mut self,
        object_id: Option<u32>,
        event_name: &str,
        allow_name_fallback: bool,
    ) {
        let lookup = if event_name == "WeaponFireLoopStop" {
            "WeaponFireLoop"
        } else {
            event_name
        };
        let token = matches!(event_name, "WeaponFireLoopStop" | "AfterburnerStop");
        let mut handles = Vec::new();
        let fallback_by_name = if let Some(id) = object_id {
            if let Some(entries) = self.looping_object_audio.get_mut(&id) {
                entries.retain(|(name, handle)| {
                    if name == lookup {
                        if (1000..0xFFFF_FFF0).contains(handle) {
                            handles.push(*handle);
                        }
                        false
                    } else {
                        true
                    }
                });
                if entries.is_empty() {
                    self.looping_object_audio.remove(&id);
                }
                false
            } else {
                !token
            }
        } else {
            !token
        };
        if let Some(device) = self.common_audio_device.as_ref() {
            let mut device = lock_or_recover(device);
            for handle in handles {
                if self.common_audio_handles.contains(&handle) {
                    device.remove_audio_event(handle);
                }
            }
            if allow_name_fallback && fallback_by_name {
                device.remove_owned_playing_audio(lookup, &self.common_audio_handles);
            }
        }
    }

    pub(crate) fn update_receiving_audio(
        &mut self,
        timing: Option<&FrameTiming>,
        random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<()> {
        self.drain_and_dispatch_queued_audio(random);
        if let Some(manager) = &mut self.audio_manager {
            if let Some(timing) = timing {
                manager.update_with_time(timing.delta_seconds(), timing.total_seconds());
            } else {
                manager.update();
            }
        }
        Ok(())
    }

    pub(super) fn track_looping_object_audio(&mut self, object_id: u32, event_name: String, handle: u32) {
        self.looping_object_audio
            .entry(object_id)
            .or_default()
            .push((event_name, handle));
    }

    /// Move gameplay and presentation events through the one live audio queue.
    ///
    /// Both the fixed-delta and frame-timing subsystem updates must execute
    /// this exact ordering.  The normal executable path uses
    /// `update_with_timing`, so leaving the drain only in `update` made real
    /// build/train/gather/combat/UI events accumulate without ever reaching
    /// the SoundEffectsTable/backend.
    pub(super) fn drain_and_dispatch_queued_audio(
        &mut self,
        random: &mut game_engine::common::random_value::RandomState,
    ) {
        // World/player/shroud decisions were made on the receiving operation.
        // Delivery must not re-query another live world's runtime state.
        // Apply high-level toggles/events that don't require archive lookups yet.
        // Presentation FireSound loop stop is stop-only (no replay).
        let admitted = std::mem::take(&mut self.queued_events);
        let now = std::time::Instant::now();
        // Reserve space before the first sound in the batch, even when the
        // announcement was enqueued last. Keep dispatch and RNG order intact.
        if self.battle_mix.mode != 0 && self._sounds_on && !admitted.is_empty()
            && let Some(device) = &self.common_audio_device
        {
            let manager = lock_or_recover(device);
            let listener = manager.get_listener_position();
            self.battle_mix.set_listener(*listener);
            self.battle_mix.sliders = manager.miles_volume_sliders();
            let mut strongest = 0.0_f32;
            for event in &admitted {
                let Some(info) = manager.find_audio_event_info(&event.event_type) else { continue };
                if BattleMix::cinematic_impact(event, &info) {
                    strongest = strongest.max(self.battle_mix.audibility(event, &info));
                } else if BattleMix::callout(event, &info)
                    && self.battle_mix.audibility(event, &info) > 0.
                {
                    self.battle_mix.last_callout = Some(now);
                }
            }
            if strongest > 0. && 1. - 0.35 * strongest < self.battle_mix.impact_gain(now) {
                self.battle_mix.last_impact = Some((now, strongest));
            }
        }
        for admitted in admitted {
            let path = admitted.acoustic_path;
            let (event, locality, object) = admitted.into_parts();
            if event.stop {
                self.stop_looping_audio(
                    event.object_id.map(|id| id.0),
                    event.event_type.as_str(),
                    !event.object_loop_stop_only,
                );
                continue;
            }
            match event.event_type.as_str() {
                "MusicDisable" => self.update_music_mute(|_| true),
                "MusicEnable" => self.update_music_mute(|_| false),
                "WeaponFireLoopStop" | "AfterburnerStop" => {
                    if let Some(id) = event.object_id {
                        self.stop_leftover_looping_audio(Some(id.0), event.event_type.as_str());
                        self.looping_object_audio.remove(&id.0);
                        log::trace!("presentation loop stop residual object={}", id.0);
                    }
                }
                _ => {
                    if !self._sounds_on {
                        continue;
                    }
                    let position = event.position.map(|p| (p.x, p.y, p.z));
                    // Native Common admission owns category gain and falloff. The
                    // separate asset fallback below retains its own observation.
                    let volume_scale = event.volume.unwrap_or(1.0);
                    // C++ MilesAudioManager::playSample3D — keep pose + object_id
                    // on TheAudio so Common SpatialSink follows the unit.
                    // Leftover addAudioEvent already applied mute / not-for-local.
                    // C++ has no second backend — do not replay on rodio.
                    if self.common_audio_device.is_some() {
                        let variation_key = event.variation_memory_key.clone();
                        let variation_seed = variation_key.as_ref().map(|key| {
                            self.voice_variation_indexes.get(key).copied().unwrap_or(-1)
                        });
                        let outcome = self.common_audio_device.as_ref().map(|manager| {
                            let mut manager = lock_or_recover(manager);
                            let mut volume = event.volume;
                            let mut cutoff = None;
                            let mut delay_ms = 0.;
                            if (self.battle_mix.mode != 0 || path.is_some())
                                && let Some(info) = manager.find_audio_event_info(&event.event_type)
                            {
                                use game_engine::common::audio::audio_event_rts::{
                                    AC_LOOP, AudioType, ST_WORLD,
                                };
                                if self.battle_mix.mode != 0 {
                                    volume = self.battle_mix.volume(now, &event, &info);
                                    cutoff = self.battle_mix.impact_cutoff_hz(&event, &info);
                                }
                                if let Some(path) = path
                                    && info.sound_type == AudioType::SoundEffect
                                    && info.type_field & (ST_WORLD | BattleMix::VOICE) == ST_WORLD
                                    && info.control & AC_LOOP == 0
                                {
                                    delay_ms = path.delay_ms;
                                    if path.transmission < 0.99 {
                                        let level = volume.filter(|v| *v != -1.).unwrap_or(info.volume);
                                        volume = Some(level * (0.32 + 0.68 * path.transmission));
                                        cutoff = Some(
                                            cutoff.unwrap_or(20000.).min(900. + 8500. * path.transmission),
                                        );
                                    }
                                }
                            }
                            crate::assets::audio::play_admitted_sound_at(
                                &mut manager,
                                &self.audio_instance,
                                event.event_type.as_str(),
                                position,
                                object.as_ref(),
                                event.player_index,
                                volume,
                                cutoff,
                                delay_ms,
                                &locality,
                                event
                                    .script_audio_policy
                                    .as_ref()
                                    .expect("native semantic audio captured its receiving policy"),
                                &mut ReceivingAudioSelection { audio: random },
                                variation_seed,
                            )
                        });
                        if let Some((handle, written_index)) = outcome {
                            // C++ CommandXlat.cpp:687-688 writes the played
                            // variation index back onto the template-owned
                            // event so the next play avoids an immediate repeat.
                            if let Some(key) = variation_key {
                                self.voice_variation_indexes.insert(key, written_index);
                            }
                            if let Some(handle) = handle {
                                self.common_audio_handles.push(handle);
                                if event.is_looping {
                                    if let Some(id) = event.object_id {
                                        self.track_looping_object_audio(
                                            id.0,
                                            event.event_type.clone(),
                                            handle,
                                        );
                                    }
                                }
                            } else if event.is_looping {
                                if let Some(id) = event.object_id {
                                    self.track_looping_object_audio(
                                        id.0,
                                        event.event_type.clone(),
                                        0,
                                    );
                                }
                            }
                        }
                        continue;
                    }
                    if event.is_looping {
                        if let Some(id) = event.object_id {
                            self.track_looping_object_audio(id.0, event.event_type.clone(), 0);
                        }
                    }
                    let Some(table) = self.sound_effects_table.as_ref() else {
                        continue;
                    };

                    let Some(sound_path) =
                        table.resolve_sound_path(event.event_type.as_str(), random)
                    else {
                        continue;
                    };

                    if let Some(assets) = crate::assets::manager::get_asset_manager()
                        && let Ok(mut assets) = assets.lock()
                    {
                        let _ = assets.play_sound_effect_scaled_sync(&sound_path, volume_scale);
                    }
                }
            }
        }
    }

    /// C++ parity: after returning from iconic/minimized mode, pulse audio volume to wake backend.
    pub fn wake_after_iconic_return(&mut self) {
        let Some(audio_manager) = self.audio_manager.as_mut() else {
            return;
        };

        let current_master = audio_manager.get_master_volume();
        audio_manager.set_master_volume(current_master);
        debug!("Audio wake pulse applied after iconic/minimized return");
    }

    pub fn apply_startup_channel_flags(
        &mut self,
        audio_on: bool,
        music_on: bool,
        sounds_on: bool,
        sounds_3d_on: bool,
        speech_on: bool,
    ) {
        self.music_allowed = audio_on && music_on;
        self._sounds_on = audio_on && sounds_on;
        self._speech_on = audio_on && speech_on;

        let Some(audio_manager) = self.audio_manager.as_mut() else {
            return;
        };

        // C++ parity: apply per-affect startup channel toggles after init.
        audio_manager.set_on(self.music_allowed, crate::assets::AudioAffect::Music);
        audio_manager.set_on(audio_on && sounds_on, crate::assets::AudioAffect::Sound);
        audio_manager.set_on(
            audio_on && sounds_3d_on,
            crate::assets::AudioAffect::Sound3D,
        );
        audio_manager.set_on(self._speech_on, crate::assets::AudioAffect::Speech);
    }

    /// Admit a sound-effects table produced before AudioManager's ordered
    /// sequence position. Table production is pure IO/parse into an owned
    /// value; all subsystem mutation stays here on the initializing thread.
    pub(super) fn init_with_sound_effects_table(
        &mut self,
        sound_effects_table: Option<crate::assets::SoundEffectsTable>,
    ) -> Result<()> {
        self.sound_effects_table = sound_effects_table;
        if let Some(table) = self.sound_effects_table.as_ref() {
            if table.is_empty() {
                self.sound_effects_table = None;
            }
        }

        // Runtime producers lend/queue this receiving audio owner explicitly.
        // Common's standalone custom dispatcher never targets a native app.
        match crate::assets::audio::AudioManager::new() {
            Ok(audio_manager) => {
                self.audio_manager = Some(audio_manager);
                info!("AudioManager subsystem initialized successfully");
                Ok(())
            }
            Err(e) => {
                warn!(
                    "Failed to initialize audio: {}. Game will continue without audio.",
                    e
                );
                // Don't fail initialization if audio fails - matches C++ behavior
                Ok(())
            }
        }
    }
}

impl SubsystemInterface for AudioManagerSubsystem {
    fn name(&self) -> &'static str {
        "AudioManager"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing AudioManager subsystem");
        let sound_effects_table = crate::assets::SoundEffectsTable::load_default();
        self.init_with_sound_effects_table(sound_effects_table)
    }

    fn reset(&mut self) -> Result<()> {
        info!("Resetting AudioManager subsystem");
        // Stop host rodio leftovers; keep the audio system active.
        if let Some(audio_manager) = &mut self.audio_manager {
            audio_manager.stop_all_sounds();
        }
        self.queued_events.clear();
        self.battle_mix = BattleMix { mode: self.battle_mix.mode, ..Default::default() };
        self.looping_object_audio.clear();
        // Miles reset covers Main, menu, direct and Drawable output grouped
        // under this engine's instance on the application mixer.
        if let Some(device) = &self.common_audio_device {
            device
                .lock()
                .map_err(|_| anyhow!("receiving native audio device poisoned during reset"))?
                .retire_audio_instance(&self.audio_instance);
        }
        self.common_audio_handles.clear();
        Ok(())
    }

    fn update(&mut self, _dt: f32) -> Result<()> {
        anyhow::bail!("AudioManager update requires the receiving session audio stream")
    }

    fn update_with_timing(&mut self, _timing: &FrameTiming) -> Result<()> {
        anyhow::bail!("AudioManager update requires the receiving session audio stream")
    }

    fn shutdown(&mut self) -> Result<()> {
        info!("Shutting down AudioManager subsystem");
        self.retire_common_audio_receipts();
        self.audio_manager = None;
        Ok(())
    }
}

impl Drop for AudioManagerSubsystem {
    fn drop(&mut self) {
        self.retire_common_audio_receipts();
    }
}
