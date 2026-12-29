use crate::game_logic::combat::DamageType;
use crate::game_logic::object::DamageHitContext;
use crate::game_logic::{GameLogic, ObjectId};
use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

fn world() -> (GameLogic, [ObjectId; 3]) {
    let mut world = GameLogic::new();
    for (id, team) in [(1, Team::USA), (2, Team::GLA), (3, Team::China)] {
        world.add_player(Player::new(id, team, "SavedHistory", id == 1));
    }
    let mut ids = Vec::new();
    for (name, player, kind) in [
        ("SavedHistoryVictim", 1, KindOf::Infantry),
        ("SavedHistoryUnit", 2, KindOf::Infantry),
        ("SavedHistoryProjectile", 3, KindOf::Projectile),
    ] {
        let mut template = ThingTemplate::new(name);
        template.set_health(1000.0).add_kind_of(kind);
        world.definitions.templates.insert(name.into(), template);
        ids.push(
            world
                .create_object_for_player(name, player, glam::Vec3::ZERO)
                .unwrap(),
        );
    }
    (world, ids.try_into().unwrap())
}

fn hit(world: &mut GameLogic, victim: ObjectId, source: ObjectId, frame: u32, kind: DamageType) {
    world.timing.frame = frame;
    let context = DamageHitContext::new(world.host_object(source), None, kind);
    world
        .apply_owned_damage(
            victim,
            1.0,
            Some(source),
            kind,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            &context,
        )
        .unwrap();
}

#[test]
fn normal_world_codec_preserves_selected_attacker_and_next_frame_future() {
    let (mut original, [victim, unit, projectile]) = world();
    hit(
        &mut original,
        victim,
        unit,
        u32::MAX,
        DamageType::Unresistable,
    );
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&original).unwrap();
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&encoded).unwrap();
    let mut loaded = GameLogic::new();
    loaded.definitions.templates = original.definitions.templates.clone();
    for (id, team) in [(1, Team::USA), (2, Team::GLA), (3, Team::China)] {
        loaded.add_player(Player::new(id, team, "SavedHistory", id == 1));
    }
    builder
        .restore_from_snapshot(&decoded, &mut loaded)
        .unwrap();
    assert_eq!(
        loaded.host_object(victim).unwrap().condition.damage.last_damage_source,
        Some(unit)
    );
    assert_eq!(
        loaded.host_object(victim).unwrap().active_body_ledger.last_damage_timestamp,
        Some(u32::MAX)
    );
    assert_eq!(
        loaded.host_object(victim).unwrap().active_body_ledger.previous_health,
        original.host_object(victim).unwrap().active_body_ledger.previous_health
    );
    assert_eq!(loaded.host_object(victim).unwrap().active_body_ledger.previous_health, 1000.0);
    for owner in [&mut original, &mut loaded] {
        hit(owner, victim, projectile, 0, DamageType::Falling);
        assert_eq!(
            owner.host_object(victim).unwrap().condition.damage.last_damage_source,
            Some(unit)
        );
        assert_eq!(
            owner.host_object(victim).unwrap().active_body_ledger.last_damage_timestamp,
            Some(u32::MAX)
        );
        assert_eq!(
            owner.host_object(victim).unwrap().active_body_ledger.last_damage_info_type,
            Some(DamageType::Unresistable)
        );
        assert!(owner.get_player(1).unwrap().get_attacked_by(2));
        assert!(!owner.get_player(1).unwrap().get_attacked_by(3));
    }
    assert_eq!(
        original.host_object(victim).unwrap().active_body_ledger.health.current,
        loaded.host_object(victim).unwrap().active_body_ledger.health.current
    );
    // Current source disappearance is resolved afresh after restoration.
    original.host_objects_mut().remove(&unit);
    loaded.host_objects_mut().remove(&unit);
    for owner in [&mut original, &mut loaded] {
        hit(owner, victim, projectile, 0, DamageType::Falling);
        assert_eq!(
            owner.host_object(victim).unwrap().condition.damage.last_damage_source,
            Some(projectile)
        );
        assert!(owner.get_player(1).unwrap().get_attacked_by(3));
    }
}

#[test]
fn enhanced_section_damage_continues_after_encoded_world_restore() {
    use crate::game_logic::hit_cause::Cause;
    use generals_sim::world_rules::MotionRules;
    use glam::Vec3;

    let (mut original, _) = world();
    original.rules.motion_rules = MotionRules::Enhanced;
    let mut building = ThingTemplate::new("SavedHistoryWall");
    building.set_health(1000.0).add_kind_of(KindOf::Structure);
    original.definitions.templates.insert(building.name.clone(), building);
    let id = original
        .create_object_for_player("SavedHistoryWall", 1, Vec3::ZERO)
        .unwrap();
    let center = original.host_object(id).unwrap().get_position();
    original.note_section_damage(id, center + Vec3::X * 10., 80., Cause::Shell);
    original.note_section_damage(id, center, 8., Cause::Blast);

    let builder = crate::save_load::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&original).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let (mut restored, _) = world();
    restored.definitions.templates = original.definitions.templates.clone();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();

    for owner in [&mut original, &mut restored] {
        let wall = owner.host_object(id).unwrap();
        assert_eq!(wall.condition.damage.section_damage, [82., 2., 2., 2.]);
        assert_eq!(wall.broken_side(), Some([1., 0.]));
        // Opposing damage cancels the lean only if the first hit survived loading.
        owner.note_section_damage(id, center - Vec3::X * 10., 80., Cause::Shell);
        let wall = owner.host_object(id).unwrap();
        assert_eq!(wall.condition.damage.section_damage, [82., 82., 2., 2.]);
        assert_eq!(wall.broken_side(), None);
    }
}

#[test]
fn malformed_saved_history_is_rejected_before_receiving_state_mutation() {
    let (mut receiving, [victim, unit, _]) = world();
    hit(&mut receiving, victim, unit, 83, DamageType::Falling);
    let pose = receiving
        .host_object(victim)
        .unwrap()
        .get_transform_matrix();
    let builder = crate::save_load::SnapshotBuilder::new();
    for corrupt in 0..9 {
        let mut saved = builder.create_world_snapshot(&receiving).unwrap();
        let body = &mut saved
            .objects
            .get_mut(&victim)
            .unwrap()
            .lifecycle
            .runtime
            .body;
        match corrupt {
            0 => body.source_id = Some(ObjectId(0)),
            1 => body.previous_health = f32::NAN,
            2 => body.previous_health = f32::INFINITY,
            3 => body.damage_state = 99,
            4 => body.initial_health = f32::NAN,
            5 => body.initial_health = f32::NEG_INFINITY,
            6 => body.section_damage[0] = -1.0,
            7 => body.section_damage[2] = f32::NAN,
            _ => body.section_damage[3] = f32::INFINITY,
        }
        let bytes = generals_save::codec::encode(&saved).unwrap();
        assert!(crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).is_err());
        assert!(
            builder
                .restore_from_snapshot(&saved, &mut receiving)
                .is_err()
        );
        let object = receiving.host_object(victim).unwrap();
        assert_eq!(object.condition.damage.last_damage_source, Some(unit));
        assert_eq!(object.active_body_ledger.last_damage_timestamp, Some(83));
        assert_eq!(object.get_transform_matrix(), pose);
        assert!(receiving.get_player(1).unwrap().get_attacked_by(2));
    }
}

#[test]
fn normal_encoded_world_preserves_same_current_health_body_enum_and_ai_dead_flag() {
    use generals_sim::object::BodyDamageType;
    let (mut original, [victim, _, _]) = world();
    {
        let object = original.host_object_mut(victim).unwrap();
        assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
        // CPP SAME_CURRENTHEALTH deliberately does not recalculate state when
        // increasing maximum. Its saved enum can differ from a fresh HP ratio.
        object.set_body_max_health(4000.0);
        object.status.effectively_dead = true;
    }
    let builder = crate::save_load::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&original).unwrap();
    let encoded = generals_save::codec::encode(&saved).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&encoded).unwrap();
    let (mut restored, _) = world();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    let object = restored.host_object(victim).unwrap();
    assert_eq!(
        (object.active_body_ledger.health.current, object.active_body_ledger.health.maximum),
        (1000.0, 4000.0)
    );
    assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
    assert!(
        object.status.effectively_dead,
        "saved AI-dead with positive HP must not be cleared"
    );
}

#[test]
fn normal_save_preserves_distinct_initial_health_and_both_kill_receipt_values() {
    let (mut original, [victim, unit, _]) = world();
    original.host_object_mut(victim).unwrap().active_body_ledger.initial_health = 333.0;
    original
        .host_object_mut(victim)
        .unwrap()
        .active_body_ledger.kill_experience_awarded = true;
    original
        .host_object_mut(unit)
        .unwrap()
        .active_body_ledger.kill_experience_awarded = false;
    let builder = crate::save_load::SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&original).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let (mut restored, _) = world();
    // Reused owner state must not survive the authoritative saved false.
    restored
        .host_object_mut(unit)
        .unwrap()
        .active_body_ledger.kill_experience_awarded = true;
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(restored.host_object(victim).unwrap().active_body_ledger.initial_health, 333.0);
    assert_eq!(restored.host_object(victim).unwrap().active_body_ledger.health.maximum, 1000.0);
    assert!(
        restored
            .host_object(victim)
            .unwrap()
            .active_body_ledger.kill_experience_awarded
    );
    assert!(!restored.host_object(unit).unwrap().active_body_ledger.kill_experience_awarded);
    for world in [&mut original, &mut restored] {
        world
            .host_object_mut(victim)
            .unwrap()
            .set_initial_health_percent(50);
        let object = world.host_object(victim).unwrap();
        assert_eq!(object.active_body_ledger.health.current, 166.5);
        assert_eq!(object.active_body_ledger.previous_health, 1000.0);
        assert!(object.active_body_ledger.kill_experience_awarded);
        assert!(!object.status.on_die_started);
    }
}
