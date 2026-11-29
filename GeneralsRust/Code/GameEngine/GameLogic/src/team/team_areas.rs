// Move/damage/delete and trigger enter/exit tests
//
// Split from `team.rs` for module-size parity.
// Observable behavior is unchanged.

/// Legacy registry-backed member-facts port. Object storage and trigger edge
/// slots remain host-owned; the sim evaluator owns C++ filtering/aggregation.
struct LegacyTeamAreaHost;

impl generals_sim::team_area::TeamAreaHost for LegacyTeamAreaHost {
    fn member_facts(
        &mut self,
        object_id: ObjectID,
        trigger: &PolygonTrigger,
        _current_frame: u32,
    ) -> Option<generals_sim::team_area::TeamAreaMemberFacts> {
        OBJECT_REGISTRY.with_object(object_id, |object| {
            generals_sim::team_area::TeamAreaMemberFacts {
                locomotor_surfaces: Team::object_locomotor_surfaces(
                    object.get_ai_update_interface(),
                ),
                effectively_dead: object.is_effectively_dead(),
                destroyed: object.is_destroyed(),
                inert: object.is_kind_of(KindOf::Inert),
                projectile: object.is_kind_of(KindOf::Projectile),
                mine: object.is_kind_of(KindOf::Mine),
                inside: object.is_inside_trigger(trigger),
                entered: Team::object_did_enter(object_id, trigger),
                exited: Team::object_did_exit(object_id, trigger),
            }
        })
    }
}

impl Team {
    /// Move team to destination
    pub fn move_team_to(&mut self, _destination: Coord3D) {
        if OBJECT_REGISTRY.is_empty() {
            return;
        }
        // C++ Team::moveTeamTo currently performs no command issue.
        for &object_id in &self.members {
            let _ = OBJECT_REGISTRY.with_object(object_id, |object_guard| {
                let _ = object_guard.is_effectively_dead() || object_guard.is_destroyed();
            });
        }
    }

    /// Damage all team members
    pub fn damage_team_members(&mut self, amount: Real) -> Bool {
        if OBJECT_REGISTRY.is_empty() {
            return false;
        }
        for &object_id in &self.members {
            let _ = OBJECT_REGISTRY.with_object_mut(object_id, |object_guard| {
                if object_guard.is_effectively_dead() || object_guard.is_destroyed() {
                    return;
                }

                if amount < 0.0 {
                    object_guard.kill(Some(DamageType::Unresistable), Some(DeathType::Normal));
                } else {
                    let mut damage_info = DamageInfo::with_simple(
                        amount,
                        INVALID_ID,
                        DamageType::Unresistable,
                        DeathType::Normal,
                    );
                    let _ = object_guard.attempt_damage(&mut damage_info);
                }
            });
        }

        // C++ Team::damageTeamMembers returns FALSE.
        false
    }

    /// Delete team (mark for destruction)
    pub fn delete_team(&mut self, ignore_dead: Bool) {
        // Wave 256: empty dual-world → no factory member walks.
        if dual_world_registry_unavailable() {
            return;
        }

        if self.is_default_team_for_controller() {
            self.evacuate_team_containers();
        }

        let members = self.members.clone();
        if let Ok(mut manager) = get_object_manager().write() {
            for object_id in members {
                let should_destroy = OBJECT_REGISTRY
                    .with_object(object_id, |object_guard| {
                        !(ignore_dead && object_guard.is_effectively_dead())
                    })
                    .unwrap_or(false);
                if !should_destroy {
                    continue;
                }
                manager.destroy_object(object_id);
            }
        }
    }

    /// Get estimated team position (first member position)
    pub fn get_estimate_team_position(&self) -> Option<Coord3D> {
        // Wave 256: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let object_id = *self.members.first()?;
        OBJECT_REGISTRY.with_object(object_id, |object_guard| *object_guard.get_position())
    }

    fn object_locomotor_surfaces(
        ai: Option<Arc<Mutex<dyn crate::modules::AIUpdateInterface>>>,
    ) -> u32 {
        if let Some(ai_arc) = ai {
            if let Ok(ai_guard) = ai_arc.lock() {
                let mut surfaces = None;
                ai_guard.with_cur_locomotor(&mut |loco| {
                    surfaces = Some(loco.get_legal_surfaces());
                });
                if let Some(surfaces) = surfaces {
                    return surfaces;
                }
            }
        }

        SURFACE_GROUND
    }

    fn evaluate_legacy_membership(
        &self,
        trigger: &PolygonTrigger,
        which_to_consider: LocomotorSurfaceTypeMask,
    ) -> generals_sim::scripting::world::ScriptTeamAreaMembership {
        let mut host = LegacyTeamAreaHost;
        generals_sim::team_area::evaluate_team_area_membership(
            &self.members,
            which_to_consider,
            trigger,
            0,
            &mut host,
        )
    }

    fn evaluate_legacy_transition(
        &self,
        transition: generals_sim::scripting::world::ScriptTeamAreaTransition,
        trigger: &PolygonTrigger,
        which_to_consider: LocomotorSurfaceTypeMask,
    ) -> Bool {
        let mut host = LegacyTeamAreaHost;
        generals_sim::team_area::evaluate_team_area_transition(
            transition,
            self.script_state.entered_or_exited,
            &self.members,
            which_to_consider,
            trigger,
            0,
            &mut host,
        )
    }

    fn object_in_trigger(object: &crate::object::Object, trigger: &PolygonTrigger) -> bool {
        object.is_inside_trigger(trigger)
    }

    fn object_did_enter(object_id: ObjectID, trigger: &PolygonTrigger) -> bool {
        Self::object_did_enter_in_registry(
            crate::system::engine_stores::active_services()
                .object_registry()
                .as_ref(),
            object_id,
            trigger,
        )
    }

    fn object_did_enter_in_registry(
        registry: &crate::object::registry::ObjectRegistry,
        object_id: ObjectID,
        trigger: &PolygonTrigger,
    ) -> bool {
        registry
            .with_object(object_id, |object| object.did_enter(trigger))
            .unwrap_or(false)
    }

    fn object_did_exit(object_id: ObjectID, trigger: &PolygonTrigger) -> bool {
        Self::object_did_exit_in_registry(
            crate::system::engine_stores::active_services()
                .object_registry()
                .as_ref(),
            object_id,
            trigger,
        )
    }

    fn object_did_exit_in_registry(
        registry: &crate::object::registry::ObjectRegistry,
        object_id: ObjectID,
        trigger: &PolygonTrigger,
    ) -> bool {
        registry
            .with_object(object_id, |object| object.did_exit(trigger))
            .unwrap_or(false)
    }

    pub fn did_all_enter(
        &self,
        trigger: &PolygonTrigger,
        which_to_consider: LocomotorSurfaceTypeMask,
    ) -> Bool {
        // Wave 256: empty dual-world → fail-closed.

        if dual_world_registry_unavailable() {
            return false;
        }

        self.evaluate_legacy_transition(
            generals_sim::scripting::world::ScriptTeamAreaTransition::AllEntered,
            trigger,
            which_to_consider,
        )
    }

    pub fn did_partial_enter(
        &self,
        trigger: &PolygonTrigger,
        which_to_consider: LocomotorSurfaceTypeMask,
    ) -> Bool {
        // Wave 256: empty dual-world → fail-closed.

        if dual_world_registry_unavailable() {
            return false;
        }

        self.evaluate_legacy_transition(
            generals_sim::scripting::world::ScriptTeamAreaTransition::PartiallyEntered,
            trigger,
            which_to_consider,
        )
    }

    pub fn did_partial_exit(
        &self,
        trigger: &PolygonTrigger,
        which_to_consider: LocomotorSurfaceTypeMask,
    ) -> Bool {
        // Wave 256: empty dual-world → fail-closed.

        if dual_world_registry_unavailable() {
            return false;
        }

        self.evaluate_legacy_transition(
            generals_sim::scripting::world::ScriptTeamAreaTransition::PartiallyExited,
            trigger,
            which_to_consider,
        )
    }

    pub fn did_all_exit(
        &self,
        trigger: &PolygonTrigger,
        which_to_consider: LocomotorSurfaceTypeMask,
    ) -> Bool {
        // Wave 256: empty dual-world → fail-closed.

        if dual_world_registry_unavailable() {
            return false;
        }

        self.evaluate_legacy_transition(
            generals_sim::scripting::world::ScriptTeamAreaTransition::AllExited,
            trigger,
            which_to_consider,
        )
    }

    pub fn all_inside(
        &self,
        trigger: &PolygonTrigger,
        which_to_consider: LocomotorSurfaceTypeMask,
    ) -> Bool {
        // Wave 256: empty dual-world → fail-closed.

        if dual_world_registry_unavailable() {
            return false;
        }

        generals_sim::team_area::team_area_all_inside(
            self.evaluate_legacy_membership(trigger, which_to_consider),
        )
    }

    pub fn none_inside(
        &self,
        trigger: &PolygonTrigger,
        which_to_consider: LocomotorSurfaceTypeMask,
    ) -> Bool {
        // Wave 256: empty dual-world → fail-closed.

        if dual_world_registry_unavailable() {
            return false;
        }

        generals_sim::team_area::team_area_none_inside(
            self.evaluate_legacy_membership(trigger, which_to_consider),
        )
    }

    pub fn some_inside_some_outside(
        &self,
        trigger: &PolygonTrigger,
        which_to_consider: LocomotorSurfaceTypeMask,
    ) -> Bool {
        // Wave 256: empty dual-world → fail-closed.

        if dual_world_registry_unavailable() {
            return false;
        }

        generals_sim::team_area::team_area_some_inside_some_outside(
            self.evaluate_legacy_membership(trigger, which_to_consider),
        )
    }

}
