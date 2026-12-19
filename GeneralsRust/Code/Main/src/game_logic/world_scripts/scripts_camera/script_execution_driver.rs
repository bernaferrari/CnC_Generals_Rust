//! Live synchronous Main owner for one ScriptEngine action walk.
use super::*;
use game_engine::common::random_value::SessionRandom;
use game_engine::common::rts::science::ScienceType;
use game_engine::common::game_common::Relationship;
use gamelogic::scripting::engine::ScriptEngine;
use generals_sim::scripting::context::ScriptContext;
use generals_sim::scripting::driver::ScriptExecutionDriver;
use generals_sim::scripting::interpreter::ScriptInterpreter;
use generals_sim::scripting::object_actions::ObjectPanelFlag;
use generals_sim::scripting::receiving_program::ReceivingScriptProgram;
use generals_sim::team_area::{
    TeamAreaHost, TeamAreaMemberFacts, evaluate_team_area_membership,
    evaluate_team_area_transition,
};
use generals_sim::scripting::world::{
    ScriptAiPlayerRequest, ScriptAttacker, ScriptBridgeStatus, ScriptCameraRequest,
    ScriptCommandButton, ScriptConditionTeam, ScriptDamageSource, ScriptDisplayRequest, ScriptNamedCommand,
    ScriptObjectStatus, ScriptOwnerQuery, ScriptPlayerAreaQuery,
    ScriptPlayerConstructionRequest, ScriptPlayerRankRequest,
    ScriptSightingCandidate, ScriptSightingFilter, ScriptSightingObserver, ScriptSkirmishCensus,
    ScriptSpecialPowerReadiness, ScriptSupplyQuery,
    ScriptTeamPresence, ScriptTeamStatus, ScriptWaterRequest,
};
use std::sync::{Arc, RwLock};

#[path = "script_player_resolution.rs"]
mod script_player_resolution;
#[path = "named_map_reveals.rs"]
mod named_map_reveals;
#[path = "script_radar_events.rs"]
mod script_radar_events;
#[path = "script_command_button_readiness.rs"]
mod script_command_button_readiness;
#[path = "force_selection.rs"]
mod force_selection;
#[path = "presentation_driver.rs"]
mod presentation_driver;
#[path = "mission_driver.rs"]
mod mission_driver;


mod area_spatial_queries;
mod driver_dispatch;
mod game_logic_hooks;
mod object_actions_and_queries;
mod player_actions_and_queries;
mod team_actions_and_queries;
mod world_audio_dispatch;

fn host_script_object_status(object: &crate::game_logic::object::Object) -> ScriptObjectStatus {
    ScriptObjectStatus {
        has_ai: object.has_ai_update_interface(),
        idle: matches!(object.ai_state(), AIState::Idle)
            && !object.status.moving
            && !object.status.attacking,
        effectively_dead: object.status.effectively_dead
            || object.status.destroyed
            || !object.is_alive(),
    }
}

/// Team-area facts port bound to the receiving Main world and its trigger-edge owner.
struct OwnedTeamAreaHost<'a> {
    world: &'a GameLogic,
    trigger_world: &'a generals_sim::scripting::context::ScriptTriggerWorld,
}

impl TeamAreaHost for OwnedTeamAreaHost<'_> {
    fn member_facts(
        &mut self,
        object_id: u32,
        trigger: &game_engine::polygon_trigger::PolygonTrigger,
        current_frame: u32,
    ) -> Option<TeamAreaMemberFacts> {
        let object = self.world.host_object(ObjectId(object_id))?;
        let status = host_script_object_status(object);
        Some(TeamAreaMemberFacts {
            locomotor_surfaces: if object.has_ai_update_interface() {
                object.locomotor_surfaces
            } else {
                generals_sim::pathfinding::SURFACE_GROUND
            },
            effectively_dead: status.effectively_dead,
            destroyed: object.status.destroyed,
            inert: object.is_kind_of(KindOf::Inert),
            projectile: object.is_kind_of(KindOf::Projectile),
            mine: object.is_kind_of(KindOf::Mine),
            inside: self.trigger_world.is_inside(object_id, trigger),
            entered: self.trigger_world.did_enter(object_id, trigger, current_frame),
            exited: self.trigger_world.did_exit(object_id, trigger, current_frame),
        })
    }
}

pub(super) struct HostScriptExecutionDriver<'a> {
    world: &'a mut GameLogic,
    interpreter: Option<ScriptExecution<'a>>,
    ui: crate::game_logic::ScriptPresentationEffects<'a>,
    cached_player_difficulty: std::cell::RefCell<
        Option<(
            String,
            ScriptOwnerQuery<generals_sim::scripting::program_execution::ScriptDifficulty>,
        )>,
    >,
    #[cfg(test)]
    after_action_observer: Option<&'a mut dyn FnMut(&GameLogic)>,
}

impl<'a> HostScriptExecutionDriver<'a> {
    pub(super) fn new(world: &'a mut GameLogic) -> Self {
        Self {
            world,
            interpreter: None,
            ui: Default::default(),
            cached_player_difficulty: std::cell::RefCell::new(None),
            #[cfg(test)]
            after_action_observer: None,
        }
    }

    pub(super) fn with_execution(
        world: &'a mut GameLogic,
        interpreter: ScriptExecution<'a>,
    ) -> Self {
        Self {
            world,
            interpreter: Some(interpreter),
            ui: crate::game_logic::ScriptPresentationEffects {
                script_events: Some(interpreter),
                ..Default::default()
            },
            cached_player_difficulty: std::cell::RefCell::new(None),
            #[cfg(test)]
            after_action_observer: None,
        }
    }

    #[cfg(test)]
    pub(super) fn with_interpreter(world: &'a mut GameLogic, engine: &'a ScriptEngine) -> Self {
        let execution = world.script_execution_for(engine);
        Self::with_execution(world, execution)
    }

    pub(super) fn with_effects(
        world: &'a mut GameLogic,
        interpreter: ScriptExecution<'a>,
        mut ui: crate::game_logic::ScriptPresentationEffects<'a>,
    ) -> Self {
        ui.script_events = Some(interpreter);
        world.deliver_pending_script_ui(&mut ui);
        Self {
            world,
            interpreter: Some(interpreter),
            ui,
            cached_player_difficulty: std::cell::RefCell::new(None),
            #[cfg(test)]
            after_action_observer: None,
        }
    }

    pub(super) fn advance_frame(&mut self) -> generals_sim::GameLogicResult<()> {
        if self.interpreter.is_none() {
            return Err(generals_sim::GameLogicError::Configuration(
                "Script frame requires the session's interpreter".into(),
            ));
        }
        self.with_script_program(|runtime, frame, program| {
            runtime.advance_frame(frame, program).map(|_| ())
        })
    }

    pub(super) fn with_script_program<R>(
        &mut self,
        execute: impl FnOnce(&ScriptInterpreter, u32, &mut ReceivingScriptProgram<'_>) -> R,
    ) -> R {
        match self.interpreter.expect("script walk borrowed its interpreter") {
            ScriptExecution::Receiving(runtime) => {
                let frame = self.world.frame;
                let mut program = ReceivingScriptProgram::new(runtime, self);
                execute(runtime, frame, &mut program)
            }
            ScriptExecution::Legacy(engine) => {
                engine.with_script_program(self.world.script_context(), self, execute)
            }
        }
    }

    #[cfg(test)]
    pub(super) fn with_test_effects(
        world: &'a mut GameLogic,
        engine: &'a ScriptEngine,
        ui: crate::game_logic::ScriptPresentationEffects<'a>,
    ) -> Self {
        let execution = world.script_execution_for(engine);
        Self::with_effects(world, execution, ui)
    }

    #[cfg(test)]
    pub(super) fn with_ui(
        world: &'a mut GameLogic,
        interpreter: &'a ScriptEngine,
        mut ui: Option<&'a mut dyn crate::game_logic::ScriptUiEffects>,
    ) -> Self {
        let effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: None,
            script_events: None,
            partition: None,
            pose_triggers: None,
            audio: None,
            terrain: None,
            ui: ui,
            #[cfg(feature = "game_client")]
            headless_particles: None,
            view: None,
        };
        Self::with_test_effects(world, interpreter, effects)
    }

    /// Callback delivery while the interpreter is already borrowed by a frame
    /// or AI script walk uses that exact interpreter, never a missing field.
    pub(crate) fn complete_structure(&mut self, object: ObjectId) {
        let _ = self.world
            .notify_structure_construction_complete_with_effects(
                object,
                self.interpreter,
                &mut self.ui,
            );
    }

    /// Observe production state at the immediate between-action callback in
    /// unit tests; this field/method do not exist in production builds.
    #[cfg(test)]
    pub(super) fn with_after_action_observer(
        mut self,
        observer: &'a mut dyn FnMut(&GameLogic),
    ) -> Self {
        self.after_action_observer = Some(observer);
        self
    }

    fn choose_victim_uses_normal(&self) -> bool {
        self.interpreter
            .map(crate::game_logic::ScriptExecution::interpreter)
            .or_else(|| self.world.script_interpreter())
            .expect("script target selection must borrow its receiving interpreter")
            .frame()
            .choose_victim_always_uses_normal
    }

    fn status(object: &crate::game_logic::object::Object) -> ScriptObjectStatus {
        host_script_object_status(object)
    }

    fn owned_team(&self, id: u32) -> Option<Arc<RwLock<gamelogic::team::Team>>> {
        self.world
            .team_factory
            .lock()
            .expect("owned script team factory")
            .instances()
            .find_by_id(id)
    }
}

impl HostScriptExecutionDriver<'_> {
    fn owned_audio_extra_receipts(&self) -> Vec<u32> {
        let mut extra_handles = Vec::new();
        if let (Some(view), Some(audio)) = (self.ui.view.as_deref(), self.ui.audio.as_deref()) {
            view.visit_owned_ambient_audio_handles(&mut |device, handle| {
                if audio.accepts_audio_device(device) {
                    extra_handles.push(handle);
                }
            });
        }
        if let (Some(ui), Some(audio)) = (self.ui.ui.as_deref(), self.ui.audio.as_deref()) {
            ui.visit_owned_menu_audio_receipts(&mut |device, handles| {
                if audio.accepts_audio_device(device) {
                    extra_handles.extend_from_slice(handles);
                }
            });
        }
        extra_handles
    }

    fn admit_owned_script_audio(
        &mut self,
        event: &game_engine::common::audio::AudioEventRts,
        source_player: i32,
    ) -> generals_sim::GameLogicResult<()> {
        let locality = self
            .world
            .receiving_audio_locality_for_player(source_player);
        let Some(audio) = self.ui.audio.as_deref_mut() else {
            return Ok(());
        };
        let mut selection = crate::game_logic::SessionAudioSelection {
            logic: &self.world.logic_random,
            audio: &mut self.world.session_view.audio_random,
        };
        audio
            .submit_selected_audio(
                event,
                &locality,
                &mut selection,
                self.world.queued_audio_events.policy(),
            )
            .map_err(generals_sim::GameLogicError::Configuration)
    }

    /// CPP OpenContain::addOrRemoveObjFromWorld removes enclosed riders and
    /// their descendants from the partition. Non-enclosing riders stay visible.
    fn is_in_script_partition(&self, candidate: &Object) -> bool {
        let mut rider = candidate;
        // A valid containment chain cannot visit more objects than this world
        // owns. Broken references and cycles cannot supply a visible candidate.
        for _ in 0..self.world.host_objects().registered_len() {
            let Some(container_id) = rider.contained_by else {
                return true;
            };
            let Some(container) = self.world.host_object(container_id) else {
                return false;
            };
            if container.is_enclosing_container_for(rider) {
                return false;
            }
            rider = container;
        }
        false
    }
}

#[cfg(test)]
#[path = "map_visibility_owner_tests.rs"]
mod map_visibility_owner_tests;

#[cfg(test)]
#[path = "water_owner_tests.rs"]
mod water_owner_tests;

#[cfg(test)]
#[path = "object_effect_owner_tests.rs"]
mod object_effect_owner_tests;

#[cfg(all(test, feature = "game_client"))]
#[path = "screen_shake_phase_tests.rs"]
mod screen_shake_phase_tests;

#[cfg(test)]
#[path = "target_selection_owner_tests.rs"]
mod target_selection_owner_tests;

#[cfg(test)]
#[path = "named_upgrade_owner_tests.rs"]
mod named_upgrade_owner_tests;

#[cfg(test)]
#[path = "named_cache_action_owner_tests.rs"]
mod named_cache_action_owner_tests;

#[path = "named_cache_mutation_actions.rs"]
mod named_cache_mutation_actions;

#[path = "named_cache_factory_actions.rs"]
mod named_cache_factory_actions;

#[path = "named_cache_ability_actions.rs"]
mod named_cache_ability_actions;

#[cfg(test)]
#[path = "named_cache_condition_owner_tests.rs"]
mod named_cache_condition_owner_tests;

#[cfg(test)]
#[path = "team_area_transition_owner_tests.rs"]
mod team_area_transition_owner_tests;
