//! Source-order stealth reveal response.
use super::*;

impl GameLogic {
    /// C++ `StealthUpdate::markAsDetected` (`StealthUpdate.cpp:892-910`) +
    /// `setWakeupIfInRange` / `wakeUpAndAttemptToTarget`.
    ///
    /// Object has no world access, so the idle-enemy walk lives here. Only a
    /// StealthUpdate whose owner authors `OrderIdleEnemiesToAttackMeUponReveal`
    /// wakes enemies. Idle enemy AI in vision gets `m_nextMoodCheckTime = now`
    /// so same-frame mood acquire can fire.
    pub(crate) fn order_idle_enemies_to_attack_on_reveal(&mut self, victim_id: ObjectId) {
        if !self
            .stealth_owner_rules(victim_id)
            .is_some_and(|rules| rules.order_idle_enemies_to_attack)
        {
            return;
        }
        let Some(victim) = self.objects.get(&victim_id) else {
            return;
        };
        let v_team = victim.team;
        let v_owner = victim.owner_player_id;
        let v_pos = victim.get_position();
        let now = self.timing.frame;

        let idle_in_vision: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(&id, o)| {
                if id == victim_id || !o.is_alive() {
                    return None;
                }
                // C++ `setWakeupIfInRange` requires `getAI()`.
                if matches!(o.identity.object_type, ObjectType::Projectile) {
                    return None;
                }
                // C++ Object::getRelationship (Object.cpp:1548-1568) falls through
                // to the controlling players' team relationship: two living
                // players on different non-neutral teams are ENEMIES even when
                // the lobby carries no explicit playerEnemies row. A strict
                // player-map NEUTRAL must not hard-reject the wake.
                let mut enemy = match (o.owner_player_id, v_owner) {
                    (Some(a), Some(b)) => {
                        self.player_relationship(a, b) == game_engine::common::game_common::Relationship::Enemies
                    }
                    _ => o.team != v_team && o.team != Team::Neutral && v_team != Team::Neutral,
                };
                if !enemy
                    && o.owner_player_id.is_some()
                    && v_owner.is_some()
                    && o.team != Team::Neutral
                    && v_team != Team::Neutral
                    && o.team != v_team
                {
                    enemy = true;
                }
                if !enemy {
                    return None;
                }
                let vision = if o.sensors.vision.vision_range > 0.0 {
                    o.sensors.vision.vision_range
                } else {
                    o.get_template().vision.sight_range.max(0.0)
                };
                if vision <= 0.0 || o.get_position().distance(v_pos) > vision {
                    return None;
                }
                // C++ `wakeUpAndAttemptToTarget` no-ops unless idle.
                let idle = matches!(o.ai_state(), AIState::Idle) && o.targeting.target.is_none();
                idle.then_some(id)
            })
            .collect();

        for eid in idle_in_vision {
            // C++ `wakeUpAndAttemptToTarget` (AIUpdate.cpp:4428-4437) does NOT
            // force-target: it only sets `m_nextMoodCheckTime = now + random
            // offset`, then normal mood/auto-acquire decides engagement.
            if let Some(enemy) = self.objects.get_mut(&eid) {
                enemy.orders.next_mood_check_time = now;
                enemy.orders.randomly_offset_mood_check = true;
            }
        }
    }
}
