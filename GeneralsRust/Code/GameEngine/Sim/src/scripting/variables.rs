//! Named counters, flags, and mission timers for one script interpreter.

use crate::error::GameLogicResult;
use crate::time::LOGIC_FRAMES_PER_SECOND;
use game_engine::base_type::real_to_int_ceil;

// C++ ScriptEngine.h reserves slot zero in each table.
pub const MAX_COUNTERS: usize = 256;
pub const MAX_FLAGS: usize = 256;

#[derive(Debug, Clone)]
pub struct Counter {
    pub value: i32,
    pub name: String,
    pub is_countdown_timer: bool,
}

impl Counter {
    pub fn new(name: String) -> Self {
        Self {
            value: 0,
            name,
            is_countdown_timer: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Flag {
    pub value: bool,
    pub name: String,
}

impl Flag {
    pub fn new(name: String) -> Self {
        Self { value: false, name }
    }
}

pub type NamedTrackersSnapshot = (Vec<(String, i32, bool)>, Vec<(String, bool)>);

pub struct ScriptVariables {
    counters: Vec<Option<Counter>>,
    counter_count: usize,
    counter_index: rustc_hash::FxHashMap<String, usize>,
    flags: Vec<Option<Flag>>,
    flag_count: usize,
    flag_index: rustc_hash::FxHashMap<String, usize>,
}

impl Default for ScriptVariables {
    fn default() -> Self {
        Self {
            counters: vec![None; MAX_COUNTERS],
            counter_count: 1,
            counter_index: rustc_hash::FxHashMap::default(),
            flags: vec![None; MAX_FLAGS],
            flag_count: 1,
            flag_index: rustc_hash::FxHashMap::default(),
        }
    }
}

impl ScriptVariables {
    pub fn reset(&mut self) {
        self.counters.fill(None);
        self.counter_count = 1;
        self.counter_index.clear();
        self.flags.fill(None);
        self.flag_count = 1;
        self.flag_index.clear();
    }

    /// Startup and reset admit slot zero after clearing the tables.
    pub fn reserve_empty_slots(&mut self) {
        self.counters[0].get_or_insert_with(|| Counter::new(String::new()));
        self.flags[0].get_or_insert_with(|| Flag::new(String::new()));
    }

    pub fn allocate_counter(&mut self, name: &str) -> GameLogicResult<usize> {
        if let Some(&index) = self.counter_index.get(name) {
            if self
                .counters
                .get(index)
                .and_then(|slot| slot.as_ref())
                .is_some_and(|counter| counter.name == name)
            {
                return Ok(index);
            }
        }
        let scan_len = self.counter_count.min(self.counters.len());
        if let Some(index) = self.counters[..scan_len]
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|counter| counter.name == name))
            .or_else(|| {
                self.counters[scan_len..]
                    .iter()
                    .position(|slot| slot.as_ref().is_some_and(|counter| counter.name == name))
                    .map(|off| scan_len + off)
            })
        {
            self.counter_index.insert(name.to_owned(), index);
            return Ok(index);
        }
        // C++ allocation failure returns the reserved zero slot rather than
        // failing, so overflowed names share that live counter.
        let Some(index) = self.counters.iter().position(Option::is_none) else {
            return Ok(0);
        };
        self.counters[index] = Some(Counter::new(name.to_owned()));
        self.counter_count = self.counter_count.max(index + 1);
        self.counter_index.insert(name.to_owned(), index);
        Ok(index)
    }

    pub fn allocate_flag(&mut self, name: &str) -> GameLogicResult<usize> {
        if let Some(&index) = self.flag_index.get(name) {
            if self
                .flags
                .get(index)
                .and_then(|slot| slot.as_ref())
                .is_some_and(|flag| flag.name == name)
            {
                return Ok(index);
            }
        }
        let scan_len = self.flag_count.min(self.flags.len());
        if let Some(index) = self.flags[..scan_len]
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|flag| flag.name == name))
            .or_else(|| {
                self.flags[scan_len..]
                    .iter()
                    .position(|slot| slot.as_ref().is_some_and(|flag| flag.name == name))
                    .map(|off| scan_len + off)
            })
        {
            self.flag_index.insert(name.to_owned(), index);
            return Ok(index);
        }
        // C++ allocation failure returns the reserved zero slot rather than
        // failing, so overflowed names share that live flag.
        let Some(index) = self.flags.iter().position(Option::is_none) else {
            return Ok(0);
        };
        self.flags[index] = Some(Flag::new(name.to_owned()));
        self.flag_count = self.flag_count.max(index + 1);
        self.flag_index.insert(name.to_owned(), index);
        Ok(index)
    }

    pub fn counter(&self, name: &str) -> Option<&Counter> {
        if let Some(&index) = self.counter_index.get(name) {
            if let Some(counter) = self.counters.get(index).and_then(|slot| slot.as_ref()) {
                if counter.name == name {
                    return Some(counter);
                }
            }
        }
        self.counters
            .iter()
            .flatten()
            .find(|counter| counter.name == name)
    }

    pub fn flag(&self, name: &str) -> Option<&Flag> {
        if let Some(&index) = self.flag_index.get(name) {
            if let Some(flag) = self.flags.get(index).and_then(|slot| slot.as_ref()) {
                if flag.name == name {
                    return Some(flag);
                }
            }
        }
        self.flags.iter().flatten().find(|flag| flag.name == name)
    }

    pub(super) fn counter_mut(&mut self, name: &str) -> GameLogicResult<&mut Counter> {
        let index = self.allocate_counter(name)?;
        Ok(self.counters[index]
            .as_mut()
            .expect("allocated counter slot"))
    }

    pub(super) fn flag_mut(&mut self, name: &str) -> GameLogicResult<&mut Flag> {
        let index = self.allocate_flag(name)?;
        Ok(self.flags[index].as_mut().expect("allocated flag slot"))
    }

    pub fn set_counter(&mut self, name: &str, value: i32) -> GameLogicResult<()> {
        self.counter_mut(name)?.value = value;
        Ok(())
    }

    pub fn set_flag(&mut self, name: &str, value: bool) -> GameLogicResult<()> {
        self.flag_mut(name)?.value = value;
        Ok(())
    }

    pub fn increment_counter(&mut self, name: &str, amount: i32) -> GameLogicResult<()> {
        let counter = self.counter_mut(name)?;
        counter.value = counter.value.wrapping_add(amount);
        Ok(())
    }

    pub fn decrement_counter(&mut self, name: &str, amount: i32) -> GameLogicResult<()> {
        let counter = self.counter_mut(name)?;
        counter.value = counter.value.wrapping_sub(amount);
        Ok(())
    }

    /// C++ ScriptEngine::clearFlag clears the player-suffixed names.
    pub fn clear_flag(&mut self, name: &str, player_count: usize) {
        for player in 0..player_count {
            let player_name = format!("{name}{player}");
            for index in 1..self.flag_count {
                if let Some(flag) = &mut self.flags[index]
                    && flag.name == player_name
                {
                    flag.value = false;
                }
            }
        }
    }

    // ScriptEngine.cpp clearTeamFlags clears each player's authored build flags.
    pub fn clear_team_flags(&mut self, player_count: usize) {
        for name in [
            "USA Team is Building",
            "USA Air Team Is Building",
            "USA Inf Team Is Building",
            "China Team is Building",
            "China Air Team Is Building",
            "China Inf Team Is Building",
            "GLA Team is Building",
            "GLA Inf Team Is Building",
        ] {
            self.clear_flag(name, player_count);
        }
    }

    pub fn set_timer(&mut self, name: &str, frames: i32) -> GameLogicResult<()> {
        let counter = self.counter_mut(name)?;
        counter.value = frames;
        counter.is_countdown_timer = true;
        Ok(())
    }

    pub fn set_timer_seconds(&mut self, name: &str, seconds: f32) -> GameLogicResult<()> {
        self.set_timer(name, (seconds * LOGIC_FRAMES_PER_SECOND) as i32)
    }

    pub fn set_timer_millisecond_script_seconds(
        &mut self,
        name: &str,
        seconds: f32,
    ) -> GameLogicResult<()> {
        self.set_timer(name, millisecond_script_frames(seconds))
    }

    /// Resolve the duration after allocation, matching C++ even when counter
    /// exhaustion aliases the reserved zero slot.
    pub fn set_timer_from(
        &mut self,
        name: &str,
        millisecond_timer: bool,
        duration: impl FnOnce() -> f32,
    ) -> GameLogicResult<()> {
        let counter = self.counter_mut(name)?;
        let value = duration();
        counter.value = if millisecond_timer {
            millisecond_script_frames(value)
        } else {
            value as i32
        };
        counter.is_countdown_timer = true;
        Ok(())
    }

    pub fn stop_timer(&mut self, name: &str) -> GameLogicResult<()> {
        self.counter_mut(name)?.is_countdown_timer = false;
        Ok(())
    }

    pub fn restart_timer(&mut self, name: &str) -> GameLogicResult<()> {
        let counter = self.counter_mut(name)?;
        if counter.value > 0 {
            counter.is_countdown_timer = true;
        }
        Ok(())
    }

    pub fn add_to_timer_millisecond_script_seconds(
        &mut self,
        name: &str,
        seconds: f32,
    ) -> GameLogicResult<()> {
        self.add_timer_frames(name, millisecond_script_frames(seconds))
    }

    pub fn subtract_from_timer_millisecond_script_seconds(
        &mut self,
        name: &str,
        seconds: f32,
    ) -> GameLogicResult<()> {
        self.add_timer_frames(name, millisecond_script_frames(-seconds))
    }

    fn add_timer_frames(&mut self, name: &str, frames: i32) -> GameLogicResult<()> {
        let counter = self.counter_mut(name)?;
        counter.value = counter.value.wrapping_add(frames);
        Ok(())
    }

    pub fn adjust_timer(
        &mut self,
        name: &str,
        value: i32,
        millisecond_timer: bool,
        add: bool,
    ) -> GameLogicResult<()> {
        if millisecond_timer {
            let seconds = value as f32;
            let seconds = if add { seconds } else { -seconds };
            self.add_timer_frames(name, millisecond_script_frames(seconds))
        } else {
            self.add_timer_frames(name, if add { value } else { value.wrapping_neg() })
        }
    }

    /// C++ ScriptEngine::update (ScriptEngine.cpp:5545-5552) counts down live
    /// slots 1..count through zero and stops at -1, skipping overflow slot 0.
    pub fn tick(&mut self) {
        let end = self.counter_count.min(self.counters.len());
        for counter in self.counters[..end].iter_mut().skip(1).flatten() {
            if counter.is_countdown_timer && counter.value >= 0 {
                counter.value -= 1;
            }
        }
    }

    pub fn snapshot(&self) -> NamedTrackersSnapshot {
        let counters = self
            .counters
            .iter()
            .flatten()
            .filter(|counter| !counter.name.is_empty())
            .map(|counter| {
                (
                    counter.name.clone(),
                    counter.value,
                    counter.is_countdown_timer,
                )
            })
            .collect();
        let flags = self
            .flags
            .iter()
            .flatten()
            .filter(|flag| !flag.name.is_empty())
            .map(|flag| (flag.name.clone(), flag.value))
            .collect();
        (counters, flags)
    }

    pub fn restore(
        &mut self,
        counters: &[(String, i32, bool)],
        flags: &[(String, bool)],
    ) -> GameLogicResult<()> {
        for (name, value, is_countdown) in counters {
            let counter = self.counter_mut(name)?;
            counter.value = *value;
            counter.is_countdown_timer = *is_countdown;
        }
        for (name, value) in flags {
            self.set_flag(name, *value)?;
        }
        Ok(())
    }

    /// Legacy Xfer serializes slots (including zero) and a separate count.
    pub fn legacy_counters(&mut self) -> (&mut [Option<Counter>], &mut usize) {
        self.counter_index.clear();
        (&mut self.counters, &mut self.counter_count)
    }

    /// Legacy Xfer serializes slots (including zero) and a separate count.
    pub fn legacy_flags(&mut self) -> (&mut [Option<Flag>], &mut usize) {
        self.flag_index.clear();
        (&mut self.flags, &mut self.flag_count)
    }
}

/// The original "millisecond" script actions specify real-valued seconds.
fn millisecond_script_frames(seconds: f32) -> i32 {
    let milliseconds = seconds * 1000.0;
    real_to_int_ceil(milliseconds * (LOGIC_FRAMES_PER_SECOND / 1000.0))
}

/// Whole-frame deadlines from ScriptEngine::update and its Xfer tail.
pub struct MissionTimers {
    pub end_game: i32,
    pub close_window: i32,
}

impl Default for MissionTimers {
    fn default() -> Self {
        Self {
            end_game: -1,
            close_window: -1,
        }
    }
}

impl MissionTimers {
    pub fn start_end_game(&mut self) {
        self.end_game = 120;
    }

    pub fn start_quick_end_game(&mut self) {
        self.end_game = 1;
    }

    pub fn start_close_window(&mut self) {
        self.close_window = 120;
    }

    pub fn end_game_active(&self) -> bool {
        self.end_game >= 0
    }

    pub fn tick_end_game(&mut self) -> bool {
        tick_deadline(&mut self.end_game)
    }

    pub fn tick_close_window(&mut self) -> bool {
        tick_deadline(&mut self.close_window)
    }
}

fn tick_deadline(frames: &mut i32) -> bool {
    if *frames > 0 {
        *frames -= 1;
        *frames == 0
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhausted_counters_alias_slot_zero() {
        let mut variables = ScriptVariables::default();
        variables.reserve_empty_slots();
        for index in 1..MAX_COUNTERS {
            assert_eq!(
                variables
                    .allocate_counter(&format!("counter{index}"))
                    .unwrap(),
                index
            );
        }

        variables.set_counter("overflow-a", 7).unwrap();
        variables.increment_counter("overflow-b", 2).unwrap();

        assert_eq!(variables.allocate_counter("overflow-c").unwrap(), 0);
        assert_eq!(variables.counter("").map(|counter| counter.value), Some(9));
    }

    #[test]
    fn exhausted_flags_alias_slot_zero() {
        let mut variables = ScriptVariables::default();
        variables.reserve_empty_slots();
        for index in 1..MAX_FLAGS {
            assert_eq!(
                variables.allocate_flag(&format!("flag{index}")).unwrap(),
                index
            );
        }

        variables.set_flag("overflow-a", true).unwrap();
        assert_eq!(variables.allocate_flag("overflow-b").unwrap(), 0);
        assert_eq!(variables.flag("").map(|flag| flag.value), Some(true));
    }

    #[test]
    fn counter_increment_and_decrement_wrap_at_i32_bounds() {
        let mut variables = ScriptVariables::default();

        variables.set_counter("wrap", i32::MAX).unwrap();
        variables.increment_counter("wrap", 1).unwrap();
        assert_eq!(
            variables.counter("wrap").map(|counter| counter.value),
            Some(i32::MIN)
        );

        variables.decrement_counter("wrap", 1).unwrap();
        assert_eq!(
            variables.counter("wrap").map(|counter| counter.value),
            Some(i32::MAX)
        );
    }
}
