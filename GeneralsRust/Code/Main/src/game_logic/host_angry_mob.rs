//! Host integration for the world-owned Angry Mob registry.

pub use generals_sim::angry_mob::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};
    use glam::Vec3;

    #[test]
    fn angry_mob_nexus_name_matrix() {
        assert!(is_angry_mob_nexus_template("GLAInfantryAngryMobNexus"));
        assert!(is_angry_mob_nexus_template("Chem_GLAInfantryAngryMobNexus"));
        assert!(is_angry_mob_nexus_template("Demo_GLAInfantryAngryMobNexus"));
        assert!(is_angry_mob_nexus_template("Slth_GLAInfantryAngryMobNexus"));
        assert!(is_angry_mob_nexus_template("TestAngryMob"));
        assert!(is_angry_mob_nexus_template("GLAAngryMob"));
        assert!(!is_angry_mob_nexus_template("GLAInfantryAngryMobPistol01"));
        assert!(!is_angry_mob_nexus_template(
            "GLAAngryMobRockProjectileObject"
        ));
        assert!(!is_angry_mob_nexus_template(
            "GLAAngryMobMolotovCocktailProjectileObject"
        ));
        assert!(!is_angry_mob_nexus_template("GLAAngryMobPistolWeapon"));
        assert!(!is_angry_mob_nexus_template("USA_Ranger"));
        assert!(!is_angry_mob_nexus_template("GLAInfantryRebel"));
    }

    #[test]
    fn legal_target_and_range_matrix() {
        assert!(is_legal_angry_mob_damage_target(
            true, false, false, false, true
        ));
        assert!(!is_legal_angry_mob_damage_target(
            false, false, false, false, true
        ));
        assert!(!is_legal_angry_mob_damage_target(
            true, true, false, false, true
        ));
        assert!(!is_legal_angry_mob_damage_target(
            true, false, true, false, true
        ));
        assert!(!is_legal_angry_mob_damage_target(
            true, false, false, true, true
        ));
        assert!(!is_legal_angry_mob_damage_target(
            true, false, false, false, false
        ));

        assert!(in_angry_mob_range_2d((0.0, 0.0), (50.0, 0.0), 100.0));
        assert!(!in_angry_mob_range_2d((0.0, 0.0), (150.0, 0.0), 100.0));
        assert!(is_angry_mob_hostile_team(false, false, false));
        assert!(!is_angry_mob_hostile_team(false, false, true));
        assert!(!is_angry_mob_hostile_team(false, true, false));
        assert!(!is_angry_mob_hostile_team(true, false, false));
    }

    #[test]
    fn damage_scales_with_members_and_arm_upgrade() {
        let base5 = angry_mob_damage_for_tick(5, false);
        let base10 = angry_mob_damage_for_tick(10, false);
        let armed5 = angry_mob_damage_for_tick(5, true);
        assert!((base5 - 20.0).abs() < f32::EPSILON);
        assert!((base10 - 40.0).abs() < f32::EPSILON);
        assert!((armed5 - 25.0).abs() < f32::EPSILON);
        assert!(base10 > base5);
        assert!(armed5 > base5);
        // hq-gvqkn: dead members must reduce DPS; 0 live members deal 0.
        assert!((angry_mob_damage_for_tick(0, false)).abs() < f32::EPSILON);
        assert!((angry_mob_damage_for_tick(3, false) - 12.0).abs() < f32::EPSILON);
    }

    #[test]
    fn sync_tick_damages_nearby_enemy_over_frames() {
        let mut reg = HostAngryMobRegistry::new();
        let mob_id = ObjectId(1);
        let enemy_id = ObjectId(2);
        let far_id = ObjectId(3);

        reg.sync_mobs(&[(mob_id, Team::GLA, Vec3::ZERO, 1)], 0);
        assert_eq!(reg.active_count(), 1);

        let candidates = vec![
            (mob_id, Vec3::ZERO, Team::GLA, true, true, false, false),
            (
                enemy_id,
                Vec3::new(50.0, 0.0, 0.0),
                Team::USA,
                true,
                true,
                false,
                false,
            ),
            (
                far_id,
                Vec3::new(500.0, 0.0, 0.0),
                Team::USA,
                true,
                true,
                false,
                false,
            ),
        ];

        let plans = reg.plan_due_ticks(0, &candidates, |_| false, |_| vec![Vec3::ZERO; 10]);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].hits.len(), 1);
        assert_eq!(plans[0].hits[0].target_id, enemy_id);
        assert!(
            (plans[0].hits[0].damage - angry_mob_damage_for_tick(ANGRY_MOB_MAX_MEMBERS, false))
                .abs()
                < 0.01
        );

        reg.record_tick_complete(mob_id, plans[0].hits[0].damage, 1, 0, 0, true);
        assert_eq!(reg.fire_ticks, 1);
        assert_eq!(reg.damage_applications, 1);
        assert!(reg.total_damage_applied > 0.0);

        // Not due again until interval elapses.
        assert!(reg.plan_due_ticks(1, &candidates, |_| false, |_| vec![Vec3::ZERO; 10]).is_empty());
        let second = reg.plan_due_ticks(ANGRY_MOB_TICK_INTERVAL_FRAMES, &candidates, |_| false, |_| vec![Vec3::ZERO; 10]);
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].hits.len(), 1);
    }

    #[test]
    fn same_id_new_parent_birth_gets_fresh_combat_cadence() {
        let mut registry = HostAngryMobRegistry::new();
        let id = ObjectId(1);
        registry.sync_mobs(&[(id, Team::GLA, Vec3::ZERO, 1)], 5);
        registry.record_tick_complete(id, 4.0, 1, 0, 5, true);
        registry.sync_mobs(&[(id, Team::GLA, Vec3::ZERO, 2)], 6);
        assert_eq!(registry.active_mobs()[0].next_tick_frame, 6);
        assert_eq!(registry.active_mobs()[0].total_damage_applied, 0.0);
    }


    #[test]
    fn rock_molotov_projectile_peels() {
        let from = Vec3::ZERO;
        let to = Vec3::new(100.0, 0.0, 0.0);
        assert!(angry_mob_projectile_flight_frames(from, to, AngryMobProjectileKind::Rock) >= 1);
        assert!(
            angry_mob_projectile_flight_frames(from, to, AngryMobProjectileKind::Molotov)
                > angry_mob_projectile_flight_frames(from, to, AngryMobProjectileKind::Rock)
        );
        let mid = angry_mob_projectile_bezier_point(from, to, 0.5, AngryMobProjectileKind::Molotov);
        assert!(mid.y > 5.0, "molotov tall arc");
        assert_eq!(
            angry_mob_projectile_kind_for_tick(2),
            AngryMobProjectileKind::Molotov
        );
        assert_eq!(
            angry_mob_projectile_kind_for_tick(0),
            AngryMobProjectileKind::Rock
        );
    }

}
