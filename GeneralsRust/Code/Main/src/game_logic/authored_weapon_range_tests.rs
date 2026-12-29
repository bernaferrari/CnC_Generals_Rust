//! C++ Weapon.cpp:437-462: authored range * RANGE bonus, then one quarter-cell deduction.
//! Exercise real parsed rules -> normal GameLogic admission -> live Object range query.
use super::*;
use crate::game_logic::{GameLogic, Team};
use glam::Vec3;

const AUTHORED_RANGE_WEAPONS: &str = r#"
Weapon AuthoredRangeShort
  PrimaryDamage = 11
  AttackRange = 5
  MinimumAttackRange = 0
End
Weapon AuthoredRangeMinimum
  PrimaryDamage = 12
  AttackRange = 100
  MinimumAttackRange = 10
End
Weapon AuthoredRangeBonus
  PrimaryDamage = 13
  AttackRange = 100
  MinimumAttackRange = 0
  WeaponBonus = PLAYER_UPGRADE RANGE 200%
End
"#;

const AUTHORED_SLOT_WEAPONS: &str = r#"
Weapon AuthoredSlotRangeA
  PrimaryDamage = 13
  AttackRange = 100
  WeaponBonus = PLAYER_UPGRADE RANGE 50%
End
Weapon AuthoredSlotRangeB
  PrimaryDamage = 17
  AttackRange = 100
  WeaponBonus = PLAYER_UPGRADE RANGE 300%
End
"#;

/// Authored Weapon rules parsed through the ordinary Weapon.ini loader and
/// owned by the receiving world (C++ loads TheWeaponStore before any Object,
/// GameEngine.cpp:428-458); no ambient store is installed or restored.
pub(super) struct AuthoredRules(Vec<(String, generals_sim::weapon::WeaponDefinition)>);

impl AuthoredRules {
    pub(super) fn parse() -> Self {
        let mut rows = std::collections::HashMap::new();
        assert_eq!(
            crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
                &mut rows,
                &format!("{AUTHORED_RANGE_WEAPONS}{AUTHORED_SLOT_WEAPONS}"),
                crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
            ),
            5
        );
        Self(rows.into_values().map(|rule| (rule.name.clone(), rule)).collect())
    }

    pub(super) fn find_weapon_template(
        &self,
        name: &str,
    ) -> Option<&generals_sim::weapon::WeaponDefinition> {
        self.0.iter().find(|(row, _)| row == name).map(|(_, rule)| rule)
    }

    /// Admit the rules to `logic` before any Object exists.
    pub(super) fn admit(self, logic: &mut GameLogic) {
        logic
            .admit_receiving_weapon_snapshot(self.0)
            .expect("authored Weapon content admitted before Objects");
    }
}

#[test]
fn authored_rules_parse_exact_named_rows() {
    let store = AuthoredRules::parse();
    for (name, damage, range, min) in [
        ("AuthoredRangeShort", 11.0, 5.0, 0.0),
        ("AuthoredRangeMinimum", 12.0, 100.0, 10.0),
        ("AuthoredRangeBonus", 13.0, 100.0, 0.0),
    ] {
        let rules = store
            .find_weapon_template(name)
            .expect("parsed exact named rules");
        assert_eq!(rules.primary_damage, damage);
        assert_eq!(rules.attack_range, range);
        assert_eq!(rules.minimum_attack_range, min);
    }
}

fn admit(name: &str) -> (GameLogic, crate::game_logic::ObjectId) {
    let mut logic = GameLogic::new();
    AuthoredRules::parse().admit(&mut logic);
    let mut template = ThingTemplate::new("AuthoredRangeShooter");
    template.set_primary_weapon_name(name);
    template.set_health(100.0);
    template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable);
    assert!(
        template.weapons.primary_weapon.is_none(),
        "normal admission must resolve the actual named rules"
    );
    logic.definitions.templates.insert(template.name.clone(), template);
    let id = logic
        .create_object("AuthoredRangeShooter", Team::USA, Vec3::ZERO)
        .expect("actual GameLogic roster admission");
    assert_eq!(
        logic.objects[&id]
            .thing()
            .template
            .weapons.primary_weapon_name
            .as_deref(),
        Some(name)
    );
    (logic, id)
}

#[test]
fn authored_short_range_survives_one_runtime_deduction() {
    let expected = {
        let store = &AuthoredRules::parse();
        store
            .find_weapon_template("AuthoredRangeShort")
            .unwrap()
            .get_attack_range(&generals_sim::weapon::WeaponBonus::new())
    };
    assert_eq!(expected, 2.5, "unchanged native C++ yardstick");
    let (logic, id) = admit("AuthoredRangeShort");
    let object = &logic.objects[&id];
    assert_eq!(object.armament.slot(0).unwrap().damage, 11.0);
    assert_eq!(
        object
            .thing()
            .template
            .geometry.geometry_info
            .bounding_circle_radius(),
        1.0
    );
    let mine_position = Vec3::new(2.0, 0.0, 0.0);
    assert_eq!(object.distance_to_pos(mine_position), 1.0);
    assert!(
        object.is_within_attack_range_pos_for_slot(0, mine_position),
        "authored 5 has effective range 2.5; the mine at contact distance 1 is in range"
    );
    assert!(object.is_within_attack_range_at_distance(0, expected));
    assert!(!object.is_within_attack_range_at_distance(0, expected + 0.01));
    assert_eq!(object.armament.slot(0).unwrap().range, 5.0);
}

#[test]
fn authored_minimum_range_is_rationalized_once_at_runtime() {
    let (maximum, minimum) = {
        let store = &AuthoredRules::parse();
        let rules = store.find_weapon_template("AuthoredRangeMinimum").unwrap();
        (
            rules.get_attack_range(&generals_sim::weapon::WeaponBonus::new()),
            rules.get_minimum_attack_range(),
        )
    };
    assert_eq!(
        (maximum, minimum),
        (97.5, 7.5),
        "unchanged native C++ yardsticks"
    );
    let (logic, id) = admit("AuthoredRangeMinimum");
    let object = &logic.objects[&id];
    assert_eq!(object.armament.slot(0).unwrap().damage, 12.0);
    assert!(
        !object.is_within_attack_range_at_distance(0, minimum - 0.01),
        "the native minimum boundary cannot be deducted a second time"
    );
    assert!(object.is_within_attack_range_at_distance(0, minimum));
    assert!(object.is_within_attack_range_at_distance(0, maximum));
    assert!(!object.is_within_attack_range_at_distance(0, maximum + 0.01));
    assert_eq!(
        (
            object.armament.slot(0).unwrap().range,
            object.armament.slot(0).unwrap().min_range
        ),
        (100.0, 10.0)
    );
}

#[test]
fn authored_range_bonus_precedes_one_runtime_deduction() {
    let (mut logic, id) = admit("AuthoredRangeBonus");
    logic
        .objects
        .get_mut(&id)
        .unwrap()
        .armament.upgrades.weapon_bonus_player_upgrade = true;
    let object = &logic.objects[&id];
    assert_eq!(object.armament.slot(0).unwrap().damage, 13.0);
    assert_eq!(
        logic.receiving_weapon_bonus_fields_for_slot(object, 0).1,
        2.0,
        "actual parsed extra RANGE 200% is active"
    );
    let expected = {
        let store = &AuthoredRules::parse();
        let rules = store.find_weapon_template("AuthoredRangeBonus").unwrap();
        let authored_bonus = rules
            .extra_bonus
            .as_ref()
            .unwrap()
            .get_bonus(generals_sim::weapon::WeaponBonusConditionType::PlayerUpgrade)
            .unwrap();
        assert_eq!(
            authored_bonus.get_field(generals_sim::weapon::WeaponBonusField::Range),
            2.0
        );
        rules.get_attack_range(authored_bonus)
    };
    assert_eq!(expected, 197.5, "100 * 2 - 2.5, not (100 - 2.5) * 2 - 2.5");
    // The runtime range is the weapon's authored range times the receiving world's
    // RANGE bonus, minus one quarter-cell (never (range - cell) * bonus).
    let bonus = logic.receiving_weapon_bonus_fields_for_slot(object, 0).1;
    let runtime = object.armament.slot(0).unwrap().range * bonus
        - crate::game_logic::weapon_bootstrap::PATHFIND_CELL_SIZE * 0.25;
    assert_eq!(
        runtime, expected,
        "the quarter-cell deduction must not be multiplied by RANGE bonus"
    );
    assert_eq!(object.armament.slot(0).unwrap().range, 100.0);
}

#[test]
fn explicit_raw_weapon_admission_keeps_existing_runtime_boundaries() {
    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("ExplicitRawRangeShooter");
    template.set_primary_weapon(Weapon {
        damage: 14.0,
        range: 100.0,
        min_range: 10.0,
        ..Weapon::default()
    });
    template.set_health(100.0);
    template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert(template.name.clone(), template);
    let id = logic
        .create_object("ExplicitRawRangeShooter", Team::USA, Vec3::ZERO)
        .unwrap();
    let object = &logic.objects[&id];
    assert_eq!(object.armament.slot(0).unwrap().damage, 14.0);
    assert_eq!(
        (
            object.armament.slot(0).unwrap().range,
            object.armament.slot(0).unwrap().min_range
        ),
        (100.0, 10.0)
    );
    assert!(!object.is_within_attack_range_at_distance(0, 7.49));
    assert!(object.is_within_attack_range_at_distance(0, 7.5));
    assert!(object.is_within_attack_range_at_distance(0, 97.5));
    assert!(!object.is_within_attack_range_at_distance(0, 97.51));
}

#[test]
fn range_bonus_uses_receiving_world_facts_for_same_id_instances() {
    fn world(range_percent: u32) -> (GameLogic, crate::game_logic::ObjectId, crate::game_logic::ObjectId) {
        let mut logic = GameLogic::new();
        logic
            .admit_combat_bonus_ini_sources([format!(
                "GameData\n WeaponBonus = PLAYER_UPGRADE RANGE {range_percent}%\nEnd\n"
            )])
            .expect("receiving GameData weapon bonus admitted before objects");
        let source_id = crate::game_logic::ObjectId(77);
        let target_id = crate::game_logic::ObjectId(78);
        let mut source = Object::new(
            ThingTemplate::new("ReceivingRangeSource"),
            source_id,
            Team::USA,
        );
        source.armament.weapon = Some(Weapon {
            range: 100.0,
            min_range: 0.0,
            ..Weapon::default()
        });
        source.armament.upgrades.weapon_bonus_player_upgrade = true;
        source.set_position(Vec3::ZERO);
        logic.add_object(source);
        let mut target = Object::new(
            ThingTemplate::new("ReceivingRangeTarget"),
            target_id,
            Team::GLA,
        );
        target.set_position(Vec3::new(121.0, 0.0, 0.0));
        logic.add_object(target);
        (logic, source_id, target_id)
    }

    let boosted = world(200);
    let reduced = world(50);
    assert_eq!(boosted.1, reduced.1, "same source ObjectId in both worlds");
    assert_eq!(boosted.2, reduced.2, "same target ObjectId in both worlds");

    fn in_range(
        world: &GameLogic,
        source: crate::game_logic::ObjectId,
        target: crate::game_logic::ObjectId,
    ) -> (f32, f32, bool) {
        let source_object = &world.objects[&source];
        let target_object = &world.objects[&target];
        (
            world
                .receiving_weapon_bonus_fields_for_slot(source_object, 0)
                .1,
            source_object.attack_range_for_slot_with_solo_set(
                0,
                source_object.armament.slot(0).unwrap().range,
                &world.rules.combat_rules.solo_weapon_bonus_set,
            ),
            source_object.is_within_attack_range_for_slot_with_solo_set(
                0,
                target_object,
                &world.rules.combat_rules.solo_weapon_bonus_set,
            ),
        )
    }

    let boosted_result = in_range(&boosted.0, boosted.1, boosted.2);
    let reduced_result = in_range(&reduced.0, reduced.1, reduced.2);
    assert_eq!(boosted_result.0, 2.0);
    assert_eq!(reduced_result.0, 0.5);
    assert_eq!(boosted_result.1, 197.5);
    assert_eq!(reduced_result.1, 47.5);
    assert!(
        boosted_result.2,
        "200% RANGE reaches the same boundary in the boosted receiving world"
    );
    assert!(
        !reduced_result.2,
        "50% RANGE must not leak the other world's boosted facts"
    );

    fn approach(
        world: &GameLogic,
        source: crate::game_logic::ObjectId,
        target: crate::game_logic::ObjectId,
    ) -> (f32, Vec3) {
        let source_object = &world.objects[&source];
        let range = source_object.attack_range_for_slot_with_solo_set(
            0,
            source_object.armament.slot(0).unwrap().range,
            &world.rules.combat_rules.solo_weapon_bonus_set,
        );
        let target_pos = world.objects[&target].get_position();
        (
            range,
            world.approach_pos_for_attack(source, target_pos, range, None, Some(target)),
        )
    }

    let boosted_approach = approach(&boosted.0, boosted.1, boosted.2);
    let reduced_approach = approach(&reduced.0, reduced.1, reduced.2);
    assert_eq!(boosted_approach.0, 197.5);
    assert_eq!(reduced_approach.0, 47.5);
    assert!(
        (boosted_approach.1.x - -56.75).abs() < 1e-3,
        "boosted world approaches at target - 0.9 * receiving range: {:?}",
        boosted_approach.1
    );
    assert!(
        (reduced_approach.1.x - 78.25).abs() < 1e-3,
        "reduced same-ID instance must not reuse boosted approach arithmetic: {:?}",
        reduced_approach.1
    );
}

#[test]
fn named_weapon_pursuit_keeps_native_minimum_boundary() {
    let (mut logic, source) = admit("AuthoredRangeMinimum");
    let mut template = ThingTemplate::new("AuthoredRangeMovingVictim");
    template.set_health(100.0);
    template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert(template.name.clone(), template);
    let target = logic
        .create_object(
            "AuthoredRangeMovingVictim",
            Team::GLA,
            Vec3::new(9.5, 0.0, 0.0),
        )
        .unwrap();
    logic.objects.get_mut(&source).unwrap().movement.max_speed = 10.0;
    let (victim, fixture_partition_victim) = logic.host_object_and_partition_mut(target).unwrap();
    victim.set_orientation_with_partition_owner(0.0, fixture_partition_victim);
    victim.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    let source_object = &logic.objects[&source];
    let victim = &logic.objects[&target];
    assert_eq!(source_object.effective_max_speed(), 10.0);
    assert_eq!(victim.forward_speed_2d(), 5.0);
    assert_eq!(source_object.distance_to_object(victim), 7.5);
    assert!(
        source_object.can_pursue_target(victim),
        "C++ isTooClose admits exact rationalized minimum 7.5"
    );
    logic.set_fixture_object_position(target, Vec3::new(9.48, 0.0, 0.0));
    assert!(
        !logic.objects[&source].can_pursue_target(&logic.objects[&target]),
        "below the native minimum remains too close to pursue"
    );
}

#[path = "authored_weapon_range_reached_reader_tests.rs"]
mod reached_reader_tests;
