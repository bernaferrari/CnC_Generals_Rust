//! Receiving audio request admission and original-authored voice resolution.
//! The application queues explicit accepted requests; it never registers as
//! a process-global Core GameplayAudioDispatch sink.

use crate::game_logic::{ThingTemplate, thing::ReceivingClientTemplate};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::thing::thing_template::ThingTemplateAudioType as Audio;
use std::borrow::Cow;
#[cfg(test)]
use std::cell::RefCell;
use std::collections::HashMap;

/// C++ `pickAndPlayUnitVoiceResponse` slot (`CommandXlat.cpp:311-635`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnitVoiceSlot {
    /// ThingTemplate `VoiceSelect`.
    Select,
    /// ThingTemplate `VoiceMove`.
    Move,
    /// ThingTemplate `VoiceAttack`.
    Attack,
    /// ThingTemplate `VoiceAttackAir`.
    AttackAir,
    /// ThingTemplate `VoiceGuard`.
    Guard,
    /// Per-unit `VoiceEnter` (MSG_ENTER never reads fixed TTAUDIO_voiceEnter).
    Enter,
    /// Per-unit `VoiceEnterHostile`.
    EnterHostile,
    /// Per-unit `VoiceGarrison` (MSG_ENTER never reads TTAUDIO_voiceGarrison).
    Garrison,
    /// Per-unit `VoiceGetHealed`.
    GetHealed,
    /// Per-unit `VoiceUnload`.
    Unload,
    /// Per-unit `VoiceCrush`.
    Crush,
    /// Per-unit `VoiceSupply`.
    Supply,
    /// Per-unit `VoiceRepair`.
    Repair,
    /// Per-unit `VoiceBuildResponse`.
    BuildResponse,
    /// Per-unit `VoiceSnipePilot` (MSG_DO_WEAPON_AT_OBJECT DAMAGE_KILLPILOT).
    SnipePilot,
    /// ThingTemplate `VoiceCreated`.
    Created,
    /// Per-unit `VoiceCreate` (first of a production batch).
    Create,
    /// Per-unit `VoiceCombatDrop` (MSG_COMBATDROP_AT_*).
    CombatDrop,
    /// Per-unit `VoiceHackInternet` (MSG_INTERNET_HACK).
    HackInternet,
    /// Per-unit `VoiceSalvage` (MSG_DO_SALVAGE when valid).
    Salvage,
    /// Per-unit `VoiceClearBuilding` (DAMAGE_SURRENDER vs structure).
    ClearBuilding,
    /// Per-unit `VoiceSubdue` (DAMAGE_SURRENDER vs non-structure).
    Subdue,
    /// Per-unit `VoiceDisarm` (DAMAGE_DISARM mine clear).
    Disarm,
    /// Per-unit `VoiceMelee` (MSG_DO_WEAPON_AT_OBJECT DAMAGE_MELEE).
    Melee,
    /// Per-unit `VoiceFlameLocation` (non-primary DAMAGE_FLAME ground fire).
    FlameLocation,
    /// Per-unit `VoicePoisonLocation` (non-primary DAMAGE_POISON ground fire).
    PoisonLocation,
    /// Per-unit `VoiceFireRocketPods` (ComancheRocketPodWeapon at location).
    FireRocketPods,
    /// Per-unit `VoicePrimaryWeaponMode` (MSG_SWITCH_WEAPONS PRIMARY).
    PrimaryWeaponMode,
    /// Per-unit `VoiceSecondaryWeaponMode` (MSG_SWITCH_WEAPONS SECONDARY).
    SecondaryWeaponMode,
    /// Per-unit `VoiceTertiaryWeaponMode` (MSG_SWITCH_WEAPONS TERTIARY).
    TertiaryWeaponMode,
    /// Per-unit `VoiceBombard` (MSG_DO_FORCE_ATTACK_GROUND when valid).
    Bombard,
    /// ThingTemplate `VoiceTaskComplete` (SpecialAbilityUpdate pack-complete default).
    TaskComplete,
    CaptureBuildingComplete,
    DisableVehicleComplete,
    StealCashComplete,
}

/// A fixed array field and a UnitSpecificSounds entry can share a name.
/// Only the source selected by the original accessor may supply the event.
enum VoiceSource {
    Fixed(Audio, &'static str),
    PerUnit(&'static str),
    /// A missing cue lets the search continue to a later selected object.
    ConditionalPerUnit(&'static str),
}

impl UnitVoiceSlot {
    fn source(self) -> VoiceSource {
        use VoiceSource::{ConditionalPerUnit, Fixed, PerUnit};

        match self {
            Self::Select => Fixed(Audio::VoiceSelect, "VoiceSelect"),
            Self::Move => Fixed(Audio::VoiceMove, "VoiceMove"),
            Self::Attack => Fixed(Audio::VoiceAttack, "VoiceAttack"),
            Self::AttackAir => Fixed(Audio::VoiceAttackAir, "VoiceAttackAir"),
            Self::Guard => Fixed(Audio::VoiceGuard, "VoiceGuard"),
            Self::Enter => PerUnit("VoiceEnter"),
            Self::EnterHostile => PerUnit("VoiceEnterHostile"),
            Self::Garrison => PerUnit("VoiceGarrison"),
            Self::GetHealed => PerUnit("VoiceGetHealed"),
            Self::Unload => PerUnit("VoiceUnload"),
            Self::Crush => PerUnit("VoiceCrush"),
            Self::Supply => PerUnit("VoiceSupply"),
            Self::Repair => PerUnit("VoiceRepair"),
            Self::BuildResponse => PerUnit("VoiceBuildResponse"),
            Self::SnipePilot => ConditionalPerUnit("VoiceSnipePilot"),
            Self::Created => Fixed(Audio::VoiceCreated, "VoiceCreated"),
            Self::Create => PerUnit("VoiceCreate"),
            Self::CombatDrop => PerUnit("VoiceCombatDrop"),
            Self::HackInternet => PerUnit("VoiceHackInternet"),
            Self::Salvage => ConditionalPerUnit("VoiceSalvage"),
            Self::ClearBuilding => ConditionalPerUnit("VoiceClearBuilding"),
            Self::Subdue => ConditionalPerUnit("VoiceSubdue"),
            Self::Disarm => ConditionalPerUnit("VoiceDisarm"),
            Self::Melee => ConditionalPerUnit("VoiceMelee"),
            Self::FlameLocation => ConditionalPerUnit("VoiceFlameLocation"),
            Self::PoisonLocation => ConditionalPerUnit("VoicePoisonLocation"),
            Self::FireRocketPods => ConditionalPerUnit("VoiceFireRocketPods"),
            Self::PrimaryWeaponMode => PerUnit("VoicePrimaryWeaponMode"),
            Self::SecondaryWeaponMode => PerUnit("VoiceSecondaryWeaponMode"),
            Self::TertiaryWeaponMode => PerUnit("VoiceTertiaryWeaponMode"),
            Self::Bombard => PerUnit("VoiceBombard"),
            Self::CaptureBuildingComplete => PerUnit("VoiceCaptureBuildingComplete"),
            Self::DisableVehicleComplete => PerUnit("VoiceDisableVehicleComplete"),
            Self::StealCashComplete => PerUnit("VoiceStealCashComplete"),
            Self::TaskComplete => Fixed(Audio::VoiceTaskComplete, "VoiceTaskComplete"),
        }
    }

    /// INI key used for template-owned variation memory.
    pub fn ini_key(self) -> &'static str {
        match self.source() {
            VoiceSource::Fixed(_, key)
            | VoiceSource::PerUnit(key)
            | VoiceSource::ConditionalPerUnit(key) => key,
        }
    }

    /// CommandXlat binds skip slots and base voices before checking validity.
    pub(super) fn accepts_silence(self) -> bool {
        !matches!(self.source(), VoiceSource::ConditionalPerUnit(_))
    }

    /// A live object's definition is authoritative even when the cue is silent.
    pub(super) fn admitted(self, template: &ThingTemplate) -> Option<&str> {
        let receiving = template.draw.receiving_client_template.as_ref()?;
        match self.source() {
            VoiceSource::Fixed(field, _) => {
                let name = receiving.audio_event(field)?.get_event_name();
                (!name.is_empty()).then_some(name)
            }
            VoiceSource::PerUnit(key) | VoiceSource::ConditionalPerUnit(key) => {
                per_unit_event(receiving, key)
            }
        }
    }

    /// Only standalone test objects without an admitted definition use fixture names.
    pub(super) fn resolve(self, template: &ThingTemplate) -> Option<Cow<'_, str>> {
        #[cfg(test)]
        if template.draw.receiving_client_template.is_none() {
            return resolve_unit_voice_event(&template.name, self).map(Cow::Owned);
        }
        self.admitted(template).map(Cow::Borrowed)
    }
}

#[cfg(test)]
#[derive(Default)]
struct AudioDispatchOverrides {
    template_voice: HashMap<(String, UnitVoiceSlot), String>,
    per_unit_sound: HashMap<(String, String), String>,
    initiate_sound: HashMap<String, String>,
}

// Standalone audio fixtures set and read their overrides on the test thread.
#[cfg(test)]
thread_local! {
    static AUDIO_DISPATCH_OVERRIDES: RefCell<AudioDispatchOverrides> = RefCell::default();
}

fn per_unit_event<'a>(receiving: &'a ReceivingClientTemplate, key: &str) -> Option<&'a str> {
    receiving
        .per_unit_sound_event(key)
        .filter(|name| !name.is_empty())
}

/// Resolve the object's own UnitSpecificSounds without a name-based fallback.
pub(super) fn resolve_admitted_per_unit_sound<'a>(
    template: &'a ThingTemplate,
    key: &str,
) -> Option<&'a str> {
    per_unit_event(template.draw.receiving_client_template.as_ref()?, key)
}

pub(crate) fn resolve_receiving_per_unit_sound(
    template: &ThingTemplate,
    key: &str,
) -> Option<String> {
    #[cfg(test)]
    if template.draw.receiving_client_template.is_none() {
        return resolve_per_unit_sound(&template.name, key);
    }
    resolve_admitted_per_unit_sound(template, key).map(str::to_owned)
}

/// Test hook: bind a ThingTemplate INI event without loading Object.ini.
#[cfg(test)]
pub fn set_test_template_voice(
    template_name: &str,
    slot: UnitVoiceSlot,
    event_name: impl Into<String>,
) {
    let event_name = event_name.into();
    AUDIO_DISPATCH_OVERRIDES.with_borrow_mut(|overrides| {
        if matches!(slot.source(), VoiceSource::Fixed(..)) {
            overrides
                .template_voice
                .insert((template_name.to_owned(), slot), event_name);
        } else {
            overrides.per_unit_sound.insert(
                (template_name.to_owned(), slot.ini_key().to_owned()),
                event_name,
            );
        }
    });
}

#[cfg(test)]
pub fn clear_test_template_voices() {
    AUDIO_DISPATCH_OVERRIDES.with_borrow_mut(|overrides| {
        overrides.template_voice.clear();
        overrides.per_unit_sound.clear();
        overrides.initiate_sound.clear();
    });
}

/// Test hook: ThingTemplate `UnitSpecificSounds` key without loading Object.ini.
#[cfg(test)]
pub fn set_test_per_unit_sound(template_name: &str, key: &str, event_name: impl Into<String>) {
    let event_name = event_name.into();
    AUDIO_DISPATCH_OVERRIDES.with_borrow_mut(|overrides| {
        overrides
            .per_unit_sound
            .insert((template_name.to_owned(), key.to_owned()), event_name);
    });
}

/// C++ `ThingTemplate::getPerUnitSound(key)` — building UnderConstruction, etc.
#[cfg(test)]
pub fn resolve_per_unit_sound(template_name: &str, key: &str) -> Option<String> {
    if let Some(event) = AUDIO_DISPATCH_OVERRIDES.with_borrow(|overrides| {
        overrides
            .per_unit_sound
            .get(&(template_name.to_owned(), key.to_owned()))
            .cloned()
    }) {
        return (!event.is_empty()).then_some(event);
    }
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let template = guard.as_ref()?.find_effective_template(template_name)?;
    let name = template
        .get_per_unit_sound(&key.to_owned())?
        .get_event_name();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Test hook: SpecialPower / SpecialAbility `InitiateSound`.
#[cfg(test)]
pub fn set_test_initiate_sound(power_key: &str, event_name: impl Into<String>) {
    let event_name = event_name.into();
    AUDIO_DISPATCH_OVERRIDES.with_borrow_mut(|overrides| {
        overrides.initiate_sound.insert(power_key.to_owned(), event_name);
    });
}

/// C++ `spmInterface->getInitiateSound()` (CommandXlat.cpp:637-651).
pub fn resolve_special_power_initiate_sound(
    _power_key: &str,
    module_sound: Option<&str>,
) -> Option<String> {
    #[cfg(test)]
    if let Some(over) = AUDIO_DISPATCH_OVERRIDES.with_borrow(|overrides| {
        overrides.initiate_sound.get(_power_key).cloned()
    }) {
        if over.is_empty() {
            return None;
        }
        return Some(over);
    }
    let name = module_sound?.split_whitespace().next()?.trim_matches('"');
    (!name.is_empty() && !name.eq_ignore_ascii_case("None")).then(|| name.to_owned())
}

/// Resolve the fixture equivalent of the exact C++ template accessor.
#[cfg(test)]
pub fn resolve_unit_voice_event(template_name: &str, slot: UnitVoiceSlot) -> Option<String> {
    let field = match slot.source() {
        VoiceSource::PerUnit(key) | VoiceSource::ConditionalPerUnit(key) => {
            return resolve_per_unit_sound(template_name, key);
        }
        VoiceSource::Fixed(field, _) => field,
    };
    if let Some(event) = AUDIO_DISPATCH_OVERRIDES.with_borrow(|overrides| {
        overrides
            .template_voice
            .get(&(template_name.to_owned(), slot))
            .cloned()
    }) {
        return (!event.is_empty()).then_some(event);
    }
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let template = guard.as_ref()?.find_effective_template(template_name)?;
    let name = template.audio_event(field)?.get_event_name();
    (!name.is_empty()).then(|| name.to_owned())
}

/// C++ MSG_ENTER voice upgrade (`CommandXlat.cpp:331-371`).
pub fn enter_voice_slot(
    target_is_heal_pad: bool,
    target_is_structure: bool,
    enemies: bool,
    allies: bool,
) -> UnitVoiceSlot {
    if target_is_heal_pad {
        UnitVoiceSlot::GetHealed
    } else if target_is_structure {
        if enemies {
            UnitVoiceSlot::EnterHostile
        } else {
            UnitVoiceSlot::Garrison
        }
    } else if !allies {
        UnitVoiceSlot::EnterHostile
    } else {
        UnitVoiceSlot::Enter
    }
}

/// One selected unit's current / commanded weapon for attack-voice upgrade:
/// the Object's own `Weapon` (`getCurrentWeapon` / `getWeaponInWeaponSlot`).
pub struct AttackVoiceWeapon<Name = String> {
    pub name: Name,
    pub damage: crate::game_logic::combat::DamageType,
    pub slot: generals_sim::weapon::WeaponSlotType,
}

/// C++ `CommandXlat.cpp:511-627` — upgrade VoiceAttack / VoiceAttackAir from the
/// weapon's own `getDamageType()`.
///
/// `skip` is C++ `skip=true` (first specialty wins). Location DISARM / FLAME / POISON
/// keep scanning.
pub fn specialty_attack_voice_upgrade(
    weapon: &AttackVoiceWeapon<impl AsRef<str>>,
    target_is_structure: bool,
    specialty_weapon: bool,
    at_location: bool,
) -> Option<(UnitVoiceSlot, bool)> {
    use crate::game_logic::combat::DamageType;
    use generals_sim::weapon::WeaponSlotType::Primary;

    if at_location {
        return match weapon.damage {
            DamageType::Surrender => None,
            DamageType::Disarm => Some((UnitVoiceSlot::Disarm, false)),
            DamageType::Flame if weapon.slot != Primary => {
                Some((UnitVoiceSlot::FlameLocation, false))
            }
            DamageType::Toxin if weapon.slot != Primary => {
                Some((UnitVoiceSlot::PoisonLocation, false))
            }
            DamageType::Flame | DamageType::Toxin => None,
            _ if weapon.name.as_ref() == "ComancheRocketPodWeapon" => {
                Some((UnitVoiceSlot::FireRocketPods, true))
            }
            _ => None,
        };
    }

    match weapon.damage {
        DamageType::Surrender => {
            let slot = if target_is_structure {
                UnitVoiceSlot::ClearBuilding
            } else {
                UnitVoiceSlot::Subdue
            };
            Some((slot, true))
        }
        DamageType::Disarm => Some((UnitVoiceSlot::Disarm, true)),
        DamageType::KillPilot if specialty_weapon => Some((UnitVoiceSlot::SnipePilot, true)),
        DamageType::Melee if specialty_weapon => Some((UnitVoiceSlot::Melee, true)),
        _ => None,
    }
}

/// Walk selected weapons like `pickAndPlayUnitVoiceResponse` (`CommandXlat.cpp:294-568`).
pub fn pick_specialty_attack_voice<Name: AsRef<str>>(
    default: UnitVoiceSlot,
    weapons: impl IntoIterator<Item = AttackVoiceWeapon<Name>>,
    target_is_structure: bool,
    specialty_weapon: bool,
    at_location: bool,
) -> UnitVoiceSlot {
    let mut slot = default;
    for weapon in weapons {
        if let Some((upgraded, stop)) = specialty_attack_voice_upgrade(
            &weapon,
            target_is_structure,
            specialty_weapon,
            at_location,
        ) {
            slot = upgraded;
            if stop {
                break;
            }
        }
    }
    slot
}

/// True when the name is an invented host residual, not a Voice.ini event.
pub fn is_invented_unit_voice_name(name: &str) -> bool {
    matches!(
        name,
        "UnitVoiceSelect" | "UnitVoiceMove" | "UnitVoiceAttack" | "UnitMove"
    )
}

use game_engine::common::audio::{
    AudioEventInfo, AudioLocalityRelationship, AudioPriority, AudioType, ST_SHROUDED, ST_WORLD,
    should_play_locally_for_players, shrouded_positional_event_is_blocked,
};

/// Live-host snapshot for C++ shouldPlayLocally / canPlayNow (player path).
#[derive(Clone, Debug, Default)]
pub struct LiveAudioLocality {
    pub local_player_index: i32,
    pub local_player_active: bool,
    pub observer_look_at: Option<i32>,
    pub players: HashMap<i32, LiveAudioPlayer>,
    pub object_owners: HashMap<u32, i32>,
}

#[derive(Clone, Copy, Debug)]
pub struct LiveAudioPlayer {
    pub exists: bool,
    pub active: bool,
    pub has_default_team: bool,
    pub relationship_to_local: AudioLocalityRelationship,
}

/// A request whose runtime player/shroud admission was completed on its receiver.
/// Device delivery does not resolve world identities a second time.
#[derive(Debug, Clone)]
pub(crate) struct AdmittedAudioRequest {
    request: crate::game_logic::AudioEventRequest,
    locality: game_engine::common::audio::AudioSubmissionLocality,
    object: Option<AdmittedAudioObject>,
    pub(crate) acoustic_path: Option<AcousticPath>,
}

#[derive(Debug, Clone)]
pub(crate) struct AdmittedAudioObject {
    pub(crate) id: u32,
    pub(crate) receiving: Option<(std::sync::Arc<()>, glam::Vec3)>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AcousticPath {
    pub(crate) delay_ms: f32,
    pub(crate) transmission: f32,
}

impl crate::game_logic::GameLogic {
    pub(crate) fn acoustic_path(&self, from: glam::Vec3, ear: glam::Vec3) -> Option<AcousticPath> {
        if !self.rules.motion_rules.enhanced() || !from.is_finite() || !ear.is_finite() {
            return None;
        }
        let distance = ear.distance(from);
        if distance < 40. {
            return None;
        }
        let start = from + glam::Vec3::Y * 2.;
        let terrain = self.terrain_transmission(start, ear);
        let walls = self.blast_barriers(start, ear, |_| true).min(4);
        let transmission = terrain.sqrt() * 0.66_f32.powi(walls as i32);
        Some(AcousticPath {
            // Compress distance for RTS scale. Keep distant artillery within
            // one second of the flash even on the largest maps.
            delay_ms: ((distance - 40.) * 0.62).min(950.),
            transmission,
        })
    }
}

impl crate::game_logic::AudioEventRequest {
    /// A stop or mute transition changes the state of already-playing
    /// audio and must survive both shroud admission and replay seeking.
    pub(crate) fn is_playback_control(&self) -> bool {
        self.stop
            || matches!(
                self.event_type.as_str(),
                "MusicEnable" | "MusicDisable" | "WeaponFireLoopStop" | "AfterburnerStop"
            )
    }
}

impl AdmittedAudioRequest {
    /// A loop may have started during the skipped interval. Without its
    /// receipt, a by-name stop would silence a different unit's loop.
    pub(crate) fn retain_during_seek(&mut self) -> bool {
        if self.stop && self.object_id.is_some() {
            self.request.object_loop_stop_only = true;
        }
        self.is_playback_control()
    }

    /// Use the same captured object pose as playback, falling back to a
    /// fixed point only when the request has no live object binding.
    pub(crate) fn acoustic_origin(&self) -> Option<glam::Vec3> {
        self.object.as_ref()
            .and_then(|o| o.receiving.as_ref())
            .map(|(_, at)| *at)
            .or(self.position)
    }

    pub(crate) fn bind_receiving_object(
        &mut self,
        lookup: impl FnOnce(u32) -> Option<(std::sync::Arc<()>, glam::Vec3)>,
    ) {
        self.object = self.object.take().and_then(|object| {
            lookup(object.id).map(|receiving| AdmittedAudioObject {
                id: object.id,
                receiving: Some(receiving),
            })
        });
    }

    pub(crate) fn refresh_script_bus(
        &mut self,
        volumes: game_engine::common::audio::script_policy::ScriptAudioVolumes,
    ) {
        if let Some(policy) = &mut self.request.script_audio_policy {
            policy.volumes = volumes;
        }
    }

    pub(crate) fn into_request(self) -> crate::game_logic::AudioEventRequest {
        self.request
    }
    pub(crate) fn into_parts(
        self,
    ) -> (
        crate::game_logic::AudioEventRequest,
        game_engine::common::audio::AudioSubmissionLocality,
        Option<AdmittedAudioObject>,
    ) {
        (self.request, self.locality, self.object)
    }
}
impl std::ops::Deref for AdmittedAudioRequest {
    type Target = crate::game_logic::AudioEventRequest;
    fn deref(&self) -> &Self::Target {
        &self.request
    }
}
/// This adapter borrows only an immutable operation snapshot, never a World
/// hidden behind the native resolver's Send + Sync trait.
struct ReceivingLocalityFacts<'a>(Option<&'a LiveAudioLocality>);
impl game_engine::common::audio::AudioLocalityResolver for ReceivingLocalityFacts<'_> {
    fn get_local_player_index(&self) -> Option<i32> {
        self.0.map(|facts| facts.local_player_index)
    }
    fn get_observer_look_at_player_index(&self) -> Option<i32> {
        self.0.and_then(|facts| facts.observer_look_at)
    }
    fn is_player_active(&self, id: i32) -> bool {
        self.0
            .and_then(|facts| facts.players.get(&id))
            .is_some_and(|player| player.active)
    }
    fn player_exists(&self, id: i32) -> bool {
        self.0
            .and_then(|facts| facts.players.get(&id))
            .is_some_and(|player| player.exists)
    }
    fn has_default_team(&self, id: i32) -> bool {
        self.0
            .and_then(|facts| facts.players.get(&id))
            .is_some_and(|player| player.exists && player.has_default_team)
    }
    fn get_relationship_to_local_team(
        &self,
        source: i32,
        _local: i32,
    ) -> AudioLocalityRelationship {
        self.0
            .and_then(|facts| facts.players.get(&source))
            .map_or(AudioLocalityRelationship::Neutral, |player| {
                player.relationship_to_local
            })
    }
}

/// Freeze locality for a single event using the driving world's player facts.
pub(crate) fn receiving_submission_locality(
    owner: i32,
    facts: Option<&LiveAudioLocality>,
) -> game_engine::common::audio::AudioSubmissionLocality {
    game_engine::common::audio::AudioSubmissionLocality::from_resolver(
        owner,
        &ReceivingLocalityFacts(facts),
    )
}

pub(crate) fn lookup_audio_event_info(event_name: &str) -> Option<AudioEventInfo> {
    let manager = game_engine::common::audio::game_audio::get_global_audio_manager()?;
    let guard = manager.lock().ok()?;
    guard
        .find_audio_event_info(event_name)
        .map(|info| (*info).clone())
}

/// C++ `shouldPlayLocally` + `canPlayNow` ST_SHROUDED for the live SFX drain.
///
/// Missing AudioEventInfo type bits default Everyone (C++ GameAudio.cpp:1005-1007).
/// Missing locality snapshot fails open so boot/tests without a host still hear
/// unrestricted events; restricted bits still require a snapshot to pass.
pub fn should_dispatch_live_audio(
    event_name: &str,
    owning_player_index: Option<i32>,
    position: Option<glam::Vec3>,
    snap: Option<&LiveAudioLocality>,
    cell_shroud_clear: &mut dyn FnMut(i32, glam::Vec3) -> bool,
) -> bool {
    if is_invented_unit_voice_name(event_name) || is_generic_eva_sfx_name(event_name) {
        return false;
    }

    let info = lookup_audio_event_info(event_name);
    should_dispatch_live_audio_with_info(
        event_name,
        owning_player_index,
        position,
        info.as_ref(),
        snap,
        cell_shroud_clear,
    )
}

fn should_dispatch_live_audio_with_info(
    event_name: &str,
    owning_player_index: Option<i32>,
    position: Option<glam::Vec3>,
    info: Option<&AudioEventInfo>,
    snap: Option<&LiveAudioLocality>,
    cell_shroud_clear: &mut dyn FnMut(i32, glam::Vec3) -> bool,
) -> bool {
    if is_invented_unit_voice_name(event_name) || is_generic_eva_sfx_name(event_name) {
        return false;
    }
    let type_field = info.as_ref().map(|i| i.type_field).unwrap_or(0);
    let is_music = info
        .as_ref()
        .is_some_and(|i| i.sound_type == AudioType::Music);
    let is_critical = info
        .as_ref()
        .is_some_and(|i| i.priority == AudioPriority::Critical);
    let is_positional = position.is_some()
        && info
            .as_ref()
            .map(|i| (i.type_field & ST_WORLD) != 0)
            .unwrap_or(position.is_some());

    let owning = owning_player_index.or_else(|| None);
    let owning_exists = owning.is_some_and(|index| {
        snap.is_some_and(|facts| {
            facts
                .players
                .get(&index)
                .is_some_and(|player| player.exists)
        })
    });

    let (local_idx, local_active, observer, local_has_team, relationship) =
        if let Some(s) = snap.as_ref() {
            let mut local = s.local_player_index;
            let active = s
                .players
                .get(&local)
                .map(|p| p.active)
                .unwrap_or(s.local_player_active);
            if !active {
                if let Some(obs) = s.observer_look_at {
                    local = obs;
                }
            }
            let local_rec = s.players.get(&local);
            let rel = owning
                .and_then(|idx| s.players.get(&idx).map(|p| p.relationship_to_local))
                .unwrap_or(AudioLocalityRelationship::Neutral);
            (
                Some(local),
                active,
                s.observer_look_at,
                local_rec
                    .map(|p| p.exists && p.has_default_team)
                    .unwrap_or(false),
                rel,
            )
        } else {
            (None, false, None, false, AudioLocalityRelationship::Neutral)
        };

    if !should_play_locally_for_players(
        type_field,
        is_music,
        owning.unwrap_or(-1),
        owning_exists,
        local_idx,
        local_active,
        observer,
        local_has_team,
        relationship,
    ) {
        return false;
    }

    // GameSounds.cpp203 uses the actual local-player index for cell shroud;
    // observer look-at substitution applies only to GameAudio.cpp988 relations.
    if let (Some(pos), Some(local)) = (position, snap.map(|facts| facts.local_player_index)) {
        let clear = cell_shroud_clear(local, pos);
        if shrouded_positional_event_is_blocked(type_field, is_positional, is_critical, clear) {
            return false;
        }
    }

    true
}

/// Generic `EVA_*` SFX names invented by the presentation drain. C++ Eva.ini
/// SideSounds (`EvaUSA_BuildingLost`, …) are the only EVA playback path.
pub fn is_generic_eva_sfx_name(name: &str) -> bool {
    name.starts_with("EVA_")
}

/// C++ MiscAudio `TerroristInCar*Voice` (CommandXlat.cpp:690-728).
pub fn terrorist_in_car_voice_event(
    misc: &game_engine::common::ini::ini_misc_audio::MiscAudio,
    slot: UnitVoiceSlot,
) -> Option<String> {
    let token = terrorist_in_car_voice_token(slot)?;
    car_voice_event(misc, token).map(str::to_owned)
}

fn car_voice_event<'a>(
    misc: &'a game_engine::common::ini::ini_misc_audio::MiscAudio,
    token: &str,
) -> Option<&'a str> {
    let name = misc.get_audio_event(token)?.playable_event_name();
    (!name.is_empty()).then_some(name)
}

/// Fallback INI token when MiscAudio.ini has not been parsed yet.
pub fn terrorist_in_car_voice_token(slot: UnitVoiceSlot) -> Option<&'static str> {
    match slot {
        UnitVoiceSlot::Select => Some("TerroristInCarSelectVoice"),
        UnitVoiceSlot::Move | UnitVoiceSlot::Crush | UnitVoiceSlot::Repair => {
            Some("TerroristInCarMoveVoice")
        }
        UnitVoiceSlot::Attack | UnitVoiceSlot::AttackAir | UnitVoiceSlot::Bombard => {
            Some("TerroristInCarAttackVoice")
        }
        _ => None,
    }
}

pub fn resolve_terrorist_in_car_voice(
    misc: &game_engine::common::ini::ini_misc_audio::MiscAudio,
    slot: UnitVoiceSlot,
) -> Option<String> {
    car_voice_name(misc, slot).map(str::to_owned)
}

pub(super) fn car_voice_name(
    misc: &game_engine::common::ini::ini_misc_audio::MiscAudio,
    slot: UnitVoiceSlot,
) -> Option<&str> {
    let token = terrorist_in_car_voice_token(slot)?;
    Some(car_voice_event(misc, token).unwrap_or(token))
}

pub fn owning_player_for_audio_object(
    object_id: Option<crate::game_logic::ObjectId>,
    locality: Option<&LiveAudioLocality>,
) -> Option<i32> {
    let id = object_id?.0;
    locality?.object_owners.get(&id).copied()
}

/// True when this request may enter the live SFX drain.
pub(crate) fn admit_audio_request(
    event: crate::game_logic::AudioEventRequest,
    locality: Option<&LiveAudioLocality>,
    cell_shroud_clear: &mut dyn FnMut(i32, glam::Vec3) -> bool,
) -> Option<AdmittedAudioRequest> {
    admit_audio_request_with_info_lookup(
        event,
        locality,
        cell_shroud_clear,
        lookup_audio_event_info,
    )
}

/// Admit through an explicit receiver-owned metadata lookup. The lookup must
/// return an owned copy, so any service lock is released before locality and
/// shroud callbacks run.
pub(crate) fn admit_audio_request_with_info_lookup(
    event: crate::game_logic::AudioEventRequest,
    locality: Option<&LiveAudioLocality>,
    cell_shroud_clear: &mut dyn FnMut(i32, glam::Vec3) -> bool,
    lookup: impl FnOnce(&str) -> Option<AudioEventInfo>,
) -> Option<AdmittedAudioRequest> {
    let mut event = event;
    let owner = event
        .player_index
        .or_else(|| owning_player_for_audio_object(event.object_id, locality));
    // Preserve the resolved source player so backend admission never rediscovers
    // it through an ambient Core object registry with coincident IDs.
    if event.player_index.is_none() {
        event.player_index = owner;
    }
    let mut position_shroud_clear = None;
    if !event.is_playback_control() {
        if is_invented_unit_voice_name(event.event_type.as_str())
            || is_generic_eva_sfx_name(event.event_type.as_str())
        {
            return None;
        }
        // Lookup returns an owned metadata value. In the receiving path this
        // drops the subsystem's mutex guard before shouldPlayLocally queries
        // the world/shroud callback below.
        let info = lookup(event.event_type.as_str());
        if !should_dispatch_live_audio_with_info(
            event.event_type.as_str(),
            owner,
            event.position,
            info.as_ref(),
            locality,
            &mut |player, position| {
                let clear = cell_shroud_clear(player, position);
                position_shroud_clear = Some(clear);
                clear
            },
        ) {
            return None;
        }
    }
    let captured = receiving_submission_locality(owner.unwrap_or(-1), locality)
        .with_position_shroud_clear(position_shroud_clear);
    let object = event
        .object_id
        .filter(|id| id.0 != 0)
        .map(|id| AdmittedAudioObject {
            id: id.0,
            receiving: None,
        });
    Some(AdmittedAudioRequest {
        acoustic_path: None,
        request: event,
        locality: captured,
        object,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admitted_voice_selection_keeps_the_speaker_and_variation_slot() {
        use crate::game_logic::{GameLogic, GameMode, Team};
        use glam::Vec3;

        let mut world = GameLogic::new();
        world
            .admit_object_ini_sources([(
                "SelectionVoice.ini".into(),
                "Object SilentLead
                  KindOf = VEHICLE SELECTABLE
                  VoiceAttack = OrdinaryAttack
                  UnitSpecificSounds
                    VoiceMove = WrongMoveSource
                  End
                  Body = ActiveBody Body
                    MaxHealth = 100
                    InitialHealth = 100
                  End
                End
                Object Support
                  KindOf = VEHICLE SELECTABLE
                  VoiceMove = SupportMove
                  UnitSpecificSounds
                    VoiceSalvage = SupportSalvage
                    VoiceBombard = SupportBombard
                  End
                  Body = ActiveBody Body
                    MaxHealth = 100
                    InitialHealth = 100
                  End
                End"
                .into(),
            )])
            .unwrap();
        world.start_new_game(GameMode::SinglePlayer).unwrap();
        let lead = world
            .create_object("SilentLead", Team::USA, Vec3::ZERO)
            .unwrap();
        let support = world.create_object("Support", Team::USA, Vec3::X).unwrap();

        // A fixed, silent move binds the first unit. An eligible salvage cue
        // can override that pick, carrying the second unit's variation memory.
        world.queue_input_move_voice(&[lead, support], false, None, false);
        assert!(world.queued_audio_events.is_empty());
        // An absent Bombard must neither play OrdinaryAttack nor try Support.
        world.queue_input_force_attack_ground_voice(&[lead, support]);
        assert!(world.queued_audio_events.is_empty());
        world.queue_input_move_voice(&[lead, support], false, None, true);
        world.queue_input_force_attack_ground_voice(&[support, lead]);
        let requests = world.queued_audio_events.drain_requests();
        assert_eq!(requests.len(), 2);
        for (request, event, key) in [
            (&requests[0], "SupportSalvage", "Support\x1fVoiceSalvage"),
            (&requests[1], "SupportBombard", "Support\x1fVoiceBombard"),
        ] {
            assert_eq!(request.event_type, event);
            assert_eq!(request.object_id, Some(support));
            assert_eq!(request.variation_memory_key.as_deref(), Some(key));
            assert!(request.unit_response);
        }
    }

    #[test]
    fn resolve_uses_thing_template_ini_not_concatenated_or_unit_voice() {
        clear_test_template_voices();
        set_test_template_voice(
            "AmericaInfantryRanger",
            UnitVoiceSlot::Select,
            "AmericaRangerVoiceSelect",
        );
        set_test_template_voice(
            "AmericaInfantryRanger",
            UnitVoiceSlot::Move,
            "AmericaRangerVoiceMove",
        );
        set_test_template_voice(
            "AmericaInfantryRanger",
            UnitVoiceSlot::Attack,
            "AmericaRangerVoiceAttack",
        );
        assert_eq!(
            resolve_unit_voice_event("AmericaInfantryRanger", UnitVoiceSlot::Select).as_deref(),
            Some("AmericaRangerVoiceSelect")
        );
        assert_eq!(
            resolve_unit_voice_event("AmericaInfantryRanger", UnitVoiceSlot::Move).as_deref(),
            Some("AmericaRangerVoiceMove")
        );
        assert_eq!(
            resolve_unit_voice_event("AmericaInfantryRanger", UnitVoiceSlot::Attack).as_deref(),
            Some("AmericaRangerVoiceAttack")
        );
        let select =
            resolve_unit_voice_event("AmericaInfantryRanger", UnitVoiceSlot::Select).unwrap();
        assert!(!is_invented_unit_voice_name(&select));
        assert_ne!(select, "AmericaInfantryRangerVoiceSelect");
        assert_ne!(select, "UnitVoiceSelect");
        clear_test_template_voices();
    }

    #[test]
    fn fixed_voice_slot_ignores_same_named_per_unit_sound() {
        clear_test_template_voices();
        set_test_template_voice(
            "AmericaInfantryRanger",
            UnitVoiceSlot::Select,
            "FixedVoiceSelect",
        );
        set_test_per_unit_sound("AmericaInfantryRanger", "VoiceSelect", "PerUnitVoiceSelect");
        assert_eq!(
            resolve_unit_voice_event("AmericaInfantryRanger", UnitVoiceSlot::Select).as_deref(),
            Some("FixedVoiceSelect"),
            "C++ SELECT_TEAM reads TTAUDIO_voiceSelect, never the UnitSpecificSounds key"
        );
        clear_test_template_voices();
    }

    #[test]
    fn specialty_slots_resolve_crush_unload_enter_garrison_air_guard() {
        clear_test_template_voices();
        set_test_template_voice(
            "AmericaVehicleHumvee",
            UnitVoiceSlot::Crush,
            "HumveeVoiceCrush",
        );
        set_test_template_voice(
            "AmericaVehicleTroopCrawler",
            UnitVoiceSlot::Unload,
            "TroopCrawlerVoiceUnload",
        );
        set_test_template_voice(
            "AmericaInfantryRanger",
            UnitVoiceSlot::Garrison,
            "RangerVoiceGarrison",
        );
        set_test_template_voice(
            "AmericaInfantryRanger",
            UnitVoiceSlot::Enter,
            "RangerVoiceEnter",
        );
        set_test_template_voice(
            "AmericaInfantryMissileDefender",
            UnitVoiceSlot::AttackAir,
            "MissileDefenderVoiceAttackAir",
        );
        set_test_template_voice(
            "AmericaInfantryRanger",
            UnitVoiceSlot::Guard,
            "RangerVoiceGuard",
        );
        set_test_template_voice(
            "GLAInfantryJarmenKell",
            UnitVoiceSlot::SnipePilot,
            "JarmenKellVoiceSnipe",
        );
        assert_eq!(
            resolve_unit_voice_event("AmericaVehicleHumvee", UnitVoiceSlot::Crush).as_deref(),
            Some("HumveeVoiceCrush")
        );
        assert_eq!(
            resolve_unit_voice_event("AmericaVehicleTroopCrawler", UnitVoiceSlot::Unload)
                .as_deref(),
            Some("TroopCrawlerVoiceUnload")
        );
        assert_eq!(
            resolve_unit_voice_event("AmericaInfantryRanger", UnitVoiceSlot::Garrison).as_deref(),
            Some("RangerVoiceGarrison")
        );
        assert_eq!(
            resolve_unit_voice_event("AmericaInfantryRanger", UnitVoiceSlot::Enter).as_deref(),
            Some("RangerVoiceEnter")
        );
        assert_eq!(
            resolve_unit_voice_event("AmericaInfantryMissileDefender", UnitVoiceSlot::AttackAir)
                .as_deref(),
            Some("MissileDefenderVoiceAttackAir")
        );
        assert_eq!(
            resolve_unit_voice_event("AmericaInfantryRanger", UnitVoiceSlot::Guard).as_deref(),
            Some("RangerVoiceGuard")
        );
        assert_eq!(
            resolve_unit_voice_event("GLAInfantryJarmenKell", UnitVoiceSlot::SnipePilot).as_deref(),
            Some("JarmenKellVoiceSnipe")
        );
        assert_eq!(UnitVoiceSlot::SnipePilot.ini_key(), "VoiceSnipePilot");
        assert!(matches!(
            enter_voice_slot(false, true, false, true),
            UnitVoiceSlot::Garrison
        ));
        assert!(matches!(
            enter_voice_slot(true, true, false, true),
            UnitVoiceSlot::GetHealed
        ));
        clear_test_template_voices();
    }

    #[test]
    fn specialty_attack_voice_upgrades_from_weapon() {
        use crate::game_logic::combat::DamageType as D;
        use generals_sim::weapon::WeaponSlotType::{Primary, Secondary, Tertiary};
        let w = |name: &str, damage: D, slot| AttackVoiceWeapon {
            name: name.to_owned(),
            damage,
            slot,
        };
        let up = |weapon: AttackVoiceWeapon, structure, specialty, location| {
            specialty_attack_voice_upgrade(&weapon, structure, specialty, location)
        };
        assert_eq!(
            up(w("RangerFlashBangGrenadeWeapon", D::Surrender, Secondary), true, false, false),
            Some((UnitVoiceSlot::ClearBuilding, true))
        );
        assert_eq!(
            up(w("RangerFlashBangGrenadeWeapon", D::Surrender, Secondary), false, false, false),
            Some((UnitVoiceSlot::Subdue, true))
        );
        assert_eq!(up(w("RangerFlashBangGrenadeWeapon", D::Surrender, Secondary), false, false, true), None);
        assert_eq!(
            up(w("DozerMineDisarmingWeapon", D::Disarm, Primary), false, false, false),
            Some((UnitVoiceSlot::Disarm, true))
        );
        assert_eq!(
            up(w("DozerMineDisarmingWeapon", D::Disarm, Primary), false, false, true),
            Some((UnitVoiceSlot::Disarm, false))
        );
        assert_eq!(
            up(w("BurtonKnifeWeapon", D::Melee, Tertiary), false, true, false),
            Some((UnitVoiceSlot::Melee, true))
        );
        assert!(up(w("BurtonKnifeWeapon", D::Melee, Tertiary), false, false, false).is_none());
        // The weapon's own DamageType decides; a knife-like name does not.
        assert!(up(w("ColonelBurtonKnife", D::Bullet, Tertiary), false, true, false).is_none());
        assert_eq!(
            up(w("GLAJarmenKellVehiclePilotSniperRifle", D::KillPilot, Secondary), false, true, false),
            Some((UnitVoiceSlot::SnipePilot, true))
        );
        assert_eq!(
            up(w("DragonTankFireWallWeapon", D::Flame, Secondary), false, true, true),
            Some((UnitVoiceSlot::FlameLocation, false))
        );
        assert!(up(w("DragonTankFlameWeapon", D::Flame, Primary), false, true, true).is_none());
        assert_eq!(
            up(w("ToxinTractorSprayWeapon", D::Toxin, Secondary), false, true, true),
            Some((UnitVoiceSlot::PoisonLocation, false))
        );
        assert_eq!(
            up(w("ComancheRocketPodWeapon", D::Explosive, Tertiary), false, true, true),
            Some((UnitVoiceSlot::FireRocketPods, true))
        );
        assert!(up(w("ComancheRocketPodWeapon", D::Explosive, Tertiary), false, true, false).is_none());
        assert_eq!(UnitVoiceSlot::ClearBuilding.ini_key(), "VoiceClearBuilding");
        assert_eq!(UnitVoiceSlot::Subdue.ini_key(), "VoiceSubdue");
        assert_eq!(UnitVoiceSlot::Disarm.ini_key(), "VoiceDisarm");
        assert_eq!(UnitVoiceSlot::Melee.ini_key(), "VoiceMelee");
        assert_eq!(UnitVoiceSlot::FlameLocation.ini_key(), "VoiceFlameLocation");
        assert_eq!(
            UnitVoiceSlot::PoisonLocation.ini_key(),
            "VoicePoisonLocation"
        );
        assert_eq!(
            UnitVoiceSlot::FireRocketPods.ini_key(),
            "VoiceFireRocketPods"
        );
    }

    #[test]
    fn per_unit_under_construction_and_initiate_sound_resolve() {
        clear_test_template_voices();
        set_test_per_unit_sound(
            "AmericaPowerPlant",
            "UnderConstruction",
            "BuildingConstructionLoop",
        );
        set_test_initiate_sound("SpySatellite", "TestSpySatInitiate");
        assert_eq!(
            resolve_per_unit_sound("AmericaPowerPlant", "UnderConstruction").as_deref(),
            Some("BuildingConstructionLoop")
        );
        assert_eq!(
            resolve_special_power_initiate_sound("SpySatellite", None).as_deref(),
            Some("TestSpySatInitiate")
        );
        clear_test_template_voices();
    }

    #[test]
    fn invented_unit_move_and_generic_eva_never_dispatch() {
        assert!(is_invented_unit_voice_name("UnitMove"));
        assert!(is_generic_eva_sfx_name("EVA_LowPower"));
        assert!(is_generic_eva_sfx_name("EVA_UpgradeComplete"));
        assert!(!is_generic_eva_sfx_name("EvaUSA_BuildingLost"));
        assert!(!should_dispatch_live_audio(
            "UnitMove",
            Some(0),
            None,
            None,
            &mut |_, _| false
        ));
        assert!(!should_dispatch_live_audio(
            "EVA_LowPower",
            Some(0),
            None,
            None,
            &mut |_, _| false
        ));
    }

    #[test]
    fn should_dispatch_honors_st_player_allies_enemies() {
        use game_engine::common::audio::{ST_ALLIES, ST_ENEMIES, ST_PLAYER};
        let mut snap = LiveAudioLocality {
            local_player_index: 0,
            local_player_active: true,
            observer_look_at: None,
            players: HashMap::new(),
            object_owners: HashMap::new(),
        };
        snap.players.insert(
            0,
            LiveAudioPlayer {
                exists: true,
                active: true,
                has_default_team: true,
                relationship_to_local: AudioLocalityRelationship::Allies,
            },
        );
        snap.players.insert(
            1,
            LiveAudioPlayer {
                exists: true,
                active: true,
                has_default_team: true,
                relationship_to_local: AudioLocalityRelationship::Enemies,
            },
        );

        // No AudioEventInfo → missing bits default Everyone.
        assert!(should_dispatch_live_audio(
            "SomeWorldBoom",
            Some(1),
            None,
            Some(&snap),
            &mut |_, _| false
        ));

        assert!(should_play_locally_for_players(
            ST_PLAYER,
            false,
            0,
            true,
            Some(0),
            true,
            None,
            true,
            AudioLocalityRelationship::Allies,
        ));
        assert!(!should_play_locally_for_players(
            ST_PLAYER,
            false,
            1,
            true,
            Some(0),
            true,
            None,
            true,
            AudioLocalityRelationship::Enemies,
        ));
        assert!(should_play_locally_for_players(
            ST_ALLIES,
            false,
            2,
            true,
            Some(0),
            true,
            None,
            true,
            AudioLocalityRelationship::Allies,
        ));
        assert!(should_play_locally_for_players(
            ST_ENEMIES,
            false,
            1,
            true,
            Some(0),
            true,
            None,
            true,
            AudioLocalityRelationship::Enemies,
        ));
    }

    #[test]
    fn shrouded_world_event_blocked_when_cell_not_clear() {
        assert!(shrouded_positional_event_is_blocked(
            ST_SHROUDED | ST_WORLD,
            true,
            false,
            false,
        ));
        assert!(!shrouded_positional_event_is_blocked(
            ST_SHROUDED | ST_WORLD,
            true,
            false,
            true,
        ));
        assert!(!shrouded_positional_event_is_blocked(
            ST_WORLD, true, false, false,
        ));
    }

    #[test]
    fn carbomb_slots_resolve_terrorist_in_car_tokens() {
        assert_eq!(
            terrorist_in_car_voice_token(UnitVoiceSlot::Select),
            Some("TerroristInCarSelectVoice")
        );
        assert_eq!(
            terrorist_in_car_voice_token(UnitVoiceSlot::Move),
            Some("TerroristInCarMoveVoice")
        );
        assert_eq!(
            terrorist_in_car_voice_token(UnitVoiceSlot::Attack),
            Some("TerroristInCarAttackVoice")
        );
        assert!(terrorist_in_car_voice_token(UnitVoiceSlot::Guard).is_none());
        let misc = game_engine::common::ini::ini_misc_audio::MiscAudio::new();
        let name = resolve_terrorist_in_car_voice(&misc, UnitVoiceSlot::Select).unwrap();
        assert!(!is_invented_unit_voice_name(&name));
    }
}

#[cfg(test)]
mod receiving_audio_admission_tests {
    use super::*;
    use game_engine::common::audio::{ST_EVERYONE, ST_PLAYER};
    fn facts(local: i32, owner: i32) -> LiveAudioLocality {
        let mut result = LiveAudioLocality {
            local_player_index: local,
            local_player_active: true,
            ..Default::default()
        };
        for id in [local, owner] {
            result.players.insert(
                id,
                LiveAudioPlayer {
                    exists: true,
                    active: true,
                    has_default_team: true,
                    relationship_to_local: AudioLocalityRelationship::Allies,
                },
            );
        }
        result.object_owners.insert(41, owner);
        result
    }
    #[test]
    fn same_id_player_and_object_facts_are_receiving_not_last_published() {
        let mut info = AudioEventInfo::default();
        info.type_field = ST_PLAYER;
        let a = facts(0, 0);
        let mut b = facts(0, 1);
        let owner_a =
            owning_player_for_audio_object(Some(crate::game_logic::ObjectId(41)), Some(&a));
        let owner_b =
            owning_player_for_audio_object(Some(crate::game_logic::ObjectId(41)), Some(&b));
        assert!(should_dispatch_live_audio_with_info(
            "AuthoredVoice",
            owner_a,
            None,
            Some(&info),
            Some(&a),
            &mut |_, _| false
        ));
        assert!(!should_dispatch_live_audio_with_info(
            "AuthoredVoice",
            owner_b,
            None,
            Some(&info),
            Some(&b),
            &mut |_, _| false
        ));
        b.players.clear();
        drop(b);
        assert!(should_dispatch_live_audio_with_info(
            "AuthoredVoice",
            owner_a,
            None,
            Some(&info),
            Some(&a),
            &mut |_, _| false
        ));
    }
    #[test]
    fn shroud_query_uses_actual_receiver_and_original_local_not_observer() {
        let mut info = AudioEventInfo::default();
        info.type_field = ST_EVERYONE | ST_WORLD | ST_SHROUDED;
        let mut a = facts(0, 2);
        a.local_player_active = false;
        a.players.get_mut(&0).unwrap().active = false;
        a.observer_look_at = Some(2);
        let position = Some(glam::Vec3::new(3.0, 4.0, 5.0));
        let mut queried = Vec::new();
        assert!(should_dispatch_live_audio_with_info(
            "AuthoredWorld",
            Some(2),
            position,
            Some(&info),
            Some(&a),
            &mut |player, pos| {
                queried.push((player, pos));
                true
            }
        ));
        assert_eq!(queried, vec![(0, position.unwrap())]);
        assert!(!should_dispatch_live_audio_with_info(
            "AuthoredWorld",
            Some(2),
            position,
            Some(&info),
            Some(&a),
            &mut |_, _| false
        ));
    }
}
