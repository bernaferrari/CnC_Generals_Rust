//! Live-host playback for SoundMoveStart/Loop and SoundAmbient.
#![allow(unused_imports, non_snake_case)]
use super::super::*;
use crate::game_logic::host_move_ambient_audio::{
    TemplateMoveAmbientSlot, move_uses_damaged, resolve_ambient_event, resolve_for_object,
};

/// Existing Main policy for failed permanent-loop restart attempts. C++
/// `Drawable::update` retries every update; the Rust backoff is retained here
/// as parity debt. AudioSettings supplies its configured interval.
const DEFAULT_DRAWABLE_AMBIENT_RETRY_FRAMES: u32 = 30;

impl GameLogic {
    #[cfg(feature = "game_client")]
    fn apply_native_drawable_ambient(
        &self,
        id: ObjectId,
        change: game_client::drawable::drawable::NativeAmbientChange<'_>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> Result<bool, String> {
        let (Some(view), Some(object)) = (effects.view.as_deref_mut(), self.host_object(id)) else {
            return Ok(false);
        };
        let player = object.owner_player_id.map(|player| player as i32).unwrap_or(-1);
        view.apply_drawable_ambient(
            &self.live_draw_playback_identity(object),
            change,
            self.is_loading_map() || self.is_loading_saved_snapshot(),
            &self.receiving_audio_locality_for_player(player),
            self.queued_audio_events.policy(),
        )
    }

    pub(in crate::game_logic) fn stop_native_drawable_ambient_playback(
        &self,
        id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        #[cfg(feature = "game_client")]
        self.apply_native_drawable_ambient(
            id,
            game_client::drawable::drawable::NativeAmbientChange::StopPlayback,
            effects,
        )
        .map_err(generals_sim::GameLogicError::Configuration)?;
        #[cfg(not(feature = "game_client"))]
        let _ = (id, effects);
        Ok(())
    }

    /// JetAIUpdate.cpp:1979-2008, before the base AI update. Commit the
    /// engine edge only when the aircraft has a receiving Drawable.
    #[cfg(feature = "game_client")]
    pub(in crate::game_logic) fn sync_jet_engine_ambient(
        &mut self,
        id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if effects.view.is_none() {
            return Ok(());
        }
        let Some(jet) = self.host_object(id) else {
            return Ok(());
        };
        if !jet.is_alive()
            || jet.is_kind_of(KindOf::ProducedAtHelipad)
            || !jet
                .thing()
                .template
                .draw.receiving_client_template
                .as_ref()
                .is_some_and(|template| template.receiving_ai_is_jet())
        {
            return Ok(());
        }
        let enabled = jet.aircraft.jet_ai.takeoff_in_progress
            || jet.aircraft.jet_ai.landing_in_progress
            || jet.is_significantly_above_terrain()
            || jet.host_ai_is_moving()
            || jet.motion.navigation.waiting_for_path;
        let engines_running = !jet.aircraft.jet_ai.engines_stopped;
        if enabled != engines_running
            && self
                .apply_native_drawable_ambient(
                    id,
                    game_client::drawable::drawable::NativeAmbientChange::GameplayEnabled(enabled),
                    effects,
                )
                .map_err(generals_sim::GameLogicError::Configuration)?
        {
            if let Some(jet) = self.objects.get_mut(&id) {
                jet.aircraft.jet_ai.engines_stopped = !enabled;
            }
        }
        Ok(())
    }

    pub(in crate::game_logic) fn apply_map_drawable_ambient(
        &mut self,
        id: ObjectId,
        dict: &game_engine::common::dict::Dict,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> Result<(), String> {
        use game_engine::common::audio::map_ambient::{MapAmbientProperties, MapAmbientSelection};

        let properties = MapAmbientProperties::from_dict(dict);
        #[cfg(feature = "game_client")]
        if self.apply_native_drawable_ambient(
            id,
            game_client::drawable::drawable::NativeAmbientChange::Map(&properties),
            effects,
        )? {
            return Ok(());
        }
        #[cfg(not(feature = "game_client"))]
        let _ = effects;

        // Detached logical objects have no receiving Drawable or sound catalog.
        let enabled = match properties.selection {
            MapAmbientSelection::Silence => Some(false),
            _ => properties.enabled,
        };
        if let Some(enabled) = enabled {
            if let Some(object) = self.objects.get_mut(&id) {
                object.display.sounds.ambient_sound_enabled_from_script = enabled;
            }
            if !enabled {
                self.stop_ambient_sound(id);
            }
        }
        Ok(())
    }

    /// C++ `Drawable::update` (`Drawable.cpp:1290-1314`): permanent (loop-forever)
    /// SoundAmbient is re-added when Miles / leftover TheAudio culls it out of range.
    #[cfg(test)]
    pub(crate) fn retry_dropped_ambient_sounds(&mut self) {
        let Some(manager) = game_engine::common::audio::game_audio::get_global_audio_manager()
        else {
            return;
        };
        // Capture the existing application service once. The borrowed kernel
        // performs only local reads, pacing updates, and Vec queue insertion;
        // no callback or playback dispatch occurs while this guard is held.
        let guard = manager.lock().ok();
        self.retry_dropped_ambient_sounds_with_audio(guard.as_deref());
    }

    /// Compatibility adapter for tests and detached callers. Native frame
    /// dispatch uses the receiving-service path below; this method alone may
    /// apply the legacy no-mixer fallback after a poisoned lookup.
    #[cfg(test)]
    fn retry_dropped_ambient_sounds_with_audio(
        &mut self,
        audio: Option<&game_engine::common::audio::AudioManager>,
    ) {
        let retry_frames = audio
            .map(|audio| audio.get_audio_settings().drawable_ambient_frames)
            .filter(|frames| *frames > 0)
            .unwrap_or(DEFAULT_DRAWABLE_AMBIENT_RETRY_FRAMES);
        self.retry_dropped_ambient_sounds_using(retry_frames, |id, name| {
            let is_playing =
                audio.is_some_and(|audio| audio.is_named_event_playing_for_object(id.0, name));
            let is_permanent = (!is_playing).then(|| {
                audio
                    .and_then(|audio| audio.find_audio_event_info(name))
                    .map(|info| info.is_permanent_sound())
                    .unwrap_or(true)
            });
            Some(super::super::AmbientAudioRetryObservation {
                is_playing,
                is_permanent,
            })
        });
    }

    /// Live engine audio phase: observe only records admitted by the receiving
    /// NativeAudioEffects receipt set. The logic queue remains the producer;
    /// this callback only changes the same synchronous retry decision.
    pub(crate) fn retry_dropped_ambient_sounds_with_receiving_audio(
        &mut self,
        audio: Option<&mut dyn super::super::NativeAudioEffects>,
    ) {
        let Some(audio) = audio else {
            // No receiving service means no trustworthy playback observation;
            // do not reinterpret every permanent loop as culled.
            return;
        };
        let mut audio = audio;
        let Some(observed_retry_frames) = audio.ambient_retry_frames() else {
            return;
        };
        let retry_frames = if observed_retry_frames > 0 {
            observed_retry_frames
        } else {
            DEFAULT_DRAWABLE_AMBIENT_RETRY_FRAMES
        };
        self.retry_dropped_ambient_sounds_using(retry_frames, |id, name| {
            audio.ambient_retry_observation(id.0, name)
        });
    }

    fn retry_dropped_ambient_sounds_using(
        &mut self,
        retry_frames: u32,
        mut observe: impl FnMut(ObjectId, &str) -> Option<super::super::AmbientAudioRetryObservation>,
    ) {
        let candidates: Vec<(ObjectId, String, glam::Vec3)> = self
            .objects
            .registered()
            .filter(|(_, unit)| unit.display.sounds.ambient_sound_enabled_from_script)
            .filter_map(|(id, unit)| {
                let name = unit.display.sounds.ambient_audio.as_ref()?;
                if name.is_empty() {
                    return None;
                }
                Some((*id, name.clone(), unit.get_position()))
            })
            .collect();
        // Only this owner's live ambient candidates retain retry deadlines.
        self.ambient_sound_retries
            .retain_objects(|id| candidates.iter().any(|(candidate, _, _)| *candidate == id));
        let now = self.timing.frame;
        for (id, name, pos) in candidates {
            if self.queued_audio_events.iter().any(|event| {
                event.object_id == Some(id)
                    && event.event_type == name
                    && event.is_looping
                    && !event.stop
            }) {
                continue;
            }
            let Some(observation) = observe(id, &name) else {
                continue;
            };
            let should_restart = self.ambient_sound_retries.should_restart(
                id,
                &name,
                now,
                retry_frames,
                || observation.is_playing,
                || observation.is_permanent.unwrap_or(true),
            );
            if should_restart {
                self.queue_audio_event(
                    AudioEventRequest::new(&name)
                        .with_object(id)
                        .with_position(pos)
                        .with_priority(80)
                        .looping(),
                );
            }
        }
    }

    /// C++ `AIInternalMoveToState::startMoveSound`.
    pub(crate) fn start_move_sound(&mut self, id: ObjectId) {
        let Some(unit) = self.objects.get(&id) else {
            return;
        };
        if !unit.is_alive() {
            return;
        }
        let use_damaged = move_uses_damaged(unit.active_body_ledger.body_damage_state);
        let start_slot = if use_damaged {
            TemplateMoveAmbientSlot::SoundMoveStartDamaged
        } else {
            TemplateMoveAmbientSlot::SoundMoveStart
        };
        let loop_slot = if use_damaged {
            TemplateMoveAmbientSlot::SoundMoveLoopDamaged
        } else {
            TemplateMoveAmbientSlot::SoundMoveLoop
        };
        let start_name = resolve_for_object(&unit.thing().template, start_slot);
        let loop_name = resolve_for_object(&unit.thing().template, loop_slot);
        let pos = unit.get_position();
        if let Some(name) = start_name {
            self.stop_move_loop_sound(id);
            self.queue_audio_event(
                AudioEventRequest::new(&name)
                    .with_object(id)
                    .with_position(pos)
                    .with_priority(140),
            );
            return;
        }
        let Some(name) = loop_name else {
            self.stop_move_loop_sound(id);
            return;
        };
        if self
            .objects
            .get(&id)
            .and_then(|unit| unit.display.sounds.move_loop_audio.as_deref())
            == Some(name.as_str())
        {
            return;
        }
        self.stop_move_loop_sound(id);
        if let Some(unit) = self.objects.get_mut(&id) {
            unit.display.sounds.move_loop_audio = Some(name.clone());
        }
        self.queue_audio_event(
            AudioEventRequest::new(&name)
                .with_object(id)
                .with_position(pos)
                .with_priority(120)
                .looping(),
        );
    }

    pub(crate) fn stop_move_loop_sound(&mut self, id: ObjectId) {
        let Some(unit) = self.objects.get_mut(&id) else {
            return;
        };
        crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events).stop_loop(unit);
    }

    /// C++ `Drawable::startAmbientSound` (enabled, current body state).
    pub(crate) fn start_ambient_sound(&mut self, id: ObjectId) {
        let Some(unit) = self.objects.get(&id) else {
            return;
        };
        // C++ startAmbientSound returns if !m_ambientSoundEnabledFromScript.
        if !unit.display.sounds.ambient_sound_enabled_from_script {
            return;
        }
        let state = unit.active_body_ledger.body_damage_state;
        let name = resolve_ambient_event(&unit.thing().template, state);
        let pos = unit.get_position();
        let current = unit.display.sounds.ambient_audio.clone();
        if current.as_deref() == name.as_deref() {
            return;
        }
        if let Some(old) = current {
            self.queue_audio_event(
                AudioEventRequest::new(&old)
                    .with_object(id)
                    .with_position(pos)
                    .stopping(),
            );
        }
        let Some(name) = name else {
            if let Some(unit) = self.objects.get_mut(&id) {
                unit.display.sounds.ambient_audio = None;
            }
            return;
        };
        if let Some(unit) = self.objects.get_mut(&id) {
            unit.display.sounds.ambient_audio = Some(name.clone());
        }
        self.queue_audio_event(
            AudioEventRequest::new(&name)
                .with_object(id)
                .with_position(pos)
                .with_priority(80)
                .looping(),
        );
    }

    pub(crate) fn stop_ambient_sound(&mut self, id: ObjectId) {
        let Some(unit) = self.objects.get_mut(&id) else {
            return;
        };
        let Some(name) = unit.display.sounds.ambient_audio.take() else {
            return;
        };
        let pos = unit.get_position();
        self.queue_audio_event(
            AudioEventRequest::new(&name)
                .with_object(id)
                .with_position(pos)
                .stopping(),
        );
    }

    #[cfg(test)]
    /// C++ `ScriptActions::doSoundPlayFromNamed` — one TheAudio add, no second enqueue.
    pub fn play_sound_from_named(&mut self, sound: &str, unit_name: &str) -> bool {
        if sound.is_empty() || unit_name.is_empty() {
            return false;
        }
        let Some(id) = self
            .host_object_id_by_script_name(unit_name)
            .or_else(|| self.host_named_unit_id(unit_name))
            .or_else(|| self.find_object_id_by_name(unit_name))
        else {
            return false;
        };
        {
            let audio = gamelogic::helpers::TheAudio::of(&self.services.world_services);
            let mut event = game_engine::common::audio::AudioEventRts::with_event_name(sound);
            event.set_object_id(id.0);
            event.set_is_logical_audio(true);
            let _ = audio.add_audio_event(&event);
        }
        true
    }

    #[cfg(test)]
    /// C++ `Drawable::enableAmbientSoundFromScript`.
    pub fn enable_object_sound_from_script(&mut self, unit_name: &str, enable: bool) -> bool {
        let Some(id) = self
            .host_object_id_by_script_name(unit_name)
            .or_else(|| self.host_named_unit_id(unit_name))
            .or_else(|| self.find_object_id_by_name(unit_name))
        else {
            return false;
        };
        self.enable_owned_object_sound(id, enable)
    }

    pub(crate) fn enable_owned_object_sound(&mut self, id: ObjectId, enable: bool) -> bool {
        if !self.objects.contains_key(&id) {
            return false;
        }
        if let Some(unit) = self.objects.get_mut(&id) {
            unit.display.sounds.ambient_sound_enabled_from_script = enable;
        }
        if enable {
            // C++ skips the already-enabled check so one-shots retrigger.
            self.stop_ambient_sound(id);
            self.start_ambient_sound(id);
        } else {
            self.stop_ambient_sound(id);
        }
        true
    }

    pub(in crate::game_logic) fn enable_owned_object_sound_with_effects(
        &mut self,
        id: ObjectId,
        enable: bool,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> Result<(), String> {
        #[cfg(feature = "game_client")]
        if self.apply_native_drawable_ambient(
            id,
            game_client::drawable::drawable::NativeAmbientChange::ScriptEnabled(enable),
            effects,
        )? {
            return Ok(());
        }
        #[cfg(not(feature = "game_client"))]
        let _ = effects;
        self.enable_owned_object_sound(id, enable);
        Ok(())
    }

}

#[cfg(test)]
mod tests {
    use generals_sim::object::BodyDamageType;
    use crate::game_logic::{GameLogic, KindOf, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    fn tank_logic() -> (GameLogic, ObjectId) {
        let mut logic = GameLogic::new();
        let mut tmpl = ThingTemplate::new("AmericaTankCrusader");
        tmpl.add_kind_of(KindOf::Vehicle);
        tmpl.add_kind_of(KindOf::Selectable);
        tmpl.audio.sound_move_start = Some("CrusaderMoveStart".into());
        tmpl.audio.sound_move_loop = Some("CrusaderMoveLoop".into());
        tmpl.audio.sound_ambient = Some("CrusaderAmbientLoop".into());
        tmpl.audio.sound_ambient_damaged = Some("CrusaderAmbientDamaged".into());
        logic
            .definitions.templates
            .insert("AmericaTankCrusader".to_string(), tmpl);
        let id = logic
            .create_object("AmericaTankCrusader", Team::USA, Vec3::ZERO)
            .expect("tank");
        assert!(logic.enable_owned_object_sound(id, true));
        logic.queued_audio_events.clear();
        (logic, id)
    }

    #[test]
    fn move_start_plays_template_sound_not_invented_name() {
        let (mut logic, id) = tank_logic();
        assert!(logic.unit_command_move_free(
            id,
            Vec3::new(80.0, 0.0, 0.0),
            Vec3::new(80.0, 0.0, 0.0)
        ));
        assert!(
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == "CrusaderMoveStart" && e.object_id == Some(id) && !e.is_looping
            }),
            "SoundMoveStart must queue on march: {:?}",
            logic.queued_audio_events
        );
        assert!(
            logic.queued_audio_events.iter().all(|e| {
                e.event_type != "AmericaTankCrusaderMoveStart" && e.event_type != "UnitMove"
            }),
            "must not invent concatenated move SFX"
        );
    }

    #[test]
    fn move_loop_starts_when_start_is_empty_and_stops_on_idle() {
        let mut logic = GameLogic::new();
        let mut tmpl = ThingTemplate::new("GLAVehicleTechnical");
        tmpl.add_kind_of(KindOf::Vehicle);
        tmpl.audio.sound_move_loop = Some("TechnicalMoveLoop".into());
        logic
            .definitions.templates
            .insert("GLAVehicleTechnical".to_string(), tmpl);
        let id = logic
            .create_object("GLAVehicleTechnical", Team::GLA, Vec3::ZERO)
            .expect("tech");
        logic.queued_audio_events.clear();
        assert!(logic.unit_command_move_free(
            id,
            Vec3::new(40.0, 0.0, 0.0),
            Vec3::new(40.0, 0.0, 0.0)
        ));
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| { e.event_type == "TechnicalMoveLoop" && e.is_looping && !e.stop }),
            "empty SoundMoveStart falls through to SoundMoveLoop: {:?}",
            logic.queued_audio_events
        );
        assert_eq!(
            logic
                .objects
                .get(&id)
                .and_then(|o| o.display.sounds.move_loop_audio.as_deref()),
            Some("TechnicalMoveLoop")
        );
        {
            let unit = logic.objects.get_mut(&id).expect("actual playing unit");
            unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut logic.queued_audio_events,
            ));
        }
        assert_eq!(
            logic
                .queued_audio_events
                .iter()
                .filter(|event| event.event_type == "TechnicalMoveLoop" && event.stop)
                .count(),
            1,
            "onExit admits exactly one stop directly to its receiving owner"
        );
        logic.retry_dropped_ambient_sounds();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "TechnicalMoveLoop" && e.stop),
            "onExit removes the move loop: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn headless_birth_is_inactive_then_receiving_script_activation_starts_ambient() {
        let mut logic = GameLogic::new();
        let mut tmpl = ThingTemplate::new("AmericaWarFactory");
        tmpl.add_kind_of(KindOf::Structure);
        tmpl.audio.sound_ambient = Some("WarFactoryAmbientLoop".into());
        logic
            .definitions.templates
            .insert("AmericaWarFactory".to_string(), tmpl);
        let id = logic
            .create_object("AmericaWarFactory", Team::USA, Vec3::new(10.0, 0.0, 10.0))
            .expect("factory");
        assert!(
            logic.host_object(id).unwrap().display.sounds.ambient_audio.is_none(),
            "headless birth does not duplicate native constructor audio"
        );
        assert!(logic.enable_owned_object_sound(id, true));
        assert!(
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == "WarFactoryAmbientLoop"
                    && e.object_id == Some(id)
                    && e.is_looping
                    && !e.stop
            }),
            "explicit receiving script activation must start SoundAmbient: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn receiving_script_activation_after_body_damage_selects_damaged_ambient() {
        let (mut logic, id) = tank_logic();
        logic.queued_audio_events.clear();
        let damage = logic.host_object(id).unwrap().active_body_ledger.health.maximum * 0.5;
        logic
            .apply_owned_damage(
                id,
                damage,
                None,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .unwrap();
        assert_eq!(
            logic.host_object(id).unwrap().active_body_ledger.body_damage_state,
            BodyDamageType::Damaged
        );
        logic.start_ambient_sound(id);
        logic.retry_dropped_ambient_sounds();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| { e.event_type == "CrusaderAmbientDamaged" && e.is_looping && !e.stop }),
            "Damaged body must start SoundAmbientDamaged: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn sound_play_named_hits_the_audio_once() {
        let mut logic = GameLogic::new();
        let mut tmpl = ThingTemplate::new("AmericaInfantryRanger");
        tmpl.add_kind_of(KindOf::Infantry);
        logic
            .definitions.templates
            .insert("AmericaInfantryRanger".to_string(), tmpl);
        let id = logic
            .create_object(
                "AmericaInfantryRanger",
                Team::USA,
                Vec3::new(20.0, 0.0, 30.0),
            )
            .expect("ranger");
        if let Some(obj) = logic.objects.get_mut(&id) {
            obj.identity.name = "NamedScout".into();
        }
        logic.queued_audio_events.clear();
        assert!(logic.play_sound_from_named("UnitCheer", "NamedScout"));
        assert!(
            logic.queued_audio_events.is_empty(),
            "C++ doSoundPlayFromNamed is one TheAudio add, no presentation queue: {:?}",
            logic.queued_audio_events
        );
        assert!(!logic.play_sound_from_named("UnitCheer", "MissingUnit"));
    }

    #[test]
    fn enable_disable_object_sound_from_script() {
        let mut logic = GameLogic::new();
        let mut tmpl = ThingTemplate::new("AmericaWarFactory");
        tmpl.add_kind_of(KindOf::Structure);
        tmpl.audio.sound_ambient = Some("WarFactoryAmbientLoop".into());
        logic
            .definitions.templates
            .insert("AmericaWarFactory".to_string(), tmpl);
        let id = logic
            .create_object("AmericaWarFactory", Team::USA, Vec3::new(10.0, 0.0, 10.0))
            .expect("factory");
        assert!(
            logic.host_object(id).unwrap().display.sounds.ambient_audio.is_none(),
            "headless birth does not duplicate native constructor audio"
        );
        assert!(logic.enable_owned_object_sound(id, true));
        if let Some(obj) = logic.objects.get_mut(&id) {
            obj.identity.name = "NamedFactory".into();
        }
        assert_eq!(
            logic
                .objects
                .get(&id)
                .and_then(|o| o.display.sounds.ambient_audio.as_deref()),
            Some("WarFactoryAmbientLoop")
        );
        logic.queued_audio_events.clear();
        assert!(logic.enable_object_sound_from_script("NamedFactory", false));
        assert!(
            !logic
                .objects
                .get(&id)
                .expect("factory")
                .display.sounds.ambient_sound_enabled_from_script
        );
        assert!(
            logic
                .objects
                .get(&id)
                .and_then(|o| o.display.sounds.ambient_audio.as_deref())
                .is_none()
        );
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == "WarFactoryAmbientLoop" && e.stop),
            "DISABLE_OBJECT_SOUND must stop ambient: {:?}",
            logic.queued_audio_events
        );

        logic.queued_audio_events.clear();
        let damage = logic.host_object(id).unwrap().active_body_ledger.health.maximum * 0.5;
        logic
            .apply_owned_damage(
                id,
                damage,
                None,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .unwrap();
        assert_eq!(
            logic.host_object(id).unwrap().active_body_ledger.body_damage_state,
            BodyDamageType::Damaged
        );
        logic.retry_dropped_ambient_sounds();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .all(|e| !e.is_looping || e.stop),
            "disabled-from-script ambient must not restart on body damage: {:?}",
            logic.queued_audio_events
        );

        logic.queued_audio_events.clear();
        assert!(logic.enable_object_sound_from_script("NamedFactory", true));
        assert!(
            logic
                .objects
                .get(&id)
                .expect("factory")
                .display.sounds.ambient_sound_enabled_from_script
        );
        assert!(
            logic
                .queued_audio_events
                .iter()
                .any(|e| { e.event_type == "WarFactoryAmbientLoop" && e.is_looping && !e.stop }),
            "ENABLE_OBJECT_SOUND must restart ambient: {:?}",
            logic.queued_audio_events
        );
    }

    fn register_ambient_event(name: &str, permanent: bool) {
        let manager = game_engine::common::audio::game_audio::initialize_global_audio_manager();
        if let Ok(mut guard) = manager.lock() {
            guard.register_audio_event_info(game_engine::common::audio::AudioEventInfo {
                sound_type: game_engine::common::audio::AudioType::SoundEffect,
                control: if permanent {
                    game_engine::common::audio::AC_LOOP
                } else {
                    0
                },
                audio_name: name.to_string(),
                volume: 0.8,
                sounds_morning: Vec::new(),
                sounds: Vec::new(),
                sounds_night: Vec::new(),
                sounds_evening: Vec::new(),
                attack_sounds: Vec::new(),
                decay_sounds: Vec::new(),
                pitch_shift_min: 1.0,
                pitch_shift_max: 1.0,
                volume_shift: 0.0,
                min_volume: 0.0,
                limit: 0,
                loop_count: if permanent { 0 } else { 1 },
                delay_min: 0.0,
                delay_max: 0.0,
                filename: String::new(),
                sound_type_field: game_engine::common::audio::AudioType::SoundEffect,
                type_field: 0,
                priority: game_engine::common::audio::AudioPriority::Normal,
                min_distance: 25.0,
                max_distance: 1000.0,
                ..Default::default()
            });
        }
    }

    #[test]
    fn permanent_ambient_restarts_after_the_audio_cull() {
        // C++ Drawable::update restarts loop-forever SoundAmbient when
        // Miles processPlayingList drops the out-of-range 3D loop.
        register_ambient_event("WarFactoryAmbientLoop", true);
        let mut logic = GameLogic::new();
        let mut tmpl = ThingTemplate::new("AmericaWarFactory");
        tmpl.add_kind_of(KindOf::Structure);
        tmpl.audio.sound_ambient = Some("WarFactoryAmbientLoop".into());
        logic
            .definitions.templates
            .insert("AmericaWarFactory".to_string(), tmpl);
        let id = logic
            .create_object("AmericaWarFactory", Team::USA, Vec3::new(10.0, 0.0, 10.0))
            .expect("factory");
        assert!(
            logic.host_object(id).unwrap().display.sounds.ambient_audio.is_none(),
            "headless birth does not duplicate native constructor audio"
        );
        assert!(logic.enable_owned_object_sound(id, true));
        logic.queued_audio_events.clear();
        logic.retry_dropped_ambient_sounds();
        assert!(
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == "WarFactoryAmbientLoop"
                    && e.object_id == Some(id)
                    && e.is_looping
                    && !e.stop
            }),
            "culled permanent ambient must re-queue: {:?}",
            logic.queued_audio_events
        );

        logic.queued_audio_events.clear();
        {
            let manager = game_engine::common::audio::game_audio::initialize_global_audio_manager();
            let mut guard = manager.lock().expect("THE_AUDIO lock");
            guard.test_insert_active_named_event(id.0, "WarFactoryAmbientLoop");
        }
        logic.retry_dropped_ambient_sounds();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .all(|e| { !(e.event_type == "WarFactoryAmbientLoop" && e.is_looping && !e.stop) }),
            "playing permanent ambient must not re-queue: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn failing_ambient_restart_retries_at_drawable_cadence_not_per_frame() {
        // A permanent loop whose restart attempt never produces sound (mute
        // game) must not re-queue every frame: retries pace at
        // drawable_ambient_frames (TimeBetweenDrawableSounds; default 30
        // frames), so a failing loop costs one queue per second, not one
        // per frame.
        register_ambient_event("WarFactoryAmbientLoop", true);
        let mut logic = GameLogic::new();
        let mut tmpl = ThingTemplate::new("AmericaWarFactory");
        tmpl.add_kind_of(KindOf::Structure);
        tmpl.audio.sound_ambient = Some("WarFactoryAmbientLoop".into());
        logic
            .definitions.templates
            .insert("AmericaWarFactory".to_string(), tmpl);
        let id = logic
            .create_object("AmericaWarFactory", Team::USA, Vec3::new(10.0, 0.0, 10.0))
            .expect("factory");
        assert!(
            logic.host_object(id).unwrap().display.sounds.ambient_audio.is_none(),
            "headless birth does not duplicate native constructor audio"
        );
        assert!(logic.enable_owned_object_sound(id, true));
        logic.queued_audio_events.clear();

        fn restarts_queued(logic: &GameLogic, id: ObjectId) -> bool {
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == "WarFactoryAmbientLoop"
                    && e.object_id == Some(id)
                    && e.is_looping
                    && !e.stop
            })
        }

        logic.set_current_frame(100);
        logic.retry_dropped_ambient_sounds();
        assert!(
            restarts_queued(&logic, id),
            "first attempt must queue: {:?}",
            logic.queued_audio_events
        );

        // Frames 101..=129: within the 30-frame backoff the failed restart
        // (never observed playing) must not re-queue.
        for frame in 101..=129 {
            logic.queued_audio_events.clear();
            logic.set_current_frame(frame);
            logic.retry_dropped_ambient_sounds();
            assert!(
                !restarts_queued(&logic, id),
                "frame {frame}: failed restart must back off, not re-queue"
            );
        }

        logic.set_current_frame(130);
        logic.retry_dropped_ambient_sounds();
        assert!(
            restarts_queued(&logic, id),
            "30 frames after the failed attempt the retry is due"
        );
    }

    #[test]
    fn previously_playing_ambient_restarts_immediately_after_cull() {
        // C++ Drawable::update restarts a loop that was playing and got
        // culled right away — the backoff only paces retries of restarts
        // that never produced sound.
        register_ambient_event("WarFactoryAmbientLoop", true);
        let mut logic = GameLogic::new();
        let mut tmpl = ThingTemplate::new("AmericaWarFactory");
        tmpl.add_kind_of(KindOf::Structure);
        tmpl.audio.sound_ambient = Some("WarFactoryAmbientLoop".into());
        logic
            .definitions.templates
            .insert("AmericaWarFactory".to_string(), tmpl);
        let id = logic
            .create_object("AmericaWarFactory", Team::USA, Vec3::new(10.0, 0.0, 10.0))
            .expect("factory");
        assert!(
            logic.host_object(id).unwrap().display.sounds.ambient_audio.is_none(),
            "headless birth does not duplicate native constructor audio"
        );
        assert!(logic.enable_owned_object_sound(id, true));
        logic.queued_audio_events.clear();

        logic.set_current_frame(200);
        logic.retry_dropped_ambient_sounds(); // initial attempt at 200
        logic.queued_audio_events.clear();

        {
            let manager = game_engine::common::audio::game_audio::initialize_global_audio_manager();
            let mut guard = manager.lock().expect("THE_AUDIO lock");
            guard.test_insert_active_named_event(id.0, "WarFactoryAmbientLoop");
        }
        logic.retry_dropped_ambient_sounds(); // playing → was_playing
        logic.queued_audio_events.clear();

        {
            // Miles processPlayingList culls the loop out of range.
            let manager = game_engine::common::audio::game_audio::initialize_global_audio_manager();
            manager
                .lock()
                .expect("THE_AUDIO lock")
                .remove_audio_event(1001);
        }
        logic.set_current_frame(201); // inside the 30-frame backoff window
        logic.retry_dropped_ambient_sounds();
        assert!(
            logic.queued_audio_events.iter().any(|e| {
                e.event_type == "WarFactoryAmbientLoop"
                    && e.object_id == Some(id)
                    && e.is_looping
                    && !e.stop
            }),
            "previously-playing culled ambient must restart immediately: {:?}",
            logic.queued_audio_events
        );
    }

    #[test]
    fn one_shot_ambient_does_not_restart_after_cull() {
        register_ambient_event("FactoryOneShotAmbient", false);
        let mut logic = GameLogic::new();
        let mut tmpl = ThingTemplate::new("AmericaWarFactory");
        tmpl.add_kind_of(KindOf::Structure);
        tmpl.audio.sound_ambient = Some("FactoryOneShotAmbient".into());
        logic
            .definitions.templates
            .insert("AmericaWarFactory".to_string(), tmpl);
        let id = logic
            .create_object("AmericaWarFactory", Team::USA, Vec3::new(10.0, 0.0, 10.0))
            .expect("factory");
        assert!(
            logic.host_object(id).unwrap().display.sounds.ambient_audio.is_none(),
            "headless birth does not duplicate native constructor audio"
        );
        assert!(logic.enable_owned_object_sound(id, true));
        assert_eq!(
            logic
                .objects
                .get(&id)
                .and_then(|o| o.display.sounds.ambient_audio.as_deref()),
            Some("FactoryOneShotAmbient")
        );
        logic.queued_audio_events.clear();
        logic.retry_dropped_ambient_sounds();
        assert!(
            logic
                .queued_audio_events
                .iter()
                .all(|e| { !(e.event_type == "FactoryOneShotAmbient" && e.is_looping && !e.stop) }),
            "non-permanent ambient must not restart after cull: {:?}",
            logic.queued_audio_events
        );
    }
}

#[cfg(test)]
mod ambient_retry_owner_tests;

#[cfg(test)]
mod receiving_audio_owner_tests;
