use crate::message_stream::message_stream::get_message_stream;
// Receiving native prefix facts are observed at the original late UI boundary.
use super::*;
use crate::test_support::with_receiving_ui;

fn client(frame: u32) -> GameClient {
    let mut client = GameClient::new().unwrap();
    client.initialized = true;
    client.set_frame(frame);
    client
}
fn frames(frame: u32) -> NativeParticleFrames {
    NativeParticleFrames {
        logic_frame: frame,
        client_frame: frame,
    }
}

fn install_script_engine(world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>) {
    let engine = gamelogic::scripting::engine::ScriptEngine::new_with_services(world).unwrap();
    *world.scripts().engine().write().unwrap() = Some(engine);
}

fn set_script_freeze(
    world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
    script: bool,
) {
    let mut slot = world.scripts().engine().write().unwrap();
    let engine = slot.as_mut().expect("fixture script engine");
    if script {
        engine.do_freeze_time();
    } else {
        engine.do_unfreeze_time();
    }
}

#[test]
fn legacy_visual_time_observation_prefers_bound_world_script_freeze() {
    crate::test_support::ensure_ambient_host();
    let owner = gamelogic::system::engine_stores::new_world_services();
    let foreign = gamelogic::system::engine_stores::new_world_services();
    install_script_engine(&owner);
    install_script_engine(&foreign);
    let mut receiver = client(501);
    receiver.bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(
        std::sync::Arc::clone(&owner),
    ));

    set_script_freeze(&owner, true);
    set_script_freeze(&foreign, false);
    assert!(receiver.legacy_visual_time_observation().frozen);

    set_script_freeze(&owner, false);
    set_script_freeze(&foreign, true);
    gamelogic::system::engine_stores::with_world_services(&foreign, || {
        assert!(
            !receiver.legacy_visual_time_observation().frozen,
            "foreign active script freeze must not freeze the bound owner observation"
        );
    });
}
#[test]
fn native_visual_time_is_instance_scoped_and_repeated_frame_is_consumed_once() {
    crate::test_support::ensure_ambient_host();
    let mut a = client(71);
    let mut b = client(71);
    assert_eq!(
        a.admit_visual_time(NativeVisualTime {
            frozen: false,
            visual_speed: 2.5
        })
        .unwrap(),
        (false, 2.5)
    );
    assert_eq!(
        b.admit_visual_time(NativeVisualTime {
            frozen: true,
            visual_speed: 0.5
        })
        .unwrap(),
        (true, 0.5)
    );
    assert_eq!(
        a.admit_visual_time(NativeVisualTime {
            frozen: false,
            visual_speed: 3.
        })
        .unwrap(),
        (true, 3.)
    );
    a.set_frame(72);
    assert_eq!(
        a.admit_visual_time(NativeVisualTime {
            frozen: false,
            visual_speed: 3.
        })
        .unwrap(),
        (false, 3.)
    );
    b.set_frame(72);
    assert_eq!(
        b.admit_visual_time(NativeVisualTime {
            frozen: false,
            visual_speed: -1.
        })
        .unwrap(),
        (false, -1.)
    );
}
#[test]
fn native_client_shell_advances_drawable_timers_only_on_fresh_unfrozen_client_frames() {
    use crate::gui::game_window::{WindowMessage, WindowMsgHandled, write_input_focus_response};

    crate::test_support::ensure_ambient_host();
    #[derive(Default)]
    struct ReceivingWorld {
        frozen: bool,
        orphan_updates: usize,
    }
    impl NativeClientWorld for ReceivingWorld {
        fn visual_time(&mut self) -> GameClientResult<NativeVisualTime> {
            Ok(NativeVisualTime {
                frozen: self.frozen,
                visual_speed: 1.,
            })
        }

        fn update_orphaned_ghosts(&mut self) -> GameClientResult<()> {
            self.orphan_updates += 1;
            Ok(())
        }

        fn ambient_time_of_day(&self) -> Option<TimeOfDay> {
            None
        }

        fn ambient_locality(
            &mut self,
            _: Option<u32>,
        ) -> game_engine::common::audio::AudioSubmissionLocality {
            unreachable!("the fixture has no ambient audio")
        }
    }

    let mut receiver = client(300);
    receiver
        .window_manager_owner()
        .shell_handle()
        .init()
        .unwrap();
    receiver.subsystem_manager.window_manager_initialized = true;
    let mut peer = client(300);
    let template = ThingTemplate::new();
    let id = receiver.create_drawable_from_template(&template).unwrap();
    let expiring = receiver.create_drawable_from_template(&template).unwrap();
    assert_eq!(peer.create_drawable_from_template(&template).unwrap(), id);

    let get_drawable = |client: &mut GameClient, id| {
        let drawable = client.find_drawable_by_id_mut(id).unwrap();
        (
            drawable.get_tint_color(),
            drawable
                .as_any()
                .downcast_ref::<BasicDrawable>()
                .unwrap()
                .get_explicit_opacity(),
        )
    };
    let mut world = ReceivingWorld::default();
    let draw = receiver
        .find_drawable_by_id_mut(id)
        .unwrap()
        .as_any_mut()
        .downcast_mut::<BasicDrawable>()
        .unwrap();
    draw.color_flash_envelope(Some(Vector3::new(-1., 0.5, 0.75)), 9999, 4, 1);
    draw.fade_in(4);
    receiver
        .find_drawable_by_id_mut(expiring)
        .unwrap()
        .as_any_mut()
        .downcast_mut::<BasicDrawable>()
        .unwrap()
        .set_expiration_frame(10);

    let advance = |receiver: &mut GameClient,
                   world: &mut ReceivingWorld,
                   client_frame,
                   logic_frame| {
        receiver.set_frame(client_frame);
        receiver.message_stream_mut().clear_messages();
        let prepared = receiver
            .try_begin_presentation_shell_with_owned_visual_time_and_ambient(
                1.0 / 120.0,
                NativeParticleFrames {
                    logic_frame,
                    client_frame,
                },
                &[],
                0,
                world,
            )
            .unwrap();
        assert!(prepared.display_requested());
        assert!(receiver.message_stream().get_messages().iter().any(|message| {
            matches!(message.get_type(), GameMessageType::FrameTick(frame) if *frame == client_frame)
        }));
        let frozen = prepared.frozen;
        receiver
            .finish_presentation_shell_with_native_views(
                prepared,
                &[],
                &[],
                NativeDrawPhase {
                    draw_drawables: false,
                    update_particles: false,
                },
            )
            .unwrap();
        frozen
    };

    assert!(!advance(&mut receiver, &mut world, 300, 8));
    let first = (Vector3::new(-0.25, 0.125, 0.1875), 0.);
    assert_eq!(get_drawable(&mut receiver, id), first);
    assert_eq!(world.orphan_updates, 1);

    let windows = receiver.window_manager_owner();
    windows.with_manager(|manager| {
        let window = manager
            .test_create_window_with_id(None, 0, 0, 40, 40, 703)
            .unwrap();
        window
            .borrow_mut()
            .set_system_callback(|_, message, data1, data2| {
                if message == WindowMessage::InputFocus {
                    return write_input_focus_response(data1, data2, data1 != 0);
                }
                WindowMsgHandled::Ignored
            });
        manager.request_focus(703);
    });

    assert!(advance(&mut receiver, &mut world, 300, 9));
    assert_eq!(
        windows
            .with_manager_ref(|manager| manager.get_focus().map(|window| window.borrow().get_id())),
        Some(703),
        "deferred WindowManager work still runs on a repeat",
    );
    assert_eq!(
        get_drawable(&mut receiver, id),
        first,
        "same Client frame must not advance the native Drawable tint or opacity",
    );
    assert_eq!(world.orphan_updates, 1);

    world.frozen = true;
    assert!(advance(&mut receiver, &mut world, 301, 10));
    assert!(
        receiver.find_drawable_by_id(expiring).is_some(),
        "frozen Drawable deadline is deferred"
    );
    assert_eq!(get_drawable(&mut receiver, id), first);
    assert_eq!(world.orphan_updates, 1);

    world.frozen = false;
    assert!(
        receiver
            .try_begin_presentation_shell_with_owned_visual_time_and_ambient(
                1.0 / 120.0,
                NativeParticleFrames {
                    logic_frame: 10,
                    client_frame: 300
                },
                &[],
                0,
                &mut world,
            )
            .is_err()
    );
    assert!(advance(&mut receiver, &mut world, 301, 10));
    assert_eq!(get_drawable(&mut receiver, id), first);
    assert!(
        receiver.find_drawable_by_id(expiring).is_some(),
        "the frozen Client offer consumed its frame"
    );

    assert!(!advance(&mut receiver, &mut world, 302, 10));
    assert_eq!(
        get_drawable(&mut receiver, id),
        (Vector3::new(-0.5, 0.25, 0.375), 0.25)
    );
    assert!(
        receiver.find_drawable_by_id(expiring).is_none(),
        "opening the Client gate permits Logic expiry"
    );
    assert_eq!(world.orphan_updates, 2);
    assert_eq!(get_drawable(&mut peer, id), (Vector3::zero(), 1.));
}

#[test]
fn invalid_visual_speed_does_not_consume_receiving_frame() {
    crate::test_support::ensure_ambient_host();
    let mut client = client(93);
    let before = client.last_visual_time_frame;
    for speed in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(
            client
                .admit_visual_time(NativeVisualTime {
                    frozen: false,
                    visual_speed: speed
                })
                .is_err()
        );
        assert_eq!(client.last_visual_time_frame, before);
    }
    assert_eq!(
        client
            .admit_visual_time(NativeVisualTime {
                frozen: false,
                visual_speed: 1.
            })
            .unwrap(),
        (false, 1.)
    );
}
#[test]
fn actual_native_prefix_uses_supplied_facts_despite_foreign_core_observation() {
    crate::test_support::ensure_ambient_host();
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "actual_native_prefix_uses_supplied_facts_despite_foreign_core_observation",
    ) {
        return;
    }
    let mut a = client(121);
    let mut b = client(121);
    a.window_manager_owner().shell_handle().init().unwrap();
    b.window_manager_owner().shell_handle().init().unwrap();
    // Restore the existing standalone observation on this thread; neither
    // receiving prefix may sample it while processing its explicit facts.
    struct LegacyObservation {
        view: Option<crate::display::view::View>,
        speed: i32,
    }
    impl Drop for LegacyObservation {
        fn drop(&mut self) {
            let view = self.view.take().unwrap();
            crate::display::view::with_tactical_view(|current| *current = view);
            crate::core::script_action_handler::set_script_visual_speed_multiplier(self.speed);
        }
    }
    let _legacy = LegacyObservation {
        view: Some(crate::display::view::with_tactical_view(|view| {
            std::mem::replace(view, crate::display::view::View::new())
        })),
        speed: get_script_visual_speed_multiplier(),
    };
    crate::core::script_action_handler::set_script_visual_speed_multiplier(77);
    crate::display::view::with_tactical_view(|view| {
        view.zoom_camera(2., 1000, 0., 0.);
        view.camera_mod_freeze_time();
    });
    let mut observed = 0;
    let first = a
        .begin_presentation_shell_with_owned_visual_time(0.033, frames(121), &[], || {
            observed += 1;
            NativeVisualTime {
                frozen: false,
                visual_speed: 2.,
            }
        }, 0)
        .unwrap();
    assert!(!first.frozen);
    assert_eq!(observed, 1);
    let peer = b
        .begin_presentation_shell_with_owned_visual_time(0.033, frames(121), &[], || {
            NativeVisualTime {
                frozen: true,
                visual_speed: 0.5,
            }
        }, 0)
        .unwrap();
    assert!(peer.frozen);
    let repeated = a
        .begin_presentation_shell_with_owned_visual_time(0.033, frames(121), &[], || {
            NativeVisualTime {
                frozen: false,
                visual_speed: 2.,
            }
        }, 0)
        .unwrap();
    assert!(repeated.frozen);
    a.set_frame(122);
    let next = a
        .begin_presentation_shell_with_owned_visual_time(0.033, frames(122), &[], || {
            NativeVisualTime {
                frozen: false,
                visual_speed: 2.,
            }
        }, 0)
        .unwrap();
    assert!(!next.frozen);
    assert_eq!(b.last_visual_time_frame, 121);
}

#[path = "tests/native_visual_time_delta.rs"]
mod delta_drawable;

#[test]
fn actual_prefix_delivers_receiving_scaled_delta_and_skips_repeated_update() {
    crate::test_support::ensure_ambient_host();
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "actual_prefix_delivers_receiving_scaled_delta_and_skips_repeated_update",
    ) {
        return;
    }
    use delta_drawable::DeltaDrawable;
    let mut a = client(151);
    let mut b = client(151);
    a.window_manager_owner().shell_handle().init().unwrap();
    b.window_manager_owner().shell_handle().init().unwrap();
    fn install(client: &mut GameClient) -> DrawableId {
        let id = client
            .create_drawable_from_template(&ThingTemplate::new())
            .unwrap();
        client
            .drawables
            .drawable_map
            .insert(id, Box::new(DeltaDrawable::new(id)));
        id
    }
    fn deltas(client: &GameClient, id: DrawableId) -> Vec<f32> {
        client.drawables.drawable_map[&id]
            .as_any()
            .downcast_ref::<DeltaDrawable>()
            .unwrap()
            .deltas
            .clone()
    }
    let aid = install(&mut a);
    let bid = install(&mut b);
    for (client, speed) in [(&mut a, 2.5), (&mut b, 0.5)] {
        let _ = client
            .begin_presentation_shell_with_owned_visual_time(0.04, frames(151), &[], || {
                NativeVisualTime {
                    frozen: false,
                    visual_speed: speed,
                }
            }, 0)
            .unwrap();
    }
    assert_eq!(deltas(&a, aid), [0.04_f32 * 2.5]);
    assert_eq!(deltas(&b, bid), [0.02]);
    let _ = a
        .begin_presentation_shell_with_owned_visual_time(0.04, frames(151), &[], || {
            NativeVisualTime {
                frozen: false,
                visual_speed: 2.5,
            }
        }, 0)
        .unwrap();
    assert_eq!(deltas(&a, aid), [0.04_f32 * 2.5]);
    // Dropping/reconstructing a peer cannot reset the receiving frame marker.
    drop(b);
    let peer = client(151);
    assert_ne!(peer.last_visual_time_frame, a.last_visual_time_frame);
    a.set_frame(152);
    let _ = a
        .begin_presentation_shell_with_owned_visual_time(0.04, frames(152), &[], || {
            NativeVisualTime {
                frozen: false,
                visual_speed: 2.5,
            }
        }, 0)
        .unwrap();
    assert_eq!(deltas(&a, aid), [0.04_f32 * 2.5, 0.04_f32 * 2.5]);
    assert_eq!(peer.last_visual_time_frame, u32::MAX);
}

#[test]
fn receiving_freeze_admission_matches_extracted_cpp_truth_repeat_and_unsigned_wrap_trace() {
    crate::test_support::ensure_ambient_host();
    let corpus = include_str!("native_visual_time_tests/fixtures/client_freeze_cpp.csv");
    let mut client = GameClient::new().unwrap();
    let mut rows = 0;
    for line in corpus.lines().skip(1) {
        let fields: Vec<_> = line.split(',').collect();
        assert_eq!(fields.len(), 9);
        let frame = fields[2].parse::<u32>().unwrap();
        let flag = |index: usize| match fields[index] {
            "0" => false,
            "1" => true,
            value => panic!("invalid oracle boolean {value}"),
        };
        let frozen = (flag(3) && !flag(4)) || flag(5) || flag(6) || flag(7);
        client.set_frame(frame);
        let (actual, speed) = client
            .admit_visual_time(NativeVisualTime {
                frozen,
                visual_speed: 1.,
            })
            .unwrap();
        assert_eq!(
            actual,
            flag(8),
            "original CPP {} case{} frame{}",
            fields[0],
            fields[1],
            frame
        );
        assert_eq!(speed, 1.);
        assert_eq!(client.last_visual_time_frame, frame);
        rows += 1;
    }
    assert_eq!(
        rows, 75,
        "all original oracle offers must execute in one continuous trace"
    );
}

#[test]
fn native_shell_never_advances_foreign_core_impulse_but_standalone_effects_do() {
    crate::test_support::ensure_ambient_host();
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "native_shell_never_advances_foreign_core_impulse_but_standalone_effects_do",
    ) {
        return;
    }
    use crate::display::view::{CameraShakeType, Point3};
    let mut rules = game_engine::common::global_data::read().clone();
    rules.shake_normal_intensity = 2.;
    rules.max_shake_intensity = 100.;
    crate::display::view::with_tactical_view(|view| {
        view.reset_camera_shake();
        view.set_position(&Point3::origin());
        view.shake_with_services(
            &Point3::origin(),
            CameraShakeType::Normal,
            &rules,
            &mut |_, _| 0.,
        );
        view.tick_impulse_shake();
    });
    let core = || {
        crate::display::view::with_tactical_view_ref(|view| {
            let offset = view.impulse_shake_offset();
            (view.camera_shake_intensity(), offset.x, offset.y)
        })
    };
    let before = core();
    assert!(before.0 > 0. && (before.1 != 0. || before.2 != 0.));
    let mut owner = client(161);
    let mut peer = client(161);
    owner.window_manager_owner().shell_handle().init().unwrap();
    peer.window_manager_owner().shell_handle().init().unwrap();
    for receiving in [&mut owner, &mut peer] {
        let prepared = receiving
            .begin_presentation_shell_with_owned_visual_time(1. / 30., frames(161), &[], || {
                NativeVisualTime {
                    frozen: false,
                    visual_speed: 1.,
                }
            }, 0)
            .unwrap();
        assert!(!prepared.frozen);
        assert_eq!(
            core(),
            before,
            "native prefix must not tick standalone camera"
        );
    }
    // Actual retained standalone effects entry still performs its original tick.
    owner.update_effects(1. / 30.).unwrap();
    assert!(core().0 < before.0);
}

#[test]
fn native_prefix_preserves_foreign_core_tracking_and_standalone_still_follows() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "native_prefix_preserves_foreign_core_tracking_and_standalone_still_follows",
    ) {
        return;
    }
    use crate::display::view::Point3;
    use crate::drawable::Drawable;
    let mut owner = client(181);
    let mut peer = client(181);
    let mut empty = client(181);
    owner.window_manager_owner().shell_handle().init().unwrap();
    peer.window_manager_owner().shell_handle().init().unwrap();
    empty.window_manager_owner().shell_handle().init().unwrap();
    let id = DrawableId(7301);
    let mut selected = BasicDrawable::new(id);
    selected.set_position(Vector3::new(125., 225., 0.));
    selected.set_selected(true);
    owner
        .drawables
        .admit_native_drawable(id, Box::new(selected));
    let mut peer_selected = BasicDrawable::new(id);
    peer_selected.set_position(Vector3::new(325., 425., 0.));
    peer_selected.set_selected(true);
    peer.drawables
        .admit_native_drawable(id, Box::new(peer_selected));
    crate::display::view::with_tactical_view(|view| view.set_position(&Point3::new(10., 20., 0.)));
    // Tracking is owned per receiving InGameUI (not the throwaway with_receiving_ui).
    for client in [&mut owner, &mut peer, &mut empty] {
        let mut tracking_ui = crate::core::subsystems::InGameUISubsystem::default();
        tracking_ui.set_camera_tracking_drawable(true);
        client.set_in_game_ui_subsystem(tracking_ui);
    }
    ui.set_camera_tracking_drawable(true);
    assert!(owner
        .in_game_ui_subsystem()
        .is_some_and(|ui| ui.is_camera_tracking_drawable()));
    let position = || {
        crate::display::view::with_tactical_view_ref(|view| {
            let p = view.position();
            (p.x, p.y, p.z)
        })
    };
    let before = position();
    for receiver in [&mut owner, &mut peer, &mut empty] {
        receiver
            .begin_presentation_shell_with_owned_visual_time(1. / 30., frames(181), &[], || {
                NativeVisualTime {
                    frozen: false,
                    visual_speed: 1.,
                }
            }, 0)
            .unwrap();
        assert_eq!(
            position(),
            before,
            "native prefix must not follow foreign Core drawable selection"
        );
    }
    assert!(
        owner
            .in_game_ui_subsystem()
            .is_some_and(|ui| ui.is_camera_tracking_drawable()),
        "native empty peer must not clear foreign tracking"
    );
    let mut owner_view = crate::display::view::View::new();
    let mut peer_view = crate::display::view::View::new();
    let mut empty_view = crate::display::view::View::new();
    let mut peer = Box::new(peer);
    owner.update_camera_tracking_drawable(&mut owner_view);
    assert_eq!((owner_view.position().x, owner_view.position().y), (125., 225.));
    assert_eq!(position(), before, "tracking must not mutate the published Core view");
    assert!(owner
        .in_game_ui_subsystem()
        .is_some_and(|ui| ui.is_camera_tracking_drawable()));
    peer.update_camera_tracking_drawable(&mut peer_view);
    assert_eq!((peer_view.position().x, peer_view.position().y), (325., 425.));
    assert_eq!((owner_view.position().x, owner_view.position().y), (125., 225.));
    assert_eq!(position(), before);
    assert!(peer
        .in_game_ui_subsystem()
        .is_some_and(|ui| ui.is_camera_tracking_drawable()));
    empty.update_camera_tracking_drawable(&mut empty_view);
    assert!(
        empty
            .in_game_ui_subsystem()
            .is_some_and(|ui| !ui.is_camera_tracking_drawable()),
        "standalone empty selection retains original clear"
    );
    drop(peer);
    owner_view.set_position(&Point3::new(1., 2., 0.));
    owner.update_camera_tracking_drawable(&mut owner_view);
    assert_eq!((owner_view.position().x, owner_view.position().y), (125., 225.));
    assert_eq!(position(), before);
        });
    }

#[test]
fn fallible_native_observation_rejects_at_late_boundary_without_consuming_visual_frame() {
    crate::test_support::ensure_ambient_host();
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "fallible_native_observation_rejects_at_late_boundary_without_consuming_visual_frame",
    ) {
        return;
    }
    let mut receiver = client(191);
    let mut peer = client(191);
    receiver
        .window_manager_owner()
        .shell_handle()
        .init()
        .unwrap();
    peer.window_manager_owner().shell_handle().init().unwrap();
    let before = receiver.last_visual_time_frame;
    let peer_before = peer.last_visual_time_frame;
    let mut calls = 0;
    let result = receiver.try_begin_presentation_shell_with_owned_visual_time(
        1. / 30.,
        frames(191),
        &[],
        || {
            calls += 1;
            Err(GameClientError::InvalidOperation(
                "missing receiving debug owner".into(),
            ))
        },
        0,
    );
    assert!(
        matches!(result, Err(GameClientError::InvalidOperation(ref reason)) if reason == "missing receiving debug owner")
    );
    assert_eq!(calls, 1);
    assert_eq!(receiver.last_visual_time_frame, before);
    assert_eq!(peer.last_visual_time_frame, peer_before);
    let step = receiver
        .try_begin_presentation_shell_with_owned_visual_time(1. / 30., frames(191), &[], || {
            Ok(NativeVisualTime {
                frozen: false,
                visual_speed: 1.,
            })
        }, 0)
        .unwrap();
    assert!(!step.frozen);
    let step = peer
        .try_begin_presentation_shell_with_owned_visual_time(1. / 30., frames(191), &[], || {
            Ok(NativeVisualTime {
                frozen: true,
                visual_speed: 1.,
            })
        }, 0)
        .unwrap();
    assert!(step.frozen);
}

#[test]
fn native_presentation_prefix_does_not_reactivate_hidden_shell_or_replace_match() {
    crate::test_support::ensure_ambient_host();
    if crate::core::game_client::global_boundary_fixture::run_in_private_child(
        module_path!(),
        "native_presentation_prefix_does_not_reactivate_hidden_shell_or_replace_match",
    ) {
        return;
    }
    let global = game_engine::common::ini::ini_game_data::ensure_global_data();
    {
        let mut data = global.write();
        data.initial_file.clear();
        data.shell_map_on = true;
        data.shell_map_name = "Maps\\ShellMap\\ShellMap.map".into();
        data.pending_file = "receiving-match.map".into();
    }
    gamelogic::system::game_logic::get_game_logic()
        .lock()
        .unwrap()
        .set_game_mode(generals_game_domain::primitives::GAME_NONE);
    let mut a = client(1);
    let mut b = client(1);
    let mut a_shell = a.window_manager_owner().shell_handle();
    a_shell.init().unwrap();
    a_shell.set_shell_active(false);
    assert!(!a_shell.is_shell_active());
    b.window_manager_owner().shell_handle().init().unwrap();
    {
        get_message_stream().write().unwrap().clear_messages();
    }
    for receiving in [&mut a, &mut b] {
        let prepared = receiving
            .begin_presentation_shell_with_owned_visual_time(0.033, frames(1), &[], || {
                NativeVisualTime {
                    frozen: false,
                    visual_speed: 1.,
                }
            }, 0)
            .unwrap();
        drop(prepared);
        let stream_owner = get_message_stream();
        let stream = stream_owner.read().unwrap();
        assert!(
            !stream.get_messages().iter().any(|message| matches!(
                message.get_type(),
                crate::message_stream::GameMessageType::NewGame
                    | crate::message_stream::GameMessageType::ClearGameData
            )),
            "an ordinary native Client prefix must not queue a Shell game replacement"
        );
        assert!(!a_shell.is_shell_active());
        assert_eq!(global.read().pending_file, "receiving-match.map");
    }
    // Explicit Menu admission remains available; do not suppress valid Shell starts.
    a.message_stream_mut().clear_messages();
    a.ensure_shell_visible(None).unwrap();
    let new_games: Vec<_> = a
        .message_stream()
        .get_messages()
        .iter()
        .filter(|message| {
            matches!(
                message.get_type(),
                crate::message_stream::GameMessageType::NewGame
            )
        })
        .collect();
    assert_eq!(new_games.len(), 1);
    assert_eq!(
        new_games[0]
            .shell_map_launch()
            .map(|launch| launch.map.as_str()),
        Some("Maps\\ShellMap\\ShellMap.map"),
        "shell map path rides on owned NewGame, not writable GlobalData"
    );
    assert!(a.window_manager_owner().shell_handle().is_shell_active());
    // Peer match pending_file must stay untouched (message carries the map).
    assert_eq!(global.read().pending_file, "receiving-match.map");
}
