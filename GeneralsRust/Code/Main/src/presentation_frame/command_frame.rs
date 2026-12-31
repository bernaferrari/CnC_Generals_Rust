//! Command facts for clients whose local selection can lead the next logic tick.
//! Capture these together under one match borrow. Displaying the same frame again
//! must not resample the player's balance, shared timers or upgrade catalog.

use super::{GameLogic, ObjectId, PresentationFrame};
use crate::command_executor::CommandExecutor;
use crate::command_system::{ButtonPower, CommandType, PowerTarget};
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
    pub power: Option<ButtonPower>,
    pub power_ready: bool,
    pub upgrade_cost: Option<u32>,
}

/// Authored target choices shared by command display and submission.
#[derive(Clone, Copy, Debug, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CommandAim {
    None,
    Ground,
    Object,
    Either,
}

impl CommandOffer {
    pub fn aim(&self) -> CommandAim {
        use CommandAim::*;
        use generals_game_domain::command_options::SpecialPowerCommandOption as Options;
        use generals_sim::command::{
            special_power_is_location_target_only, special_power_is_no_target,
        };
        let options = Options::from_bits_retain(self.definition.options_bits);
        let object = Options::NEED_TARGET_ENEMY_OBJECT
            | Options::NEED_TARGET_NEUTRAL_OBJECT
            | Options::NEED_TARGET_ALLY_OBJECT
            | Options::NEED_TARGET_PRISONER;
        let authored = match (
            options.intersects(object),
            options.contains(Options::NEED_TARGET_POS),
        ) {
            (true, true) => Either,
            (true, false) => Object,
            (false, true) => Ground,
            _ => None,
        };
        match &self.power {
            Some(ButtonPower::PlantBoobyTrap) => Object,
            Some(ButtonPower::BattlePlan(_)) => None,
            Some(ButtonPower::Named(p))
                if is_superweapon(p) || special_power_is_location_target_only(p) =>
            {
                Ground
            }
            Some(ButtonPower::Named(p)) if authored == None && !special_power_is_no_target(p) => {
                Object
            }
            _ => authored,
        }
    }
}

/// ActionManager.cpp uses the caster’s current relationship, including
/// script and team overrides. A faction name cannot determine allegiance.
pub fn accepts_command_object(
    logic: &GameLogic,
    source: ObjectId,
    target: ObjectId,
    bits: u32,
) -> bool {
    use game_engine::common::game_common::Relationship;
    use generals_game_domain::command_options::SpecialPowerCommandOption as Options;
    let (Some(actor), Some(object)) = (logic.host_object(source), logic.host_object(target)) else {
        return false;
    };
    if !object.is_alive() || object.status.destroyed || object.status.sold {
        return false;
    }
    let allowed = Options::from_bits_retain(bits)
        & (Options::NEED_TARGET_ENEMY_OBJECT
            | Options::NEED_TARGET_NEUTRAL_OBJECT
            | Options::NEED_TARGET_ALLY_OBJECT);
    allowed.is_empty()
        || allowed.contains(match logic.object_relationship(actor, object) {
            Relationship::Enemies => Options::NEED_TARGET_ENEMY_OBJECT,
            Relationship::Neutral => Options::NEED_TARGET_NEUTRAL_OBJECT,
            Relationship::Allies => Options::NEED_TARGET_ALLY_OBJECT,
        })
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
            let frame = PresentationFrame::try_build_for_selection(logic, player, Some(selected))?;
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
                            .and_then(|name| {
                                ButtonPower::from_template(name, definition.options_bits)
                            });
                        if shortcut
                            && !matches!(&power, Some(ButtonPower::Named(p)) if is_superweapon(p))
                        {
                            return None;
                        }
                        let power_ready = power.as_ref().is_some_and(|p| p.ready_for(logic, id));
                        let upgrade_cost = (!definition.upgrade.is_empty()).then(|| {
                            CommandExecutor::upgrade_cost_supplies(logic, &definition.upgrade)
                        });
                        Some(CommandOffer {
                            button,
                            definition,
                            power,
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

    /// Resolve the exact offered command, including the choice on buttons
    /// which share a power template. Never infer a command from the UI label.
    pub fn power_order(
        &self,
        logic: &GameLogic,
        id: ObjectId,
        name: &str,
        target: PowerTarget,
    ) -> Option<CommandType> {
        let offer = self
            .selection
            .iter()
            .chain(&self.shortcuts)
            .filter(|row| row.id == id)
            .flat_map(|row| &row.offers)
            .find(|offer| offer.button.command_name == name)?;
        if !offer.button.enabled
            || !offer.power_ready
            || logic.host_object(id)?.owner_player_id != Some(self.frame.local.player_id)
        {
            return None;
        }
        let valid = match &target {
            PowerTarget::None => offer.aim() == CommandAim::None,
            PowerTarget::Object(other) => {
                matches!(offer.aim(), CommandAim::Object | CommandAim::Either)
                    && accepts_command_object(logic, id, *other, offer.definition.options_bits)
            }
            PowerTarget::Location(pos) => {
                matches!(offer.aim(), CommandAim::Ground | CommandAim::Either) && pos.is_finite()
            }
            PowerTarget::LocationFacing { pos, angle } => {
                matches!(offer.aim(), CommandAim::Ground | CommandAim::Either)
                    && pos.is_finite()
                    && angle.is_finite()
            }
        };
        if !valid {
            return None;
        }
        offer
            .power
            .as_ref()?
            .order(logic, id, &offer.definition, target)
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
