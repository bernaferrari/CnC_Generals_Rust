//! Buttons as the HUD draws and presses them.

use super::{
    CommandAvailability, CommandButton, ControlBar, ControlBarStage, UnitCommandButton,
};
use generals_sim::command::COMMAND_STRIP_SLOTS;

/// Most special-power shortcuts that one side can show.
const MAX_SHORTCUTS: usize = 11;

/// A physical location in the authored grid or a player-specific shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeCommandSlot {
    Grid(usize),
    Shortcut(usize),
}

#[derive(Clone, Debug)]
pub struct NativeCommand {
    pub slot: NativeCommandSlot,
    pub button: CommandButton,
    pub availability: CommandAvailability,
    /// Recharge clock, while the command is not ready.
    pub ready_percent: Option<u8>,
    /// How many sources of a shortcut are ready.
    pub count: i32,
    pub enabled: bool,
    pub flash_count: i32,
    /// Rank badge of the passenger that an exit button shows.
    pub overlay_image: Option<String>,
    /// Passenger that an exit button lets out.
    passenger: Option<u32>,
    source: Option<u32>,
}

/// A pressed button, for the match to carry out.
#[derive(Clone, Debug)]
pub struct ButtonPress {
    pub button: CommandButton,
    pub player_id: u32,
    pub casters: Vec<u32>,
    pub passenger: Option<u32>,
}

impl ControlBar {
    /// The button in a slot. Holes in the authored command set stay empty.
    pub fn native_command(&self, slot: NativeCommandSlot) -> Option<NativeCommand> {
        if self.observer_mode || self.get_control_bar_stage() == ControlBarStage::Hidden {
            return None;
        }
        match slot {
            NativeCommandSlot::Grid(index) => self.grid_command(index),
            NativeCommandSlot::Shortcut(index) => self.shortcut_command(index),
        }
    }

    fn grid_command(&self, index: usize) -> Option<NativeCommand> {
        let source = *self.commands.casters.first()?;
        let shown = self.commands.slots.get(index)?;
        let UnitCommandButton { command_name, availability, .. } = shown;
        if *availability == CommandAvailability::Hidden {
            return None;
        }
        let mut button = self.promoted_button(
            command_name,
            shown.promotion_command.as_deref(),
            |promotion| promotion.text_label,
        )?;
        if !shown.button_image.is_empty() {
            button.button_image.clone_from(&shown.button_image);
        }
        Some(NativeCommand {
            slot: NativeCommandSlot::Grid(index),
            button,
            availability: *availability,
            ready_percent: shown.clock_percent,
            count: 1,
            enabled: shown.enabled,
            flash_count: self.flash_count(command_name),
            overlay_image: shown.overlay_image.clone(),
            passenger: shown.exit_object_id,
            source: Some(source),
        })
    }

    fn shortcut_command(&self, index: usize) -> Option<NativeCommand> {
        let bar = &self.shortcuts;
        let usable = bar.has_any_power || bar.entries.iter().any(|entry| entry.selects_objects);
        if !bar.player_active || !usable || index >= bar.button_count.min(MAX_SHORTCUTS) {
            return None;
        }
        let entry = bar.entries.get(index)?;
        if entry.availability == CommandAvailability::Hidden {
            return None;
        }
        Some(NativeCommand {
            slot: NativeCommandSlot::Shortcut(index),
            // The short bar has its own, shorter name for a promotion.
            button: self.promoted_button(
                &entry.command_name,
                entry.promotion_command.as_deref(),
                |promotion| promotion.conflicting_label,
            )?,
            availability: entry.availability,
            ready_percent: entry.clock_percent,
            count: entry.ready_count,
            enabled: entry.availability.can_act(),
            flash_count: 0,
            overlay_image: None,
            passenger: None,
            source: entry.source_object_id,
        })
    }

    /// The authored button, with the image and texts of the promotion that
    /// raised it to a higher level (C++ `copyImagesFrom`, `copyButtonTextFrom`).
    fn promoted_button(
        &self,
        name: &str,
        promotion: Option<&str>,
        label: fn(CommandButton) -> String,
    ) -> Option<CommandButton> {
        let mut button = self.authored_button(name)?;
        if let Some(mut promotion) = promotion.and_then(|name| self.authored_button(name)) {
            button.button_image = std::mem::take(&mut promotion.button_image);
            let description = std::mem::take(&mut promotion.descriptive_text);
            let label = label(promotion);
            if !label.is_empty() {
                button.text_label = label;
            }
            if !description.is_empty() {
                button.descriptive_text = description;
            }
        }
        Some(button)
    }

    pub fn native_commands(&self) -> impl Iterator<Item = NativeCommand> + '_ {
        (0..COMMAND_STRIP_SLOTS)
            .map(NativeCommandSlot::Grid)
            .chain((0..self.shortcuts.entries.len()).map(NativeCommandSlot::Shortcut))
            .filter_map(|slot| self.native_command(slot))
    }

    /// Press a button that was drawn earlier. By now its slot must still hold
    /// the same command of the same object.
    pub fn press(&self, shown: &NativeCommand, player_id: u32) -> Option<ButtonPress> {
        let current = self.native_command(shown.slot)?;
        if !shown.enabled
            || !current.enabled
            || current.button.name != shown.button.name
            || current.source != shown.source
            || current.passenger != shown.passenger
        {
            return None;
        }
        let casters = match shown.slot {
            NativeCommandSlot::Grid(_) if self.player_id != player_id => return None,
            NativeCommandSlot::Grid(_) => self.commands.casters.clone(),
            NativeCommandSlot::Shortcut(_) => current.source.into_iter().collect(),
        };
        Some(ButtonPress {
            button: current.button,
            player_id,
            casters,
            passenger: current.passenger,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::control_bar::{CommandBar, CommandContext, ShortcutEntry};
    use game_engine::common::ini::command_definitions::CommandDefinitions;
    use game_engine::common::rts::science::ScienceNameFacts;
    use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;

    fn bar(source: &str, slots: Vec<UnitCommandButton>) -> ControlBar {
        let mut definitions = ReceivingActionDefinitions::default();
        definitions.apply_source(source, &ScienceNameFacts::default()).unwrap();
        let mut bar = ControlBar::new();
        bar.set_definitions(CommandDefinitions::Admitted(std::sync::Arc::new(definitions)));
        bar.player_id = 7;
        bar.commands = CommandBar { context: CommandContext::Command, casters: vec![41, 42], slots };
        bar
    }

    fn slot(name: &str) -> UnitCommandButton {
        UnitCommandButton { command_name: name.into(), enabled: true, ..Default::default() }
    }

    const BUILDER: &str = "CommandButton Command_Builder\n Command = UNIT_BUILD\n Object = Builder\n ButtonImage = Builder1\nEnd\n\
        CommandButton Command_Promote\n Command = PURCHASE_SCIENCE\n ButtonImage = Builder2\n TextLabel = CONTROLBAR:Promoted\n ConflictingLabel = CONTROLBAR:Short\n DescriptLabel = CONTROLBAR:Better\nEnd\n";

    #[test]
    fn a_press_names_the_shown_casters_and_a_stale_one_is_refused() {
        let mut bar = bar(BUILDER, vec![slot("Command_Builder")]);
        let shown = bar.native_command(NativeCommandSlot::Grid(0)).unwrap();
        let press = bar.press(&shown, 7).unwrap();
        assert_eq!((press.button.object.as_str(), press.casters), ("Builder", vec![41, 42]));
        assert!(bar.press(&shown, 8).is_none(), "another player's bar");
        bar.commands.casters = vec![43];
        assert!(bar.press(&shown, 7).is_none(), "another selection");
    }

    #[test]
    fn holes_stay_empty_and_a_disabled_button_shows_its_clock() {
        let waiting = UnitCommandButton {
            enabled: false,
            availability: CommandAvailability::NotReady,
            clock_percent: Some(46),
            ..slot("Command_Builder")
        };
        let bar = bar(BUILDER, vec![UnitCommandButton::default(), waiting]);
        let shown: Vec<_> = bar.native_commands().collect();
        let [only] = shown.as_slice() else { panic!("one button") };
        assert_eq!((only.slot, only.ready_percent), (NativeCommandSlot::Grid(1), Some(46)));
        assert!(bar.press(only, 7).is_none());
    }

    #[test]
    fn a_promotion_lends_its_image_and_texts() {
        let promoted = UnitCommandButton {
            promotion_command: Some("Command_Promote".into()),
            ..slot("Command_Builder")
        };
        let mut bar = bar(BUILDER, vec![promoted]);
        bar.shortcuts = crate::gui::control_bar::ShortcutBar {
            button_count: 1,
            player_active: true,
            has_any_power: true,
            entries: vec![ShortcutEntry {
                command_name: "Command_Builder".into(),
                promotion_command: Some("Command_Promote".into()),
                ..Default::default()
            }],
        };
        for (slot, label) in [
            (NativeCommandSlot::Grid(0), "CONTROLBAR:Promoted"),
            (NativeCommandSlot::Shortcut(0), "CONTROLBAR:Short"),
        ] {
            let button = bar.native_command(slot).unwrap().button;
            assert_eq!(button.name, "Command_Builder");
            assert_eq!(button.button_image, "Builder2");
            assert_eq!(button.text_label, label);
            assert_eq!(button.descriptive_text, "CONTROLBAR:Better");
        }
    }

    #[test]
    fn an_exit_button_lets_out_the_passenger_it_shows() {
        let exit = |id, image: &str| UnitCommandButton {
            exit_object_id: Some(id),
            button_image: image.into(),
            ..slot("Command_Builder")
        };
        let mut bar = bar(BUILDER, vec![exit(5, "Ranger")]);
        let shown = bar.native_command(NativeCommandSlot::Grid(0)).unwrap();
        assert_eq!(shown.button.button_image, "Ranger");
        assert_eq!(bar.press(&shown, 7).unwrap().passenger, Some(5));
        bar.commands.slots[0] = exit(6, "Ranger");
        assert!(bar.press(&shown, 7).is_none(), "someone else sits there now");
    }

    #[test]
    fn a_shortcut_uses_its_own_source() {
        let mut bar = bar(BUILDER, Vec::new());
        bar.shortcuts = crate::gui::control_bar::ShortcutBar {
            button_count: 1,
            player_active: true,
            has_any_power: true,
            entries: vec![ShortcutEntry {
                command_name: "Command_Builder".into(),
                source_object_id: Some(9),
                ready_count: 2,
                ..Default::default()
            }],
        };
        let shown = bar.native_command(NativeCommandSlot::Shortcut(0)).unwrap();
        assert_eq!(shown.count, 2);
        assert_eq!(bar.press(&shown, 7).unwrap().casters, [9]);
        bar.observer_mode = true;
        assert!(bar.native_command(NativeCommandSlot::Shortcut(0)).is_none());
    }
}
