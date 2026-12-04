//! Science definitions used by sessions without a receiving content catalog.

use super::{fallback_purchase_point_cost, fallback_science};
use game_engine::common::{ini::ini_science as ini, name_key_generator::NameKeyNamespace, rts};
use std::collections::HashSet;

/// A borrowed view over the driving world's fallback definitions.
pub struct FallbackScienceCatalog<'a> {
    ini: &'a ini::ScienceStore,
    rts: &'a rts::ScienceStore,
    names: &'a NameKeyNamespace,
}

impl<'a> FallbackScienceCatalog<'a> {
    pub fn new(
        ini: &'a ini::ScienceStore,
        rts: &'a rts::ScienceStore,
        names: &'a NameKeyNamespace,
    ) -> Self {
        Self { ini, rts, names }
    }

    /// C++ Player::isCapableOfPurchasingScience after checking availability.
    /// The input name is already normalized by the caller.
    pub fn purchase_cost(
        &self,
        unlocked: &HashSet<String>,
        points: i32,
        name: &str,
    ) -> Option<i32> {
        if name.is_empty() || unlocked.iter().any(|owned| same_name(owned, name)) {
            return None;
        }
        let cost = self.point_cost(name)?;
        (cost > 0 && cost <= points && self.prerequisites_met(unlocked, name)).then_some(cost)
    }

    fn point_cost(&self, name: &str) -> Option<i32> {
        if let Some(id) = self.ini.get_science_from_internal_name(name) {
            return Some(self.ini.get_science_purchase_cost(id));
        }
        let id = self.rts.science_id_in_namespace(name, self.names);
        if id != rts::SCIENCE_INVALID {
            return Some(self.rts.get_science_purchase_cost(id));
        }
        fallback_purchase_point_cost(name)
    }

    /// C++ ScienceStore::playerHasPrereqsForScience.
    fn prerequisites_met(&self, unlocked: &HashSet<String>, name: &str) -> bool {
        let has = |required: &str| {
            required.is_empty() || unlocked.iter().any(|owned| same_name(owned, required))
        };
        if let Some(row) = self
            .ini
            .get_science_from_internal_name(name)
            .and_then(|id| self.ini.find_science_info(id))
        {
            return row
                .prereq_sciences
                .iter()
                .filter_map(|&id| self.ini.get_internal_name_for_science(id))
                .all(|required| has(required.as_str()));
        }
        let id = self.rts.science_id_in_namespace(name, self.names);
        if let Some(row) = self.rts.find_science_info(id) {
            return row
                .prereq_sciences
                .iter()
                .all(|&id| has(self.rts.get_internal_name_for_science(id).as_str()));
        }
        fallback_science(name).is_some_and(|row| row.prerequisites.into_iter().all(has))
    }

    /// C++ ScienceStore::isScienceGrantable rejects unknown definitions.
    pub fn is_grantable(&self, name: &str) -> bool {
        let id = self.rts.science_id_in_namespace(name, self.names);
        if id != rts::SCIENCE_INVALID {
            return self.rts.is_science_grantable(id);
        }
        if let Some(id) = self.ini.get_science_from_internal_name(name) {
            return self.ini.is_science_grantable(id);
        }
        fallback_science(name).is_some_and(|row| row.grantable)
    }

    /// ID used by the legacy ControlBar projection for a known definition.
    pub fn science_id(&self, name: &str) -> Option<rts::ScienceType> {
        let id = self.rts.science_id_in_namespace(name, self.names);
        if id != rts::SCIENCE_INVALID {
            return Some(id);
        }
        self.ini.get_science_from_internal_name(name).map(|id| id.0)
    }
}

fn same_name(left: &str, right: &str) -> bool {
    left.bytes()
        .map(|b| {
            if b == b'-' {
                b'_'
            } else {
                b.to_ascii_lowercase()
            }
        })
        .eq(right.bytes().map(|b| {
            if b == b'-' {
                b'_'
            } else {
                b.to_ascii_lowercase()
            }
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_catalogs() -> (ini::ScienceStore, rts::ScienceStore) {
        (ini::ScienceStore::new(), rts::ScienceStore::new_owned())
    }

    #[test]
    fn missing_science_ini_row_is_fail_closed() {
        let (ini, rts) = empty_catalogs();
        let names = NameKeyNamespace::default();
        let catalog = FallbackScienceCatalog::new(&ini, &rts, &names);
        // C++ Science.cpp:220-222 + 271-273: unknown science cost 0, prereqs false.
        assert_eq!(catalog.point_cost("SCIENCE_DefinitelyNotInIni"), Some(0));
        let unlocked = std::collections::HashSet::new();
        assert!(!catalog.prerequisites_met(&unlocked, "SCIENCE_DefinitelyNotInIni"));
        assert!(
            catalog
                .purchase_cost(&unlocked, 99, "SCIENCE_DefinitelyNotInIni")
                .is_none()
        );
    }

    #[test]
    fn artillery_barrage3_requires_chain_not_rank1() {
        let (ini, rts) = empty_catalogs();
        let names = NameKeyNamespace::default();
        let catalog = FallbackScienceCatalog::new(&ini, &rts, &names);
        // C++ Player.cpp:2611-2635 — ArtilleryBarrage3 needs Barrage2 + Rank3.
        let mut unlocked = std::collections::HashSet::new();
        unlocked.insert("SCIENCE_CHINA".into());
        unlocked.insert("SCIENCE_Rank1".into());
        assert!(
            catalog
                .purchase_cost(&unlocked, 5, "SCIENCE_ArtilleryBarrage3")
                .is_none()
        );
        unlocked.insert("SCIENCE_ArtilleryBarrage1".into());
        unlocked.insert("SCIENCE_ArtilleryBarrage2".into());
        unlocked.insert("SCIENCE_Rank3".into());
        assert!(
            catalog
                .purchase_cost(&unlocked, 1, "SCIENCE_ArtilleryBarrage3")
                .is_some()
        );
    }

    #[test]
    fn fallback_cash_bounty_requires_positive_cost_and_prerequisites() {
        let (ini, rts) = empty_catalogs();
        let names = NameKeyNamespace::default();
        let catalog = FallbackScienceCatalog::new(&ini, &rts, &names);
        let mut unlocked = HashSet::from(["SCIENCE_GLA".into()]);
        assert_eq!(catalog.point_cost("SCIENCE_Rank1"), Some(0));
        assert_eq!(catalog.point_cost("SCIENCE_CashBounty1"), Some(1));
        assert!(
            catalog
                .purchase_cost(&unlocked, 1, "SCIENCE_CashBounty1")
                .is_none()
        );
        unlocked.insert("SCIENCE_Rank3".into());
        assert!(
            catalog
                .purchase_cost(&unlocked, 1, "SCIENCE_CashBounty1")
                .is_some()
        );
    }
}
