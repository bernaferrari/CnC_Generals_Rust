//! AssaultTransportAIUpdate - AI update logic for assault transports.
//!
//! Ported from GameLogic/Object/Update/AIUpdate/AssaultTransportAIUpdate.cpp.

use std::sync::Arc;

use crate::ai::object_registry::get_legacy_object;
use crate::ai::{AiCommandParams, AiCommandType, CommandSourceType};
use crate::common::{Bool, Coord3D, INVALID_ID, ObjectID, Real, UnsignedInt};
use crate::helpers::TheGameLogic;
use crate::modules::{AIUpdateInterface, AIUpdateInterfaceExt, AssaultTransportAIUpdateInterface};
use crate::weapon::NO_MAX_SHOTS_LIMIT;
use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType};

/// Wave 369: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

const MAX_TRANSPORT_SLOTS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AssaultStateType {
    Idle,
    #[allow(dead_code)]
    Assaulting,
}

pub use generals_sim::object::ai_subclass_data::AssaultTransportAIUpdateModuleData;

/// Module wrapper for AssaultTransportAIUpdate to align with module system expectations.
#[derive(Debug)]
pub struct AssaultTransportAIUpdateModule {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
}

impl AssaultTransportAIUpdateModule {
    pub fn new(
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
    ) -> Self {
        Self {
            module_name_key,
            data,
        }
    }
}

impl Module for AssaultTransportAIUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}


/// Assault transport AI runtime logic.
#[derive(Debug, Clone)]
pub struct AssaultTransportAIUpdate {
    data: ModuleDataHandle,
    owner_id: ObjectID,
    member_ids: [ObjectID; MAX_TRANSPORT_SLOTS],
    member_healing: [Bool; MAX_TRANSPORT_SLOTS],
    new_member: [Bool; MAX_TRANSPORT_SLOTS],
    attack_move_goal_pos: Coord3D,
    designated_target: ObjectID,
    state: AssaultStateType,
    frames_remaining: UnsignedInt,
    current_members: usize,
    is_attack_move: Bool,
    is_attack_object: Bool,
    new_occupants_are_new_members: Bool,
}

impl AssaultTransportAIUpdate {
    pub fn new(data: ModuleDataHandle, owner_id: ObjectID) -> Self {
        let mut update = Self {
            data,
            owner_id,
            member_ids: [INVALID_ID; MAX_TRANSPORT_SLOTS],
            member_healing: [false; MAX_TRANSPORT_SLOTS],
            new_member: [false; MAX_TRANSPORT_SLOTS],
            attack_move_goal_pos: Coord3D::new(0.0, 0.0, 0.0),
            designated_target: INVALID_ID,
            state: AssaultStateType::Idle,
            frames_remaining: 0,
            current_members: 0,
            is_attack_move: false,
            is_attack_object: false,
            new_occupants_are_new_members: false,
        };
        update.reset();
        update
    }

    pub fn handle_command(&mut self, command: &AiCommandParams) {
        if command.cmd_source == CommandSourceType::FromAi {
            return;
        }

        match command.cmd {
            AiCommandType::AttackMoveToPosition => {
                self.reset();
                self.attack_move_goal_pos = command.pos;
                self.is_attack_move = true;
            }
            AiCommandType::AttackObject => {
                self.reset();
                self.is_attack_object = true;
            }
            AiCommandType::Idle => {
                self.designated_target = INVALID_ID;
                self.retrieve_members();
                self.reset();
            }
            _ => {
                self.reset();
            }
        }
    }

    pub fn update(
        &mut self,
        ai: &mut dyn AIUpdateInterface,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 369: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let Some(transport) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return Ok(());
        };
        let Ok(transport_guard) = transport.read() else {
            return Ok(());
        };

        if transport_guard.is_effectively_dead() {
            drop(transport_guard);
            self.give_final_orders();
            return Ok(());
        }

        drop(transport_guard);
        self.prune_missing_members();
        self.add_new_members();

        if self.is_attack_pointless() {
            let _ = ai.execute_command(&AiCommandParams::new(
                AiCommandType::Idle,
                CommandSourceType::FromAi,
            ));
            return Ok(());
        }

        let mut fighting_members = 0;
        let mut fighter_centroid_pos = Coord3D::new(0.0, 0.0, 0.0);

        let designated_target =
            TheGameLogic::find_object_by_id(self.designated_target).and_then(|target| {
                let is_dead = {
                    let Ok(guard) = target.read() else {
                        return None;
                    };
                    guard.is_effectively_dead()
                };
                if is_dead { None } else { Some(target) }
            });

        if let Some(_target) = designated_target.as_ref() {
            let legacy_target = get_legacy_object(self.designated_target);
            for i in 0..self.current_members {
                let Some(member) = TheGameLogic::find_object_by_id(self.member_ids[i]) else {
                    continue;
                };
                let Ok(member_guard) = member.read() else {
                    continue;
                };
                let contained = member_guard.get_contained_by().is_some();
                let wounded = self.is_member_wounded(&member_guard);
                let healthy = self.is_member_healthy(&member_guard);

                drop(member_guard);
                let Some(member_ai) = member.read().ok().and_then(|guard| guard.get_ai()) else {
                    continue;
                };

                if contained && healthy && !self.new_member[i] {
                    if let Ok(mut member_guard) = member.write() {
                        member_guard.ai_pending_exit = Some(false);
                        member_guard.ai_pending_exit_source = CommandSourceType::FromAi;
                        member_guard.ai_pending_exit_obj = Some(self.owner_id);
                    }
                }

                if !contained {
                    if wounded {
                        let should_enter = member_ai
                            .lock()
                            .ok()
                            .and_then(|guard| guard.get_current_command())
                            != Some(AiCommandType::Enter);
                        if should_enter {
                            member_ai.ai_enter(self.owner_id, CommandSourceType::FromAi);
                        }
                    } else {
                        if let Ok(member_guard) = member.read() {
                            fighter_centroid_pos += *member_guard.get_position();
                            fighting_members += 1;

                            if let Ok(ai_guard) = member_ai.lock() {
                                if !ai_guard.is_moving() {
                                    if ai_guard.get_goal_object_id() != self.designated_target {
                                        drop(ai_guard);
                                        if let Some(target) = legacy_target.as_ref() {
                                            member_ai.ai_attack_object(
                                                target.read().ok().map(|g| g.get_id()).unwrap_or(0),
                                                NO_MAX_SHOTS_LIMIT,
                                                CommandSourceType::FromAi,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else {
            if self.is_attack_move {
                let should_issue =
                    ai.get_current_command() != Some(AiCommandType::AttackMoveToPosition);
                if should_issue {
                    let _ = ai.execute_command(&{
                        let mut params = AiCommandParams::new(
                            AiCommandType::AttackMoveToPosition,
                            CommandSourceType::FromAi,
                        );
                        params.pos = self.attack_move_goal_pos;
                        params.int_value = NO_MAX_SHOTS_LIMIT;
                        params
                    });
                }
            } else if self.is_attack_object {
                self.retrieve_members();
            }
        }

        let _ = (fighting_members, fighter_centroid_pos);
        let _ = self.frames_remaining;
        Ok(())
    }

    fn reset(&mut self) {
        for slot in 0..MAX_TRANSPORT_SLOTS {
            self.member_ids[slot] = INVALID_ID;
            self.member_healing[slot] = false;
            self.new_member[slot] = false;
        }
        self.current_members = 0;
        self.attack_move_goal_pos = Coord3D::new(0.0, 0.0, 0.0);
        self.designated_target = INVALID_ID;
        self.state = AssaultStateType::Idle;
        self.frames_remaining = 0;
        self.is_attack_move = false;
        self.is_attack_object = false;
        self.new_occupants_are_new_members = false;
    }

    fn prune_missing_members(&mut self) {
        // Wave 369: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        if self.current_members == 0 {
            return;
        }

        let mut i = 0;
        while i < self.current_members {
            let member_id = self.member_ids[i];
            let member = TheGameLogic::find_object_by_id(member_id);
            let member_guard = member.as_ref().and_then(|obj| obj.read().ok());
            let member_ai = member_guard.as_ref().and_then(|guard| guard.get_ai());

            let should_remove = member_guard
                .as_ref()
                .map(|guard| guard.is_effectively_dead())
                .unwrap_or(true)
                || member_ai
                    .as_ref()
                    .map(|ai| ai.get_last_command_source() != CommandSourceType::FromAi)
                    .unwrap_or(true);

            if should_remove {
                if let Some(ai) = member_ai {
                    if let Ok(mut ai_guard) = ai.lock() {
                        ai_guard.set_allow_chase(false);
                    }
                }

                if self.current_members - 1 > i {
                    let last = self.current_members - 1;
                    self.member_ids[i] = self.member_ids[last];
                    self.member_healing[i] = self.member_healing[last];
                    self.new_member[i] = self.new_member[last];
                } else {
                    self.member_ids[i] = INVALID_ID;
                    self.member_healing[i] = false;
                    self.new_member[i] = false;
                }
                self.current_members = self.current_members.saturating_sub(1);
            }
            // C++ AssaultTransportAIUpdate.cpp:140: for (int i = 0; i < m_currentMembers; i++)
            // always increments i even after swapping the last slot into i.
            i += 1;
        }
    }

    fn add_new_members(&mut self) {
        // Wave 369: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let Some(transport) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return;
        };
        let Ok(transport_guard) = transport.read() else {
            return;
        };
        let Some(contain) = transport_guard.get_contain() else {
            return;
        };
        let Ok(contain_guard) = contain.lock() else {
            return;
        };

        let contained = contain_guard.get_contained_objects().into_owned();
        for passenger_id in contained {
            let already_present =
                (0..self.current_members).any(|idx| self.member_ids[idx] == passenger_id);
            if already_present {
                continue;
            }

            if self.current_members >= MAX_TRANSPORT_SLOTS {
                continue;
            }

            self.member_ids[self.current_members] = passenger_id;
            let _ = crate::object::registry::OBJECT_REGISTRY.with_object(
                passenger_id,
                |passenger_guard| {
                    if let Some(ai) = passenger_guard.get_ai() {
                        if let Ok(mut ai_guard) = ai.lock() {
                            ai_guard.set_allow_chase(true);
                        }
                    }
                    if self.is_member_wounded(&passenger_guard) {
                        self.member_healing[self.current_members] = true;
                    }
                },
            );

            if self.new_occupants_are_new_members {
                self.new_member[self.current_members] = true;
            }
            self.current_members += 1;
        }

        self.new_occupants_are_new_members = true;
    }

    fn is_attack_pointless(&self) -> Bool {
        // Wave 369: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        let Some(transport) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return false;
        };
        let Ok(transport_guard) = transport.read() else {
            return false;
        };

        if transport_guard.is_attacking() {
            for i in 0..self.current_members {
                if !self.new_member[i] {
                    return false;
                }
            }
            return true;
        }
        false
    }

    fn is_member_wounded(&self, member: &crate::object::Object) -> Bool {
        let Some(body) = member.get_body() else {
            return false;
        };
        let Ok(body_guard) = body.lock() else {
            return false;
        };
        let ratio = body_guard.get_health() / body_guard.get_max_health();
        ratio < self.data.read().downcast_ref::<AssaultTransportAIUpdateModuleData>().expect("AssaultTransport data type").members_get_healed_at_life_ratio
    }

    fn is_member_healthy(&self, member: &crate::object::Object) -> Bool {
        let Some(body) = member.get_body() else {
            return false;
        };
        let Ok(body_guard) = body.lock() else {
            return false;
        };
        body_guard.get_health() == body_guard.get_max_health()
    }

    fn retrieve_members(&self) {
        // Wave 369: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        for i in 0..self.current_members {
            let Some(member) = TheGameLogic::find_object_by_id(self.member_ids[i]) else {
                continue;
            };
            let Ok(member_guard) = member.read() else {
                continue;
            };
            let contained = member_guard.get_contained_by().is_some();
            drop(member_guard);
            if !contained {
                if let Some(ai) = member.read().ok().and_then(|guard| guard.get_ai()) {
                    let should_enter = ai.lock().ok().and_then(|guard| guard.get_current_command())
                        != Some(AiCommandType::Enter);
                    if should_enter {
                        ai.ai_enter(self.owner_id, CommandSourceType::FromAi);
                    }
                }
            }
        }
    }

    fn give_final_orders(&self) {
        // Wave 369: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        for i in 0..self.current_members {
            let Some(member) = TheGameLogic::find_object_by_id(self.member_ids[i]) else {
                continue;
            };
            let Ok(member_guard) = member.read() else {
                continue;
            };
            let Some(ai) = member_guard.get_ai() else {
                continue;
            };

            if self.is_attack_object {
                if let Some(target) = get_legacy_object(self.designated_target) {
                    ai.ai_attack_object(
                        target.read().ok().map(|g| g.get_id()).unwrap_or(0),
                        NO_MAX_SHOTS_LIMIT,
                        CommandSourceType::FromPlayer,
                    );
                }
            } else if self.is_attack_move {
                ai.ai_attack_move_to_position(
                    &self.attack_move_goal_pos,
                    NO_MAX_SHOTS_LIMIT,
                    CommandSourceType::FromPlayer,
                );
            }

            {
                let Ok(mut ai_guard) = ai.lock() else {
                    continue;
                };
                ai_guard.set_allow_chase(false);
            }
        }
    }
}

impl AssaultTransportAIUpdateInterface for AssaultTransportAIUpdate {
    fn begin_assault(&mut self, designated_target: Option<ObjectID>) {
        if let Some(target) = designated_target {
            self.designated_target = target;
        }
    }
}

#[cfg(test)]
mod prune_parity_tests {
    use super::*;
    use std::sync::RwLock;

    #[test]
    fn prune_missing_members_skips_swapped_entry_until_next_tick_like_cpp() {
        let _serial = crate::test_sync::lock();
        let common = Arc::new(game_engine::common::common_services::CommonServices::new());
        game_engine::common::common_services::with_common_services(&common, || {
            let stores = crate::system::engine_stores::new_for_world();
            crate::system::engine_stores::with_active_stores(&stores, || {
                // Register one unrelated live object so OBJECT_REGISTRY is non-empty.
                let live_id = 500;
                let live_obj = Arc::new(RwLock::new(crate::Object::new_test(live_id, 100.0)));
                crate::object::registry::OBJECT_REGISTRY.register_object(live_id, &live_obj);

                let data = ModuleDataHandle::new(AssaultTransportAIUpdateModuleData::default());
                let mut ai = AssaultTransportAIUpdate::new(data, live_id);
                // Two invalid (missing) member IDs at slots 0 and 1.
                ai.member_ids[0] = 9001;
                ai.member_ids[1] = 9002;
                ai.current_members = 2;

                // C++ for (i = 0; i < m_currentMembers; i++): removes slot 0,
                // swaps slot 1 (9002) into slot 0, decrements m_currentMembers to 1,
                // then increments i to 1 -> loop terminates with 9002 still present until next tick!
                ai.prune_missing_members();
                assert_eq!(ai.current_members, 1);
                assert_eq!(ai.member_ids[0], 9002);

                // Second tick removes the swapped-in invalid member.
                ai.prune_missing_members();
                assert_eq!(ai.current_members, 0);
            });
        });
    }
}
