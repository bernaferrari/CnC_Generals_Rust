//! CPP OverlordContain157/188/205: physical payload and redirection phases.
use super::*;
use crate::command_system::{CommandType, GameCommand, ModifierKeys};
use crate::game_logic::{ContainAdmission, ContainModuleKind};

fn world() -> (GameLogic, ObjectId, ObjectId, ObjectId) {
    world_with_authored_deaths(None)
}
fn world_with_authored_deaths(
    definitions: Option<(ThingTemplate, ThingTemplate)>,
) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
    let mut owner = GameLogic::new();
    owner.battle.bounds.world_min = Vec3::ZERO;
    owner.battle.bounds.world_max = Vec3::splat(1000.0);
    owner.add_player(Player::new(1, Team::China, "OverlordOwner", true));
    let mut infantry = ThingTemplate::new("PhysicalBunkerInfantry");
    infantry
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    infantry.transport.transport_slot_count = Some(1);
    infantry.locomotion.locomotor_name = Some("BasicHumanLocomotor".into());
    infantry.set_authored_ai_update_interface(Some(true));
    infantry.locomotion.authored_locomotor_sets = Some(vec![
        crate::game_logic::host_upgrade_module::AuthoredLocomotorSet {
            kind: crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Normal,
            members: vec!["BasicHumanLocomotor".into()],
        },
    ]);
    if let Some((authored, payload)) = definitions {
        infantry = authored;
        owner.definitions.templates.insert(payload.name.clone(), payload);
    }
    if !owner.definitions.templates.contains_key("ChinaTankOverlordBattleBunker") {
        let mut payload = ThingTemplate::new("ChinaTankOverlordBattleBunker");
        payload.add_kind_of(KindOf::PortableStructure).set_health(100.0);
        payload.transport.contain_module.kind = ContainModuleKind::Transport;
        payload.transport.contain_module.slots = Some(5);
        payload.transport.contain_module.admission = ContainAdmission::InfantryOnly;
        payload.transport.contain_module.damage_percent_to_units = Some(0.5);
        owner.definitions.templates.insert(payload.name.clone(), payload);
    }
    owner.definitions.templates.insert(infantry.name.clone(), infantry);
    let unit = owner
        .create_object_for_player("PhysicalBunkerInfantry", 1, Vec3::new(50.0, 0.0, 50.0))
        .unwrap();
    let mut hull = ThingTemplate::new("ChinaTankOverlord");
    hull.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(1000.0);
    hull.transport.contain_module.kind = ContainModuleKind::Transport;
    hull.transport.contain_module.is_overlord_contain = true;
    hull.transport.contain_module.slots = Some(1);
    owner.definitions.templates.insert(hull.name.clone(), hull);
    let hull = owner
        .create_object_for_player("ChinaTankOverlord", 1, Vec3::new(50.0, 0.0, 50.0))
        .unwrap();
    let payload = owner
        .create_object_for_player("ChinaTankOverlordBattleBunker", 1, Vec3::new(50.0, 0.0, 50.0))
        .expect("physical bunker");
    owner.attach_overlord_portable_occupant(hull, payload);
    (owner, unit, hull, payload)
}
fn world_with_authored_death_source(source: &str) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
    let mut owner = GameLogic::new();
    owner.battle.bounds.world_min = Vec3::ZERO;
    owner.battle.bounds.world_max = Vec3::splat(1000.0);
    // Die OCLs resolve through the world's receiving catalog only; a global
    // store entry is never selected at execution.
    owner
        .admit_ocl_application_sources(&[
            "ObjectCreationList RiderDeathWitness\n CreateObject\n ObjectNames = RiderDeathWitness\n End\nEnd\nObjectCreationList PayloadDeathWitness\n CreateObject\n ObjectNames = PayloadDeathWitness\n End\nEnd\n".into(),
        ])
        .unwrap();
    owner
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "OwnedOverlordDeath.ini".into(),
                source.into(),
            )])
            .unwrap(),
        )
        .unwrap();
    owner.add_player(Player::new(1, Team::China, "OverlordOwner", true));
    let unit = owner
        .create_object_for_player("PhysicalBunkerInfantry", 1, Vec3::new(50.0, 0.0, 50.0))
        .unwrap();
    let hull = owner
        .create_object_for_player("ChinaTankOverlord", 1, Vec3::new(50.0, 0.0, 50.0))
        .unwrap();
    let payload = owner
        .create_object_for_player("ChinaTankOverlordBattleBunker", 1, Vec3::new(50.0, 0.0, 50.0))
        .expect("physical bunker");
    owner.attach_overlord_portable_occupant(hull, payload);
    (owner, unit, hull, payload)
}

fn enter(owner: &mut GameLogic, unit: ObjectId, hull: ObjectId) {
    assert!(owner.can_unit_enter_normal_target(unit, hull));
    owner.queue_command(GameCommand {
        command_type: CommandType::Enter { target_id: hull },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![unit],
        modifier_keys: ModifierKeys::default(),
    });
    owner.process_commands();
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, Some(hull));
    owner
        .update_ai(&[unit, hull], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
}
#[test]
fn overlord_enter_uses_actual_payload_roster_and_preserves_same_id_peer() {
    let (mut owner, unit, hull, payload) = world();
    let (peer, peer_unit, peer_hull, peer_payload) = world();
    assert_eq!((unit, hull, payload), (peer_unit, peer_hull, peer_payload));
    assert_eq!(owner.host_object(payload).unwrap().transit.passengers.max_transport, 5);
    enter(&mut owner, unit, hull);
    assert_eq!(
        owner.host_object(hull).unwrap().contained_units(),
        vec![payload]
    );
    assert_eq!(
        owner.host_object(payload).unwrap().contained_units(),
        vec![unit]
    );
    assert_eq!(owner.host_object(unit).unwrap().transit.contained_by, Some(payload));
    assert_eq!(owner.owned_script_containment(hull).unwrap().count, 1);
    assert_eq!(owner.owned_script_containment(hull).unwrap().max, 5);
    assert!(
        peer.host_object(payload)
            .unwrap()
            .contained_units()
            .is_empty()
    );
    owner.host_object_mut(hull).unwrap().status.disabled_subdued = true;
    assert!(!owner.can_unit_enter_normal_target(peer_unit, hull));
    assert!(!owner.evacuate_container_now(hull, false).unwrap());
    owner.host_object_mut(hull).unwrap().status.disabled_subdued = false;
    assert!(owner.evacuate_container_now(hull, false).unwrap());
    assert_eq!(owner.host_object(unit).unwrap().ai_state(), AIState::Exiting);
    owner.update_ai(&[unit], 1.0 / 30.0).unwrap();
    assert!(
        owner
            .host_object(payload)
            .unwrap()
            .contained_units()
            .is_empty()
    );
    assert_eq!(owner.host_object(unit).unwrap().transit.contained_by, None);
    assert_eq!(
        owner.host_object(hull).unwrap().contained_units(),
        vec![payload]
    );
}
#[test]
fn overlord_delete_detaches_payload_and_riders_before_physical_removal() {
    let (mut owner, unit, hull, payload) = world();
    enter(&mut owner, unit, hull);
    owner.destroy_object(hull).unwrap();
    assert!(owner.host_object(hull).unwrap().status.destroyed);
    assert!(!owner.host_object(hull).unwrap().transit.passengers.overlord_redirection_active);
    assert!(
        owner
            .host_object(hull)
            .unwrap()
            .contained_units()
            .is_empty()
    );
    assert!(owner.host_object(payload).unwrap().is_alive());
    assert!(
        owner
            .host_object(payload)
            .unwrap()
            .contained_units()
            .is_empty()
    );
    assert_eq!(owner.host_object(payload).unwrap().transit.contained_by, None);
    assert!(owner.host_object(unit).unwrap().is_alive());
    assert_eq!(owner.host_object(unit).unwrap().transit.contained_by, None);
}
#[test]
fn overlord_redirection_phase_survives_typed_lifecycle_record() {
    let (mut owner, _, hull, payload) = world();
    let saved = owner
        .host_object(hull)
        .unwrap()
        .capture_object_lifecycle()
        .expect("valid lifecycle capture");
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let decoded = generals_save::codec::decode_exact(&bytes).unwrap();
    owner
        .host_object_mut(hull)
        .unwrap()
        .transit.passengers.overlord_redirection_active = false;
    owner
        .host_object_mut(hull)
        .unwrap()
        .transit.passengers.overlord_portable_occupant = None;
    owner
        .host_object_mut(hull)
        .unwrap()
        .apply_object_lifecycle(&decoded)
        .unwrap();
    assert_eq!(owner.redirected_containment_owner(hull), payload);
    let outer = owner.host_object_mut(hull).unwrap();
    outer.transit.passengers.overlord_redirection_active = false;
    let saved_inactive = outer
        .capture_object_lifecycle()
        .expect("valid lifecycle capture");
    outer.transit.passengers.overlord_redirection_active = true;
    outer
        .apply_object_lifecycle(&saved_inactive)
        .unwrap();
    assert_eq!(owner.redirected_containment_owner(hull), hull);
    assert_eq!(owner.owned_script_containment(hull).unwrap().max, 1);
}
#[test]
fn overlord_on_die_deactivates_then_completes_installed_payload_before_removal() {
    let (mut owner, unit, hull, payload) = world();
    enter(&mut owner, unit, hull);
    assert!(
        owner
            .objects
            .get_mut(&hull)
            .unwrap()
            .kill(0, &mut owner.feedback.health_events)
    );
    let _ = owner.mark_object_for_destruction(hull, None);
    assert!(!owner.host_object(hull).unwrap().transit.passengers.overlord_redirection_active);
    assert_eq!(
        owner.host_object(hull).unwrap().transit.passengers.overlord_portable_occupant,
        None
    );
    assert!(
        owner
            .host_object(hull)
            .unwrap()
            .contained_units()
            .is_empty()
    );
    assert!(!owner.host_object(payload).unwrap().is_alive());
    assert!(
        owner
            .host_object(payload)
            .unwrap()
            .contained_units()
            .is_empty()
    );
    assert_eq!(owner.host_object(payload).unwrap().transit.contained_by, None);
    assert_eq!(owner.host_object(unit).unwrap().transit.contained_by, None);
    assert_eq!(
        owner.host_object(unit).unwrap().active_body_ledger.health.current,
        50.0,
        "retail bunker DamagePercentToUnits=50% is applied synchronously"
    );
    // All three identities are still installed at this observation point.
    assert!(owner.host_object(hull).is_some());
    assert!(owner.host_object(payload).is_some());
    assert!(owner.host_object(unit).is_some());
}

const AUTHORED_OVERLORD_SOURCE: &str = r#"
Object PhysicalBunkerInfantry
  KindOf = INFANTRY SELECTABLE CAN_ATTACK
  TransportSlotCount = 1
  Locomotor = SET_NORMAL BasicHumanLocomotor
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface ModuleTag_AI
  End
  Behavior = InstantDeathBehavior ModuleTag_Death
    OCL = RiderDeathWitness
  End
End
Object ChinaTankOverlord
  KindOf = VEHICLE CAN_ATTACK
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = OverlordContain ModuleTag_Contain
    Slots = 1
    AllowInsideKindOf = PORTABLE_STRUCTURE
  End
End
Object ChinaTankOverlordBattleBunker
  KindOf = VEHICLE PORTABLE_STRUCTURE CAN_ATTACK
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = TransportContain ModuleTag_Contain
    Slots = 5
    AllowInsideKindOf = INFANTRY
    DamagePercentToUnits = 100%
  End
  Behavior = InstantDeathBehavior ModuleTag_Death
    OCL = PayloadDeathWitness
  End
End
Object RiderDeathWitness
 KindOf = IMMOBILE
 Body = ActiveBody WitnessBody
  MaxHealth = 1
  InitialHealth = 1
 End
End
Object PayloadDeathWitness
 KindOf = IMMOBILE
 Body = ActiveBody WitnessBody
  MaxHealth = 1
  InitialHealth = 1
 End
End
"#;

#[test]
fn authored_payload_contain_death_precedes_instant_death_creation_callback() {
    let (mut owner, unit, hull, child) = world_with_authored_death_source(AUTHORED_OVERLORD_SOURCE);
    let peer_source = AUTHORED_OVERLORD_SOURCE.replace("100%", "25%");
    let (peer, _, _, _) = world_with_authored_death_source(&peer_source);
    assert_eq!(
        peer.definitions.templates["ChinaTankOverlordBattleBunker"]
            .transport.contain_module
            .damage_percent_to_units,
        Some(0.25),
        "same-name admitted payloads retain each world's authored damage percentage"
    );
    assert_eq!(
        owner.definitions.templates["ChinaTankOverlordBattleBunker"]
            .transport.contain_module
            .damage_percent_to_units,
        Some(1.0)
    );
    enter(&mut owner, unit, hull);
    assert!(
        owner
            .objects
            .get_mut(&hull)
            .unwrap()
            .kill(0, &mut owner.feedback.health_events)
    );
    let _ = owner.mark_object_for_destruction(hull, None);
    let rider_witness = owner
        .host_objects()
        .registered_values()
        .find(|object| object.identity.template_name == "RiderDeathWitness")
        .expect("actual rider InstantDeath OCL")
        .id;
    let payload_witness = owner
        .host_objects()
        .registered_values()
        .find(|object| object.identity.template_name == "PayloadDeathWitness")
        .expect("actual payload InstantDeath OCL")
        .id;
    assert!(
        rider_witness.0 < payload_witness.0,
        "child contain onDie must finish before its later InstantDeath effect"
    );
    assert_eq!(owner.host_object(unit).unwrap().transit.contained_by, None);
    assert!(
        owner
            .host_object(child)
            .unwrap()
            .contained_units()
            .is_empty()
    );
}

#[test]
fn malformed_overlord_phase_restore_keeps_running_owner_and_same_id_peer() {
    use crate::save_load::snapshot::{SnapshotBuilder, apply_world_lifecycle};
    let (mut owner, unit, hull, payload) = world_with_authored_death_source(AUTHORED_OVERLORD_SOURCE);
    let (peer, peer_unit, peer_hull, peer_payload) =
        world_with_authored_death_source(AUTHORED_OVERLORD_SOURCE);
    assert_eq!((unit, hull, payload), (peer_unit, peer_hull, peer_payload));
    enter(&mut owner, unit, hull);
    let mut tail = SnapshotBuilder::new().create_world_snapshot(&owner).expect("valid lifecycle capture");
    let envelope = &mut tail.objects.get_mut(&hull).unwrap().lifecycle;
    let phase = envelope
        .components
        .overlord_addon
        .as_mut()
        .expect("capture records the active Overlord phase");
    assert!(phase.redirection_active);
    assert_eq!(phase.portable_occupant, Some(payload));
    // A Helix portable is separate from the passenger roster. This payload
    // is still an ordinary passenger in the receiving Overlord's roster.
    phase.helix_transport = true;
    let error = apply_world_lifecycle(&tail, &mut owner)
        .expect_err("reject an authored containment role with an incompatible receiving roster");
    assert!(error.to_string().contains("has invalid portable structure ID"));
    assert_eq!(owner.redirected_containment_owner(hull), payload);
    assert_eq!(owner.host_object(unit).unwrap().transit.contained_by, Some(payload));
    assert_eq!(peer.redirected_containment_owner(peer_hull), peer_payload);
    assert_eq!(peer.host_object(peer_unit).unwrap().transit.contained_by, None);
}

#[test]
fn active_overlord_restore_rejects_wrong_child_and_admits_object_rosters() {
    use crate::save_load::snapshot::{
        SnapshotBuilder, WorldSnapshot, apply_world_lifecycle,
    };
    let (mut owner, unit, hull, payload) = world_with_authored_death_source(AUTHORED_OVERLORD_SOURCE);
    let (mut peer, peer_unit, peer_hull, peer_payload) =
        world_with_authored_death_source(AUTHORED_OVERLORD_SOURCE);
    assert_eq!((unit, hull, payload), (peer_unit, peer_hull, peer_payload));
    enter(&mut owner, unit, hull);
    let foreign = peer
        .create_object_for_player("PhysicalBunkerInfantry", 1, Vec3::ZERO)
        .unwrap();
    assert!(owner.host_object(foreign).is_none());
    let mut saved = SnapshotBuilder::new()
        .create_world_snapshot(&owner)
        .expect("valid lifecycle capture");
    let valid = saved.objects[&hull].lifecycle.clone();
    for wrong_child in [None, Some(hull), Some(unit), Some(foreign)] {
        let mut malformed = owner.host_object(hull).unwrap().clone();
        malformed.transit.passengers.overlord_portable_occupant = wrong_child;
        *saved.objects.get_mut(&hull).unwrap().lifecycle = malformed
            .capture_object_lifecycle()
            .expect("valid lifecycle capture");
        assert!(apply_world_lifecycle(&saved, &mut owner).is_err());
        assert_eq!(owner.redirected_containment_owner(hull), payload);
        assert_eq!(owner.host_object(payload).unwrap().transit.contained_by, Some(hull));
        assert_eq!(owner.host_object(unit).unwrap().transit.contained_by, Some(payload));
        assert_eq!(peer.redirected_containment_owner(peer_hull), peer_payload);
        assert_eq!(peer.host_object(peer_unit).unwrap().transit.contained_by, None);
    }
    saved.objects.get_mut(&hull).unwrap().lifecycle = valid;
    let builder = SnapshotBuilder::new();
    let bytes = builder.create_world_snapshot(&owner).unwrap().to_bytes().unwrap();
    owner.host_object_mut(hull).unwrap().transit.occupants.clear();
    owner.host_object_mut(payload).unwrap().transit.contained_by = None;
    assert!(apply_world_lifecycle(&saved, &mut owner).is_err());

    let archive = WorldSnapshot::from_bytes(&bytes).unwrap();
    builder.restore_from_snapshot(&archive, &mut owner).unwrap();
    assert_eq!(owner.redirected_containment_owner(hull), payload);
    assert!(
        owner
            .host_object(hull)
            .unwrap()
            .contained_units()
            .contains(&payload)
    );
    assert_eq!(owner.host_object(payload).unwrap().transit.contained_by, Some(hull));
    assert_eq!(peer.host_object(peer_unit).unwrap().transit.contained_by, None);
}
