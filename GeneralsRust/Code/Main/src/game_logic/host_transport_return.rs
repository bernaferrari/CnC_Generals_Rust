//! AIStates.cpp:683,3429–3480,3698–3749: move/evacuate → return/delete.
use crate::game_logic::{AIState, GameLogic, ObjectId};
use generals_sim::object::ai::TransportReturnState;
use glam::Vec3;

impl GameLogic {
    /// CPP clear/setGoal/setState ignore external replacement while locked;
    /// the intervening ordinary command bookkeeping still takes effect.
    pub(crate) fn apply_locked_transport_command(&mut self, id: ObjectId) -> bool {
        let Some(object) = self.host_object_mut(id) else {
            return false;
        };
        if object.transport_movement().state.is_none() {
            return false;
        }
        object.motion.blocking.num_frames_blocked = 0;
        object.motion.blocking.is_blocked = false;
        object.motion.blocking.is_blocked_and_stuck = false;
        true
    }

    /// The shared AI temporary-move entry suspends, rather than exits, its parent.
    pub(crate) fn suspend_transport_for_temporary_move(&mut self, id: ObjectId) -> bool {
        let Some(object) = self.host_object_mut(id) else {
            return false;
        };
        let Some(state) = object.transport_movement().state else {
            return false;
        };
        let suspended = state.suspend(object.motion.navigation.requested_destination);
        object.unit_ai_runtime.update_transport_movement(|movement| {
            movement.state = Some(suspended);
        });
        true
    }

    fn resume_transport_after_temporary_move(&mut self, id: ObjectId) {
        let Some((parent, parent_goal)) = self.host_object(id).and_then(|object| {
            if object.has_temporary_ai_move() {
                return None;
            }
            object.transport_movement().state?.resume()
        }) else {
            return;
        };
        if let Some(object) = self.host_object_mut(id) {
            object.unit_ai_runtime.update_transport_movement(|movement| {
                movement.state = Some(parent);
            });
        }
        // AIInternalMoveTo::onExit ends the temporary route. The resumed
        // parent sees a null path and recomputes its own saved goal.
        self.assign_unit_path(id, parent_goal, &[]);
    }

    /// Executed before this object's locomotor loan, after real path delivery.
    pub(crate) fn prepare_transport_return_path(&mut self, id: ObjectId) {
        let Some(TransportReturnState::MoveAndDelete {
            origin,
            append_goal,
        }) = self
            .host_object(id)
            .and_then(|object| object.transport_movement().state)
        else {
            return;
        };
        let ready = self.host_object(id).is_some_and(|object| {
            object.is_alive() && !object.motion.navigation.waiting_for_path && !object.movement.path.is_empty()
        });
        if let Some(object) = self.host_object_mut(id) {
            object.motion.navigation.allow_invalid_position = true;
        }
        if !append_goal || !ready {
            return;
        }
        let height = self.terrain_height_at(origin).unwrap_or_else(|| {
            self.host_object(id)
                .map_or(origin.y, |object| object.motion.surface.ground_height)
        });
        let goal = Vec3::new(origin.x, height, origin.z);
        if let Some(object) = self.host_object_mut(id) {
            // C++ appendNode is unconditional, including an identical final node.
            object.movement.path.push(goal);
            if object.movement.path_cursor.current().is_none() {
                object.movement.path_cursor.advance(&object.movement.path);
            }
            object.refresh_follow_path_extra_distance();
            object.unit_ai_runtime.update_transport_movement(|movement| {
                movement.state = Some(TransportReturnState::MoveAndDelete {
                    origin,
                    append_goal: false,
                });
            });
        }
        self.resolve_installed_path_layers(id);
    }

    /// Bounded owned continuation after this object's real motion/arrival phase.
    #[cfg(test)]
    pub(crate) fn finish_transport_return_phase(&mut self, id: ObjectId) -> generals_sim::GameLogicResult<()> {
        self.finish_transport_return_phase_with_effects(id, &mut Default::default())
    }

    pub(crate) fn finish_transport_return_phase_with_effects(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.host_object(id).is_some_and(|object| {
            matches!(
                object.transport_movement().state,
                Some(TransportReturnState::TemporaryMove { .. })
            )
        }) {
            let continuing = self.host_object(id).is_some_and(|object| {
                object
                    .unit_ai_runtime
                    .temporary_move()
                    .is_some_and(|temporary| {
                        let arrived = !object.motion.navigation.waiting_for_path
                            && object.movement.path.is_empty()
                            && object.movement.target_position.is_none();
                        !arrived && !(temporary.deadline < self.timing.frame)
                    })
            });
            if continuing {
                return Ok(());
            }
            if let Some((object, audio_events)) = self.host_object_and_audio_events_mut(id) {
                object.end_temporary_move_overlay(&mut crate::game_logic::ObjectAudio::queue(
                    audio_events,
                ));
            }
            self.resume_transport_after_temporary_move(id);
        }
        let Some((state, alive, terminal)) = self.host_object(id).and_then(|object| {
            object.transport_movement().state.map(|state| {
                (
                    state,
                    object.is_alive(),
                    !object.motion.navigation.waiting_for_path
                        && object.motion.navigation.queue_for_path_frame == 0
                        && object.movement.path.is_empty()
                        && !object.status.moving,
                )
            })
        }) else {
            return Ok(());
        };
        if !alive {
            if let Some(object) = self.host_object_mut(id) {
                object.unit_ai_runtime.update_transport_movement(|movement| {
                    movement.state = None;
                });
            }
            return Ok(());
        }
        if !terminal {
            return Ok(());
        }
        match state {
            TransportReturnState::TemporaryMove { .. } => return Ok(()),
            TransportReturnState::MoveAndEvacuate { origin } => {
                // CPP orders riders to exit, activates the team and returns
                // immediately; delayed rider exits do not hold the hull here.
                self.evacuate_container_now_with_effects(id, false, effects)?;
                self.activate_leftover_team_for_host_object_with_effects(id, effects);
                self.begin_transport_return(id, origin);
            }
            TransportReturnState::MoveAndDelete { .. } => {
                if let Some(object) = self.host_object_mut(id) {
                    object.unit_ai_runtime.update_transport_movement(|movement| {
                        movement.state = None;
                        movement.pending_exit = false;
                    });
                }
                // Actual GameLogic destruction at the completed state callback,
                // never a fabricated health/death flag or end-frame substitute.
                self.destroy_object_with_effects(id, effects)?;
            }
        }
        Ok(())
    }

    fn begin_transport_return(&mut self, id: ObjectId, origin: Vec3) {
        self.note_move_to_request_path(id);
        if let Some(object) = self.host_object_mut(id) {
            object.set_adjust_destinations(false);
            object.motion.navigation.is_final_goal = false;
            object.motion.navigation.allow_invalid_position = true;
            object.unit_ai_runtime.update_transport_movement(|movement| {
                movement.pending_exit = false;
                movement.state = Some(TransportReturnState::MoveAndDelete {
                    origin,
                    append_goal: true,
                });
            });
        }
        if self.assign_unit_path(id, origin, &[]) {
            let frame = self.timing.frame;
            if let Some((object, audio_events)) = self.host_object_and_audio_events_mut(id) {
                object.set_ai_state(
                    AIState::Moving,
                    frame,
                    &mut crate::game_logic::ObjectAudio::queue(audio_events),
                );
            }
        } else {
            // AIInternalMoveTo::onEnter failure follows the state's failure
            // transition; it never executes MoveAndDelete::update's destroy.
            if let Some((object, audio_events)) = self.host_object_and_audio_events_mut(id) {
                object.unit_ai_runtime.update_transport_movement(|movement| {
                    movement.state = None;
                });
                object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(audio_events));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::Team;

    fn carrier() -> (GameLogic, ObjectId) {
        let mut logic = GameLogic::new();
        // A moving transport runs its authored AI module (TransportAIUpdate
        // derives AIUpdateInterface), so its machine snapshots by source.
        // C++ loads Object and Locomotor INI before NewGame; a transport that
        // is to move authors a Locomotor, and its passenger is content too.
        crate::fixture_content::admit_fixture_objects(
            &mut logic,
            &[
                crate::fixture_content::FixtureObject::new("ReturnCarrier")
                    .kind_of("VEHICLE")
                    .health(200.0)
                    .walker(),
                crate::fixture_content::FixtureObject::new("ReturnRider")
                    .kind_of("INFANTRY")
                    .health(100.0)
                    .walker(),
            ],
        );
        let mut template = logic.definitions.templates["ReturnCarrier"].clone();
        template.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Transport;
        template.transport.contain_module.slots = Some(3);
        logic.definitions.templates.insert("ReturnCarrier".into(), template);
        let id = logic
            .create_object("ReturnCarrier", Team::USA, Vec3::new(10.0, 0.0, 20.0))
            .unwrap();
        (logic, id)
    }

    #[test]
    fn admitted_return_appends_real_goal_once_and_deletes_without_damage() {
        let (mut logic, id) = carrier();
        let (peer, peer_id) = carrier();
        assert_eq!(id, peer_id);
        let origin = logic.host_object(id).unwrap().get_position();
        {
            let object = logic.host_object_mut(id).unwrap();
            object.unit_ai_runtime.update_transport_movement(|movement| {
                movement.state = Some(TransportReturnState::MoveAndDelete {
                    origin,
                    append_goal: true,
                });
            });
            object.movement.set_path_coords(vec![origin, origin + Vec3::X]);
            object.status.moving = true;
        }
        logic.prepare_transport_return_path(id);
        assert_eq!(logic.host_object(id).unwrap().movement.path.len(), 3);
        logic.prepare_transport_return_path(id);
        assert_eq!(logic.host_object(id).unwrap().movement.path.len(), 3);
        assert!(logic.host_object(id).unwrap().motion.navigation.allow_invalid_position);
        {
            let (object, output) = logic.host_object_and_audio_events_mut(id).unwrap();
            object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(output));
        }
        logic.finish_transport_return_phase(id).unwrap();
        let owner = logic.host_object(id).unwrap();
        assert!(owner.status.destroyed);
        assert_eq!(owner.active_body_ledger.health.current, 200.0);
        assert!(!peer.host_object(peer_id).unwrap().status.destroyed);
        logic.process_destroy_list();
        assert!(logic.host_object(id).is_none());
        assert!(peer.host_object(peer_id).is_some());
    }

    #[test]
    fn actual_evac_exit_command_moves_out_returns_and_removes_only_after_arrival() {
        use crate::command_executor::CommandExecutor;
        use crate::command_system::CommandResult;
        let (mut logic, id) = carrier();
        let rider = logic
            .create_object("ReturnRider", Team::USA, Vec3::new(11.0, 0.0, 20.0))
            .unwrap();
        assert!(logic.host_object_mut(id).unwrap().add_occupant(rider));
        logic.set_fixture_object_contained_by(rider, Some(id));
        let origin = logic.host_object(id).unwrap().get_position();
        let destination = origin + Vec3::new(40.0, 0.0, 0.0);
        assert!(matches!(CommandExecutor::new(&mut logic, 0).execute_move_to_and_evacuate(
                &[id],
                destination,
                true
            ), Ok(CommandResult::Success)));
        let mut saw_return = false;
        for _ in 0..3000 {
            // Pathfinder::processPathfindQueue runs each AI frame.
            logic.process_pathfind_queue().unwrap();
            logic.update_movement_for_test(&[id, rider], 1.0 / 30.0);
            // Movement orders AI_EXIT. The rider owns the door check and
            // removal in the support-state phase, even on the return leg.
            logic.update_support_states_for_test(&[rider], 1.0 / 30.0);
            let object = logic.host_object(id).unwrap();
            if matches!(
                object.transport_movement().state,
                Some(TransportReturnState::MoveAndDelete { .. })
            ) {
                saw_return = true;
                assert_eq!(object.active_body_ledger.health.current, 200.0);
                assert!(!object.status.destroyed);
                assert!(logic.host_object(rider).unwrap().transit.contained_by.is_none());
            }
            if object.status.destroyed {
                assert!(
                    saw_return,
                    "the return locomotor phase must execute before deletion"
                );
                assert_eq!(object.active_body_ledger.health.current, 200.0);
                break;
            }
        }
        assert!(
            logic.host_object(id).unwrap().status.destroyed,
            "actual return path must reach direct deletion"
        );
        logic.process_destroy_list();
        assert!(logic.host_object(id).is_none());
        assert!(logic.host_object(rider).is_some());
    }

    #[test]
    fn ai_temporary_move_retains_locked_goal_and_resumes_parent_after_strict_deadline() {
        let (mut logic, id) = carrier();
        let origin = logic.host_object(id).unwrap().get_position();
        let goal = origin + Vec3::new(40.0, 0.0, 0.0);
        assert!(logic.unit_command_set_pending_evacuate(id, true, true, true));
        assert!(logic.assign_unit_path(id, goal, &[]));
        let frame = logic.timing.frame;
        {
            let (owner, output) = logic.host_object_and_audio_events_mut(id).unwrap();
            owner.set_ai_state(
                AIState::Moving,
                frame,
                &mut crate::game_logic::ObjectAudio::queue(output),
            );
            owner.orders.last_command_source =
                crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
        }
        assert!(logic.private_move_to_position(id, Vec3::new(900.0, 0.0, 900.0)));
        let owner = logic.host_object(id).unwrap();
        assert_eq!(owner.temporary_ai_move_remaining(logic.timing.frame), 601);
        let suspended = owner.transport_movement().state.unwrap();
        assert_eq!(
            serde_json::from_slice::<TransportReturnState>(
                &serde_json::to_vec(&suspended).unwrap()
            )
            .unwrap(),
            suspended
        );
        assert!(
            matches!(owner.transport_movement().state, Some(TransportReturnState::TemporaryMove { origin: saved, returning: false, .. }) if saved == origin)
        );
        assert_ne!(
            owner.movement.path.last().copied(),
            Some(Vec3::new(900.0, 0.0, 900.0))
        );
        logic.finish_transport_return_phase(id).unwrap();
        assert!(!logic.host_object(id).unwrap().status.destroyed);
        for _ in 0..600 {
            let (object, output) = logic.host_object_and_audio_events_mut(id).unwrap();
            object.tick_temporary_move_overlay(0, &mut crate::game_logic::ObjectAudio::queue(output));
        }
        // Repeated observations in one logic frame never consume the saved deadline.
        assert_eq!(
            logic
                .host_object(id)
                .unwrap()
                .temporary_ai_move_remaining(logic.timing.frame),
            601
        );
        logic.timing.frame = 600;
        logic.finish_transport_return_phase(id).unwrap();
        assert!(matches!(
            logic.host_object(id).unwrap().transport_movement().state,
            Some(TransportReturnState::TemporaryMove { .. })
        ));
        logic.timing.frame = 900; // A receiving-world jump crosses the absolute deadline.
        logic.finish_transport_return_phase(id).unwrap();
        let owner = logic.host_object(id).unwrap();
        assert_eq!(
            owner.transport_movement().state,
            Some(TransportReturnState::MoveAndEvacuate { origin })
        );
        assert!(
            !owner.movement.path.is_empty(),
            "resumed parent performs its real null-path recompute"
        );
        assert!(!owner.status.destroyed);
    }

    #[test]
    fn encoded_world_save_restores_return_and_absolute_temporary_continuations() {
        use crate::save_load::snapshot::{SnapshotBuilder, decode_bincode_world_snapshot};
        for temporary in [false, true] {
            let (mut source, id) = carrier();
            let origin = source.host_object(id).unwrap().get_position();
            let goal = origin + Vec3::new(50.0, 0.0, 0.0);
            source.timing.frame = 80;
            assert!(source.unit_command_set_pending_evacuate(id, true, true, true));
            assert!(source.assign_unit_path(id, goal, &[]));
            let frame = source.timing.frame;
            {
                let (object, output) = source.host_object_and_audio_events_mut(id).unwrap();
                object.set_ai_state(
                    AIState::Moving,
                    frame,
                    &mut crate::game_logic::ObjectAudio::queue(output),
                );
            }
            if temporary {
                source.host_object_mut(id).unwrap().orders.last_command_source =
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
                assert!(source.private_move_to_position(id, Vec3::splat(999.0)));
            } else {
                source.host_object_mut(id).unwrap().unit_ai_runtime.update_transport_movement(|movement| {
                    movement.state = Some(TransportReturnState::MoveAndDelete {
                            origin,
                            append_goal: true,
                        });
                });
            }
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            let encoded = generals_save::codec::encode(&snapshot).unwrap();
            let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
            let (mut receiving, receiving_id) = carrier();
            let (peer, peer_id) = carrier();
            assert_eq!(id, receiving_id);
            assert_eq!(id, peer_id);
            builder
                .restore_from_snapshot(&decoded, &mut receiving)
                .unwrap();
            assert_eq!(
                receiving.host_object(id).unwrap().transport_movement().state,
                source.host_object(id).unwrap().transport_movement().state
            );
            assert_eq!(
                receiving
                    .host_object(id)
                    .unwrap()
                    .temporary_ai_move_remaining(receiving.timing.frame),
                source
                    .host_object(id)
                    .unwrap()
                    .temporary_ai_move_remaining(source.timing.frame)
            );
            assert!(receiving.host_object(id).unwrap().transport_movement().pending_evacuate);
            if temporary {
                receiving.timing.frame = 680;
                receiving.finish_transport_return_phase(id).unwrap();
                assert!(matches!(
                    receiving.host_object(id).unwrap().transport_movement().state,
                    Some(TransportReturnState::TemporaryMove { .. })
                ));
                receiving.timing.frame = 681;
                receiving.finish_transport_return_phase(id).unwrap();
                assert!(matches!(
                    receiving.host_object(id).unwrap().transport_movement().state,
                    Some(TransportReturnState::MoveAndEvacuate { .. })
                ));
                assert!(!receiving.host_object(id).unwrap().movement.path.is_empty());
            } else {
                receiving.prepare_transport_return_path(id);
                assert!(matches!(
                    receiving.host_object(id).unwrap().transport_movement().state,
                    Some(TransportReturnState::MoveAndDelete {
                        append_goal: false,
                        ..
                    })
                ));
                {
                    let (object, output) = receiving.host_object_and_audio_events_mut(id).unwrap();
                    object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(output));
                }
                receiving.finish_transport_return_phase(id).unwrap();
                assert!(receiving.host_object(id).unwrap().status.destroyed);
                assert_eq!(receiving.host_object(id).unwrap().active_body_ledger.health.current, 200.0);
                receiving.process_destroy_list();
                assert!(receiving.host_object(id).is_none());
            }
            assert!(
                peer.host_object(id)
                    .unwrap()
                    .transport_movement().state
                    .is_none()
            );
            assert!(!peer.host_object(id).unwrap().status.destroyed);
        }
    }

    #[test]
    fn return_continuation_roundtrips_and_preserves_locked_move_effects() {
        let (mut logic, id) = carrier();
        assert!(logic.unit_command_set_pending_evacuate(id, true, true, true));
        let state = logic
            .host_object(id)
            .unwrap()
            .transport_movement().state
            .unwrap();
        let bytes = serde_json::to_vec(&state).unwrap();
        let restored: TransportReturnState = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(state, restored);
        {
            let owner = logic.host_object_mut(id).unwrap();
            owner.motion.blocking.num_frames_blocked = 9;
            owner.motion.blocking.is_blocked = true;
            owner.motion.blocking.is_blocked_and_stuck = true;
        }
        let path = logic.host_object(id).unwrap().movement.path.clone();
        assert!(logic.unit_command_move_to(id, Vec3::new(90.0, 0.0, 90.0)));
        let owner = logic.host_object(id).unwrap();
        assert_eq!(owner.motion.blocking.num_frames_blocked, 0);
        assert!(!owner.motion.blocking.is_blocked);
        assert!(!owner.motion.blocking.is_blocked_and_stuck);
        assert_eq!(
            owner.orders.last_command_source,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER
        );
        assert_eq!(owner.movement.path, path);
        assert!(logic.unit_command_set_pending_evacuate(id, true, true, true));
        assert!(
            crate::command_executor::CommandExecutor::new(&mut logic, 0)
                .execute_move_to_and_evacuate(&[id], Vec3::new(70.0, 0.0, 70.0), true).is_ok_and(|r| r == crate::command_system::CommandResult::Success));
        assert_eq!(logic.host_object(id).unwrap().movement.path, path);
        assert_eq!(
            logic.host_object(id).unwrap().transport_movement().state,
            Some(state)
        );
    }
}
