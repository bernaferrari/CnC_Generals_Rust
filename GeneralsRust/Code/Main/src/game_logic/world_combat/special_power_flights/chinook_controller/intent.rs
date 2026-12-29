//! Intent layer: what the Chinook was ordered to do.
//!
//! C++ `ChinookAIUpdate::update` (ChinookAIUpdate.cpp:1060-1066) replays the
//! stored `m_pendingCommand` once the parent AI is idle, before auto-land and
//! the state-machine advance. `MoveAndEvacuate` is not replayed here: the
//! planning layer reconstitutes it inside `ChinookAi::prepare_observed_update`.

use super::*;
use generals_sim::chinook::{ChinookAiState, ChinookPendingCommand};

/// True when a stored command is replayed by the host (not by the planner).
pub(super) fn host_replays(command: &ChinookPendingCommand) -> bool {
    !matches!(command, ChinookPendingCommand::MoveAndEvacuate { .. })
}

impl GameLogic {
    /// Take the stored command when the owner is an idle contain-capable
    /// Chinook whose flight state machine is idle.
    pub(super) fn take_replayed_chinook_command(
        &mut self,
        id: ObjectId,
    ) -> Option<ChinookPendingCommand> {
        self.objects
            .get_mut(&id)
            .filter(|object| {
                object.thing().template.transport.contain_module.kind
                    != crate::game_logic::ContainModuleKind::None
                    && !object.status.moving
                    && object.movement.path.is_empty()
            })
            .and_then(|object| object.aircraft.chinook_ai.as_mut())
            .filter(|ai| ai.state == ChinookAiState::Idle)
            .and_then(|ai| ai.pending_command.take_if(|command| host_replays(command)))
    }

    /// Issue a replayed command through the ordinary owned command paths.
    pub(super) fn dispatch_replayed_chinook_command(
        &mut self,
        id: ObjectId,
        command: Option<ChinookPendingCommand>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        match command {
            Some(ChinookPendingCommand::Idle) => {
                self.unit_command_ai_idle_owned_with_effects(id, effects)?;
            }
            Some(ChinookPendingCommand::Evacuate) => {
                self.apply_owned_script_evacuate(id, effects)?;
            }
            Some(ChinookPendingCommand::MoveTo([x, z, y])) => {
                self.unit_command_script_move_to(id, Vec3::new(x, y, z));
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::host_replays;
    use generals_sim::chinook::ChinookPendingCommand;

    #[test]
    fn move_and_evacuate_is_left_for_the_planner() {
        assert!(host_replays(&ChinookPendingCommand::Idle));
        assert!(host_replays(&ChinookPendingCommand::Evacuate));
        assert!(host_replays(&ChinookPendingCommand::MoveTo([
            1.0, 2.0, 3.0
        ])));
        assert!(!host_replays(&ChinookPendingCommand::MoveAndEvacuate {
            dest: [1.0, 2.0, 3.0],
            and_exit: true,
        }));
    }

    #[test]
    fn idle_chinook_hands_back_its_stored_move_once() {
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
        let mut logic = GameLogic::new();
        let mut tpl = ThingTemplate::new("IntentLayerChinook");
        tpl.add_kind_of(KindOf::Vehicle).set_health(350.0);
        crate::game_logic::host_combat_chinook::author_combat_chinook_contain(&mut tpl);
        logic.definitions.templates.insert("IntentLayerChinook".into(), tpl);
        let id = logic
            .create_object("IntentLayerChinook", Team::USA, glam::Vec3::ZERO)
            .expect("chinook");
        let stored = ChinookPendingCommand::MoveTo([5.0, 6.0, 0.0]);
        logic
            .host_object_mut(id)
            .unwrap()
            .aircraft.chinook_ai
            .as_mut()
            .expect("chinook ai")
            .pending_command = Some(stored);
        assert_eq!(logic.take_replayed_chinook_command(id), Some(stored));
        assert_eq!(logic.take_replayed_chinook_command(id), None);
    }
}
