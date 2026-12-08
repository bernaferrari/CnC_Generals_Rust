//! Command button system – partial port of the legacy WW3D/Generals command button model.
//!
//! The original C++ implementation couples `CommandButton` to a substantial amount of UI and
//! scripting infrastructure.  For now we focus on the data that gameplay systems require while
//! providing helpers that mirror the science gating behaviour used by the control bar.

use crate::action_manager::TheActionManager;
use crate::common::*;
use crate::helpers::TheThingFactory;
use crate::object::special_power_template::find_or_create_special_power_template;
use crate::object::update::special_power_update::SpecialPowerCommandOption;
use crate::upgrade::UpgradeTemplate;
use crate::upgrade::center::{UpgradeCenter, with_upgrade_center};
use game_engine::common::ini::ini_command_button as common_buttons;
use game_engine::common::rts::{
    SCIENCE_INVALID, ScienceAccess, ScienceStore, ScienceType, get_science_store,
};
use std::collections::HashMap;
use std::sync::Arc;

/// Name-keyed replacement for C++'s resolved `CommandButton*` catalog identity.
///
/// The C++ lookup is an exact `AsciiString` comparison.  The uppercase retry is
/// the narrow compatibility rule already used by the port for legacy callers
/// that lost the authored capitalization; mixed-case spellings are not folded.
pub(crate) fn find_button_exact_then_uppercase<'a>(
    catalog: &'a HashMap<String, CommandButton>,
    name: &str,
) -> Option<&'a CommandButton> {
    catalog.get(name).or_else(|| {
        let uppercase = name.to_ascii_uppercase();
        catalog.get(uppercase.as_str())
    })
}

/// Trait describing the bits of player state required to evaluate science gating.
///
/// The legacy C++ code queries `Player::hasScience`, `isScienceDisabled`, `isScienceHidden`, and
/// the player's current science purchase points.  We abstract those requirements behind this trait
/// so call-sites can work with either the Rust `Player` type or test doubles.
pub trait SciencePlayerAccess: ScienceAccess {
    /// Returns true when the specified science has been explicitly disabled via scripting.
    fn is_science_disabled(&self, science: ScienceType) -> bool;
    /// Returns true when the specified science should be hidden from UI.
    fn is_science_hidden(&self, science: ScienceType) -> bool;
    /// Returns the number of remaining purchase points available to the player.
    fn science_purchase_points(&self) -> i32;
}

/// Outcome of evaluating a command button's science requirements for a specific player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScienceRequirementStatus {
    pub science: ScienceType,
    pub owned: bool,
    pub disabled: bool,
    pub hidden: bool,
    pub prereqs_met: bool,
    pub root_prereqs_met: bool,
    pub purchase_points: i32,
    pub cost: i32,
}

impl ScienceRequirementStatus {
    /// Returns true when the science should be completely hidden from the player.
    pub fn should_be_hidden(&self) -> bool {
        self.hidden || !self.root_prereqs_met
    }

    /// Returns true when the button should be disabled (greyed out) for the player.
    pub fn should_be_disabled(&self) -> bool {
        self.disabled
            || self.should_be_hidden()
            || self.owned
            || !self.prereqs_met
            || self.cost <= 0
            || self.cost > self.purchase_points
    }

    /// Returns true when the player is eligible to purchase this science right now.
    pub fn can_purchase(&self) -> bool {
        !self.should_be_hidden()
            && !self.disabled
            && !self.owned
            && self.prereqs_met
            && self.cost > 0
            && self.cost <= self.purchase_points
    }
}

/// Maximum commands per command set
// Moved to generals_game_domain::primitives under hq-z1ahpj.1; re-exported so
// `gamelogic::command_button::MAX_COMMANDS_PER_SET` keeps resolving.
pub use generals_game_domain::primitives::MAX_COMMANDS_PER_SET;

/// Core command button data.
///
/// C++ has no numeric command-button identifier: identity within one
/// ControlBar session is the `CommandButton*` itself, and the stable
/// cross-boundary key is the button's name (`findCommandButton(AsciiString)`).
#[derive(Debug, Clone)]
pub struct CommandButton {
    pub name: String,
    pub tooltip: String,
    pub cost: Money,
    command_type: crate::commands::command::CommandType,
    /// C++ `CommandButton::m_command` (`PLAYER_UPGRADE` / `OBJECT_UPGRADE`).
    /// Mapped `command_type` stays `QueueUpgrade` for MSG_QUEUE_UPGRADE.
    gui_command: String,
    weapon_slot: crate::weapon::WeaponSlotType,
    max_shots_to_fire: i32,
    special_power_template:
        Option<Arc<crate::object::special_power_template::SpecialPowerTemplate>>,
    /// Exact `Object =` identity from the parsed CommandButton definition.
    ///
    /// Keep this independently of the resolved template pointer: a parsed
    /// CommandSet can still be queried safely while object references are
    /// being refreshed during startup.
    object_template_name: Option<String>,
    thing_template: Option<Arc<dyn crate::common::ThingTemplate>>,
    upgrade_template: Option<Arc<UpgradeTemplate>>,
    options_bits: u32,
    required_sciences: Vec<ScienceType>,
}

/// Command set - collection of command buttons.
#[derive(Debug, Clone)]
pub struct CommandSet {
    pub name: String,
    /// Authored INI slots (C++ `CommandSet::m_command`). Runtime script slot
    /// overrides never mutate this array; they live only in GameLogic's table.
    pub buttons: Vec<Option<CommandButton>>,
    /// Name-keyed equivalent of the owning ControlBar catalog C++ uses when a
    /// script override supplies a `CommandButton*`. Shared immutable catalog
    /// storage lets `get_command_button` return a catalog button by reference.
    pub(crate) catalog: Option<Arc<HashMap<String, CommandButton>>>,
    /// The owning world's GameLogic override table (see
    /// `control_bar::ControlBarOverrides`); `None` for an unbound set.
    pub(crate) overrides: Option<crate::control_bar::ControlBarOverrides>,
}

impl CommandSet {
    pub fn new(name: String) -> Self {
        Self {
            name,
            buttons: vec![None; MAX_COMMANDS_PER_SET],
            catalog: None,
            overrides: None,
        }
    }

    pub(crate) fn set_catalog(&mut self, catalog: Arc<HashMap<String, CommandButton>>) {
        self.catalog = Some(catalog);
    }

    pub(crate) fn with_overrides(
        mut self,
        overrides: Option<crate::control_bar::ControlBarOverrides>,
    ) -> Self {
        self.overrides = overrides;
        self
    }

    /// C++ `GameLogic::findControlBarOverride` on this set's own world.
    fn slot_override(&self, slot: i32) -> SlotOverride {
        let Some(overrides) = self.overrides.as_ref() else {
            return SlotOverride::None;
        };
        match overrides
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .button(&self.name, slot)
        {
            None => SlotOverride::None,
            Some(None) => SlotOverride::Removed,
            Some(Some(name)) => SlotOverride::Replaced(name.to_owned()),
        }
    }

    pub fn set_command_button(&mut self, index: usize, button: Option<CommandButton>) -> bool {
        if index >= MAX_COMMANDS_PER_SET {
            return false;
        }
        self.buttons[index] = button;
        true
    }

    /// C++ `CommandSet::getCommandButton` — consult `GameLogic::findControlBarOverride`.
    ///
    /// Script-removed slots (`doRemoveCommandBarButton`) return `None` even when
    /// the INI CommandSet still holds a button. Added/replaced slots resolve
    /// the override button by name from the ControlBar catalog.
    pub fn get_command_button(&self, index: usize) -> Option<&CommandButton> {
        if index >= MAX_COMMANDS_PER_SET {
            return None;
        }
        match self.slot_override(index as i32) {
            SlotOverride::Removed => None,
            SlotOverride::Replaced(name) => self
                .catalog
                .as_ref()
                .and_then(|catalog| find_button_exact_then_uppercase(catalog, &name)),
            SlotOverride::None => self.buttons.get(index).and_then(Option::as_ref),
        }
    }
}

impl CommandButton {
    pub fn new(name: String, tooltip: String, cost: Money) -> Self {
        Self {
            name,
            tooltip,
            cost,
            command_type: crate::commands::command::CommandType::Invalid,
            gui_command: String::new(),
            weapon_slot: crate::weapon::WeaponSlotType::Primary,
            max_shots_to_fire: i32::MAX,
            special_power_template: None,
            object_template_name: None,
            thing_template: None,
            upgrade_template: None,
            options_bits: 0,
            required_sciences: Vec::new(),
        }
    }

    /// Construct the minimal command object passed to
    /// `SpecialPowerUpdateInterface::isPowerCurrentlyInUse` by
    /// `ControlBar::getCommandAvailability`. Only option bits and the special
    /// power template are observable to that interface; the availability probe
    /// is not admitted to any command-set catalog.
    pub fn availability_probe(
        options_bits: u32,
        special_power_template: Option<Arc<crate::object::special_power_template::SpecialPowerTemplate>>,
    ) -> Self {
        let mut button = Self::new(String::new(), String::new(), 0);
        button.options_bits = options_bits;
        button.special_power_template = special_power_template;
        button
    }

    /// Override the mapped GUI command type (tests and synthetic buttons).
    pub fn with_command_type(
        mut self,
        command_type: crate::commands::command::CommandType,
    ) -> Self {
        self.command_type = command_type;
        self
    }

    pub fn from_common(button: &common_buttons::CommandButton) -> Self {
        let upgrade_template = if button.upgrade.is_empty() {
            None
        } else {
            with_upgrade_center(|center| center.find_upgrade(button.upgrade.as_str()))
        };
        Self::from_common_with_upgrade_template(button, upgrade_template)
    }

    /// Resolve this parsed button against the receiving world's upgrade catalog.
    pub fn from_common_with_upgrade_definitions(
        button: &common_buttons::CommandButton,
        upgrade_definitions: &UpgradeCenter,
    ) -> Self {
        let upgrade_template = if button.upgrade.is_empty() {
            None
        } else {
            upgrade_definitions.find_upgrade(button.upgrade.as_str())
        };
        Self::from_common_with_upgrade_template(button, upgrade_template)
    }

    fn from_common_with_upgrade_template(
        button: &common_buttons::CommandButton,
        upgrade_template: Option<Arc<UpgradeTemplate>>,
    ) -> Self {
        let tooltip = if !button.descriptive_text.is_empty() {
            button.descriptive_text.clone()
        } else {
            button.text_label.clone()
        };

        let command_type = map_gui_command_to_command_type(&button.command);
        let weapon_slot = match button.weapon_slot {
            game_engine::common::rts::WeaponSlotType::Primary => {
                crate::weapon::WeaponSlotType::Primary
            }
            game_engine::common::rts::WeaponSlotType::Secondary => {
                crate::weapon::WeaponSlotType::Secondary
            }
            game_engine::common::rts::WeaponSlotType::Tertiary => {
                crate::weapon::WeaponSlotType::Tertiary
            }
        };

        let special_power_template = button
            .special_power_template
            .as_ref()
            .map(|name| find_or_create_special_power_template(&AsciiString::from(name.as_str())));
        let object_template_name = (!button.object.is_empty()).then(|| button.object.clone());
        let thing_template = object_template_name
            .as_deref()
            .and_then(TheThingFactory::find_template);
        let mut out = Self::new(button.name.clone(), tooltip, button.purchase_cost);
        out.command_type = command_type;
        out.gui_command = button.command.clone();
        out.weapon_slot = weapon_slot;
        out.max_shots_to_fire = button.max_shots_to_fire;
        out.special_power_template = special_power_template;
        out.object_template_name = object_template_name;
        out.thing_template = thing_template;
        out.upgrade_template = upgrade_template;
        out.options_bits = button.options_bits;
        out.required_sciences = button.parsed_science_required.clone();
        out
    }

    /// Adds a science requirement to this command button.
    pub fn add_science_requirement(&mut self, science: ScienceType) {
        if science != SCIENCE_INVALID && !self.required_sciences.contains(&science) {
            self.required_sciences.push(science);
        }
    }

    /// Returns an immutable view of the sciences attached to this button.
    pub fn science_vec(&self) -> &[ScienceType] {
        &self.required_sciences
    }

    /// Get the button's name
    pub fn get_name(&self) -> &str {
        &self.name
    }

    /// Get the command type.
    pub fn get_command_type(&self) -> crate::commands::command::CommandType {
        self.command_type
    }

    /// C++ `getCommandType()` GUI token before MSG mapping.
    pub fn get_gui_command(&self) -> &str {
        &self.gui_command
    }

    /// C++ `GUI_COMMAND_OBJECT_UPGRADE`.
    pub fn is_object_upgrade_command(&self) -> bool {
        self.gui_command.eq_ignore_ascii_case("OBJECT_UPGRADE")
    }

    /// Get the weapon slot.
    pub fn get_weapon_slot(&self) -> crate::weapon::WeaponSlotType {
        self.weapon_slot
    }

    /// Get the special power template for the command, if any.
    pub fn get_special_power_template(
        &self,
    ) -> Option<&std::sync::Arc<crate::object::special_power_template::SpecialPowerTemplate>> {
        self.special_power_template.as_ref()
    }

    /// Get the thing template for unit/build commands.
    pub fn get_thing_template(&self) -> Option<&Arc<dyn crate::common::ThingTemplate>> {
        self.thing_template.as_ref()
    }

    /// Get the exact parsed `Object =` identity for commands that name an
    /// object template.  Unlike [`Self::get_thing_template`], this remains
    /// available if the shared template pointer has not resolved yet.
    pub fn get_object_template_name(&self) -> Option<&str> {
        self.object_template_name.as_deref()
    }

    /// Get the upgrade template for upgrade commands.
    pub fn get_upgrade_template(&self) -> Option<&Arc<UpgradeTemplate>> {
        self.upgrade_template.as_ref()
    }

    /// Get the maximum number of shots to fire when a fire-weapon button is used.
    pub fn get_max_shots_to_fire(&self) -> i32 {
        self.max_shots_to_fire
    }

    /// Get raw command option bits parsed from INI.
    pub fn get_options_bits(&self) -> u32 {
        self.options_bits
    }

    /// Determines whether this command button is a context-sensitive command.
    pub fn is_context_command(&self) -> bool {
        SpecialPowerCommandOption::from_bits_truncate(self.options_bits)
            .contains(SpecialPowerCommandOption::CONTEXTMODE_COMMAND)
    }

    /// Check relationship gating bits against a relationship.
    pub fn is_valid_relationship_target(&self, relationship: Relationship) -> bool {
        let options = SpecialPowerCommandOption::from_bits_truncate(self.options_bits);
        match relationship {
            Relationship::Enemies => {
                options.contains(SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT)
            }
            Relationship::Allies => {
                options.contains(SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT)
            }
            Relationship::Neutral => {
                options.contains(SpecialPowerCommandOption::NEED_TARGET_NEUTRAL_OBJECT)
            }
        }
    }

    /// Validate target object using source player relationship.
    pub fn is_valid_object_target_for_player(
        &self,
        source_player: &crate::player::Player,
        target_obj: &crate::object::Object,
    ) -> bool {
        let Some(team) = target_obj.get_team() else {
            return false;
        };
        let Ok(team_guard) = team.read() else {
            return false;
        };
        let relationship = source_player.get_relationship_with_team(&team_guard);
        self.is_valid_relationship_target(relationship)
    }

    /// Validate target object using source object relationship.
    pub fn is_valid_object_target_for_object(
        &self,
        source_obj: &crate::object::Object,
        target_obj: &crate::object::Object,
    ) -> bool {
        let relationship = source_obj.relationship_to(target_obj);
        self.is_valid_relationship_target(relationship)
    }

    /// Validates whether the command can be used on a target object/location.
    /// Mirrors C++ CommandButton::isValidToUseOn.
    pub fn is_valid_to_use_on(
        &self,
        source_obj: &crate::object::Object,
        target_obj: Option<&crate::object::Object>,
        target_location: Option<&Coord3D>,
        command_source: crate::common::CommandSourceType,
    ) -> bool {
        if let Some(upgrade) = self.upgrade_template.as_ref() {
            if !source_obj.can_produce_upgrade(upgrade) {
                return false;
            }
            if has_upgrade_in_production_queue(source_obj, upgrade.get_name().as_str()) {
                return false;
            }
            return source_obj.affected_by_upgrade(upgrade) && !source_obj.has_upgrade(upgrade);
        }

        let options = SpecialPowerCommandOption::from_bits_truncate(self.options_bits);
        let needs_object_target = options.intersects(
            SpecialPowerCommandOption::NEED_TARGET_ENEMY_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_NEUTRAL_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_ALLY_OBJECT
                | SpecialPowerCommandOption::NEED_TARGET_PRISONER,
        );
        if needs_object_target && target_obj.is_none() {
            return false;
        }

        let mut pos = Coord3D::new(0.0, 0.0, 0.0);
        let mut has_pos = false;
        if let Some(loc) = target_location {
            pos = *loc;
            has_pos = true;
        }

        if options.contains(SpecialPowerCommandOption::NEED_TARGET_POS) && !has_pos {
            if let Some(obj) = target_obj {
                pos = *obj.get_position();
                has_pos = true;
            } else {
                return false;
            }
        }

        let Some(sp_template) = self.special_power_template.as_ref() else {
            return false;
        };

        if needs_object_target {
            let Some(target) = target_obj else {
                return false;
            };
            return TheActionManager::can_do_special_power_at_object(
                source_obj,
                target,
                command_source,
                sp_template,
                self.options_bits,
                false,
            );
        }

        if options.contains(SpecialPowerCommandOption::NEED_TARGET_POS) && has_pos {
            return TheActionManager::can_do_special_power_at_location(
                source_obj,
                &pos,
                command_source,
                sp_template,
                None,
                self.options_bits,
                false,
            );
        }

        TheActionManager::can_do_special_power(
            source_obj,
            sp_template,
            command_source,
            self.options_bits,
            false,
        )
    }

    /// Returns true when a command button is ready for use.
    pub fn is_ready(&self, source_obj: &crate::object::Object) -> bool {
        if let Some(sp_template) = self.special_power_template.as_ref() {
            let name = sp_template.get_name();
            if let Some(ready) = source_obj
                .with_special_power_module_interface_by_name(name, |module| {
                    module.get_percent_ready() >= 1.0
                })
            {
                if ready {
                    return true;
                }
            }
        }

        if let Some(upgrade) = self.upgrade_template.as_ref() {
            if source_obj.can_produce_upgrade(upgrade)
                && !has_upgrade_in_production_queue(source_obj, upgrade.get_name().as_str())
                && source_obj.affected_by_upgrade(upgrade)
                && !source_obj.has_upgrade(upgrade)
            {
                return true;
            }
        }

        false
    }

    /// Evaluates the user's science state using the global science store.
    ///
    /// Returns `None` when the button does not reference any sciences or when no global science
    /// store has been initialised yet.
    pub fn evaluate_science_requirement<P>(&self, player: &P) -> Option<ScienceRequirementStatus>
    where
        P: SciencePlayerAccess,
    {
        let store_guard = get_science_store()?;
        self.evaluate_science_requirement_with_store(&store_guard, player)
    }

    /// Evaluates science gating with an explicit `ScienceStore` reference.  This is useful for
    /// tests or tooling that wish to avoid touching the global singleton.
    pub fn evaluate_science_requirement_with_store<P>(
        &self,
        store: &ScienceStore,
        player: &P,
    ) -> Option<ScienceRequirementStatus>
    where
        P: SciencePlayerAccess,
    {
        let science = *self.required_sciences.first().unwrap_or(&SCIENCE_INVALID);
        if science == SCIENCE_INVALID {
            return None;
        }

        let owned = player.has_science(science);
        let hidden = player.is_science_hidden(science);
        let disabled = player.is_science_disabled(science);
        let prereqs_met = store.player_has_prereqs_for_science(player, science);
        let root_prereqs_met = store.player_has_root_prereqs_for_science(player, science);
        let cost = store.get_science_purchase_cost(science);

        Some(ScienceRequirementStatus {
            science,
            owned,
            disabled,
            hidden,
            prereqs_met,
            root_prereqs_met,
            purchase_points: player.science_purchase_points(),
            cost,
        })
    }
}

impl SciencePlayerAccess for crate::player::Player {
    fn is_science_disabled(&self, science: ScienceType) -> bool {
        self.is_science_disabled(science)
    }

    fn is_science_hidden(&self, science: ScienceType) -> bool {
        self.is_science_hidden(science)
    }

    fn science_purchase_points(&self) -> i32 {
        self.get_science_purchase_points()
    }
}

/// C++ ControlBarCommand.cpp:1247-1249 — upgrade buttons are gated on the
/// SAME upgrade being in this producer's queue (`isUpgradeInQueue`), never on
/// any other upgrade the producer may be researching.
fn has_upgrade_in_production_queue(obj: &crate::object::Object, upgrade_name: &str) -> bool {
    for mut behavior in obj.get_behavior_modules() {
        let Ok(mut behavior) = behavior.access() else {
            continue;
        };
        let Some(production) = behavior.get_production_update_interface() else {
            continue;
        };
        if production.is_upgrade_in_queue(upgrade_name) {
            return true;
        }
    }

    false
}

enum SlotOverride {
    None,
    Removed,
    Replaced(String),
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::Object;
    use crate::upgrade::UpgradeTemplate;

    #[test]
    fn upgrade_button_is_not_ready_without_production_capability() {
        let mut button = CommandButton::new("Upgrade_Test".to_string(), String::new(), 0);
        button.upgrade_template = Some(Arc::new(UpgradeTemplate::new(AsciiString::from(
            "Upgrade_Test",
        ))));
        let obj = Object::new_test(700, 100.0);

        assert!(!button.is_ready(&obj));
    }

    #[test]
    fn command_set_enforces_cpp_slot_count() {
        let mut set = CommandSet::new("TestCommandSet".to_string());
        let button = CommandButton::new("Command_Test".to_string(), String::new(), 0);

        assert_eq!(set.buttons.len(), MAX_COMMANDS_PER_SET);
        assert!(set.set_command_button(MAX_COMMANDS_PER_SET - 1, Some(button)));
        assert!(set.get_command_button(MAX_COMMANDS_PER_SET - 1).is_some());
        assert!(!set.set_command_button(
            MAX_COMMANDS_PER_SET,
            Some(CommandButton::new(
                "Command_OutOfRange".to_string(),
                String::new(),
                0,
            )),
        ));
        assert!(set.get_command_button(MAX_COMMANDS_PER_SET).is_none());

        set.buttons.push(Some(CommandButton::new(
            "Command_ExtraSlot".to_string(),
            String::new(),
            0,
        )));
        assert!(set.get_command_button(MAX_COMMANDS_PER_SET).is_none());
    }

    #[test]
    fn get_command_button_honors_script_removed_slot() {
        let mut set = CommandSet::new("OverrideSet".to_string());
        let button = CommandButton::new("Command_Stay".to_string(), String::new(), 0);
        set.set_catalog(Arc::new(HashMap::from([(
            button.name.clone(),
            button.clone(),
        )])));
        assert!(set.set_command_button(0, Some(button)));
        assert!(set.get_command_button(0).is_some());

        // Unbound sets have no world override table: INI buttons only.
        let overrides = crate::control_bar::ControlBarOverrides::default();
        let mut logic = crate::system::game_logic::GameLogic::new();
        logic.control_bar_overrides = std::sync::Arc::clone(&overrides);
        logic.set_control_bar_override("OverrideSet", 0, None);
        assert!(set.get_command_button(0).is_some(), "unbound set ignores world overrides");
        let set = set.with_overrides(Some(overrides));
        assert!(
            set.get_command_button(0).is_none(),
            "script-nulled slot must not return the INI button"
        );
        logic.set_control_bar_override("OverrideSet", 0, Some("Command_Stay"));
        assert!(set.get_command_button(0).is_some());
    }
}

pub use common_buttons::map_gui_command_to_command_type;
