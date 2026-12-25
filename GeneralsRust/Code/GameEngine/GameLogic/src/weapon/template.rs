//! Canonical leftover WeaponTemplate extracted from weapon/mod.rs.

use std::sync::{Arc, RwLock, Weak};

use crate::common::Coord3D;
use crate::common::Relationship;
use crate::common::{INVALID_ID, ObjectID, Real};
use crate::common::KindOf;
use crate::common::{Matrix3D, TurretType};
use crate::damage::{DamageType, DeathType};
use crate::effects::ObjectCreationList;
use crate::helpers::{TheGameLogic, TheObjectCreationListStore, TheThingFactory, get_game_logic_random_value};
use crate::object::collide::GameObject;
use crate::object::drawable::DrawableArcExt;
use crate::{GameLogicError, GameLogicResult};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_particle_sys::{IniParticleSys, ParticleSystemTemplate};

use generals_sim::weapon::WeaponDefinition;
use super::helpers::{INVALID_OBJECT_ID, ObjectId};
use super::masks_enums::*;
use super::store::with_weapon_store;

/// Legacy runtime handles and identity attached to authored weapon data.
#[derive(Debug, Clone)]
pub struct WeaponTemplate {
    definition: Arc<WeaponDefinition>,
    pub name_key: u32,
    pub historic_bonus_weapon: Option<Weak<WeaponTemplate>>,
    pub fire_ocl: [Option<Arc<ObjectCreationList>>; 4],
    pub projectile_detonation_ocl: [Option<Arc<ObjectCreationList>>; 4],
    pub projectile_exhaust: [Option<Arc<ParticleSystemTemplate>>; 4],
    history_identity: Arc<()>,
    next_template: Option<Box<WeaponTemplate>>,
}

impl From<WeaponDefinition> for WeaponTemplate {
    fn from(definition: WeaponDefinition) -> Self {
        Self::from_definition(Arc::new(definition))
    }
}

impl std::ops::Deref for WeaponTemplate {
    type Target = WeaponDefinition;

    fn deref(&self) -> &Self::Target {
        &self.definition
    }
}

impl std::ops::DerefMut for WeaponTemplate {
    fn deref_mut(&mut self) -> &mut Self::Target {
        Arc::make_mut(&mut self.definition)
    }
}

impl WeaponTemplate {

    fn projectile_template(&self) -> Option<Arc<dyn crate::common::ThingTemplate>> {
        let name = self.projectile_name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("NONE") {
            return None;
        }
        TheThingFactory::find_template(name)
    }

    pub fn new(name: String) -> Self {
        Self::from_definition(Arc::new(WeaponDefinition::new(name)))
    }

    pub fn from_definition(definition: Arc<WeaponDefinition>) -> Self {
        Self {
            definition,
            name_key: 0,
            historic_bonus_weapon: None,
            fire_ocl: [None, None, None, None],
            projectile_detonation_ocl: [None, None, None, None],
            projectile_exhaust: [None, None, None, None],
            history_identity: Arc::new(()),
            next_template: None,
        }
    }

    pub fn shared_definition(&self) -> Arc<WeaponDefinition> {
        Arc::clone(&self.definition)
    }

    /// Get delay between shots with bonus applied
    /// C++ Weapon.cpp line 475: WeaponTemplate::getDelayBetweenShots
    /// Uses GameLogicRandomValue for replay-deterministic randomization.
    pub fn get_delay_between_shots(&self, bonus: &WeaponBonus) -> i32 {
        self.get_delay_between_shots_using(bonus, get_game_logic_random_value)
    }

    fn get_delay_between_shots_using(
        &self,
        bonus: &WeaponBonus,
        random: impl FnOnce(i32, i32) -> i32,
    ) -> i32 {
        self.delay_between_shots(bonus, random)
    }

    /// Set the next template for inheritance
    pub fn set_next_template(&mut self, next_template: WeaponTemplate) {
        self.next_template = Some(Box::new(next_template));
    }

    /// Check if this template is an override
    pub fn is_override(&self) -> bool {
        self.next_template.is_some()
    }

    /// Get object position helper method
    fn get_object_position(&self, obj_id: ObjectId) -> GameLogicResult<Coord3D> {
        let Some(obj_arc) = TheGameLogic::find_object_by_id(obj_id) else {
            return Err(GameLogicError::InvalidObject(obj_id));
        };
        let obj_guard = obj_arc
            .read()
            .map_err(|_| GameLogicError::Threading("Failed to lock object position".to_string()))?;
        Ok(*obj_guard.get_position())
    }

    /// Get current game frame
    fn get_current_frame(&self) -> u32 {
        TheGameLogic::get_frame()
    }

    /// C++ Weapon.cpp:1169-1186 trimOldHistoricDamage — global historicDamageLimit.
    pub(super) fn history_identity(&self) -> &Arc<()> {
        &self.history_identity
    }

    /// C++ `INI::parseWeaponTemplate` for HistoricBonusWeapon.
    pub fn set_historic_bonus_weapon_name(&mut self, name: &str) {
        let name = name.split_whitespace().next().unwrap_or(name).trim();
        if name.is_empty() || name.eq_ignore_ascii_case("None") {
            self.historic_bonus_weapon_name.clear();
            self.historic_bonus_weapon = None;
        } else {
            self.historic_bonus_weapon_name = name.to_string();
        }
    }

    /// Fill HistoricBonusWeapon name from Common Weapon.ini when the Weak is empty.
    pub fn fill_historic_bonus_weapon_name(&mut self) {
        if !self.historic_bonus_weapon_name.trim().is_empty() {
            return;
        }
        if let Some(name) = common_historic_bonus_weapon_name(&self.name) {
            self.set_historic_bonus_weapon_name(&name);
        }
    }

    /// C++ Weapon.cpp estimateWeaponTemplateDamage: returns estimated damage to
    /// a victim, taking bonuses and armor into account. Does NOT consider range.
    pub fn estimate_weapon_template_damage(
        &self,
        source_obj: ObjectID,
        victim_obj: Option<ObjectID>,
        victim_pos: Option<&Coord3D>,
        bonus: &WeaponBonus,
    ) -> f32 {
        let _ = victim_pos;
        if victim_obj.is_none() && victim_pos.is_none() {
            return 0.0;
        }
        let primary_damage = self.get_primary_damage(bonus);
        let Some(victim_id) = victim_obj else {
            return primary_damage;
        };

        let source_id = if let Some(source_arc) = TheGameLogic::find_object_by_id(source_obj) {
            if let Ok(source_guard) = source_arc.read() {
                source_guard.get_id()
            } else {
                source_obj
            }
        } else {
            source_obj
        };

        let Some(victim_arc) = TheGameLogic::find_object_by_id(victim_id) else {
            return primary_damage;
        };
        let Ok(victim_guard) = victim_arc.read() else {
            return primary_damage;
        };

        self.estimate_weapon_template_damage_for_object(source_id, &victim_guard, bonus)
    }

    fn estimate_weapon_template_damage_for_object(
        &self,
        source_id: crate::common::ObjectID,
        victim_guard: &crate::object::Object,
        bonus: &WeaponBonus,
    ) -> f32 {
        let primary_damage = self.get_primary_damage(bonus);

        if let Some(special) = estimate_weapon_targetability_specials(
            self.damage_type,
            self.death_type,
            self.allow_attack_garrisoned_bldgs,
            victim_guard,
        ) {
            return special;
        }

        let damage_info = crate::damage::DamageInfoInput {
            damage_type: crate::damage::DamageType::from_u32(self.damage_type as u32),
            death_type: crate::damage::DeathType::from_u32(self.death_type as u32),
            source_id,
            amount: primary_damage,
            ..Default::default()
        };
        victim_guard.estimate_damage(&damage_info)
    }

    /// Resolve the C++ `ProjectileExhaust` particle template for this
    /// veterancy level. A missing particle definition remains absent: we keep
    /// its parsed name but never synthesize a generic particle template.
    pub fn get_projectile_exhaust(
        &self,
        level: crate::common::VeterancyLevel,
    ) -> Option<Arc<ParticleSystemTemplate>> {
        let index = level as usize;
        self.projectile_exhaust
            .get(index)
            .cloned()
            .flatten()
            .or_else(|| {
                self.projectile_exhaust_names
                    .get(index)
                    .and_then(|name| name.as_deref())
                    .and_then(|name| {
                        IniParticleSys::find_template_by_name(&AsciiString::from(name))
                    })
                    .map(Arc::new)
            })
    }
}

/// C++ WeaponTemplate::estimateWeaponTemplateDamage specials (Weapon.cpp:562-614).
fn estimate_weapon_targetability_specials(
    damage_type: DamageType,
    death_type: DeathType,
    allow_attack_garrisoned_bldgs: bool,
    victim: &crate::object::Object,
) -> Option<f32> {
    if victim.is_kind_of(KindOf::Shrubbery) {
        return Some(if death_type == DeathType::Burned {
            1.0
        } else {
            0.0
        });
    }
    if victim.is_kind_of(KindOf::Structure) && damage_type == DamageType::Sniper {
        if let Some(contain) = victim.get_contain() {
            if let Ok(guard) = contain.try_lock() {
                if guard.get_contained_count() == 0 {
                    return Some(0.0);
                }
            }
        }
    }
    if damage_type == DamageType::Surrender || allow_attack_garrisoned_bldgs {
        if let Some(contain) = victim.get_contain() {
            if let Ok(guard) = contain.try_lock() {
                if guard.get_contained_count() > 0
                    && guard.is_garrisonable()
                    && !guard.is_immune_to_clear_building_attacks()
                {
                    return Some(1.0);
                }
            }
        }
    }
    if damage_type == DamageType::Disarm {
        if victim.is_kind_of(KindOf::Mine)
            || victim.is_kind_of(KindOf::BoobyTrap)
            || victim.is_kind_of(KindOf::Demotrap)
        {
            return Some(1.0);
        }
        return Some(0.0);
    }
    if damage_type == DamageType::Deploy && !victim.is_airborne_target() {
        return Some(1.0);
    }
    None
}

/// Weapon.ini `HistoricBonusWeapon` is stored on the Common parser template
/// even when the GameLogic Weak has not been wired yet.
fn common_historic_bonus_weapon_name(owner: &str) -> Option<String> {
    // Fail closed when no CommonServices is bound (synthetic templates / unit tests):
    // the ambient Common INI lookup is optional at template-add time.
    game_engine::common::common_services::try_common_services()?;
    game_engine::common::ini::ini_weapon::initialize_weapon_store();
    let store = game_engine::common::ini::ini_weapon::get_weapon_store()?;
    let tmpl = store.find_template(&AsciiString::from(owner))?;
    let raw = tmpl.historic_bonus_weapon.as_deref()?;
    let name = raw.split_whitespace().next().unwrap_or(raw).trim();
    if name.is_empty() || name.eq_ignore_ascii_case("None") {
        None
    } else {
        Some(name.to_string())
    }
}
