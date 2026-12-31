//! Command facts for clients whose local selection can lead the next logic tick.
//! Capture these together under one match borrow. Displaying the same frame again
//! must not resample the player's balance, shared timers or upgrade catalog.

use super::{GameLogic, ObjectId, PresentationFrame};
use crate::command_executor::CommandExecutor;
use generals_sim::command::{SpecialPowerType, special_power_type_from_template_name};

use game_engine::common::ini::ini_command_button::CommandButton;
use generals_presentation::{UnitCommandAvailability, UnitCommandButton};

/// Bind the match's immutable command and upgrade catalogs before the native
/// bar resolves a frame or dispatches input. Neither catalog holds live units.
pub fn bind_control_bar_definitions(
    logic: &GameLogic,
    bar: &mut game_client::gui::control_bar::ControlBar,
) {
    bar.set_receiving_upgrade_definitions(
        &logic.definitions.map_definitions.upgrade_definitions,
        logic
            .definitions
            .object_content
            .receiving_module_content
            .as_ref()
            .map(|content| content.action_definitions_shared()),
    );
}

/// A visible command and the rules sampled when the frame was published.
pub struct CommandOffer {
    pub button: UnitCommandButton,
    pub definition: CommandButton,
    pub power_ready: bool,
    pub upgrade_cost: Option<u32>,
}

/// A local player's promotion slot. The panel state and the authoritative
/// purchase check differ for zero-cost sciences.
pub struct PromotionOffer {
    pub command_name: String,
    pub science: String,
    pub purchased: bool,
    pub enabled: bool,
}

/// Command rows for a selected object or a global superweapon shortcut.
pub struct CasterCommands {
    pub id: ObjectId,
    pub offers: Vec<CommandOffer>,
}

/// A query frame with the extra decisions needed for interactive command offers.
/// Only clients asking for these decisions pay for them. No save format changes.
pub struct CommandFrame {
    frame: PresentationFrame,
    pub selection: Option<CasterCommands>,
    pub promotions: Vec<PromotionOffer>,
    pub shortcuts: Vec<CasterCommands>,
}

impl CommandFrame {
    /// Capture the requested local selection without issuing a selection order.
    pub fn capture(
        logic: &mut GameLogic,
        player: u32,
        selected: Vec<ObjectId>,
    ) -> Result<Self, String> {
        logic.with_own_services_mut(|logic| {
            let mut frame = PresentationFrame::try_build_from_logic(logic, player)?;
            if frame.selected != selected {
                frame.selected = selected;
                frame.stamp_restrict_a(logic);
            }
            let promotions = frame
                .purchase_science_buttons()
                .filter_map(|button| {
                    let def = frame.command_button_definition(&button.command_name)?;
                    let science = def.science_required.into_iter().next()?;
                    Some(PromotionOffer {
                        command_name: button.command_name.clone(),
                        enabled: button.is_enabled
                            && logic.player_can_purchase_science(player, &science),
                        purchased: button.is_purchased,
                        science,
                    })
                })
                .collect();

            let capture = |id, buttons: Vec<UnitCommandButton>, shortcut: bool| {
                let offers = buttons
                    .into_iter()
                    .filter(|b| {
                        !b.command_name.is_empty()
                            && b.availability != UnitCommandAvailability::Hidden
                    })
                    .filter_map(|button| {
                        let definition = frame.command_button_definition(&button.command_name)?;
                        let power = definition
                            .special_power_template
                            .as_deref()
                            .and_then(special_power_type_from_template_name);
                        if shortcut && !power.as_ref().is_some_and(is_superweapon) {
                            return None;
                        }
                        let power_ready =
                            power.is_some_and(|p| logic.is_special_power_ready_for(id, &p));
                        let upgrade_cost = (!definition.upgrade.is_empty()).then(|| {
                            CommandExecutor::upgrade_cost_supplies(logic, &definition.upgrade)
                        });
                        Some(CommandOffer {
                            button,
                            definition,
                            power_ready,
                            upgrade_cost,
                        })
                    })
                    .collect();
                CasterCommands { id, offers }
            };
            let selection = if frame.selected.is_empty() {
                None
            } else {
                frame
                    .control_bar_selection_panel()
                    .primary_object_id
                    .map(|id| capture(id, frame.unit_command_buttons(), false))
            };
            // A global launcher uses the same authored CommandSet as the selected
            // object. Module progress alone omits science and shared timers.
            let shortcuts = frame
                .objects
                .iter()
                .filter(|o| {
                    o.is_structure
                        && !o.destroyed
                        && !o.construction.sold
                        && !o.construction.under_construction
                        && !o.stealth.masked
                        && !o.selection.unselectable
                        && frame.is_owned_by_local(o)
                        && o.special_power.module_states.iter().any(|m| {
                            special_power_type_from_template_name(&m.template_name)
                                .as_ref()
                                .is_some_and(is_superweapon)
                        })
                })
                .map(|o| capture(o.id, frame.shortcut_strip(o), true))
                .collect();
            Ok(Self {
                frame,
                selection,
                promotions,
                shortcuts,
            })
        })
    }

    /// The immutable frame sampled alongside these decisions.
    pub fn frame(&self) -> &PresentationFrame {
        &self.frame
    }
}

/// The structure power families exposed as global launch shortcuts.
pub fn is_superweapon(power: &SpecialPowerType) -> bool {
    use SpecialPowerType::*;
    matches!(
        power,
        NuclearMissile
            | NukeNeutronMissile
            | SuperweaponNeutronMissile
            | ParticleCannon
            | SuperweaponParticleCannon
            | LaserCannon
            | ScudStorm
    )
}
