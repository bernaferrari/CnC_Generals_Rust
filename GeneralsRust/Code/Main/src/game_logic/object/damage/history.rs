use super::*;

impl Object {
    pub(super) fn stop_targeting_on_death(
        &mut self,
        frame: u32,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        self.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::callback(&mut |object, request| {
                body_fx(object, BodyStateFx::MovementStop(request), None)
            }),
        );
        self.targeting.target = None;
    }

    pub(super) fn body_health_observation(
        &self,
    ) -> crate::game_logic::host_damage_log::BodyHealthObservation {
        let body = &self.active_body_ledger;
        crate::game_logic::host_damage_log::BodyHealthObservation {
            current: body.health.current,
            maximum: if body.health.maximum > 0.0 {
                body.health.maximum
            } else {
                body.max_health.max(0.0)
            },
        }
    }

    pub(super) fn attacked_by_effect(&self) -> BodyPlayerEffect {
        BodyPlayerEffect::AttackedBy {
            victim_player: self.owner_player_id,
            selected_source: self.condition.damage.last_damage_source,
        }
    }

    pub(in crate::game_logic) fn finish_kill_pilot_after_transition(
        &mut self,
        continuation: &KillPilotContinuation,
        health_events: &mut crate::game_logic::HostHealthEvents,
        mut player_effects: impl FnMut(BodyPlayerEffect),
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        assert_eq!(self.id, continuation.victim_id);
        // A yielded event suspends before this callback tail; rebuild after its
        // synchronous OCL. No-event and standalone paths already rebuilt in
        // refresh_model_condition_bits.
        if continuation.rebuild_model_bits_after_transition {
            self.rebuild_model_condition_bits();
        }
        if continuation.action == KillPilotAction::MovingRiderChange {
            self.stop_targeting_on_death(continuation.frame, body_fx);
            health_events.record_applied_damage(
                self.id,
                if self.active_body_ledger.health.maximum > 0.0 {
                    self.active_body_ledger.health.maximum
                } else {
                    self.active_body_ledger.max_health.max(1.0)
                },
                continuation.source,
                true,
                continuation.damage_type.to_store() as u32,
                self.body_health_observation(),
            );
        }
        player_effects(BodyPlayerEffect::NeutralVehicleSniped);
        if continuation.amount > 0.0 || continuation.is_kill {
            let source_template = continuation
                .source_fx
                .as_ref()
                .map(|snapshot| snapshot.name.clone())
                .unwrap_or_default();
            self.stamp_last_damage_cpp_with_observations(
                continuation.source,
                continuation.damage_type,
                continuation.frame,
                continuation.incoming,
                continuation.previous,
                source_template,
            );
            player_effects(self.attacked_by_effect());
        }
        body_fx(
            self,
            BodyStateFx::ArmorDamage {
                damage_type: continuation.fx_type,
                actual_damage: if continuation.is_kill {
                    self.active_body_ledger.health.current
                } else {
                    continuation.amount.max(0.0)
                },
                frame: continuation.frame,
            },
            continuation.source_fx.as_ref(),
        );
    }

    /// C++ ActiveBody.cpp:501-572 lastDamageInfo: amount>0 or kill, after armor.
    /// Same-or-next-frame overwrites only if new source exists and (old is gone
    /// or new is VEHICLE/INFANTRY/faction structure).
    pub(super) fn stamp_last_damage_cpp(
        &mut self,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        frame: u32,
        context: &DamageHitContext,
    ) {
        let (incoming, previous) = context.last_damage_observations();
        let source_template = context
            .source()
            .map(|snapshot| snapshot.name.clone())
            .unwrap_or_default();
        self.stamp_last_damage_cpp_with_observations(
            source,
            damage_type,
            frame,
            incoming,
            previous,
            source_template,
        );
        // Weapon.cpp sets m_sourcePlayerMask before projectile→launcher rewrite.
        // Refresh every impact so Object.cpp radar gating never re-reads sourceID.
        self.condition.damage.last_damage_source_player_mask = context.source_player_mask();
    }

    fn stamp_last_damage_cpp_with_observations(
        &mut self,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        frame: u32,
        incoming: LastDamageSourceObservation,
        previous: LastDamageSourceObservation,
        source_template: String,
    ) {
        // CPP initializes m_lastDamageTimestamp to UINT_MAX. None represents
        // that initial/unknown older-save state without inventing a frame.
        let timestamp = self
            .active_body_ledger
            .last_damage_timestamp
            .unwrap_or(u32::MAX);
        let same_or_next = timestamp == frame || timestamp == frame.wrapping_sub(1);
        // CPP copies the entire DamageInfo only on this branch. A raw source
        // ID and a lethal result cannot stand in for current source identity.
        if !same_or_next || (incoming.exists && (!previous.exists || incoming.preferred)) {
            self.active_body_ledger.last_damage_info_type = Some(damage_type);
            self.condition.damage.last_damage_source = source;
            self.condition.damage.last_damage_source_template = source_template;
            self.active_body_ledger.last_damage_cleared = false;
            self.active_body_ledger.last_damage_timestamp = Some(frame);
        }
    }
}
