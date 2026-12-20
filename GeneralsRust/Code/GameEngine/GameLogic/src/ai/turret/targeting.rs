use super::*;

impl TurretAI {
    pub fn get_current_target_id(&self) -> Option<ObjectID> {
        self.current_target
    }

    /// Resolve the current target's registry handle for read access. The
    /// handle is transient — the registry stays the owner. Wave 276: empty
    /// dual-world → None.
    pub fn get_current_target(&self) -> Option<SharedObjectHandle> {
        // Wave 276: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        self.current_target
            .and_then(|id| OBJECT_REGISTRY.get_object(id))
    }

    /// Set current target by stable object ID.
    pub fn set_current_target(&mut self, target: Option<ObjectID>) {
        if target
            .filter(|&id| id != crate::common::INVALID_ID)
            .is_none()
        {
            self.remove_self_as_targeter();
        }
        self.current_target = target.filter(|&id| id != crate::common::INVALID_ID);
        self.target_kind = if self.current_target.is_some() {
            TurretTargetKind::Object
        } else {
            TurretTargetKind::None
        };
        self.target_was_set_by_idle_mood = false;
        self.is_force_attacking = false;
        self.victim_initial_team = self.current_target.and_then(|id| {
            OBJECT_REGISTRY
                .with_object(id, |guard| guard.get_team_id())
                .flatten()
        });
        self.target_position = None;
        self.sync_goal_object();
        self.sync_state_for_target();
    }

    /// Set current target from idle mood selection. C++
    /// `TurretAI::friend_checkForIdleMoodTarget` tail (TurretAI.cpp:855-876):
    /// `setTurretTargetObject(enemy, FALSE)` plus the `m_targetWasSetByIdleMood`
    /// marker. UnitAIUpdate's deferred idle-mood pass calls this directly on
    /// the loaned turret — no exported machine handle involved.
    pub fn set_current_target_from_idle_mood(&mut self, target: Option<ObjectID>) {
        self.assign_idle_mood_target(target);
        self.sync_goal_object();
        self.sync_state_for_target();
    }

    pub fn assign_idle_mood_target(&mut self, target: Option<ObjectID>) {
        if target
            .filter(|&id| id != crate::common::INVALID_ID)
            .is_none()
        {
            self.remove_self_as_targeter();
        }
        self.current_target = target.filter(|&id| id != crate::common::INVALID_ID);
        self.target_kind = if self.current_target.is_some() {
            TurretTargetKind::Object
        } else {
            TurretTargetKind::None
        };
        self.target_was_set_by_idle_mood = true;
        self.is_force_attacking = false;
        self.victim_initial_team = self.current_target.and_then(|id| {
            OBJECT_REGISTRY
                .with_object(id, |guard| guard.get_team_id())
                .flatten()
        });
        self.target_position = None;
    }

    pub fn set_weapon_slot(&mut self, slot: WeaponSlotType) {
        self.weapon_slot = slot;
    }

    /// C++ `TurretAI::friend_getWhichTurret` — slot assigned at machine build.
    pub fn friend_get_which_turret(&self) -> TurretType {
        match self.weapon_slot {
            WeaponSlotType::Primary => TurretType::Primary,
            WeaponSlotType::Secondary => TurretType::Secondary,
            WeaponSlotType::Tertiary => TurretType::Invalid,
        }
    }

    pub fn set_current_target_with_force(
        &mut self,
        target: Option<ObjectID>,
        force_attacking: bool,
    ) {
        let mut target = target.filter(|&id| id != crate::common::INVALID_ID);
        if let Some(id) = target {
            let dead_or_missing = OBJECT_REGISTRY
                .with_object(id, |obj| obj.is_effectively_dead())
                .unwrap_or(true);
            if (dead_or_missing || !self.is_owners_cur_weapon_on_turret())
                && !self.owner_turrets_linked()
            {
                target = None;
            }
        }
        if target.is_none() {
            self.remove_self_as_targeter();
        }
        self.current_target = target;
        self.target_kind = if self.current_target.is_some() {
            TurretTargetKind::Object
        } else {
            TurretTargetKind::None
        };
        self.target_was_set_by_idle_mood = false;
        self.is_force_attacking = force_attacking;
        self.victim_initial_team = self.current_target.and_then(|id| {
            OBJECT_REGISTRY
                .with_object(id, |guard| guard.get_team_id())
                .flatten()
        });
        self.target_position = None;
        self.sync_goal_object();
        self.sync_state_for_target();
    }

    pub fn set_target_position(&mut self, pos: Option<Coord3D>) {
        self.set_turret_target_position(pos);
    }

    /// C++ `TurretAI::setTurretTargetPosition`.
    pub fn set_turret_target_position(&mut self, mut pos: Option<Coord3D>) {
        if pos.is_none() || !self.is_owners_cur_weapon_on_turret() {
            if !self.owner_turrets_linked() {
                pos = None;
            }
        }
        self.remove_self_as_targeter();
        self.target_position = pos;
        self.current_target = None;
        self.target_kind = if self.target_position.is_some() {
            TurretTargetKind::Position
        } else {
            TurretTargetKind::None
        };
        self.target_was_set_by_idle_mood = false;
        self.is_force_attacking = false;
        self.victim_initial_team = None;
        self.sync_goal_object();
        self.sync_state_for_target();
    }

    pub fn get_target_kind(&self) -> TurretTargetKind {
        self.target_kind
    }

    pub(super) fn sync_goal_object(&mut self) {
        // The machine is owned, so the goal is written directly (C++ writes
        // m_turretStateMachine->getGoalObject() through the machine pointer).
        match self.target_kind {
            TurretTargetKind::Object => {
                self.state_machine
                    .set_goal_object_by_id(self.current_target);
            }
            TurretTargetKind::Position => {
                self.state_machine.set_goal_object_by_id(None);
                if let Some(pos) = &self.target_position {
                    self.state_machine.set_goal_position(*pos);
                }
            }
            TurretTargetKind::None => {
                self.state_machine.set_goal_object_by_id(None);
            }
        }
    }

    /// C++ `setGoalObject(getCurrentVictim())` after a shot transfers the attack.
    /// Does not clear force-attack or idle-mood, and does not change state.
    pub fn note_transferred_victim(&mut self, victim: ObjectID) {
        if victim == crate::common::INVALID_ID {
            return;
        }
        self.current_target = Some(victim);
        self.target_kind = TurretTargetKind::Object;
        self.goal_sync_pending = true;
    }

    fn sync_state_for_target(&mut self) {
        let current = self.state_machine.get_current_state_id();
        let aim_id = TurretStateType::Aim.into();
        let fire_id = TurretStateType::Fire.into();
        let hold_id = TurretStateType::Hold.into();

        // C++ setTurretTargetObject/Position: any live target (object or Coord3D) enters AIM.
        let forced = if self.target_kind != TurretTargetKind::None {
            (current != Some(aim_id) && current != Some(fire_id)).then_some(aim_id)
        } else if current == Some(aim_id) || current == Some(fire_id) {
            Some(hold_id)
        } else {
            None
        };
        let Some(state_id) = forced else {
            return;
        };
        // Owned machine: take it out so the enter can loan `self` to the state.
        let mut machine = std::mem::replace(&mut self.state_machine, StateMachine::empty());
        let _ = machine.set_current_state_with_owner(state_id, self);
        self.state_machine = machine;
    }

    fn owner_turrets_linked(&self) -> bool {
        self.turrets_linked_cached
    }

    pub(super) fn remove_self_as_targeter(&self) {
        if self.target_kind != TurretTargetKind::Object {
            return;
        }
        let Some(target_id) = self.current_target else {
            return;
        };
        if dual_world_registry_unavailable() {
            return;
        }
        crate::object::registry::OBJECT_REGISTRY.with_object(target_id, |target| {
            if let Some(ai) = target.get_ai_update_interface() {
                if let Ok(mut ai_guard) = ai.lock() {
                    ai_guard.add_targeter(self.owner_id, false);
                }
            }
        });
    }

    /// C++ `TurretAI::friend_getTurretTarget`.
    pub fn friend_get_turret_target(
        &mut self,
        clear_dead: bool,
    ) -> (TurretTargetKind, Option<ObjectID>, Coord3D) {
        match self.target_kind {
            TurretTargetKind::Object => {
                let mut pos = Coord3D::new(0.0, 0.0, 0.0);
                let mut id = self.current_target;
                if clear_dead {
                    let dead = id
                        .and_then(|tid| {
                            OBJECT_REGISTRY.with_object(tid, |t| t.is_effectively_dead())
                        })
                        .unwrap_or(true);
                    if dead {
                        self.current_target = None;
                        self.target_kind = TurretTargetKind::None;
                        self.target_was_set_by_idle_mood = false;
                        self.goal_sync_pending = true;
                        return (TurretTargetKind::None, None, Coord3D::new(0.0, 0.0, 0.0));
                    }
                }
                if let Some(tid) = id {
                    if let Some(p) = OBJECT_REGISTRY.with_object(tid, |t| *t.get_position()) {
                        pos = p;
                    } else if clear_dead {
                        self.current_target = None;
                        self.target_kind = TurretTargetKind::None;
                        self.target_was_set_by_idle_mood = false;
                        self.goal_sync_pending = true;
                        return (TurretTargetKind::None, None, Coord3D::new(0.0, 0.0, 0.0));
                    } else {
                        id = None;
                    }
                }
                (TurretTargetKind::Object, id, pos)
            }
            TurretTargetKind::Position => {
                let pos = self
                    .target_position
                    .unwrap_or_else(|| Coord3D::new(0.0, 0.0, 0.0));
                (TurretTargetKind::Position, None, pos)
            }
            TurretTargetKind::None => (TurretTargetKind::None, None, Coord3D::new(0.0, 0.0, 0.0)),
        }
    }
}
