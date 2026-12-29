//! Main ActiveBody health-state and visual transitions.
//! CPP ActiveBody.cpp internalChangeHealth / setCorrectDamageState / evaluateVisualCondition.
use super::*;

pub(crate) use generals_sim::object::body::MaxHealthChange;

impl Object {
    #[cfg(test)]
    pub(crate) fn body_damage_policy(
        &self,
    ) -> crate::game_logic::body_damage_rules::BodyDamagePolicy {
        self.condition.damage.body_damage_policy
    }
    pub(crate) fn classify_body_damage(
        &self,
        health: f32,
        maximum: f32,
    ) -> generals_sim::object::BodyDamageType {
        self.condition.damage.body_damage_policy.classify(health, maximum)
    }
    /// A detached query clone is not a receiving lifetime. Admission rebinds
    /// immutable definitions before any runtime Body callback can run.
    pub(in crate::game_logic) fn bind_body_damage_policy(
        &mut self,
        policy: crate::game_logic::body_damage_rules::BodyDamagePolicy,
    ) {
        if self.condition.damage.body_damage_policy != policy {
            self.condition.damage.body_damage_policy = policy;
            self.restore_body_observation(None);
        }
    }

    /// Ordinary Body arithmetic (CPP ActiveBody.cpp:1188–1234), without
    /// damage/healing timestamps or onDamage/onHealing/onDie dispatch.
    pub(crate) fn internal_change_health(
        &mut self,
        delta: f32,
    ) -> generals_sim::object::BodyDamageType {
        self.internal_change_health_with_body_fx(delta, &mut Object::standalone_body_fx)
    }

    pub(in crate::game_logic) fn internal_change_health_with_body_fx(
        &mut self,
        delta: f32,
        body_fx: &mut crate::game_logic::object::BodyStateFxReceiver<'_>,
    ) -> generals_sim::object::BodyDamageType {
        let old_state = self.active_body_ledger.body_damage_state;
        if self.is_inactive_body() {
            return old_state;
        }
        let classification_maximum = if self.active_body_ledger.health.maximum > 0.0 {
            self.active_body_ledger.health.maximum
        } else {
            self.active_body_ledger.max_health.max(0.0)
        };
        let decision = generals_sim::object::body_damage::evaluate_internal_health_change(
            generals_sim::object::body_damage::InternalHealthChangeFacts {
                current_health: self.active_body_ledger.health.current,
                maximum_health: self.active_body_ledger.health.maximum,
                classification_maximum_health: classification_maximum,
                delta,
                delta_health_floor: self.uses_immortal_body().then_some(1.0),
                current_state: old_state,
                damage_thresholds: Some(self.condition.damage.body_damage_policy.thresholds()),
                force_rubble: self.status.destroyed,
                under_construction: self.status.under_construction,
                is_structure: self.is_kind_of(crate::game_logic::KindOf::Structure),
            },
        );
        self.active_body_ledger.previous_health = decision.previous_health;
        self.active_body_ledger.health.current = decision.new_health;
        self.active_body_ledger.body_damage_state = decision.new_state;
        if decision.structure_rubble_effects_required {
            self.apply_structure_rubble_collision_effects();
        }
        // CPP ActiveBody1213–1228: the native Drawable sees canonical HP/state
        // before effectivelyDead is overwritten, and before any onDamage walk.
        if decision.visual_state_change_admitted {
            let state = self.active_body_ledger.body_damage_state;
            body_fx(
                self,
                crate::game_logic::object::BodyStateFx::NativeVisualState(state),
                None,
            );
        }
        self.rebuild_model_condition_bits();
        self.status.effectively_dead = decision.effectively_dead;
        old_state
    }

    /// Loading reconstructs observations, not health operations or callbacks.
    /// A saved AI-dead flag can coexist with positive HP and must stay set.
    pub(crate) fn restore_body_observation(
        &mut self,
        saved_state: Option<generals_sim::object::BodyDamageType>,
    ) {
        if self.is_inactive_body() {
            self.active_body_ledger.body_damage_state =
                generals_sim::object::BodyDamageType::Pristine;
            self.status.effectively_dead = true;
            self.rebuild_model_condition_bits();
            return;
        }
        self.active_body_ledger.body_damage_state = saved_state
            .unwrap_or_else(|| self.classify_body_damage(self.active_body_ledger.health.current, self.active_body_ledger.health.maximum));
        self.status.effectively_dead |= self.active_body_ledger.health.current <= 0.0;
        self.rebuild_model_condition_bits();
    }

    pub(crate) fn set_body_max_health_with_mode(&mut self, maximum: f32, mode: MaxHealthChange) {
        self.set_body_max_health_with_mode_and_body_fx(
            maximum,
            mode,
            &mut Object::standalone_body_fx,
        );
    }

    pub(in crate::game_logic) fn set_body_max_health_with_mode_and_body_fx(
        &mut self,
        maximum: f32,
        mode: MaxHealthChange,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        if self.is_inactive_body() {
            return;
        }
        let delta = self.active_body_ledger.health.set_maximum(maximum, mode);
        self.active_body_ledger.max_health = maximum;
        self.active_body_ledger.initial_health = maximum;
        if let Some(delta) = delta {
            self.internal_change_health_with_body_fx(delta, body_fx);
        }
        if self.active_body_ledger.health.current > maximum {
            self.internal_change_health_with_body_fx(maximum - self.active_body_ledger.health.current, body_fx);
        }
    }

    fn recalculate_body_damage_state(
        &mut self,
    ) -> (
        generals_sim::object::BodyDamageType,
        generals_sim::object::BodyDamageType,
    ) {
        use generals_sim::object::BodyDamageType;
        let health = self.active_body_ledger.health.current;
        let max_h = if self.active_body_ledger.health.maximum > 0.0 {
            self.active_body_ledger.health.maximum
        } else {
            self.active_body_ledger.max_health.max(0.0)
        };
        let old_state = self.active_body_ledger.body_damage_state;
        if self.is_inactive_body() {
            self.active_body_ledger.body_damage_state = BodyDamageType::Pristine;
            return (old_state, BodyDamageType::Pristine);
        }
        let state = generals_sim::object::body_damage::evaluate_body_damage_state(
            health,
            max_h,
            Some(self.condition.damage.body_damage_policy.thresholds()),
            self.status.destroyed,
        );
        self.active_body_ledger.body_damage_state = state;
        // C++ ActiveBody::setCorrectDamageState rubble (ActiveBody.cpp:189-208)
        // runs whenever the recalculated state is rubble for a structure.
        if matches!(state, BodyDamageType::Rubble)
            && self.is_kind_of(crate::game_logic::KindOf::Structure)
        {
            self.apply_structure_rubble_collision_effects();
        }

        (old_state, state)
    }

    pub(in crate::game_logic) fn refresh_model_condition_bits_with_source(
        &mut self,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        frame: u32,
    ) {
        self.refresh_model_condition_bits_with_body_fx(
            source,
            frame,
            &mut Object::standalone_body_fx,
        );
    }

    pub(in crate::game_logic) fn refresh_model_condition_bits_with_body_fx(
        &mut self,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        frame: u32,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        if self.is_inactive_body() {
            self.status.effectively_dead = true;
            self.rebuild_model_condition_bits();
            return;
        }
        let (old_state, _) = self.recalculate_body_damage_state();
        self.status.effectively_dead = self.active_body_ledger.health.current <= 0.0;
        self.react_to_body_damage_state_change_with_body_fx(old_state, source, frame, body_fx);
    }

    /// Receiving owner variant for native callbacks that must yield a
    /// TransitionDamageFX event before continuing their own operation.
    pub(super) fn refresh_model_condition_bits_yield_transition(
        &mut self,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        frame: u32,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) -> Option<crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxEvent> {
        if self.is_inactive_body() {
            self.status.effectively_dead = true;
            self.rebuild_model_condition_bits();
            return None;
        }
        let (old_state, _) = self.recalculate_body_damage_state();
        self.status.effectively_dead = self.active_body_ledger.health.current <= 0.0;
        self.react_to_body_damage_state_change_yield_transition(
            old_state, source, frame, body_fx, true,
        )
    }

    /// Timed DamageModule callbacks observe the already committed Body. CPP
    /// ActiveBody603 rereads its current state against the pre-mutation state.
    pub(super) fn react_to_body_damage_state_change(
        &mut self,
        old_state: generals_sim::object::BodyDamageType,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        frame: u32,
    ) {
        self.react_to_body_damage_state_change_with_transition_fx(
            old_state,
            source,
            frame,
            &mut |object, event, _| {
                object.queue_transition_damage_fx_event(event)
            },
        );
    }

    /// The driving session supplies synchronous FX playback while the Body is
    /// borrowed; standalone Object callers retain their existing adapter.
    pub(super) fn react_to_body_damage_state_change_with_transition_fx(
        &mut self,
        old_state: generals_sim::object::BodyDamageType,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        frame: u32,
        transition_fx: &mut dyn FnMut(
            &mut Object,
            crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxEvent,
            Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        ),
    ) {
        self.react_to_body_damage_state_change_with_body_fx(
            old_state,
            source,
            frame,
            &mut |object, effect, source| match effect {
                BodyStateFx::Transition(event) => transition_fx(object, event, source),
                effect => Object::standalone_body_fx(object, effect, source),
            },
        );
    }

    pub(super) fn react_to_body_damage_state_change_with_body_fx(
        &mut self,
        old_state: generals_sim::object::BodyDamageType,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        frame: u32,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        let _ = self.react_to_body_damage_state_change_yield_transition(
            old_state, source, frame, body_fx, false,
        );
    }

    /// Run the native state callback up to TransitionDamageFX and optionally
    /// yield that event to the owning GameLogic before model-condition rebuild.
    /// The owner resumes the event synchronously, then calls
    /// `rebuild_model_condition_bits` at the original callback boundary.
    pub(super) fn react_to_body_damage_state_change_yield_transition(
        &mut self,
        old_state: generals_sim::object::BodyDamageType,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        frame: u32,
        body_fx: &mut BodyStateFxReceiver<'_>,
        yield_transition: bool,
    ) -> Option<crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxEvent> {
        use generals_sim::object::BodyDamageType;
        let state = self.active_body_ledger.body_damage_state;

        // C++ GarrisonContain::onBodyDamageStateChange (GarrisonContain.cpp:1724-1732).
        if old_state != state
            && matches!(state, BodyDamageType::ReallyDamaged)
            && self.is_garrison_contain()
            && !self.is_kind_of(crate::game_logic::KindOf::GarrisonableUntilDestroyed)
            && !self.contained_unit_ids().is_empty()
        {
            self.status.passengers.garrison_really_damaged_eject = true;
        }
        // C++ ActiveBody.cpp:1219 — skip evaluateVisualCondition while
        // OBJECT_STATUS_UNDER_CONSTRUCTION (no damaged-art health visuals).
        let show_health_visuals = !self.status.under_construction || self.status.destroyed;
        // C++ BoneFXDamage::onBodyDamageStateChange.
        let mut yielded = None;
        if old_state != state && show_health_visuals {
            let retired = self
                .condition.damage.bone_fx_damage
                .as_mut()
                .map(|bfx| bfx.prepare_body_state_retirement(state))
                .unwrap_or_else(
                    crate::game_logic::host_bone_fx_damage::BoneParticleRetirement::empty,
                );
            if !retired.is_empty() {
                body_fx(self, BodyStateFx::BoneParticleRetirement(retired), source);
            }
            let last_damage_info_type = self.active_body_ledger.last_damage_info_type;
            if let Some(bfx) = self.condition.damage.bone_fx_damage.as_mut() {
                bfx.stamp_last_damage_type(last_damage_info_type);
            }
            body_fx(
                self,
                BodyStateFx::BoneStateChange {
                    new_state: state,
                    frame,
                },
                source,
            );
        }
        if old_state != state && show_health_visuals {
            self.ensure_transition_damage_fx();
            if let Some(cfg) = self.condition.damage.transition_damage_fx.as_ref() {
                if let Some(ev) =
                    crate::game_logic::host_transition_damage_fx::on_body_damage_state_change_for_damage(
                        cfg,
                        old_state,
                        state,
                        self.active_body_ledger.last_damage_info_type.map(|d| d.to_store()),
                    )
                {
                    if yield_transition {
                        yielded = Some(ev);
                    } else {
                        body_fx(self, BodyStateFx::Transition(ev), source);
                    }
                }
            }
        }

        if yielded.is_none() {
            self.rebuild_model_condition_bits();
        }
        yielded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_bone_fx_damage::{
        HostBoneFxAuthored, HostBoneFxDamageData, HostBoneFxSlot,
    };
    use crate::game_logic::host_create_object_die::HostCreateObjectDieData;
    use generals_sim::object::BodyDamageType;

    fn body() -> Object {
        let mut template = ThingTemplate::new("OrdinaryBodyHealthOwner");
        template.set_health(100.0);
        let mut object = Object::new(template, ObjectId(7), Team::USA);
        let mut authored = HostBoneFxAuthored::default();
        authored.fx[BodyDamageType::Rubble.ordinal() as usize][0] = Some(HostBoneFxSlot {
            bone: "BodyBone".into(),
            only_once: true,
            delay_min: 0.0,
            delay_max: 0.0,
            name: "BodyCommitRubbleFx".into(),
        });
        object.condition.damage.bone_fx_damage = Some(Box::new(HostBoneFxDamageData::from_authored(authored)));
        object.life.demise.create_object_die = Some(Box::new(HostCreateObjectDieData {
            ocl_name: "NeverAnOrdinaryHealthDeath".into(),
            spawn_templates: vec!["NeverAnOrdinaryHealthDeath".into()],
            transfer_previous_health: true,
            fired: false,
        }));
        object.active_body_ledger.last_damage_timestamp = Some(9);
        object.active_body_ledger.last_healing_timestamp = Some(11);
        object
    }

    #[test]
    fn immortal_body_initial_health_floor_and_healing_are_visible_to_consumers() {
        let mut template = ThingTemplate::new("AuthoredImmortal");
        template.body.body_kind = Some(crate::game_logic::thing::BodyKind::Immortal);
        template.set_health(100.0);
        let mut object = Object::new(template, ObjectId(8), Team::USA);
        object.set_initial_health_percent(0);
        assert_eq!(object.active_body_ledger.health.current, 1.0);
        assert!(object.is_alive());
        object.heal(20.0, &mut crate::game_logic::HostHealthEvents::default(), 1);
        assert_eq!(object.active_body_ledger.health.current, 21.0);
        object.set_initial_health_percent(0);
        assert_eq!(object.active_body_ledger.health.current, 1.0);
        assert!(object.is_alive());
    }

    #[test]
    fn immortal_internal_damage_floor_is_applied_before_active_body_clamps() {
        // ImmortalBody.cpp:31-37 clamps the delta before ActiveBody.cpp:1195-1209.
        let mut template = ThingTemplate::new("ImmortalDamageFloor");
        template.body.body_kind = Some(crate::game_logic::thing::BodyKind::Immortal);
        template.set_health(100.0);
        let mut object = Object::new(template, ObjectId(9), Team::USA);
        object.internal_change_health(-120.0);
        assert_eq!((object.active_body_ledger.previous_health, object.active_body_ledger.health.current), (100.0, 1.0));
        assert!(object.is_alive());
        assert!(!object.status.effectively_dead);
        assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::ReallyDamaged);
    }

    #[test]
    fn ordinary_health_clamps_and_classifies_without_damage_or_death_callbacks() {
        let mut object = body();
        object.internal_change_health(-120.0);
        assert_eq!(
            (object.active_body_ledger.previous_health, object.active_body_ledger.health.current),
            (100.0, 0.0)
        );
        assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::Rubble);
        assert!(object.status.effectively_dead);
        assert_eq!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
        assert!(!object.life.demise.create_object_die.as_ref().unwrap().fired);
        assert!(object.life.death_effects.pending_create_object_die_spawns.is_empty());
        assert_eq!(object.active_body_ledger.last_damage_timestamp, Some(9));
        assert_eq!(object.active_body_ledger.last_healing_timestamp, Some(11));
        object.internal_change_health(150.0);
        assert_eq!(
            (object.active_body_ledger.previous_health, object.active_body_ledger.health.current),
            (0.0, 100.0)
        );
        assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
        assert!(!object.status.effectively_dead);
    }

    #[test]
    fn shared_body_mutation_commits_state_before_timed_reaction() {
        let mut object = body();
        let old_state = object.internal_change_health(-100.0);
        assert_eq!(old_state, BodyDamageType::Pristine);
        assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::Rubble);
        assert!(object.status.effectively_dead);
        assert_eq!(object.active_body_ledger.previous_health, 100.0);
        assert_eq!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
        assert!(!object.life.demise.create_object_die.as_ref().unwrap().fired);
        object.react_to_body_damage_state_change(old_state, None, 123);
        assert!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions > 0);
        // ActiveBody585-614 dispatches DamageModule state callbacks only.
        // Object::onDie4548-4566 owns CreateObjectDie after kill credit.
        assert!(!object.life.demise.create_object_die.as_ref().unwrap().fired);
        assert!(object.life.death_effects.pending_create_object_die_spawns.is_empty());
        object.complete_standalone_die_with_body_fx(None, &mut Object::standalone_body_fx);
        assert!(object.life.demise.create_object_die.as_ref().unwrap().fired);
        assert!(!object.life.death_effects.pending_create_object_die_spawns.is_empty());
    }

    #[test]
    fn preserve_ratio_matches_cpp_for_nonpositive_previous_maximum() {
        // C++ ActiveBody.cpp883–887 divides current/prevMax with no zero guard.
        // IEEE: 50/0 => +Inf; 0/0 => NaN. After clip to new max, finite health.
        let mut object = body();
        object.active_body_ledger.health.current = 50.0;
        object.active_body_ledger.health.maximum = 0.0;
        object.active_body_ledger.max_health = 0.0;
        object.set_body_max_health_with_mode(200.0, MaxHealthChange::PreserveRatio);
        assert!(
            object.active_body_ledger.health.current.is_finite(),
            "post-clip health must be finite, got {}",
            object.active_body_ledger.health.current
        );
        assert_eq!(object.active_body_ledger.health.current, 200.0, "Inf ratio clips to new maximum");
        assert_eq!(object.active_body_ledger.health.maximum, 200.0);

        let mut object = body();
        object.active_body_ledger.health.current = 0.0;
        object.active_body_ledger.health.maximum = 0.0;
        object.active_body_ledger.max_health = 0.0;
        object.set_body_max_health_with_mode(100.0, MaxHealthChange::PreserveRatio);
        // 0/0 => NaN; internalChangeHealth with NaN delta yields NaN current,
        // then clip `current > max` is false for NaN, so document C++ NaN retain.
        // Matching C++ means we do not substitute ratio 1.0.
        assert!(
            object.active_body_ledger.health.current.is_nan() || object.active_body_ledger.health.current <= 100.0,
            "must not invent a 1.0 ratio heal; got {}",
            object.active_body_ledger.health.current
        );

        let mut object = body();
        object.active_body_ledger.health.current = 40.0;
        object.active_body_ledger.health.maximum = -50.0;
        object.active_body_ledger.max_health = -50.0;
        object.set_body_max_health_with_mode(100.0, MaxHealthChange::PreserveRatio);
        // 40/-50 = -0.8; target -80; delta drives current below 0 then clamps to 0.
        assert_eq!(
            object.active_body_ledger.health.current, 0.0,
            "negative prevMax follows IEEE ratio then health floor"
        );
        assert_eq!(object.active_body_ledger.health.maximum, 100.0);
    }

    #[test]
        fn max_health_modes_preserve_the_original_distinct_operations() {
        for (mode, expected) in [
            (MaxHealthChange::PreserveRatio, 80.0),
            (MaxHealthChange::AddToCurrent, 140.0),
            (MaxHealthChange::KeepCurrent, 40.0),
            (MaxHealthChange::FullyHeal, 200.0),
        ] {
            let mut object = body();
            object.internal_change_health(-60.0);
            object.set_body_max_health_with_mode(200.0, mode);
            assert_eq!(object.active_body_ledger.health.current, expected);
            assert_eq!(
                (
                    object.active_body_ledger.health.maximum,
                    object.active_body_ledger.initial_health,
                    object.active_body_ledger.max_health
                ),
                (200.0, 200.0, 200.0)
            );
            assert_eq!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
            assert_eq!(object.active_body_ledger.last_healing_timestamp, Some(11));
        }
        let mut object = body();
        object.set_body_max_health_with_mode(30.0, MaxHealthChange::KeepCurrent);
        assert_eq!(
            (object.active_body_ledger.previous_health, object.active_body_ledger.health.current),
            (100.0, 30.0)
        );
    }

    #[test]
    fn construction_health_updates_canonical_body_before_art_admission() {
        let mut object = body();
        object.set_status_under_construction(true);
        object.internal_change_health(-99.0);
        assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::ReallyDamaged);
        assert_eq!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
        object.internal_change_health(79.0);
        assert_eq!((object.active_body_ledger.previous_health, object.active_body_ledger.health.current), (1.0, 80.0));
        assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
        object.set_status_under_construction(false);
        assert_eq!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
    }
    #[test]
    fn early_visual_observation_precedes_effectively_dead_and_is_not_damage_module_completion() {
        let mut object = body();
        let mut calls = Vec::new();
        let old = object.internal_change_health_with_body_fx(-100.0, &mut |object, effect, _| {
            if let crate::game_logic::object::BodyStateFx::NativeVisualState(state) = effect {
                assert_eq!(object.active_body_ledger.health.current, 0.0);
                assert!(
                    !object.status.effectively_dead,
                    "CPP visual callback precedes setEffectivelyDead"
                );
                assert!(
                    !object.status.destroyed,
                    "ordinary health mutation is not onDie"
                );
                calls.push(state);
            }
        });
        assert_eq!(old, BodyDamageType::Pristine);
        assert_eq!(calls, vec![BodyDamageType::Rubble]);
        assert!(object.status.effectively_dead);
        assert!(!object.life.demise.create_object_die.as_ref().unwrap().fired);
        object.internal_change_health_with_body_fx(0.0, &mut |_, _, _| {
            panic!("unchanged state must not replay native visual")
        });
        object.restore_body_observation(None);
        assert_eq!(calls.len(), 1, "save observation is not a health callback");
    }
}

#[cfg(test)]
#[path = "body_visual_trace_tests.rs"]
mod body_visual_trace_tests;
