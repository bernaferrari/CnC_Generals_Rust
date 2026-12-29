//! Convert parsed legacy command identities to typed host actions.
use super::*;
pub(super) const COMMAND_OPTION_ONE: u32 = 0x0000_2000;
pub(super) const COMMAND_OPTION_TWO: u32 = 0x0000_4000;
pub(super) const COMMAND_OPTION_THREE: u32 = 0x0000_8000;

pub(super) fn allows_empty_selection(command_type: LegacyCommandType) -> bool {
    matches!(
        command_type,
        LegacyCommandType::DoStop
            | LegacyCommandType::DoScatter
            | LegacyCommandType::MetaScatter
            | LegacyCommandType::MetaViewCommandCenter
            | LegacyCommandType::MetaViewLastRadarEvent
            | LegacyCommandType::RemoveBeacon
            | LegacyCommandType::MetaRemoveBeacon
    )
}

/// A fully typed immediate Control Bar operation.  Keeping this separate from
/// button names means a newly parsed legacy command cannot accidentally take a
/// nearby legacy name-parser path with different semantics.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum DirectAction {
    Queue(HostCommand),
    CancelConstruction,
    /// A legacy target command whose button was published direct despite its
    /// exact retail identity proving that it must arm a target interaction.
    ArmUnitAbility(PendingUnitAbility),
}

/// A non-special target mode awaiting the next map/object click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TargetAction {
    Weapon(PendingWeaponCommand),
    UnitAbility(PendingUnitAbility),
    AttackMove,
    Guard(crate::game_logic::GuardMode),
    SetRallyPoint,
    CombatDrop(PendingCombatDropCommand),
    PlaceBeacon,
}

/// Translate only legacy command types that have a corresponding Main command.
///
/// This intentionally does not call the name-based UI compatibility method:
/// command names are presentation identifiers, while the parsed C++ command
/// type is the authority for immediate behavior.  Unknown or incomplete
/// legacy payloads reject at the bridge rather than being guessed into a
/// different host action.
pub(super) fn targetless_weapon_command(
    weapon_slot: Option<u32>,
    max_shots_to_fire: Option<i32>,
) -> Result<HostCommand, &'static str> {
    let Some(slot) = parse_weapon_slot(weapon_slot) else {
        return Err("targetless FIRE_WEAPON button has no valid explicit slot");
    };
    let Some(max_shots_to_fire) = max_shots_to_fire else {
        return Err("targetless FIRE_WEAPON button has no parsed MaxShotsToFire value");
    };
    Ok(HostCommand::DoWeapon {
        weapon_slot: slot,
        max_shots_to_fire,
        target: crate::command_system::WeaponTarget::None,
    })
}

pub(super) fn direct_action(
    command_type: LegacyCommandType,
    command_name: &str,
    weapon_slot: Option<u32>,
) -> Result<DirectAction, &'static str> {
    if let Some(ability) = target_unit_ability(command_type, command_name) {
        return Ok(DirectAction::ArmUnitAbility(ability));
    }

    let action = match command_type {
        LegacyCommandType::Exit => DirectAction::Queue(HostCommand::Exit),
        LegacyCommandType::Evacuate => DirectAction::Queue(HostCommand::Evacuate),
        LegacyCommandType::ExecuteRailedTransport => {
            DirectAction::Queue(HostCommand::ExecuteRailedTransport)
        }
        LegacyCommandType::InternetHack => DirectAction::Queue(HostCommand::HackInternet),
        LegacyCommandType::ToggleOvercharge => DirectAction::Queue(HostCommand::ToggleOvercharge),
        LegacyCommandType::DoStop => DirectAction::Queue(HostCommand::Stop),
        LegacyCommandType::DoScatter | LegacyCommandType::MetaScatter => {
            DirectAction::Queue(HostCommand::Scatter)
        }
        LegacyCommandType::MetaDeploy => DirectAction::Queue(HostCommand::Deploy),
        LegacyCommandType::DoCheer => DirectAction::Queue(HostCommand::Cheer),
        LegacyCommandType::MetaCreateFormation => DirectAction::Queue(HostCommand::CreateFormation),
        LegacyCommandType::MetaViewCommandCenter => {
            DirectAction::Queue(HostCommand::ViewCommandCenter)
        }
        LegacyCommandType::MetaViewLastRadarEvent => {
            DirectAction::Queue(HostCommand::ViewLastRadarEvent)
        }
        LegacyCommandType::RemoveBeacon | LegacyCommandType::MetaRemoveBeacon => {
            DirectAction::Queue(HostCommand::RemoveBeacon)
        }
        // C++ `MSG_SELL` has no object argument; GameLogicDispatch groupSells
        // the current selection. Queue the full leftover WND selection.
        LegacyCommandType::Sell => DirectAction::Queue(HostCommand::Sell {
            object_id: crate::game_logic::ObjectId(0),
        }),
        LegacyCommandType::DozerCancelConstruct => DirectAction::CancelConstruction,
        LegacyCommandType::SwitchWeapons => {
            let Some(slot) = weapon_slot_index(weapon_slot) else {
                return Err("SWITCH_WEAPON button has no valid explicit slot");
            };
            DirectAction::Queue(HostCommand::SwitchWeapons { slot })
        }
        // `HIJACK_VEHICLE` and `SABOTAGE_BUILDING` are both represented by
        // legacy Enter.  Only the exact retail button identities above can
        // disambiguate them.  A generic Enter must never become either action.
        LegacyCommandType::Enter => {
            return Err("legacy ENTER button is not an exact supported retail target ability");
        }
        LegacyCommandType::ConvertToCarBomb => {
            return Err("legacy CONVERT_TO_CARBOMB button is not the exact retail car-bomb action");
        }
        LegacyCommandType::CancelUnitCreate | LegacyCommandType::CancelUpgrade => {
            return Err("queue cancellation requires the displayed queue entry identity");
        }
        _ => return Err("legacy Control Bar command has no typed offline host translation"),
    };
    Ok(action)
}

/// Resolve the two legacy `Enter` aliases and `ConvertToCarBomb` solely by
/// their retail CommandButton keys.  The C++ enum intentionally collapses the
/// first two commands, so a type-only conversion would turn a normal enter
/// order into hijack or sabotage.
pub(super) fn target_unit_ability(
    command_type: LegacyCommandType,
    command_name: &str,
) -> Option<PendingUnitAbility> {
    match command_type {
        LegacyCommandType::Enter
            if is_exact_retail_button(command_name, "Command_GLAInfantryHijack") =>
        {
            Some(PendingUnitAbility::Hijack)
        }
        LegacyCommandType::Enter
            if is_exact_retail_button(command_name, "Command_SabotageBuilding") =>
        {
            Some(PendingUnitAbility::Sabotage)
        }
        LegacyCommandType::ConvertToCarBomb
            if is_exact_retail_button(command_name, "Command_GLAInfantryTerroristMakeCarBomb") =>
        {
            Some(PendingUnitAbility::ConvertToCarbomb)
        }
        _ => None,
    }
}

/// Translate target-bearing non-special buttons without routing through a
/// name parser.  Guard variants retain their exact retail keys because all
/// three share the same legacy `DoGuardPosition` enum value.
pub(super) fn generic_target_action(
    command_type: LegacyCommandType,
    command_name: &str,
    weapon_slot: Option<u32>,
    options: u32,
    max_shots_to_fire: Option<i32>,
) -> Result<TargetAction, &'static str> {
    if let Some(ability) = target_unit_ability(command_type, command_name) {
        return Ok(TargetAction::UnitAbility(ability));
    }

    match command_type {
        LegacyCommandType::DoAttackObject => {
            let Some(slot) = parse_weapon_slot(weapon_slot) else {
                return Err("FIRE_WEAPON button has no valid explicit slot");
            };
            let Some(max_shots_to_fire) = max_shots_to_fire else {
                return Err("FIRE_WEAPON button has no parsed MaxShotsToFire value");
            };
            Ok(TargetAction::Weapon(PendingWeaponCommand {
                weapon_slot: slot,
                max_shots_to_fire,
                options,
            }))
        }
        LegacyCommandType::DoAttackMoveTo
            if is_exact_retail_button(command_name, "Command_AttackMove") =>
        {
            Ok(TargetAction::AttackMove)
        }
        LegacyCommandType::DoGuardPosition => {
            let mode = if is_exact_retail_button(command_name, "Command_Guard") {
                crate::game_logic::GuardMode::Normal
            } else if is_exact_retail_button(command_name, "Command_GuardWithoutPursuit") {
                crate::game_logic::GuardMode::WithoutPursuit
            } else if is_exact_retail_button(command_name, "Command_GuardFlyingUnitsOnly") {
                crate::game_logic::GuardMode::FlyingUnitsOnly
            } else {
                return Err("GUARD button is not an exact supported retail key");
            };
            Ok(TargetAction::Guard(mode))
        }
        LegacyCommandType::SetRallyPoint
            if is_exact_retail_button(command_name, "Command_SetRallyPoint") =>
        {
            Ok(TargetAction::SetRallyPoint)
        }
        LegacyCommandType::CombatDropAtLocation | LegacyCommandType::CombatDropAtObject
            if is_exact_retail_button(command_name, "Command_CombatDrop") =>
        {
            Ok(TargetAction::CombatDrop(PendingCombatDropCommand {
                options,
            }))
        }
        LegacyCommandType::PlaceBeacon | LegacyCommandType::MetaPlaceBeacon
            if is_exact_retail_button(command_name, "Command_PlaceBeacon") =>
        {
            Ok(TargetAction::PlaceBeacon)
        }
        LegacyCommandType::Enter => {
            Err("legacy ENTER button is not an exact supported retail target ability")
        }
        LegacyCommandType::ConvertToCarBomb => {
            Err("legacy CONVERT_TO_CARBOMB button is not the exact retail car-bomb action")
        }
        _ => Err("target Control Bar command has no typed offline host translation"),
    }
}

/// Case-insensitive comparison remains faithful to INI identifiers while
/// deliberately refusing punctuation-stripped or substring aliases.
fn is_exact_retail_button(value: &str, retail_name: &str) -> bool {
    value.eq_ignore_ascii_case(retail_name)
}

/// The host never receives a raw legacy enum discriminant for a weapon slot.
/// GameClient already emits the three C++ values as explicit numbers; retain
/// that contract in one checked conversion and reject unknown values.
pub(super) fn parse_weapon_slot(slot: Option<u32>) -> Option<crate::command_system::WeaponSlot> {
    match weapon_slot_index(slot)? {
        0 => Some(crate::command_system::WeaponSlot::Primary),
        1 => Some(crate::command_system::WeaponSlot::Secondary),
        2 => Some(crate::command_system::WeaponSlot::Tertiary),
        _ => None,
    }
}

fn weapon_slot_index(slot: Option<u32>) -> Option<u8> {
    slot.filter(|slot| *slot <= 2).map(|slot| slot as u8)
}

pub(super) fn battle_plan_from_options(
    options: u32,
) -> Option<crate::command_system::SpecialPowerType> {
    use crate::command_system::SpecialPowerType;
    match options & (COMMAND_OPTION_ONE | COMMAND_OPTION_TWO | COMMAND_OPTION_THREE) {
        COMMAND_OPTION_ONE => Some(SpecialPowerType::BattlePlanBombardment),
        COMMAND_OPTION_TWO => Some(SpecialPowerType::BattlePlanHoldTheLine),
        COMMAND_OPTION_THREE => Some(SpecialPowerType::BattlePlanSearchAndDestroy),
        _ => None,
    }
}

pub(super) fn power_key(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect()
}
