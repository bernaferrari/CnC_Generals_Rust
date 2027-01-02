//! The typed team-factory record carries visitation order, never alphabetic or ID order.
use crate::game_logic::TeamFactoryFixture as _;
use super::player_team_persist::{
    TeamFactoryChunkPersist, apply_teams_to_factory, capture_team_factory_chunk,
};
use crate::game_logic::GameLogic;

fn definitions(world: &GameLogic, owner: &str, controller: u32) {
    let mut factory = world.team_factory.lock().unwrap();
    for name in ["Zulu", "Alpha"] {
        factory
            .init_team_owned(name.into(), owner.into(), false, None, Some(controller))
            .unwrap();
    }
}
#[test]
fn team_prototype_admission_order_round_trips_typed_record() {
    let source = GameLogic::new();
    let destination = GameLogic::new();
    let peer = GameLogic::new();
    definitions(&source, "SourceOwner", 7);
    definitions(&destination, "ReceivingOwner", 2);
    definitions(&peer, "PeerOwner", 3);
    source
        .team_factory
        .lock()
        .unwrap()
        .restore_prototype_admission_order(&["Alpha".into(), "Zulu".into()])
        .unwrap();
    let saved = capture_team_factory_chunk(&source.team_factory).unwrap();
    assert_eq!(
        saved
            .prototypes
            .iter()
            .map(|prototype| prototype.team_name.as_str())
            .collect::<Vec<_>>(),
        ["Alpha", "Zulu"]
    );
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let restored: TeamFactoryChunkPersist = generals_save::codec::decode_exact(&bytes).unwrap();
    apply_teams_to_factory(&destination.team_factory, &restored).unwrap();
    assert_eq!(
        destination.team_factory.lock().unwrap().prototype_names(),
        ["Alpha", "Zulu"]
    );
    assert_eq!(
        peer.team_factory.lock().unwrap().prototype_names(),
        ["Zulu", "Alpha"]
    );
    let factory = destination.team_factory.lock().unwrap();
    let restored = factory.owned_team_prototypes_for_controller(7);
    assert_eq!(restored.len(), 2);
    assert!(
        restored
            .iter()
            .all(|prototype| prototype.get_owner_name().as_str() == "ReceivingOwner")
    );
    assert!(factory.owned_team_prototypes_for_controller(2).is_empty());
    assert_eq!(
        peer.team_factory
            .lock()
            .unwrap()
            .admitted_prototype_controller("Alpha"),
        Some(Some(3))
    );
}
