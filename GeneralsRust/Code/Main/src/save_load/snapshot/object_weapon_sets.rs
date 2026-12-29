//! Object-owned weapon and armor selection plus the active RiderChange binding.

use crate::game_logic::Object;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::rider_change::RiderChangeState;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ObjectWeaponSetSnapshot {
    pub(crate) weapon_condition_flags: u32,
    pub(crate) drawable_model_conditions: u128,
    pub(crate) armor_crate_upgrade: u8,
    pub(crate) armor_set_player_upgrade: bool,
    pub(crate) weapon_bonus_veteran: bool,
    pub(crate) weapon_bonus_elite: bool,
    pub(crate) weapon_bonus_hero: bool,
    pub(crate) weapon_bonus_player_upgrade: bool,
    pub(crate) rider_change: RiderChangeState,
    pub(crate) combat_cycle_rider: u8,
}

impl ObjectWeaponSetSnapshot {
    pub(crate) fn capture(object: &Object) -> Self {
        Self {
            weapon_condition_flags: object.weapon_condition_flags(),
            drawable_model_conditions: object.model_condition_bits,
            armor_crate_upgrade: object.armament.upgrades.armor_crate_upgrade,
            armor_set_player_upgrade: object.armament.upgrades.armor_set_player_upgrade,
            weapon_bonus_veteran: object.armament.upgrades.weapon_bonus_veteran,
            weapon_bonus_elite: object.armament.upgrades.weapon_bonus_elite,
            weapon_bonus_hero: object.armament.upgrades.weapon_bonus_hero,
            weapon_bonus_player_upgrade: object.armament.upgrades.weapon_bonus_player_upgrade,
            // RiderChangeContain::xfer omits the constructor's scuttle timer.
            rider_change: RiderChangeState {
                scuttled_on_frame: 0,
                ..(*object.rider_change).clone()
            },
            combat_cycle_rider: object.transit.passengers.combat_cycle_rider,
        }
    }

    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        if self.armor_crate_upgrade > 2 || self.rider_change.scuttled_on_frame != 0 {
            return Err(SaveLoadError::Corrupted(
                "invalid object weapon set state".into(),
            ));
        }
        Ok(())
    }

    pub(super) fn apply(&self, object: &mut Object) {
        object.restore_weapon_condition_flags(self.weapon_condition_flags);
        object.armament.upgrades.armor_crate_upgrade = self.armor_crate_upgrade;
        object.set_armor_set_player_upgrade(self.armor_set_player_upgrade);
        object.armament.upgrades.weapon_bonus_veteran = self.weapon_bonus_veteran;
        object.armament.upgrades.weapon_bonus_elite = self.weapon_bonus_elite;
        object.armament.upgrades.weapon_bonus_hero = self.weapon_bonus_hero;
        object.armament.upgrades.weapon_bonus_player_upgrade = self.weapon_bonus_player_upgrade;
        object.rider_change = RiderChangeState {
            scuttled_on_frame: object.rider_change.scuttled_on_frame,
            ..self.rider_change.clone()
        }
        .into();
        object.transit.passengers.combat_cycle_rider = self.combat_cycle_rider;

        const CRATE_UPGRADES: [&str; 2] =
            ["ARMORSET_CRATEUPGRADE_ONE", "ARMORSET_CRATEUPGRADE_TWO"];
        for (index, token) in CRATE_UPGRADES.into_iter().enumerate() {
            if usize::from(self.armor_crate_upgrade) == index + 1 {
                object.armament.upgrades.applied_upgrades.insert(token.to_owned());
            } else {
                object.armament.upgrades.applied_upgrades.remove(token);
            }
        }
        object.validate_armor_and_damage_fx();
    }
}

#[cfg(test)]
mod tests {
    use crate::game_logic::GameLogic;
    use crate::game_logic::{Player, Team, ThingTemplate, VeterancyLevel};
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_crate_and_veterancy_weapon_set_flags() {
        let mut source = GameLogic::new();
        source.definitions.templates.insert(
            "GLATechnical".to_string(),
            ThingTemplate::new("GLATechnical"),
        );
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let tech_id = source
            .create_object("GLATechnical", Team::GLA, Vec3::new(12.0, 0.0, 8.0))
            .expect("technical");
        {
            let tech = source.host_object_mut(tech_id).expect("technical");
            tech.apply_salvage_weapon_upgrade(0);
            tech.set_weapon_condition_at_frame(5, true, 0);
            tech.apply_salvage_armor_upgrade();
            tech.veterancy.experience.level = VeterancyLevel::Elite;
            tech.set_weapon_condition_at_frame(1, true, 0);
            tech.armament.upgrades.weapon_bonus_elite = true;
            tech.set_weapon_condition_at_frame(3, true, 0);
            tech.armament.upgrades.weapon_bonus_player_upgrade = true;
            tech.set_weapon_condition_at_frame(7, true, 0);
            tech.set_weapon_condition_at_frame(6, true, 0);
            tech.set_weapon_condition_at_frame(8, true, 0);
            tech.set_rider_weapon_condition_at_frame(Some("WEAPON_RIDER2"), 0);
            let rider1 =
                crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(
                    "RIDER1",
                )
                .unwrap();
            tech.rider_change.model_condition_mask = 1u128 << rider1;
            tech.model_condition_bits |= 1u128 << rider1;
            tech.rider_change.active_slot = Some(2);
            tech.transit.passengers.combat_cycle_rider = 2;
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        restored.definitions.templates = source.definitions.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(tech_id).expect("restored technical");
        assert_eq!(loaded.weapon_crate_upgrade(), 2);
        assert!(loaded.test_weapon_condition(4));
        assert!(loaded.test_weapon_condition(5));
        assert_eq!(
            loaded.armament.upgrades.armor_crate_upgrade, 1,
            "ARMORSET_CRATEUPGRADE_ONE must survive load"
        );
        assert!(
            loaded.test_weapon_condition(1),
            "WEAPONSET_ELITE must survive load"
        );
        assert!(
            loaded.armament.upgrades.weapon_bonus_elite,
            "WEAPONBONUSCONDITION_ELITE must survive load"
        );
        assert!(!loaded.test_weapon_condition(0));
        assert!(!loaded.test_weapon_condition(2));
        assert!(loaded.test_weapon_condition(3));
        assert!(loaded.armament.upgrades.weapon_bonus_player_upgrade);
        assert!(loaded.test_weapon_condition(7));
        assert!(loaded.test_weapon_condition(6));
        assert!(loaded.test_weapon_condition(8));
        assert!(loaded.test_weapon_condition(10));
        assert_ne!(
            loaded.model_condition_bits & loaded.rider_change.model_condition_mask,
            0
        );
        assert_eq!(
            loaded.rider_change.weapon_set.as_deref(),
            Some("WEAPON_RIDER2")
        );
        assert_eq!(loaded.rider_change.active_slot, Some(2));
        assert_eq!(loaded.transit.passengers.combat_cycle_rider, 2);
        assert_eq!(loaded.veterancy.experience.level, VeterancyLevel::Elite);
    }
}
