use super::*;
use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot};

fn land_airfield_world() -> (GameLogic, ObjectId, ObjectId) {
    let ini = r#"
Object HealingAirfield
 KindOf = STRUCTURE SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 500
  InitialHealth = 500
 End
 Behavior = ParkingPlaceBehavior Parking
  NumRows = 1
  NumCols = 2
  HealAmountPerSecond = 10
 End
End
Object HealingAirfieldJet
 KindOf = AIRCRAFT SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = JetAIUpdate JetAI
 End
End
"#;
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([("airfield-heal.ini".into(), ini.into())])
        .unwrap();
    let airfield = world
        .create_object("HealingAirfield", Team::USA, Vec3::ZERO)
        .unwrap();
    let jet = world
        .create_object("HealingAirfieldJet", Team::USA, Vec3::ZERO)
        .unwrap();
    world.host_object_mut(jet).unwrap().active_body_ledger.health.current = 50.0;
    (world, airfield, jet)
}

#[test]
fn saved_land_airfield_heals_on_its_original_frame() {
    let (mut source, airfield, jet) = land_airfield_world();
    let (mut restored, reused_airfield, reused_jet) = land_airfield_world();
    let (mut peer, peer_airfield, peer_jet) = land_airfield_world();
    assert_eq!((airfield, jet), (reused_airfield, reused_jet));
    assert_eq!((airfield, jet), (peer_airfield, peer_jet));

    source.timing.frame = 5;
    source.set_airfield_healee(airfield, jet, true);
    source.timing.frame = 10;
    peer.timing.frame = 100;
    peer.set_airfield_healee(peer_airfield, peer_jet, true);

    let builder = SnapshotBuilder::new();
    let bytes =
        generals_save::codec::encode(&builder.create_world_snapshot(&source).unwrap()).unwrap();
    let decoded: WorldSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();

    for frame in [10, 11, 16, 17] {
        source.timing.frame = frame;
        restored.timing.frame = frame;
        source.pulse_airfield_healees().unwrap();
        restored.pulse_airfield_healees().unwrap();
        let expected_health = if frame < 11 {
            50.0
        } else if frame < 17 {
            52.0
        } else {
            54.0
        };
        assert_eq!(
            source.host_object(jet).unwrap().active_body_ledger.health.current,
            expected_health
        );
        assert_eq!(
            restored.host_object(jet).unwrap().active_body_ledger.health.current,
            expected_health,
            "frame {frame}"
        );
        assert_eq!(peer.host_object(peer_jet).unwrap().active_body_ledger.health.current, 50.0);
    }
    peer.timing.frame = 106;
    peer.pulse_airfield_healees().unwrap();
    assert_eq!(peer.host_object(peer_jet).unwrap().active_body_ledger.health.current, 52.0);
}
