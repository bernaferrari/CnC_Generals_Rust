//! Turns pressed command buttons into orders
//! (`ControlBar::processCommandUI`, ControlBarCommandProcessing.cpp).
//!
//! A press waits for the next tick. There it is checked against the frame the
//! player saw, and either becomes a command or arms a click on the map.

use super::*;
use crate::command_system::{
    ButtonPower, CommandType, PowerTarget, SpecialPowerType, WeaponSlot, WeaponTarget,
};
use crate::game_logic::{GuardMode, ObjectId};
use crate::unit_control::UnitControlSystem;
use game_client::gui::control_bar::{ButtonPress, CommandButton, NativeCommand};
use game_engine::common::rts::WeaponSlotType;
use generals_game_domain::command_options::SpecialPowerCommandOption as Options;

#[cfg(test)]
mod tests;

/// The longest production queue that one press can fill.
const FULL_QUEUE: u32 = generals_sim::command::MAX_BUILD_QUEUE as u32;

/// A press with the quantity its modifier keys asked for.
pub(super) struct ButtonOrder {
    press: ButtonPress,
    quantity: u32,
}

impl ButtonOrder {
    fn new(press: ButtonPress, keys: &HashSet<Key>) -> Self {
        let quantity = if keys.contains(&Key::Named(NamedKey::Control)) {
            FULL_QUEUE
        } else if keys.contains(&Key::Named(NamedKey::Shift)) {
            5
        } else {
            1
        };
        Self { press, quantity }
    }
}

/// What a button does, from its authored `Command`.
#[derive(Debug, Clone, PartialEq)]
enum Action {
    Order(CommandType),
    Aim(Aim),
    Train,
    Research,
    Build,
    CancelConstruction,
    LetOut,
    SelectMatching,
    BuyScience,
    Power,
    BuildWithPower { shortcut: bool },
}

/// An order that waits for a click on the map.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Aim {
    Weapon(PendingWeaponCommand),
    UnitAbility(PendingUnitAbility),
    AttackMove,
    Guard(GuardMode),
    RallyPoint,
    CombatDrop(PendingCombatDropCommand),
    Beacon,
}

impl Action {
    fn of(button: &CommandButton) -> Option<Self> {
        use Action::*;
        let options = button.options_bits;
        Some(match button.command.trim().to_ascii_uppercase().as_str() {
            "DOZER_CONSTRUCT" => Build,
            "DOZER_CONSTRUCT_CANCEL" => CancelConstruction,
            "UNIT_BUILD" => Train,
            "PLAYER_UPGRADE" | "OBJECT_UPGRADE" => Research,
            "PURCHASE_SCIENCE" => BuyScience,
            "SELECT_ALL_UNITS_OF_TYPE" => SelectMatching,
            "EXIT_CONTAINER" => LetOut,
            "SPECIAL_POWER" | "SPECIAL_POWER_FROM_SHORTCUT" => Power,
            "SPECIAL_POWER_CONSTRUCT" => BuildWithPower { shortcut: false },
            "SPECIAL_POWER_CONSTRUCT_FROM_SHORTCUT" => BuildWithPower { shortcut: true },

            "STOP" => Order(CommandType::Stop),
            "EVACUATE" => Order(CommandType::Evacuate),
            "EXECUTE_RAILED_TRANSPORT" => Order(CommandType::ExecuteRailedTransport),
            "HACK_INTERNET" => Order(CommandType::HackInternet),
            "TOGGLE_OVERCHARGE" => Order(CommandType::ToggleOvercharge),
            "BEACON_DELETE" => Order(CommandType::RemoveBeacon),
            // MSG_SELL names no object: it sells the selection.
            "SELL" => Order(CommandType::Sell { object_id: ObjectId(0) }),
            "SWITCH_WEAPON" => {
                Order(CommandType::SwitchWeapons { slot: button.weapon_slot as u8 })
            }
            "FIRE_WEAPON" if Options::from_bits_retain(options).needs_target() => {
                Aim(self::Aim::Weapon(PendingWeaponCommand {
                    weapon_slot: weapon_slot(button),
                    max_shots_to_fire: button.max_shots_to_fire,
                    options,
                }))
            }
            // The demolition general's suicide has an order of its own.
            "FIRE_WEAPON" if button.name.eq_ignore_ascii_case("Demo_Command_TertiarySuicide") => {
                Order(CommandType::DemoTertiarySuicide)
            }
            "FIRE_WEAPON" => Order(CommandType::DoWeapon {
                weapon_slot: weapon_slot(button),
                max_shots_to_fire: button.max_shots_to_fire,
                target: WeaponTarget::None,
            }),

            "ATTACK_MOVE" => Aim(self::Aim::AttackMove),
            "GUARD" => Aim(self::Aim::Guard(GuardMode::Normal)),
            "GUARD_WITHOUT_PURSUIT" => Aim(self::Aim::Guard(GuardMode::WithoutPursuit)),
            "GUARD_FLYING_UNITS_ONLY" => Aim(self::Aim::Guard(GuardMode::FlyingUnitsOnly)),
            "SET_RALLY_POINT" => Aim(self::Aim::RallyPoint),
            "COMBATDROP" => Aim(self::Aim::CombatDrop(PendingCombatDropCommand { options })),
            "PLACE_BEACON" => Aim(self::Aim::Beacon),
            "HIJACK_VEHICLE" => Aim(self::Aim::UnitAbility(PendingUnitAbility::Hijack)),
            "SABOTAGE_BUILDING" => Aim(self::Aim::UnitAbility(PendingUnitAbility::Sabotage)),
            "CONVERT_TO_CARBOMB" => {
                Aim(self::Aim::UnitAbility(PendingUnitAbility::ConvertToCarbomb))
            }
            _ => return None,
        })
    }

    /// Orders that make sense without a unit to carry them out.
    fn allows_empty_selection(&self) -> bool {
        matches!(
            self,
            Self::Order(CommandType::Stop | CommandType::RemoveBeacon) | Self::Aim(Aim::Beacon)
        )
    }

    /// Queues and placements leave a pending placement as it is.
    fn replaces_placement(&self) -> bool {
        !matches!(self, Self::Train | Self::Research | Self::Build | Self::BuildWithPower { .. })
    }
}

fn weapon_slot(button: &CommandButton) -> WeaponSlot {
    match button.weapon_slot {
        WeaponSlotType::Primary => WeaponSlot::Primary,
        WeaponSlotType::Secondary => WeaponSlot::Secondary,
        WeaponSlotType::Tertiary => WeaponSlot::Tertiary,
    }
}

/// Who carries out a button.
struct Casters {
    units: Vec<ObjectId>,
    /// A special-power shortcut acts through its building and leaves the
    /// player's selection alone.
    shortcut: bool,
}

impl CnCGameEngine {
    /// Press a command button that the HUD drew. Returns whether it still
    /// shows the same command.
    #[cfg(gpui_menu_native)]
    pub(super) fn press_command_button(&mut self, shown: &NativeCommand) -> bool {
        let player = self.local_player_id_for_ui();
        let Some(press) = self.control.control_bar.press(shown, player) else {
            return false;
        };
        self.play_receiving_ui_cue("GUICommandBarClick", None);
        // ControlBarCommandProcessing.cpp:183-189
        let voice = press.button.unit_specific_sound.playable_event_name().to_owned();
        if !voice.is_empty() {
            self.play_receiving_ui_cue(&voice, Some(player));
        }
        self.queue_button_press(press);
        true
    }

    #[cfg(gpui_menu_native)]
    pub(super) fn press_promotion_button(&mut self, name: &str) {
        let player = self.local_player_id_for_ui();
        if let Some(press) = self.control.control_bar.press_promotion(name, player) {
            self.queue_button_press(press);
        }
    }

    fn queue_button_press(&mut self, press: ButtonPress) {
        let order = ButtonOrder::new(press, &self.keyboard.keys_pressed);
        self.orders.pending_button_orders.push(order);
    }

    /// Carry out the buttons pressed since the last tick.
    pub(super) fn carry_out_button_orders(&mut self) {
        let orders = std::mem::take(&mut self.orders.pending_button_orders);
        if !matches!(self.transition.current_state, GameState::InGame)
            || !self.lookat_input_enabled()
        {
            return;
        }
        for order in orders {
            let name = order.press.button.name.clone();
            if let Err(reason) = self.carry_out_button(order) {
                debug!("command button {name} did nothing: {reason}");
            }
        }
    }

    fn carry_out_button(
        &mut self,
        ButtonOrder { press, quantity }: ButtonOrder,
    ) -> Result<(), &'static str> {
        let ButtonPress { button, player_id: player, .. } = &press;
        if *player != self.local_player_id_for_ui() {
            return Err("it belongs to another player");
        }
        let action = Action::of(button).ok_or("its command is unknown")?;
        if action.replaces_placement() && self.orders.pending_structure_placement.is_some() {
            self.cancel_structure_placement_from_ui();
        }
        let (order, units) = match action {
            Action::Train => return self.train(&press, quantity),
            Action::Research => {
                let units = self.local_bar_units(&press.casters);
                if units.is_empty() {
                    return Err("no selected object can research it");
                }
                self.host_set_selection(*player, units.clone());
                let upgrade_name = button.upgrade.clone();
                (CommandType::QueueUpgrade { upgrade_name }, units)
            }
            Action::BuyScience => {
                let world = self.host_game_logic();
                let science_name = button
                    .science_required
                    .iter()
                    .find(|name| world.player_can_purchase_science(*player, name))
                    .ok_or("the player cannot buy its science")?
                    .clone();
                (CommandType::PurchaseScience { science_name }, Vec::new())
            }
            Action::SelectMatching => return self.select_matching(*player, &button.object),
            Action::LetOut => {
                self.casters(&press, None, false)?;
                (CommandType::Exit, vec![self.passenger(press.passenger)?])
            }
            Action::Build => return self.place_building(&press),
            Action::BuildWithPower { shortcut } => {
                return self.place_building_with_power(&press, shortcut);
            }
            Action::Power => match self.use_power(&press)? {
                Some(order) => order,
                None => return Ok(()),
            },
            Action::CancelConstruction => {
                let units = self.casters(&press, None, false)?.units;
                (CommandType::DozerCancelConstruct { object_id: units[0] }, units)
            }
            Action::Order(ref order) => {
                let casters = self.casters(&press, None, action.allows_empty_selection())?;
                (order.clone(), casters.units)
            }
            Action::Aim(ref aim) => {
                let casters = self.casters(&press, None, action.allows_empty_selection())?;
                return self.take_aim(*player, casters.units, aim.clone());
            }
        };
        self.queue_bar_command(*player, units, order);
        Ok(())
    }

    /// The objects behind a button. Ordinary buttons act on the selection they
    /// were shown for, and grey out if they work only once.
    fn casters(
        &mut self,
        press: &ButtonPress,
        power: Option<&str>,
        allow_empty: bool,
    ) -> Result<Casters, &'static str> {
        let ButtonPress { button, player_id: player, .. } = press;
        if let Some(power) = power
            && let Some(source) =
                self.game_logic.shortcut_command_source(*player, &button.name, power)?
        {
            return Ok(Casters { units: vec![source], shortcut: true });
        }
        let units = self.local_bar_units(&press.casters);
        if units.is_empty() && !allow_empty {
            return Err("nothing selected can carry it out");
        }
        if !units.is_empty() {
            // ControlBarCommandProcessing.cpp:167-178
            if button.options_bits & Options::SINGLE_USE_COMMAND.bits() != 0 {
                for id in &units {
                    if let Some(object) = self.game_logic.host_object_mut(*id) {
                        object.mark_single_use_command_used();
                    }
                }
            }
            self.host_set_selection(*player, units.clone());
        }
        Ok(Casters { units, shortcut: false })
    }

    fn train(&mut self, press: &ButtonPress, quantity: u32) -> Result<(), &'static str> {
        let mut factories = self.local_bar_units(&press.casters);
        factories.retain(|id| self.ui_object_can_produce(*id));
        if factories.is_empty() {
            return Err("nothing selected can produce it");
        }
        self.host_set_selection(press.player_id, factories);
        self.queue_unit_production_from_ui(&press.button.object, quantity);
        let played = self.player_clicks_count_as_evidence();
        self.host.interactive_playability.note_control_bar_production(played);
        Ok(())
    }

    fn place_building(&mut self, press: &ButtonPress) -> Result<(), &'static str> {
        let template = &press.button.object;
        let builder = self
            .casters(press, None, false)?
            .units
            .into_iter()
            .find(|id| self.ui_object_is_dozer(*id))
            .ok_or("no dozer or worker is selected")?;
        if self.can_place(builder, template) {
            self.begin_structure_placement_from_ui(template);
            self.note_placement();
        }
        Ok(())
    }

    fn place_building_with_power(
        &mut self,
        press: &ButtonPress,
        shortcut: bool,
    ) -> Result<(), &'static str> {
        let button = &press.button;
        let power = button.special_power_template.as_deref().ok_or("it names no power")?;
        let casters = self.casters(press, shortcut.then_some(power), false)?;
        let producer = casters.units[0];
        if !self.can_place(producer, &button.object) {
            return Ok(());
        }
        self.begin_structure_placement_from_ui_for_source(&button.object, producer);
        if !self.game_logic.arm_special_power_construction(
            producer,
            &button.name,
            power,
            button.options_bits,
            &button.object,
        ) {
            self.cancel_structure_placement_from_ui();
            return Err("its building cannot use the power now");
        }
        self.note_placement();
        Ok(())
    }

    /// A power without a target is used at once; others wait for a click.
    fn use_power(
        &mut self,
        press: &ButtonPress,
    ) -> Result<Option<(CommandType, Vec<ObjectId>)>, &'static str> {
        let button = &press.button;
        let name = button.special_power_template.as_deref().ok_or("it names no power")?;
        let casters = self.casters(press, Some(name), false)?;
        let power = ButtonPower::from_template(name, button.options_bits)
            .ok_or("its power is unknown")?;
        let targeted = Options::from_bits_retain(button.options_bits).needs_target();
        let power_type = match power {
            ButtonPower::PlantBoobyTrap => {
                self.arm_pending_unit_ability(PendingUnitAbility::PlantBoobyTrap);
                return Ok(None);
            }
            ButtonPower::Named(
                SpecialPowerType::BurtonRemoteCharges | SpecialPowerType::DemoKellRemoteCharges,
            ) if !targeted => {
                return Ok(Some((CommandType::DetonateRemoteDemoCharges, casters.units)));
            }
            ButtonPower::BattlePlan(power) | ButtonPower::Named(power) => power,
        };
        if power_type == SpecialPowerType::HackerDisableBuilding
            && !self.host_control_bar_selection_has_ready_hacker_disable(&casters.units)
        {
            return Err("no selected hacker is ready");
        }
        if !targeted {
            let order = CommandType::DoSpecialPower { power_type, target: PowerTarget::None };
            return Ok(Some((order, casters.units)));
        }
        let cursor = Self::radius_cursor_type_for_special_power(&power_type);
        let click = if casters.shortcut {
            PendingMapCommand::ShortcutSpecialPower {
                power_type,
                command_name: button.name.clone(),
                power_name: name.to_owned(),
                options: button.options_bits,
            }
        } else {
            PendingMapCommand::SpecialPower(power_type)
        };
        self.wait_for_click(click, cursor);
        Ok(None)
    }

    fn take_aim(
        &mut self,
        player: u32,
        units: Vec<ObjectId>,
        aim: Aim,
    ) -> Result<(), &'static str> {
        let (click, cursor) = match aim {
            Aim::AttackMove => {
                self.toggle_attack_move_from_ui();
                return Ok(());
            }
            Aim::UnitAbility(ability) => {
                self.arm_pending_unit_ability(ability);
                return Ok(());
            }
            Aim::Weapon(weapon) => {
                let cursor = if weapon.uses_mine_clearing_weapon_set() {
                    let detail = CommandType::SetMineClearingDetail { enabled: true };
                    self.queue_bar_command(player, units, detail);
                    "CLEARMINES"
                } else {
                    "ATTACK_DAMAGE_AREA"
                };
                (PendingMapCommand::Weapon(weapon), cursor)
            }
            Aim::Guard(mode) => (PendingMapCommand::Guard(mode), "GUARD_AREA"),
            Aim::RallyPoint => (PendingMapCommand::SetRallyPoint, "FRIENDLY_SPECIALPOWER"),
            Aim::CombatDrop(drop) => (PendingMapCommand::CombatDrop(drop), "COMBATDROP"),
            Aim::Beacon => {
                if !crate::command_executor::host_local_player_can_place_beacon(
                    &self.game_logic,
                    player,
                ) {
                    return Err("the player has no beacon left");
                }
                (PendingMapCommand::PlaceBeacon, "RADAR")
            }
        };
        self.wait_for_click(click, cursor);
        Ok(())
    }

    fn wait_for_click(&mut self, click: PendingMapCommand, cursor: &str) {
        self.orders.pending_map_command = Some(click);
        self.arm_radius_cursor_for_pending(cursor);
    }

    fn select_matching(&mut self, player: u32, template: &str) -> Result<(), &'static str> {
        let frame = self.last_presentation_frame.as_ref().ok_or("no frame is shown")?;
        let team = frame.local_team();
        let units: Vec<_> = frame
            .objects
            .iter()
            .filter(|object| {
                object.team == team
                    && object.template_name.eq_ignore_ascii_case(template)
                    && UnitControlSystem::presentation_is_selectable(object)
            })
            .map(|object| object.id)
            .collect();
        if units.is_empty() {
            return Err("the player has no such unit");
        }
        self.host_set_selection(player, units);
        Ok(())
    }

    /// GameLogicDispatch.cpp:978-1004: MSG_EXIT names the passenger.
    fn passenger(&self, id: Option<u32>) -> Result<ObjectId, &'static str> {
        let id = ObjectId(id.ok_or("the seat is empty")?);
        self.last_presentation_frame
            .as_ref()
            .and_then(|frame| {
                let team = frame.local_team();
                frame.objects.matching(id, |row| !row.destroyed && row.team == team)
            })
            .map(|row| row.id)
            .ok_or("the passenger is gone")
    }

    /// Checks a placement as ControlBarCommandProcessing.cpp:222-247 does, and
    /// tells the player why it fails.
    fn can_place(&mut self, producer: ObjectId, template: &str) -> bool {
        let result = self.game_logic.can_make_unit_for_place(producer, template);
        !self.report_placement_can_make_failure(result)
    }

    fn note_placement(&mut self) {
        let played = self.player_clicks_count_as_evidence();
        self.host.interactive_playability.note_control_bar_construct_arm(played);
    }

    /// Automated checks look for a player at a visible offline match.
    fn player_clicks_count_as_evidence(&self) -> bool {
        use crate::game_logic::GameMode::{SinglePlayer, Skirmish};
        !self.host.headless
            && self.runtime_host_window_visible()
            && matches!(self.match_view.game_mode, Some(SinglePlayer | Skirmish))
    }

    fn local_bar_units(&self, ids: &[u32]) -> Vec<ObjectId> {
        self.last_presentation_frame
            .as_ref()
            .map_or_else(Vec::new, |frame| selectable_units(frame, ids))
    }

    #[cfg(gpui_menu_native)]
    pub(super) fn cancel_builder_site(&mut self, builder: ObjectId, site: ObjectId) {
        let player = self.local_player_id_for_ui();
        if !self.host_effective_input_enabled()
            || self.presentation_or_boot_in_replay_game()
            || self.ui_selected_ids(player).as_slice() != [builder]
            || !self.game_logic.host_object(builder).is_some_and(|worker| {
                worker.owner_player_id == Some(player)
                    && worker.dozer_task_build_target() == Some(site)
            })
            || !self.game_logic.host_object(site).is_some_and(|building| {
                building.owner_player_id == Some(player)
                    && building.status.under_construction
                    && !building.status.sold
            })
        {
            return;
        }
        // The command carries the site ID explicitly. Leave the builder selected.
        let cancel = CommandType::DozerCancelConstruct { object_id: site };
        self.queue_bar_command(player, vec![site], cancel);
    }

    /// The simulation carries the order out in its next command phase.
    fn queue_bar_command(
        &mut self,
        player_id: u32,
        selected_units: Vec<ObjectId>,
        command_type: CommandType,
    ) {
        let held = |key| self.keyboard.keys_pressed.contains(&Key::Named(key));
        let modifier_keys = crate::command_system::ModifierKeys {
            shift: held(NamedKey::Shift),
            ctrl: held(NamedKey::Control),
            alt: held(NamedKey::Alt),
        };
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type,
            player_id,
            command_id: 0,
            timestamp: game_engine::common::clock::wall_time(),
            selected_units,
            modifier_keys,
        });
    }
}

/// Preserve click order. Imported frames can repeat an ID, so any eligible
/// row can admit it, even if the first row is hidden or belongs to a peer.
fn selectable_units(
    frame: &crate::presentation_frame::PresentationFrame,
    ids: &[u32],
) -> Vec<ObjectId> {
    let team = frame.local_team();
    let mut seen = game_engine::common::fast_hash::FxHashSet::default();
    ids.iter()
        .copied()
        .map(ObjectId)
        .filter(|&id| ids.len() == 1 || seen.insert(id))
        .filter(|&id| {
            frame
                .objects
                .matching(id, |row| {
                    row.team == team && UnitControlSystem::presentation_is_selectable(row)
                })
                .is_some()
        })
        .collect()
}
