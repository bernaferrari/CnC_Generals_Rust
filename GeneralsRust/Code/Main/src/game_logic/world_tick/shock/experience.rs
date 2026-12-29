//! Experience admission, attribution and kill rewards.
use super::*;

impl GameLogic {
    /// C++ ExperienceTracker::addExperiencePoints sink + trainable gate.
    pub fn award_experience(&mut self, recipient_id: ObjectId, amount: f32) {
        self.award_experience_with_effects_and_interpreter(
            recipient_id,
            amount,
            None,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("standalone experience award must complete");
    }

    pub(crate) fn award_experience_with_effects_and_interpreter(
        &mut self,
        recipient_id: ObjectId,
        amount: f32,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.award_experience_with_scaling(recipient_id, amount, true, interpreter, effects)
    }

    pub(in crate::game_logic) fn award_unscaled_experience_with_effects(
        &mut self,
        recipient_id: ObjectId,
        amount: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.award_experience_with_scaling(recipient_id, amount, false, None, effects)
    }

    fn award_experience_with_scaling(
        &mut self,
        recipient_id: ObjectId,
        amount: f32,
        scale_for_bonus: bool,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if amount <= 0.0 || !amount.is_finite() {
            return Ok(());
        }
        let Some(obj) = self.objects.lookup(&recipient_id) else {
            return Ok(());
        };
        if !obj.is_accepting_experience_points() {
            return Ok(());
        }
        // C++ forwards `experienceGain * m_experienceScalar` to the sink, then
        // the sink may scale again. Untrainable objects without an explicit
        // sink do not accept XP (no implicit producer_id).
        let source_scalar = if obj.veterancy.experience_scalar.is_finite() {
            obj.veterancy.experience_scalar
        } else {
            1.0
        };
        // Sim owns the forwarding arithmetic: the source scalar multiplies
        // unconditionally before the sink re-applies its own scaling.
        let dest = generals_sim::object::veterancy::sink_forward_target(
            recipient_id,
            obj.veterancy.experience_sink,
            |sid| self.objects.contains_key(&sid),
        );
        let (dest_id, forwarded) = if let Some(sink_id) = dest {
            (
                sink_id,
                generals_sim::object::veterancy::forwarded_sink_amount(amount, source_scalar),
            )
        } else {
            // C++ ExperienceTracker::addExperiencePoints(Int experienceGain, ...)
            // truncates at the call boundary even for unscaled awards.
            (recipient_id, amount.trunc())
        };
        let transition = self
            .objects
            .get_mut(&dest_id)
            .and_then(|object| object.commit_experience_gain_for_world(forwarded, scale_for_bonus));
        if let Some((previous, level)) = transition {
            self.finish_experience_rank_change_with_upgrade_callback(
                dest_id,
                previous,
                level,
                interpreter,
                effects,
            )?;
        }
        Ok(())
    }

    /// C++ Object::scoreTheKill unit XP for residual apply / capture paths.
    #[cfg(test)]
    pub(crate) fn award_score_the_kill_experience(
        &mut self,
        killer_id: ObjectId,
        victim_id: ObjectId,
    ) {
        self.award_score_the_kill_experience_with_effects_and_interpreter(
            killer_id,
            victim_id,
            None,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("compatibility kill XP award must complete");
    }

    pub(crate) fn award_score_the_kill_experience_with_effects_and_interpreter(
        &mut self,
        killer_id: ObjectId,
        victim_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(victim) = self.objects.lookup(&victim_id) else {
            return Ok(());
        };
        if victim.is_alive() && victim.active_body_ledger.health.current > 0.0 && !victim.status.destroyed {
            return Ok(());
        }
        self.score_the_kill_experience_with_effects_and_interpreter(
            killer_id,
            victim_id,
            interpreter,
            effects,
        )
    }

    /// Explicit CPP Object::scoreTheKill may precede Body death, as in
    /// AIRappelState. Ordinary combat admission keeps its dead-victim gate.
    pub(crate) fn score_the_kill_experience(&mut self, killer_id: ObjectId, victim_id: ObjectId) {
        self.score_the_kill_experience_with_effects_and_interpreter(
            killer_id,
            victim_id,
            None,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("compatibility score-the-kill XP must complete");
    }

    pub(crate) fn score_the_kill_experience_with_effects_and_interpreter(
        &mut self,
        killer_id: ObjectId,
        victim_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::kill_credit::KillScorePhase;
        let Some((victim_score_ready, victim_birth)) =
            self.objects.lookup(&victim_id).map(|victim| {
                (
                    victim.life.demise.kill_score_phase == KillScorePhase::Ready,
                    std::sync::Arc::downgrade(&victim.display.visual_draw_identity_token),
                )
            })
        else {
            return Ok(());
        };
        if !victim_score_ready {
            return Ok(());
        }
        if let Some(victim) = self.objects.get_mut(&victim_id) {
            victim.life.demise.kill_score_phase = KillScorePhase::Running;
        }
        self.record_owned_score_the_kill(killer_id, victim_id);
        // Preserve the independently persisted historical XP receipt. It must
        // never be reinterpreted as proof that full Player scoring occurred.
        let award = self
            .objects
            .lookup(&victim_id)
            .filter(|victim| {
                victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &victim.display.visual_draw_identity_token,
                ))
            })
            .and_then(|victim| {
                (!victim.active_body_ledger.kill_experience_awarded).then_some(victim.kill_experience_value())
            });
        if let Some(xp) = award {
            if let Some(victim) = self.objects.get_mut(&victim_id).filter(|victim| {
                victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &victim.display.visual_draw_identity_token,
                ))
            }) {
                victim.active_body_ledger.kill_experience_awarded = true;
            }
            if self.kill_awards_unit_experience(killer_id, victim_id) {
                self.award_experience_with_effects_and_interpreter(
                    killer_id,
                    xp,
                    interpreter,
                    effects,
                )?;
            }
        }
        if let Some(victim) = self.objects.get_mut(&victim_id).filter(|victim| {
            victim_birth.ptr_eq(&std::sync::Arc::downgrade(
                &victim.display.visual_draw_identity_token,
            ))
        }) {
            victim.life.demise.kill_score_phase = KillScorePhase::Complete;
        }
        Ok(())
    }

    /// C++ Object::scoreTheKill + getExperienceValue: only ENEMIES, not own/allies.
    /// Also skips non-playable sides and KINDOF_IGNORED_IN_GUI (Object.cpp:2898-2905).
    fn kill_awards_unit_experience(&self, killer_id: ObjectId, victim_id: ObjectId) -> bool {
        use game_engine::common::game_common::Relationship;
        let Some(killer) = self.objects.lookup(&killer_id) else {
            return false;
        };
        let Some(victim) = self.objects.lookup(&victim_id) else {
            return false;
        };
        let killer_owner = self.player_owner_for_host_object(killer);
        let victim_owner = self.player_owner_for_host_object(victim);
        self.score_the_kill_victim_counts(victim)
            && !(killer_owner.is_some() && killer_owner == victim_owner)
            && self.object_relationship(killer, victim) == Relationship::Enemies
    }
}
