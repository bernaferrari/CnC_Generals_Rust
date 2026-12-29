//! DozerAIUpdate.cpp:476-536 contributes only for the site's controller.
//! Reject other builders before dispatch so they can continue their orders.
use super::*;

fn world(builder_powered: bool) -> GameLogic {
    let mut world = GameLogic::new();
    world.set_scoring_enabled(true);
    let mut builder = Player::new(0, Team::USA, "Builder", true);
    builder.alliance_team = 7;
    builder.map_side.handicap_build_time_buildings = 2.0;
    let mut owner = Player::new(1, Team::China, "SiteOwner", false);
    owner.alliance_team = 7;
    owner.map_side.handicap_build_time_buildings = 0.25;
    world.add_player(builder);
    world.add_player(owner);
    let rules = game_engine::common::ini::ini_game_data::ProductionEnergyRules::default()
        .overlay_ini_text("GameData\nLowEnergyPenaltyModifier=1\nMinLowEnergyProductionSpeed=0.5\nMaxLowEnergyProductionSpeed=1\nEnd\n")
        .unwrap();
    world.admit_production_energy_base(rules);
    // DozerAIUpdate is the dozer's only AIUpdateInterface; its Locomotor.ini
    // row loads before Object templates (GameEngine.cpp:428-458).
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors
        .apply_source("Locomotor AlliedTimingDozerLocomotor\n Surfaces = GROUND\n Speed = 30\n Acceleration = 60\n TurnRate = 360\n Appearance = TREADS\nEnd\n")
        .expect("dozer Locomotor");
    world
        .admit_locomotor_definitions(locomotors)
        .expect("Locomotors admitted before Object content");
    // ScoreKeeper.cpp97-119 counts only STRUCTURE+SCORE/SCORE_CREATE; only an
    // authored, mobile DozerAIUpdate reaches its BUILD dock (DozerAIUpdate.cpp).
    crate::fixture_content::admit_fixture_objects(
        &mut world,
        &[
            crate::fixture_content::FixtureObject::new("AlliedTimingSite")
                .kind_of("STRUCTURE SCORE_CREATE")
                .health(120.0)
                .field("BuildTime = 1.0"),
            crate::fixture_content::FixtureObject::new("AlliedTimingDozer")
                .kind_of("VEHICLE DOZER")
                .health(100.0)
                .field("Locomotor = SET_NORMAL AlliedTimingDozerLocomotor")
                .dozer(),
            crate::fixture_content::FixtureObject::new("AlliedTimingLoad")
                .kind_of("STRUCTURE")
                .health(100.0)
                .field("EnergyProduction = -10"),
            crate::fixture_content::FixtureObject::new("AlliedTimingPlant")
                .kind_of("STRUCTURE")
                .health(100.0)
                .field("EnergyProduction = 10"),
        ],
    );
    // Player energy is the sum of its Objects' EnergyProduction
    // (Energy::objectEnteringInfluence), so the builder's brown-out is
    // authored by its buildings, not by Player fields.
    world
        .create_object_for_player("AlliedTimingLoad", 0, Vec3::new(150.0, 0.0, 150.0))
        .expect("builder consumer");
    if builder_powered {
        world
            .create_object_for_player("AlliedTimingPlant", 0, Vec3::new(150.0, 0.0, 190.0))
            .expect("builder plant");
    }
    world
}

fn unfinished_site(world: &mut GameLogic, site_owner: u32) -> (ObjectId, ObjectId) {
    // DozerAIUpdate newTask records the order frame; mostRecent selects only
    // a strictly positive frame.
    world.timing.frame = 10;
    let site = world
        .create_object_under_construction_for_player("AlliedTimingSite", site_owner, Vec3::ZERO, 0.0)
        .unwrap()
        .expect("ObjectId");
    let builder = world
        .create_object_for_player("AlliedTimingDozer", 0, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    (site, builder)
}

fn resumed(world: &mut GameLogic) -> (ObjectId, ObjectId) {
    let (site, builder) = unfinished_site(world, 0);
    assert!(world.can_resume_construction_of(builder, site));
    assert!(world.resume_construction(&[builder], site).expect("result"));
    (site, builder)
}

fn first_piece(world: &mut GameLogic, site: ObjectId) {
    for _ in 0..600 {
        world.update_with_dt(1.0 / 30.0);
        if world.host_object(site).unwrap().work.construction.percent > 0.0 {
            return;
        }
    }
    panic!("the builder never contributed a BUILD frame");
}

#[test]
fn allied_resume_is_rejected_before_the_builder_can_get_stuck() {
    let mut world = world(false);
    let (site, builder) = unfinished_site(&mut world, 1);
    assert!(!world.can_resume_construction_of(builder, site));
    assert!(!world.resume_construction(&[builder], site).unwrap());
    assert_eq!(world.host_object(builder).unwrap().dozer_task_build_target(), None);
    let hp = world.host_object(site).unwrap().active_body_ledger.health.current;
    let cash = (
        world.get_player(0).unwrap().resources.supplies,
        world.get_player(1).unwrap().resources.supplies,
    );
    for _ in 0..300 {
        world.update_with_dt(1.0 / 30.0);
    }
    let current = world.host_object(site).unwrap();
    assert_eq!(current.work.construction.builder_id, None);
    assert_eq!(current.work.construction.percent, 0.0);
    assert_eq!(current.active_body_ledger.health.current, hp);
    assert!(current.status.under_construction);
    assert_eq!(current.owner_player_id, Some(1));
    assert_eq!(world.get_player(1).unwrap().statistics.structures_built(), 0);
    assert_eq!(
        (
            world.get_player(0).unwrap().resources.supplies,
            world.get_player(1).unwrap().resources.supplies
        ),
        cash
    );
    // ActionManager.cpp:446-449: once the sides are no longer ALLIES the
    // same builder cannot resume.
    world.roster.players.get_mut(&0).unwrap().alliance_team = 8;
    assert!(!world.can_resume_construction_of(builder, site));
}

#[test]
fn builder_frames_use_builder_handicap_and_power() {
    let mut first = world(false);
    let mut peer = world(true);
    let (site, builder) = resumed(&mut first);
    let (peer_site, _) = resumed(&mut peer);
    let cash = first.get_player(0).unwrap().resources.supplies;
    first_piece(&mut first, site);
    first_piece(&mut peer, peer_site);
    let current = first.host_object(site).unwrap();
    // Int(30*2) / 0.5 = 120 frames; full power is Int(30*2) = 60.
    assert!((current.work.construction.percent - 1.0 / 120.0).abs() < 0.00001);
    assert!((current.active_body_ledger.health.current - 2.0).abs() < 0.0001);
    assert_eq!(current.work.producer_id, Some(builder));
    assert_eq!(current.work.construction.builder_id, Some(builder));
    assert!(
        (peer.host_object(peer_site).unwrap().work.construction.percent - 1.0 / 60.0).abs() < 0.00001
    );
    for _ in 0..600 {
        if !first.host_object(site).unwrap().status.under_construction {
            break;
        }
        first.update_with_dt(1.0 / 30.0);
    }
    assert!(!first.host_object(site).unwrap().status.under_construction);
    assert_eq!(first.get_player(0).unwrap().statistics.structures_built(), 1);
    assert_eq!(first.get_player(0).unwrap().resources.supplies, cash);
}

#[test]
fn active_builder_is_exclusive() {
    let mut world = world(false);
    let (site, builder) = resumed(&mut world);
    let second = world
        .create_object_for_player("AlliedTimingDozer", 0, Vec3::new(-2.0, 0.0, 0.0))
        .unwrap();
    // ActionManager.cpp:475-478 rejects only once the builder's current task
    // is BUILD on this site, which DozerActionState::onEnter sets (cpp:1205).
    first_piece(&mut world, site);
    assert!(!world.can_resume_construction_of(second, site));
    assert_eq!(world.host_object(site).unwrap().work.construction.builder_id, Some(builder));
}
