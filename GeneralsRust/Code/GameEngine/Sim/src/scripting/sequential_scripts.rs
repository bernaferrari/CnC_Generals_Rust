//! Ordered sequential actions and their per-interpreter queue.
//! C++ ScriptEngine.cpp:7714–8070, 8103–8198.

use super::ScriptActionResult;
use super::driver::ScriptExecutionDriver;
use super::interpreter::ScriptInterpreter;
use super::program::{Script, ScriptAction, ScriptActionType};
use super::program_execution::{self, ScriptProgramDriver};
use super::world::{ScriptObjectStatus, ScriptOwnerQuery, ScriptTeamStatus};
use crate::{GameLogicError, GameLogicResult};
use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;

const INVALID_ID: u32 = 0;
const MAX_SPIN_COUNT: i32 = 20;

#[derive(Debug, Clone)]
pub struct SequentialScript {
    pub team_to_exec_on: Option<u32>,
    pub object_id: u32,
    pub script_to_execute_sequentially: Option<Box<Script>>,
    pub current_instruction: i32,
    /// Zero finishes this run, -1 repeats indefinitely, other values count down.
    pub times_to_loop: i32,
    pub frames_to_wait: i32,
    pub dont_advance_instruction: bool,
    pub next_script_in_sequence: Option<Box<SequentialScript>>,
    // Reconcile the same node across reentrant action dispatch. The identity
    // belongs to the live queue and does not participate in the save format.
    token: Option<NonZeroU64>,
}

impl Default for SequentialScript {
    fn default() -> Self {
        Self::new()
    }
}

impl SequentialScript {
    pub fn new() -> Self {
        Self {
            team_to_exec_on: None,
            object_id: INVALID_ID,
            script_to_execute_sequentially: None,
            current_instruction: -1,
            times_to_loop: 0,
            frames_to_wait: -1,
            dont_advance_instruction: false,
            next_script_in_sequence: None,
            token: None,
        }
    }

    fn advance(&mut self) -> Option<ScriptAction> {
        if self.dont_advance_instruction {
            self.dont_advance_instruction = false;
        } else {
            self.current_instruction += 1;
        }
        let index = usize::try_from(self.current_instruction).ok()?;
        let mut action = self
            .script_to_execute_sequentially
            .as_ref()?
            .action
            .as_deref()?;
        for _ in 0..index {
            action = action.get_next()?;
        }
        Some(action.clone())
    }
}

/// C++ SequentialScript::xfer serializes each head without its successors.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct SequentialScriptSnapshot {
    pub team_id: u32,
    pub object_id: u32,
    pub script_name: String,
    pub current_instruction: i32,
    pub times_to_loop: i32,
    pub frames_to_wait: i32,
    pub dont_advance_instruction: bool,
}

#[derive(Clone, Copy)]
struct SequentialTarget {
    pub object_id: u32,
    pub team_id: Option<u32>,
}

struct SequentialReadiness {
    pub has_ai: bool,
    pub idle: bool,
    pub condition_object: Option<u32>,
}

enum SequentialAfterAction {
    Yield,
    Continue,
    RemoveChain,
}

trait SequentialDriver {
    type Actors;

    fn observe_actors(
        &mut self,
        target: SequentialTarget,
    ) -> Option<(Self::Actors, SequentialReadiness)>;

    fn execute_action(
        &mut self,
        target: SequentialTarget,
        condition_object: Option<u32>,
        action: &ScriptAction,
    ) -> GameLogicResult<ScriptActionResult>;

    fn observe_after_action(
        &mut self,
        target: SequentialTarget,
        actors: &Self::Actors,
    ) -> SequentialAfterAction;
}

/// Compatibility queries for actors resolved through a standalone world's registry
/// or its host projection. The receipt keeps exact actor identity across actions.
pub trait StandaloneSequentialActors {
    fn object_exists(&self) -> bool;
    fn team_exists(&self) -> bool;
    fn object_status(&self) -> Option<ScriptObjectStatus>;
    fn projected_object_status(&self) -> Option<ScriptObjectStatus>;
    fn team_status(&self) -> Option<ScriptTeamStatus>;
    fn team_idle_after_action(&self) -> bool;
    fn current_skirmish_player(&self) -> Option<String>;
}

/// The interpreter queries the receiving world first and requests old handles
/// only for actor lookups that explicitly report themselves unavailable.
pub trait SequentialProgramDriver: ScriptProgramDriver {
    type StandaloneActors: std::ops::Deref<Target: StandaloneSequentialActors>;

    fn resolve_standalone_sequence_actors(
        &self,
        object: Option<u32>,
        team: Option<u32>,
    ) -> Option<Self::StandaloneActors>;
}

struct SequentialProgram<'a, D> {
    interpreter: &'a ScriptInterpreter,
    frame: u32,
    driver: &'a mut D,
}

struct SequentialActors<A> {
    standalone: Option<A>,
    object_has_ai: bool,
    team_has_group: bool,
    projected_object_was_dead: bool,
}

impl<D: SequentialProgramDriver> SequentialDriver for SequentialProgram<'_, D> {
    type Actors = SequentialActors<D::StandaloneActors>;

    fn observe_actors(
        &mut self,
        target: SequentialTarget,
    ) -> Option<(Self::Actors, SequentialReadiness)> {
        let world = self.driver.receiving_world();
        let object = if target.object_id == INVALID_ID {
            ScriptOwnerQuery::Missing
        } else {
            world.object_status(target.object_id)
        };
        let team = team_status(world, target);
        let standalone_object =
            (object == ScriptOwnerQuery::Unavailable).then_some(target.object_id);
        let standalone_team = target
            .team_id
            .filter(|_| team == ScriptOwnerQuery::Unavailable);
        let standalone = if standalone_object.is_some() || standalone_team.is_some() {
            self.driver
                .resolve_standalone_sequence_actors(standalone_object, standalone_team)
        } else {
            None
        };

        let registered_object = matches!(object, ScriptOwnerQuery::Present(_))
            || standalone
                .as_deref()
                .is_some_and(|actors| actors.object_exists());
        let projected_object = standalone
            .as_deref()
            .and_then(|actors| actors.projected_object_status());
        let live_team = matches!(team, ScriptOwnerQuery::Present(_))
            || standalone
                .as_deref()
                .is_some_and(|actors| actors.team_exists());
        if !registered_object && projected_object.is_none() && !live_team {
            return None;
        }

        // ScriptEngine.cpp:7888–7909 selects the controller before inspecting AI.
        let player = match self
            .driver
            .receiving_world()
            .sequential_current_player(target.object_id, target.team_id)
        {
            ScriptOwnerQuery::Present(player) => player,
            ScriptOwnerQuery::Missing => None,
            ScriptOwnerQuery::Unavailable => standalone
                .as_deref()
                .and_then(|actors| actors.current_skirmish_player()),
        };
        self.interpreter.set_current_player(player);

        let object_status = match object {
            ScriptOwnerQuery::Present(status) => Some(status),
            _ => standalone
                .as_deref()
                .and_then(|actors| actors.object_status())
                .or(projected_object),
        };
        let team_status = match team {
            ScriptOwnerQuery::Present(status) => Some(status),
            _ => standalone.as_deref().and_then(|actors| actors.team_status()),
        };
        let object_has_ai = object_status.is_some_and(|status| status.has_ai);
        let team_has_group = team_status.is_some_and(|status| status.has_group);
        Some((
            SequentialActors {
                standalone,
                object_has_ai,
                team_has_group,
                projected_object_was_dead: projected_object
                    .is_some_and(|status| status.effectively_dead),
            },
            SequentialReadiness {
                has_ai: object_has_ai || team_has_group,
                idle: object_status.is_some_and(|status| status.has_ai && status.idle)
                    || team_status.is_some_and(|status| status.has_group && status.idle),
                condition_object: registered_object.then_some(target.object_id),
            },
        ))
    }

    fn execute_action(
        &mut self,
        target: SequentialTarget,
        condition_object: Option<u32>,
        action: &ScriptAction,
    ) -> GameLogicResult<ScriptActionResult> {
        self.interpreter
            .set_condition_target(target.team_id, condition_object);
        program_execution::dispatch_action(self.interpreter, action, self.frame, self.driver)
    }

    fn observe_after_action(
        &mut self,
        target: SequentialTarget,
        actors: &Self::Actors,
    ) -> SequentialAfterAction {
        // ScriptEngine.cpp:7980–8012 observes AI again after synchronous effects.
        let world = self.driver.receiving_world();
        let object = world.object_status(target.object_id);
        let team = team_status(world, target);
        let standalone = actors.standalone.as_deref();
        let object_idle = match object {
            ScriptOwnerQuery::Present(status) => status.has_ai && status.idle,
            ScriptOwnerQuery::Missing => true,
            ScriptOwnerQuery::Unavailable => standalone
                .and_then(|actors| actors.object_status())
                .is_some_and(|status| status.idle),
        };
        let team_idle = match team {
            ScriptOwnerQuery::Present(status) => status.has_group && status.idle,
            ScriptOwnerQuery::Missing => true,
            ScriptOwnerQuery::Unavailable => {
                standalone.is_some_and(|actors| actors.team_idle_after_action())
            }
        };
        if actors.projected_object_was_dead {
            return SequentialAfterAction::RemoveChain;
        }
        if !(actors.object_has_ai && object_idle || actors.team_has_group && team_idle) {
            return SequentialAfterAction::Yield;
        }
        let object_dead = match object {
            ScriptOwnerQuery::Present(status) => status.effectively_dead,
            ScriptOwnerQuery::Missing => actors.object_has_ai,
            ScriptOwnerQuery::Unavailable => standalone
                .and_then(|actors| actors.object_status())
                .is_some_and(|status| status.effectively_dead),
        };
        let team_dead = match team {
            ScriptOwnerQuery::Present(status) => status.dead,
            ScriptOwnerQuery::Missing => actors.team_has_group,
            ScriptOwnerQuery::Unavailable => standalone
                .and_then(|actors| actors.team_status())
                .is_some_and(|status| status.dead),
        };
        if object_dead || team_dead {
            SequentialAfterAction::RemoveChain
        } else {
            SequentialAfterAction::Continue
        }
    }
}

fn team_status(
    world: &dyn ScriptExecutionDriver,
    target: SequentialTarget,
) -> ScriptOwnerQuery<ScriptTeamStatus> {
    target
        .team_id
        .map_or(ScriptOwnerQuery::Missing, |id| world.team_status(id))
}

pub struct SequentialScripts {
    heads: RefCell<Vec<SequentialScript>>,
    next_token: Cell<NonZeroU64>,
}

impl Default for SequentialScripts {
    fn default() -> Self {
        Self {
            heads: RefCell::default(),
            next_token: Cell::new(NonZeroU64::MIN),
        }
    }
}

impl SequentialScripts {
    pub fn len(&self) -> usize {
        self.heads.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.heads.borrow().is_empty()
    }

    pub fn clear(&self) {
        self.heads.borrow_mut().clear();
    }

    pub fn append(&self, mut script: SequentialScript) {
        script.current_instruction = -1;
        script.next_script_in_sequence = None;
        script.token = Some(self.allocate_token());
        let mut heads = self.heads.borrow_mut();
        if let Some(head) = heads.iter_mut().find(|head| {
            (script.object_id != INVALID_ID && head.object_id == script.object_id)
                || (script.team_to_exec_on.is_some()
                    && head.team_to_exec_on == script.team_to_exec_on)
        }) {
            let mut tail = &mut head.next_script_in_sequence;
            while let Some(next) = tail {
                tail = &mut next.next_script_in_sequence;
            }
            *tail = Some(Box::new(script));
        } else {
            heads.push(script);
        }
    }

    pub fn has_object(&self, id: u32) -> bool {
        self.heads.borrow().iter().any(|head| head.object_id == id)
    }

    pub fn has_team(&self, id: u32) -> bool {
        self.heads
            .borrow()
            .iter()
            .any(|head| head.team_to_exec_on == Some(id))
    }

    pub fn remove_object(&self, id: u32) {
        self.heads.borrow_mut().retain(|head| head.object_id != id);
    }

    pub fn remove_team(&self, id: u32) {
        self.heads
            .borrow_mut()
            .retain(|head| head.team_to_exec_on != Some(id));
    }

    pub fn wait_for_object(&self, id: u32, frames: i32) {
        if let Some(head) = self
            .heads
            .borrow_mut()
            .iter_mut()
            .find(|head| head.object_id == id)
        {
            head.frames_to_wait = frames;
        }
    }

    pub fn wait_for_team(&self, id: u32, frames: i32) {
        if let Some(head) = self
            .heads
            .borrow_mut()
            .iter_mut()
            .find(|head| head.team_to_exec_on == Some(id))
        {
            head.frames_to_wait = frames;
        }
    }

    pub fn snapshot_heads(&self) -> Vec<SequentialScriptSnapshot> {
        self.heads
            .borrow()
            .iter()
            .map(|head| SequentialScriptSnapshot {
                team_id: head.team_to_exec_on.unwrap_or(INVALID_ID),
                object_id: head.object_id,
                script_name: head
                    .script_to_execute_sequentially
                    .as_ref()
                    .map(|script| script.script_name.clone())
                    .unwrap_or_default(),
                current_instruction: head.current_instruction,
                times_to_loop: head.times_to_loop,
                frames_to_wait: head.frames_to_wait,
                dont_advance_instruction: head.dont_advance_instruction,
            })
            .collect()
    }

    pub fn restore_heads(&self, heads: impl IntoIterator<Item = SequentialScript>) {
        let heads = heads
            .into_iter()
            .map(|mut head| {
                head.token = Some(self.allocate_token());
                head
            })
            .collect();
        self.heads.replace(heads);
    }

    /// Xfer saves the legacy head list through its existing mutable scalar API.
    pub fn legacy_heads_mut(&mut self) -> &mut [SequentialScript] {
        self.heads.get_mut()
    }

    fn allocate_token(&self) -> NonZeroU64 {
        let token = self.next_token.get();
        let next = NonZeroU64::new(token.get().wrapping_add(1)).unwrap_or(NonZeroU64::MIN);
        self.next_token.set(next);
        token
    }

    fn index_of(&self, token: NonZeroU64) -> Option<usize> {
        self.heads
            .borrow()
            .iter()
            .position(|head| head.token == Some(token))
    }

    fn head_meta_at(&self, index: usize) -> Option<(NonZeroU64, SequentialTarget, bool, i32, i32)> {
        let mut heads = self.heads.borrow_mut();
        let head = heads.get_mut(index)?;
        let token = *head.token.get_or_insert_with(|| self.allocate_token());
        Some((
            token,
            SequentialTarget {
                object_id: head.object_id,
                team_id: head.team_to_exec_on,
            },
            head.script_to_execute_sequentially.is_some(),
            head.frames_to_wait,
            head.times_to_loop,
        ))
    }

    fn head_script_name(&self, token: NonZeroU64) -> Option<String> {
        let heads = self.heads.borrow();
        heads
            .iter()
            .find(|head| head.token == Some(token))
            .and_then(|head| head.script_to_execute_sequentially.as_ref())
            .map(|script| script.script_name.clone())
    }

    fn with_head_mut<R>(
        &self,
        token: NonZeroU64,
        operation: impl FnOnce(&mut SequentialScript) -> R,
    ) -> Option<R> {
        let mut heads = self.heads.borrow_mut();
        heads
            .iter_mut()
            .find(|head| head.token == Some(token))
            .map(operation)
    }

    fn cleanup(&self, token: NonZeroU64, remove_chain: bool) -> bool {
        let Some(index) = self.index_of(token) else {
            return false;
        };
        let mut heads = self.heads.borrow_mut();
        if !remove_chain && let Some(next) = heads[index].next_script_in_sequence.take() {
            heads[index] = *next;
        } else {
            heads.remove(index);
        }
        true
    }

    pub(super) fn advance(
        &self,
        interpreter: &ScriptInterpreter,
        frame: u32,
        driver: &mut impl SequentialProgramDriver,
    ) -> GameLogicResult<()> {
        self.tick(&mut SequentialProgram {
            interpreter,
            frame,
            driver,
        })
    }

    /// C++ advances a stopped iterator on the current head again in the same
    /// frame if the actor is still idle. Every callback gets released borrows.
    fn tick(&self, driver: &mut impl SequentialDriver) -> GameLogicResult<()> {
        let mut index = 0;
        let mut last_index = None;
        let mut spin_count = 0;
        while let Some((token, target, has_script, frames_to_wait, times_to_loop)) =
            self.head_meta_at(index)
        {
            spin_count = if last_index == Some(index) {
                spin_count + 1
            } else {
                0
            };
            last_index = Some(index);
            if spin_count > MAX_SPIN_COUNT {
                if let Some(script_name) = self.head_script_name(token) {
                    log::warn!(
                        "Sequential script '{}' appears to be in an infinite loop",
                        script_name
                    );
                }
                index += 1;
                continue;
            }
            let actors = if has_script {
                driver.observe_actors(target)
            } else {
                None
            };
            let Some((actors, readiness)) = actors else {
                if !self.cleanup(token, false) {
                    index += 1;
                }
                continue;
            };
            if !readiness.has_ai {
                index += 1;
                continue;
            }
            if !(frames_to_wait == 0 || (readiness.idle && frames_to_wait < 1)) {
                if frames_to_wait > 0 {
                    self.with_head_mut(token, |head| {
                        if head.frames_to_wait > 0 {
                            head.frames_to_wait -= 1;
                        }
                    });
                }
                index += 1;
                continue;
            }
            let Some(action) = self.with_head_mut(token, |head| {
                let action = head.advance();
                if action.is_some() {
                    head.frames_to_wait = -1;
                }
                action
            }) else {
                continue;
            };
            let Some(action) = action else {
                if times_to_loop != 0 {
                    if let Some(mut sequence) = self.with_head_mut(token, |head| head.clone()) {
                        if sequence.times_to_loop != -1 {
                            sequence.times_to_loop -= 1;
                        }
                        sequence.frames_to_wait = -1;
                        self.append(sequence);
                    }
                }
                self.cleanup(token, false);
                continue;
            };

            let result = driver.execute_action(target, readiness.condition_object, &action)?;
            let Some(current_index) = self.index_of(token) else {
                log::debug!(
                    "Sequential script node {token} was removed during immediate action dispatch"
                );
                continue;
            };
            index = current_index;
            match result {
                ScriptActionResult::Success => {}
                ScriptActionResult::Pending(frames) => {
                    let repeat = repeats_instruction(action.action_type);
                    let wait = pending_wait_frames(frames, repeat);
                    self.with_head_mut(token, |head| {
                        head.dont_advance_instruction = repeat;
                        head.frames_to_wait = wait;
                    });
                }
                ScriptActionResult::Failed(message) => {
                    return Err(GameLogicError::Configuration(format!(
                        "Sequential script action failed: {message}"
                    )));
                }
            }
            if self.heads.borrow()[index].dont_advance_instruction {
                index += 1;
                continue;
            }
            match driver.observe_after_action(target, &actors) {
                SequentialAfterAction::Yield => index += 1,
                SequentialAfterAction::Continue => {}
                SequentialAfterAction::RemoveChain => {
                    self.cleanup(token, true);
                }
            }
        }
        Ok(())
    }
}

pub fn repeats_instruction(action: ScriptActionType) -> bool {
    matches!(
        action,
        ScriptActionType::SkirmishWaitForCommandbuttonAvailableAll
            | ScriptActionType::SkirmishWaitForCommandbuttonAvailablePartial
            | ScriptActionType::TeamWaitForNotContainedAll
            | ScriptActionType::TeamWaitForNotContainedPartial
    )
}

pub fn is_sequential_only_action(action: ScriptActionType) -> bool {
    repeats_instruction(action)
        || matches!(
            action,
            ScriptActionType::TeamGuardForFramecount
                | ScriptActionType::TeamIdleForFramecount
                | ScriptActionType::TeamSpinForFramecount
                | ScriptActionType::UnitGuardForFramecount
                | ScriptActionType::UnitIdleForFramecount
        )
}

pub fn pending_wait_frames(pending_frames: f32, repeat: bool) -> i32 {
    if repeat {
        // C++ ScriptEngine.cpp:7918, 7951, 8023-8031: wait-for-condition
        // instructions keep frames_to_wait = -1 so re-evaluation stays gated on
        // actor idle instead of polling every frame via frames_to_wait == 0.
        -1
    } else {
        pending_frames.max(0.0).ceil() as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ReplaceDuringAction<'a> {
        queue: &'a SequentialScripts,
        actions: usize,
    }

    impl SequentialDriver for ReplaceDuringAction<'_> {
        type Actors = ();

        fn observe_actors(
            &mut self,
            target: SequentialTarget,
        ) -> Option<((), SequentialReadiness)> {
            Some((
                (),
                SequentialReadiness {
                    has_ai: self.actions == 0,
                    idle: true,
                    condition_object: Some(target.object_id),
                },
            ))
        }

        fn execute_action(
            &mut self,
            _target: SequentialTarget,
            _condition_object: Option<u32>,
            _action: &ScriptAction,
        ) -> GameLogicResult<ScriptActionResult> {
            self.actions += 1;
            let mut replacement = sequence("Replacement");
            replacement.frames_to_wait = 7;
            self.queue.restore_heads([replacement]);
            Ok(ScriptActionResult::Pending(1.0))
        }

        fn observe_after_action(&mut self, _: SequentialTarget, _: &()) -> SequentialAfterAction {
            panic!("a removed node has no post-action observation");
        }
    }

    fn sequence(name: &str) -> SequentialScript {
        let mut program = Script::new();
        program.script_name = name.into();
        program.action = Some(Box::new(ScriptAction::new(ScriptActionType::SetFlag)));
        SequentialScript {
            object_id: 17,
            script_to_execute_sequentially: Some(Box::new(program)),
            ..SequentialScript::new()
        }
    }

    #[test]
    fn reentrant_restore_does_not_apply_the_removed_heads_pending_result() {
        let queue = SequentialScripts::default();
        queue.append(sequence("Original"));
        let mut driver = ReplaceDuringAction {
            queue: &queue,
            actions: 0,
        };
        queue.tick(&mut driver).unwrap();
        assert_eq!(driver.actions, 1);
        let heads = queue.snapshot_heads();
        assert_eq!(heads[0].script_name, "Replacement");
        assert_eq!(heads[0].current_instruction, -1);
        assert_eq!(heads[0].frames_to_wait, 7);
    }
}
