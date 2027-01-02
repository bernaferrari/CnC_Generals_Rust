//! Command button system – partial port of the legacy WW3D/Generals command button model.
//!
//! The original C++ implementation couples `CommandButton` to a substantial amount of UI and
//! scripting infrastructure.  For now we focus on the data that gameplay systems require while
//! providing helpers that mirror the science gating behaviour used by the control bar.

use crate::common::*;
use crate::helpers::TheThingFactory;
use crate::object::special_power_template::find_or_create_special_power_template;
use crate::upgrade::UpgradeTemplate;
use crate::upgrade::center::{UpgradeCenter, with_upgrade_center};
use game_engine::common::ini::ini_command_button as common_buttons;
use game_engine::common::rts::ScienceType;
use std::collections::HashMap;
use std::sync::Arc;

/// Maximum commands per command set
// Moved to generals_game_domain::primitives under hq-z1ahpj.1; re-exported so
// `gamelogic::command_button::MAX_COMMANDS_PER_SET` keeps resolving.
pub(crate) use generals_game_domain::primitives::MAX_COMMANDS_PER_SET;

/// Core command button data.
///
/// C++ has no numeric command-button identifier: identity within one
/// ControlBar session is the `CommandButton*` itself, and the stable
/// cross-boundary key is the button's name (`findCommandButton(AsciiString)`).
#[derive(Debug, Clone)]
pub struct CommandButton {
    pub(crate) name: String,
    pub(crate) tooltip: String,
    pub(crate) cost: Money,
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
pub(crate) struct CommandSet {
    pub(crate) name: String,
    /// Authored INI slots (C++ `CommandSet::m_command`). Runtime script slot
    /// overrides never mutate this array; they live only in GameLogic's table.
    pub(crate) buttons: Vec<Option<CommandButton>>,
    /// Name-keyed equivalent of the owning ControlBar catalog C++ uses when a
    /// script override supplies a `CommandButton*`. Shared immutable catalog
    /// storage lets `get_command_button` return a catalog button by reference.
    pub(crate) catalog: Option<Arc<HashMap<String, CommandButton>>>,
    /// The owning world's GameLogic override table (see
    /// `control_bar::ControlBarOverrides`); `None` for an unbound set.
    pub(crate) overrides: Option<crate::control_bar::ControlBarOverrides>,
}

impl CommandSet {
    pub(crate) fn new(name: String) -> Self {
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

    pub(crate) fn set_command_button(&mut self, index: usize, button: Option<CommandButton>) -> bool {
        if index >= MAX_COMMANDS_PER_SET {
            return false;
        }
        self.buttons[index] = button;
        true
    }
}

impl CommandButton {
    pub(crate) fn new(name: String, tooltip: String, cost: Money) -> Self {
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

    pub(crate) fn from_common(button: &common_buttons::CommandButton) -> Self {
        let upgrade_template = if button.upgrade.is_empty() {
            None
        } else {
            with_upgrade_center(|center| center.find_upgrade(button.upgrade.as_str()))
        };
        Self::from_common_with_upgrade_template(button, upgrade_template)
    }

    /// Resolve this parsed button against the receiving world's upgrade catalog.
    pub(crate) fn from_common_with_upgrade_definitions(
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

    /// Get the command type.
    pub fn get_command_type(&self) -> crate::commands::command::CommandType {
        self.command_type
    }

    /// Get the special power template for the command, if any.
    pub fn get_special_power_template(
        &self,
    ) -> Option<&std::sync::Arc<crate::object::special_power_template::SpecialPowerTemplate>> {
        self.special_power_template.as_ref()
    }

    /// Get raw command option bits parsed from INI.
    pub fn get_options_bits(&self) -> u32 {
        self.options_bits
    }
}

pub(crate) use common_buttons::map_gui_command_to_command_type;
