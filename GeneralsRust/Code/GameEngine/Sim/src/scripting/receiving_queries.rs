//! Queries from the match driving a script condition.

use super::ScriptError;
use super::driver::ScriptExecutionDriver;
use super::media_conditions::ScriptMediaQueries;
use super::player_area_supply_conditions::ScriptAreaSupplyQueries;
use super::player_census_conditions::ScriptCensusQueries;
use super::player_event_conditions::ScriptPlayerEventQueries;
use super::program_execution::ScriptConditionQueries;
use super::world::{
    HostScriptPlayerCensus, ScriptOwnerQuery, ScriptPlayerAreaCensus, ScriptPlayerAreaQuery,
    ScriptPlayerCensusScope, ScriptSupplyQuery,
};
use game_engine::common::rts::ScienceType;

/// Compatibility observations used only by conditions with no receiving owner.
pub trait ScriptConditionFallback {
    fn can_observe_transport(&self) -> bool;
    fn audio_duration_ms(&self, name: &str) -> f32;
    fn music_track_completed(&self, name: &str, times: i32) -> bool;
}

pub struct ScriptDriverQueries<'a> {
    world: &'a mut dyn ScriptExecutionDriver,
    fallback: Option<&'a dyn ScriptConditionFallback>,
}

impl<'a> ScriptDriverQueries<'a> {
    pub fn new(
        world: &'a mut dyn ScriptExecutionDriver,
        fallback: Option<&'a dyn ScriptConditionFallback>,
    ) -> Self {
        Self { world, fallback }
    }
}

impl ScriptConditionQueries for ScriptDriverQueries<'_> {
    fn receiving_world(&mut self) -> &mut dyn ScriptExecutionDriver {
        self.world
    }

    fn can_observe_transport(&self) -> bool {
        self.fallback
            .is_none_or(|fallback| fallback.can_observe_transport())
    }
}

impl ScriptMediaQueries for ScriptDriverQueries<'_> {
    fn audio_duration_ms(&self, name: &str) -> f32 {
        self.world
            .script_audio_duration_ms(name)
            .unwrap_or_else(|| {
                self.fallback
                    .map_or(0.0, |fallback| fallback.audio_duration_ms(name))
            })
    }

    fn music_track_completed(&mut self, name: &str, times: i32) -> Result<bool, ScriptError> {
        match self.world.music_track_completed(name, times) {
            Some(result) => result.map_err(|error| ScriptError::ExecutionFailed(error.to_string())),
            None => Ok(self
                .fallback
                .is_some_and(|fallback| fallback.music_track_completed(name, times))),
        }
    }
}

impl ScriptPlayerEventQueries for ScriptDriverQueries<'_> {
    fn player_slot(
        &mut self,
        player: &str,
        mask: u32,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<usize> {
        self.world
            .script_event_player_slot(player, mask, current_player)
    }

    fn named_source(&self, unit: &str, this_object: Option<u32>) -> Option<u32> {
        match self.world.named_object_id(unit, this_object) {
            ScriptOwnerQuery::Present(id) => Some(id),
            ScriptOwnerQuery::Missing | ScriptOwnerQuery::Unavailable => None,
        }
    }

    fn science_source(
        &mut self,
        player: &str,
        mask: u32,
        science: &str,
        current_player: Option<&str>,
    ) -> ScriptOwnerQuery<(usize, Option<ScienceType>)> {
        self.world
            .player_acquired_science_source(player, mask, science, current_player)
    }
}

impl ScriptCensusQueries for ScriptDriverQueries<'_> {
    fn census(
        &mut self,
        player: &str,
        mask: u32,
        current: Option<&str>,
        scope: ScriptPlayerCensusScope,
    ) -> ScriptOwnerQuery<(i32, HostScriptPlayerCensus)> {
        self.world.player_census(player, mask, current, scope)
    }

    fn count_changed_frame(&self) -> Option<u32> {
        match self.world.object_count_changed_frame() {
            ScriptOwnerQuery::Present(frame) => Some(frame),
            ScriptOwnerQuery::Missing | ScriptOwnerQuery::Unavailable => None,
        }
    }

    fn template_exists(&self, name: &str) -> ScriptOwnerQuery<bool> {
        self.world.literal_template_exists(name)
    }

    fn template_count(
        &self,
        player: i32,
        names: &[String],
        ignore_dead: bool,
    ) -> ScriptOwnerQuery<Option<i32>> {
        self.world.player_template_count(player, names, ignore_dead)
    }

    fn player_count_active(&self, player: i32) -> bool {
        self.world.player_count_active(player)
    }

    fn can_build_any(
        &mut self,
        player: &str,
        mask: u32,
        names: &[String],
        current: Option<&str>,
    ) -> ScriptOwnerQuery<(u32, bool)> {
        self.world
            .skirmish_player_can_build_any(player, mask, names, current)
    }
}

impl ScriptAreaSupplyQueries for ScriptDriverQueries<'_> {
    fn outside_preflight(
        &mut self,
        player: &str,
        mask: u32,
        area: &str,
        current: Option<&str>,
    ) -> ScriptOwnerQuery<(u32, bool)> {
        self.world
            .player_outside_area_preflight(player, mask, area, current)
    }

    fn area_value(
        &mut self,
        player: &str,
        mask: u32,
        area: &str,
        current: Option<&str>,
        query: ScriptPlayerAreaQuery<'_>,
    ) -> ScriptOwnerQuery<ScriptPlayerAreaCensus> {
        self.world
            .player_area_value(player, mask, area, current, query)
    }

    fn supply_source(
        &mut self,
        player: &str,
        mask: u32,
        current: Option<&str>,
        query: ScriptSupplyQuery,
    ) -> ScriptOwnerQuery<(u32, bool)> {
        self.world
            .player_supply_source(player, mask, current, query)
    }
}
