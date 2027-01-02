//! Canonical leftover WeaponTemplate extracted from weapon/mod.rs.

use std::sync::Arc;

use crate::effects::ObjectCreationList;
use game_engine::common::ini::ini_particle_sys::ParticleSystemTemplate;

use generals_sim::weapon::WeaponDefinition;

/// Legacy runtime handles and identity attached to authored weapon data.
#[derive(Debug, Clone)]
pub struct WeaponTemplate {
    definition: Arc<WeaponDefinition>,
    pub(crate) name_key: u32,
    pub fire_ocl: [Option<Arc<ObjectCreationList>>; 4],
    pub projectile_detonation_ocl: [Option<Arc<ObjectCreationList>>; 4],
    pub projectile_exhaust: [Option<Arc<ParticleSystemTemplate>>; 4],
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
    pub fn new(name: String) -> Self {
        Self::from_definition(Arc::new(WeaponDefinition::new(name)))
    }

    pub fn from_definition(definition: Arc<WeaponDefinition>) -> Self {
        Self {
            definition,
            name_key: 0,
            fire_ocl: [None, None, None, None],
            projectile_detonation_ocl: [None, None, None, None],
            projectile_exhaust: [None, None, None, None],
            next_template: None,
        }
    }

    pub fn shared_definition(&self) -> Arc<WeaponDefinition> {
        Arc::clone(&self.definition)
    }

    /// C++ `INI::parseWeaponTemplate` for HistoricBonusWeapon.
    pub(crate) fn set_historic_bonus_weapon_name(&mut self, name: &str) {
        let name = name.split_whitespace().next().unwrap_or(name).trim();
        if name.is_empty() || name.eq_ignore_ascii_case("None") {
            self.historic_bonus_weapon_name.clear();
        } else {
            self.historic_bonus_weapon_name = name.to_string();
        }
    }
}

