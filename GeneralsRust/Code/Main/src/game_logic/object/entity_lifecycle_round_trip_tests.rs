//! Native entity lifecycle envelope and attachment round-trip regressions.

use super::Object;
use crate::save_load::snapshot::object_lifecycle::ObjectLifecycleSnapshot;
use crate::game_logic::host_bone_fx_damage::HostBoneFxDamageData;
use generals_sim::object::lifetime::LifetimeTimer;
use crate::game_logic::host_upgrade_die::HostUpgradeDieData;
use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate, Weapon};

fn round_trip_lifecycle_snapshot(object: &Object) -> ObjectLifecycleSnapshot {
    let envelope = object.capture_object_lifecycle().expect("capture");
    let bytes = generals_save::codec::encode(&envelope).expect("encode saved lifecycle");
    generals_save::codec::decode_exact(&bytes).expect("decode saved lifecycle")
}

#[test]
fn representative_objects_capture_present_behavior_records() {
    let mut plain = Object::new(ThingTemplate::new("AuditRanger"), ObjectId(1), Team::USA);
    plain.life.death_effects.upgrade_die = Some(HostUpgradeDieData::new("Upgrade_AmericaScoutDrone"));
    assert!(round_trip_lifecycle_snapshot(&plain).behaviors.upgrade_die.is_some());

    let mut vehicle_t = ThingTemplate::new("AuditCrusader");
    vehicle_t.add_kind_of(KindOf::Vehicle);
    let mut vehicle = Object::new(vehicle_t, ObjectId(2), Team::USA);
    vehicle.armament.weapon = Some(Weapon::default());
    vehicle.squad.slaved_update = Some(Default::default());
    vehicle.life.demise.lifetime_update = Some(LifetimeTimer {
        expire_at_frame: 30,
        active: true,
    });
    assert!(round_trip_lifecycle_snapshot(&vehicle).behaviors.slaved_update.is_some());

    let mut bunker_t = ThingTemplate::new("AuditBunker");
    bunker_t.add_kind_of(KindOf::Structure);
    bunker_t.transport.garrison_contain_max = Some(8);
    let mut bunker = Object::new(bunker_t, ObjectId(3), Team::USA);
    bunker.life.death_effects.keep_object_die =
        Some(crate::game_logic::host_keep_object_die::HostKeepObjectDieData::default());
    assert!(round_trip_lifecycle_snapshot(&bunker).behaviors.keep_object_die.is_some());

    let mut factory_t = ThingTemplate::new("AuditBarracks");
    factory_t.add_kind_of(KindOf::Structure);
    factory_t.add_kind_of(KindOf::FSBarracks);
    let mut factory = Object::new(factory_t, ObjectId(4), Team::USA);
    factory.condition.healing.base_regenerate =
        Some(crate::game_logic::host_base_regenerate::HostBaseRegenerateData::default());
    assert!(round_trip_lifecycle_snapshot(&factory).behaviors.base_regenerate.is_some());
}

#[test]
fn boxed_bone_fx_keeps_saved_values_and_absent_default() {
    let mut residual = HostBoneFxDamageData::default();
    residual.transitions = 7;
    residual.last_fx = Some("FX_BoneDamageTransition".to_owned());

    let id = ObjectId(88);
    let mut source = Object::new(ThingTemplate::new("BoneFxWireTest"), id, Team::USA);
    let missing = round_trip_lifecycle_snapshot(&source);
    assert!(missing.behaviors.bone_fx_damage.is_none());

    let mut restored = Object::new(ThingTemplate::new("BoneFxWireTest"), id, Team::USA);
    restored.condition.damage.bone_fx_damage = Some(Box::new(HostBoneFxDamageData::default()));
    restored.condition.damage.bone_fx_damage.as_mut().unwrap().transitions = 2;
    restored.apply_object_lifecycle(&missing).expect("apply absent record");
    assert_eq!(restored.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 2);

    source.condition.damage.bone_fx_damage = Some(Box::new(residual));
    let envelope = round_trip_lifecycle_snapshot(&source);
    restored
        .apply_object_lifecycle(&envelope)
        .expect("apply BoneFX envelope");
    let restored_bone = restored.condition.damage.bone_fx_damage.expect("restored BoneFX residual");
    assert_eq!(restored_bone.transitions, 7);
    assert_eq!(
        restored_bone.last_fx.as_deref(),
        Some("FX_BoneDamageTransition")
    );
}
