//! Fire spread, ignition, and flammable-object lifecycle tests.

use super::*;

#[test]
fn fire_spread_tree_ignites_neighbor() {
    use crate::game_logic::host_fire_spread::{admit_fire_fixture, TREE_SPREAD_TRY_RANGE};

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA", "DogwoodTreeB"], &[]);
    let a = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::new(0.0, 0.0, 0.0))
        .expect("a");
    let b = logic
        .create_object(
            "DogwoodTreeB",
            Team::Neutral,
            Vec3::new(TREE_SPREAD_TRY_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("b");
    assert!(logic.host_object(a).unwrap().has_fire_spread());
    assert!(logic.host_object(b).unwrap().has_fire_spread());

    assert!(logic.ignite_object_fire_spread(a, &mut crate::game_logic::ScriptPresentationEffects::default()));
    // Populate partition cells before the spread pass (C++ update phase).
    logic
        .update_owned_partition_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    // Force spread due immediately.
    {
        let o = logic.host_object_mut(a).unwrap();
        if let Some(fs) = o.condition.damage.fire_spread.as_mut() {
            fs.next_spread_frame = 0;
        }
    }
    logic.set_current_frame(30);
    logic.update_fire_spread().unwrap();
    assert!(
        logic.host_object(a).unwrap().condition.damage.fire_spread.as_ref().unwrap().next_spread_frame
            > logic.get_current_frame() as u32,
        "aflame tree must attempt spread"
    );
    assert!(
        logic
            .host_object(b)
            .and_then(|o| o.condition.damage.fire_spread.as_ref().map(|f| f.is_aflame()))
            .unwrap_or(false),
        "neighbor within range must ignite"
    );
}

#[test]
fn effectively_dead_aflame_object_keeps_spreading_fire_like_cpp() {
    // C++ GameLogic::update (GameLogic.cpp:3700-3725) calls every due sleepy
    // update without an isEffectivelyDead check, and FireSpreadUpdate::update
    // (FireSpreadUpdate.cpp:93-131) only tests OBJECT_STATUS_AFLAME. A burning
    // object retained after death (e.g. SlowDeath) still spreads fire.
    use crate::game_logic::host_fire_spread::{admit_fire_fixture, TREE_SPREAD_TRY_RANGE};

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA", "DogwoodTreeB"], &[]);
    let a = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::new(0.0, 0.0, 0.0))
        .expect("a");
    let b = logic
        .create_object(
            "DogwoodTreeB",
            Team::Neutral,
            Vec3::new(TREE_SPREAD_TRY_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("b");
    assert!(logic.ignite_object_fire_spread(
        a,
        &mut crate::game_logic::ScriptPresentationEffects::default()
    ));
    {
        let o = logic.host_object_mut(a).unwrap();
        o.status.effectively_dead = true;
        if let Some(fs) = o.condition.damage.fire_spread.as_mut() {
            fs.next_spread_frame = 0;
        }
    }
    logic
        .update_owned_partition_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    logic.set_current_frame(30);
    logic.update_fire_spread().unwrap();
    assert!(
        logic
            .host_object(b)
            .and_then(|o| o.condition.damage.fire_spread.as_ref().map(|f| f.is_aflame()))
            .unwrap_or(false),
        "dead-but-retained aflame source must still ignite its neighbor"
    );
}

#[test]
fn fire_spread_lights_effectively_dead_neighbor_like_cpp() {
    // C++ FireSpreadUpdate.cpp:118 PartitionManager::getClosestObject with
    // PartitionFilterFlammable (FireSpreadUpdate.cpp:36-48): only "has a
    // FlammableUpdate that wouldIgnite". PartitionManager.cpp:3267-3288 has
    // no death check, so a dead-but-retained flammable neighbour is lit.
    use crate::game_logic::host_fire_spread::{admit_fire_fixture, TREE_SPREAD_TRY_RANGE};

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA", "DogwoodTreeB"], &[]);
    let a = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::new(0.0, 0.0, 0.0))
        .expect("a");
    let b = logic
        .create_object(
            "DogwoodTreeB",
            Team::Neutral,
            Vec3::new(TREE_SPREAD_TRY_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("b");
    assert!(logic.ignite_object_fire_spread(
        a,
        &mut crate::game_logic::ScriptPresentationEffects::default()
    ));
    logic.host_object_mut(b).unwrap().status.effectively_dead = true;
    if let Some(fs) = logic.host_object_mut(a).unwrap().condition.damage.fire_spread.as_mut() {
        fs.next_spread_frame = 0;
    }
    logic
        .update_owned_partition_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    logic.set_current_frame(30);
    logic.update_fire_spread().unwrap();
    assert!(
        logic
            .host_object(b)
            .and_then(|o| o.condition.damage.fire_spread.as_ref().map(|f| f.is_aflame()))
            .unwrap_or(false),
        "dead-but-retained flammable neighbour must be lit"
    );
}

#[test]
fn fire_spread_skips_destroyed_and_aflame_neighbours_and_isolates_peer_world() {
    // FireSpreadUpdate.cpp:118 getClosestObject +
    // PartitionFilterFlammable::allow (FireSpreadUpdate.cpp:36-48) admits only
    // objects whose FlammableUpdate wouldIgnite() (false once AFLAME/BURNED);
    // destroyed objects have left the partition. No isAlive check. Same IDs in
    // a peer world must be untouched.
    use crate::game_logic::host_fire_spread::{admit_fire_fixture, TREE_SPREAD_TRY_RANGE};

    let build = || {
        let mut logic = GameLogic::new();
        admit_fire_fixture(&mut logic, &["DogwoodTreeA", "DogwoodTreeB"], &[]);
        let mk = |logic: &mut GameLogic, name: &str, x: f32| {
            logic
                .create_object(name, Team::Neutral, Vec3::new(x, 0.0, 0.0))
                .expect("tree")
        };
        let src = mk(&mut logic, "DogwoodTreeA", 0.0);
        let destroyed = mk(&mut logic, "DogwoodTreeB", TREE_SPREAD_TRY_RANGE * 0.1);
        let aflame = mk(&mut logic, "DogwoodTreeB", TREE_SPREAD_TRY_RANGE * 0.2);
        let dead = mk(&mut logic, "DogwoodTreeB", TREE_SPREAD_TRY_RANGE * 0.4);
        let far = mk(&mut logic, "DogwoodTreeB", TREE_SPREAD_TRY_RANGE * 0.8);
        (logic, [src, destroyed, aflame, dead, far])
    };
    let lit = |logic: &GameLogic, id| {
        logic
            .host_object(id)
            .and_then(|o| o.condition.damage.fire_spread.as_ref().map(|f| f.is_aflame()))
            .unwrap_or(false)
    };

    let (mut logic, [src, destroyed, aflame, dead, far]) = build();
    let (peer, peer_ids) = build();
    assert_eq!(peer_ids, [src, destroyed, aflame, dead, far]);

    let fx = &mut crate::game_logic::ScriptPresentationEffects::default();
    assert!(logic.ignite_object_fire_spread(src, fx));
    assert!(logic.ignite_object_fire_spread(aflame, fx));
    logic.host_object_mut(destroyed).unwrap().status.destroyed = true;
    logic.host_object_mut(dead).unwrap().status.effectively_dead = true;
    for id in [src, aflame] {
        if let Some(fs) = logic.host_object_mut(id).unwrap().condition.damage.fire_spread.as_mut() {
            fs.next_spread_frame = u32::MAX;
        }
    }
    if let Some(fs) = logic.host_object_mut(src).unwrap().condition.damage.fire_spread.as_mut() {
        fs.next_spread_frame = 0;
    }
    logic
        .update_owned_partition_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    logic.set_current_frame(30);
    logic.update_fire_spread().unwrap();

    assert!(!lit(&logic, destroyed), "destroyed neighbour left the partition");
    assert!(
        lit(&logic, dead),
        "closest wouldIgnite neighbour (dead-but-retained) wins like C++"
    );
    assert!(!lit(&logic, far), "only the single closest candidate ignites");
    for id in peer_ids {
        assert!(!lit(&peer, id), "peer world same-ID object must stay unlit");
    }
}

/// C++ ActiveBody.cpp:585-596 calls every damage module only when current
/// health actually decreases. ImmortalBody.cpp:31-37 then clips lethal damage
/// at its one-HP floor: DamageInfo.out.m_actualDamageDealt can still be
/// positive, but no health was lost, so FlammableUpdate::onDamage must not
/// accumulate ignition. The observable witness floors the immortal first,
/// then hits it with enough flame to cross the authored threshold.
#[test]
fn flame_damage_clipped_by_immortal_floor_does_not_accumulate_ignition() {
    use crate::game_logic::{DamageHitContext, ScriptPresentationEffects};
    use crate::game_logic::host_usa_pilot::HostDeathType;

    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "immortal-flammable.ini".into(),
            "Object ImmortalFlammableWitness\n KindOf = STRUCTURE SELECTABLE\n Body = ImmortalBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = FlammableUpdate BurnTag\n FlameDamageLimit = 10\n FlameDamageExpiration = 2000\n BurnedDelay = 2500\n AflameDuration = 3500\n AflameDamageDelay = 500\n AflameDamageAmount = 5\n End\nEnd\n".into(),
        )])
        .unwrap();
    let id = logic
        .create_object("ImmortalFlammableWitness", Team::Neutral, Vec3::ZERO)
        .expect("immortal flammable witness");
    assert!(logic.host_object(id).unwrap().uses_immortal_body());
    assert!(logic.host_object(id).unwrap().has_fire_spread());

    logic.set_current_frame(10);
    logic
        .apply_owned_damage_with_effects(
            id,
            999.0,
            None,
            DamageType::Explosive,
            HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
            &mut ScriptPresentationEffects::default(),
        )
        .expect("explosive damage admission")
        .expect("explosive damage applied");
    assert_eq!(
        logic.host_object(id).unwrap().active_body_ledger.health.current,
        1.0,
        "ImmortalBody clips the explosive hit at its one-HP floor"
    );

    logic.set_current_frame(11);
    logic
        .apply_owned_damage_with_effects(
            id,
            20.0,
            None,
            DamageType::Flame,
            HostDeathType::Burned,
            None,
            &DamageHitContext::default(),
            &mut ScriptPresentationEffects::default(),
        )
        .expect("flame damage admission")
        .expect("flame damage applied");

    let object = logic.host_object(id).unwrap();
    assert_eq!(object.active_body_ledger.health.current, 1.0, "the floor still clips the flame hit");
    assert!(
        !object.has_object_status_bit("AFLAME"),
        "a hit that removes no health must not cross FlameDamageLimit"
    );
}

#[test]
fn flammable_buildings_ignite_and_play_burning_loop() {
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::{DamageHitContext, ScriptPresentationEffects};
    use crate::game_logic::host_enum_table_residual::aflame_model_bit;
    use crate::game_logic::host_fire_spread::{TREE_BURNING_SOUND, admit_fire_fixture};
    use crate::game_logic::host_usa_pilot::HostDeathType;

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &[], &["TechOilDerrick"]);
    let id = logic
        .create_object("TechOilDerrick", Team::Neutral, Vec3::ZERO)
        .expect("oil");
    assert!(logic.host_object(id).unwrap().has_fire_spread());
    assert!(
        !logic
            .host_object(id)
            .unwrap()
            .condition.damage.fire_spread
            .as_ref()
            .unwrap()
            .spread_enabled
    );

    logic.set_current_frame(10);
    assert!(
        logic
            .apply_owned_damage_with_effects(
                id,
                50.0,
                None,
                DamageType::Flame,
                HostDeathType::Burned,
                None,
                &DamageHitContext::default(),
                &mut ScriptPresentationEffects::default(),
            )
            .expect("receiving flame damage")
            .is_some()
    );
    {
        let o = logic.host_object(id).unwrap();
        assert!(o.condition.damage.fire_spread.as_ref().unwrap().is_aflame());
        assert!(o.has_object_status_bit("AFLAME"));
        assert!(o.model_condition_bits & (1u128 << aflame_model_bit()) != 0);
    }
    let burning_loops = |world: &GameLogic| {
        world.queued_audio_events
            .iter()
            .filter(|event| event.event_type == TREE_BURNING_SOUND && event.is_looping)
            .count()
    };
    assert_eq!(burning_loops(&logic), 1, "ignition starts the loop inline");
    logic.set_current_frame(11);
    logic.update_fire_spread().unwrap();
    assert_eq!(burning_loops(&logic), 1, "the next update keeps the loop");

    // C++ FlammableUpdate.cpp:139,227-233 removes the existing playback on
    // extinction; the queued event must carry the stop flag, not replay.
    let end_frame = logic
        .host_object(id)
        .unwrap()
        .condition.damage.fire_spread
        .as_ref()
        .unwrap()
        .aflame_end_frame;
    logic.queued_audio_events.drain_requests();
    logic.set_current_frame(end_frame.into());
    logic.update_fire_spread().unwrap();
    let mut events = logic
        .queued_audio_events
        .iter()
        .filter(|event| event.event_type == TREE_BURNING_SOUND && event.object_id == Some(id));
    let stop = events
        .next()
        .expect("extinction stops the existing burning loop");
    assert!(
        stop.stop && !stop.is_looping,
        "extinction must not play the burning cue again"
    );
    assert!(events.next().is_none());
}

#[test]
fn flammable_save_restores_due_damage_without_restarting_the_live_burning_loop() {
    use crate::game_logic::{DamageHitContext, ScriptPresentationEffects};
    use crate::game_logic::host_fire_spread::{TREE_BURNING_SOUND, admit_fire_fixture};
    use crate::save_load::{SnapshotBuilder, WorldSnapshot};

    const DERRICK: &str = "TechOilDerrick";
    let fixture = || {
        let mut world = GameLogic::new();
        world.add_player(Player::new(1, Team::USA, "Fire witness", true));
        admit_fire_fixture(&mut world, &[], &[DERRICK]);
        world
    };
    let mut source = fixture();
    let id = source.create_object_for_player(DERRICK, 1, Vec3::ZERO).unwrap();
    source.set_current_frame(10);
    source.apply_owned_damage_with_effects(
        id,
        50.0,
        None,
        DamageType::Flame,
        crate::game_logic::host_usa_pilot::HostDeathType::Burned,
        None,
        &DamageHitContext::default(),
        &mut ScriptPresentationEffects::default(),
    ).unwrap().unwrap();
    let burning = source.host_object(id).unwrap().condition.damage.fire_spread.as_ref().unwrap();
    assert!(burning.is_aflame() && burning.burning_sound_active);
    let damage_end = burning.damage_end_frame;
    let aflame_end = burning.aflame_end_frame;
    assert!(damage_end > 10 && damage_end < aflame_end);
    assert!(source.queued_audio_events.iter().any(|event| {
        event.object_id == Some(id) && event.event_type == TREE_BURNING_SOUND && event.is_looping
    }));

    let builder = SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&saved).unwrap();
    let saved: WorldSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
    let mut receiving = fixture();
    builder.restore_from_snapshot(&saved, &mut receiving).unwrap();
    let object = receiving.host_object(id).unwrap();
    let fire = object.condition.damage.fire_spread.as_ref().unwrap();
    assert!(fire.is_aflame() && !fire.burning_sound_active);
    assert_eq!((fire.damage_end_frame, fire.aflame_end_frame), (damage_end, aflame_end));
    let health = object.active_body_ledger.health.current;
    receiving.set_current_frame(damage_end.into());
    receiving.update_fire_spread().unwrap();
    assert!(receiving.host_object(id).unwrap().active_body_ledger.health.current < health);

    receiving.set_current_frame(aflame_end.into());
    receiving.update_fire_spread().unwrap();
    assert!(!receiving.host_object(id).unwrap().has_object_status_bit("AFLAME"));
    assert!(!receiving.queued_audio_events.iter().any(|event| {
        event.object_id == Some(id) && event.event_type == TREE_BURNING_SOUND
    }));
}

#[test]
fn fire_spread_spawns_burning_embers_and_uses_3d_range() {
    use crate::game_logic::host_fire_spread::{fire_fixture_ini, TREE_SPREAD_TRY_RANGE};

    let mut logic = GameLogic::new();
    let mut ini = fire_fixture_ini(&["DogwoodTreeA", "DogwoodTreeCliff"], &[]);
    ini.push_str(
        "Object FireFixtureEmber\n Body = ActiveBody BodyTag\n MaxHealth = 1\n InitialHealth = 1\n End\nEnd\n",
    );
    logic
        .admit_object_ini_sources([("fire-fixture.ini".into(), ini)])
        .expect("fire fixture INI admitted");
    logic
        .admit_object_creation_list_sources([
            "ObjectCreationList OCL_BurningEmbers\n CreateObject\n ObjectNames = FireFixtureEmber\n Count = 1\n End\nEnd\n"
                .to_string(),
        ])
        .expect("ember OCL admitted");
    let a = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::new(0.0, 0.0, 0.0))
        .expect("a");
    let cliff = logic
        .create_object(
            "DogwoodTreeCliff",
            Team::Neutral,
            Vec3::new(30.0, 80.0, 0.0),
        )
        .expect("cliff");
    assert!(logic.ignite_object_fire_spread(a, &mut crate::game_logic::ScriptPresentationEffects::default()));
    {
        let o = logic.host_object_mut(a).unwrap();
        if let Some(fs) = o.condition.damage.fire_spread.as_mut() {
            fs.next_spread_frame = 0;
        }
    }
    logic
        .update_owned_partition_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    logic.set_current_frame(30);
    logic.update_fire_spread().unwrap();
    assert!(
        logic
            .objects
            .registered_values()
            .any(|o| o.identity.template_name == "FireFixtureEmber"),
        "authored OCL_BurningEmbers must birth a real FireFixtureEmber object"
    );
    assert!(
        !logic
            .host_object(cliff)
            .and_then(|o| o.condition.damage.fire_spread.as_ref().map(|f| f.is_aflame()))
            .unwrap_or(false),
        "FROM_CENTER_3D must exclude a tree 80 units above planar range {TREE_SPREAD_TRY_RANGE}"
    );
}

#[test]
fn fire_spread_rng_draws_target_ignition_before_source_retry() {
    // FireSpreadUpdate.cpp:123-133 ignites the selected target before
    // calcNextSpreadDelay() draws the source's retry. Target ignition itself
    // consumes a startFireSpreading draw first (FlammableUpdate.cpp:180-186).
    use crate::game_logic::host_fire_spread::{
        admit_fire_fixture, TREE_MAX_SPREAD_DELAY_FRAMES, TREE_MIN_SPREAD_DELAY_FRAMES,
        TREE_SPREAD_TRY_RANGE,
    };

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA", "DogwoodTreeB"], &[]);
    let source = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::ZERO)
        .expect("source");
    let target = logic
        .create_object(
            "DogwoodTreeB",
            Team::Neutral,
            Vec3::new(TREE_SPREAD_TRY_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("target");
    for id in [source, target] {
        let fire = logic
            .host_object_mut(id)
            .unwrap()
            .condition.damage.fire_spread
            .as_mut()
            .unwrap();
        fire.ocl_embers.clear();
    }

    let lo = TREE_MIN_SPREAD_DELAY_FRAMES as i32;
    let hi = TREE_MAX_SPREAD_DELAY_FRAMES as i32;
    logic.timing.logic_random.script_int(lo, hi, 30);
    logic.timing.logic_random.script_int(lo, hi, 60);
    logic.timing.logic_random.script_int(lo, hi, 45);

    logic.set_current_frame(0);
    assert!(logic.ignite_object_fire_spread(
        source,
        &mut crate::game_logic::ScriptPresentationEffects::default()
    ));
    assert_eq!(logic.timing.logic_random.script_remaining(), 2);
    assert_eq!(
        logic
            .host_object(source)
            .unwrap()
            .condition.damage.fire_spread
            .as_ref()
            .unwrap()
            .next_spread_frame,
        30
    );

    logic
        .update_owned_partition_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    logic.set_current_frame(30);
    logic.update_fire_spread().unwrap();

    assert!(
        logic
            .host_object(target)
            .unwrap()
            .condition.damage.fire_spread
            .as_ref()
            .unwrap()
            .is_aflame(),
        "the scripted closest target must ignite"
    );
    assert_eq!(
        logic
            .host_object(target)
            .unwrap()
            .condition.damage.fire_spread
            .as_ref()
            .unwrap()
            .next_spread_frame,
        90,
        "target startFireSpreading consumes the second draw first"
    );
    assert_eq!(
        logic
            .host_object(source)
            .unwrap()
            .condition.damage.fire_spread
            .as_ref()
            .unwrap()
            .next_spread_frame,
        75,
        "the source retry consumes the third draw after target ignition"
    );
    assert_eq!(logic.timing.logic_random.script_remaining(), 0);
}

#[test]
fn tree_smolders_while_still_aflame() {
    use crate::game_logic::host_enum_table_residual::{aflame_model_bit, smoldering_model_bit};
    use crate::game_logic::host_fire_spread::{admit_fire_fixture, TREE_BURNED_DELAY_FRAMES};

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA"], &[]);
    let id = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::ZERO)
        .expect("tree");
    assert!(logic.ignite_object_fire_spread(id, &mut crate::game_logic::ScriptPresentationEffects::default()));
    {
        let o = logic.host_object_mut(id).unwrap();
        if let Some(fs) = o.condition.damage.fire_spread.as_mut() {
            fs.burned_end_frame = TREE_BURNED_DELAY_FRAMES;
        }
    }
    logic.set_current_frame(TREE_BURNED_DELAY_FRAMES as u64);
    logic.update_fire_spread().unwrap();
    let o = logic.host_object(id).unwrap();
    assert!(o.condition.damage.fire_spread.as_ref().unwrap().is_aflame());
    assert!(o.condition.damage.fire_spread.as_ref().unwrap().smoldering);
    assert!(o.has_object_status_bit("AFLAME"));
    assert!(o.has_object_status_bit("BURNED"));
    assert!(o.model_condition_bits & (1u128 << aflame_model_bit()) != 0);
    assert!(o.model_condition_bits & (1u128 << smoldering_model_bit()) != 0);
}

#[test]
fn flammable_expiry_observes_an_externally_set_object_burned_bit() {
    use crate::game_logic::host_enum_table_residual::smoldering_model_bit;
    use crate::game_logic::host_fire_spread::{admit_fire_fixture, HostFlammableState};

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA"], &[]);
    let id = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::ZERO)
        .expect("tree");
    assert!(logic.ignite_object_fire_spread(id, &mut crate::game_logic::ScriptPresentationEffects::default()));
    {
        let object = logic.host_object_mut(id).unwrap();
        assert!(!object.condition.damage.fire_spread.as_ref().unwrap().smoldering);
        object.apply_status_bits_upgrade_masks(&["BURNED"], &[]);
        object.condition.damage.fire_spread.as_mut().unwrap().aflame_end_frame = 1;
    }

    logic.set_current_frame(1);
    logic.update_fire_spread().unwrap();

    logic.host_object_mut(id).unwrap().refresh_model_condition_bits();
    let object = logic.host_object(id).unwrap();
    assert!(matches!(
        object.condition.damage.fire_spread.as_ref().unwrap().state,
        HostFlammableState::Burned
    ));
    assert!(object.has_object_status_bit("BURNED"));
    assert!(!object.has_object_status_bit("AFLAME"));
    assert_eq!(object.model_condition_bits & (1u128 << smoldering_model_bit()), 0);
}

#[test]
fn an_expired_burned_timer_reasserts_only_on_a_later_module_wake() {
    use crate::game_logic::host_fire_spread::admit_fire_fixture;

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA"], &[]);
    let id = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::ZERO)
        .expect("tree");
    assert!(logic.ignite_object_fire_spread(
        id,
        &mut crate::game_logic::ScriptPresentationEffects::default()
    ));
    {
        let object = logic.host_object_mut(id).unwrap();
        let fire = object.condition.damage.fire_spread.as_mut().unwrap();
        fire.spread_enabled = false;
        fire.next_spread_frame = u32::MAX;
        fire.burned_end_frame = 1;
        fire.damage_end_frame = 3;
        fire.aflame_end_frame = 10;
    }

    logic.set_current_frame(1);
    logic.update_fire_spread().unwrap();
    assert!(logic.host_object(id).unwrap().has_object_status_bit("BURNED"));
    logic
        .host_object_mut(id)
        .unwrap()
        .apply_status_bits_upgrade_masks(&[], &["BURNED"]);

    logic.set_current_frame(2);
    logic.update_fire_spread().unwrap();
    assert!(!logic.host_object(id).unwrap().has_object_status_bit("BURNED"));

    logic.set_current_frame(3);
    logic.update_fire_spread().unwrap();
    let object = logic.host_object(id).unwrap();
    assert!(object.has_object_status_bit("BURNED"));
    assert!(object.model_condition_bits
        & (1u128 << crate::game_logic::host_enum_table_residual::smoldering_model_bit())
        != 0);
}

#[test]
fn smolder_timer_preserves_externally_cleared_aflame_until_extinction() {
    use crate::game_logic::host_enum_table_residual::{aflame_model_bit, smoldering_model_bit};
    use crate::game_logic::host_fire_spread::admit_fire_fixture;

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA"], &[]);
    let id = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::ZERO)
        .expect("tree");
    assert!(logic.ignite_object_fire_spread(
        id,
        &mut crate::game_logic::ScriptPresentationEffects::default()
    ));
    {
        let object = logic.host_object_mut(id).unwrap();
        object.apply_status_bits_upgrade_masks(&[], &["AFLAME"]);
        let fire = object.condition.damage.fire_spread.as_mut().unwrap();
        fire.spread_enabled = false;
        fire.next_spread_frame = u32::MAX;
        fire.burned_end_frame = 1;
        fire.aflame_end_frame = 10;
    }

    logic.set_current_frame(1);
    logic.update_fire_spread().unwrap();
    {
        let object = logic.host_object(id).unwrap();
        let fire = object.condition.damage.fire_spread.as_ref().unwrap();
        assert!(!object.has_object_status_bit("AFLAME"));
        assert!(object.has_object_status_bit("BURNED"));
        assert!(fire.body_aflame, "burned timer does not call Body::setAflame");
        assert_ne!(object.model_condition_bits & (1u128 << aflame_model_bit()), 0);
        assert_ne!(object.model_condition_bits & (1u128 << smoldering_model_bit()), 0);
    }

    logic.set_current_frame(10);
    logic.update_fire_spread().unwrap();
    let object = logic.host_object(id).unwrap();
    let fire = object.condition.damage.fire_spread.as_ref().unwrap();
    assert!(!object.has_object_status_bit("AFLAME"));
    assert!(object.has_object_status_bit("BURNED"));
    assert!(!fire.body_aflame);
    assert_eq!(object.model_condition_bits & (1u128 << aflame_model_bit()), 0);
    assert_ne!(object.model_condition_bits & (1u128 << smoldering_model_bit()), 0);
}

#[test]
fn zero_duration_flammable_module_stays_asleep_in_world_updates() {
    use crate::game_logic::host_fire_spread::admit_fire_fixture;

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &[], &["TechOilDerrick"]);
    let id = logic
        .create_object("TechOilDerrick", Team::Neutral, Vec3::ZERO)
        .expect("oil derrick");
    {
        let fire = logic
            .host_object_mut(id)
            .unwrap()
            .condition.damage.fire_spread
            .as_mut()
            .unwrap();
        fire.aflame_duration = 0;
        fire.burned_delay = 4;
        fire.aflame_damage_delay = 3;
    }
    assert!(logic.ignite_object_fire_spread(
        id,
        &mut crate::game_logic::ScriptPresentationEffects::default()
    ));

    logic.set_current_frame(20);
    logic.update_fire_spread().unwrap();

    let object = logic.host_object(id).unwrap();
    let fire = object.condition.damage.fire_spread.as_ref().unwrap();
    assert!(fire.is_aflame());
    assert!(!object.has_object_status_bit("BURNED"));
    assert!(object.has_object_status_bit("AFLAME"));
}
