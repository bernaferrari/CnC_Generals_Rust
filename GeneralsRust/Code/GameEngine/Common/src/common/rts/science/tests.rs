use super::*;
use std::collections::HashSet;

#[test]
fn test_science_store_creation() {
    let store = ScienceStore::new();
    assert_eq!(store.get_science_count(), 0);
    assert!(!store.is_valid_science(123));
}

#[test]
fn test_science_info_creation() {
    let info = ScienceInfo::new(100, "TestScience".to_string());

    assert_eq!(info.science, 100);
    assert_eq!(info.name, "TestScience");
    assert_eq!(info.science_purchase_point_cost, 0);
    // Fixed: C++ default is grantable = true (Science.h:46)
    assert!(info.grantable);
    assert!(info.prereq_sciences.is_empty());
}

#[test]
fn test_science_store_operations() {
    let mut store = ScienceStore::new();

    let info = ScienceInfo::new(100, "TestScience".to_string());
    store.add_science(info);

    assert_eq!(store.get_science_count(), 1);
    assert!(store.is_valid_science(100));
    assert!(!store.is_valid_science(200));
    assert_eq!(store.get_science_names(), vec!["TestScience"]);

    assert_eq!(store.get_science_from_internal_name("TestScience"), 100);
    assert_eq!(store.get_internal_name_for_science(100), "TestScience");

    let science_info = store.find_science_info(100);
    assert!(science_info.is_some());
    assert_eq!(science_info.unwrap().name, "TestScience");
}

#[test]
fn test_science_costs_and_properties() {
    let mut store = ScienceStore::new();

    let mut info = ScienceInfo::new(100, "ExpensiveScience".to_string());
    info.science_purchase_point_cost = 50;
    info.grantable = true;

    store.add_science(info);

    assert_eq!(store.get_science_purchase_cost(100), 50);
    assert!(store.is_science_grantable(100));

    // Test invalid science
    assert_eq!(store.get_science_purchase_cost(999), 0);
    assert!(!store.is_science_grantable(999));
}

/// Test prerequisite chain validation
/// Matches C++ behavior from Science.cpp:257-275
#[test]
fn test_prerequisite_chains() {
    let mut store = ScienceStore::new();

    // Create a prerequisite chain: Base -> Mid -> Advanced
    let base = ScienceInfo::new(1, "SCIENCE_BASE");
    let mut mid = ScienceInfo::new(2, "SCIENCE_MID");
    mid.prereq_sciences = vec![1];
    let mut advanced = ScienceInfo::new(3, "SCIENCE_ADVANCED");
    advanced.prereq_sciences = vec![2];

    store.add_science(base);
    store.add_science(mid);
    store.add_science(advanced);
    store.rebuild_root_sciences();

    // Create a mock player with base science
    struct MockPlayer {
        sciences: HashSet<ScienceType>,
    }
    impl ScienceAccess for MockPlayer {
        fn has_science(&self, science: ScienceType) -> bool {
            self.sciences.contains(&science)
        }
    }

    let mut player = MockPlayer {
        sciences: HashSet::new(),
    };

    // Root sciences have no direct prereqs, so C++ treats them as satisfied.
    assert!(store.player_has_prereqs_for_science(&player, 1));
    assert!(!store.player_has_prereqs_for_science(&player, 2));
    assert!(!store.player_has_prereqs_for_science(&player, 3));

    // Player gets base - can now get mid (base has no prereqs)
    player.sciences.insert(1);
    assert!(store.player_has_prereqs_for_science(&player, 2));
    assert!(!store.player_has_prereqs_for_science(&player, 3));

    // Player gets mid - can now get advanced
    player.sciences.insert(2);
    assert!(store.player_has_prereqs_for_science(&player, 3));
}

/// Test root science calculation
/// Matches C++ behavior from Science.cpp:102-120
#[test]
fn test_root_sciences() {
    let mut store = ScienceStore::new();

    // Create complex tree:
    //   Root1    Root2
    //     |        |
    //   Mid1     Mid2
    //     |        |
    //     +---+----+
    //         |
    //      Advanced

    let root1 = ScienceInfo::new(1, "SCIENCE_ROOT1");
    let root2 = ScienceInfo::new(2, "SCIENCE_ROOT2");

    let mut mid1 = ScienceInfo::new(3, "SCIENCE_MID1");
    mid1.prereq_sciences = vec![1];

    let mut mid2 = ScienceInfo::new(4, "SCIENCE_MID2");
    mid2.prereq_sciences = vec![2];

    let mut advanced = ScienceInfo::new(5, "SCIENCE_ADVANCED");
    advanced.prereq_sciences = vec![3, 4];

    store.add_science(root1);
    store.add_science(root2);
    store.add_science(mid1);
    store.add_science(mid2);
    store.add_science(advanced);
    store.rebuild_root_sciences();

    // Verify root sciences were calculated correctly
    let adv_info = store.find_science_info(5).unwrap();
    assert_eq!(adv_info.root_sciences.len(), 2);
    assert!(adv_info.root_sciences.contains(&1));
    assert!(adv_info.root_sciences.contains(&2));

    // Mid sciences should have single root
    let mid1_info = store.find_science_info(3).unwrap();
    assert_eq!(mid1_info.root_sciences.len(), 1);
    assert!(mid1_info.root_sciences.contains(&1));

    let mid2_info = store.find_science_info(4).unwrap();
    assert_eq!(mid2_info.root_sciences.len(), 1);
    assert!(mid2_info.root_sciences.contains(&2));
}

/// Test purchasable science categorization
/// Matches C++ behavior from Science.cpp:299-329
#[test]
fn test_get_purchasable_sciences() {
    let mut store = ScienceStore::new();

    // Create science tree with costs
    let mut root = ScienceInfo::new(1, "SCIENCE_ROOT");
    root.science_purchase_point_cost = 0; // Not purchasable

    let mut tier1a = ScienceInfo::new(2, "SCIENCE_T1A");
    tier1a.prereq_sciences = vec![1];
    tier1a.science_purchase_point_cost = 1;

    let mut tier1b = ScienceInfo::new(3, "SCIENCE_T1B");
    tier1b.prereq_sciences = vec![1];
    tier1b.science_purchase_point_cost = 1;

    let mut tier2 = ScienceInfo::new(4, "SCIENCE_T2");
    tier2.prereq_sciences = vec![2, 3];
    tier2.science_purchase_point_cost = 2;

    store.add_science(root);
    store.add_science(tier1a);
    store.add_science(tier1b);
    store.add_science(tier2);
    store.rebuild_root_sciences();

    struct MockPlayer {
        sciences: HashSet<ScienceType>,
    }
    impl ScienceAccess for MockPlayer {
        fn has_science(&self, science: ScienceType) -> bool {
            self.sciences.contains(&science)
        }
    }

    // Player starts with root only
    let mut player = MockPlayer {
        sciences: HashSet::from([1]),
    };

    let (purchasable, potentially) = store.get_purchasable_sciences(&player);

    // Can purchase tier1 sciences immediately
    assert_eq!(purchasable, vec![2, 3]);

    // Tier2 is potentially purchasable (has root but missing intermediate)
    assert_eq!(potentially, vec![4]);

    // Player gets one tier1 science
    player.sciences.insert(2);
    let (purchasable, potentially) = store.get_purchasable_sciences(&player);

    // Can still buy the other tier1
    assert_eq!(purchasable, vec![3]);

    // Tier2 still potentially purchasable
    assert_eq!(potentially, vec![4]);

    // Player gets both tier1 sciences
    player.sciences.insert(3);
    let (purchasable, potentially) = store.get_purchasable_sciences(&player);

    // Now can buy tier2
    assert_eq!(purchasable, vec![4]);
    assert!(potentially.is_empty());
}

#[test]
fn test_science_store_preserves_cpp_insertion_order() {
    let mut store = ScienceStore::new();

    store.ingest_definition(ScienceDefinition {
        name: "SCIENCE_FIRST".to_string(),
        cost: Some(1),
        ..Default::default()
    });
    store.ingest_definition(ScienceDefinition {
        name: "SCIENCE_SECOND".to_string(),
        cost: Some(1),
        ..Default::default()
    });
    store.ingest_definition(ScienceDefinition {
        name: "SCIENCE_FIRST".to_string(),
        display_name: Some("Updated".to_string()),
        ..Default::default()
    });

    let first = store.get_science_from_internal_name("SCIENCE_FIRST");
    let second = store.get_science_from_internal_name("SCIENCE_SECOND");

    assert_eq!(
        store.get_science_names(),
        vec!["SCIENCE_FIRST", "SCIENCE_SECOND"]
    );
    assert_eq!(
        store
            .iter()
            .map(|(science, _)| *science)
            .collect::<Vec<_>>(),
        vec![first, second]
    );
    assert_eq!(
        store.find_science_info(first).unwrap().display_name,
        "Updated"
    );
}

/// Test science name lookups
/// Matches C++ behavior from Science.cpp:67-83
#[test]
fn test_science_name_lookups() {
    let mut store = ScienceStore::new();

    let info = ScienceInfo::new(SCIENCE_INVALID, "SCIENCE_PaladinTank");
    store.add_science(info);

    // Test name -> type lookup
    let science = store.get_science_from_internal_name("SCIENCE_PaladinTank");
    assert_ne!(science, SCIENCE_INVALID);

    // Test type -> name lookup
    let name = store.get_internal_name_for_science(science);
    assert_eq!(name, "SCIENCE_PaladinTank");

    // Test empty/invalid cases
    assert_eq!(store.get_science_from_internal_name(""), SCIENCE_INVALID);
    assert_eq!(
        store.get_science_from_internal_name("NONEXISTENT"),
        SCIENCE_INVALID
    );
    assert_eq!(store.get_internal_name_for_science(SCIENCE_INVALID), "");
}

#[test]
fn science_store_keeps_prior_entries_across_multiple_ingestions() {
    use crate::common::common_services::{CommonServices, with_common_services};
    use std::sync::Arc;

    let common = Arc::new(CommonServices::new());
    with_common_services(&common, || {
        init_science_store();
        {
            let mut store = get_science_store_mut().expect("live science store");
            store.ingest_definition(ScienceDefinition {
                name: "SCIENCE_AccumRoot".into(),
                cost: Some(1),
                ..Default::default()
            });
            store.ingest_definition(ScienceDefinition {
                name: "SCIENCE_AccumChild".into(),
                cost: Some(2),
                prereq_names: Some(vec!["SCIENCE_AccumRoot".into()]),
                ..Default::default()
            });
        }
        let store = get_science_store().expect("live science store");
        let root = store.get_science_from_internal_name("SCIENCE_AccumRoot");
        let child = store.get_science_from_internal_name("SCIENCE_AccumChild");
        assert_ne!(root, SCIENCE_INVALID);
        assert_ne!(child, SCIENCE_INVALID);
        assert_ne!(root, child);
        assert_eq!(store.get_science_purchase_cost(child), 2);
    });
}

/// Test display names and descriptions
/// Matches C++ behavior from Science.cpp:241-254
#[test]
fn test_science_display_info() {
    let mut store = ScienceStore::new();

    let mut info = ScienceInfo::new(100, "SCIENCE_TEST");
    info.display_name = "Paladin Tank".to_string();
    info.description = "Heavy armor support vehicle".to_string();

    store.add_science(info);

    let (name, desc) = store.get_name_and_description(100).unwrap();
    assert_eq!(name, "Paladin Tank");
    assert_eq!(desc, "Heavy armor support vehicle");

    // Test invalid science
    assert!(store.get_name_and_description(999).is_none());
}

/// Test INI parsing with multiple prereqs
/// Verifies the INI file format from Science.ini
#[test]
fn test_science_definition_parsing() {
    let mut store = ScienceStore::new();

    // Simulate parsing Science.ini format:
    // Science SCIENCE_Paradrop2
    //   PrerequisiteSciences = SCIENCE_Paradrop1 SCIENCE_Rank3
    //   SciencePurchasePointCost = 1
    //   IsGrantable = Yes

    let mut def = ScienceDefinition {
        name: "SCIENCE_Paradrop2".to_string(),
        display_name: Some("Paradrop Level 2".to_string()),
        description: Some("Enhanced paradrop capability".to_string()),
        prereq_names: Some(vec![
            "SCIENCE_Paradrop1".to_string(),
            "SCIENCE_Rank3".to_string(),
        ]),
        cost: Some(1),
        grantable: Some(true),
    };

    store.ingest_definition(def);

    let science = store.get_science_from_internal_name("SCIENCE_Paradrop2");
    assert_ne!(science, SCIENCE_INVALID);

    let info = store.find_science_info(science).unwrap();
    assert_eq!(info.science_purchase_point_cost, 1);
    assert!(info.grantable);
    assert_eq!(info.prereq_sciences.len(), 2);
}

fn make_test_rank_store() -> RankThresholdStore {
    let mut store = RankThresholdStore::new();
    store
        .add_rank(RankThreshold {
            rank_name: "Private".to_string(),
            skill_points_needed: 0,
            science_purchase_points_granted: 0,
            sciences_granted: vec![100],
        })
        .unwrap();
    store
        .add_rank(RankThreshold {
            rank_name: "Corporal".to_string(),
            skill_points_needed: 100,
            science_purchase_points_granted: 1,
            sciences_granted: vec![101],
        })
        .unwrap();
    store
        .add_rank(RankThreshold {
            rank_name: "Sergeant".to_string(),
            skill_points_needed: 500,
            science_purchase_points_granted: 1,
            sciences_granted: vec![102],
        })
        .unwrap();
    store
        .add_rank(RankThreshold {
            rank_name: "Lieutenant".to_string(),
            skill_points_needed: 1000,
            science_purchase_points_granted: 1,
            sciences_granted: vec![103],
        })
        .unwrap();
    store
        .add_rank(RankThreshold {
            rank_name: "Captain".to_string(),
            skill_points_needed: 2000,
            science_purchase_points_granted: 2,
            sciences_granted: vec![104],
        })
        .unwrap();
    store
}

#[test]
fn test_rank_threshold_store_basic() {
    let store = make_test_rank_store();
    assert_eq!(store.get_rank_level_count(), 5);

    let r1 = store.get_rank_info(1).unwrap();
    assert_eq!(r1.rank_name, "Private");
    assert_eq!(r1.skill_points_needed, 0);
    assert_eq!(r1.science_purchase_points_granted, 0);

    let r3 = store.get_rank_info(3).unwrap();
    assert_eq!(r3.rank_name, "Sergeant");
    assert_eq!(r3.skill_points_needed, 500);
    assert_eq!(r3.science_purchase_points_granted, 1);
    assert_eq!(r3.sciences_granted, vec![102]);

    assert!(store.get_rank_info(0).is_none());
    assert!(store.get_rank_info(6).is_none());
}

#[test]
fn test_rank_for_skill_points() {
    let store = make_test_rank_store();

    assert_eq!(store.get_rank_level_for_skill_points(-10), 0);
    assert_eq!(store.get_rank_level_for_skill_points(0), 1);
    assert_eq!(store.get_rank_level_for_skill_points(50), 1);
    assert_eq!(store.get_rank_level_for_skill_points(100), 2);
    assert_eq!(store.get_rank_level_for_skill_points(499), 2);
    assert_eq!(store.get_rank_level_for_skill_points(500), 3);
    assert_eq!(store.get_rank_level_for_skill_points(1500), 4);
    assert_eq!(store.get_rank_level_for_skill_points(2000), 5);
    assert_eq!(store.get_rank_level_for_skill_points(99999), 5);
}

#[test]
fn test_generals_experience_reset_rank() {
    let store = make_test_rank_store();
    let mut exp = GeneralsExperience::new();

    let sciences = exp.reset_rank(&store, 0);

    assert_eq!(exp.rank_level, 1);
    assert_eq!(exp.skill_points, 0);
    assert_eq!(exp.level_up, 100);
    assert_eq!(exp.level_down, 0);
    assert_eq!(exp.science_purchase_points, 0);
    assert_eq!(sciences, vec![100]);
}

#[test]
fn test_generals_experience_reset_with_intrinsic() {
    let store = make_test_rank_store();
    let mut exp = GeneralsExperience::new();

    let sciences = exp.reset_rank(&store, 3);

    assert_eq!(exp.science_purchase_points, 3);
    assert_eq!(sciences, vec![100]);
}

#[test]
fn test_add_skill_points_no_rank_up() {
    let store = make_test_rank_store();
    let mut exp = GeneralsExperience::new();
    exp.reset_rank(&store, 0);

    let gained = exp.add_skill_points(50, &store, 5);
    assert!(!gained);
    assert_eq!(exp.skill_points, 50);
    assert_eq!(exp.rank_level, 1);
}

#[test]
fn test_add_skill_points_rank_up() {
    let store = make_test_rank_store();
    let mut exp = GeneralsExperience::new();
    exp.reset_rank(&store, 0);

    let gained = exp.add_skill_points(100, &store, 5);
    assert!(gained);
    assert_eq!(exp.rank_level, 2);
    assert_eq!(exp.science_purchase_points, 1);
    assert_eq!(exp.level_up, 500);
    assert_eq!(exp.level_down, 100);
}

#[test]
fn test_add_skill_points_multi_rank() {
    let store = make_test_rank_store();
    let mut exp = GeneralsExperience::new();
    exp.reset_rank(&store, 0);

    let gained = exp.add_skill_points(600, &store, 5);
    assert!(gained);
    assert!(exp.rank_level >= 3);
    assert!(exp.science_purchase_points >= 2);
}

#[test]
fn test_add_skill_points_respects_cap() {
    let store = make_test_rank_store();
    let mut exp = GeneralsExperience::new();
    exp.reset_rank(&store, 0);

    let gained = exp.add_skill_points(10000, &store, 3);
    assert!(gained);
    assert!(exp.rank_level <= 3);
    assert_eq!(exp.skill_points, 500);
}

#[test]
fn test_skill_points_modifier() {
    let store = make_test_rank_store();
    let mut exp = GeneralsExperience::new();
    exp.reset_rank(&store, 0);
    exp.skill_points_modifier = 2.0;

    // C++ Player.cpp:2450 promotes while m_skillPoints >= m_levelUp, so
    // an exactly-at-threshold total would gain a rank; 80 stays below the
    // rank-2 threshold of 100.
    let gained = exp.add_skill_points(40, &store, 5);
    assert!(!gained);
    assert_eq!(exp.skill_points, 80);
}

#[test]
fn test_set_rank_level_increase() {
    let store = make_test_rank_store();
    let mut exp = GeneralsExperience::new();
    exp.reset_rank(&store, 0);

    let sciences = exp.set_rank_level(3, &store);

    assert_eq!(exp.rank_level, 3);
    assert_eq!(exp.science_purchase_points, 2);
    assert_eq!(exp.level_up, 1000);
    assert_eq!(exp.level_down, 500);
    assert!(sciences.contains(&101));
    assert!(sciences.contains(&102));
}

#[test]
fn test_set_rank_level_decrease_resets() {
    let store = make_test_rank_store();
    let mut exp = GeneralsExperience::new();
    exp.reset_rank(&store, 0);
    exp.set_rank_level(4, &store);
    assert_eq!(exp.rank_level, 4);

    let sciences = exp.set_rank_level(2, &store);

    assert_eq!(exp.rank_level, 2);
    assert_eq!(sciences.len(), 1);
    assert!(sciences.contains(&101));
}

#[test]
fn test_set_rank_level_clamps() {
    let store = make_test_rank_store();
    let mut exp = GeneralsExperience::new();
    exp.reset_rank(&store, 0);

    let sciences = exp.set_rank_level(0, &store);
    assert_eq!(exp.rank_level, 1);
    assert!(sciences.is_empty());

    let sciences = exp.set_rank_level(100, &store);
    assert_eq!(exp.rank_level, 5);
    assert!(!sciences.is_empty());
}

#[test]
fn test_add_science_purchase_points() {
    let mut exp = GeneralsExperience::new();
    exp.science_purchase_points = 5;

    exp.add_science_purchase_points(3);
    assert_eq!(exp.science_purchase_points, 8);

    exp.add_science_purchase_points(-10);
    assert_eq!(exp.science_purchase_points, 0);
}

#[test]
fn test_science_purchase_flow() {
    let mut sci_store = ScienceStore::new();

    let mut root = ScienceInfo::new(100, "SCIENCE_Rank1");
    root.science_purchase_point_cost = 0;
    let mut tier1 = ScienceInfo::new(200, "SCIENCE_Tier1");
    tier1.prereq_sciences = vec![100];
    tier1.science_purchase_point_cost = 1;

    sci_store.add_science(root);
    sci_store.add_science(tier1);
    sci_store.rebuild_root_sciences();

    let rank_store = make_test_rank_store();
    let mut exp = GeneralsExperience::new();
    exp.reset_rank(&rank_store, 0);
    exp.set_rank_level(2, &rank_store);
    assert!(exp.science_purchase_points >= 1);

    let owned: HashSet<ScienceType> = [100, 101].into_iter().collect();
    let disabled = HashSet::new();
    let hidden = HashSet::new();

    assert!(exp.is_capable_of_purchasing_science(200, &owned, &disabled, &hidden, &sci_store,));

    let cost = exp.attempt_purchase_science(200, &owned, &disabled, &hidden, &sci_store);
    assert_eq!(cost, Some(1));
    assert_eq!(exp.science_purchase_points, 0);
}

#[test]
fn test_cannot_purchase_without_prereqs() {
    let mut sci_store = ScienceStore::new();
    let mut sci = ScienceInfo::new(200, "SCIENCE_Tier1");
    sci.prereq_sciences = vec![100];
    sci.science_purchase_point_cost = 1;
    sci_store.add_science(sci);

    let exp = GeneralsExperience {
        skill_points: 0,
        rank_level: 1,
        science_purchase_points: 10,
        level_up: 100,
        level_down: 0,
        skill_points_modifier: 1.0,
    };

    let owned = HashSet::new();
    let disabled = HashSet::new();
    let hidden = HashSet::new();

    assert!(
        !exp.is_capable_of_purchasing_science(200, &owned, &disabled, &hidden, &sci_store,)
    );
}

#[test]
fn test_cannot_purchase_insufficient_points() {
    let mut sci_store = ScienceStore::new();
    let mut sci = ScienceInfo::new(200, "SCIENCE_Tier1");
    sci.science_purchase_point_cost = 5;
    sci_store.add_science(sci);

    let exp = GeneralsExperience {
        skill_points: 0,
        rank_level: 1,
        science_purchase_points: 3,
        level_up: 100,
        level_down: 0,
        skill_points_modifier: 1.0,
    };

    let owned = HashSet::new();
    let disabled = HashSet::new();
    let hidden = HashSet::new();

    assert!(
        !exp.is_capable_of_purchasing_science(200, &owned, &disabled, &hidden, &sci_store,)
    );
}
