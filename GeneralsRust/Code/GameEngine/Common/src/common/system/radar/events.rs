//! Radar event ring, throttling, victim notification, and feedback hooks.

use super::*;

/// Client/W3D render UI messages and audio for radar events.
pub trait RadarEventFeedback: Send + Sync {
    fn play_radar_audio(&self, event_name: &str, player_index: i32);
}

/// The GameEngine that owns a radar event's victim: C++ `TheControlBar` and
/// `TheEva` of that engine receive the attack glow and the EVA request.
pub trait RadarEventOwner {
    fn trigger_radar_attack_glow(&mut self);
    fn set_eva_should_play(&mut self, eva_name: &str);
    /// C++ `TheInGameUI->message` of the victim's engine.
    fn show_radar_message(&mut self, message_key: &str);
    /// C++ `TheAudio->addAudioEvent` of the victim's engine (Radar.cpp:1168).
    fn play_radar_audio(&mut self, event_name: &str, player_index: i32);
}

pub fn register_radar_event_feedback(hook: Arc<dyn RadarEventFeedback>) -> bool {
    let services = crate::common::common_services::common_services();
    let mut hooks = services.system.radar_hooks.lock();
    if hooks.feedback.is_some() {
        return false;
    }
    hooks.feedback = Some(hook);
    true
}

pub(super) fn radar_feedback() -> Option<Arc<dyn RadarEventFeedback>> {
    crate::common::common_services::common_services()
        .system
        .radar_hooks
        .lock()
        .feedback
        .clone()
}

impl RadarSystem {
    /// Clear all radar events (matches C++ Radar::clearAllEvents)
    pub fn clear_all_events(&mut self) {
        self.next_free_event = 0;
        self.last_event = None;

        for event in &mut self.events {
            *event = RadarEvent::default();
        }
    }

    /// Create radar event (matches C++ Radar::createEvent)
    pub fn create_event(
        &mut self,
        world_loc: &Coord3D,
        event_type: RadarEventType,
        seconds_to_live: f32,
    ) {
        let (color1, color2) = event_type.get_colors();
        self.internal_create_event(world_loc, event_type, seconds_to_live, color1, color2);
    }

    /// Create radar event with player colors (matches C++ Radar::createPlayerEvent)
    pub fn create_player_event(
        &mut self,
        player_color: u32,
        world_loc: &Coord3D,
        event_type: RadarEventType,
        seconds_to_live: f32,
    ) {
        let color1 = RGBAColorInt::from_u32(player_color);

        // Create darker version for color2
        let dark_scale = 0.75;
        let color2 = RGBAColorInt {
            r: (color1.r as f32 * (1.0 - dark_scale)) as u8,
            g: (color1.g as f32 * (1.0 - dark_scale)) as u8,
            b: (color1.b as f32 * (1.0 - dark_scale)) as u8,
            a: color1.a,
        };

        self.internal_create_event(world_loc, event_type, seconds_to_live, color1, color2);
    }

    /// Internal method to create radar event (matches C++ Radar::internalCreateEvent)
    fn internal_create_event(
        &mut self,
        world_loc: &Coord3D,
        event_type: RadarEventType,
        seconds_to_live: f32,
        color1: RGBAColorInt,
        color2: RGBAColorInt,
    ) {
        const FADE_BEFORE_DIE_SECONDS: f32 = 0.5;
        const FRAMES_PER_SECOND: u32 = 30;

        let radar_loc = self
            .world_to_radar(world_loc)
            .unwrap_or(ICoord2D::new(0, 0));

        self.event_identities[self.next_free_event] = Arc::new(());
        let event = &mut self.events[self.next_free_event];
        event.event_type = event_type;
        event.active = true;
        event.create_frame = self.current_frame;
        event.die_frame = self
            .current_frame
            .wrapping_add((FRAMES_PER_SECOND as f32 * seconds_to_live) as u32);
        event.fade_frame = event
            .die_frame
            .wrapping_sub((FRAMES_PER_SECOND as f32 * FADE_BEFORE_DIE_SECONDS) as u32);
        event.color1 = color1;
        event.color2 = color2;
        event.world_loc = *world_loc;
        event.radar_loc = radar_loc;
        event.sound_played = false;

        // Record last event (except beacon pulses)
        if event_type != RadarEventType::BeaconPulse {
            self.last_event = Some(self.next_free_event);
        }

        // Advance circular buffer
        self.next_free_event = (self.next_free_event + 1) % MAX_RADAR_EVENTS;
    }

    /// C++ `Radar::tryEvent` — type + 10s map-wide (250² check is a no-op).
    pub fn try_event(&mut self, event_type: RadarEventType, world_loc: &Coord3D) -> bool {
        if matches!(event_type, RadarEventType::Invalid) {
            return false;
        }
        if try_event::should_suppress_event(&self.events, event_type, world_loc, self.current_frame)
        {
            return false;
        }
        self.create_event(world_loc, event_type, 4.0);
        true
    }

    /// Object-aware under-attack event: ping + ControlBar glow + UI/audio/EVA.
    pub fn try_under_attack_event_for(
        &mut self,
        world_loc: &Coord3D,
        victim: Option<&RadarVictimInfo>,
    ) -> bool {
        self.try_under_attack_event_in(world_loc, victim, None)
    }

    /// As `try_under_attack_event_for`, with the engine that owns the victim
    /// receiving the ControlBar glow and EVA. Without an owner there is no
    /// ControlBar or Eva to notify.
    pub fn try_under_attack_event_in(
        &mut self,
        world_loc: &Coord3D,
        victim: Option<&RadarVictimInfo>,
        mut owner: Option<&mut dyn RadarEventOwner>,
    ) -> bool {
        if !self.try_event(RadarEventType::UnderAttack, world_loc) {
            return false;
        }

        if let Some(owner) = owner.as_mut() {
            owner.trigger_radar_attack_glow();
            // C++ Radar.cpp:1195-1203: base/ally under attack is an EVA of the
            // victim's engine, independent of any client message/audio hook.
            if let Some(v) = victim.filter(|v| {
                !(v.is_infantry || v.is_vehicle) && v.is_structure && v.is_mp_count_for_victory
            }) {
                if v.is_local_player {
                    owner.set_eva_should_play("EVA_BaseUnderAttack");
                } else if v.is_ally {
                    owner.set_eva_should_play("EVA_AllyUnderAttack");
                }
            }
        }
        // C++ Radar.cpp:1168 — audio always attributes to the LOCAL player.
        // Every live call site gates victim == local (Object.cpp:1853), so
        // the victim index carried here IS the local index.
        let player_index = victim.map(|v| v.player_index).unwrap_or(-1);
        let (message_key, sound) = match victim {
            Some(v) if v.is_infantry || v.is_vehicle => {
                if v.is_harvester {
                    ("RADAR:HarvesterUnderAttack", "RadarHarvesterUnderAttackSound")
                } else {
                    ("RADAR:UnitUnderAttack", "RadarStructureUnderAttackSound")
                }
            }
            Some(v) if v.is_structure && v.is_mp_count_for_victory => {
                ("RADAR:StructureUnderAttack", "RadarStructureUnderAttackSound")
            }
            _ => ("RADAR:UnderAttack", "RadarStructureUnderAttackSound"),
        };
        if let Some(owner) = owner.as_mut() {
            owner.show_radar_message(message_key);
            owner.play_radar_audio(sound, player_index);
        } else if let Some(fb) = radar_feedback() {
            fb.play_radar_audio(sound, player_index);
        }
        true
    }

    /// Try to create infiltration event (matches C++ Radar::tryInfiltrationEvent).
    ///
    /// C++ always has an `Object*` and returns immediately unless the victim
    /// is the local player. A location-only call has no victim identity, so
    /// it must not fail-open and warn the local player of AI-vs-AI hijacks.
    pub fn try_infiltration_event(&mut self, world_loc: &Coord3D) {
        let _ = world_loc;
    }

    /// Object-aware infiltration: only the local victim gets ping + UI + audio.
    pub fn try_infiltration_event_for(
        &mut self,
        world_loc: &Coord3D,
        victim: Option<&RadarVictimInfo>,
    ) {
        let Some(v) = victim else {
            return;
        };
        if !v.is_local_player {
            return;
        }
        self.create_event(world_loc, RadarEventType::Infiltration, 4.0);
        // The "RADAR:Infiltration" message is shown by the victim's engine.
        if let Some(fb) = radar_feedback() {
            fb.play_radar_audio("RadarInfiltrationSound", v.player_index);
        }
    }

    /// Get last event location (matches C++ Radar::getLastEventLoc)
    pub fn get_last_event_loc(&self) -> Option<Coord3D> {
        self.last_event.map(|idx| self.events[idx].world_loc)
    }

    /// Get drawable active events (C++ `drawEvents` skips `RADAR_EVENT_FAKE`).
    pub fn get_active_events(&self) -> Vec<&RadarEvent> {
        self.drawable_events()
    }

    /// Try to create stealth discovered event
    /// Matches C++ pattern for stealth events (referenced in Radar.h line 50)
    pub fn try_stealth_discovered_event(&mut self, world_loc: &Coord3D) -> bool {
        self.try_event(RadarEventType::StealthDiscovered, world_loc)
    }

    /// Try to create stealth neutralized event (our stealth was revealed)
    /// Matches C++ pattern for stealth events (referenced in Radar.h line 51)
    pub fn try_stealth_neutralized_event(&mut self, world_loc: &Coord3D) -> bool {
        self.try_event(RadarEventType::StealthNeutralized, world_loc)
    }
}
