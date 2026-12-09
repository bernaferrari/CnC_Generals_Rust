//! Receiving weapon definitions shared by worlds using the same startup content.

use std::collections::{HashMap, hash_map::Entry};
use std::fmt;
use std::sync::Arc;

use super::{
    Weapon, WeaponDefinition, WeaponDefinitionLoadType, apply_weapon_ini_with_masters,
};

/// Frozen weapon definitions for one base or map content selection.
#[derive(Clone, Debug, Default)]
pub struct WeaponCatalog {
    /// Master definitions corresponding to C++ `WeaponStore::m_weaponTemplateVector`.
    /// Each `CreateOverrides` block re-copies the master entry instead of stacking
    /// onto an earlier override (`Weapon.cpp:1546-1586, 1686-1690`).
    masters: Arc<HashMap<String, Arc<WeaponDefinition>>>,
    definitions: Arc<HashMap<String, Arc<WeaponDefinition>>>,
}

impl WeaponCatalog {
    fn validate_named_definitions<T: Into<Arc<WeaponDefinition>>>(
        definitions: impl IntoIterator<Item = (String, T)>,
    ) -> Result<HashMap<String, Arc<WeaponDefinition>>, WeaponCatalogError> {
        let mut catalog = HashMap::new();
        for (name, definition) in definitions {
            let definition = definition.into();
            let name = name.trim();
            if name.is_empty() || !name.eq_ignore_ascii_case(definition.name.trim()) {
                return Err(WeaponCatalogError::InvalidIdentity);
            }
            if !definition.has_finite_simulation_values() {
                return Err(WeaponCatalogError::NonFiniteValue);
            }
            match catalog.entry(name.to_ascii_lowercase()) {
                Entry::Occupied(_) => return Err(WeaponCatalogError::DuplicateIdentity),
                Entry::Vacant(entry) => entry.insert(definition),
            };
        }
        Ok(catalog)
    }

    pub fn from_named_definitions<T: Into<Arc<WeaponDefinition>>>(
        definitions: impl IntoIterator<Item = (String, T)>,
    ) -> Result<Self, WeaponCatalogError> {
        let catalog = Arc::new(Self::validate_named_definitions(definitions)?);
        Ok(Self {
            masters: Arc::clone(&catalog),
            definitions: catalog,
        })
    }

    /// Load ordered base or override sources and freeze the validated definitions.
    pub fn from_ini_sources<'a>(
        sources: impl IntoIterator<Item = (&'a str, WeaponDefinitionLoadType)>,
    ) -> Result<Self, WeaponCatalogError> {
        let mut masters = HashMap::<String, Arc<WeaponDefinition>>::new();
        let mut definitions = HashMap::<String, Arc<WeaponDefinition>>::new();
        for (text, mode) in sources {
            apply_weapon_ini_with_masters(&mut masters, &mut definitions, text, mode, |_| {});
        }
        let validated_definitions = Self::validate_named_definitions(definitions)?;
        let validated_masters = Self::validate_named_definitions(masters)?;
        Ok(Self {
            masters: Arc::new(validated_masters),
            definitions: Arc::new(validated_definitions),
        })
    }

    /// Build a receiving map catalog. Unchanged weapons retain their shared
    /// definitions. A parse or validation rejection leaves the base available.
    pub fn with_overrides(
        &self,
        sources: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Result<Self, WeaponCatalogError> {
        let mut masters = (*self.masters).clone();
        let mut definitions = (*self.definitions).clone();
        for text in sources {
            apply_weapon_ini_with_masters(
                &mut masters,
                &mut definitions,
                text.as_ref(),
                WeaponDefinitionLoadType::CreateOverrides,
                |_| {},
            );
        }
        let validated_definitions = Self::validate_named_definitions(definitions)?;
        let validated_masters = Self::validate_named_definitions(masters)?;
        Ok(Self {
            masters: Arc::new(validated_masters),
            definitions: Arc::new(validated_definitions),
        })
    }

    pub fn get(&self, normalized_name: &str) -> Option<&Arc<WeaponDefinition>> {
        self.definitions.get(normalized_name)
    }

    /// Borrow a definition by its authored Weapon.ini identity.
    pub fn get_by_name(&self, name: &str) -> Option<&WeaponDefinition> {
        self.get_shared_by_name(name).map(Arc::as_ref)
    }

    /// Borrow the shared definition for a shot that may reenter its world.
    pub fn get_shared_by_name(&self, name: &str) -> Option<&Arc<WeaponDefinition>> {
        let name = name.trim();
        if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
            self.get(&name.to_ascii_lowercase())
        } else {
            self.get(name)
        }
    }

    /// Create a fresh weapon from an admitted named definition.
    pub fn instantiate(&self, name: &str) -> Option<Weapon> {
        self.get_by_name(name).map(Weapon::from_definition)
    }

    pub fn contains_key(&self, normalized_name: &str) -> bool {
        self.definitions.contains_key(normalized_name)
    }

    /// Build an unpublished draft before applying ordered Map.ini and Solo.ini rows.
    pub fn override_draft(&self) -> HashMap<String, WeaponDefinition> {
        self.definitions
            .iter()
            .map(|(name, definition)| (name.clone(), (**definition).clone()))
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponCatalogError {
    InvalidIdentity,
    DuplicateIdentity,
    NonFiniteValue,
}

impl fmt::Display for WeaponCatalogError {
    fn fmt(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt.write_str(match self {
            Self::InvalidIdentity => "weapon snapshot has an invalid canonical identity",
            Self::DuplicateIdentity => "weapon snapshot has duplicate effective identities",
            Self::NonFiniteValue => "weapon snapshot has non-finite simulation values",
        })
    }
}

impl std::error::Error for WeaponCatalogError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_overrides_share_unchanged_definitions_and_isolate_changed_ones() {
        let base = WeaponCatalog::from_ini_sources([(
            "Weapon TankGun\nPrimaryDamage = 22\nAttackRange = 120\nEnd\n\
             Weapon InfantryGun\nPrimaryDamage = 3\nEnd",
            WeaponDefinitionLoadType::Normal,
        )])
        .unwrap();
        let first_map = base
            .with_overrides(["Weapon tankgun\nPrimaryDamage = 18\nEnd"])
            .unwrap();
        let second_map = base
            .with_overrides(["Weapon TankGun\nPrimaryDamage = 35\nEnd"])
            .unwrap();
        let first = first_map.get("tankgun").unwrap();
        let second = second_map.get("tankgun").unwrap();
        let original = base.get("tankgun").unwrap();
        assert_eq!(
            (
                original.primary_damage,
                first.primary_damage,
                second.primary_damage
            ),
            (22.0, 18.0, 35.0)
        );
        assert_eq!(first.attack_range, original.attack_range);
        assert!(!Arc::ptr_eq(first, original));
        assert!(Arc::ptr_eq(
            base.get("infantrygun").unwrap(),
            first_map.get("infantrygun").unwrap(),
        ));
        assert!(matches!(
            base.with_overrides(["Weapon TankGun\nPrimaryDamage = NaN\nEnd"]),
            Err(WeaponCatalogError::NonFiniteValue)
        ));
        assert_eq!(base.get("tankgun").unwrap().primary_damage, 22.0);
    }

    #[test]
    fn repeated_weapon_overrides_recopy_master_instead_of_stacking() {
        // C++ Weapon.cpp:1546-1586, 1686-1690: every override copies the master
        // from m_weaponTemplateVector; fields changed only in an earlier override
        // do not survive a later override of the same weapon.
        let base = WeaponCatalog::from_ini_sources([(
            "Weapon TankGun\nPrimaryDamage = 22\nAttackRange = 120\nMinimumAttackRange = 10\nEnd\n",
            WeaponDefinitionLoadType::Normal,
        )])
        .unwrap();

        // Across two override sources (e.g. Map.ini then Solo.ini).
        let multi_file = base
            .with_overrides([
                "Weapon TankGun\nPrimaryDamage = 55\nEnd\n",
                "Weapon TankGun\nAttackRange = 200\nEnd\n",
            ])
            .unwrap();
        let weapon = multi_file.get("tankgun").unwrap();
        assert_eq!(weapon.primary_damage, 22.0);
        assert_eq!(weapon.attack_range, 200.0);
        assert_eq!(weapon.minimum_attack_range, 10.0);

        // Two override blocks inside a single INI source.
        let single_file = base
            .with_overrides([
                "Weapon TankGun\nPrimaryDamage = 55\nEnd\nWeapon TankGun\nAttackRange = 200\nEnd\n",
            ])
            .unwrap();
        let weapon = single_file.get("tankgun").unwrap();
        assert_eq!(weapon.primary_damage, 22.0);
        assert_eq!(weapon.attack_range, 200.0);

        // Chained with_overrides calls also re-copy the original master.
        let chained = base
            .with_overrides(["Weapon TankGun\nPrimaryDamage = 55\nEnd\n"])
            .unwrap()
            .with_overrides(["Weapon TankGun\nAttackRange = 200\nEnd\n"])
            .unwrap();
        let weapon = chained.get("tankgun").unwrap();
        assert_eq!(weapon.primary_damage, 22.0);
        assert_eq!(weapon.attack_range, 200.0);

        // A brand-new weapon first defined under CreateOverrides becomes its own
        // master (C++ Weapon.cpp:1701 newWeaponTemplate); later overrides copy it.
        let map_only = base
            .with_overrides([
                "Weapon MapLaser\nPrimaryDamage = 15\nAttackRange = 90\nEnd\n",
                "Weapon MapLaser\nPrimaryDamage = 40\nEnd\n",
                "Weapon MapLaser\nAttackRange = 180\nEnd\n",
            ])
            .unwrap();
        let laser = map_only.get("maplaser").unwrap();
        assert_eq!(laser.primary_damage, 15.0);
        assert_eq!(laser.attack_range, 180.0);
    }
}
