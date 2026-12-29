//! C++ `StealthUpdate` / `StealthUpdateModuleData`
//! (GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Update/StealthUpdate.cpp,
//! GeneralsMD/Code/GameEngine/Include/GameLogic/Module/StealthUpdate.h).
//!
//! The module data is parsed once into the `ThingTemplate` from the authored
//! `Behavior = StealthUpdate` block. Every per-object stealth decision reads
//! that data; no template name selects stealth behavior. The per-object
//! runtime state is the C++ `m_stealthAllowedFrame` / `m_detectionExpiresFrame`
//! / `m_nextBlackMarketCheckFrame` / `m_pulsePhase` members and the
//! `OBJECT_STATUS_CAN_STEALTH` bit (`Object::innate_stealth`).

use super::*;
use crate::assets::ini_parser::BehaviorModuleDefinition;
use game_engine::common::ini::INI;

/// Parse one authored `Behavior = StealthUpdate` block with the C++
/// field parsers (StealthUpdate.cpp:72-104). A malformed value keeps the
/// constructor default, as an INI parse failure leaves the field untouched.
pub(crate) fn stealth_update_from_module(module: &BehaviorModuleDefinition) -> StealthUpdateData {
    let mut data = StealthUpdateData::default();
    let field = |name: &str| {
        module
            .attribute(name)
            .map(|value| value.split(';').next().unwrap_or_default().trim())
            .filter(|value| !value.is_empty())
    };
    let first = |name: &str| field(name).and_then(|value| value.split_whitespace().next());
    if let Some(v) = first("StealthDelay").and_then(|v| INI::parse_duration_unsigned_int(v).ok()) {
        data.stealth_delay_frames = v;
    }
    if let Some(v) = first("MoveThresholdSpeed").and_then(|v| INI::parse_velocity_real(v).ok()) {
        data.move_threshold_speed = v;
    }
    if let Some(v) = field("StealthForbiddenConditions").and_then(StealthForbiddenConditions::parse) {
        data.forbidden_conditions = v;
    }
    if let Some(v) = field("HintDetectableConditions") {
        use generals_sim::object::ObjectStatusMaskType as Mask;
        for token in v.split_whitespace() {
            if token.eq_ignore_ascii_case("IS_FIRING_WEAPON") {
                data.hint_detectable_status |= Mask::IS_FIRING_WEAPON.bits();
            } else if token.eq_ignore_ascii_case("USING_ABILITY") {
                data.hint_detectable_status |= Mask::IS_USING_ABILITY.bits();
            }
        }
    }
    if let Some(v) = field("RequiredStatus")
        .and_then(crate::game_logic::host_temporary_weapon_behavior::parse_cxx_object_status_mask)
    {
        data.required_status = v.0;
    }
    if let Some(v) = field("ForbiddenStatus")
        .and_then(crate::game_logic::host_temporary_weapon_behavior::parse_cxx_object_status_mask)
    {
        data.forbidden_status = v.0;
    }
    if let Some(v) = first("FriendlyOpacityMin").and_then(|v| INI::parse_percent_to_real(v).ok()) {
        data.friendly_opacity_min = v;
    }
    if let Some(v) = first("FriendlyOpacityMax").and_then(|v| INI::parse_percent_to_real(v).ok()) {
        data.friendly_opacity_max = v;
    }
    if let Some(v) = first("PulseFrequency").and_then(|v| INI::parse_duration_unsigned_int(v).ok()) {
        data.pulse_frames = v;
    }
    if let Some(v) = first("DisguiseTransitionTime").and_then(|v| INI::parse_duration_unsigned_int(v).ok()) {
        data.disguise_transition_frames = v;
    }
    if let Some(v) = first("DisguiseRevealTransitionTime").and_then(|v| INI::parse_duration_unsigned_int(v).ok()) {
        data.disguise_reveal_transition_frames = v;
    }
    let flag = |name: &str| first(name).and_then(|v| INI::parse_bool(v).ok());
    if let Some(v) = flag("DisguisesAsTeam") {
        data.disguises_as_team = v;
    }
    if let Some(v) = first("RevealDistanceFromTarget").and_then(|v| INI::parse_real(v).ok()) {
        data.reveal_distance_from_target = v;
    }
    if let Some(v) = flag("OrderIdleEnemiesToAttackMeUponReveal") {
        data.order_idle_enemies_to_attack_me_upon_reveal = v;
    }
    if let Some(v) = flag("InnateStealth") {
        data.innate_stealth = v;
    }
    if let Some(v) = flag("UseRiderStealth") {
        data.use_rider_stealth = v;
    }
    if let Some(v) = first("BlackMarketCheckDelay").and_then(|v| INI::parse_duration_unsigned_int(v).ok()) {
        data.black_market_check_frames = v;
    }
    if let Some(v) = flag("GrantedBySpecialPower") {
        data.granted_by_special_power = v;
    }
    data
}

/// Inputs to C++ `StealthUpdate::allowedToStealth` that live outside the
/// stealthing Object (StealthUpdate.cpp:234-401).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct StealthWorldFacts {
    /// `m_stealthLevel` of the stealth owner (the first rider under
    /// `UseRiderStealth`, else this Object).
    pub flags: StealthForbiddenConditions,
    /// The stealth owner holds `OBJECT_STATUS_CAN_STEALTH`.
    pub owner_can_stealth: bool,
    /// The due `NO_BLACK_MARKET` check (`m_nextBlackMarketCheckFrame < now`)
    /// found no live `KINDOF_FS_BLACK_MARKET` of the controlling player
    /// (`isBlackMarket`). A check that is not due never blocks.
    pub black_market_missing: bool,
    /// Contained by a container whose contain is not garrisonable.
    pub contained_by_non_garrisonable: bool,
    /// `isPassengerAllowedToFire() && isAnyRiderAttacking()` on this Object's contain.
    pub riders_attacking: bool,
}

impl Object {
    /// C++ `Object::getStealth()` reads the actual admitted module.
    pub fn stealth_update_data(&self) -> Option<&StealthUpdateData> {
        self.thing.template.stealth.stealth_update.as_ref()
    }

    /// C++ `StealthUpdate::canDisguise()` (`m_teamDisguised`, the authored
    /// `DisguisesAsTeam`).
    pub fn stealth_can_disguise(&self) -> bool {
        self.stealth_update_data()
            .is_some_and(|data| data.disguises_as_team)
    }

    /// C++ `StealthUpdate` constructor (StealthUpdate.cpp:107-147).
    pub(crate) fn construct_stealth_update(
        &mut self,
        now: u32,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) {
        let Some(data) = self.stealth_update_data().copied() else {
            return;
        };
        self.sensors.stealth_update.allowed_frame = now.wrapping_add(data.stealth_delay_frames);
        self.sensors.stealth_update.pulse_phase_rate = super::STEALTH_UPDATE_PULSE_PHASE_RATE;
        self.sensors.stealth_update.pulse_phase = client_random.next_real(0.0, std::f32::consts::PI);
        self.sensors.stealth_update.enabled = !data.disguises_as_team;
        self.sensors.concealment.stealth_update_awake = !data.granted_by_special_power;
        if data.innate_stealth {
            self.sensors.concealment.innate_stealth = true;
        }
    }

    /// C++ `StealthUpdate::getFriendlyOpacity` (`FriendlyOpacityMin`), the
    /// module-data default without a module.
    pub fn stealth_friendly_opacity_min(&self) -> f32 {
        self.stealth_update_data()
            .map_or(StealthUpdateData::default().friendly_opacity_min, |d| d.friendly_opacity_min)
    }

    /// StealthUpdate `FriendlyOpacityMax`, the module-data default without a module.
    pub fn stealth_friendly_opacity_max(&self) -> f32 {
        self.stealth_update_data()
            .map_or(StealthUpdateData::default().friendly_opacity_max, |d| d.friendly_opacity_max)
    }

    /// Whether the enabled module is awake in the update scheduler.
    pub(crate) fn stealth_update_runs(&self) -> bool {
        self.sensors.stealth_update.enabled && self.sensors.concealment.stealth_update_awake
    }

    /// C++ `Weapon::getLastShotFrame() >= now - 1` for `slot`.
    fn fired_slot_since_last_frame(&self, slot: u8, now: u32) -> bool {
        self.armament.slot(slot)
            .is_some_and(|weapon| weapon.last_fire_frame >= now.wrapping_sub(1))
    }

    /// C++ `StealthUpdate::allowedToStealth` (StealthUpdate.cpp:234-401) for
    /// this Object; `facts` carries the stealth owner and contain inputs.
    pub(crate) fn allowed_to_stealth(
        &self,
        data: &StealthUpdateData,
        facts: StealthWorldFacts,
        now: u32,
    ) -> bool {
        type C = StealthForbiddenConditions;
        let flags = facts.flags;
        let firing = self.status.is_firing_weapon;
        if flags.intersects(C::ATTACKING) && firing {
            return false;
        }
        if flags.intersects(C::USING_ABILITY) && self.status.using_ability {
            return false;
        }
        if flags.intersects(C::NO_BLACK_MARKET) && facts.black_market_missing {
            return false;
        }
        if !facts.owner_can_stealth {
            return false;
        }
        if flags.intersects(C::TAKING_DAMAGE) && self.stealth_taking_non_healing_damage(now) {
            return false;
        }
        if data.required_status != 0 || data.forbidden_status != 0 {
            let statuses = self.structure_topple_status_mask().bits();
            if statuses & data.required_status != data.required_status
                || statuses & data.forbidden_status != 0
            {
                return false;
            }
        }
        if flags.intersects(C::FIRING_WEAPON) && firing {
            if flags.contains(C::FIRING_WEAPON) {
                return false;
            }
            for (flag, slot) in [(C::FIRING_PRIMARY, 0), (C::FIRING_SECONDARY, 1), (C::FIRING_TERTIARY, 2)] {
                if flags.intersects(flag) && self.fired_slot_since_last_frame(slot, now) {
                    return false;
                }
            }
        }
        if facts.contained_by_non_garrisonable {
            return false;
        }
        if flags.intersects(C::RIDERS_ATTACKING) && facts.riders_attacking {
            return false;
        }
        if flags.intersects(C::MOVING) {
            // INI and saved module data store distance per tick. Compare
            // against world speed, including vertical motion and sliding.
            let limit = data.move_threshold_speed * generals_sim::time::LOGIC_FRAMES_PER_SECOND;
            if self.physical_velocity().length() > limit {
                return false;
            }
        }
        !self.core.script_unstealthed
    }

    /// C++ `StealthUpdate::update` cloak branch (StealthUpdate.cpp:717-752):
    /// cloak once `m_stealthAllowedFrame` has passed while allowed; otherwise
    /// roll `m_stealthAllowedFrame = now + stealthDelay` and drop STEALTHED.
    pub(crate) fn apply_stealth_allowed(&mut self, now: u32, allowed: bool, stealth_delay: u32) {
        if allowed {
            if self.sensors.stealth_update.allowed_frame > now {
                return;
            }
            self.set_status_stealthed(true);
        } else {
            self.sensors.stealth_update.allowed_frame = now.wrapping_add(stealth_delay);
            self.set_status_stealthed(false);
        }
    }

    /// C++ `StealthUpdate::markAsDetected` (StealthUpdate.cpp:846-891)
    /// detection timer: `numFrames == 0` assigns `now + stealthDelay`,
    /// otherwise the later of the current expiry and `now + numFrames`.
    /// Removes a disguise first.
    pub(crate) fn mark_as_detected_for(&mut self, now: u32, num_frames: u32, stealth_delay: u32) {
        if self.is_disguised() {
            self.clear_disguise();
        }
        if num_frames == 0 {
            self.sensors.stealth_update.detection_expires_frame = now.wrapping_add(stealth_delay);
        } else if self.sensors.stealth_update.detection_expires_frame < now.wrapping_add(num_frames) {
            self.sensors.stealth_update.detection_expires_frame = now.wrapping_add(num_frames);
        }
    }
}
