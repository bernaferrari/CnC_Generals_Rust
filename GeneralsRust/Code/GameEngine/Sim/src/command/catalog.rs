//! The authored buttons of a command set, or those several sets share.
use super::ControlBarOverrides;
use game_engine::common::ini::{
    ini_command_button::{CommandButton, ControlBar},
    ini_command_set::CommandSetManager,
};
use generals_game_domain::command_options::SpecialPowerCommandOption as Options;

/// The WND exposes the first 14 of the 18 INI slots.
pub const COMMAND_STRIP_SLOTS: usize = 14;
type Slots<'a> = [Option<&'a CommandButton>; COMMAND_STRIP_SLOTS];

/// One catalog and the script overrides from the same world.
pub struct CommandCatalog<'a> {
    pub buttons: &'a ControlBar,
    pub sets: &'a CommandSetManager,
    pub overrides: &'a ControlBarOverrides,
}

impl<'a> CommandCatalog<'a> {
    /// ControlBarCommand.cpp:303 tests SCRIPT_ONLY after applying the slot override.
    pub fn single(&self, name: &str) -> Option<Slots<'a>> {
        let set = self.sets.find_command_set_nocase(name)?;
        Some(std::array::from_fn(|slot| {
            let name = self
                .overrides
                .button(&set.name, slot as i32)
                .unwrap_or_else(|| set.get_button_at_position(slot).map(String::as_str))?;
            let button = self.buttons.find_command_button_resolved(name)?;
            (button.options_bits & Options::SCRIPT_ONLY.bits() == 0).then_some(button)
        }))
    }

    /// ControlBarMultiSelect.cpp:63–181. An absent set clears the entire strip.
    /// Attack Move can fill a hole but never displaces an occupied slot.
    pub fn shared<'n>(
        &self,
        names: impl IntoIterator<Item = &'n str>,
        shared_training: bool,
    ) -> Option<Slots<'a>> {
        let mut names = names.into_iter().map(str::trim);
        let mut last = names.next()?;
        let empty = [None; COMMAND_STRIP_SLOTS];
        let Some(mut slots) = self.single(last) else {
            return Some(empty);
        };
        let mut common = slots.map(|slot| {
            let button = slot?;
            let allowed = button.options_bits & Options::OK_FOR_MULTI_SELECT.bits() != 0
                || (shared_training && button.command.trim().eq_ignore_ascii_case("UNIT_BUILD"));
            allowed.then_some(button)
        });
        let attack_move = |slot: Option<&CommandButton>| {
            slot.is_some_and(|b| b.command.trim().eq_ignore_ascii_case("ATTACK_MOVE"))
        };
        for name in names {
            if name != last {
                let Some(next) = self.single(name) else {
                    return Some(empty);
                };
                slots = next;
                last = name;
            }
            for (shared, incoming) in common.iter_mut().zip(slots) {
                if shared.map(|b| &b.name) == incoming.map(|b| &b.name) {
                    continue;
                }
                if attack_move(incoming) {
                    *shared = shared.or(incoming);
                } else if !attack_move(*shared) {
                    *shared = None;
                }
            }
        }
        Some(common)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_slots_use_the_command_kind_and_the_receiving_override() {
        let mut buttons = ControlBar::new();
        for (name, action) in [
            ("CustomOrder", "ATTACK_MOVE"),
            ("NamedAttackMoveButActuallyStop", "STOP"),
            ("Hidden", "GUARD"),
            ("Train", "UNIT_BUILD"),
        ] {
            let command = buttons.new_command_button(name.into());
            command.command = action.into();
            command.options_bits = match name {
                "Train" => 0,
                "Hidden" => (Options::SCRIPT_ONLY | Options::OK_FOR_MULTI_SELECT).bits(),
                _ => Options::OK_FOR_MULTI_SELECT.bits(),
            };
        }
        let mut sets = CommandSetManager::default();
        for name in ["One", "Two"] {
            let set = sets.new_command_set(name.into());
            set.set_button_at_position(0, "NamedAttackMoveButActuallyStop".into())
                .unwrap();
            set.set_button_at_position(1, "Train".into()).unwrap();
            set.set_button_at_position(2, "Hidden".into()).unwrap();
        }
        let mut overrides = ControlBarOverrides::default();
        overrides.set_button("Two", 0, None);
        overrides.set_button("Two", 13, Some("CustomOrder"));
        let bar = CommandCatalog {
            buttons: &buttons,
            sets: &sets,
            overrides: &overrides,
        };
        let names = ["One", "two", "two", "One"];
        let slots = bar.shared(names, false).unwrap();
        assert!(slots[..13].iter().all(Option::is_none));
        assert_eq!(
            slots[13].map(|button| button.name.as_str()),
            Some("CustomOrder")
        );
        assert!(bar.shared(names, true).unwrap()[1].is_some());
        assert!(
            bar.shared(["One", "Two", ""], true)
                .unwrap()
                .iter()
                .all(Option::is_none)
        );
        assert!(bar.shared([], false).is_none());
    }
}
