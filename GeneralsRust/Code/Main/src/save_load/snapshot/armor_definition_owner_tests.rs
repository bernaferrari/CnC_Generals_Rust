//! Encoded continuation uses the receiving world's immutable Armor.ini rows.
use super::*;

fn receiving_world(coefficient: f32) -> GameLogic {
    let mut catalog = generals_sim::armor::ArmorDefinitions::new();
    let mut row = generals_sim::armor::ArmorTemplate::new();
    row.set_default(coefficient);
    catalog.register_template("SharedArmor", row);
    let mut world = GameLogic::new();
    world.rules.combat_rules.armor_definitions = Some(std::sync::Arc::new(catalog));
    let mut template = ThingTemplate::new("ReceivingArmor");
    template.set_health(100.0);
    template.body.armor_sets.push(HostArmorSet {
        conditions: 0,
        armor: Some("SharedArmor".into()),
        damage_fx: None,
    });
    world.definitions.templates.insert("ReceivingArmor".into(), template);
    world
}

#[test]
fn encoded_save_armor_continuation_uses_receiving_catalog_and_preserves_peer() {
    let mut source = receiving_world(0.25);
    let id = source
        .create_object("ReceivingArmor", Team::USA, Vec3::ZERO)
        .unwrap();
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded: WorldSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();

    // The same authored name resolves independently in each receiving session.
    let mut peer = receiving_world(0.5);
    let peer_id = peer
        .create_object("ReceivingArmor", Team::USA, Vec3::ZERO)
        .unwrap();
    assert_eq!(id, peer_id);
    let mut restored = receiving_world(0.25);
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    let damage = crate::game_logic::combat::DamageType::Explosive;
    let mut events = crate::game_logic::HostHealthEvents::default();
    source
        .host_object_mut(id)
        .unwrap()
        .take_damage_from_typed(20.0, None, damage, 0, &mut events);
    restored
        .host_object_mut(id)
        .unwrap()
        .take_damage_from_typed(20.0, None, damage, 0, &mut events);
    peer.host_object_mut(peer_id)
        .unwrap()
        .take_damage_from_typed(20.0, None, damage, 0, &mut events);
    assert_eq!(source.host_object(id).unwrap().active_body_ledger.health.current, 95.0);
    assert_eq!(restored.host_object(id).unwrap().active_body_ledger.health.current, 95.0);
    assert_eq!(peer.host_object(peer_id).unwrap().active_body_ledger.health.current, 90.0);

}
