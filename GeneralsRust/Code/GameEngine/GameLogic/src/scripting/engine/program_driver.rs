// Standalone callbacks for simulation script execution.

use crate::scripting::executor::{
    ScriptActionDispatcher, ScriptActionResult, ScriptConditionEvaluator, ScriptError,
};
use game_engine::common::system::kind_of::KindOfMask;
use generals_sim::scripting::object_actions::ObjectAction;
use generals_sim::scripting::player_actions::PlayerAction;
use generals_sim::scripting::program_execution::ScriptConditionQueries;
use generals_sim::scripting::receiving_program::{
    ReceivingScriptProgram, ScriptConditionFallback, ScriptDriverQueries, ScriptProgramFallback,
};

struct LegacyScriptProgram<'engine> {
    engine: &'engine ScriptEngine,
    context: std::cell::RefCell<ScriptContext>,
    side_players: Option<Vec<Option<String>>>,
}

impl<'engine> ScriptProgramFallback<'engine> for LegacyScriptProgram<'engine> {
    fn condition_fallback(&self) -> &dyn ScriptConditionFallback {
        self.engine
    }

    fn evaluate_world_condition(
        &self,
        condition: &mut Condition,
        world: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<bool> {
        self.engine
            .with_active(|| {
                ScriptConditionEvaluator::new(self.engine, &self.context)
                    .evaluate_world_condition_truth_with_driver(condition, world)
            })
            .map_err(|e| GameLogicError::Configuration(format!("Script condition error: {e}")))
    }

    fn execute_world_action(
        &self,
        action: &ScriptAction,
        world: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<ScriptActionResult> {
        self.engine
            .with_active(|| {
                ScriptActionDispatcher::new(self.engine, &self.context)
                    .execute_legacy_action_with_driver(action, world)
            })
            .map_err(|e| GameLogicError::Configuration(format!("Script action error: {e}")))
    }

    fn execute_player_action(
        &self,
        action: PlayerAction<'_>,
        world: &mut dyn ScriptExecutionDriver,
    ) -> Result<ScriptActionResult, ScriptError> {
        self.engine.with_active(|| {
            ScriptActionDispatcher::new(self.engine, &self.context)
                .execute_standalone_player_action(action, world)
        })
    }

    fn execute_object_action(&self, action: ObjectAction<'_>) -> ScriptActionResult {
        self.engine.with_active(|| {
            ScriptActionDispatcher::new(self.engine, &self.context)
                .execute_standalone_object_action(action)
        })
    }

    fn player_difficulty(&self, name: &str) -> Option<ScriptDifficulty> {
        use generals_sim::scripting::frame::AIDifficulty;
        self.engine
            .standalone_player_difficulty(name)
            .map(|difficulty| ScriptDifficulty::from(AIDifficulty::from(difficulty)))
    }

    fn team_player(&self, team: u32) -> Option<String> {
        self.engine.standalone_team_player(team)
    }

    fn condition_team_after(&self, name: &str, after: Option<u32>) -> Option<u32> {
        self.engine
            .team_factory
            .lock()
            .ok()
            .and_then(|factory| factory.instances().condition_after(name, after))
    }

    fn resolve_sequence_actors(
        &self,
        object: Option<u32>,
        team: Option<u32>,
    ) -> Box<dyn StandaloneSequentialActors + 'engine> {
        Box::new(CoreSequentialActors::resolve(self.engine, object, team))
    }

    fn random_int(&self, low: i32, high: i32) -> i32 {
        game_engine::common::random_value::get_game_logic_random_value(low, high)
    }

    fn random_real(&self, low: f32, high: f32) -> f32 {
        game_engine::common::random_value::get_game_logic_random_value_real(low, high)
    }

    fn priority_template_name(&self, name: &str) -> Option<String> {
        legacy_priority_template_name(name)
    }

    fn priority_templates_with_kind(&self, kind: KindOfMask) -> Option<Vec<String>> {
        legacy_priority_template_names_of_kind(kind)
    }

    fn create_named_cache(&self) {
        self.engine.create_named_cache();
    }

    fn destroy_win_lose_window(&self) -> GameLogicResult<()> {
        self.engine.destroy_standalone_win_lose_window()
    }

    fn queue_clear_game_data(&self) {
        use game_engine::common::message_stream::GameMessageType;
        if let Ok(mut stream) = self.engine.common.application.message_stream.write() {
            stream.append_message(GameMessageType::ClearGameData);
        }
    }

    fn side_player(&mut self, side: usize) -> Option<String> {
        self.side_players
            .get_or_insert_with(|| self.engine.standalone_side_player_names())
            .get(side)
            .cloned()
            .flatten()
    }

    fn update_teams(&self) -> GameLogicResult<()> {
        let query = self.engine.host_query();
        if let Some(world) = query.world() {
            // The standalone factory still dispatches callbacks in its scope.
            let frame = self.context.borrow().current_frame;
            self.engine.with_active(|| {
                crate::system::engine_stores::with_world_services(world, || {
                    if let Ok(mut factory) = self.engine.team_factory.lock() {
                        factory.update(&query);
                    }
                });
                crate::team::dispatch_pending_team_script_events(world, self.engine, frame);
            });
        }
        Ok(())
    }

}

impl ScriptConditionFallback for ScriptEngine {
    fn audio_duration_ms(&self, name: &str) -> f32 {
        self.standalone_audio_duration_ms(name)
    }

    fn music_track_completed(&self, name: &str, times: i32) -> bool {
        if let Some(Some(finished)) = self.with_execution_read(|engine| {
            engine.action_handler().map(|handler| {
                engine.with_active(|| handler.has_music_track_completed(name, times))
            })
        }) {
            return finished;
        }
        self.owning_world_services()
            .is_some_and(|world| TheAudio::of(&world).has_music_track_completed(name, times))
    }
}

fn legacy_priority_template_name(name: &str) -> Option<String> {
    TheThingFactory::find_template(name).map(|template| template.get_name().to_string())
}

fn legacy_priority_template_names_of_kind(kind: KindOfMask) -> Option<Vec<String>> {
    legacy_priority_template_names(|template| template.is_any_kind_of_bits(kind.bits()))
}

fn legacy_priority_template_names(
    matches_kind: impl Fn(&EngineThingTemplate) -> bool,
) -> Option<Vec<String>> {
    let factory = get_thing_factory().ok()?;
    let mut current = factory.as_ref()?.first_template().cloned();
    let mut names = Vec::new();
    while let Some(template) = current {
        if matches_kind(&template) {
            names.push(template.get_name().to_string());
        }
        current = template.get_next_template().as_ref().cloned();
    }
    Some(names)
}

impl ScriptEngine {
    /// Supply standalone callbacks for the lifetime of one compatibility walk.
    pub(crate) fn with_script_program<R>(
        &self,
        context: ScriptContext,
        driver: &mut dyn ScriptExecutionDriver,
        execute: impl FnOnce(&ScriptInterpreter, u32, &mut ReceivingScriptProgram<'_>) -> R,
    ) -> R {
        let frame = context.current_frame;
        let runtime = self.interpreter();
        if driver.uses_receiving_script_bindings() {
            return execute(runtime, frame, &mut ReceivingScriptProgram::new(runtime, driver));
        }
        let mut fallback = LegacyScriptProgram {
            engine: self,
            context: std::cell::RefCell::new(context),
            side_players: None,
        };
        let mut program = ReceivingScriptProgram::with_fallback(runtime, driver, &mut fallback);
        execute(runtime, frame, &mut program)
    }

    pub(crate) fn condition_queries<'a>(
        &'a self,
        driver: &'a mut dyn ScriptExecutionDriver,
    ) -> impl ScriptConditionQueries + 'a {
        let fallback = (!driver.uses_receiving_script_bindings())
            .then_some(self as &dyn ScriptConditionFallback);
        ScriptDriverQueries::new(driver, fallback)
    }

    /// The standalone side walk releases its roster loans before running actions.
    fn standalone_side_player_names(&self) -> Vec<Option<String>> {
        let Ok(roster) = self.players.try_read() else {
            return Vec::new();
        };
        let count = roster.get_player_count().min(Self::MAX_PLAYER_COUNT);
        (0..count)
            .map(|side| {
                roster.get_player(side as i32).and_then(|player| {
                    let player = player.read().ok()?;
                    crate::lock_or_recover(&self.common.name_key_namespace)
                        .key_to_name(player.get_player_name_key())
                })
            })
            .collect()
    }

    fn standalone_player_difficulty(&self, name: &str) -> Option<crate::player::GameDifficulty> {
        let key = crate::lock_or_recover(&self.common.name_key_namespace).name_to_key(name);
        self.players
            .read()
            .ok()
            .and_then(|list| list.find_player_by_name_key(key))
            .and_then(|player| {
                player
                    .read()
                    .ok()
                    .map(|player| player.get_player_difficulty())
            })
    }
}
