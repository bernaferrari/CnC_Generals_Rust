//! Mine runtime binds from admitted module declarations
//! (MinefieldBehavior.cpp:59-69, DemoTrapUpdate.cpp:46-55), not the name.
use super::*;
use crate::game_logic::host_mines::{DemoTrapMode, HostMineKind};
use crate::game_logic::{Player, Team};
use glam::Vec3;

fn spawn(source: &str, name: &str) -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "mine-typed-admission.ini".into(),
                source.to_string(),
            )])
            .unwrap(),
        )
        .unwrap();
    world.add_player(Player::new(0, Team::China, "MineOwner", true));
    let id = world.create_object_for_player(name, 0, Vec3::ZERO).unwrap();
    (world, id)
}

#[test]
fn unnamed_minefield_module_binds_authored_fields() {
    let (world, id) = spawn(
        "Object AuthoredGroundHazard\n KindOf = IMMOBILE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nBehavior = MinefieldBehavior MineTag\n NumVirtualMines = 3\n Regenerates = Yes\n WorkersDetonate = Yes\n StopsRegenAfterCreatorDies = No\n RepeatDetonateMoveThresh = 7\nEnd\nEnd\n",
        "AuthoredGroundHazard",
    );
    let data = world.host_object(id).unwrap().effects.mine_data.as_ref().expect("admitted MinefieldBehavior");
    assert_eq!(data.kind, HostMineKind::LandMine);
    assert_eq!(data.num_virtual_mines, 3);
    assert_eq!(data.virtual_mines_remaining, 3);
    assert!(data.regenerates && data.workers_detonate);
    assert!(!data.stops_regen_after_creator_dies);
    assert!((data.repeat_detonate_move_thresh - 7.0).abs() < 1e-4);
}

#[test]
fn unnamed_demo_trap_module_binds_range_and_mode() {
    let (world, id) = spawn(
        "Object AuthoredTripCharge\n KindOf = IMMOBILE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nBehavior = DemoTrapUpdate TrapTag\n DefaultProximityMode = No\n TriggerDetonationRange = 42\nEnd\nEnd\n",
        "AuthoredTripCharge",
    );
    let data = world.host_object(id).unwrap().effects.mine_data.as_ref().expect("admitted DemoTrapUpdate");
    assert_eq!(data.kind, HostMineKind::DemoTrap);
    assert!((data.trigger_range - 42.0).abs() < 1e-4);
    assert_eq!(data.demo_trap_mode, DemoTrapMode::Manual);
}

#[test]
fn mine_name_without_mine_module_stays_inert() {
    let (world, id) = spawn(
        "Object ChinaStandardMine\n KindOf = IMMOBILE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n",
        "ChinaStandardMine",
    );
    assert!(world.host_object(id).unwrap().effects.mine_data.is_none());
}

// StickyBombUpdate.cpp:83-104 — timed vs remote is decided by
// whether the Object declares a LifetimeUpdate module, not by its name.
const STICKY_BODY: &str = " KindOf = IMMOBILE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nBehavior = StickyBombUpdate StickyTag\nEnd\n";

#[test]
fn sticky_without_lifetime_update_is_remote_even_with_timed_name() {
    let src = format!("Object AuthoredTimedC4\n{STICKY_BODY}End\n");
    let (world, id) = spawn(&src, "AuthoredTimedC4");
    let data = world.host_object(id).unwrap().effects.mine_data.as_ref().expect("admitted StickyBombUpdate");
    assert_eq!(data.kind, HostMineKind::RemoteDemoCharge);
    assert_eq!(data.detonate_at_frame, None);
}

#[test]
fn sticky_with_lifetime_update_is_timed_even_with_remote_name() {
    let src = format!(
        "Object AuthoredRemoteC4\n{STICKY_BODY}Behavior = LifetimeUpdate LifeTag\n MinLifetime = 5000\n MaxLifetime = 5000\nEnd\nEnd\n"
    );
    let (world, id) = spawn(&src, "AuthoredRemoteC4");
    let object = world.host_object(id).unwrap();
    let data = object.effects.mine_data.as_ref().expect("admitted StickyBombUpdate");
    assert_eq!(data.kind, HostMineKind::TimedDemoCharge);
    // StickyBombUpdate.cpp:83-104 + LifetimeUpdate.cpp:69-74: the native
    // LifetimeUpdate die frame owns expiry; no residual timer is installed.
    assert_eq!(data.detonate_at_frame, None, "LifetimeUpdate owns expiry");
    assert_eq!(
        data.next_ping_frame, None,
        "attachment starts the ping countdown"
    );
    let deadline = object
        .life.native_lifecycle
        .as_ref()
        .and_then(|lifecycle| lifecycle.first_lifetime_deadline())
        .expect("authored LifetimeUpdate die frame");
    assert_eq!(
        deadline,
        world.timing.frame + 150,
        "5000 ms authored lifetime → 150 frames, got {deadline}"
    );
}

/// MinefieldBehavior.cpp:59-112 — without an admitted mine module an unbound
/// template is an ordinary object; its name cannot authorize a detonation.
#[test]
fn unbound_mine_shaped_template_never_installs_a_mine() {
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("FixtureMineCart");
    template.add_kind_of(KindOf::Vehicle).set_health(100.0);
    world.definitions.templates.insert("FixtureMineCart".into(), template);
    let id = world
        .create_object("FixtureMineCart", Team::China, Vec3::ZERO)
        .unwrap();
    assert!(
        !world.manual_detonate_mine(id).unwrap(),
        "an ordinary object has no mine detonation module"
    );
    assert!(world.host_object(id).unwrap().is_alive());
}
