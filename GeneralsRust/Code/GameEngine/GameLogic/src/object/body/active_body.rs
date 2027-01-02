//! Ordinary health changes from ActiveBody.cpp. The receiving object supplies
//! the frame and source facts. No body operation needs an object registry.

use super::*;
use crate::object::armor::Armor;
use game_engine::common::bit_flags::create_armor_set_flags;
use generals_sim::armor::ArmorDefinitions;
pub use generals_sim::object::active_body::*;
use generals_sim::object::body::BodyDamagePolicy;
use generals_sim::object::body_damage::{
    InternalHealthChangeFacts, OrdinaryBodyDamageDecision, OrdinaryBodyDamageFacts,
    evaluate_internal_health_change, evaluate_ordinary_body_damage,
};

#[derive(Debug, Clone)]
pub(crate) struct ActiveBody {
    ledger: ActiveBodyLedger,
    policy: BodyDamagePolicy,
    armor: Armor,
    default_armor: Option<AsciiString>,
    scalar: f32,
    last_hit: Option<DamageInfo>,
    armor_flags: u8,
}

impl Default for ActiveBody {
    fn default() -> Self {
        Self::new(ActiveBodyModuleData::default())
    }
}

impl ActiveBody {
    pub(crate) fn new(data: ActiveBodyModuleData) -> Self {
        let policy = BodyDamagePolicy::StandaloneRetail;
        let ledger = ActiveBodyLedger::new(
            data.initial_health,
            data.max_health,
            policy.classify(data.initial_health, data.max_health),
            data.subdual_damage_cap,
            data.subdual_damage_heal_rate,
            data.subdual_damage_heal_amount,
        );
        Self {
            ledger,
            policy,
            armor: Armor::default(),
            default_armor: data.default_armor_template,
            scalar: 1.0,
            last_hit: None,
            armor_flags: 0,
        }
    }

    pub(crate) fn new_with_owner(data: ActiveBodyModuleData, _owner_id: ObjectId) -> Self {
        Self::new(data)
    }

    fn bind_armor(
        &mut self,
        template: &dyn ThingTemplate,
        definitions: &ArmorDefinitions,
    ) -> BodyResult<()> {
        let name = template
            .find_armor_template_set(&create_armor_set_flags())
            .and_then(|set| set.armor_template_name())
            .map(String::as_str)
            .or_else(|| self.default_armor.as_ref().map(AsciiString::as_str));
        if let Some(name) =
            name.filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("NONE"))
        {
            let row = definitions
                .shared_template(name)
                .ok_or_else(|| BodyError::ArmorTemplateNotFound(name.into()))?;
            self.armor = Armor::from_template(row);
        }
        Ok(())
    }

    pub(crate) fn bind_compatibility_object_template(
        &mut self,
        template: Arc<dyn ThingTemplate>,
        world: Option<Arc<WorldServices>>,
    ) -> BodyResult<()> {
        if let Some(world) = world {
            self.bind_armor(template.as_ref(), &world.armor_definitions().read())?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn validate_native_restore_particles(&self) -> Result<(), String> {
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn is_bound_to_template_for_test(&self, _template: &Arc<dyn ThingTemplate>) -> bool {
        false
    }

    fn change_health(&mut self, delta: f32, floor: Option<f32>) -> BodyResult<()> {
        if !delta.is_finite() {
            return Err(BodyError::InvalidDamage(delta));
        }
        let ledger = &mut self.ledger;
        let change = evaluate_internal_health_change(InternalHealthChangeFacts {
            current_health: ledger.health.current,
            maximum_health: ledger.health.maximum,
            classification_maximum_health: ledger.health.maximum,
            delta,
            delta_health_floor: floor,
            current_state: ledger.body_damage_state,
            damage_thresholds: Some(self.policy.thresholds()),
            force_rubble: false,
            under_construction: false,
            is_structure: false,
        });
        ledger.previous_health = change.previous_health;
        ledger.health.current = change.new_health;
        ledger.body_damage_state = change.new_state;
        Ok(())
    }
}

// Life floors differ in where they apply. Highlander clamps incoming raw
// amounts, whereas Immortal clamps every health delta after modifiers.
trait HasActiveBody: Send + Sync {
    const HIGHLANDER: bool = false;
    const FLOOR: Option<f32> = None;
    fn active(&self) -> &ActiveBody;
    fn active_mut(&mut self) -> &mut ActiveBody;
}
impl HasActiveBody for ActiveBody {
    fn active(&self) -> &ActiveBody {
        self
    }
    fn active_mut(&mut self) -> &mut ActiveBody {
        self
    }
}

impl ActiveBody {
    fn apply(
        &mut self,
        damage: &mut DamageInfo,
        frame: u32,
        highlander: bool,
        floor: Option<f32>,
    ) -> BodyResult<()> {
        damage.sync_from_input();
        damage.output = DamageInfoOutput {
            no_effect: true,
            ..Default::default()
        };
        let kind = damage.input.damage_type;
        let mut raw = damage.input.amount;
        if !raw.is_finite() || raw < 0.0 {
            return Err(BodyError::InvalidDamage(raw));
        }
        if self.ledger.indestructible || !self.ledger.health.is_alive() {
            return Ok(());
        }
        let old_health = self.ledger.health.current;
        let healing = kind == DamageType::Healing;
        if highlander && !healing && kind != DamageType::Unresistable {
            raw = raw.min((old_health - 1.0).max(0.0));
        }
        let amount = self.armor.adjust_damage(kind, raw);
        if !amount.is_finite() {
            return Err(BodyError::InvalidDamage(amount));
        }
        let applied = if healing {
            if damage.input.kill || amount <= 0.0 {
                return Ok(());
            }
            self.change_health(amount, floor)?;
            self.ledger.last_healing_timestamp = Some(frame);
            amount
        } else {
            // Status durations, crew effects and subdual are not hit points.
            if !crate::damage::is_health_damaging_damage(kind) {
                return Err(BodyError::OperationNotSupported);
            }
            let OrdinaryBodyDamageDecision::Apply(plan) =
                evaluate_ordinary_body_damage(OrdinaryBodyDamageFacts {
                    unresistable: kind == DamageType::Unresistable,
                    armor_adjusted_amount: amount,
                    damage_scalar: self.scalar,
                    allow_modifier: true,
                    already_handled: false,
                    kill: damage.input.kill,
                    current_health: old_health,
                    indestructible: self.ledger.indestructible,
                    effectively_dead: false,
                })
            else {
                return Ok(());
            };
            self.change_health(plan.health_delta, floor)?;
            plan.amount
        };
        damage.output.actual_damage_dealt = applied;
        damage.output.actual_damage_clipped = old_health - self.ledger.health.current;
        damage.output.no_effect = false;
        damage.output.killed_target = !self.ledger.health.is_alive();

        // A source-less impact in the same or next frame must not displace a
        // known attacker. Never re-borrow the shooter to read this packet.
        let keep_attacker = !healing
            && damage.input.source_id == INVALID_ID
            && self
                .last_hit
                .as_ref()
                .is_some_and(|hit| hit.input.source_id != INVALID_ID)
            && self
                .ledger
                .last_damage_timestamp
                .is_some_and(|last| frame.wrapping_sub(last) <= 1);
        if !keep_attacker {
            self.ledger.last_damage_timestamp = Some(frame);
            self.ledger.last_damage_cleared = false;
            self.last_hit = Some(damage.clone());
        }
        Ok(())
    }
}

impl<T: HasActiveBody> BodyModuleInterface for T {
    fn attempt_damage(&mut self, damage: &mut DamageInfo) -> BodyResult<()> {
        self.active_mut()
            .apply(damage, 0, Self::HIGHLANDER, Self::FLOOR)
    }

    fn attempt_damage_with_context(
        &mut self,
        damage: &mut DamageInfo,
        context: &BodyDamageContext,
    ) -> BodyResult<()> {
        self.active_mut()
            .apply(damage, context.frame, Self::HIGHLANDER, Self::FLOOR)
    }



    fn get_health(&self) -> f32 {
        self.active().ledger.health.current
    }
    fn get_max_health(&self) -> f32 {
        self.active().ledger.health.maximum
    }
    fn get_damage_state(&self) -> BodyDamageType {
        self.active().ledger.body_damage_state
    }



    fn get_last_damage_info(&self) -> Option<DamageInfo> {
        self.active().last_hit.clone()
    }



    fn apply_damage_scalar(&mut self, scalar: f32) -> BodyResult<()> {
        let next = self.get_damage_scalar() * scalar;
        if !next.is_finite() || scalar < 0.0 {
            return Err(BodyError::InvalidDamage(scalar));
        }
        self.active_mut().scalar = next;
        Ok(())
    }
    fn get_damage_scalar(&self) -> f32 {
        self.active().scalar
    }
    fn internal_change_health(&mut self, delta: f32) -> BodyResult<()> {
        self.active_mut().change_health(delta, Self::FLOOR)
    }
}
