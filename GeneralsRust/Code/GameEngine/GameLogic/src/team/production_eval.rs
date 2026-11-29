// Legacy host adapter for simulation-owned team production conditions.
//
// The behavior is the original C++ service boundary, but the adapter is a
// small explicit seam: sim code receives it instead of resolving script and
// player services itself.

use generals_sim::player_init::Difficulty;

/// Compatibility adapter over the receiving legacy script/player services.
pub(crate) struct LegacyTeamProductionConditionHost;

impl TeamProductionConditionHost for LegacyTeamProductionConditionHost {
    fn find_script_clone_by_name(&mut self, name: &str) -> Option<Script> {
        let script_engine = get_script_engine();
        let Ok(mut engine_guard) = script_engine.write() else {
            return None;
        };
        engine_guard
            .as_mut()
            .and_then(|engine| engine.find_script_clone_by_name(name))
    }

    fn evaluate_conditions(
        &mut self,
        script: &mut Script,
        player_name: Option<&str>,
        current_frame: u32,
    ) -> bool {
        let script_engine = get_script_engine();
        let Ok(mut engine_guard) = script_engine.write() else {
            return false;
        };
        let Some(engine) = engine_guard.as_mut() else {
            return false;
        };
        engine.evaluate_conditions(script, None, player_name, current_frame)
    }

    fn controlling_player_difficulty(&mut self, player_name: Option<&str>) -> Difficulty {
        let Some(owner) = player_name else {
            return Difficulty::Normal;
        };
        let difficulty = player_list()
            .read()
            .ok()
            .and_then(|list| list.find_player_by_name(owner))
            .and_then(|player| {
                player
                    .read()
                    .ok()
                    .map(|guard| guard.get_player_difficulty())
            });
        match difficulty.unwrap_or(crate::player::GameDifficulty::Normal) {
            crate::player::GameDifficulty::Easy => Difficulty::Easy,
            crate::player::GameDifficulty::Normal => Difficulty::Normal,
            crate::player::GameDifficulty::Hard => Difficulty::Hard,
            crate::player::GameDifficulty::Brutal => Difficulty::Brutal,
        }
    }
}

/// Legacy method surface retained for gamelogic callers while the canonical
/// implementation lives in `generals_sim::team::TeamPrototype`.
pub trait TeamPrototypeProductionEvalExt {
    fn evaluate_production_condition(&self) -> Bool;
    fn evaluate_production_condition_at_frame(&self, current_frame: u32) -> Bool;
}

impl TeamPrototypeProductionEvalExt for TeamPrototype {
    fn evaluate_production_condition(&self) -> Bool {
        self.evaluate_production_condition_at_frame(crate::helpers::TheGameLogic::get_frame())
    }

    fn evaluate_production_condition_at_frame(&self, current_frame: u32) -> Bool {
        let mut host = LegacyTeamProductionConditionHost;
        self.evaluate_production_condition_at_frame_with_host(current_frame, &mut host)
    }
}

/// Legacy script-engine loader surface for simulation-owned generic script leases.
pub trait TeamPrototypeGenericRuntimeExt {
    fn take_or_load_generic_script_runtime(
        &self,
        index: usize,
        script_engine: &crate::scripting::engine::ScriptEngineHandle,
    ) -> Option<GenericScriptRuntimeLease>;

    fn take_or_load_generic_script_runtime_checked(
        &self,
        index: usize,
        script_engine: &crate::scripting::engine::ScriptEngineHandle,
    ) -> Result<Option<GenericScriptRuntimeLease>, GenericScriptRuntimeBusy>;
}

impl TeamPrototypeGenericRuntimeExt for TeamPrototype {
    fn take_or_load_generic_script_runtime(
        &self,
        index: usize,
        script_engine: &crate::scripting::engine::ScriptEngineHandle,
    ) -> Option<GenericScriptRuntimeLease> {
        self.take_or_load_generic_script_runtime_checked(index, script_engine)
            .ok()
            .flatten()
    }

    fn take_or_load_generic_script_runtime_checked(
        &self,
        index: usize,
        script_engine: &crate::scripting::engine::ScriptEngineHandle,
    ) -> Result<Option<GenericScriptRuntimeLease>, GenericScriptRuntimeBusy> {
        let Some(script_name) = self.get_generic_script(index).map(ToString::to_string) else {
            return Ok(None);
        };
        if script_name.is_empty() {
            return Ok(None);
        }
        self.take_generic_script_runtime_with_loader(index, || {
            script_engine.read().ok().and_then(|engine_guard| {
                engine_guard
                    .as_ref()
                    .and_then(|engine| engine.find_script_duplicate_by_name(&script_name))
            })
        })
    }
}

/// C++ save-time `m_owningPlayer->getPlayerIndex()` with the existing neutral fallback.
pub(crate) fn team_prototype_owning_player_index(prototype: &TeamPrototype) -> Int {
    let owner_name = prototype.get_owner_name().as_str();
    player_list()
        .read()
        .ok()
        .and_then(|list| {
            if owner_name.is_empty() {
                list.get_neutral_player()
            } else {
                list.find_player_by_name(owner_name)
                    .or_else(|| list.get_neutral_player())
            }
        })
        .and_then(|player| player.read().ok().map(|p| p.get_player_index()))
        .unwrap_or(-1)
}

/// C++ load-time `m_owningPlayer = ThePlayerList->getNthPlayer(index)`.
pub(crate) fn bind_team_prototype_owner_index(prototype: &mut TeamPrototype, index: Int) {
    if index < 0 {
        prototype.set_owner_name(String::new().into());
        return;
    }
    let owner_name = player_list()
        .read()
        .ok()
        .and_then(|list| list.get_player(index).cloned())
        .and_then(|player| {
            player
                .read()
                .ok()
                .and_then(|p| NameKeyGenerator::key_to_name(p.get_player_name_key()))
        })
        .unwrap_or_default();
    prototype.set_owner_name(owner_name.into());
}
