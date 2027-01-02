//! Whether a selected object can act on an authored command button.
//!
//! Port of `ControlBar::getCommandAvailability` (ControlBarCommand.cpp:993-1516)
//! and of its multi-selection fold (ControlBarMultiSelect.cpp:306-385). The
//! caller supplies frozen facts, so every interface gives the same answer for
//! the same frame.

use game_engine::common::ini::ini_command_button::{CommandButton, map_gui_command_to_command_type};
use game_engine::common::message_stream::CommandType;
use game_engine::common::rts::{SCIENCE_INVALID, ScienceType};
use generals_game_domain::command_options::{
    CommandAvailability, SpecialPowerCommandOption as Options,
};

/// `MAX_BUILD_QUEUE_BUTTONS` (ControlBar.h).
pub const MAX_BUILD_QUEUE: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DisabledState {
    #[default]
    No,
    /// `DISABLED_UNDERPOWERED` is the only flag set.
    OnlyUnderpowered,
    Yes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WeaponState {
    #[default]
    Missing,
    Ready,
    Reloading,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattlePlan {
    Bombardment,
    HoldTheLine,
    SearchAndDestroy,
}

impl BattlePlan {
    /// The option that marks this plan's button (`BattlePlanUpdate::getCommandOption`).
    fn option(self) -> Options {
        match self {
            Self::Bombardment => Options::OPTION_ONE,
            Self::HoldTheLine => Options::OPTION_TWO,
            Self::SearchAndDestroy => Options::OPTION_THREE,
        }
    }
}

/// State of an object's `BattlePlanUpdate` module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BattlePlanState {
    pub chosen: Option<BattlePlan>,
    /// The bombardment plan is fully deployed (`PLANSTATUS_BOMBARDMENT`).
    pub bombarding: bool,
}

/// One special-power module, as seen by the button that fires it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PowerState {
    pub ready: bool,
    /// Fraction of the recharge that has passed.
    pub progress: f32,
    /// `SpecialAbilityUpdate::isPowerCurrentlyInUse`.
    pub in_use: bool,
    /// A remote-charge module without a planted charge. Only the button that
    /// detonates is affected (SpecialAbilityUpdate.cpp:546-558).
    pub nothing_to_detonate: bool,
}

/// What the build assistant says about the unit, structure or upgrade a button
/// makes (`BuildAssistant::canMakeUnit`, `ThingTemplate::getBuildable`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildQuote {
    Unbuildable,
    Blocked,
    Available,
}

/// One selected object.
#[derive(Debug, Clone, Default)]
pub struct CasterFacts<'a> {
    pub script_disabled: bool,
    pub script_unpowered: bool,
    pub unmanned: bool,
    pub script_unsellable: bool,
    pub single_use_spent: bool,
    pub moving: bool,
    pub disabled: DisabledState,
    pub subdued: bool,
    pub upgrades: &'a [String],
    /// Upgrades that `Object::affectedByUpgrade` rejects.
    pub unaffected_upgrades: Vec<&'a str>,
    pub queue_length: usize,
    pub queued_upgrades: Vec<&'a str>,
    pub occupants: usize,
    pub rappellers: usize,
    /// Hacking, or packing and unpacking for it.
    pub hacking: bool,
    pub builder_busy: bool,
    pub dock_open: bool,
    pub overcharged: bool,
    pub battle_plans: Option<BattlePlanState>,
    /// Primary, secondary and tertiary slot.
    pub weapons: [WeaponState; 3],
    pub active_weapon: u8,
    pub mine_clearing: bool,
}

/// The player giving the orders.
#[derive(Debug, Clone, Copy, Default)]
pub struct PlayerFacts<'a> {
    pub upgrades: &'a [String],
    pub queued_upgrades: &'a [String],
    /// Sorted.
    pub sciences: &'a [ScienceType],
    pub money: u32,
}

/// What a button looks like and whether it can be pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandState {
    pub availability: CommandAvailability,
    /// Recharge clock, while the command is not ready.
    pub clock_percent: Option<u8>,
}

impl From<CommandAvailability> for CommandState {
    fn from(availability: CommandAvailability) -> Self {
        Self { availability, clock_percent: None }
    }
}

fn contains(names: &[impl AsRef<str>], wanted: &str) -> bool {
    names.iter().any(|name| name.as_ref().eq_ignore_ascii_case(wanted))
}

/// Evaluate one button for one object. `power` is the module the button fires
/// and `quote` the build assistant's answer for what it makes.
pub fn command_state(
    button: &CommandButton,
    caster: &CasterFacts<'_>,
    player: &PlayerFacts<'_>,
    power: Option<PowerState>,
    quote: Option<BuildQuote>,
) -> CommandState {
    use CommandAvailability::{Active, Available, CantAfford, Hidden, NotReady, Restricted};

    let command = map_gui_command_to_command_type(&button.command);
    let options = Options::from_bits_retain(button.options_bits);
    let builds = matches!(
        command,
        CommandType::DozerConstruct | CommandType::QueueUnitCreate | CommandType::QueueUpgrade
    );
    // Hidden outranks every reason to show the button greyed out.
    if caster.script_disabled
        || caster.script_unpowered
        || caster.unmanned
        || (command == CommandType::Sell && caster.script_unsellable)
        || (builds && quote == Some(BuildQuote::Unbuildable))
    {
        return Hidden.into();
    }
    if caster.single_use_spent
        || (options.contains(Options::MUST_BE_STOPPED) && caster.moving)
        || disabled_blocks(command, options, caster.disabled)
        || (options.contains(Options::NEED_UPGRADE)
            && !button.upgrade.is_empty()
            && !contains(caster.upgrades, &button.upgrade)
            && !contains(player.upgrades, &button.upgrade))
        || (options.contains(Options::NOT_QUEUEABLE) && caster.queue_length > 0)
    {
        return Restricted.into();
    }

    let price_blocks = match quote {
        Some(quote) => quote != BuildQuote::Available,
        None => u32::try_from(button.purchase_cost).is_ok_and(|cost| cost > player.money),
    };
    let queue_full = caster.queue_length >= MAX_BUILD_QUEUE;
    let restricted_if = |blocked: bool| if blocked { Restricted } else { Available };
    match command {
        CommandType::DozerConstruct => restricted_if(caster.builder_busy || price_blocks),
        CommandType::QueueUnitCreate => restricted_if(queue_full || price_blocks),
        CommandType::QueueUpgrade if queue_full => Restricted,
        CommandType::QueueUpgrade if upgrade_taken(button, caster, player) => CantAfford,
        CommandType::QueueUpgrade => restricted_if(
            price_blocks
                || button.parsed_science_required.iter().any(|science| {
                    *science != SCIENCE_INVALID && player.sciences.binary_search(science).is_err()
                }),
        ),
        CommandType::Sell | CommandType::Exit => restricted_if(caster.subdued),
        CommandType::Evacuate => restricted_if(caster.subdued || caster.occupants == 0),
        CommandType::CombatDropAtLocation | CommandType::CombatDropAtObject => {
            restricted_if(caster.rappellers == 0)
        }
        CommandType::ExecuteRailedTransport => restricted_if(!caster.dock_open),
        CommandType::InternetHack => restricted_if(caster.hacking),
        // A strategy center only stops its artillery.
        CommandType::DoStop => restricted_if(
            options.contains(Options::OPTION_ONE)
                && caster.battle_plans.is_some_and(|plans| !plans.bombarding),
        ),
        CommandType::ToggleOvercharge if caster.overcharged => Active,
        CommandType::FireWeapon => match caster.weapons[button.weapon_slot as usize] {
            WeaponState::Ready => Available,
            WeaponState::Reloading => NotReady,
            // The mine-clearing weapon set is equipped when the order is given.
            WeaponState::Missing => restricted_if(
                caster.mine_clearing || !options.contains(Options::USES_MINE_CLEARING_WEAPONSET),
            ),
        },
        CommandType::SwitchWeapons => {
            let slot = button.weapon_slot as usize;
            match caster.weapons[slot] {
                WeaponState::Missing => Restricted,
                _ if usize::from(caster.active_weapon) == slot => Active,
                _ => Available,
            }
        }
        CommandType::DoSpecialPower => return power_state(options, caster, power),
        _ => Available,
    }
    .into()
}

/// ControlBarCommand.cpp:1048-1078: most commands are greyed out while the
/// object is disabled.
fn disabled_blocks(command: CommandType, options: Options, disabled: DisabledState) -> bool {
    let works_while_disabled = matches!(
        command,
        CommandType::Sell
            | CommandType::Evacuate
            | CommandType::Exit
            | CommandType::RemoveBeacon
            | CommandType::SetRallyPoint
            | CommandType::DoStop
            | CommandType::SwitchWeapons
    );
    !works_while_disabled
        && match disabled {
            DisabledState::No => false,
            DisabledState::OnlyUnderpowered => !options.contains(Options::IGNORES_UNDERPOWERED),
            DisabledState::Yes => true,
        }
}

/// Owned, being researched, or of no use to this object. The original reports
/// these with the "can't afford" look.
fn upgrade_taken(button: &CommandButton, caster: &CasterFacts<'_>, player: &PlayerFacts<'_>) -> bool {
    let name = button.upgrade.as_str();
    if button.command.eq_ignore_ascii_case("OBJECT_UPGRADE") {
        contains(caster.upgrades, name)
            || contains(&caster.queued_upgrades, name)
            || contains(&caster.unaffected_upgrades, name)
    } else {
        contains(player.upgrades, name) || contains(player.queued_upgrades, name)
    }
}

fn power_state(
    options: Options,
    caster: &CasterFacts<'_>,
    power: Option<PowerState>,
) -> CommandState {
    let Some(power) = power else {
        return CommandAvailability::Restricted.into();
    };
    if !power.ready {
        return CommandState {
            availability: CommandAvailability::NotReady,
            clock_percent: Some((power.progress.clamp(0., 1.) * 100.) as u8),
        };
    }
    let detonates = !options.contains(Options::CONTEXTMODE_COMMAND);
    if power.nothing_to_detonate && detonates {
        return CommandAvailability::Restricted.into();
    }
    // Choosing another battle plan is allowed while the current one is active.
    match caster.battle_plans {
        None if power.in_use => CommandAvailability::Restricted,
        Some(BattlePlanState { chosen: Some(plan), .. }) if options.contains(plan.option()) => {
            CommandAvailability::Active
        }
        _ => CommandAvailability::Available,
    }
    .into()
}

/// The state of a button shared by several objects. One object that hides it
/// hides it for all, and one that can act is enough to enable it.
pub fn shared_command_state(states: impl IntoIterator<Item = CommandState>) -> CommandState {
    let mut shared = CommandState::from(CommandAvailability::Restricted);
    let mut several = false;
    for state in states {
        if state.availability == CommandAvailability::Hidden {
            return state;
        }
        shared = if several && (shared.availability.can_act() || state.availability.can_act()) {
            CommandAvailability::Available.into()
        } else {
            state
        };
        several = true;
    }
    shared
}

#[cfg(test)]
mod tests {
    use super::*;
    use CommandAvailability::*;
    use game_engine::common::rts::WeaponSlotType;

    fn button(command: &str, options: Options) -> CommandButton {
        CommandButton {
            name: "Button".into(),
            command: command.into(),
            options_bits: options.bits(),
            ..Default::default()
        }
    }

    fn state(button: &CommandButton, caster: &CasterFacts<'_>) -> CommandAvailability {
        command_state(button, caster, &PlayerFacts::default(), None, None).availability
    }

    #[test]
    fn script_and_crew_loss_hide_everything_and_unsellable_hides_only_sell() {
        let (sell, stop) = (button("SELL", Options::NONE), button("STOP", Options::NONE));
        for caster in [
            CasterFacts { script_disabled: true, ..Default::default() },
            CasterFacts { script_unpowered: true, ..Default::default() },
            CasterFacts { unmanned: true, disabled: DisabledState::Yes, ..Default::default() },
        ] {
            assert_eq!(state(&stop, &caster), Hidden);
        }
        let unsellable = CasterFacts { script_unsellable: true, ..Default::default() };
        assert_eq!(state(&sell, &unsellable), Hidden);
        assert_eq!(state(&stop, &unsellable), Available);
    }

    #[test]
    fn a_disabled_object_keeps_the_orders_that_do_not_need_it_to_work() {
        let guard = button("GUARD", Options::NONE);
        let hardy = button("GUARD", Options::IGNORES_UNDERPOWERED);
        let dark = CasterFacts { disabled: DisabledState::OnlyUnderpowered, ..Default::default() };
        let hacked = CasterFacts { disabled: DisabledState::Yes, ..Default::default() };
        assert_eq!(state(&guard, &dark), Restricted);
        assert_eq!(state(&hardy, &dark), Available);
        assert_eq!(state(&hardy, &hacked), Restricted);
        for command in ["SELL", "STOP", "SET_RALLY_POINT", "BEACON_DELETE"] {
            assert_eq!(state(&button(command, Options::NONE), &hacked), Available, "{command}");
        }
        let subdued = CasterFacts { subdued: true, occupants: 2, ..hacked };
        for command in ["SELL", "EVACUATE", "EXIT_CONTAINER"] {
            assert_eq!(state(&button(command, Options::NONE), &subdued), Restricted, "{command}");
        }
    }

    #[test]
    fn common_button_options_grey_out_the_command() {
        let stopped = button("GUARD", Options::MUST_BE_STOPPED);
        assert_eq!(state(&stopped, &CasterFacts { moving: true, ..Default::default() }), Restricted);
        let alone = button("GUARD", Options::NOT_QUEUEABLE);
        assert_eq!(state(&alone, &CasterFacts { queue_length: 1, ..Default::default() }), Restricted);
        let spent = CasterFacts { single_use_spent: true, ..Default::default() };
        assert_eq!(state(&button("STOP", Options::NONE), &spent), Restricted);

        let mut gated = button("GUARD", Options::NEED_UPGRADE);
        gated.upgrade = "Upgrade_Flashbang".into();
        let owned = ["upgrade_flashbang".to_string()];
        assert_eq!(state(&gated, &CasterFacts::default()), Restricted);
        assert_eq!(state(&gated, &CasterFacts { upgrades: &owned, ..Default::default() }), Available);
        let player = PlayerFacts { upgrades: &owned, ..Default::default() };
        assert_eq!(
            command_state(&gated, &CasterFacts::default(), &player, None, None).availability,
            Available
        );
    }

    #[test]
    fn production_needs_a_queue_slot_a_free_builder_and_a_quote() {
        let caster = CasterFacts::default();
        let player = PlayerFacts { money: 100, ..Default::default() };
        let quoted = |button: &CommandButton, caster: &CasterFacts<'_>, quote| {
            command_state(button, caster, &player, None, quote).availability
        };
        let mut train = button("UNIT_BUILD", Options::NONE);
        assert_eq!(quoted(&train, &caster, Some(BuildQuote::Unbuildable)), Hidden);
        assert_eq!(quoted(&train, &caster, Some(BuildQuote::Blocked)), Restricted);
        assert_eq!(quoted(&train, &caster, Some(BuildQuote::Available)), Available);
        let full = CasterFacts { queue_length: MAX_BUILD_QUEUE, ..Default::default() };
        assert_eq!(quoted(&train, &full, Some(BuildQuote::Available)), Restricted);
        train.purchase_cost = 101;
        assert_eq!(quoted(&train, &caster, None), Restricted);
        train.purchase_cost = 100;
        assert_eq!(quoted(&train, &caster, None), Available);

        let build = button("DOZER_CONSTRUCT", Options::NONE);
        let busy = CasterFacts { builder_busy: true, ..Default::default() };
        assert_eq!(quoted(&build, &busy, Some(BuildQuote::Available)), Restricted);
        assert_eq!(quoted(&build, &full, Some(BuildQuote::Available)), Available);
    }

    #[test]
    fn upgrades_are_taken_per_player_or_per_object() {
        let names = ["Upgrade_X".to_string()];
        let mut research = button("PLAYER_UPGRADE", Options::NONE);
        research.upgrade = "Upgrade_X".into();
        research.parsed_science_required = vec![SCIENCE_INVALID, 7];
        let caster = CasterFacts::default();
        let ask = |button: &CommandButton, caster: &CasterFacts<'_>, player: PlayerFacts<'_>| {
            command_state(button, caster, &player, None, None).availability
        };
        let scholar = PlayerFacts { sciences: &[3, 7], ..Default::default() };
        assert_eq!(ask(&research, &caster, PlayerFacts::default()), Restricted);
        assert_eq!(ask(&research, &caster, scholar), Available);
        assert_eq!(ask(&research, &caster, PlayerFacts { upgrades: &names, ..scholar }), CantAfford);
        assert_eq!(
            ask(&research, &caster, PlayerFacts { queued_upgrades: &names, ..scholar }),
            CantAfford
        );

        // The player's research does not equip this particular object.
        let equip = CommandButton { command: "OBJECT_UPGRADE".into(), ..research };
        let both = PlayerFacts { upgrades: &names, queued_upgrades: &names, ..scholar };
        assert_eq!(ask(&equip, &caster, both), Available);
        for caster in [
            CasterFacts { upgrades: &names, ..Default::default() },
            CasterFacts { queued_upgrades: vec!["upgrade_x"], ..Default::default() },
            CasterFacts { unaffected_upgrades: vec!["Upgrade_X"], ..Default::default() },
        ] {
            assert_eq!(ask(&equip, &caster, scholar), CantAfford);
        }
    }

    #[test]
    fn weapons_follow_their_own_slot() {
        let caster = CasterFacts {
            weapons: [WeaponState::Ready, WeaponState::Reloading, WeaponState::Missing],
            active_weapon: 1,
            ..Default::default()
        };
        let slot = |command: &str, options, weapon_slot| CommandButton {
            weapon_slot,
            ..button(command, options)
        };
        use WeaponSlotType::{Primary, Secondary, Tertiary};
        assert_eq!(state(&slot("FIRE_WEAPON", Options::NONE, Primary), &caster), Available);
        assert_eq!(state(&slot("FIRE_WEAPON", Options::NONE, Secondary), &caster), NotReady);
        assert_eq!(state(&slot("FIRE_WEAPON", Options::NONE, Tertiary), &caster), Restricted);
        assert_eq!(state(&slot("SWITCH_WEAPON", Options::NONE, Primary), &caster), Available);
        assert_eq!(state(&slot("SWITCH_WEAPON", Options::NONE, Secondary), &caster), Active);
        assert_eq!(state(&slot("SWITCH_WEAPON", Options::NONE, Tertiary), &caster), Restricted);

        let clear = slot("FIRE_WEAPON", Options::USES_MINE_CLEARING_WEAPONSET, Tertiary);
        assert_eq!(state(&clear, &caster), Available);
        assert_eq!(state(&clear, &CasterFacts { mine_clearing: true, ..caster }), Restricted);
    }

    #[test]
    fn special_powers_recharge_detonate_and_stay_busy_on_their_own() {
        let plant = button("SPECIAL_POWER", Options::CONTEXTMODE_COMMAND);
        let detonate = button("SPECIAL_POWER", Options::NONE);
        let ask = |button: &CommandButton, power| {
            command_state(button, &CasterFacts::default(), &PlayerFacts::default(), power, None)
        };
        let ready = PowerState { ready: true, progress: 1., ..Default::default() };
        assert_eq!(ask(&plant, None).availability, Restricted);
        assert_eq!(
            ask(&plant, Some(PowerState { ready: false, progress: 0.46, ..ready })),
            CommandState { availability: NotReady, clock_percent: Some(46) }
        );
        let empty = Some(PowerState { nothing_to_detonate: true, ..ready });
        assert_eq!(ask(&plant, empty).availability, Available);
        assert_eq!(ask(&detonate, empty).availability, Restricted);
        let busy = Some(PowerState { in_use: true, ..ready });
        assert_eq!(ask(&plant, busy).availability, Restricted);
    }

    #[test]
    fn a_strategy_center_marks_its_plan_and_stops_only_its_artillery() {
        let hold = button("SPECIAL_POWER", Options::OPTION_TWO);
        let bombard = button("SPECIAL_POWER", Options::OPTION_ONE);
        let stop = button("STOP", Options::OPTION_ONE);
        let power = Some(PowerState { ready: true, in_use: true, ..Default::default() });
        let mut caster = CasterFacts {
            battle_plans: Some(BattlePlanState {
                chosen: Some(BattlePlan::HoldTheLine),
                bombarding: false,
            }),
            ..Default::default()
        };
        let ask = |button: &CommandButton, caster: &CasterFacts<'_>| {
            command_state(button, caster, &PlayerFacts::default(), power, None).availability
        };
        assert_eq!(ask(&hold, &caster), Active);
        assert_eq!(ask(&bombard, &caster), Available);
        assert_eq!(ask(&stop, &caster), Restricted);
        caster.battle_plans.as_mut().unwrap().bombarding = true;
        assert_eq!(ask(&stop, &caster), Available);
        assert_eq!(ask(&stop, &CasterFacts::default()), Available);
    }

    #[test]
    fn remaining_commands_read_one_fact_each() {
        let idle = CasterFacts::default();
        let able = CasterFacts {
            occupants: 1,
            rappellers: 1,
            dock_open: true,
            overcharged: true,
            ..Default::default()
        };
        for (command, without, with) in [
            ("EVACUATE", Restricted, Available),
            ("COMBATDROP", Restricted, Available),
            ("EXECUTE_RAILED_TRANSPORT", Restricted, Available),
            ("TOGGLE_OVERCHARGE", Available, Active),
        ] {
            let button = button(command, Options::NONE);
            assert_eq!(state(&button, &idle), without, "{command}");
            assert_eq!(state(&button, &able), with, "{command}");
        }
        let hack = button("HACK_INTERNET", Options::NONE);
        assert_eq!(state(&hack, &idle), Available);
        assert_eq!(state(&hack, &CasterFacts { hacking: true, ..idle }), Restricted);
    }

    #[test]
    fn a_shared_button_is_hidden_by_any_member_and_enabled_by_any_member() {
        let shared = |states: &[CommandAvailability]| {
            shared_command_state(states.iter().copied().map(CommandState::from)).availability
        };
        assert_eq!(shared(&[Active]), Active);
        assert_eq!(shared(&[NotReady]), NotReady);
        assert_eq!(shared(&[Active, Restricted]), Available);
        assert_eq!(shared(&[Restricted, Active]), Available);
        assert_eq!(shared(&[Available, NotReady, Restricted]), Available);
        assert_eq!(shared(&[Restricted, NotReady]), NotReady);
        assert_eq!(shared(&[Available, Hidden]), Hidden);
        assert_eq!(shared(&[]), Restricted);
    }
}
