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

pub type ScriptProgramWorld<'a> = ReceivingScriptProgram<'a, LegacyScriptProgram<'a>>;

pub struct LegacyScriptProgram<'engine> {
    engine: &'engine ScriptEngine,
    context: std::cell::RefCell<ScriptContext>,
    side_players: Option<Vec<Option<String>>>,
    #[cfg(feature = "script_profiling")]
    started_at: Instant,
}

#[cfg(test)]
mod standalone_render_policy_tests {
    use super::*;
    use crate::system::engine_stores::{new_world_services, with_world_services};
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptActionType};

    #[test]
    fn standalone_render_policy_uses_its_bound_logic_and_lighting() {
        let source = new_world_services();
        let peer = new_world_services();
        let source_logic = with_world_services(&source, || source.game_logic_mutex());
        let peer_logic = with_world_services(&peer, || peer.game_logic_mutex());
        let engine = ScriptEngine::new_with_services(&source).unwrap();
        let mut cap = ScriptAction::new(ScriptActionType::OptionsSetParticleCapMode);
        cap.add_parameter(Parameter::with_int(ParameterType::Int, 0))
            .unwrap();
        let mut light = ScriptAction::new(ScriptActionType::SetInfantryLightingOverride);
        light
            .add_parameter(Parameter::with_real(ParameterType::Real, 2.0))
            .unwrap();

        with_world_services(&peer, || {
            engine.friend_execute_action(&cap, None);
            engine.friend_execute_action(&light, None);
            assert!(!source_logic.lock().unwrap().get_show_dynamic_lod());
            assert!(peer_logic.lock().unwrap().get_show_dynamic_lod());
            let scale = |owner: &crate::system::engine_stores::WorldServices| {
                owner
                    .common()
                    .system
                    .runtime_global_data
                    .read()
                    .script_override_infantry_light_scale
            };
            assert_eq!(scale(&source), 2.0);
            assert_eq!(scale(&peer), -1.0);
            engine.friend_execute_action(
                &ScriptAction::new(ScriptActionType::ResetInfantryLightingOverride),
                None,
            );
            assert_eq!(scale(&source), -1.0);
        });
    }
}

impl<'engine> ScriptProgramFallback for LegacyScriptProgram<'engine> {
    type SequentialActors = CoreSequentialActors<'engine>;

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
            .and_then(|factory| factory.condition_team_after(name, after))
    }

    fn resolve_sequence_actors(
        &self,
        object: Option<u32>,
        team: Option<u32>,
    ) -> Self::SequentialActors {
        CoreSequentialActors::resolve(self.engine, object, team)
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

    #[cfg(feature = "script_profiling")]
    fn frame_completed(&self) {
        let elapsed = self.started_at.elapsed().as_secs_f64();
        let mut inner = self.engine.lock_inner_mut();
        inner.stats.cur_update_time = elapsed;
        inner.stats.total_update_time += elapsed;
        inner.stats.num_frames += 1.0;
        inner.stats.max_update_time = inner.stats.max_update_time.max(elapsed);
    }
}

impl ScriptConditionFallback for ScriptEngine {
    fn can_observe_transport(&self) -> bool {
        // The standalone evaluator admits the observation only outside an
        // existing ScriptEngineInner loan.
        self.inner.try_borrow_mut().is_ok()
    }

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

fn script_priority_template_name(driver: &dyn ScriptExecutionDriver, name: &str) -> Option<String> {
    match driver.literal_template_exists(name) {
        ScriptOwnerQuery::Present(true) => Some(name.to_owned()),
        ScriptOwnerQuery::Present(false) | ScriptOwnerQuery::Missing => None,
        ScriptOwnerQuery::Unavailable => legacy_priority_template_name(name),
    }
}

fn legacy_priority_template_name(name: &str) -> Option<String> {
    TheThingFactory::find_template(name).map(|template| template.get_name().to_string())
}

fn script_priority_templates_with_kind(
    driver: &dyn ScriptExecutionDriver,
    kind: KindOfMask,
) -> Option<Vec<String>> {
    match driver.priority_templates_with_kind(kind) {
        ScriptOwnerQuery::Present(names) => Some(names),
        ScriptOwnerQuery::Missing => None,
        ScriptOwnerQuery::Unavailable => legacy_priority_template_names_of_kind(kind),
    }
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

pub(crate) fn script_timer_random_int(
    driver: &dyn ScriptExecutionDriver,
    low: i32,
    high: i32,
) -> i32 {
    use game_engine::common::random_value::get_game_logic_random_value;

    match driver.logic_random() {
        Some(random) => random.next_int(low, high),
        None => get_game_logic_random_value(low, high),
    }
}

pub(crate) fn script_timer_random_real(
    driver: &dyn ScriptExecutionDriver,
    low: f32,
    high: f32,
) -> f32 {
    use game_engine::common::random_value::get_game_logic_random_value_real;

    match driver.logic_random() {
        Some(random) => random.next_real(low, high),
        None => get_game_logic_random_value_real(low, high),
    }
}

impl ScriptEngine {
    /// Bind the compatibility operations to one script invocation. Creating
    /// the adapter does not publish an engine or borrow a legacy store.
    pub fn script_program_fallback(&self, context: ScriptContext) -> LegacyScriptProgram<'_> {
        LegacyScriptProgram {
            engine: self,
            context: std::cell::RefCell::new(context),
            side_players: None,
            #[cfg(feature = "script_profiling")]
            started_at: Instant::now(),
        }
    }

    pub fn with_script_program<R>(
        &self,
        context: ScriptContext,
        driver: &mut dyn ScriptExecutionDriver,
        execute: impl FnOnce(&ScriptInterpreter, u32, &mut ScriptProgramWorld<'_>) -> R,
    ) -> R {
        let frame = context.current_frame;
        let mut program = ReceivingScriptProgram::new(
            self.interpreter(),
            driver,
            self.script_program_fallback(context),
        );
        execute(self.interpreter(), frame, &mut program)
    }

    pub(crate) fn condition_queries<'a>(
        &'a self,
        driver: &'a mut dyn ScriptExecutionDriver,
    ) -> impl ScriptConditionQueries + 'a {
        let fallback = (!driver.uses_receiving_script_bindings())
            .then_some(self as &dyn ScriptConditionFallback);
        ScriptDriverQueries::new(driver, fallback)
    }

    pub(crate) fn execute_local_control_action(
        &self,
        action: &ScriptAction,
        driver: &dyn ScriptExecutionDriver,
    ) -> Result<ScriptActionResult, ScriptError> {
        let handled = self.runtime.try_execute_control_action(
            action,
            |name, active| self.notify_script_activation(name, active),
            |name| script_priority_template_name(driver, name),
            |kind| script_priority_templates_with_kind(driver, kind),
        )?;
        if handled {
            Ok(ScriptActionResult::Success)
        } else {
            Err(ScriptError::ExecutionFailed(format!(
                "Expected interpreter control, got {:?}",
                action.action_type,
            )))
        }
    }

    pub(crate) fn apply_standalone_render_policy(
        &self,
        policy: generals_sim::scripting::world::ScriptRenderPolicy,
    ) {
        use generals_sim::scripting::world::ScriptRenderPolicy;

        match policy {
            ScriptRenderPolicy::InfantryLightScale(scale) => {
                self.common
                    .system
                    .runtime_global_data
                    .write()
                    .script_override_infantry_light_scale = scale;
            }
            ScriptRenderPolicy::DynamicLod(enabled) => {
                let logic = self.object_registry.owning_logic().or_else(|| {
                    self.owner_world
                        .upgrade()
                        .map(|owner| owner.game_logic_mutex())
                });
                if let Some(Ok(mut logic)) = logic.map(|logic| logic.lock()) {
                    logic.set_show_dynamic_lod(enabled);
                }
            }
        }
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
                    self.common
                        .name_key_namespace
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .key_to_name(player.get_player_name_key())
                })
            })
            .collect()
    }

    fn standalone_player_difficulty(&self, name: &str) -> Option<crate::player::GameDifficulty> {
        let key = self
            .common
            .name_key_namespace
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .name_to_key(name);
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
