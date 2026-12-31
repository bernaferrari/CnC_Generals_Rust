//! Original ActiveBody throttle admission precedes a synchronous FX callback.
use super::*;
use crate::game_logic::combat::DamageType;
use crate::game_logic::{HostArmorSet, Object, ObjectId, Team, ThingTemplate};
use game_engine::common::ini::ini::INI;
use game_engine::common::ini::ini_damage_fx::{self, DamageFX};

fn body() -> Object {
    body_named("ArmorCommitVictim")
}
fn body_named(name: &str) -> Object {
    ini_damage_fx::init_global_damage_fx_store();
    let mut data = DamageFX::new();
    ini_damage_fx::parse_time(&mut INI::new(), &mut data, &["Default", "1000"]).unwrap();
    for kind in [
        ini_damage_fx::DamageType::Explosion,
        ini_damage_fx::DamageType::SmallArms,
    ] {
        data.set_major_minor_fx(
            kind,
            Some("FX_ArmorCommitMajor".into()),
            Some("FX_ArmorCommitMinor".into()),
            10.,
        );
    }
    ini_damage_fx::get_damage_fx_store_mut()
        .unwrap()
        .add_damage_fx("ArmorCommitRules".into(), data);
    let mut template = ThingTemplate::new(name);
    template.set_health(100.);
    template.body.armor_sets.push(HostArmorSet {
        conditions: 0,
        armor: None,
        damage_fx: Some("ArmorCommitRules".into()),
    });
    Object::new(template, ObjectId(9821), Team::USA)
}
fn isolated(name: &str, run: impl FnOnce()) {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), name, run);
}

#[test]
fn selected_callback_sees_committed_throttle_and_reentry_without_definition_guard() {
    isolated(
        "selected_callback_sees_committed_throttle_and_reentry_without_definition_guard",
        || {
            let mut victim = body();
            let mut calls = 0;
            let result = dispatch_armor_damage_fx_with_dispatch(
                &mut victim,
                DamageType::Explosive,
                10.,
                100,
                None,
                &mut |victim, name, source| {
                    calls += 1;
                    assert_eq!(name, "FX_ArmorCommitMajor");
                    assert_eq!(victim.active_body_ledger.last_damage_fx_done, Some(DamageType::Explosive));
                    assert_eq!(
                        victim.active_body_ledger.next_damage_fx_time, 130,
                        "CPP commits before executing nuggets"
                    );
                    assert!(source.is_none());
                    let nested = dispatch_armor_damage_fx_with_dispatch(
                        victim,
                        DamageType::Explosive,
                        10.,
                        101,
                        None,
                        &mut |_, _, _| {
                            panic!("same-type reentry must observe the committed throttle")
                        },
                    );
                    assert!(nested.is_none());
                    // This would deadlock if the authored DamageFX read guard
                    // survived into the selected-list callback.
                    drop(ini_damage_fx::get_damage_fx_store_mut().unwrap());
                },
            );
            assert_eq!(result.as_deref(), Some("FX_ArmorCommitMajor"));
            assert_eq!(calls, 1);
        },
    );
}

#[test]
fn zero_amount_commits_without_dispatch_and_type_and_exact_expiry_follow_cpp() {
    isolated(
        "zero_amount_commits_without_dispatch_and_type_and_exact_expiry_follow_cpp",
        || {
            let mut victim = body();
            let mut names = Vec::new();
            let mut receive = |_: &mut Object, name: &str, _: Option<&HostDamageFxVictim>| {
                names.push(name.to_string())
            };
            let zero = dispatch_armor_damage_fx_with_dispatch(
                &mut victim,
                DamageType::Explosive,
                0.,
                100,
                None,
                &mut receive,
            );
            assert_eq!(zero.as_deref(), Some("ArmorCommitRules"));
            assert_eq!(victim.active_body_ledger.next_damage_fx_time, 130);
            assert!(
                dispatch_armor_damage_fx_with_dispatch(
                    &mut victim,
                    DamageType::Explosive,
                    1.,
                    101,
                    None,
                    &mut receive
                )
                .is_none()
            );
            assert!(
                dispatch_armor_damage_fx_with_dispatch(
                    &mut victim,
                    DamageType::Bullet,
                    1.,
                    101,
                    None,
                    &mut receive
                )
                .is_some()
            );
            assert_eq!(victim.active_body_ledger.next_damage_fx_time, 131);
            assert!(
                dispatch_armor_damage_fx_with_dispatch(
                    &mut victim,
                    DamageType::Bullet,
                    20.,
                    130,
                    None,
                    &mut receive
                )
                .is_none()
            );
            assert!(
                dispatch_armor_damage_fx_with_dispatch(
                    &mut victim,
                    DamageType::Bullet,
                    20.,
                    131,
                    None,
                    &mut receive
                )
                .is_some()
            );
            assert_eq!(names, ["FX_ArmorCommitMinor", "FX_ArmorCommitMajor"]);
        },
    );
}

#[test]
fn unsigned_throttle_wrap_uses_original_addition_and_original_comparison() {
    isolated(
        "unsigned_throttle_wrap_uses_original_addition_and_original_comparison",
        || {
            let mut victim = body();
            let mut count = 0;
            let mut receive = |victim: &mut Object, _: &str, _: Option<&HostDamageFxVictim>| {
                count += 1;
                assert!(
                    victim.active_body_ledger.next_damage_fx_time < 30,
                    "unsigned time must wrap, not saturate"
                );
            };
            dispatch_armor_damage_fx_with_dispatch(
                &mut victim,
                DamageType::Explosive,
                10.,
                u32::MAX - 4,
                None,
                &mut receive,
            );
            assert_eq!(victim.active_body_ledger.next_damage_fx_time, 25);
            // CPP compares the unsigned values directly; do not silently replace
            // it with a different wrap-aware deadline policy during this port.
            assert!(
                dispatch_armor_damage_fx_with_dispatch(
                    &mut victim,
                    DamageType::Explosive,
                    10.,
                    0,
                    None,
                    &mut receive
                )
                .is_none()
            );
            assert!(
                dispatch_armor_damage_fx_with_dispatch(
                    &mut victim,
                    DamageType::Explosive,
                    10.,
                    u32::MAX - 3,
                    None,
                    &mut receive
                )
                .is_some()
            );
            assert_eq!(victim.active_body_ledger.next_damage_fx_time, 26);
            assert_eq!(count, 2);
        },
    );
}

#[test]
fn standalone_hive_dispatches_hull_damage_fx() {
    isolated(
        "standalone_hive_dispatches_hull_damage_fx",
        || {
            use crate::game_logic::{DamageHitContext, HostHealthEvents};
            for forwarded in [true, false] {
                let mut hive = body_named("GLAStingerSite");
                let source = Object::new(
                    ThingTemplate::new("HullFxSource"),
                    ObjectId(9833),
                    Team::China,
                );
                let kind = if forwarded {
                    DamageType::Bullet
                } else {
                    DamageType::Sniper
                };
                let context = DamageHitContext::new(Some(&source), None, kind);
                let mut events = HostHealthEvents::default();
                let mut calls = 0;
                let mut receive =
                    |_: &mut Object,
                     _: crate::game_logic::object::BodyStateFx,
                     _: Option<&HostDamageFxVictim>| calls += 1;
                let _ = take_dispatched_armor_damage_fx();
                let application = hive.begin_detached_hit_with_fx(
                    crate::game_logic::object::BodyHit::new(
                        5.,
                        Some(source.id),
                        kind,
                        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                        None,
                        100,
                    ),
                    &context,
                    &mut events,
                    None,
                    |_| {},
                    &mut receive,
                );
                application.finish_standalone_with_body_fx(&mut hive, None, &false, &mut receive);
                assert_eq!(hive.active_body_ledger.health.current, 95.);
            }
        },
    );
}

#[test]
fn no_view_armor_fx_uses_session_audio_even_with_a_registered_standalone_runtime() {
    use crate::game_logic::{GameLogic, SessionAudio, object::BodyStateFx};
    use game_engine::common::ini::ini_fx_list::{FXList, FXNugget};
    use game_engine::common::ini::{FxListObjRuntime, register_fx_list_obj_runtime};
    use generals_sim::object::ObjectShroudStatus;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct StandaloneRuntime(AtomicUsize);

    impl FxListObjRuntime for StandaloneRuntime {
        fn do_fx_obj(&self, _: &str, _: Option<u32>, _: Option<u32>) -> bool {
            self.0.fetch_add(1, Ordering::Relaxed);
            true
        }
    }

    isolated(
        "no_view_armor_fx_uses_session_audio_even_with_a_registered_standalone_runtime",
        || {
            let owner = GameLogic::new();
            let peer = GameLogic::new();
            let runtime = Arc::new(StandaloneRuntime::default());
            let (mut victim, damage_fx) = owner.with_own_services(|| {
                register_fx_list_obj_runtime(runtime.clone());
                (body(), ini_damage_fx::get_damage_fx_store().unwrap().clone())
            });
            let id = victim.id.0;
            let position = glam::Vec3::new(11.0, 7.0, 22.0);
            victim.set_position(position);
            victim.owner_player_id = Some(2);
            let source = HostDamageFxVictim {
                name: "DetachedFxSource".into(),
                id: 9822,
                vet: 0,
            };
            for (world, sound, visibility) in [
                (&owner, "ReceivingArmorSound", ObjectShroudStatus::PartialClear),
                (&peer, "PeerArmorSound", ObjectShroudStatus::Fogged),
            ] {
                let mut fx = FXList::new("FX_ArmorCommitMajor".into());
                fx.add_nugget(FXNugget::Sound { name: sound.into() });
                world.services.world_services.common().ini.fx_list.write().add_fx_list(fx);
                world.services.world_services.shroud().lock().unwrap()
                    .set_host_object_shroud_status(1, id, visibility);
            }
            let mut audio = SessionAudio::default();
            peer.with_own_services(|| {
                GameLogic::execute_body_state_fx_without_view(
                    &mut victim,
                    BodyStateFx::ArmorDamage {
                        damage_type: DamageType::Explosive,
                        actual_damage: 10.0,
                        frame: 100,
                    },
                    Some(&source),
                    &mut audio,
                    &game_engine::common::random_value::SessionRandom::default(),
                    &mut Default::default(),
                    &damage_fx,
                    Some(1),
                    &owner.services.world_services,
                );
                assert!(gamelogic::helpers::host_fx_object_pose(id).is_none());
            });

            let requests = audio.drain_requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].event_type, "ReceivingArmorSound");
            assert_eq!(requests[0].position, Some(position));
            assert_eq!(requests[0].player_index, Some(2));
            assert_eq!(requests[0].object_id, None);
            assert_eq!(runtime.0.load(Ordering::Relaxed), 0);
            assert!(owner.with_own_services(|| gamelogic::helpers::host_fx_object_pose(id)).is_none());
            assert_eq!(victim.active_body_ledger.next_damage_fx_time, 130);
        },
    );
}

#[test]
fn no_view_armor_fx_queues_visible_sound_in_the_receiving_session() {
    use crate::game_logic::{GameLogic, SessionAudio, object::BodyStateFx};
    use game_engine::common::ini::ini_fx_list::{FXList, FXNugget};
    use generals_sim::object::ObjectShroudStatus;

    isolated(
        "no_view_armor_fx_queues_visible_sound_in_the_receiving_session",
        || {
            let owner = GameLogic::new();
            let peer = GameLogic::new();
            let (mut victim, damage_fx) = owner.with_own_services(|| {
                (body(), ini_damage_fx::get_damage_fx_store().unwrap().clone())
            });
            let initial_position = glam::Vec3::new(40.0, 5.0, 25.0);
            victim.set_position(initial_position);
            victim.owner_player_id = Some(2);
            for (world, sound) in [(&owner, "ReceivingDamage"), (&peer, "PeerDamage")] {
                let mut fx = FXList::new("FX_ArmorCommitMajor".into());
                fx.add_nugget(FXNugget::Sound { name: "NoSound".into() });
                fx.add_nugget(FXNugget::Sound { name: sound.into() });
                world.services.world_services.common().ini.fx_list.write().add_fx_list(fx);
            }
            let mut audio = SessionAudio::default();
            let random = game_engine::common::random_value::SessionRandom::default();
            peer.with_own_services(|| {
                for (frame, shroud) in [
                    (100, ObjectShroudStatus::Clear),
                    (130, ObjectShroudStatus::Fogged),
                ] {
                    owner.services.world_services.shroud().lock().unwrap()
                        .set_host_object_shroud_status(1, victim.id.0, shroud);
                    GameLogic::execute_body_state_fx_without_view(
                        &mut victim,
                        BodyStateFx::ArmorDamage {
                            damage_type: DamageType::Explosive,
                            actual_damage: 10.0,
                            frame,
                        },
                        None,
                        &mut audio,
                        &random,
                        &mut Default::default(),
                        &damage_fx,
                        Some(1),
                        &owner.services.world_services,
                    );
                    victim.set_position(glam::Vec3::new(1.0, 2.0, 3.0));
                    victim.owner_player_id = Some(3);
                }
            });
            let requests = audio.drain_requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].event_type, "ReceivingDamage");
            assert_eq!(requests[0].position, Some(initial_position));
            assert_eq!(requests[0].player_index, Some(2));
            assert_eq!(requests[0].object_id, None);
            assert!(requests[0].script_audio_policy.is_some());
            assert_eq!(victim.active_body_ledger.next_damage_fx_time, 160);
            assert!(owner.services.world_services.common().system.the_audio.lock().unwrap().is_none());
            assert!(peer.services.world_services.common().system.the_audio.lock().unwrap().is_none());
        },
    );
}

#[test]
fn detached_phase_fx_queues_receiving_sound_with_cpp_visibility_and_identity() {
    use crate::game_logic::{GameLogic, SessionAudio, object::BodyStateFx};
    use game_engine::common::ini::ini_fx_list::{FXList, FXNugget};
    use generals_sim::object::ObjectShroudStatus;

    isolated(
        "detached_phase_fx_queues_receiving_sound_with_cpp_visibility_and_identity",
        || {
            let owner = GameLogic::new();
            let peer = GameLogic::new();
            let (mut victim, damage_fx) = owner.with_own_services(|| {
                (body(), ini_damage_fx::get_damage_fx_store().unwrap().clone())
            });
            let position = glam::Vec3::new(100., 7., 130.);
            victim.set_position(position);
            victim.owner_player_id = Some(2);
            for (world, names) in [
                (&owner, ["OwnerFirst", "NoSound", "OwnerLast"]),
                (&peer, ["PeerFirst", "NoSound", "PeerLast"]),
            ] {
                let mut fx = FXList::new("FX_DetachedPhase".into());
                for name in names {
                    fx.add_nugget(FXNugget::Sound { name: name.into() });
                }
                world.services.world_services.common().ini.fx_list.write().add_fx_list(fx);
            }
            let shroud = owner.services.world_services.shroud_control();
            shroud.init_grid(500., 500.).unwrap();
            shroud.reveal(&glam::Vec3::new(100., 130., 7.), 15., 0b10).unwrap();
            let random = game_engine::common::random_value::SessionRandom::default();
            let mut audio = SessionAudio::default();

            peer.with_own_services(|| {
                for (status, at_object, viewer) in [
                    (ObjectShroudStatus::Fogged, true, Some(1)),
                    (ObjectShroudStatus::PartialClear, true, Some(1)),
                    (ObjectShroudStatus::PartialClear, false, Some(1)),
                    (ObjectShroudStatus::PartialClear, false, Some(0)),
                    (ObjectShroudStatus::Clear, true, None),
                ] {
                    owner.services.world_services.shroud().lock().unwrap()
                        .set_host_object_shroud_status(1, victim.id.0, status);
                    GameLogic::execute_body_state_fx_without_view(
                        &mut victim,
                        BodyStateFx::ObjectPhase {
                            name: "FX:FX_DetachedPhase".into(),
                            at_object,
                        },
                        None,
                        &mut audio,
                        &random,
                        &mut Default::default(),
                        &damage_fx,
                        viewer,
                        &owner.services.world_services,
                    );
                }
                assert!(gamelogic::helpers::host_fx_object_pose(victim.id.0).is_none());
            });
            victim.set_position(glam::Vec3::new(1., 2., 3.));
            victim.owner_player_id = Some(3);
            let requests = audio.drain_requests();
            let sounds = requests.iter()
                .map(|request| (request.event_type.as_str(), request.player_index))
                .collect::<Vec<_>>();
            assert_eq!(
                sounds,
                [
                    ("OwnerFirst", Some(2)),
                    ("OwnerLast", Some(2)),
                    ("OwnerFirst", None),
                    ("OwnerLast", None),
                ]
            );
            for request in requests {
                assert_eq!(request.position, Some(position));
                assert_eq!(request.object_id, None);
            }
            assert!(owner.with_own_services(|| gamelogic::helpers::host_fx_object_pose(victim.id.0)).is_none());
        },
    );
}
