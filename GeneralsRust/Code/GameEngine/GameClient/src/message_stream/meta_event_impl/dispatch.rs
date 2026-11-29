// Split from `message_stream/meta_event.rs` dump. Included by `meta_event_impl/mod.rs`.

fn dispatch_map_entry(
    record: &MetaMapRec,
    display_dispatch: &mut game_engine::common::message_stream::WindowInputDispatchFn<'_>,

    world: Option<&gamelogic::system::engine_stores::WorldServices>,
    receiving_multiplayer: bool,
    receiving_hosted: bool,
    logic_frame: u32,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> Option<GameMessageDisposition> {
    use game_engine::common::message_stream::{
        GraphicsMetaAction, ReceivingRankScienceAction as RankAction, UiInputAction,
        WindowInputDispatch, WindowInputDispatchResult,
    };
    let shroud_control = world
        .map(|world| world.shroud_control())
        .or_else(|| ui.shroud_control());
    let action = if record.name.eq_ignore_ascii_case("DEMO_GIVE_RANKLEVEL") {
        Some(RankAction::GiveRank)
    } else if record.name.eq_ignore_ascii_case("DEMO_TAKE_RANKLEVEL") {
        Some(RankAction::TakeRank)
    } else if record.name.eq_ignore_ascii_case("DEMO_GIVE_SCIENCEPURCHASEPOINTS")
        || (!receiving_multiplayer && record.name.eq_ignore_ascii_case("CHEAT_GIVE_SCIENCEPURCHASEPOINTS"))
    {
        Some(RankAction::AddPurchasePoint)
    } else if record.name.eq_ignore_ascii_case("DEMO_GIVE_ALL_SCIENCES")
        || (!receiving_multiplayer && record.name.eq_ignore_ascii_case("CHEAT_GIVE_ALL_SCIENCES"))
    {
        Some(RankAction::GrantAllSciences)
    } else {
        None
    };
    if let Some(action) = action {
        if matches!(
            ui.dispatch(display_dispatch, WindowInputDispatch::RankScience(action)),
            Some(WindowInputDispatchResult::RankScienceAccepted)
        ) {
            // The host resumes this translator pass only after applying the
            // operation and its player/UI callbacks to its own world.
            return Some(GameMessageDisposition::DestroyMessage);
        }
        assert!(!receiving_hosted, "native rank/science input requires its receiving world");
    }
    if let Some(meta) = &record.meta {
        if matches!(meta, GameMessageType::MetaToggleFastForwardReplay) {
            // C++ MetaEvent.cpp:473-489: replay-gated (unless debug cheats),
            // localized GUI:FF_ON / GUI:FF_OFF, KEEP_MESSAGE.
            if TheGameLogic::is_in_replay_game() {
                if let Some(global_data) = get_global_data() {
                    let enabled = {
                        let mut guard = global_data.write();
                        guard.tivo_fast_mode = !guard.tivo_fast_mode;
                        guard.tivo_fast_mode
                    };
                    ui.message(if enabled { "GUI:FF_ON" } else { "GUI:FF_OFF" });
                }
            }
            return Some(GameMessageDisposition::KeepMessage);
        }
        ui.emit(GameMessage::new(meta.clone()));
        return Some(GameMessageDisposition::DestroyMessage);
    }

    // Runtime CommandMap currently relies on these aliases. Keep behavior close to C++:
    // consume the key regardless of whether runtime game-state allows the command.
    if record.name.eq_ignore_ascii_case("PLACE_BEACON") {
        if can_enter_place_beacon_mode() {
            const CMD_NEED_TARGET_POS: u32 = 0x0000_0020;
            ui.clear_pending_special_power();
            ui.set_pending_command(CommandType::PlaceBeacon, CMD_NEED_TARGET_POS, 0);
            ui.set_force_attack_mode(false);
            ui.set_force_move_to_mode(false);
            ui.set_prefer_selection_mode(false);
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DELETE_BEACON") {
        if TheGameLogic::is_in_multiplayer_game() && !TheGameLogic::is_in_replay_game() {
            ui.emit(GameMessage::new(GameMessageType::RemoveBeacon(
                Coord3D::default(),
            )));
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("TOGGLE_LOWER_DETAILS") {
        if receiving_hosted {
            assert!(try_dispatch_ui_input(
                UiInputAction::GraphicsMeta(GraphicsMetaAction::ToggleLowerDetails),
                display_dispatch,
                ui,
            ), "native low-detail command requires its receiving world");
        } else {
            apply_toggle_lower_details(ui);
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_NO_DRAW") {
        // C++ CommandXlat.cpp handles MSG_NO_DRAW by setting m_noDraw = 2^32 - 1.
        // This keeps CommandMap demo/debug parity without requiring MSG_NO_DRAW typing yet.
        if let Some(global_data) = get_global_data() {
            global_data.write().no_draw = u32::MAX;
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("HELP") {
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_LOD_DECREASE") {
        adjust_texture_reduction_factor(-1);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_LOD_INCREASE") {
        adjust_texture_reduction_factor(1);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_DESHROUD") {
        // C++ KEEP_MESSAGE after applying.
        reveal_local_player_map_permanently(shroud_control.as_ref());
        return None;
    }

    if record.name.eq_ignore_ascii_case("CHEAT_DESHROUD") {
        // C++ CommandXlat: apply in SP, KEEP_MESSAGE (no DESTROY).
        if TheGameLogic::is_in_multiplayer_game() {
            return None;
        }
        reveal_local_player_map_permanently(shroud_control.as_ref());
        return None;
    }

    if record.name.eq_ignore_ascii_case("DEMO_ENSHROUD") {
        // C++ KEEP_MESSAGE after applying.
        shroud_local_player_map(shroud_control.as_ref());
        return None;
    }

    if record.name.eq_ignore_ascii_case("DEMO_DUMP_ASSETS") {
        let _ = dump_used_map_assets();
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_VTUNE_ON") {
        set_vtune_enabled(&mut ui.state.meta_demo, true);
        ui.message("VTune Gathering is ON");
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_VTUNE_OFF") {
        set_vtune_enabled(&mut ui.state.meta_demo, false);
        ui.message("VTune Gathering is OFF");
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_BEGIN_ADJUST_PITCH") {
        set_demo_pitch_adjusting(&mut ui.state.meta_demo, true);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_END_ADJUST_PITCH") {
        set_demo_pitch_adjusting(&mut ui.state.meta_demo, false);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_BEGIN_ADJUST_FOV") {
        set_demo_fov_adjusting(&mut ui.state.meta_demo, true);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_END_ADJUST_FOV") {
        set_demo_fov_adjusting(&mut ui.state.meta_demo, false);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if let Some(extent_adjust) = parse_extent_adjust_alias(&record.name) {
        apply_extent_adjust_to_local_selection(extent_adjust, ui);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_INCR_ANIM_SKATE_SPEED")
    {
        let value = adjust_skate_distance_override(&mut ui.state.meta_demo, 0.25);
        ui.message(&format!("Skate Distance Override is now {value:.6}"));
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_DECR_ANIM_SKATE_SPEED")
    {
        let value = adjust_skate_distance_override(&mut ui.state.meta_demo, -0.25);
        ui.message(&format!("Skate Distance Override is now {value:.6}"));
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_TOGGLE_HAND_OF_GOD_MODE")
    {
        if !TheGameLogic::is_in_multiplayer_game() {
            let enabled = toggle_shared_bool_state(&mut ui.state.meta_demo.hand_of_god_mode);
            ui.message(if enabled {
                "Meta Hand-Of-God Mode is ON"
            } else {
                "Meta Hand-Of-God Mode is OFF"
            });
            return Some(GameMessageDisposition::DestroyMessage);
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("CHEAT_TOGGLE_HAND_OF_GOD_MODE")
    {
        if TheGameLogic::is_in_multiplayer_game() {
            return None;
        }
        let enabled = toggle_shared_bool_state(&mut ui.state.meta_demo.hand_of_god_mode);
        ui.message(if enabled {
            "Hand-Of-God Mode is ON"
        } else {
            "Hand-Of-God Mode is OFF"
        });
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_HURT_ME_MODE") {
        if !TheGameLogic::is_in_multiplayer_game() {
            let enabled = toggle_shared_bool_state(&mut ui.state.meta_demo.hurt_me_mode);
            ui.message(if enabled {
                "Hurt-Me Mode is ON"
            } else {
                "Hurt-Me Mode is OFF"
            });
            return Some(GameMessageDisposition::DestroyMessage);
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_DEBUG_SELECTION") {
        let enabled = toggle_shared_bool_state(&mut ui.state.meta_demo.debug_selection_mode);
        ui.message(if enabled {
            "Debug-Selected-Item Mode is ON"
        } else {
            "Debug-Selected-Item Mode is OFF"
        });
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TEST_SURRENDER") {
        let local_player = ui.local_player_id() as u32;
        ui.emit(GameMessage::new(GameMessageType::SelfDestruct(
            local_player,
        )));
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("CHEAT_ADD_CASH") {
        // C++ CommandXlat.cpp MSG_CHEAT_ADD_CASH: deposit in SP, never DESTROY_MESSAGE.
        if TheGameLogic::is_in_multiplayer_game() {
            return None;
        }
        let _ = with_local_player_mut(world, |player| {
            player.get_money_mut().deposit_money(10_000);
        });
        return None;
    }

    if record.name.eq_ignore_ascii_case("DEMO_ADDCASH") {
        // Parity with MSG_META_DEMO_ADD_CASH / CHEAT_ADD_CASH keep semantics.
        if TheGameLogic::is_in_multiplayer_game() {
            return None;
        }
        let _ = with_local_player_mut(world, |player| {
            player.get_money_mut().deposit_money(10_000);
        });
        return None;
    }

    if record.name.eq_ignore_ascii_case("CHEAT_INSTANT_BUILD") {
        if TheGameLogic::is_in_multiplayer_game() {
            return None;
        }
        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            let _ = with_local_player_mut(world, |player| {
                player.toggle_instant_build();
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_INSTANT_BUILD") {
        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            let _ = with_local_player_mut(world, |player| {
                player.toggle_instant_build();
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_FREE_BUILD") {
        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            let _ = with_local_player_mut(world, |player| {
                player.toggle_free_build();
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_REMOVE_PREREQ") {
        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            let _ = with_local_player_mut(world, |player| {
                player.toggle_ignore_prereqs();
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("CHEAT_GIVE_SCIENCEPURCHASEPOINTS")
    {
        if receiving_multiplayer {
            return None;
        }
        let _ = with_local_player_rank_capped_mut(world, |player, _| {
            player.add_science_purchase_points_impl_for_world(1, world);
        });
        ui.message("Adding a SciencePurchasePoint");
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_GIVE_SCIENCEPURCHASEPOINTS")
    {
        let _ = with_local_player_rank_capped_mut(world, |player, _| {
            player.add_science_purchase_points_impl_for_world(1, world);
        });
        ui.message("Adding a SciencePurchasePoint");
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("CHEAT_GIVE_ALL_SCIENCES") {
        if receiving_multiplayer {
            return None;
        }
        {
            let _ = with_local_player_rank_capped_mut(world, |player, _| {
                grant_all_sciences(player, world, logic_frame);
            });
            ui.message("Granting all sciences!");
            return Some(GameMessageDisposition::DestroyMessage);
        }
    }

    if record.name.eq_ignore_ascii_case("CHEAT_SWITCH_TEAMS") {
        // C++: only destroy/apply outside multiplayer; MP leaves KEEP_MESSAGE.
        if TheGameLogic::is_in_multiplayer_game() {
            return None;
        }
        if TheGameLogic::is_in_game() {
            let _ = switch_to_next_non_neutral_player(ui.state, shroud_control.as_ref(), logic_frame);
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_GIVE_ALL_SCIENCES") {
        let _ = with_local_player_rank_capped_mut(world, |player, _| {
            grant_all_sciences(player, world, logic_frame);
        });
        ui.message("Granting all sciences!");
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_GIVE_RANKLEVEL") {
        let general_name = ui.game_text("SCIENCE:GeneralName").0;
        let _ = with_local_player_rank_capped_mut(world, |player, rank_level_limit| {
            let _ = player.set_rank_level_impl_for_world(
                player.get_rank_level() + 1,
                rank_level_limit,
                world,
                logic_frame,
                Some(&general_name),
            );
        });
        ui.message("Adding a RankLevel");
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TAKE_RANKLEVEL") {
        // Player::resetRank's SCIENCE:GeneralName comes from this client's catalog.
        let general_name = ui.game_text("SCIENCE:GeneralName").0;
        let _ = with_local_player_rank_capped_mut(world, |player, rank_level_limit| {
            let _ = player.set_rank_level_impl_for_world(
                player.get_rank_level() - 1,
                rank_level_limit,
                world,
                logic_frame,
                Some(&general_name),
            );
        });
        ui.message("Subtracting a RankLevel");
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_SWITCH_TEAMS") {
        if TheGameLogic::is_in_game() {
            let _ = switch_to_next_non_neutral_player(ui.state, shroud_control.as_ref(), logic_frame);
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_SWITCH_TEAMS_CHINA_USA")
        || record
            .name
            .eq_ignore_ascii_case("DEMO_SWITCH_TEAMS_BETWEEN_CHINA_USA")
    {
        let _ = switch_local_player_between_sides(
            "America",
            "China",
            ui.state,
            shroud_control.as_ref(),
            logic_frame,
        );
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("CHEAT_KILL_SELECTION") {
        if TheGameLogic::is_in_multiplayer_game() {
            return None;
        }
        kill_local_player_selection(ui.local_player_id());
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_KILL_SELECTION") {
        kill_local_player_selection(ui.local_player_id());
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_KILL_ALL_ENEMIES") {
        kill_all_enemy_objects_for_local_player();
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_BATTLE_CRY") {
        // C++ `if (TheAudio)`: the engine this client's UI presents.
        if let Some(audio) = ui.state.the_audio() {
            let misc = audio.misc_audio();
            let _ = audio.add_misc_audio_event(&misc.battle_cry_sound);
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_GIVE_VETERANCY")
        || record.name.eq_ignore_ascii_case("DEMO_TAKE_VETERANCY")
    {
        if !TheGameLogic::is_in_multiplayer_game() {
            let delta = if record.name.eq_ignore_ascii_case("DEMO_GIVE_VETERANCY") {
                1
            } else {
                -1
            };
            adjust_local_selection_veterancy(delta, ui.local_player_id());
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_LOCK_CAMERA_TO_PLANES")
    {
        let local_player_id = ui.local_player_id();
        if let Some(object_id) = next_plane_camera_lock_object_id(&mut ui.state.meta_demo, local_player_id) {
            with_tactical_view(|view| {
                view.set_camera_lock(Some(object_id));
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_LOCK_CAMERA_TO_SELECTION")
    {
        let selected_id = first_selected_object_id_for_local_player(ui.local_player_id());
        with_tactical_view(|view| {
            let mut next_camera_lock = selected_id;
            if next_camera_lock.is_some() && view.camera_lock_id() == next_camera_lock {
                next_camera_lock = None;
                view.force_redraw();
            }
            view.set_camera_lock(next_camera_lock);
        });
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if let Some((is_cheat_alias, script_index)) = parse_runscript_alias(&record.name) {
        if is_cheat_alias && TheGameLogic::is_in_multiplayer_game() {
            return None;
        }
        run_key_script_alias(script_index);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_SOUND") {
        if let Some(manager) = get_global_audio_manager() {
            if let Ok(mut audio) = manager.lock() {
                if audio.is_on(AudioAffect::Sound) {
                    stop_movies_for_sound_toggle(display_dispatch, ui);
                    audio.set_on(false, AudioAffect::All);
                } else {
                    audio.set_on(true, AudioAffect::All);
                }
            }
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_TOGGLE_MILITARY_SUBTITLES")
    {
        // Fixtures without a receiving UI driver still consume the alias.
        let _ = try_dispatch_ui_input(
            game_engine::common::message_stream::UiInputAction::DemoMilitarySubtitle,
            display_dispatch,
            ui,
        );
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_NEXT_OBJECTIVE_MOVIE")
    {
        if TheGameLogic::is_in_game() {
            let _ = dispatch_display_input(
                game_engine::common::message_stream::DisplayInputAction::NextObjectiveMovie,
                display_dispatch,
                ui,
            );
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if let Some(movie_index) = parse_objective_movie_alias(&record.name) {
        if TheGameLogic::is_in_game() {
            let _ = dispatch_display_input(
                game_engine::common::message_stream::DisplayInputAction::PlayObjectiveMovie(
                    movie_index as u8,
                ),
                display_dispatch,
                ui,
            );
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_PLAY_CAMEO_MOVIE") {
        if TheGameLogic::is_in_game() {
            let _ = dispatch_display_input(
                game_engine::common::message_stream::DisplayInputAction::ToggleCameoMovie,
                display_dispatch,
                ui,
            );
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TIME_OF_DAY") {
        if let Some((time_of_day, is_snow, force_time, force_weather)) =
            ui.state.session_model_environment
        {
            let next_time_of_day = match time_of_day {
                1 => TimeOfDay::Afternoon,
                2 => TimeOfDay::Evening,
                3 => TimeOfDay::Night,
                _ => TimeOfDay::Morning,
            };
            ui.state.session_model_environment =
                Some((next_time_of_day as i32, is_snow, force_time, force_weather));
            ui.state.pending_drawable_time_of_day = Some(next_time_of_day);
            ui.state.requested_session_time_of_day = Some(next_time_of_day);
            if force_time {
                refresh_drawable_model_conditions(
                    ui,
                    force_time.then_some(next_time_of_day == TimeOfDay::Night),
                    None,
                );
            }
        } else if let Some(global_data) = get_global_data() {
            // C++ CommandXlat cycles TheWritableGlobalData->m_timeOfDay when the
            // session model environment has not been published yet.
            use game_engine::common::ini::TimeOfDay as GlobalTimeOfDay;
            let mut global = global_data.write();
            global.time_of_day = match global.time_of_day {
                GlobalTimeOfDay::Morning => GlobalTimeOfDay::Afternoon,
                GlobalTimeOfDay::Afternoon => GlobalTimeOfDay::Evening,
                GlobalTimeOfDay::Evening => GlobalTimeOfDay::Night,
                GlobalTimeOfDay::Night => GlobalTimeOfDay::Morning,
                GlobalTimeOfDay::Invalid => GlobalTimeOfDay::Morning,
            };
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_TOGGLE_SHADOW_VOLUMES")
    {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.use_shadow_volumes = !global.use_shadow_volumes;
            global.use_shadow_decals = !global.use_shadow_decals;
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_FOGOFWAR") {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.fog_of_war_on = !global.fog_of_war_on;
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_TRACKMARKS") {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.make_track_marks = !global.make_track_marks;
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_WATERPLANE") {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.use_water_plane = !global.use_water_plane;
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_RENDER") {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.disable_render = !global.disable_render;
        }
        return None; // C++ KEEP_MESSAGE
    }

    #[cfg(any(debug_assertions, feature = "internal"))]
    if record
        .name
        .eq_ignore_ascii_case("DEMO_TOGGLE_BEHIND_BUILDINGS")
    {
        if receiving_hosted {
            assert!(try_dispatch_ui_input(
                UiInputAction::GraphicsMeta(GraphicsMetaAction::ToggleBehindBuildings),
                display_dispatch,
                ui,
            ), "native marker toggle requires its receiving world");
        } else if get_global_data().is_some() {
            let mut show_markers = TheGameLogic::get_show_behind_building_markers();
            let label = toggle_behind_buildings(&mut show_markers);
            TheGameLogic::set_show_behind_building_markers(show_markers);
            ui.message(label);
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_LETTERBOX") {
        let handled = dispatch_ui_input(
            game_engine::common::message_stream::UiInputAction::ToggleShellTopVisibility,
            display_dispatch,
            ui,
        );
        if !handled {
            let _ = dispatch_display_input(
                game_engine::common::message_stream::DisplayInputAction::ToggleLetterbox,
                display_dispatch,
                ui,
            );
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_TOGGLE_MOTION_BLUR_ZOOM")
    {
        toggle_motion_blur_zoom_filter(&mut ui.state.meta_demo);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_BW_VIEW") {
        toggle_bw_view_mode(&mut ui.state.meta_demo);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_RED_VIEW") {
        toggle_bw_color_view(FilterMode::BWRedAndWhite);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_GREEN_VIEW") {
        toggle_bw_color_view(FilterMode::BWGreenAndWhite);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_TOGGLE_SUPPLY_CENTER_PLACEMENT")
    {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.debug_supply_center_placement = !global.debug_supply_center_placement;
            ui.message(if global.debug_supply_center_placement {
                "Log SupplyCenter Placement is ON"
            } else {
                "Log SupplyCenter Placement is OFF"
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_AI_DEBUG") {
        if let Some(global_data) = get_global_data() {
            let debug_level = {
                let mut global = global_data.write();
                global.debug_ai.value = global.debug_ai.value.saturating_add(1);
                if global.debug_ai.value >= 6 {
                    global.debug_ai.value = 0;
                }
                global.debug_ai.value
            };

            if debug_level == 0 {
                ui.message("Debug AI Mode is OFF");
            } else {
                ui.message(&format!("Debug AI Mode is Level {}", debug_level));
            }
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_CAMERA_DEBUG") {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.debug_camera = !global.debug_camera;
            ui.message(if global.debug_camera {
                "Debug Camera Mode is On"
            } else {
                "Debug Camera Mode is OFF"
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_VISIONDEBUG") {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.debug_visibility = !global.debug_visibility;
            ui.message(if global.debug_visibility {
                "Debug Vision Mode is On"
            } else {
                "Debug Vision Mode is OFF"
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_TOGGLE_PROJECTILEDEBUG")
    {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.debug_projectile_path = !global.debug_projectile_path;
            ui.message(if global.debug_projectile_path {
                "Debug Projectile Path Mode is On"
            } else {
                "Debug Projectile Path Mode is OFF"
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_THREATDEBUG") {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.debug_threat_map = !global.debug_threat_map;
            if global.debug_threat_map {
                global.debug_cash_value_map = false;
            }
            ui.message(if global.debug_threat_map {
                "Debug Threat Map is On"
            } else {
                "Debug Threat Map is OFF"
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_CASHMAPDEBUG") {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.debug_cash_value_map = !global.debug_cash_value_map;
            if global.debug_cash_value_map {
                global.debug_threat_map = false;
            }
            ui.message(if global.debug_cash_value_map {
                "Debug Cash Value Map is On"
            } else {
                "Debug Cash Value Map is OFF"
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_TOGGLE_GRAPHICALFRAMERATEBAR")
    {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.debug_show_graphical_framerate = !global.debug_show_graphical_framerate;
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_SHOW_EXTENTS") {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.show_collision_extents = !global.show_collision_extents;
            ui.message(if global.show_collision_extents {
                "Show Object Extents ON"
            } else {
                "Show Object Extents OFF"
            });
        }
        return None; // C++ KEEP_MESSAGE
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_SHOW_AUDIO_LOCATIONS")
    {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.show_audio_locations = !global.show_audio_locations;
            ui.message(if global.show_audio_locations {
                "Show AudioLocations ON"
            } else {
                "Show AudioLocations OFF"
            });
        }
        return None; // C++ KEEP_MESSAGE
    }

    if record.name.eq_ignore_ascii_case("DEMO_SHOW_HEALTH") {
        // C++ KEEP_MESSAGE after toggle.
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.show_object_health = !global.show_object_health;
            ui.message(if global.show_object_health {
                "Object Health ON"
            } else {
                "Object Health OFF"
            });
        }
        return None;
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_METRICS") {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.show_metrics = !global.show_metrics;
        }
        return None; // C++ KEEP_MESSAGE
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_DEBUG_STATS") {
        dispatch_display_input(
            game_engine::common::message_stream::DisplayInputAction::ToggleDebug(
                game_engine::common::message_stream::DisplayDebugKind::Statistics,
            ),
            display_dispatch,
            ui,
        );
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEBUG_DUMP_PLAYER_OBJECTS")
    {
        dump_player_object_counts(false, ui);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEBUG_DUMP_ALL_PLAYER_OBJECTS")
    {
        dump_player_object_counts(true, ui);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEBUG_OBJECT_ID_PERFORMANCE")
    {
        report_object_id_lookup_performance(ui);
        return None;
    }

    if record
        .name
        .eq_ignore_ascii_case("DEBUG_DRAWABLE_ID_PERFORMANCE")
    {
        report_drawable_id_lookup_performance(ui);
        return None;
    }

    if record
        .name
        .eq_ignore_ascii_case("DEBUG_SLEEPY_UPDATE_PERFORMANCE")
    {
        let count = TheGameLogic::get_number_sleepy_updates();
        ui.message(&format!("Number of Sleepy Modules: {count}."));
        return None;
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_NETWORK") {
        toggle_demo_network_runtime();
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_CYCLE_LOD_LEVEL") {
        cycle_dynamic_lod_level(ui);
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_TOGGLE_PARTICLEDEBUG")
    {
        dispatch_display_input(
            game_engine::common::message_stream::DisplayInputAction::ToggleDebug(
                game_engine::common::message_stream::DisplayDebugKind::Particles,
            ),
            display_dispatch,
            ui,
        );
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_AUDIODEBUG") {
        dispatch_display_input(
            game_engine::common::message_stream::DisplayInputAction::ToggleDebug(
                game_engine::common::message_stream::DisplayDebugKind::Audio,
            ),
            display_dispatch,
            ui,
        );
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_AVI") {
        let _ = dispatch_display_input(
            game_engine::common::message_stream::DisplayInputAction::ToggleMovieCapture,
            display_dispatch,
            ui,
        );
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_MUSIC") {
        let manager = get_global_audio_manager().unwrap_or_else(initialize_global_audio_manager);
        if let Ok(mut audio) = manager.lock() {
            // C++ toggles the Music affect flag; is_music_playing alone misses
            // "on but not currently streaming" fixture state.
            if audio.is_on(AudioAffect::Music) {
                audio.stop_audio(AudioAffect::Music);
                audio.set_on(false, AudioAffect::Music);
                ui.message("Stopping Music");
            } else {
                audio.set_on(true, AudioAffect::Music);
                audio.resume_audio(AudioAffect::Music);
                ui.message("Resuming Music");
            }
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_MUSIC_NEXT_TRACK") {
        if let Some(track_name) = cycle_music_track(true) {
            ui.message(&format!("Playing Track: {track_name}"));
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_MUSIC_PREV_TRACK") {
        if let Some(track_name) = cycle_music_track(false) {
            ui.message(&format!("Playing Track: {track_name}"));
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_PERFORM_STATISTICAL_DUMP")
    {
        if let Some(global_data) = get_global_data() {
            global_data.write().dump_performance_statistics = true;
        }
        ui.message(&format!(
            "Statistics dump made on frame: {}",
            TheGameLogic::get_frame()
        ));
        return None;
    }

    if record.name.eq_ignore_ascii_case("DEMO_WIN") {
        TheVictoryConditions::set_local_allied_victory(true);
        let __arc_bind = ThePlayerList();
if let Ok(list) = __arc_bind.read() {
            if let Some(local_player) = list.get_local_player() {
                if let Ok(mut guard) = local_player.write() {
                    guard.set_defeated(false);
                }
            }
        }
        let script_engine = get_script_engine();
        if let Ok(mut guard) = script_engine.write() {
            if let Some(engine) = guard.as_mut() {
                engine.start_end_game_timer();
            }
        }
        ui.message("Instant Win");
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_ZOOM_LOCK") {
        let zoom_limited = with_tactical_view(|view| {
            let next = !view.is_zoom_limited();
            view.set_zoom_limited(next);
            next
        });
        ui.message(if zoom_limited {
            "Camera Zoom Limit: ON"
        } else {
            "Camera Zoom Limit: OFF"
        });
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_TOGGLE_SPECIAL_POWER_DELAYS")
    {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.special_power_uses_delay = !global.special_power_uses_delay;
            ui.message(if global.special_power_uses_delay {
                "Special Power (Superweapon) Delay: ON"
            } else {
                "Special Power (Superweapon) Delay: OFF"
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("DEMO_TOGGLE_FEATHER_WATER")
    {
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.feather_water -= 1;
            if global.feather_water < 0 {
                global.feather_water = 5;
            }
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("CHEAT_SHOW_HEALTH") {
        // C++ KEEP_MESSAGE; gated out of multiplayer.
        if TheGameLogic::is_in_multiplayer_game() {
            return None;
        }
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.show_object_health = !global.show_object_health;
            ui.message(if global.show_object_health {
                "Object Health ON"
            } else {
                "Object Health OFF"
            });
        }
        return None;
    }

    if record
        .name
        .eq_ignore_ascii_case("CHEAT_TOGGLE_MESSAGE_TEXT")
    {
        if TheGameLogic::is_in_multiplayer_game() {
            return None;
        }
        ui.toggle_messages();
        if ui.is_messages_on() {
            ui.message("GUI:MessagesOn");
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record.name.eq_ignore_ascii_case("DEMO_TOGGLE_MESSAGE_TEXT") {
        ui.toggle_messages();
        if ui.is_messages_on() {
            ui.message("GUI:MessagesOn");
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    if record
        .name
        .eq_ignore_ascii_case("CHEAT_TOGGLE_SPECIAL_POWER_DELAYS")
    {
        if TheGameLogic::is_in_multiplayer_game() {
            return None;
        }
        if let Some(global_data) = get_global_data() {
            let mut global = global_data.write();
            global.special_power_uses_delay = !global.special_power_uses_delay;
            ui.message(if global.special_power_uses_delay {
                "Special Power (Superweapon) Delay: ON"
            } else {
                "Special Power (Superweapon) Delay: OFF"
            });
        }
        return Some(GameMessageDisposition::DestroyMessage);
    }

    // C++ consumes these command-map keybinds by appending the corresponding
    // message type. Rust keeps input parity by consuming even when full message
    // handlers are not ported yet.
    if is_unimplemented_cpp_command_name(&record.name) {
        return Some(GameMessageDisposition::DestroyMessage);
    }

    None
}

fn can_enter_place_beacon_mode() -> bool {
    if !TheGameLogic::is_in_multiplayer_game() || TheGameLogic::is_in_replay_game() {
        return false;
    }

    let Some(local_player) = ThePlayerList()
        .read()
        .ok()
        .and_then(|list| list.get_local_player().cloned())
    else {
        return false;
    };

    let Ok(local_guard) = local_player.read() else {
        return false;
    };
    if !local_guard.is_player_active() {
        return false;
    }

    let net_min_players = get_global_data()
        .map(|data| data.read().net_min_players)
        .unwrap_or(0);
    let is_multiplayer_session = get_game_engine()
        .map(|engine| engine.lock().is_multiplayer_session())
        .unwrap_or(false);
    if net_min_players != 0 && !is_multiplayer_session {
        return false;
    }

    let Some(template_name) = local_guard
        .get_player_template()
        .map(|template| template.beacon_name.clone())
    else {
        return false;
    };
    if template_name.is_empty() {
        return false;
    }

    let Some(beacon_template) = TheThingFactory::find_template(&template_name) else {
        return false;
    };
    let mut count = [0];
    local_guard.count_objects_by_thing_template(
        std::slice::from_ref(&beacon_template),
        false,
        false,
        &mut count,
    );
    debug!(
        "MSG_META_PLACE_BEACON - Player already has {} beacons active",
        count[0]
    );

    let max_beacons = with_multiplayer_settings(|settings| settings.max_beacons_per_player);
    count[0] < max_beacons
}
