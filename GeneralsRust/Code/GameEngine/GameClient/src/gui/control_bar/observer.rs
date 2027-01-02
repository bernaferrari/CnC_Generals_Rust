//! Players that a spectator can look at (ControlBarObserver.cpp).

use super::ControlBar;

const MAX_OBSERVER_BUTTONS: usize = 8;

#[derive(Clone, Debug, Default)]
pub struct NativeObserverPlayer {
    pub index: i32,
    pub slot_index: i32,
    pub team_key: Option<String>,
    pub observer: bool,
    pub human: bool,
    pub display_name: String,
    pub color_rgba: u32,
    pub enabled_image: String,
    pub flag_water_mark: String,
    pub money: i32,
    pub power_produced: i32,
    pub power_consumed: i32,
    pub num_units: i32,
    pub num_buildings: i32,
    pub units_killed: i32,
    pub units_lost: i32,
}

#[derive(Clone, Debug)]
pub struct NativeObserverRoster {
    pub players: Vec<NativeObserverPlayer>,
    /// From the recorded match. A replay can be of a single-player game.
    pub multiplayer: bool,
    pub frame: u32,
}

impl NativeObserverRoster {
    pub fn selectable(&self) -> impl Iterator<Item = &NativeObserverPlayer> {
        self.players
            .iter()
            .filter(|player| !player.observer && (self.multiplayer || player.human))
            .take(if self.multiplayer { MAX_OBSERVER_BUTTONS } else { 1 })
    }

    pub fn contains_target(&self, index: i32) -> bool {
        self.players.iter().any(|player| player.index == index && !player.observer)
    }
}

impl ControlBar {
    pub fn set_observer_mode(&mut self, observer: bool) {
        self.observer_mode = observer;
    }

    /// The observed player, if the roster still has one.
    pub fn observer_target_owned(&self, roster: &NativeObserverRoster) -> Option<i32> {
        self.observer_target_index_owned().filter(|index| roster.contains_target(*index))
    }

    pub fn observer_target_index_owned(&self) -> Option<i32> {
        self.observer_target.filter(|_| self.observer_mode)
    }

    /// Look at a player of the roster, or at none.
    pub fn admit_observer_button_owned(
        &mut self,
        index: Option<i32>,
        roster: &NativeObserverRoster,
    ) {
        if index.is_none_or(|index| roster.contains_target(index)) {
            self.observer_target = index;
        }
    }

    pub fn clear_observer_target_owned(&mut self) {
        self.observer_target = None;
    }
}
