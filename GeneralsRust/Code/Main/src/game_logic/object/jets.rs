use generals_game_domain::math::PortableMath as _;
use super::*;
use game_engine::common::ini::ini_locomotor::LocomotorStore;
use generals_sim::aircraft_producer::AircraftProducerLocation;
use generals_sim::airfield_circling::{AirfieldSearchCadence, fuel_damage_per_update};

/// C++ `JetAIUpdate` live-host.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HostJetAi {
    /// C++ `m_returnToBaseFrame` (0 = unset).
    pub return_to_base_frame: u32,
    /// C++ `m_attackersMissExpireFrame`.
    pub attackers_miss_expire_frame: u32,
    /// C++ `m_attackLocoExpireFrame`.
    pub attack_loco_expire_frame: u32,
    /// Only filled in saved games, which keep the object's set here. A live
    /// object uses `Object::cur_locomotor_set`.
    #[serde(rename = "cur_locomotor_set")]
    pub saved_locomotor_set: Option<String>,
    /// C++ `ALLOW_AIR_LOCO`. Ground taxi / hangar creation keeps this false.
    pub allow_air_loco: bool,

    /// C++ `m_untargetableExpireFrame`.
    pub untargetable_expire_frame: u32,
    /// C++ `m_targetedBy`.
    pub targeted_by: Vec<ObjectId>,
    /// C++ `ALLOW_INTERRUPT_AND_RESUME_OF_CUR_STATE_FOR_RELOAD`.
    pub allow_interrupt_for_reload: bool,
    /// C++ `HAS_PENDING_COMMAND`.
    pub has_pending_command: bool,
    /// Guard/hunt reconstitution after `RELOAD_AMMO`.
    pub pending_resume: HostJetPendingResume,
    /// C++ `m_mostRecentCommand` object operand for a pending
    /// AICMD_ENTER/AICMD_GET_REPAIRED: the airfield the jet was ordered into.
    pub pending_enter_airfield: Option<crate::game_logic::ObjectId>,
    /// C++ `TAKEOFF_IN_PROGRESS`.
    pub takeoff_in_progress: bool,
    /// C++ `LANDING_IN_PROGRESS`.
    pub landing_in_progress: bool,
    /// C++ afterburner model/sound latch.
    pub afterburners_on: bool,
    /// C++ `JetPauseBeforeTakeoffState::m_when`.
    pub takeoff_pause_until: u32,
    /// C++ `m_whenTransfer`.
    pub takeoff_pause_transfer: u32,
    pub takeoff_pause_armed: bool,
    /// Locomotor max lift captured on takeoff enter.
    pub takeoff_max_lift: f32,
    pub takeoff_runway_end: Option<[f32; 3]>,
    pub takeoff_runway_dist: f32,
    /// C++ `JetOrHeliTaxiState` TAXI_FROM_HANGAR / TAXI_TO_TAKEOFF.
    pub taxi_to_takeoff: bool,
    /// Runway-head waypoint used to start PauseBeforeTakeoff.
    pub takeoff_runway_start: Option<[f32; 3]>,
    /// C++ `m_waitedForTaxiID` was-in-line latch captured at taxi start.
    pub takeoff_waited_for_taxi: bool,
    /// C++ RETURNING_FOR_LANDING / LANDING / TAXI_FROM_LANDING.
    /// 0 none, 1 fly to approach, 2 land runway, 3 taxi to parking.
    pub rtb_landing_phase: u8,
    /// C++ `m_afterburnerSound.isCurrentlyPlaying`.
    pub afterburner_sound_playing: bool,
    /// C++ lock-on drawable world position.
    pub lockon_pos: Option<[f32; 3]>,
    pub lockon_hidden: bool,
    pub lockon_tick_pending: bool,
    /// C++ Xfer stores the authored template name and recreates the Drawable.
    pub lockon_drawable_template: Option<String>,
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) lockon_runtime: Option<NativeJetLockon>,
    /// C++ `JetTakeoffOrLandingState::m_landingSoundPlayed`.
    pub landing_sound_played: bool,
    /// The inverse of C++ `m_enginesOn`. The constructor starts with engines on.
    pub(crate) engines_stopped: bool,
    /// Active C++ `JetOrHeliReloadAmmoState` duration and deadline.
    pub(crate) airfield_rearm: Option<generals_sim::airfield_rearm::AirfieldRearm>,
    #[serde(skip)]
    pub(crate) circling_airfield_search: AirfieldSearchCadence,
    pub(crate) producer_location: AircraftProducerLocation,
}

impl super::AbsentState for HostJetAi {
    const ABSENT: &'static Self = &Self {
        return_to_base_frame: 0,
        attackers_miss_expire_frame: 0,
        attack_loco_expire_frame: 0,
        saved_locomotor_set: None,
        allow_air_loco: false,
        untargetable_expire_frame: 0,
        targeted_by: Vec::new(),
        allow_interrupt_for_reload: false,
        has_pending_command: false,
        pending_resume: HostJetPendingResume::None,
        pending_enter_airfield: None,
        takeoff_in_progress: false,
        landing_in_progress: false,
        afterburners_on: false,
        takeoff_pause_until: 0,
        takeoff_pause_transfer: 0,
        takeoff_pause_armed: false,
        takeoff_max_lift: 0.0,
        takeoff_runway_end: None,
        takeoff_runway_dist: 0.0,
        taxi_to_takeoff: false,
        takeoff_runway_start: None,
        takeoff_waited_for_taxi: false,
        rtb_landing_phase: 0,
        afterburner_sound_playing: false,
        lockon_pos: None,
        lockon_hidden: false,
        lockon_tick_pending: false,
        lockon_drawable_template: None,
        #[cfg(feature = "game_client")]
        lockon_runtime: None,
        landing_sound_played: false,
        engines_stopped: false,
        airfield_rearm: None,
        circling_airfield_search: AirfieldSearchCadence::IDLE,
        producer_location: AircraftProducerLocation::UNKNOWN,
    };
}

#[cfg(feature = "game_client")]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NativeJetLockon {
    pub(crate) actor: crate::assets::LiveDrawPlaybackIdentity,
    pub(crate) receipt: game_client::core::game_client::NativeAuxiliaryReceipt,
    pub(crate) source: crate::game_logic::NativeAuxiliarySource,
}

/// Most recent command to reissue after rearming or takeoff.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum HostJetPendingResume {
    #[default]
    None,
    GuardArea,
    GuardObject,
    Hunt,
    GuardRetaliate,
    AiIdle,
    /// C++ pending AICMD_ENTER / AICMD_GET_REPAIRED reissued after takeoff.
    EnterOrRepair,
    AttackObject { target: ObjectId, forced: bool, max_shots: i32 },
    MoveTo(Vec3),
}

/// Retail AmericaJetStealthFighter `LockonTime` 1500ms → 45 frames.
pub const STEALTH_FIGHTER_LOCKON_TIME_FRAMES: u32 = 45;
pub const STEALTH_FIGHTER_LOCKON_INITIAL_DIST: f32 = 300.0;
pub const STEALTH_FIGHTER_LOCKON_FREQ: f32 = 0.5;
pub const STEALTH_FIGHTER_LOCKON_ANGLE_SPIN: f32 = 1440.0_f32.to_radians();
/// Retail `TakeoffPause` 500ms → 15 frames for runway jets.
pub const JET_TAKEOFF_PAUSE_FRAMES: u32 = 15;
/// MiscAudio.ini slot; queue `resolve_misc_audio_event` playable name, not this token.
pub const JET_LOCKON_TICK_SOUND: &str = "LockonTickSound";
/// UnitSpecificSounds slot; queue `resolve_per_unit_sound` playable name, not this token.
pub const JET_AFTERBURNER_SOUND: &str = "Afterburner";
pub const JET_RTB_PHASE_APPROACH: u8 = 1;
pub const JET_RTB_PHASE_LANDING: u8 = 2;
pub const JET_RTB_PHASE_TAXI: u8 = 3;
/// C++ `TheAudio->removeAudioEvent` counterpart for Afterburner.
pub const JET_AFTERBURNER_SOUND_STOP: &str = "AfterburnerStop";
/// MiscAudio.ini slot; queue `resolve_misc_audio_event` playable name, not this token.
pub const JET_WHEEL_SCREECH_SOUND: &str = "AircraftWheelScreech";
/// C++ `zSlop = 0.25f` first-contact slop (JetAIUpdate.cpp:822).
pub const JET_WHEEL_SCREECH_Z_SLOP: f32 = 0.25;

/// Effects requested by object-local death setup after the object borrow ends.
/// The owning GameLogic delivers the AI transition and Drawable operations.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct SlowDeathStart {
    pub defer_destruction: bool,
    pub enter_idle: bool,
    pub stop_ambient_playback: bool,
}

impl Object {
    /// C++ JetSlowDeathBehavior residual begin.
    /// Returns whether the owner must defer destruction and enter Idle.
    pub fn begin_jet_slow_death(
        &mut self,
        _audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> SlowDeathStart {
        if !self.plays(crate::game_logic::Role::JetSlowDeath)
        {
            return SlowDeathStart::default();
        }
        let fx = crate::game_logic::host_jet_slow_death::jet_slow_death_fx_for_template(
            &self.identity.template_name,
        );
        let grounded = !self.is_significantly_above_terrain() || self.status.deck_height_offset;
        if self
            .life.demise.jet_slow_death
            .as_ref()
            .map(|j| j.is_active() || j.done)
            .unwrap_or(false)
        {
            return SlowDeathStart {
                defer_destruction: self.life.demise.jet_slow_death.as_ref().is_some_and(|j| j.is_active()),
                ..SlowDeathStart::default()
            };
        }
        let mut j = crate::game_logic::host_jet_slow_death::HostJetSlowDeathData::with_fx(fx);
        j.begin_grounded(grounded);
        self.apply_jet_death_phase(j.take_pending_effects());
        if j.started_on_ground {
            self.status.deck_height_offset = false;
            self.life.demise.jet_slow_death = Some(Box::new(j));
            return SlowDeathStart::default();
        }
        self.life.demise.jet_slow_death = Some(Box::new(j));
        // The crash timer moves this dead body; HP is never resurrected.
        self.status.destroyed = false;
        self.status.deck_height_offset = false;
        SlowDeathStart {
            defer_destruction: true,
            enter_idle: true,
            ..SlowDeathStart::default()
        }
    }

    pub(in crate::game_logic) fn apply_jet_death_phase(
        &mut self,
        ev: crate::game_logic::host_jet_slow_death::HostJetDeathPhaseEvent,
    ) {
        if let Some(fx) = ev.fx
            && self.life.death_effects.pending_death_fx.is_none()
        {
            self.life.death_effects.pending_death_fx = Some(fx);
        }
        if let Some(audio) = ev.audio
            && self.life.death_effects.pending_death_audio.is_none()
        {
            self.life.death_effects.pending_death_audio = Some(audio);
        }
        if let Some(ocl) = ev.ocl {
            let templates =
                crate::game_logic::host_create_object_die::peel_ocl_spawn_templates(&ocl);
            if !templates.is_empty() {
                self.life.death_effects.pending_create_object_die_spawns.extend(templates);
            }
        }
        let _ = ev.stop_loop;
    }

    /// C++ HelicopterSlowDeathBehavior residual begin.
    pub fn begin_helicopter_slow_death(
        &mut self,
        _audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> SlowDeathStart {
        if !self.plays(crate::game_logic::Role::HelicopterSlowDeath) {
            return SlowDeathStart::default();
        }
        let fx = crate::game_logic::host_helicopter_slow_death::heli_slow_death_fx_for_template(
            &self.identity.template_name,
        );
        if self
            .life.demise.helicopter_slow_death
            .as_ref()
            .map(|h| h.is_active() || h.done)
            .unwrap_or(false)
        {
            return SlowDeathStart {
                defer_destruction: self
                    .life.demise.helicopter_slow_death
                    .as_ref()
                    .is_some_and(|h| h.is_active()),
                ..SlowDeathStart::default()
            };
        }
        let mut h =
            crate::game_logic::host_helicopter_slow_death::HostHelicopterSlowDeathData::with_fx(fx);
        h.begin();
        self.apply_heli_death_phase(h.take_pending_effects());
        self.life.demise.helicopter_slow_death = Some(Box::new(h));
        // The crash timer moves this dead body; HP is never resurrected.
        self.status.destroyed = false;
        SlowDeathStart {
            defer_destruction: true,
            enter_idle: true,
            stop_ambient_playback: true,
        }
    }

    pub(crate) fn apply_heli_death_phase(
        &mut self,
        ev: crate::game_logic::host_helicopter_slow_death::HostHeliDeathPhaseEvent,
    ) {
        if let Some(fx) = ev.fx {
            self.life.death_effects.pending_death_fx = Some(fx);
        }
        if ev.stop_loop {
            self.life.death_effects.pending_death_audio_stop = true;
            if self.life.death_effects.pending_death_audio.is_none()
                && let Some(loop_name) = self
                    .life
                    .demise
                    .helicopter_slow_death
                    .as_ref()
                    .and_then(|h| h.fx.death_loop_sound.clone())
            {
                self.life.death_effects.pending_death_audio = Some(loop_name);
            }
        } else if let Some(audio) = ev.audio
            && self.life.death_effects.pending_death_audio.is_none()
        {
            self.life.death_effects.pending_death_audio = Some(audio);
        }
        if let Some(ocl) = ev.ocl {
            let templates =
                crate::game_logic::host_create_object_die::peel_ocl_spawn_templates(&ocl);
            if !templates.is_empty() {
                self.life.death_effects.pending_create_object_die_spawns.extend(templates);
            } else {
                self.life.death_effects.pending_create_object_die_spawns.push(ocl);
            }
        }
        if let Some(rubble) = ev.rubble
            && !rubble.is_empty()
            && !rubble.eq_ignore_ascii_case("none")
        {
            self.life
                .death_effects
                .pending_create_object_die_spawns
                .push(rubble);
        }
        if ev.held {
            self.set_status_disabled_held(true);
        }
        if ev.special_damaged {
            let bit = crate::game_logic::host_enum_table_residual::special_damaged_model_bit();
            self.model_condition_bits |= 1u128 << bit;
        }
    }

    /// C++ `JetAIUpdate::getProducerLocation` — keep the first observed home,
    /// using the jet's own position only if it has never had a producer.
    pub fn capture_jet_producer_location(&mut self, airfield_pos: Option<Vec3>) -> Vec3 {
        if let Some(home) = self.jet_producer_location_vec() {
            return home;
        }
        let home = airfield_pos.unwrap_or_else(|| self.get_position());
        self.aircraft.jet_ai.producer_location.remember(home.to_array());
        home
    }

    pub fn jet_producer_location_vec(&self) -> Option<Vec3> {
        self.aircraft.jet_ai.producer_location.position().map(Vec3::from_array)
    }

    /// 2D arrival at remembered producer / dead-airfield location.
    pub fn is_at_jet_producer_location(&self, arrive_radius: f32) -> bool {
        let Some(goal) = self.jet_producer_location_vec() else {
            return true;
        };
        let p = self.get_position();
        let dx = p.x - goal.x;
        let dz = p.z - goal.z;
        dx * dx + dz * dz <= arrive_radius * arrive_radius
    }

    /// C++ `JetOrHeliCirclingDeadAirfieldState::onEnter`.
    /// Returns true when this call entered the state (play VoiceLowFuel).
    pub fn enter_circling_dead_airfield(
        &mut self,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> bool {
        if self.jet_circling_dead_airfield() {
            return false;
        }
        // Map-placed idle jet with no producer and a full clip is not dying.
        if !self.is_out_of_special_reload_ammo(frame) && self.work.producer_id.is_none() {
            return false;
        }
        self.exit_base_ai_move_owned(audio);
        self.set_locomotor_goal_none();
        self.unit_ai_runtime
            .enter_root(AIState::JetCirclingDeadAirfield);
        self.aircraft.jet_ai.circling_airfield_search = AirfieldSearchCadence::begin();
        self.targeting.target = None;
        self.set_status_attacking(false);
        self.set_status_moving(false);
        self.movement.clear_path();
        self.movement.target_position = None;
        // Circling is a source class state; its read projection is Idle.
        let _ = audio;
        true
    }

    pub fn jet_circling_dead_airfield(&self) -> bool {
        self.retained_ai_root_state() == AIState::JetCirclingDeadAirfield
    }

    pub(crate) fn circling_fuel_damage(&self) -> f32 {
        if !self.jet_circling_dead_airfield() || !self.is_alive() {
            return 0.0;
        }
        let rate = self
            .jet_ai_data()
            .map_or(0.0, |data| data.out_of_ammo_damage_per_second);
        fuel_damage_per_update(rate, self.active_body_ledger.health.maximum)
    }

    pub fn leave_circling_dead_airfield(&mut self) {
        if self.jet_circling_dead_airfield() {
            self.unit_ai_runtime.enter_root(AIState::Uninitialized);
        }
        self.aircraft.jet_ai.circling_airfield_search = Default::default();
    }

    pub(crate) fn enter_jet_return_control(
        &mut self,
        dead_airfield: bool,
        goal: Option<Vec3>,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        // Enter the source move body directly. A blanket set_ai_state would
        // destroy inactive Face state even though AIFaceState::onExit is empty.
        self.motion.blocking.num_frames_blocked = 0;
        self.motion.blocking.is_blocked_and_stuck = false;
        self.set_status_moving(true);
        self.start_move_at_frame(frame);
        self.motion.blocking.try_one_more_repath = true;
        let _ = audio;
        self.unit_ai_runtime.enter_root(if dead_airfield {
            AIState::JetReturnToDeadAirfield
        } else {
            AIState::JetReturningForLanding
        });
        self.set_adjust_destinations(dead_airfield);
        if let Some(goal) = goal {
            self.unit_ai_runtime.set_machine_goal_position(goal);
        }
    }

    pub fn is_runway_jet(&self) -> bool {
        (self.is_kind_of(KindOf::Aircraft) || self.identity.object_type == ObjectType::Aircraft)
            && !self.plays(crate::game_logic::Role::HelicopterSlowDeath)
    }

    /// C++ `JetAIUpdateModuleData::m_returnToBaseIdleTime` (duration frames).
    /// Defaults to 0 when no JetAI module is bound — never invent by template name.
    pub fn jet_return_to_base_idle_frames(&self) -> u32 {
        self.jet_ai_data()
            .map(|data| data.return_to_base_idle_time)
            .unwrap_or(0)
    }

    /// C++ `JetAIUpdateModuleData::m_sneakyOffsetWhenAttacking` (default 0).
    pub fn jet_sneaky_offset_when_attacking(&self) -> f32 {
        self.jet_ai_data()
            .map(|data| data.sneaky_offset_when_attacking)
            .unwrap_or(0.0)
    }

    /// C++ `JetAIUpdateModuleData::m_attackersMissPersistTime` (duration frames).
    pub fn jet_attackers_miss_persist_frames(&self) -> u32 {
        self.jet_ai_data()
            .map(|data| data.attackers_miss_persist_time)
            .unwrap_or(0)
    }

    /// C++ JetAIUpdate always remaps attack loco while `m_attackLocoExpireFrame`
    /// is live. Host keeps the runway-jet gate so non-jet aircraft skip the
    /// residual; authored values still come from the JetAI module, not names.
    pub fn jet_uses_attack_locomotor(&self) -> bool {
        self.is_runway_jet()
    }

    /// C++ `m_attackLocoPersistTime` in logic frames (default 0).
    pub fn jet_attack_loco_persist_frames(&self) -> u32 {
        self.jet_ai_data()
            .map(|data| data.attack_loco_persist_time)
            .unwrap_or(0)
    }

    /// C++ `JetAIUpdate` `ALLOW_AIR_LOCO`.
    pub(crate) fn jet_allows_air_loco(&self) -> bool {
        if self.transit.contained_by.is_some()
            || matches!(self.ai_state(), AIState::Docked | AIState::Docking)
        {
            return false;
        }
        if self.aircraft.jet_ai.allow_air_loco {
            return true;
        }
        // Map-placed airborne jets never taxied; they still use air loco.
        self.status.airborne_target && !self.aircraft.jet_ai.landing_in_progress
    }

    /// C++ `getCurLocomotorSetType` token (jets + RiderChange).
    pub fn get_cur_locomotor_set_token(&self) -> Option<&str> {
        if let Some(set) = self.motion.locomotor.cur_locomotor_set.as_deref()
            && !set.is_empty()
        {
            return Some(set);
        }
        self.rider_change.locomotor_set.as_deref()
    }

    /// C++ `friend_setAllowAirLoco(false)` + `chooseLocomotorSet(TAXIING)`.
    #[cfg(test)]
    pub fn apply_taxiing_locomotor_set(&mut self) {
        self.apply_taxiing_locomotor_set_for_surfaces_in(0, None);
    }

    /// Same as `apply_taxiing_locomotor_set`, but a non-zero mask is the
    /// path cell under the jet. Air is not added.
    pub(crate) fn apply_taxiing_locomotor_set_for_surfaces_in(
        &mut self,
        cell_surfaces: u32,
        locomotors: Option<&LocomotorStore>,
    ) {
        self.aircraft.jet_ai.allow_air_loco = false;
        if cell_surfaces == 0 {
            self.choose_jet_locomotor_set("SET_TAXIING", locomotors);
        } else {
            let _ = crate::game_logic::host_upgrade_module::apply_locomotor_set_kind_for_surfaces_in(
                self,
                crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Taxiing,
                cell_surfaces,
                locomotors,
            );
        }
        // C++ JetOrHeliTaxiState::onEnter setAllowInvalidPosition
        // (JetAIUpdate.cpp:617) so stall/runway cells skip 3x3 shove.
        self.set_allow_invalid_position(true);
    }

    /// C++ takeoff/airborne `friend_setAllowAirLoco(true)` + NORMAL/SUPERSONIC.
    #[cfg(test)]
    pub fn apply_airborne_locomotor_set(&mut self) {
        self.apply_airborne_locomotor_set_in(None);
    }

    pub(crate) fn apply_airborne_locomotor_set_in(&mut self, locomotors: Option<&LocomotorStore>) {
        self.aircraft.jet_ai.allow_air_loco = true;
        if self.aircraft.jet_ai.attack_loco_expire_frame != 0 {
            self.choose_jet_locomotor_set(self.jet_attack_locomotor_token(), locomotors);
        } else {
            self.choose_jet_locomotor_set("SET_NORMAL", locomotors);
        }
    }

    /// C++ `JetAIUpdate::chooseLocomotorSet`.
    fn choose_jet_locomotor_set(&mut self, set: &str, locomotors: Option<&LocomotorStore>) {
        use crate::game_logic::host_upgrade_module::apply_locomotor_set_kind_for_surfaces_in;
        let Some(kind) =
            crate::game_logic::host_upgrade_module::locomotor_set_kind_from_token(set)
        else {
            return;
        };
        let already = self
            .motion.locomotor.cur_locomotor_set
            .as_deref()
            .is_some_and(|cur| cur.eq_ignore_ascii_case(set));
        if already {
            return;
        }
        let _ = apply_locomotor_set_kind_for_surfaces_in(self, kind, 0, locomotors);
    }

    /// C++ `JetAIUpdate.cpp:1950-1981` persist + `chooseLocomotorSet(attackingLoco)`.
    fn tick_jet_attack_locomotor(&mut self, now: u32, locomotors: Option<&LocomotorStore>) {
        if !self.jet_uses_attack_locomotor() {
            return;
        }
        if self.status.attacking {
            self.aircraft.jet_ai.attack_loco_expire_frame =
                now.saturating_add(self.jet_attack_loco_persist_frames());
        } else if self.aircraft.jet_ai.attack_loco_expire_frame != 0
            && now >= self.aircraft.jet_ai.attack_loco_expire_frame
        {
            self.aircraft.jet_ai.attack_loco_expire_frame = 0;
        }
        // `chooseLocomotorSet` remaps to TAXIING when `!ALLOW_AIR_LOCO`.
        if !self.jet_allows_air_loco() {
            self.choose_jet_locomotor_set("SET_TAXIING", locomotors);
            return;
        }
        if self.aircraft.jet_ai.attack_loco_expire_frame != 0 {
            self.choose_jet_locomotor_set(self.jet_attack_locomotor_token(), locomotors);
        } else if self.motion.locomotor.cur_locomotor_set.as_deref().is_some_and(|s| {
            s.to_ascii_uppercase().contains("SUPERSONIC") || s.eq_ignore_ascii_case("SET_TAXIING")
        }) {
            self.choose_jet_locomotor_set("SET_NORMAL", locomotors);
        }
    }

    /// C++ defaults `m_attackingLoco` to `LOCOMOTORSET_NORMAL` (JetAIUpdate.cpp:1636).
    /// Do not invent SET_SUPERSONIC from template/runway heuristics.
    #[cfg(test)]
    pub(crate) fn jet_attack_locomotor_token_for_test(&self) -> &'static str {
        self.jet_attack_locomotor_token()
    }

    fn jet_attack_locomotor_token(&self) -> &'static str {
        self.jet_ai_data()
            .map(|data| {
                crate::game_logic::host_upgrade_module::locomotor_set_kind_token(
                    data.attacking_loco,
                )
            })
            .unwrap_or("SET_NORMAL")
    }

    fn jet_ai_data(
        &self,
    ) -> Option<parking_lot::MappedRwLockReadGuard<'_, game_engine::common::thing::jet_ai_data::JetAIUpdateModuleData>> {
        self.thing()
            .template
            .draw.receiving_client_template
            .as_ref()?
            .receiving_jet_ai_data()
    }
    pub(crate) fn jet_lockon_cursor_name(&self) -> Option<parking_lot::MappedRwLockReadGuard<'_, str>> {
        let data = self.jet_ai_data()?;
        if data.lockon_cursor.is_empty() {
            return None;
        }
        Some(parking_lot::MappedRwLockReadGuard::map(data, |data| data.lockon_cursor.as_str()))
    }
    pub(crate) fn refresh_jet_lockon_position(&mut self, now: u32) {
        self.position_jet_lockon(now);
    }

    /// C++ `JetAIUpdateModuleData::m_lockonTime` defaults to 0 (JetAIUpdate.cpp:1640).
    pub fn jet_lockon_time_frames(&self) -> u32 {
        if let Some(data) = self.jet_ai_data() {
            return data.lockon_time;
        }
        // Keyed on the authored weapon, not the template name.
        if self.primary_weapon_name()
            == Some(crate::game_logic::host_stealth_fighter::STEALTH_JET_MISSILE_WEAPON)
        {
            STEALTH_FIGHTER_LOCKON_TIME_FRAMES
        } else {
            0
        }
    }

    pub fn jet_takeoff_pause_frames(&self) -> u32 {
        if self.is_runway_jet() {
            JET_TAKEOFF_PAUSE_FRAMES.max(1)
        } else {
            1
        }
    }

    pub fn mark_jet_command_for_reload_interrupt(&mut self, allow: bool) {
        if !self.is_runway_jet() {
            return;
        }
        self.aircraft.jet_ai.allow_interrupt_for_reload = allow;
        if allow {
            self.aircraft.jet_ai.pending_resume =
                if self.is_hunting() || matches!(self.ai_state(), AIState::Patrolling) {
                    HostJetPendingResume::Hunt
                } else if matches!(self.ai_state(), AIState::GuardingObject) {
                    HostJetPendingResume::GuardObject
                } else if matches!(self.ai_state(), AIState::GuardRetaliating) {
                    HostJetPendingResume::GuardRetaliate
                } else {
                    HostJetPendingResume::GuardArea
                };
        } else if !self.aircraft.jet_ai.has_pending_command {
            self.aircraft.jet_ai.pending_resume = HostJetPendingResume::None;
        }
    }

    /// C++ `JetAIUpdate::getSneakyTargetingOffset`.
    pub fn get_sneaky_targeting_offset(&self, now: u32) -> Option<Vec3> {
        let expire = self.aircraft.jet_ai.attackers_miss_expire_frame;
        if expire == 0 || now >= expire {
            return None;
        }
        let offset = self.jet_sneaky_offset_when_attacking();
        if offset.abs() < f32::EPSILON {
            return None;
        }
        let dir = self.unit_direction_vector_2d();
        Some(Vec3::new(dir.x * offset, 0.0, dir.y * offset))
    }

    pub fn apply_sneaky_targeting_offset(&self, pos: Vec3, now: u32) -> Vec3 {
        match self.get_sneaky_targeting_offset(now) {
            Some(off) => pos + off,
            None => pos,
        }
    }

    /// C++ `JetAIUpdate::addTargeter`.
    pub fn add_jet_targeter(&mut self, id: ObjectId, add: bool, now: u32) {
        let lockon_time = self.jet_lockon_time_frames();
        if lockon_time == 0 {
            return;
        }
        if add {
            if !self.aircraft.jet_ai.targeted_by.contains(&id) {
                self.aircraft.jet_ai.targeted_by.push(id);
                if self.aircraft.jet_ai.untargetable_expire_frame == 0 && self.aircraft.jet_ai.targeted_by.len() == 1
                {
                    self.aircraft.jet_ai.untargetable_expire_frame = now.wrapping_add(lockon_time);
                }
            }
        } else if let Some(pos) = self
            .aircraft.jet_ai
            .targeted_by
            .iter()
            .position(|entry| *entry == id)
        {
            self.aircraft.jet_ai.targeted_by.remove(pos);
            if self.aircraft.jet_ai.targeted_by.is_empty() {
                self.aircraft.jet_ai.untargetable_expire_frame = 0;
                self.aircraft.jet_ai.lockon_pos = None;
            }
        }
    }

    /// C++ `JetAIUpdate::isTemporarilyPreventingAimSuccess`.
    pub fn is_temporarily_preventing_aim_success(&self, now: u32) -> bool {
        self.aircraft.jet_ai.untargetable_expire_frame != 0 && now < self.aircraft.jet_ai.untargetable_expire_frame
    }

    /// C++ `JetAIUpdate::notifyVictimIsDead`.
    pub fn notify_jet_victim_is_dead(&mut self, now: u32) {
        if self.is_runway_jet() {
            self.aircraft.jet_ai.return_to_base_frame = now;
        }
    }

    pub fn enable_jet_afterburners(&mut self, enable: bool) -> bool {
        let changed = self.aircraft.jet_ai.afterburners_on != enable;
        self.aircraft.jet_ai.afterburners_on = enable;
        let bit = crate::game_logic::host_enum_table_residual::jetafterburner_model_bit();
        if bit < 128 {
            if enable {
                self.model_condition_bits |= 1u128 << bit;
            } else {
                self.model_condition_bits &= !(1u128 << bit);
            }
        }
        changed && enable
    }

    /// C++ `JetAIUpdate::update` JETEXHAUST: velocity > 0 AND ALLOW_AIR_LOCO.
    fn stamp_jet_exhaust(&mut self) {
        let bit = crate::game_logic::host_enum_table_residual::jetexhaust_model_bit();
        if bit >= 128 {
            return;
        }
        let speed = self.movement.velocity.length();
        if speed > 0.0 && self.jet_allows_air_loco() {
            self.model_condition_bits |= 1u128 << bit;
        } else {
            self.model_condition_bits &= !(1u128 << bit);
        }
    }

    /// C++ TAXI_FROM_HANGAR / TAXI_TO_TAKEOFF: afterburners stay off.
    #[cfg(test)]
    pub fn arm_jet_taxi_to_takeoff(
        &mut self,
        runway_start: Vec3,
        runway_end: Vec3,
        runway_dist: f32,
        waited_for_taxi: bool,
    ) {
        self.arm_jet_taxi_to_takeoff_in(
            runway_start,
            runway_end,
            runway_dist,
            waited_for_taxi,
            None,
        );
    }

    pub(crate) fn arm_jet_taxi_to_takeoff_in(
        &mut self,
        runway_start: Vec3,
        runway_end: Vec3,
        runway_dist: f32,
        waited_for_taxi: bool,
        locomotors: Option<&LocomotorStore>,
    ) {
        self.aircraft.jet_ai.taxi_to_takeoff = true;
        self.aircraft.jet_ai.takeoff_in_progress = false;
        self.aircraft.jet_ai.takeoff_pause_armed = false;
        self.aircraft.jet_ai.takeoff_runway_start = Some([runway_start.x, runway_start.y, runway_start.z]);
        self.aircraft.jet_ai.takeoff_runway_end = Some([runway_end.x, runway_end.y, runway_end.z]);
        self.aircraft.jet_ai.takeoff_runway_dist = runway_dist.max(1.0);
        self.aircraft.jet_ai.takeoff_waited_for_taxi = waited_for_taxi;
        self.apply_taxiing_locomotor_set_for_surfaces_in(0, locomotors);
        // C++ JetOrHeliTaxiState / JetAwaitingRunwayState (JetAIUpdate.cpp:259-260, :615-616).
        self.set_precise_z_and_ultra_accurate(true);
        let _ = self.enable_jet_afterburners(false);
    }

    pub fn jet_reached_runway_head(&self) -> bool {
        if !self.aircraft.jet_ai.taxi_to_takeoff {
            return false;
        }
        let Some(start) = self.aircraft.jet_ai.takeoff_runway_start else {
            return self.movement.path_cursor.current().is_none();
        };
        let start = Vec3::new(start[0], start[1], start[2]);
        let pos = self.get_position();
        let dx = pos.x - start.x;
        let dz = pos.z - start.z;
        dx * dx + dz * dz <= 12.0 * 12.0
    }

    #[cfg(test)]
    pub fn begin_jet_runway_takeoff(
        &mut self,
        now: u32,
        runway_end: Vec3,
        runway_dist: f32,
        waited_for_taxi: bool,
    ) {
        self.begin_jet_runway_takeoff_in(now, runway_end, runway_dist, waited_for_taxi, None);
    }

    pub(crate) fn begin_jet_runway_takeoff_in(
        &mut self,
        now: u32,
        runway_end: Vec3,
        runway_dist: f32,
        waited_for_taxi: bool,
        locomotors: Option<&LocomotorStore>,
    ) {
        self.aircraft.jet_ai.takeoff_in_progress = true;
        self.aircraft.jet_ai.takeoff_pause_armed = true;
        self.aircraft.jet_ai.takeoff_pause_until = now.saturating_add(self.jet_takeoff_pause_frames());
        self.aircraft.jet_ai.takeoff_pause_transfer =
            now.saturating_add(if waited_for_taxi { 2 } else { 1 });
        // This begins PauseBeforeTakeoff, which still uses the taxi set.
        // JetTakeoffOrLandingState captures flight lift only after that pause.
        self.aircraft.jet_ai.takeoff_max_lift = 0.0;
        self.aircraft.jet_ai.takeoff_runway_end = Some([runway_end.x, runway_end.y, runway_end.z]);
        self.aircraft.jet_ai.takeoff_runway_dist = runway_dist.max(1.0);
        self.motion.locomotor.max_lift = 0.0;
        self.apply_taxiing_locomotor_set_for_surfaces_in(0, locomotors);
        // C++ JetTakeoffOrLandingState::onEnter (JetAIUpdate.cpp:725-726).
        self.set_precise_z_and_ultra_accurate(true);
        let _ = self.enable_jet_afterburners(true);
    }

    /// C++ `JetTakeoffOrLandingState::update` takeoff lift ramp.
    #[cfg(test)]
    pub fn tick_jet_takeoff_lift(&mut self, now: u32) -> bool {
        self.tick_jet_takeoff_lift_in(now, None)
    }

    pub(crate) fn tick_jet_takeoff_lift_in(
        &mut self,
        now: u32,
        locomotors: Option<&LocomotorStore>,
    ) -> bool {
        if !self.aircraft.jet_ai.takeoff_in_progress {
            return false;
        }
        if self.aircraft.jet_ai.takeoff_pause_armed && now < self.aircraft.jet_ai.takeoff_pause_until {
            self.motion.locomotor.max_lift = 0.0;
            return false;
        }
        if !self.aircraft.jet_ai.allow_air_loco {
            self.apply_airborne_locomotor_set_in(locomotors);
            // C++ onEnter selects the flight locomotor, clears its lift cap,
            // then captures damage-conditioned lift (JetAIUpdate.cpp:708-724).
            // Applying the complete binding above restores its authored lift.
            self.motion.locomotor.max_lift = crate::game_logic::locomotor_bootstrap::DEFAULT_HOST_LIFT_CAP;
            self.aircraft.jet_ai.takeoff_max_lift = self.max_lift_per_tick_squared();
            // C++ chooseLocomotorSet then setUsePreciseZPos (JetAIUpdate.cpp:709,725-726).
            self.set_precise_z_and_ultra_accurate(true);
        }
        let Some(end) = self.aircraft.jet_ai.takeoff_runway_end else {
            return true;
        };
        let end = Vec3::new(end[0], end[1], end[2]);
        let pos = self.get_position();

        // The end is on the deck, while the movement goal above it is at
        // approach height. Climbing must not make the strip look longer.
        let dist = (end - pos).with_y(0.0).length();
        let progress = (1.0 - dist / self.aircraft.jet_ai.takeoff_runway_dist.max(1.0)).clamp(0.0, 1.0);
        let ratio = progress * progress;
        let base = self.aircraft.jet_ai.takeoff_max_lift.max(0.0);
        self.motion.locomotor.max_lift = base * ratio;
        if dist <= 8.0 || ratio >= 0.98 {
            self.finish_jet_takeoff();
            return true;
        }
        false
    }

    pub fn finish_jet_takeoff(&mut self) {
        self.aircraft.jet_ai.takeoff_in_progress = false;
        self.aircraft.jet_ai.takeoff_pause_armed = false;
        self.aircraft.jet_ai.takeoff_pause_until = 0;
        self.aircraft.jet_ai.takeoff_pause_transfer = 0;
        self.aircraft.jet_ai.takeoff_runway_end = None;
        // JetAIUpdate.cpp886-890: lift cap returns to BIGNUM only when
        // alive; never restore over JetSlowDeath's cap. The already selected
        // flight locomotor remains selected (onExit does not choose a set).
        if self.is_alive() {
            self.motion.locomotor.max_lift = crate::game_logic::locomotor_bootstrap::DEFAULT_HOST_LIFT_CAP;
        }
        // C++ JetTakeoffOrLandingState::onExit (JetAIUpdate.cpp:886-887, :662-663).
        self.set_precise_z_and_ultra_accurate(false);
        self.set_allow_invalid_position(false);
        let _ = self.enable_jet_afterburners(false);
        self.aircraft.jet_ai.taxi_to_takeoff = false;
        self.aircraft.jet_ai.takeoff_runway_start = None;
        self.aircraft.jet_ai.takeoff_waited_for_taxi = false;
    }

    pub fn jet_should_transfer_runway(&self, now: u32) -> bool {
        if !self.aircraft.jet_ai.takeoff_in_progress {
            return false;
        }
        if self.aircraft.jet_ai.takeoff_pause_armed {
            return now >= self.aircraft.jet_ai.takeoff_pause_transfer;
        }
        true
    }

    /// C++ idle / reload empty-clip RTB + idle timer + sneaky persist + lockon.
    #[cfg(test)]
    pub fn tick_jet_ai_update(&mut self, now: u32) -> JetAiTickAction {
        self.tick_jet_ai_update_in(now, None)
    }

    pub(crate) fn tick_jet_ai_update_in(
        &mut self,
        now: u32,
        locomotors: Option<&LocomotorStore>,
    ) -> JetAiTickAction {
        if !(self.is_kind_of(KindOf::Aircraft) || self.identity.object_type == ObjectType::Aircraft) {
            return JetAiTickAction::None;
        }
        if !self.jet_allows_air_loco() {
            self.apply_taxiing_locomotor_set_for_surfaces_in(0, locomotors);
        }
        if self.aircraft.jet_ai.afterburners_on {
            let _ = self.enable_jet_afterburners(true);
        }
        let taking_off = self.aircraft.jet_ai.takeoff_in_progress;
        let _ = self.tick_jet_takeoff_lift_in(now, locomotors);
        self.stamp_jet_exhaust();
        if self.aircraft.jet_ai.untargetable_expire_frame != 0
            && now >= self.aircraft.jet_ai.untargetable_expire_frame
        {
            self.aircraft.jet_ai.untargetable_expire_frame = 0;
        }
        self.position_jet_lockon(now);

        if self.status.attacking {
            let persist = self.jet_attackers_miss_persist_frames();
            if persist > 0 {
                self.aircraft.jet_ai.attackers_miss_expire_frame = now.saturating_add(persist);
            }
        } else if self.aircraft.jet_ai.attackers_miss_expire_frame != 0
            && now >= self.aircraft.jet_ai.attackers_miss_expire_frame
        {
            self.aircraft.jet_ai.attackers_miss_expire_frame = 0;
        }
        self.tick_jet_attack_locomotor(now, locomotors);

        // The projected Idle state hides the active circling machine.
        if self.jet_circling_dead_airfield() {
            self.aircraft.jet_ai.return_to_base_frame = 0;
            return JetAiTickAction::None;
        }

        // JetAIUpdate::update reissues the deferred command when the
        // takeoff state exits. A guard order retains its guard position, so
        // the ordinary idle predicate below will never select that command.
        if self.aircraft.jet_ai.taxi_to_takeoff || self.aircraft.jet_ai.takeoff_in_progress {
            return JetAiTickAction::None;
        }
        if taking_off
            && self.aircraft.jet_ai.has_pending_command
            && self.aircraft.jet_ai.pending_resume != HostJetPendingResume::None
        {
            return JetAiTickAction::ResumePending;
        }

        let airborne = self.status.airborne_target
            && self.transit.contained_by.is_none()
            && !matches!(
                self.ai_state(),
                AIState::Docked | AIState::Docking | AIState::Entering
            );
        if !airborne {
            self.aircraft.jet_ai.return_to_base_frame = 0;
            if self.aircraft.jet_ai.has_pending_command
                && self.aircraft.jet_ai.pending_resume == HostJetPendingResume::AiIdle
                && !self.aircraft.jet_ai.takeoff_in_progress
                && !self.aircraft.jet_ai.landing_in_progress
                && self.airfield_rearm_ready_frame().is_none()
                && matches!(self.ai_state(), AIState::Idle | AIState::Docked)
                && !self.needs_return_to_base_rearm()
            {
                return JetAiTickAction::ResumePending;
            }
            if self.transit.contained_by.is_some() {
                self.aircraft.jet_ai.landing_in_progress = false;
                if self.aircraft.jet_ai.has_pending_command
                    && self.aircraft.jet_ai.pending_resume != HostJetPendingResume::None
                    && !self.needs_return_to_base_rearm()
                    && self.airfield_rearm_ready_frame().is_none()
                {
                    return JetAiTickAction::ResumePending;
                }
            }
            return JetAiTickAction::None;
        }

        // C++ arms the idle RTB timer only under AIUpdateInterface::isIdle()
        // (JetAIUpdate.cpp:1831, 1888): an attacking jet is not idle, so its
        // timer is cleared by the non-idle branch (JetAIUpdate.cpp:1899) and
        // never armed mid-attack.
        let idle = matches!(self.ai_state(), AIState::Idle)
            && !self.status.attacking
            && self.targeting.target.is_none()
            && !self.is_hunting()
            && self.active_guard_position().is_none()
            && self.active_guard_target().is_none();

        if idle {
            if self.is_out_of_special_reload_ammo(now) {
                self.aircraft.jet_ai.return_to_base_frame = 0;
                return JetAiTickAction::ReturnToBase;
            }
            if self.aircraft.jet_ai.has_pending_command
                && self.aircraft.jet_ai.pending_resume != HostJetPendingResume::None
            {
                return JetAiTickAction::ResumePending;
            }
            if self.aircraft.jet_ai.return_to_base_frame != 0 && now >= self.aircraft.jet_ai.return_to_base_frame {
                self.aircraft.jet_ai.return_to_base_frame = 0;
                return JetAiTickAction::ReturnToBase;
            }
            if self.aircraft.jet_ai.return_to_base_frame == 0 {
                let idle_time = self.jet_return_to_base_idle_frames();
                if idle_time > 0 {
                    self.aircraft.jet_ai.return_to_base_frame = now.saturating_add(idle_time);
                }
            }
            return JetAiTickAction::None;
        }

        self.aircraft.jet_ai.return_to_base_frame = 0;
        if self.aircraft.jet_ai.allow_interrupt_for_reload && self.is_out_of_special_reload_ammo(now) {
            self.aircraft.jet_ai.has_pending_command = true;
            if self.aircraft.jet_ai.pending_resume == HostJetPendingResume::None {
                self.aircraft.jet_ai.pending_resume =
                    if self.is_hunting() || matches!(self.ai_state(), AIState::Patrolling) {
                        HostJetPendingResume::Hunt
                    } else if matches!(self.ai_state(), AIState::GuardingObject) {
                        HostJetPendingResume::GuardObject
                    } else if matches!(self.ai_state(), AIState::GuardRetaliating) {
                        HostJetPendingResume::GuardRetaliate
                    } else {
                        HostJetPendingResume::GuardArea
                    };
            }
            self.aircraft.jet_ai.allow_interrupt_for_reload = false;
            return JetAiTickAction::ReturnToBase;
        }
        JetAiTickAction::None
    }

    fn position_jet_lockon(&mut self, now: u32) {
        self.aircraft.jet_ai.lockon_tick_pending = false;
        let lockon_time = self.jet_lockon_time_frames();
        if self.aircraft.jet_ai.untargetable_expire_frame == 0 || lockon_time == 0 {
            self.aircraft.jet_ai.lockon_pos = None;
            self.aircraft.jet_ai.lockon_tick_pending = false;
            return;
        }
        let remaining = self.aircraft.jet_ai.untargetable_expire_frame.wrapping_sub(now);
        let elapsed = lockon_time.wrapping_sub(remaining);
        let (initial_dist, angle_spin, frequency, blinky) = self
            .jet_ai_data()
            .map(|data| {
                (
                    data.lockon_initial_dist,
                    data.lockon_angle_spin,
                    data.lockon_freq,
                    data.lockon_blinky,
                )
            })
            .unwrap_or((
                STEALTH_FIGHTER_LOCKON_INITIAL_DIST,
                STEALTH_FIGHTER_LOCKON_ANGLE_SPIN,
                STEALTH_FIGHTER_LOCKON_FREQ,
                true,
            ));
        let owner = self.get_position();
        let final_dist = (*self.geometry_info()).bounding_circle_radius();
        let frac = remaining as f32 / lockon_time.max(1) as f32;
        let dist = final_dist + (initial_dist - final_dist) * frac;
        let angle = angle_spin * frac;
        let mut pos = owner;
        pos.x += angle.p_cos() * dist;
        pos.z += angle.p_sin() * dist;
        self.aircraft.jet_ai.lockon_pos = Some([pos.x, pos.y, pos.z]);

        let elapsed_prev = elapsed.wrapping_sub(1);
        let elapsed_time_sum_prev = 0.5 * (elapsed_prev as f32) * (elapsed as f32);
        let elapsed_time_sum_curr = elapsed_time_sum_prev + elapsed as f32;
        let factor = frequency / lockon_time.max(1) as f32;
        let last_phase = ((factor * elapsed_time_sum_prev) as i32 & 1) != 0;
        let this_phase = ((factor * elapsed_time_sum_curr) as i32 & 1) != 0;
        if last_phase && !this_phase {
            self.aircraft.jet_ai.lockon_tick_pending = true;
            if blinky {
                self.aircraft.jet_ai.lockon_hidden = false;
            }
        } else if blinky {
            self.aircraft.jet_ai.lockon_hidden = true;
        }
    }

    pub fn take_jet_lockon_tick(&mut self) -> bool {
        let pending = self.aircraft.jet_ai.lockon_tick_pending;
        self.aircraft.jet_ai.lockon_tick_pending = false;
        pending
    }

    pub fn apply_pending_jet_resume(&mut self, frame: u32, audio: &mut crate::game_logic::ObjectAudio<'_>) {
        let resume = self.aircraft.jet_ai.pending_resume;
        self.aircraft.jet_ai.has_pending_command = false;
        self.aircraft.jet_ai.pending_resume = HostJetPendingResume::None;
        match resume {
            HostJetPendingResume::None | HostJetPendingResume::AiIdle => {}
            HostJetPendingResume::GuardArea => {
                self.set_hunting(false);
                self.set_ai_state(AIState::GuardingArea, frame, audio);
                self.aircraft.jet_ai.allow_interrupt_for_reload = true;
            }
            HostJetPendingResume::GuardObject => {
                self.set_hunting(false);
                self.set_ai_state(AIState::GuardingObject, frame, audio);
                self.aircraft.jet_ai.allow_interrupt_for_reload = true;
            }
            HostJetPendingResume::Hunt => {
                self.set_hunting(true);
                self.set_auto_acquire_when_idle(true);
                self.set_ai_state(AIState::Patrolling, frame, audio);
                self.aircraft.jet_ai.allow_interrupt_for_reload = true;
            }
            HostJetPendingResume::GuardRetaliate => {
                self.set_hunting(false);
                self.set_ai_state(AIState::GuardRetaliating, frame, audio);
                self.aircraft.jet_ai.allow_interrupt_for_reload = true;
            }
            // World-owned orders require live object, path or runway checks.
            HostJetPendingResume::EnterOrRepair
            | HostJetPendingResume::AttackObject { .. }
            | HostJetPendingResume::MoveTo(_) => {}
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JetAiTickAction {
    None,
    ReturnToBase,
    ResumePending,
}
