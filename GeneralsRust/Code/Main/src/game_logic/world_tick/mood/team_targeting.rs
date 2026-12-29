//! Script-synced attack priority sets and per-team shared common target coordination.
#![allow(unused_imports, non_snake_case)]
use super::super::super::*;

fn attitude_to_i8(attitude: generals_sim::team::AttitudeType) -> i8 {
    match attitude {
        generals_sim::team::AttitudeType::Sleep => -2,
        generals_sim::team::AttitudeType::Passive => -1,
        generals_sim::team::AttitudeType::Normal => 0,
        generals_sim::team::AttitudeType::Alert => 1,
        generals_sim::team::AttitudeType::Aggressive => 2,
        generals_sim::team::AttitudeType::Invalid => 0,
    }
}

fn record_priority_name(names: &mut std::collections::BTreeSet<String>, name: &str) {
    if !names.contains(name) {
        names.insert(name.to_owned());
    }
}

impl GameLogic {
    pub fn sync_attack_priority_from_script_engine(&mut self) {
        self.with_script_execution(|execution, world| {
            world.sync_attack_priority_from_receiving_interpreter(execution.interpreter());
        })
        .expect("post-command priority import owns its receiving interpreter");
    }

    fn sync_attack_priority_from_receiving_interpreter(
        &mut self,
        interpreter: &generals_sim::scripting::interpreter::ScriptInterpreter,
    ) {
        let mut names = std::collections::BTreeSet::new();
        let mut need_default_name = Vec::new();
        let priorities = interpreter.attack_priorities();
        {
            let factory = self.team_factory.lock().ok();
            // Cache the last resolved team prototype's priority & initial attitude:
            // consecutive objects in registration order frequently share the same
            // default player team ("teamPlayer0", "teamPlayer1", etc.).
            let mut last_team_name = String::new();
            let mut last_team_resolved: Option<(String, i8)> = None;
            let mut has_last_team = false;
            // Team policy is read for everyone, including resting guards.
            // Take a write loan only for a genuine assignment change.
            let mut changes = Vec::new();
            // A policy change must wake the whole affected team in registration
            // order. On the common unchanged path one check covers a rest group.
            let stable = self.objects.has_resting() && !priorities.has_object_assignments() && self.objects.census().all(|(unit, _)| {
                if !self.objects.is_resting(&unit.id) || !unit.has_ai_update_interface() {
                    return true;
                }
                let team = unit.identity.team_instance_name.trim();
                !team.is_empty() && factory.as_deref().and_then(|f| f.find_team_prototype(team))
                    .is_none_or(|p| p.get_attack_priority_name().as_str().is_empty()
                        && (unit.orders.ai_attitude != 0 || attitude_to_i8(p.get_initial_team_attitude()) == 0))
            });
            let mut visit = |(&id, unit): (&ObjectId, &Object)| {
                let mut attitude = None;
                let priority = if let Some(name) = priorities.assigned_set(id.0) {
                    (!name.is_empty()).then_some(name)
                } else if !unit.is_alive() || !unit.has_ai_update_interface() {
                    None
                } else if unit.identity.team_instance_name.trim().is_empty() {
                    need_default_name.push(id);
                    None
                } else {
                    let trimmed = unit.identity.team_instance_name.trim();
                    if !has_last_team || last_team_name.as_str() != trimmed {
                        last_team_name.clear();
                        last_team_name.push_str(trimmed);
                        has_last_team = true;
                        last_team_resolved = factory
                            .as_deref()
                            .and_then(|f| f.find_team_prototype(trimmed))
                            .map(|proto| (
                                proto.get_attack_priority_name().as_str().to_owned(),
                                attitude_to_i8(proto.get_initial_team_attitude()),
                            ));
                    }
                    last_team_resolved.as_ref().and_then(|(name, initial)| {
                        if unit.orders.ai_attitude == 0 && *initial != 0 {
                            attitude = Some((*initial).clamp(-2, 2));
                        }
                        (!name.is_empty()).then_some(name.as_str())
                    })
                };
                if let Some(name) = priority {
                    record_priority_name(&mut names, name);
                }
                if attitude.is_some() || unit.orders.attack_priority_set.as_deref() != priority {
                    changes.push((id, priority.map(str::to_owned), attitude));
                }
            };
            if stable {
                self.objects.awake().for_each(&mut visit);
            } else {
                self.objects.registered().for_each(&mut visit);
            }
            for (id, priority, attitude) in changes {
                let unit = &mut self.objects[&id];
                unit.orders.attack_priority_set = priority;
                if let Some(value) = attitude {
                    unit.set_ai_attitude_i8(value);
                }
            }
        }

        for id in need_default_name {
            self.inherit_team_ai_defaults(id);
            if let Some(name) = self
                .objects
                .get(&id)
                .and_then(|unit| unit.orders.attack_priority_set.as_ref())
            {
                record_priority_name(&mut names, name.as_str());
            }
        }
        for name in names {
            if let Some(info) = priorities.get(&name).cloned() {
                self.publish_attack_priority(info);
            }
        }
    }

    /// Outside an interpreter loan, target evaluation reads the receiving
    /// interpreter. Script callbacks supply the live value explicitly instead.
    pub(crate) fn receiving_choose_victim_uses_normal(&self) -> bool {
        self.script_interpreter()
            .expect(
                "target evaluation requires the receiving interpreter or an explicit callback policy",
            )
            .frame()
            .choose_victim_always_uses_normal
    }

    pub(in crate::game_logic) fn publish_attack_priority(
        &mut self,
        info: std::sync::Arc<AttackPriorityInfo>,
    ) {
        self.rules.combat_priorities
            .insert(info.name.to_ascii_lowercase(), info);
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn register_attack_priority_set(&mut self, info: AttackPriorityInfo) {
        self.publish_attack_priority(std::sync::Arc::new(info));
    }

    /// C++ AIUpdateInterface::setAttackInfo (by set name).
    pub fn set_unit_attack_priority_set(&mut self, unit_id: ObjectId, set_name: Option<&str>) {
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.orders.attack_priority_set = set_name.map(|s| s.to_string());
        }
    }

    /// Resolve AttackPriorityInfo for a unit (None = default closest-only).
    pub fn attack_priority_info_for(&self, unit_id: ObjectId) -> Option<&AttackPriorityInfo> {
        let name = self.objects.get(&unit_id)?.orders.attack_priority_set.as_ref()?;
        self.rules.combat_priorities
            .get(&name.to_ascii_lowercase())
            .map(std::sync::Arc::as_ref)
    }

    /// Select the maximum template priority across the target and its occupants.
    pub fn attack_priority_for_target(
        &self,
        info: &AttackPriorityInfo,
        target: &crate::game_logic::object::Object,
    ) -> i32 {
        let mut pri = info.get_priority_for_template(&target.thing().template.name);
        if !target.contained_units().is_empty() {
            for cid in target.contained_units() {
                if let Some(c) = self.objects.get(&cid) {
                    let cp = info.get_priority_for_template(&c.thing().template.name);
                    if cp > pri {
                        pri = cp;
                    }
                }
            }
        }
        pri
    }

    /// Resolve the actor's admitted Team identity within this session.
    fn receiving_common_target_team(
        &self,
        object_id: ObjectId,
    ) -> Option<std::sync::Arc<std::sync::RwLock<gamelogic::team::Team>>> {
        let identity = self.objects.get(&object_id)?.identity.team_instance_id?;
        self.team_factory
            .lock()
            .ok()?
            .instances()
            .find_by_id(identity)
    }

    #[cfg(test)]
    pub(crate) fn bind_common_target_fixture(&mut self, actor: ObjectId, name: &str) {
        use game_engine::common::dict::Dict;
        use game_engine::common::well_known_keys::{
            key_team_attack_common_target, key_team_is_singleton, key_team_name, key_team_owner,
        };

        let mut dict = Dict::new();
        dict.set_ascii_string(key_team_name(), name);
        dict.set_ascii_string(key_team_owner(), "");
        dict.set_bool(key_team_is_singleton(), false);
        dict.set_bool(key_team_attack_common_target(), true);
        // A TeamPrototype has one owning player shared by every instance
        // (TeamPrototype::m_owningPlayer, Team.h:634).
        let controller = self.objects.get(&actor).expect("actor").owner_player_id;
        let mut factory = self.team_factory.lock().expect("session TeamFactory");
        if factory.find_team_prototype(name).is_none() {
            factory
                .init_team_owned(name.into(), "".into(), false, Some(&dict), controller)
                .expect("Team prototype");
        }
        let team = factory.create_inactive_team(name).expect("Team instance");
        // Object::setOrRestoreTeam removes the object from its old Team's
        // member list before joining the new one (Object.cpp:836-840).
        let previous = self
            .objects
            .get(&actor)
            .expect("actor")
            .identity.team_instance_id
            .and_then(|identity| factory.instances().find_by_id(identity));
        if let Some(previous) = previous {
            previous
                .write()
                .expect("previous Team")
                .remove_member(actor.0);
        }
        let mut team = team.write().expect("Team");
        let object = self.objects.get_mut(&actor).expect("actor");
        let _ = team.set_controlling_player_id_for_owned_members(object.owner_player_id);
        team.restore_owned_members(&[actor.0]);
        object.identity.team_instance_id = Some(team.get_id());
        object.identity.team_instance_name = name.into();
    }

    #[cfg(test)]
    pub(crate) fn fixture_common_target(&self, actor: ObjectId) -> Option<ObjectId> {
        let team = self
            .receiving_common_target_team(actor)
            .expect("actor Team");
        let raw = team.read().expect("Team").receiving_common_target();
        (raw != generals_game_domain::primitives::INVALID_ID).then_some(ObjectId(raw))
    }

    #[cfg(test)]
    pub(crate) fn set_fixture_common_target(&self, actor: ObjectId, target: ObjectId) {
        self.receiving_common_target_team(actor)
            .expect("actor Team")
            .write()
            .expect("Team")
            .set_receiving_common_target(target.0);
    }

    #[cfg(test)]
    pub(crate) fn set_fixture_team_controller(&self, actor: ObjectId, player: u32) {
        let _ = self
            .receiving_common_target_team(actor)
            .expect("actor Team")
            .write()
            .expect("Team")
            .set_controlling_player_id_for_owned_members(Some(player));
    }

    pub(crate) fn team_wants_common_attack(&self, object_id: ObjectId) -> bool {
        let Some(team) = self.receiving_common_target_team(object_id) else {
            return false;
        };
        let name = match team.read() {
            Ok(team) => team.get_name().as_str().to_owned(),
            Err(_) => return false,
        };
        self.team_factory
            .lock()
            .ok()
            .and_then(|factory| {
                factory
                    .find_team_prototype(&name)
                    .map(|p| p.attack_common_target())
            })
            .unwrap_or(false)
    }

    pub(crate) fn host_team_common_target(&mut self, object_id: ObjectId) -> Option<ObjectId> {
        if !self.team_wants_common_attack(object_id) {
            return None;
        }
        let team = self.receiving_common_target_team(object_id)?;
        let raw = team.read().ok()?.receiving_common_target();
        if raw == generals_game_domain::primitives::INVALID_ID {
            return None;
        }
        let target_id = ObjectId(raw);
        let reject = match self.objects.get(&target_id) {
            None => true,
            Some(target) => {
                // Team::getTeamTargetObject checks the original lifetime bit.
                target.status.effectively_dead
                    || (target.status.stealthed
                        && !target.status.detected
                        && !target.status.disguised)
                    || target.transit.contained_by.is_some()
                    || target.is_kind_of(KindOf::Aircraft)
            }
        };
        if reject {
            team.write()
                .ok()?
                .set_receiving_common_target(generals_game_domain::primitives::INVALID_ID);
            return None;
        }
        Some(target_id)
    }

    pub(crate) fn set_host_team_common_target(
        &mut self,
        object_id: ObjectId,
        target: Option<ObjectId>,
    ) {
        let Some(team) = self.receiving_common_target_team(object_id) else {
            return;
        };
        let Some(target) = target else {
            if let Ok(mut team) = team.write() {
                team.set_receiving_common_target(generals_game_domain::primitives::INVALID_ID);
            }
            return;
        };
        let owner_pid = team
            .read()
            .ok()
            .and_then(|team| team.get_controlling_player_id());
        if !owner_pid
            .and_then(|pid| self.roster.players.get(&pid))
            .is_some_and(|p| !p.is_human && !p.is_observer)
        {
            return;
        }
        let controller_diff = owner_pid
            .and_then(|pid| self.host_ai_difficulty(pid))
            .unwrap_or_else(|| self.get_difficulty());
        if controller_diff == crate::ai::AIDifficulty::Easy {
            return;
        }
        if let Ok(mut team) = team.write() {
            team.set_receiving_common_target(target.0);
        }
    }
}
