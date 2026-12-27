use game_engine::common::{ini::ini_locomotor::LocomotorStore, system::DataChunkOutput};
use generals_main::game_logic::{
    AIState, GameLogic, GameMode, Object, ObjectId, Player, Team, ThingTemplate,
};
use generals_main::save_load::SnapshotBuilder;
use glam::Vec3;

// The map loader owns the built-in sides. Admit an independent, controllable
// player for the walkers and aircraft in each receiving world.
const MOVEMENT_OWNER: u32 = 4;

fn world(map: &std::path::Path) -> GameLogic {
    let mut world = GameLogic::new();
    let mut locomotors = LocomotorStore::new_owned();
    locomotors.apply_source("Locomotor RetryWalk\n Surfaces = GROUND\n Speed = 30\n Acceleration = 60\n TurnRate = 360\n Appearance = TWO_LEGS\nEnd\n").unwrap();
    world.admit_locomotor_definitions(locomotors).unwrap();
    world.admit_object_ini_sources([
        ("RetryWalk.ini".into(), "Object RetryWalker\n KindOf = SELECTABLE INFANTRY\n Locomotor = SET_NORMAL RetryWalk\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n".into()),
        ("RetryWideWalk.ini".into(), "Object RetryWideWalker\n KindOf = SELECTABLE INFANTRY\n Geometry = BOX\n GeometryMajorRadius = 8\n GeometryMinorRadius = 5\n GeometryHeight = 12\n Locomotor = SET_NORMAL RetryWalk\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n".into()),
    ]).unwrap();
    world.start_new_game(GameMode::SinglePlayer).unwrap();
    assert!(world.load_map(map.to_str().unwrap()));
    world.add_player(Player::new(MOVEMENT_OWNER, Team::USA, "Owner", true));
    world
}

fn aircraft_world(map: &std::path::Path) -> GameLogic {
    let mut world = GameLogic::new();
    let mut locomotors = LocomotorStore::new_owned();
    locomotors.apply_source("Locomotor RetryFly\n Surfaces = AIR\n Speed = 30\n MinSpeed = 10\n MinTurnSpeed = 10\n Acceleration = 60\n TurnRate = 120\n Appearance = WINGS\nEnd\n").unwrap();
    locomotors.apply_source("Locomotor RetryGround\n Surfaces = GROUND\n Speed = 30\n Acceleration = 60\n TurnRate = 120\n Appearance = TWO_LEGS\nEnd\n").unwrap();
    world.admit_locomotor_definitions(locomotors).unwrap();
    world.admit_object_ini_sources([
        ("RetryFly.ini".into(), "Object RetryFlyer\n KindOf = SELECTABLE VEHICLE AIRCRAFT\n Locomotor = SET_NORMAL RetryFly\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n".into()),
        ("RetryWideFly.ini".into(), "Object RetryWideFlyer\n KindOf = SELECTABLE VEHICLE AIRCRAFT\n Geometry = BOX\n GeometryMajorRadius = 8\n GeometryMinorRadius = 5\n GeometryHeight = 12\n Locomotor = SET_NORMAL RetryFly\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n".into()),
        ("RetryGround.ini".into(), "Object RetryGroundUnit\n KindOf = SELECTABLE INFANTRY\n Locomotor = SET_NORMAL RetryGround\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n".into()),
    ]).unwrap();
    world.start_new_game(GameMode::SinglePlayer).unwrap();
    assert!(world.load_map(map.to_str().unwrap()));
    world.add_player(Player::new(MOVEMENT_OWNER, Team::USA, "Owner", true));
    world
}

fn mark_unit_moving(world: &mut GameLogic, id: ObjectId) {
    use generals_main::game_logic::{AIState, ObjectAudio, SessionAudio};
    let mut audio = SessionAudio::default();
    let frame = world.get_frame();
    let actor = world.host_object_mut(id).unwrap();
    actor.set_ai_state(AIState::Moving, frame, &mut ObjectAudio::queue(&mut audio));
    assert!(actor.host_ai_is_moving());
}

#[path = "path_retry_owner/goal_registration.rs"]
mod goal_registration;
#[path = "path_retry_owner/restored_requests.rs"]
mod restored_requests;
#[path = "path_retry_owner/queued_searches.rs"]
mod queued_searches;
#[path = "path_retry_owner/tightening.rs"]
mod tightening;
