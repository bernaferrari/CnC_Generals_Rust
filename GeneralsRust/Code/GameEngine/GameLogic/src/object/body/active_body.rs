//! Ordinary health changes from ActiveBody.cpp. The receiving object supplies
//! the frame and source facts. No body operation needs an object registry.

use super::*;
use crate::object::armor::Armor;
use game_engine::common::bit_flags::create_armor_set_flags;
use game_engine::common::ini::ini_game_data::BodyDamageRules;
use generals_sim::armor::ArmorDefinitions;
pub use generals_sim::object::active_body::*;
use generals_sim::object::body::{BodyDamagePolicy, MaxHealthChange};
use generals_sim::object::body_damage::{
    InternalHealthChangeFacts, OrdinaryBodyDamageDecision, OrdinaryBodyDamageFacts,
    evaluate_internal_health_change, evaluate_ordinary_body_damage,
};

pub struct BodyDefinitionCatalog {
    policy: BodyDamagePolicy,
    armor: ArmorDefinitions,
}

impl BodyDefinitionCatalog {
    pub fn new(
        rules: Option<&game_engine::common::global_data::GlobalData>,
        armor: HashMap<String, Arc<ArmorTemplate>>,
        _damage_fx: HashMap<String, Arc<DamageFX>>,
    ) -> Result<Self, String> {
        let policy = match rules {
            Some(data) => BodyDamagePolicy::Receiving(BodyDamageRules::from_thresholds(
                data.physics.unit_damaged_thresh,
                data.physics.unit_really_damaged_thresh,
            )?),
            None => BodyDamagePolicy::StandaloneRetail,
        };
        let mut definitions = ArmorDefinitions::new();
        for (name, row) in armor {
            definitions.register_shared_template(&name, row);
        }
        Ok(Self {
            policy,
            armor: definitions,
        })
    }
}

#[derive(Clone, Copy)]
pub struct OwnedDamageObservation {
    pub frame: u32,
    pub is_structure: bool,
    pub incoming_source_preferred: Option<bool>,
    pub previous_source_exists: bool,
}

pub struct OwnedDamageOutcome {
    pub transition: OwnerHealthTransition,
    pub previous_health: f32,
    pub current_health: f32,
    pub max_health: f32,
    pub last_source: ObjectId,
    pub damaged: bool,
    pub applied: bool,
    pub processed: bool,
    pub start_second_life: bool,
}

#[derive(Debug, Clone)]
pub struct ActiveBody {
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
    pub fn new(data: ActiveBodyModuleData) -> Self {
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

    pub fn new_with_owner(data: ActiveBodyModuleData, _owner_id: ObjectId) -> Self {
        Self::new(data)
    }

    pub fn bind_module_data(&mut self, _data: ModuleDataHandle) {}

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

    pub(crate) fn bind_object_template_with_definitions(
        &mut self,
        template: Arc<dyn ThingTemplate>,
        definitions: Arc<BodyDefinitionCatalog>,
    ) -> BodyResult<()> {
        self.bind_armor(template.as_ref(), &definitions.armor)?;
        self.policy = definitions.policy;
        self.ledger.body_damage_state = self
            .policy
            .classify(self.ledger.health.current, self.ledger.health.maximum);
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
impl HasActiveBody for super::structure_body::StructureBody {
    fn active(&self) -> &ActiveBody {
        self.active_body()
    }
    fn active_mut(&mut self) -> &mut ActiveBody {
        self.active_body_mut()
    }
}
impl HasActiveBody for super::highlander_body::HighlanderBody {
    const HIGHLANDER: bool = true;
    fn active(&self) -> &ActiveBody {
        self.active_body()
    }
    fn active_mut(&mut self) -> &mut ActiveBody {
        self.active_body_mut()
    }
}
impl HasActiveBody for super::immortal_body::ImmortalBody {
    const FLOOR: Option<f32> = Some(1.0);
    fn active(&self) -> &ActiveBody {
        self.active_body()
    }
    fn active_mut(&mut self) -> &mut ActiveBody {
        self.active_body_mut()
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

    fn attempt_healing(&mut self, damage: &mut DamageInfo) -> BodyResult<()> {
        self.attempt_damage(damage)
    }

    fn estimate_damage(&self, input: &DamageInfoInput) -> BodyResult<f32> {
        if !input.amount.is_finite() || input.amount < 0.0 {
            return Err(BodyError::InvalidDamage(input.amount));
        }
        if self.is_indestructible()
            || self.get_health() <= 0.0
            || !crate::damage::is_health_damaging_damage(input.damage_type)
        {
            return Ok(0.0);
        }
        // ActiveBody.cpp:264-294 estimates armor before damage scalars.
        Ok(self
            .active()
            .armor
            .adjust_damage(input.damage_type, input.amount))
    }

    fn validate_owned_damage_estimate(&self) -> BodyResult<()> {
        Ok(())
    }
    fn get_health(&self) -> f32 {
        self.active().ledger.health.current
    }
    fn get_max_health(&self) -> f32 {
        self.active().ledger.health.maximum
    }
    fn get_initial_health(&self) -> f32 {
        self.active().ledger.initial_health
    }
    fn get_previous_health(&self) -> f32 {
        self.active().ledger.previous_health
    }
    fn get_subdual_damage_heal_rate(&self) -> u32 {
        self.active().ledger.subdual_heal_rate_frames
    }
    fn get_subdual_damage_heal_amount(&self) -> f32 {
        self.active().ledger.subdual_heal_amount
    }
    fn has_any_subdual_damage(&self) -> bool {
        self.get_current_subdual_damage_amount() > 0.0
    }
    fn get_current_subdual_damage_amount(&self) -> f32 {
        self.active().ledger.subdual_damage
    }
    fn get_damage_state(&self) -> BodyDamageType {
        self.active().ledger.body_damage_state
    }

    fn set_damage_state(&mut self, state: BodyDamageType) -> BodyResult<()> {
        let target = self
            .active()
            .policy
            .health_for_state(self.get_max_health(), state);
        self.internal_change_health(target - self.get_health())
    }
    fn set_aflame(&mut self, _setting: bool) -> BodyResult<()> {
        Ok(())
    }
    fn on_veterancy_level_changed(
        &mut self,
        _old: VeterancyLevel,
        _new: VeterancyLevel,
        _feedback: bool,
    ) -> BodyResult<()> {
        Ok(())
    }

    fn set_armor_set_flag(&mut self, flag: ArmorSetType) -> BodyResult<()> {
        self.active_mut().armor_flags |= 1 << flag as u8;
        Ok(())
    }
    fn clear_armor_set_flag(&mut self, flag: ArmorSetType) -> BodyResult<()> {
        self.active_mut().armor_flags &= !(1 << flag as u8);
        Ok(())
    }
    fn test_armor_set_flag(&self, flag: ArmorSetType) -> bool {
        self.active().armor_flags & (1 << flag as u8) != 0
    }

    fn get_last_damage_info(&self) -> Option<DamageInfo> {
        self.active().last_hit.clone()
    }
    fn get_last_damage_timestamp(&self) -> u32 {
        self.active()
            .ledger
            .last_damage_timestamp
            .unwrap_or(u32::MAX)
    }
    fn get_last_healing_timestamp(&self) -> u32 {
        self.active()
            .ledger
            .last_healing_timestamp
            .unwrap_or(u32::MAX)
    }
    fn get_clearable_last_attacker(&self) -> ObjectID {
        if self.active().ledger.last_damage_cleared {
            return INVALID_ID;
        }
        self.active()
            .last_hit
            .as_ref()
            .map_or(INVALID_ID, |hit| hit.input.source_id)
    }
    fn clear_last_attacker(&mut self) {
        self.active_mut().ledger.last_damage_cleared = true;
    }

    fn get_front_crushed(&self) -> bool {
        self.active().ledger.front_crushed
    }
    fn get_back_crushed(&self) -> bool {
        self.active().ledger.back_crushed
    }
    fn set_front_crushed(&mut self, crushed: bool) -> BodyResult<()> {
        self.active_mut().ledger.front_crushed = crushed;
        Ok(())
    }
    fn set_back_crushed(&mut self, crushed: bool) -> BodyResult<()> {
        self.active_mut().ledger.back_crushed = crushed;
        Ok(())
    }

    fn set_initial_health(&mut self, percent: i32) -> BodyResult<()> {
        self.internal_change_health(
            percent as f32 / 100.0 * self.get_initial_health() - self.get_health(),
        )
    }

    fn set_max_health(&mut self, max: f32, mode: MaxHealthChangeType) -> BodyResult<()> {
        if !max.is_finite() || max < 0.0 {
            return Err(BodyError::InvalidDamage(max));
        }
        let mode = match mode {
            MaxHealthChangeType::SameCurrentHealth => MaxHealthChange::KeepCurrent,
            MaxHealthChangeType::PreserveRatio if self.get_max_health() == 0.0 => {
                MaxHealthChange::KeepCurrent
            }
            MaxHealthChangeType::PreserveRatio => MaxHealthChange::PreserveRatio,
            MaxHealthChangeType::AddCurrentHealthToo => MaxHealthChange::AddToCurrent,
            MaxHealthChangeType::FullyHeal => MaxHealthChange::FullyHeal,
        };
        let ledger = &mut self.active_mut().ledger;
        ledger.initial_health = max;
        ledger.max_health = max;
        let delta = ledger.health.set_maximum(max, mode).unwrap_or(0.0);
        self.internal_change_health(delta)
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
    fn set_indestructible(&mut self, value: bool) -> BodyResult<()> {
        self.active_mut().ledger.indestructible = value;
        Ok(())
    }
    fn is_indestructible(&self) -> bool {
        self.active().ledger.indestructible
    }
    fn evaluate_visual_condition(&mut self) -> BodyResult<()> {
        Ok(())
    }
    fn update_body_particle_systems(&mut self) -> BodyResult<()> {
        Ok(())
    }
}
