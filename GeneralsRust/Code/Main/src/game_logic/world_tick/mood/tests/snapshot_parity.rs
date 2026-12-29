use super::*;
use crate::game_logic::{
    GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate, Weapon,
    find_enemy_flags,
};

fn armed_infantry(template: &str) -> ThingTemplate {
    let mut t = ThingTemplate::new(template);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Attackable);
    t
}

fn insert_unit(
    logic: &mut GameLogic,
    template: ThingTemplate,
    id: u32,
    team: Team,
    pos: glam::Vec3,
    owner: Option<u32>,
) -> ObjectId {
    let oid = ObjectId(id);
    logic.objects.insert(oid, {
        let mut o = Object::new(template, oid, team);
        o.set_position(pos);
        o.owner_player_id = owner;
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 500.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });
    oid
}

#[test]
fn sleeping_sentries_still_find_an_approaching_scout_and_a_sleeping_enemy() {
    let mut world = GameLogic::new();
    let mut friend = Player::new(1, Team::USA, "Sentry", true);
    friend.alliance_team = 0;
    let mut foe = Player::new(2, Team::GLA, "Scout", false);
    foe.alliance_team = 1;
    world.add_player(friend);
    world.add_player(foe);
    for id in 1..=128 {
        insert_unit(
            &mut world,
            armed_infantry("Sentry"),
            id,
            Team::USA,
            glam::Vec3::X * id as f32,
            Some(1),
        );
    }
    world.objects.settle(|_| true);
    let hunter = ObjectId(1);
    let scout = insert_unit(
        &mut world,
        armed_infantry("Scout"),
        410,
        Team::GLA,
        glam::Vec3::Z * 60.,
        Some(2),
    );
    for sleeping in [false, true] {
        if sleeping {
            world.objects.settle(|_| true);
        }
        let snapshot = super::enemy_scan::MoodScanSnapshot::for_shooters(&world, &[hunter]);
        assert_eq!(
            world.scan_enemy(hunter, 90., 0, None, Some(&snapshot)),
            Some(scout)
        );
        assert_eq!(world.scan_enemy(hunter, 90., 0, None, None), Some(scout));
    }
}

/// The shared-snapshot fast path must select the exact same target as the
/// live-roster scan across mixed ownership, ownerless legacies, undetected
/// defectors, off-map candidates, tie distances, and LOS qualifiers.
#[test]
fn snapshot_scan_matches_live_scan_across_mixed_rosters() {
    let mut logic = GameLogic::new();
    let mut p1 = Player::new(1, Team::USA, "A", false);
    p1.alliance_team = 0;
    let mut p2 = Player::new(2, Team::GLA, "B", false);
    p2.alliance_team = 1;
    let mut p3 = Player::new(3, Team::China, "C", false);
    p3.alliance_team = 0;
    logic.add_player(p1);
    logic.add_player(p2);
    logic.add_player(p3);

    let hunter = insert_unit(
        &mut logic,
        armed_infantry("SnapHunter"),
        900,
        Team::USA,
        glam::Vec3::ZERO,
        Some(1),
    );
    // Enemy in range (owner player 2, enemies with player 1).
    insert_unit(
        &mut logic,
        armed_infantry("SnapEnemyNear"),
        901,
        Team::GLA,
        glam::Vec3::new(100.0, 0.0, 0.0),
        Some(2),
    );
    // Allied same-team player (alliance 0) must never be picked.
    insert_unit(
        &mut logic,
        armed_infantry("SnapAlly"),
        902,
        Team::USA,
        glam::Vec3::new(50.0, 0.0, 0.0),
        Some(3),
    );
    // Ownerless legacy object (no ownership provenance path).
    insert_unit(
        &mut logic,
        armed_infantry("SnapOwnerless"),
        903,
        Team::GLA,
        glam::Vec3::new(120.0, 0.0, 0.0),
        None,
    );
    // Undetected defector enemy: treated as allied, never acquired.
    let defector = insert_unit(
        &mut logic,
        armed_infantry("SnapDefector"),
        904,
        Team::GLA,
        glam::Vec3::new(60.0, 0.0, 0.0),
        Some(2),
    );
    if let Some(o) = logic.host_object_mut(defector) {
        o.abilities.interactions.defection_helper = Some(crate::game_logic::host_defection_helper::HostDefectionHelperData {
            undetected_defector: true,
            ..Default::default()
        });
    }
    // Off-map enemy must be rejected for an on-map hunter.
    let off = insert_unit(
        &mut logic,
        armed_infantry("SnapOffMap"),
        905,
        Team::GLA,
        glam::Vec3::new(30.0, 0.0, 0.0),
        Some(2),
    );
    if let Some(o) = logic.host_object_mut(off) {
        o.status.off_map = true;
    }
    // Far enemy outside any realistic vision range.
    insert_unit(
        &mut logic,
        armed_infantry("SnapEnemyFar"),
        906,
        Team::GLA,
        glam::Vec3::new(300.0, 0.0, 0.0),
        Some(2),
    );
    // Tie-distance pair: ascending ObjectId must win either way.
    insert_unit(
        &mut logic,
        armed_infantry("SnapTieA"),
        907,
        Team::GLA,
        glam::Vec3::new(150.0, 0.0, 0.0),
        Some(2),
    );
    insert_unit(
        &mut logic,
        armed_infantry("SnapTieB"),
        908,
        Team::GLA,
        glam::Vec3::new(-150.0, 0.0, 0.0),
        Some(2),
    );

    // Exercise the shared spatial index against the independent flat
    // scan, including friendly-only bins, negative cells and range ties.
    for i in 0..160 {
        insert_unit(
            &mut logic,
            armed_infantry("SnapReserve"),
            1000 + i,
            Team::USA,
            glam::Vec3::new((i % 16) as f32 * 60. - 480., 0., (i / 16) as f32 * 60. - 300.),
            Some(1),
        );
    }
    let snapshot = super::enemy_scan::MoodScanSnapshot::build(&logic);
    for flags in [
        0u32,
        find_enemy_flags::CAN_ATTACK,
        find_enemy_flags::CAN_ATTACK | find_enemy_flags::ATTACK_BUILDINGS,
        find_enemy_flags::CAN_ATTACK | find_enemy_flags::CAN_SEE,
    ] {
        for range in [50.0f32, 160.0, 9999.0] {
            let live = logic.scan_enemy(hunter, range, flags, None, None);
            let snapped = logic.scan_enemy(hunter, range, flags, None, Some(&snapshot));
            assert_eq!(
                live, snapped,
                    "flags={flags} range={range}: snapshot must match live scan"
            );
        }
    }
    // And the closest legal enemy is actually found through the snapshot.
    assert_eq!(
        logic.scan_enemy(hunter, 160.0, find_enemy_flags::CAN_ATTACK, None, Some(&snapshot)),
        logic.scan_enemy(hunter, 160.0, find_enemy_flags::CAN_ATTACK, None, None),
    );
}

#[test]
fn dense_battle_finds_the_only_in_range_enemy_of_a_crowded_owner() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let mut friend = Player::new(1, Team::USA, "Sentry", true);
    friend.alliance_team = 0;
    let mut foe = Player::new(2, Team::GLA, "Raiders", false);
    foe.alliance_team = 1;
    world.add_player(friend);
    world.add_player(foe);
    let hunter = insert_unit(&mut world, armed_infantry("Sentry"), 1, Team::USA, glam::Vec3::ZERO, Some(1));
    // All 65 foes occupy one 128-unit cell. The only one in range must
    // be visible on every wake, regardless of registration order or phase.
    let scout = insert_unit(&mut world, armed_infantry("Scout"), 2, Team::GLA, glam::Vec3::X * 10., Some(2));
    for id in 3..=66 {
        insert_unit(&mut world, armed_infantry("Raider"), id, Team::GLA, glam::Vec3::X * 120., Some(2));
    }
    for id in 67..=540 {
        insert_unit(&mut world, armed_infantry("Reserve"), id, Team::USA, glam::Vec3::Z * 900., Some(1));
    }
    let snapshot = super::enemy_scan::MoodScanSnapshot::build(&world);
    for frame in 0..65 {
        world.timing.frame = frame;
        for roster in [Some(&snapshot), None] {
            assert_eq!(world.scan_enemy(hunter, 40., 0, None, roster), Some(scout), "frame {frame}");
        }
    }

    // With equal effective and actual priorities C++'s near-to-far
    // iterator keeps the scout, even though it was registered first.
    let mut priorities = crate::game_logic::AttackPriorityInfo::named("Crowded");
    priorities.default_priority = 1;
    world.register_attack_priority_set(priorities);
    world.set_unit_attack_priority_set(hunter, Some("Crowded"));
    for roster in [Some(&snapshot), None] {
        assert_eq!(world.scan_enemy(hunter, 180., 0, None, roster), Some(scout));
    }
}
