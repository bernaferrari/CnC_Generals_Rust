//! Control-bar structure inventory helpers.
//!
//! Ported from `ControlBarStructureInventory.cpp`.

use super::control_bar::ControlBar;
use super::{CommandButton, ControlBarContext};
use game_engine::common::thing::thing_factory::get_thing_factory;
use game_engine::common::message_stream::CommandType;
use game_engine::common::thing::update_module::DisabledType;
use gamelogic::object::registry::OBJECT_REGISTRY;

/// C++ `MAX_STRUCTURE_INVENTORY_BUTTONS` (ControlBar.h:389).
pub const MAX_STRUCTURE_INVENTORY_BUTTONS: usize = 10;
/// C++ `STOP_ID` / `EVACUATE_ID` (ControlBarStructureInventory.cpp:29-30).
pub const STRUCTURE_INVENTORY_STOP_ID: usize = 10;
pub const STRUCTURE_INVENTORY_EVACUATE_ID: usize = 11;

/// Occupant portrait assigned to an inventory exit slot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructureInventoryOccupant {
    pub object_id: u32,
    pub button_image: String,
    pub overlay_image: Option<String>,
}

/// C++ `ThingTemplate::getButtonImage()` / `get_name()`.
fn button_image_from_template_name(template_name: &str) -> String {
    if template_name.is_empty() {
        return String::new();
    }
    let Ok(factory) = get_thing_factory() else {
        return String::new();
    };
    let Some(factory) = factory.as_ref() else {
        return String::new();
    };
    factory
        .find_template(template_name, false)
        .and_then(|tmpl| tmpl.get_button_image().cloned())
        .map(|image| image.name)
        .filter(|name| !name.is_empty())
        .unwrap_or_default()
}

fn veterancy_overlay_for_level(level: generals_sim::object::VeterancyLevel) -> Option<String> {
    match level {
        generals_sim::object::VeterancyLevel::Veteran => Some("SSChevron1L".to_string()),
        generals_sim::object::VeterancyLevel::Elite => Some("SSChevron2L".to_string()),
        generals_sim::object::VeterancyLevel::Heroic => Some("SSChevron3L".to_string()),
        _ => None,
    }
}

fn occupant_from_exact_scan(
    scan: &gamelogic::helpers::ClientControlBarOccupantScan,
) -> StructureInventoryOccupant {
    StructureInventoryOccupant {
        object_id: scan.object_id,
        button_image: button_image_from_template_name(&scan.template_name),
        overlay_image: veterancy_overlay_for_level(scan.veterancy_level),
    }
}

/// C++ `ControlBar::doTransportInventoryUI` (ControlBarCommand.cpp:124-241).
/// Overlay EXIT_CONTAINER slots onto the existing CommandSet. Do not wipe Move/Attack.
pub(super) fn do_transport_inventory_ui(
    context: &mut ControlBarContext,
    presentation_max_garrison: usize,
    presentation_garrisoned_count: usize,
    presentation_occupants: &[StructureInventoryOccupant],
    receiving_unmanned: Option<bool>,
    exact_scan: Option<&gamelogic::helpers::ClientControlBarObjectScan>,
    exact_occupants: Option<&[gamelogic::helpers::ClientControlBarOccupantScan]>,
    exact_owner_bound: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if context.selected_objects.len() != 1 {
        return Ok(());
    }

    let mut max_capacity = 0usize;
    let mut extra_slots = 0usize;
    let mut occupants: Vec<StructureInventoryOccupant> = Vec::new();
    let mut used_registry = false;
    let mut unmanned = receiving_unmanned.unwrap_or(false);

    if let Some(scan) = exact_scan {
        unmanned = scan.disabled_unmanned;
        let Some(contain) = scan.contain.as_ref() else {
            return Ok(());
        };
        if !contain.displayed_on_control_bar || contain.max_capacity == 0 {
            return Ok(());
        }
        max_capacity = contain.max_capacity;
        extra_slots = (contain.pip_full as usize).saturating_sub(contain.contained_object_ids.len());
        if contain.pip_max > 0 {
            max_capacity = contain.pip_max as usize;
        }
        if let Some(exact_occupants) = exact_occupants {
            occupants = exact_occupants.iter().map(occupant_from_exact_scan).collect();
        } else {
            occupants = contain
                .contained_object_ids
                .iter()
                .map(|&object_id| StructureInventoryOccupant {
                    object_id,
                    ..StructureInventoryOccupant::default()
                })
                .collect();
        }
        used_registry = true;
    } else if receiving_unmanned.is_none() && !exact_owner_bound {
        if let Some(object_arc) = OBJECT_REGISTRY.get_object(context.selected_objects[0]) {
            if let Ok(object) = object_arc.read() {
                unmanned = object.is_disabled_by_type(DisabledType::DisabledUnmanned);
                if let Some(contain) = object.get_contain() {
                    if let Ok(contain_guard) = contain.lock() {
                        if !contain_guard.is_displayed_on_control_bar()
                            || contain_guard.get_max_capacity() == 0
                        {
                            return Ok(());
                        }
                        max_capacity = contain_guard.get_max_capacity();
                        let contained = contain_guard.get_contained_objects();
                        let (pip_max, pip_full, _) = contain_guard.get_container_pips_to_show();
                        extra_slots = (pip_full as usize).saturating_sub(contained.len());
                        if pip_max > 0 {
                            max_capacity = pip_max as usize;
                        }
                        for &occupant_id in contained.iter() {
                            occupants.push(occupant_from_registry(occupant_id));
                        }
                        used_registry = true;
                    }
                } else {
                    return Ok(());
                }
            }
        }
    }

    if !used_registry {
        if presentation_max_garrison == 0 {
            return Ok(());
        }
        max_capacity = presentation_max_garrison;
        if !presentation_occupants.is_empty() {
            occupants = presentation_occupants
                .iter()
                .cloned()
                .take(max_capacity)
                .collect();
        } else {
            let count = presentation_garrisoned_count.min(max_capacity);
            for _ in 0..count {
                occupants.push(StructureInventoryOccupant::default());
            }
        }
    }

    if max_capacity == 0 {
        return Ok(());
    }

    let transport_max = max_capacity.saturating_sub(extra_slots);
    let mut first_exit = None;
    let mut inventory_command_count = 0usize;

    for (i, button) in context.available_commands.iter_mut().enumerate() {
        if button.command_type != CommandType::Exit
            && !button
                .command_name
                .eq_ignore_ascii_case(STRUCTURE_INVENTORY_EXIT_COMMAND_NAME)
        {
            continue;
        }
        if first_exit.is_none() {
            first_exit = Some(i);
        }
        inventory_command_count += 1;
        button.button_hidden = unmanned || inventory_command_count > transport_max;
        button.button_enabled = false;
        button.exit_object_id = None;
        button.overlay_image = None;
    }

    if context.contain_data.len() < context.available_commands.len() {
        context
            .contain_data
            .resize(context.available_commands.len(), None);
    }
    for slot in context.contain_data.iter_mut() {
        *slot = None;
    }

    if let Some(first) = first_exit {
        for (offset, occupant) in occupants.iter().enumerate() {
            let slot = first + offset;
            let Some(button) = context.available_commands.get_mut(slot) else {
                break;
            };
            if button.command_type != CommandType::Exit
                && !button
                    .command_name
                    .eq_ignore_ascii_case(STRUCTURE_INVENTORY_EXIT_COMMAND_NAME)
            {
                break;
            }
            if occupant.object_id != 0 {
                button.exit_object_id = Some(occupant.object_id);
                if let Some(data) = context.contain_data.get_mut(slot) {
                    *data = Some(occupant.object_id);
                }
            }
            if !occupant.button_image.is_empty() {
                button.button_image = occupant.button_image.clone();
            }
            button.overlay_image = occupant.overlay_image.clone();
            button.button_enabled = occupant.object_id != 0 || !used_registry;
            button.button_hidden = unmanned;
        }
    }

    context.last_recorded_inventory_count = occupants.len() as u32;
    if receiving_unmanned.is_none() {
        context.structure_inventory_latch.record_populate(
            max_capacity,
            occupants.len(),
            first_exit.is_some(),
            !occupants.is_empty(),
            !occupants.is_empty(),
        );
    }
    Ok(())
}

/// Append inventory commands for garrison/contain structures.
///
/// C++ `populateStructureInventory` / `populateButtonProc`: one `Command_StructureExit`
/// slot per contained unit with that unit's `getButtonImage()`, veterancy overlay.
/// Host/presentation residual: when OBJECT_REGISTRY is empty, use frozen
/// max_garrison / garrisoned_count / occupant portraits from PresentationFrame.
pub(super) fn append_structure_inventory_commands_with_presentation(
    context: &mut ControlBarContext,
    presentation_max_garrison: usize,
    presentation_garrisoned_count: usize,
    presentation_occupants: &[StructureInventoryOccupant],
    receiving_actions: Option<
        &game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions,
    >,
    receiving_frame: bool,
    definitions: Option<&game_engine::common::ini::command_definitions::CommandDefinitions>,
    exact_scan: Option<&gamelogic::helpers::ClientControlBarObjectScan>,
    exact_occupants: Option<&[gamelogic::helpers::ClientControlBarOccupantScan]>,
    exact_owner_bound: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if context.selected_objects.len() != 1 {
        return Ok(());
    }

    let mut max_capacity = 0usize;
    let mut occupants: Vec<StructureInventoryOccupant> = Vec::new();
    let mut used_registry = false;

    if let Some(scan) = exact_scan {
        let Some(contain) = scan.contain.as_ref() else {
            return Ok(());
        };
        if !contain.displayed_on_control_bar || contain.max_capacity == 0 {
            return Ok(());
        }
        max_capacity = contain.max_capacity;
        if let Some(exact_occupants) = exact_occupants {
            occupants = exact_occupants.iter().map(occupant_from_exact_scan).collect();
        } else {
            occupants = contain
                .contained_object_ids
                .iter()
                .map(|&object_id| StructureInventoryOccupant {
                    object_id,
                    ..StructureInventoryOccupant::default()
                })
                .collect();
        }
        used_registry = true;
    } else if !receiving_frame && !exact_owner_bound {
        if let Some(object_arc) = OBJECT_REGISTRY.get_object(context.selected_objects[0]) {
            if let Ok(object) = object_arc.read() {
                if let Some(contain) = object.get_contain() {
                    if let Ok(contain_guard) = contain.lock() {
                        if contain_guard.is_displayed_on_control_bar()
                            && contain_guard.get_max_capacity() > 0
                        {
                            max_capacity = contain_guard.get_max_capacity();
                            for &occupant_id in contain_guard.get_contained_objects().iter() {
                                occupants.push(occupant_from_registry(occupant_id));
                            }
                            used_registry = true;
                        } else {
                            return Ok(());
                        }
                    }
                }
            }
        }
    }

    if !used_registry {
        if presentation_max_garrison == 0 {
            return Ok(());
        }
        max_capacity = presentation_max_garrison;
        if !presentation_occupants.is_empty() {
            occupants = presentation_occupants
                .iter()
                .cloned()
                .take(max_capacity)
                .collect();
        } else {
            let count = presentation_garrisoned_count.min(max_capacity);
            for _ in 0..count {
                occupants.push(StructureInventoryOccupant::default());
            }
        }
    }

    if max_capacity == 0 {
        return Ok(());
    }

    let common_bar = if receiving_frame {
        None
    } else {
        definitions.map(|definitions| definitions.buttons())
    };
    let find_button = |name: &str| {
        receiving_actions
            .and_then(|actions| actions.buttons.find_command_button_resolved(name))
            .or_else(|| common_bar.as_ref()?.find_command_button_resolved(name))
    };
    let exit_def = find_button("Command_StructureExit");
    let evacuate_def = find_button("Command_Evacuate");
    let stop_def = find_button("Command_Stop");
    if receiving_frame && (exit_def.is_none() || evacuate_def.is_none() || stop_def.is_none()) {
        return Ok(());
    }
    let exit_image = exit_def
        .map(|button| button.button_image.clone())
        .unwrap_or_default();

    let contained_count = occupants.len();
    let slot_count = max_capacity.min(MAX_STRUCTURE_INVENTORY_BUTTONS);

    // C++ hides every command window first, then rebuilds inventory slots 0..9
    // plus Stop (10) / Evacuate (11).
    context.available_commands.clear();
    context.contain_data.clear();
    context.contain_data.resize(14, None);

    for i in 0..14 {
        if i < MAX_STRUCTURE_INVENTORY_BUTTONS {
            let mut button = exit_def
                .map(ControlBar::command_from_definition)
                .unwrap_or_else(|| CommandButton {
                    command_name: STRUCTURE_INVENTORY_EXIT_COMMAND_NAME.to_string(),
                    ..CommandButton::default()
                });
            if i < slot_count {
                if let Some(occupant) = occupants.get(i) {
                    if occupant.object_id != 0 {
                        button.exit_object_id = Some(occupant.object_id);
                        context.contain_data[i] = Some(occupant.object_id);
                    }
                    if !occupant.button_image.is_empty() {
                        button.button_image = occupant.button_image.clone();
                    } else if button.button_image.is_empty() {
                        button.button_image = exit_image.clone();
                    }
                    button.overlay_image = occupant.overlay_image.clone();
                    button.button_enabled = occupant.object_id != 0 || !used_registry;
                } else {
                    button.button_enabled = false;
                    if button.button_image.is_empty() {
                        button.button_image = exit_image.clone();
                    }
                }
                button.button_hidden = false;
            } else {
                button.button_hidden = true;
                button.button_enabled = false;
            }
            context.available_commands.push(button);
        } else if i == STRUCTURE_INVENTORY_STOP_ID {
            let mut button = stop_def
                .map(ControlBar::command_from_definition)
                .unwrap_or_else(|| CommandButton {
                    command_name: STRUCTURE_INVENTORY_STOP_COMMAND_NAME.to_string(),
                    ..CommandButton::default()
                });
            button.button_enabled = contained_count > 0;
            button.button_hidden = false;
            context.available_commands.push(button);
        } else if i == STRUCTURE_INVENTORY_EVACUATE_ID {
            let mut button = evacuate_def
                .map(ControlBar::command_from_definition)
                .unwrap_or_else(|| CommandButton {
                    command_name: STRUCTURE_INVENTORY_EVACUATE_COMMAND_NAME.to_string(),
                    ..CommandButton::default()
                });
            button.button_enabled = contained_count > 0;
            button.button_hidden = false;
            context.available_commands.push(button);
        } else {
            context.available_commands.push(CommandButton {
                button_hidden: true,
                button_enabled: false,
                ..CommandButton::default()
            });
        }
    }

    context.last_recorded_inventory_count = contained_count as u32;
    if !receiving_frame {
        context.structure_inventory_latch.record_populate(
            max_capacity,
            contained_count,
            true,
            contained_count > 0,
            contained_count > 0,
        );
    }

    Ok(())
}

fn occupant_from_registry(occupant_id: impl Into<u32>) -> StructureInventoryOccupant {
    let object_id = occupant_id.into();
    let Some(object_arc) = OBJECT_REGISTRY.get_object(object_id) else {
        return StructureInventoryOccupant {
            object_id,
            ..StructureInventoryOccupant::default()
        };
    };
    let Ok(object) = object_arc.read() else {
        return StructureInventoryOccupant {
            object_id,
            ..StructureInventoryOccupant::default()
        };
    };
    let template_name = object.get_template_name().to_string();
    StructureInventoryOccupant {
        object_id,
        button_image: button_image_from_template_name(&template_name),
        overlay_image: veterancy_overlay_for_level(object.get_veterancy_level()),
    }
}

/// Live-host occupant portrait from PresentationFrame garrisoned unit freeze.
pub fn occupant_from_presentation(
    object_id: u32,
    template_name: &str,
    overlay_image: Option<String>,
) -> StructureInventoryOccupant {
    StructureInventoryOccupant {
        object_id,
        button_image: button_image_from_template_name(template_name),
        overlay_image,
    }
}

/// Last structure-inventory action requested by residual peels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ResidualStructureInventoryAction {
    #[default]
    None = 0,
    Populate = 1,
    Exit = 2,
    Evacuate = 3,
    Stop = 4,
    Clear = 5,
}

/// Per-ControlBarContext latch for garrison inventory presentation residuals.
/// C++ kept this on the selected ControlBar / UI; Rust keeps it on the owning
/// context so multiple clients never share process atomics.
#[derive(Debug, Clone, Default)]
pub struct StructureInventoryLatch {
    pub last_action: ResidualStructureInventoryAction,
    pub max_garrison: usize,
    pub garrisoned_count: usize,
    pub exit_visible: bool,
    pub evacuate_visible: bool,
    pub stop_visible: bool,
}

impl StructureInventoryLatch {
    pub fn record_populate(
        &mut self,
        max_garrison: usize,
        garrisoned_count: usize,
        exit_visible: bool,
        evacuate_visible: bool,
        stop_visible: bool,
    ) {
        self.max_garrison = max_garrison;
        self.garrisoned_count = garrisoned_count;
        self.exit_visible = exit_visible;
        self.evacuate_visible = evacuate_visible;
        self.stop_visible = stop_visible;
        self.last_action = ResidualStructureInventoryAction::Populate;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
        self.last_action = ResidualStructureInventoryAction::Clear;
    }
}

/// Residual: last structure-inventory residual action.
pub fn residual_structure_inventory_last_action(
    latch: &StructureInventoryLatch,
) -> ResidualStructureInventoryAction {
    latch.last_action
}

/// Residual: presentation max garrison latch.
pub fn residual_structure_inventory_max_garrison(latch: &StructureInventoryLatch) -> usize {
    latch.max_garrison
}

/// Residual: presentation garrisoned count latch.
pub fn residual_structure_inventory_garrisoned_count(latch: &StructureInventoryLatch) -> usize {
    latch.garrisoned_count
}

/// Residual: exit command visible latch.
pub fn residual_structure_inventory_exit_visible(latch: &StructureInventoryLatch) -> bool {
    latch.exit_visible
}

/// Residual: evacuate command visible latch.
pub fn residual_structure_inventory_evacuate_visible(latch: &StructureInventoryLatch) -> bool {
    latch.evacuate_visible
}

/// Residual: stop command visible latch.
pub fn residual_structure_inventory_stop_visible(latch: &StructureInventoryLatch) -> bool {
    latch.stop_visible
}

/// Retail structure inventory command names residual.
pub const STRUCTURE_INVENTORY_EXIT_COMMAND_NAME: &str = "Command_StructureExit";
pub const STRUCTURE_INVENTORY_EVACUATE_COMMAND_NAME: &str = "Command_Evacuate";
pub const STRUCTURE_INVENTORY_STOP_COMMAND_NAME: &str = "Command_Stop";

/// Residual: populate inventory from presentation counts (no OBJECT_REGISTRY).
pub fn simulate_structure_inventory_populate(
    latch: &mut StructureInventoryLatch,
    max_garrison: usize,
    garrisoned_count: usize,
) -> bool {
    if max_garrison == 0 {
        return false;
    }
    let count = garrisoned_count.min(max_garrison);
    latch.record_populate(max_garrison, count, true, count > 0, count > 0);
    residual_structure_inventory_exit_visible(latch)
}

/// Residual: clear inventory residual.
pub fn simulate_structure_inventory_clear(latch: &mut StructureInventoryLatch) -> bool {
    latch.clear();
    !residual_structure_inventory_exit_visible(latch)
}

/// Residual: exit command name residual.
pub fn simulate_structure_inventory_exit_command_name(
    latch: &mut StructureInventoryLatch,
) -> &'static str {
    latch.last_action = ResidualStructureInventoryAction::Exit;
    STRUCTURE_INVENTORY_EXIT_COMMAND_NAME
}

/// Residual: evacuate command name residual.
pub fn simulate_structure_inventory_evacuate_command_name(
    latch: &mut StructureInventoryLatch,
) -> &'static str {
    latch.last_action = ResidualStructureInventoryAction::Evacuate;
    STRUCTURE_INVENTORY_EVACUATE_COMMAND_NAME
}

/// Residual: stop command name residual.
pub fn simulate_structure_inventory_stop_command_name(
    latch: &mut StructureInventoryLatch,
) -> &'static str {
    latch.last_action = ResidualStructureInventoryAction::Stop;
    STRUCTURE_INVENTORY_STOP_COMMAND_NAME
}

/// Residual: populate occupied garrison composite (exit+evacuate+stop).
pub fn simulate_structure_inventory_prepare_occupied(
    latch: &mut StructureInventoryLatch,
    max_garrison: usize,
    garrisoned_count: usize,
) -> bool {
    if garrisoned_count == 0 || max_garrison == 0 {
        return false;
    }
    if !simulate_structure_inventory_populate(latch, max_garrison, garrisoned_count) {
        return false;
    }
    residual_structure_inventory_exit_visible(latch)
        && residual_structure_inventory_evacuate_visible(latch)
        && residual_structure_inventory_stop_visible(latch)
}
