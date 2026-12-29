//! CPP ActiveBody785–848: positive healing commits/stamps before onHealing,
//! then state callbacks reread the installed Body before DamageFX. These bounded
//! continuation tests do not claim a rendered or original-engine playthrough.
use super::*;
use crate::game_logic::combat::DamageType;
use crate::game_logic::host_bone_fx_damage::{
    HostBoneFxAuthored, HostBoneFxDamageData, HostBoneFxSlot,
};
use generals_sim::object::BodyDamageType;
use crate::game_logic::host_usa_pilot::HostDeathType;

fn body() -> Object {
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content(
        "Object BoundedHealingStateCallbackOwner\n KindOf = VEHICLE SELECTABLE\n Body = ActiveBody ModuleTag_Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n",
        "healing_state_callback_owner.ini",
    ).expect("authored receiving ActiveBody");
    let template = GameLogic::build_template_from_object_definition(
        "BoundedHealingStateCallbackOwner",
        parser
            .get_definition("BoundedHealingStateCallbackOwner")
            .unwrap(),
        None,
    );
    let mut object = Object::new(template, ObjectId(953), Team::USA);
    assert_eq!(
        (object.active_body_ledger.health.current, object.active_body_ledger.health.maximum),
        (100.0, 100.0)
    );
    assert_eq!(object.body_initial_health(), 100.0);
    assert!(object.is_alive());
    object.internal_change_health(-80.0);
    object.active_body_ledger.last_damage_info_type = Some(DamageType::Bullet);
    object.active_body_ledger.last_damage_timestamp = Some(10);
    let mut authored = HostBoneFxAuthored::default();
    authored.damage_fx_types = generals_sim::damage::DamageTypeFlags::HEALING.bits();
    for state in [BodyDamageType::Damaged, BodyDamageType::Pristine] {
        authored.fx[state.ordinal() as usize][0] = Some(HostBoneFxSlot {
            bone: "Body".into(),
            only_once: true,
            delay_min: 0.0,
            delay_max: 0.0,
            name: format!("HealingState{}", state.ordinal()),
        });
    }
    object.condition.damage.bone_fx_damage = Some(Box::new(HostBoneFxDamageData::from_authored(authored)));
    object
}

fn install_damage_reaction(
    object: &mut Object,
    weapon: &str,
) -> generals_sim::weapon::temporary::TemporaryWeaponRuntimeBundle {
    use generals_sim::weapon::temporary::{
        FireWeaponWhenDamagedRuntimeState, FireWeaponWhenDamagedWeaponRole,
        TemporaryWeaponConstructionDefaults, TemporaryWeaponRuntimeKey,
        TemporaryWeaponRuntimeSpec, TemporaryWeaponRuntimeState, TemporaryWeaponSlot,
    };
    let mut reaction = FireWeaponWhenDamagedRuntimeState {
        upgrade_executed: true,
        ..Default::default()
    };
    let spec = TemporaryWeaponRuntimeSpec {
        key: TemporaryWeaponRuntimeKey {
            module_source_index: 0,
            role: FireWeaponWhenDamagedWeaponRole::ReactionPristine,
        },
        weapon_template_name: weapon.into(),
        weapon_slot: TemporaryWeaponSlot::Primary,
    };
    let defaults = TemporaryWeaponConstructionDefaults {
        clip_size: 2,
        shots_per_barrel: 1,
        ..Default::default()
    };
    let mut state = TemporaryWeaponRuntimeState::from_cxx_constructor(&spec, defaults, 0);
    state.reload_ammo_from_cxx(defaults, 0);
    assert!(reaction.replace_weapon_state(state));
    object.abilities.powers.temporary_weapon_runtime.damaged.push(reaction);
    object.abilities.powers.temporary_weapon_runtime.clone()
}

fn poison(object: &mut Object) {
    let mut state = crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData::default();
    state.start_poisoned_effects(100, 3.0, HostDeathType::Poisoned);
    object.condition.damage.poisoned_behavior = Some(state);
}

fn begin(object: &mut Object, amount: f32) -> damage::DamageApplication {
    begin_with_context(object, amount, &DamageHitContext::default())
}

fn begin_with_context(
    object: &mut Object,
    amount: f32,
    context: &DamageHitContext<'_>,
) -> damage::DamageApplication {
    object.begin_detached_hit(
        crate::game_logic::object::BodyHit::new(
            amount,
            Some(ObjectId(954)),
            DamageType::Healing,
            HostDeathType::Normal,
            None,
            123,
        ),
        context,
        &mut crate::game_logic::HostHealthEvents::default(),
        None,
    )
}

#[test]
fn healing_commits_and_stamps_before_exactly_one_healing_filtered_state_callback() {
    let mut object = body();
    let mut application = begin(&mut object, 30.0);
    assert_eq!(
        (object.active_body_ledger.previous_health, object.active_body_ledger.health.current),
        (20.0, 50.0)
    );
    assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::Damaged);
    assert_eq!(object.active_body_ledger.last_damage_info_type, Some(DamageType::Healing));
    assert_eq!(object.condition.damage.last_damage_source, Some(ObjectId(954)));
    assert_eq!(object.active_body_ledger.last_damage_timestamp, Some(123));
    assert_eq!(object.active_body_ledger.last_healing_timestamp, Some(123));
    let bone = object.condition.damage.bone_fx_damage.as_ref().unwrap();
    assert_eq!(bone.transitions, 0);
    assert!(bone.pending.is_empty());
    application.complete_body_state_callbacks(&mut object, None);
    application.complete_body_state_callbacks(&mut object, None);
    application.finish_standalone(&mut object, None, &false);
    let bone = object.condition.damage.bone_fx_damage.as_ref().unwrap();
    assert_eq!(bone.transitions, 1);
    assert_eq!(bone.pending.len(), 1);
    // BoneFXUpdate::changeBodyDamageState (BoneFXUpdate.cpp) fires the slots of
    // the state it entered: the record carries that firing state in both fields.
    assert_eq!(bone.pending[0].old_state, BodyDamageType::Damaged);
    assert_eq!(bone.pending[0].new_state, BodyDamageType::Damaged);
    assert_eq!(bone.pending[0].fx_list.as_deref(), Some("HealingState1"));
}

#[test]
fn healing_state_callback_observes_intervening_body_operation_and_ignores_returned_state() {
    for return_to_prior in [false, true] {
        let mut object = body();
        let application = begin(&mut object, 30.0);
        object.internal_change_health(if return_to_prior { -30.0 } else { 40.0 });
        application.finish_standalone(&mut object, None, &false);
        let bone = object.condition.damage.bone_fx_damage.as_ref().unwrap();
        if return_to_prior {
            assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::ReallyDamaged);
            assert_eq!(bone.transitions, 0);
            assert!(bone.pending.is_empty());
        } else {
            assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
            assert_eq!(bone.transitions, 1);
            assert_eq!(bone.pending.len(), 1);
            assert_eq!(bone.pending[0].old_state, BodyDamageType::Pristine);
            assert_eq!(bone.pending[0].new_state, BodyDamageType::Pristine);
            assert_eq!(bone.pending[0].fx_list.as_deref(), Some("HealingState0"));
        }
    }
}

#[test]
fn positive_healing_at_max_stamps_history_without_on_healing_poison_clear() {
    let mut object = body();
    object.internal_change_health(80.0);
    poison(&mut object);
    begin(&mut object, 5.0).finish_standalone(&mut object, None, &false);
    assert_eq!(
        (object.active_body_ledger.previous_health, object.active_body_ledger.health.current),
        (100.0, 100.0)
    );
    assert_eq!(object.active_body_ledger.last_damage_info_type, Some(DamageType::Healing));
    assert_eq!(object.condition.damage.last_damage_source, Some(ObjectId(954)));
    assert_eq!(object.active_body_ledger.last_damage_timestamp, Some(123));
    assert_eq!(object.active_body_ledger.last_healing_timestamp, Some(123));
    assert!(object.condition.damage.poisoned_behavior.as_ref().unwrap().is_active());
    assert_eq!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
}

#[test]
fn positive_healing_above_max_clamps_down_without_on_healing_poison_clear() {
    let mut object = body();
    object.internal_change_health(80.0);
    // Exercise original internalChangeHealth's upper clamp on preexisting
    // above-maximum state; setup is intentionally not another health operation.
    object.active_body_ledger.health.current = 150.0;
    poison(&mut object);
    begin(&mut object, 5.0).finish_standalone(&mut object, None, &false);
    assert_eq!(
        (object.active_body_ledger.previous_health, object.active_body_ledger.health.current),
        (150.0, 100.0)
    );
    assert_eq!(object.active_body_ledger.last_damage_info_type, Some(DamageType::Healing));
    assert_eq!(object.condition.damage.last_damage_source, Some(ObjectId(954)));
    assert_eq!(object.active_body_ledger.last_damage_timestamp, Some(123));
    assert_eq!(object.active_body_ledger.last_healing_timestamp, Some(123));
    assert!(object.condition.damage.poisoned_behavior.as_ref().unwrap().is_active());
    assert_eq!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
}

#[test]
fn receiving_world_healing_keeps_same_id_peer_body_and_callbacks_unchanged() {
    let mut world = crate::game_logic::GameLogic::new();
    let mut peer = crate::game_logic::GameLogic::new();
    // Admit the retail GameData thresholds (0.7/0.35) as this world's Body
    // baseline: the unconfigured C++ defaults (0.5/0.1) call the 20% body
    // Damaged, so healing it to 50% would never cross a state.
    let retail = crate::game_logic::body_damage_rules::BodyDamagePolicy::Receiving(
        crate::game_logic::body_damage_rules::BodyDamageRules::default()
            .overlay_ini_text(
                "GameData\nUnitDamagedThreshold = 0.7\nUnitReallyDamagedThreshold = 0.35\nEnd",
            )
            .unwrap(),
    );
    world.admit_body_damage_baseline(retail);
    peer.admit_body_damage_baseline(retail);
    let object = body();
    let id = object.id;
    world.objects.insert(id, object);
    peer.objects.insert(id, body());
    world.timing.frame = 123;
    let result = world
        .apply_owned_damage(
            id,
            30.0,
            None,
            DamageType::Healing,
            HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
        )
        .expect("receiving native healing");
    assert!(!result.unwrap().destroyed());
    let object = &world.objects[&id];
    assert_eq!(object.active_body_ledger.health.current, 50.0);
    assert_eq!(object.active_body_ledger.last_damage_info_type, Some(DamageType::Healing));
    assert_eq!(object.active_body_ledger.last_healing_timestamp, Some(123));
    assert_eq!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 1);
    // Source callbacks never populate the legacy pending receipts (see
    // update_owned_bone_fx_with_effects); the owned tick fires from the state.
    assert!(object.condition.damage.bone_fx_damage.as_ref().unwrap().pending.is_empty());
    let foreign = &peer.objects[&id];
    assert_eq!(foreign.active_body_ledger.health.current, 20.0);
    assert_eq!(foreign.active_body_ledger.last_damage_info_type, Some(DamageType::Bullet));
    assert_eq!(foreign.active_body_ledger.last_healing_timestamp, None);
    assert_eq!(foreign.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
    assert!(foreign.condition.damage.bone_fx_damage.as_ref().unwrap().pending.is_empty());
}

#[test]
fn nonpositive_or_nan_healing_preserves_body_history_poison_and_retains_fx_phase() {
    for amount in [0.0, -5.0, f32::NAN] {
        let mut object = body();
        poison(&mut object);
        let previous = object.active_body_ledger.previous_health;
        let application = begin(&mut object, amount);
        assert!(
            matches!(&application, damage::DamageApplication::Healing(_)),
            "CPP attemptHealing always reaches doDamageFX after nonpositive armor result"
        );
        assert_eq!(
            (object.active_body_ledger.previous_health, object.active_body_ledger.health.current),
            (previous, 20.0)
        );
        assert_eq!(object.active_body_ledger.last_damage_info_type, Some(DamageType::Bullet));
        assert_eq!(object.active_body_ledger.last_damage_timestamp, Some(10));
        assert_eq!(object.condition.damage.last_damage_source, None);
        assert_eq!(object.active_body_ledger.last_healing_timestamp, None);
        assert!(object.condition.damage.poisoned_behavior.as_ref().unwrap().is_active());
        assert_eq!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
        application.finish_standalone(&mut object, None, &false);
        assert!(object.condition.damage.poisoned_behavior.as_ref().unwrap().is_active());
        assert!(object.condition.damage.bone_fx_damage.as_ref().unwrap().pending.is_empty());
        // No ArmorSet/DamageFX is authored here: continuation admission proves
        // ordering, not a dispatched renderer effect or DamageFX-store coverage.
        assert_eq!(object.active_body_ledger.last_damage_fx_done, None);
    }
}

#[test]
fn positive_infinite_healing_uses_original_upper_clamp_and_positive_history() {
    let mut object = body();
    poison(&mut object);
    let application = begin(&mut object, f32::INFINITY);
    assert_eq!(
        (object.active_body_ledger.previous_health, object.active_body_ledger.health.current),
        (20.0, 100.0)
    );
    assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
    assert_eq!(object.active_body_ledger.last_damage_info_type, Some(DamageType::Healing));
    assert_eq!(object.condition.damage.last_damage_source, Some(ObjectId(954)));
    assert_eq!(object.active_body_ledger.last_damage_timestamp, Some(123));
    assert_eq!(object.active_body_ledger.last_healing_timestamp, Some(123));
    assert_eq!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
    application.finish_standalone(&mut object, None, &false);
    assert!(!object.condition.damage.poisoned_behavior.as_ref().unwrap().is_active());
    let bone = object.condition.damage.bone_fx_damage.as_ref().unwrap();
    assert_eq!(bone.transitions, 1);
    assert_eq!(bone.pending.len(), 1);
    assert_eq!(bone.pending[0].new_state, BodyDamageType::Pristine);
    assert_eq!(bone.pending[0].fx_list.as_deref(), Some("HealingState0"));
}

#[test]
fn zero_maximum_bridge_healing_keeps_canonical_dead_body_and_retained_husk() {
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content(
        "Object BoundedZeroMaximumBridge\n KindOf = BRIDGE STRUCTURE\n Body = ActiveBody ModuleTag_Body\n MaxHealth = 0\n InitialHealth = 0\n End\nEnd\n",
        "healing_zero_maximum_bridge.ini",
    ).expect("authored receiving bridge ActiveBody");
    let template = GameLogic::build_template_from_object_definition(
        "BoundedZeroMaximumBridge",
        parser.get_definition("BoundedZeroMaximumBridge").unwrap(),
        None,
    );
    let mut object = Object::new(template, ObjectId(955), Team::USA);
    assert_eq!((object.active_body_ledger.health.current, object.active_body_ledger.health.maximum), (0.0, 0.0));
    assert_eq!(object.body_initial_health(), 0.0);
    assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::Rubble);
    // Existing retained-husk adapter state is explicit fixture setup, not a
    // claim that this bounded test executed all original bridge death modules.
    object.status.death.keep_as_rubble = true;
    object.status.destroyed = true;
    object.status.death.started = true;
    // CPP constructor classifies damage state without setting effectivelyDead;
    // this flag belongs to the prior lethal operation represented by the husk.
    object.status.effectively_dead = true;
    assert!(object.status.effectively_dead);
    begin_with_context(
        &mut object,
        5.0,
        &DamageHitContext::default().with_healing_entry(),
    )
    .finish_standalone(&mut object, None, &false);
    assert_eq!((object.active_body_ledger.previous_health, object.active_body_ledger.health.current), (0.0, 0.0));
    assert_eq!(object.active_body_ledger.health.maximum, 0.0);
    assert_eq!(object.active_body_ledger.body_damage_state, BodyDamageType::Rubble);
    assert!(object.status.effectively_dead);
    assert!(object.status.death.keep_as_rubble);
    assert!(object.status.destroyed);
    assert!(object.status.death.started);
    assert_eq!(object.active_body_ledger.last_damage_info_type, Some(DamageType::Healing));
    assert_eq!(object.active_body_ledger.last_healing_timestamp, Some(123));
}

#[test]
fn receiving_world_above_max_healing_preserves_damage_reaction_weapons() {
    let mut world = GameLogic::new();
    let mut peer = GameLogic::new();
    let mut object = body();
    object.internal_change_health(80.0);
    // A preexisting over-maximum state exercises original upper clamping;
    // assignment is explicitly setup, not a supported ordinary Body operation.
    object.active_body_ledger.health.current = 150.0;
    poison(&mut object);
    let before = install_damage_reaction(&mut object, "OwnerDamageReactionWitness");
    let id = object.id;
    let mut foreign = body();
    foreign.internal_change_health(80.0);
    foreign.active_body_ledger.health.current = 150.0;
    poison(&mut foreign);
    let peer_before = install_damage_reaction(&mut foreign, "PeerDamageReactionWitness");
    world.objects.insert(id, object);
    peer.objects.insert(id, foreign);
    world.timing.frame = 123;
    let result = world
        .apply_owned_damage(
            id,
            5.0,
            None,
            DamageType::Healing,
            HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
        )
        .expect("receiving native Healing upper clamp");
    assert!(!result.unwrap().destroyed());
    let object = &world.objects[&id];
    assert_eq!(
        (object.active_body_ledger.previous_health, object.active_body_ledger.health.current),
        (150.0, 100.0)
    );
    assert_eq!(object.abilities.powers.temporary_weapon_runtime, before);
    assert!(object.condition.damage.poisoned_behavior.as_ref().unwrap().is_active());
    assert!(!object.status.death.started);
    assert!(!object.status.destroyed);
    assert_eq!(object.veterancy.experience.current, 0.0);
    assert_eq!(object.active_body_ledger.last_damage_info_type, Some(DamageType::Healing));
    assert_eq!(object.active_body_ledger.last_healing_timestamp, Some(123));
    let foreign = &peer.objects[&id];
    assert_eq!(foreign.active_body_ledger.health.current, 150.0);
    assert_eq!(foreign.abilities.powers.temporary_weapon_runtime, peer_before);
    assert!(foreign.condition.damage.poisoned_behavior.as_ref().unwrap().is_active());
    assert_eq!(foreign.active_body_ledger.last_damage_info_type, Some(DamageType::Bullet));
    assert_eq!(foreign.active_body_ledger.last_healing_timestamp, None);
    assert!(!foreign.status.death.started);
    assert_eq!(foreign.veterancy.experience.current, 0.0);
}

#[test]
fn direct_healing_bypasses_indestructible_but_damage_healing_does_not() {
    let mut world = GameLogic::new();
    let mut peer = GameLogic::new();
    let mut object = body();
    object.set_indestructible(true);
    let id = object.id;
    let mut foreign = body();
    foreign.set_indestructible(true);
    world.objects.insert(id, object);
    peer.objects.insert(id, foreign);
    let mut benefactor = body();
    benefactor.id = ObjectId(954);
    world.objects.insert(benefactor.id, benefactor);
    world.timing.frame = 123;
    for direct in [false, true] {
        let result = if direct {
            world.apply_owned_healing(id, 30.0, Some(ObjectId(954)))
        } else {
            world.apply_owned_damage(
                id,
                30.0,
                None,
                DamageType::Healing,
                HostDeathType::Normal,
                None,
                &DamageHitContext::default(),
            )
        }
        .expect("installed receiving Body");
        assert!(!result.unwrap().destroyed());
        let object = &world.objects[&id];
        assert_eq!(object.active_body_ledger.health.current, if direct { 50.0 } else { 20.0 });
        assert_eq!(
            object.active_body_ledger.last_damage_info_type,
            Some(if direct {
                DamageType::Healing
            } else {
                DamageType::Bullet
            })
        );
        assert_eq!(object.active_body_ledger.last_healing_timestamp, direct.then_some(123));
        assert_eq!(object.condition.damage.last_damage_source, direct.then_some(ObjectId(954)));
        assert_eq!(
            object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions,
            u32::from(direct)
        );
        let foreign = &peer.objects[&id];
        assert_eq!(foreign.active_body_ledger.health.current, 20.0);
        assert_eq!(foreign.active_body_ledger.last_damage_info_type, Some(DamageType::Bullet));
        assert_eq!(foreign.active_body_ledger.last_healing_timestamp, None);
        assert_eq!(foreign.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
    }
}

#[test]
fn healing_damage_with_kill_input_does_not_mutate_body_or_history() {
    let mut object = body();
    poison(&mut object);
    begin_with_context(&mut object, 30.0, &DamageHitContext::for_kill()).finish_standalone(
        &mut object,
        None,
        &false,
    );
    assert_eq!(
        (object.active_body_ledger.previous_health, object.active_body_ledger.health.current),
        (100.0, 20.0)
    );
    assert_eq!(object.active_body_ledger.last_damage_info_type, Some(DamageType::Bullet));
    assert_eq!(object.active_body_ledger.last_damage_timestamp, Some(10));
    assert_eq!(object.active_body_ledger.last_healing_timestamp, None);
    assert!(object.condition.damage.poisoned_behavior.as_ref().unwrap().is_active());
    assert_eq!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
    assert!(!object.status.death.started);
}

#[test]
fn dead_non_bridge_rejects_both_healing_entry_kinds() {
    for direct in [false, true] {
        let mut object = body();
        object.internal_change_health(-20.0);
        assert!(object.status.effectively_dead);
        let context = if direct {
            DamageHitContext::default().with_healing_entry()
        } else {
            DamageHitContext::default()
        };
        begin_with_context(&mut object, 30.0, &context).finish_standalone(
            &mut object,
            None,
            &false,
        );
        assert_eq!((object.active_body_ledger.previous_health, object.active_body_ledger.health.current), (20.0, 0.0));
        assert_eq!(object.active_body_ledger.last_damage_info_type, Some(DamageType::Bullet));
        assert_eq!(object.active_body_ledger.last_healing_timestamp, None);
        assert_eq!(object.condition.damage.bone_fx_damage.as_ref().unwrap().transitions, 0);
        assert!(object.status.effectively_dead);
    }
}

#[test]
fn dead_bridge_rejects_damage_healing_and_accepts_direct_healing() {
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content(
        "Object BoundedHealingEntryBridge\n KindOf = BRIDGE STRUCTURE\n Body = ActiveBody ModuleTag_Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n",
        "healing_entry_bridge.ini",
    ).expect("authored receiving bridge ActiveBody");
    let template = GameLogic::build_template_from_object_definition(
        "BoundedHealingEntryBridge",
        parser.get_definition("BoundedHealingEntryBridge").unwrap(),
        None,
    );
    let mut object = Object::new(template, ObjectId(955), Team::USA);
    object.internal_change_health(-100.0);
    object.status.death.keep_as_rubble = true;
    object.status.destroyed = true;
    object.status.death.started = true;
    assert!(object.status.effectively_dead);
    begin(&mut object, 30.0).finish_standalone(&mut object, None, &false);
    assert_eq!(
        (object.active_body_ledger.previous_health, object.active_body_ledger.health.current),
        (100.0, 0.0)
    );
    assert_eq!(object.active_body_ledger.last_healing_timestamp, None);
    assert!(object.status.effectively_dead);
    assert!(object.status.death.keep_as_rubble);
    assert!(object.status.destroyed);
    assert!(object.status.death.started);
    begin_with_context(
        &mut object,
        30.0,
        &DamageHitContext::default().with_healing_entry(),
    )
    .finish_standalone(&mut object, None, &false);
    assert_eq!((object.active_body_ledger.previous_health, object.active_body_ledger.health.current), (0.0, 30.0));
    assert_eq!(object.active_body_ledger.last_damage_info_type, Some(DamageType::Healing));
    assert_eq!(object.active_body_ledger.last_healing_timestamp, Some(123));
    assert!(!object.status.effectively_dead);
    assert!(!object.status.death.keep_as_rubble);
    assert!(!object.status.destroyed);
    assert!(!object.status.death.started);
}

#[test]
fn receiving_positive_healing_preserves_prior_damage_reaction_without_firing_it() {
    let mut world = GameLogic::new();
    let mut object = body();
    assert_eq!(object.active_body_ledger.health.current, 20.0);
    let before = install_damage_reaction(&mut object, "OwnerDamageReactionWitness");
    let id = object.id;
    world.objects.insert(id, object);
    let result = world
        .apply_owned_damage(
            id,
            10.0,
            None,
            DamageType::Healing,
            HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
        )
        .unwrap();
    assert!(!result.unwrap().destroyed());
    let object = world.host_object(id).unwrap();
    assert_eq!(object.active_body_ledger.health.current, 30.0);
    assert_eq!(object.abilities.powers.temporary_weapon_runtime, before);
    assert!(!object.status.death.started);
}
