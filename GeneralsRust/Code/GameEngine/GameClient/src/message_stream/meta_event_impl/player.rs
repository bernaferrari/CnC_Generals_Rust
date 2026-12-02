// Split from `message_stream/meta_event.rs` dump. Included by `meta_event_impl/mod.rs`.

fn kill_local_player_selection(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    local_player_id: i32,
) {
    if let Some(port) = meta_port {
        port.kill_selected_objects(local_player_id);
    }
}

fn kill_all_enemy_objects_for_local_player(meta_port: Option<&ClientMetaEventPort<'_>>) {
    if let Some(port) = meta_port {
        port.kill_enemy_objects_of_local_player();
    }
}

fn first_selected_object_id_for_local_player(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    local_player_id: i32,
) -> Option<u32> {
    meta_port?.selected_objects(local_player_id).into_iter().next()
}

fn adjust_local_selection_veterancy(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    delta: i32,
    local_player_id: i32,
) {
    if let Some(port) = meta_port {
        port.adjust_selected_veterancy(local_player_id, delta);
    }
}

fn clear_local_player_selection(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    local_player_id: i32,
) {
    if let Some(port) = meta_port {
        port.clear_selection(local_player_id);
    }
}

fn local_player_side_name(meta_port: Option<&ClientMetaEventPort<'_>>) -> Option<String> {
    meta_port?.local_player_side_name()
}

fn local_player_index_u32(meta_port: Option<&ClientMetaEventPort<'_>>) -> Option<u32> {
    meta_port?.local_player_index_u32()
}

fn adjust_texture_reduction_factor(delta: i32) {
    let Some(global_data) = get_global_data() else {
        return;
    };
    let mut global = global_data.write();
    global.texture_reduction_factor = (global.texture_reduction_factor + delta).clamp(0, 4);
}

fn reveal_local_player_map_permanently(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    shroud_control: Option<&generals_sim::shroud::ShroudControl>,
) {
    let (Some(player_id), Some(shroud)) = (local_player_index_u32(meta_port), shroud_control) else {
        return;
    };
    let _ = shroud.reveal_map_for_player_permanently(player_id);
}

fn shroud_local_player_map(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    shroud_control: Option<&generals_sim::shroud::ShroudControl>,
) {
    let (Some(player_id), Some(shroud)) = (local_player_index_u32(meta_port), shroud_control) else {
        return;
    };
    let _ = shroud.undo_reveal_and_shroud_map_for_player(player_id);
}

fn apply_local_player_switch_side_effects(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    initialize_shortcut_bar: bool,
    ui: &mut crate::core::subsystems::InGameUISubsystem,
) {
    clear_local_player_selection(meta_port, ui.local_player_id());
    if let Some(side) = local_player_side_name(meta_port) {
        if initialize_shortcut_bar {
            TheControlBar::init_special_power_shortcut_bar_for_player(&side, ui);
        }
        TheControlBar::set_control_bar_scheme_by_player(&side, ui);
    }
}

fn set_local_player_index_with_refresh(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    index: i32,
    initialize_shortcut_bar: bool,
    ui: &mut crate::core::subsystems::InGameUISubsystem,
    shroud_control: Option<&generals_sim::shroud::ShroudControl>,
    logic_frame: u32,
) {
    let Some(port) = meta_port else {
        return;
    };
    if !port.set_local_player_index(index) {
        return;
    }
    ui.set_local_player_id(index);
    if let Some(shroud) = shroud_control {
        let local_index = port.local_player_index();
        let radar = game_engine::common::system::radar::get_radar_system();
        let _ = shroud.refresh_local_player(logic_frame, local_index, &radar);
    }
    apply_local_player_switch_side_effects(meta_port, initialize_shortcut_bar, ui);
}

fn switch_to_next_non_neutral_player(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    ui: &mut crate::core::subsystems::InGameUISubsystem,
    shroud_control: Option<&generals_sim::shroud::ShroudControl>,
    logic_frame: u32,
) -> bool {
    let Some(port) = meta_port else {
        return false;
    };
    let player_count = port.player_count() as i32;
    if player_count <= 0 {
        return false;
    }
    let current = port.local_player_index();
    if current == PLAYER_INDEX_INVALID || current < 0 || current >= player_count {
        return false;
    }

    let mut target = current;
    if player_count > 1 {
        let mut idx = current;
        loop {
            idx += 1;
            if idx >= player_count {
                idx = 0;
            }
            if idx == current {
                break;
            }
            if port.player_type_at_index(idx) == Some(PlayerType::Neutral) {
                continue;
            }
            target = idx;
            break;
        }
    }

    set_local_player_index_with_refresh(
        meta_port,
        target,
        true,
        ui,
        shroud_control,
        logic_frame,
    );
    target != current
}

fn switch_local_player_between_sides(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    side_a: &str,
    side_b: &str,
    ui: &mut crate::core::subsystems::InGameUISubsystem,
    shroud_control: Option<&generals_sim::shroud::ShroudControl>,
    logic_frame: u32,
) -> bool {
    let Some(port) = meta_port else {
        return false;
    };
    let current = port.local_player_index();
    if current == PLAYER_INDEX_INVALID || current < 0 {
        return false;
    }
    let Some(current_side) = port.player_side_at_index(current) else {
        return false;
    };
    let target_side = if current_side.eq_ignore_ascii_case(side_a) {
        side_b
    } else if current_side.eq_ignore_ascii_case(side_b) {
        side_a
    } else {
        return false;
    };

    let target_index = (0..port.player_count() as i32).find(|index| {
        port.player_side_at_index(*index)
            .is_some_and(|side| side.eq_ignore_ascii_case(target_side))
    });

    if let Some(index) = target_index {
        set_local_player_index_with_refresh(
            meta_port,
            index,
            false,
            ui,
            shroud_control,
            logic_frame,
        );
        true
    } else {
        false
    }
}

fn stop_movies_for_sound_toggle(
    dispatch: &mut game_engine::common::message_stream::WindowInputDispatchFn<'_>,

    ui: &mut crate::message_stream::ReceivingUi<'_>,
) {
    let _ = dispatch_display_input(
        game_engine::common::message_stream::DisplayInputAction::StopMovie,
        dispatch,
        ui,
    );
    let _ = dispatch_display_input(
        game_engine::common::message_stream::DisplayInputAction::StopRadarMovie,
        dispatch,
        ui,
    );
}

fn cycle_music_track(meta_port: Option<&ClientMetaEventPort<'_>>, next: bool) -> Option<String> {
    let manager = get_global_audio_manager()?;
    let mut audio = manager.lock().ok()?;

    let mut current = audio.get_music_track_name().to_string();
    if let Some(script_current) = meta_port.and_then(|port| port.script_current_track_name()) {
        if !script_current.is_empty() {
            current = script_current;
            audio.set_music_track_name(current.clone());
        }
    }

    audio.set_music_track_name(current);
    let next_track = if next {
        audio.next_music_track()
    } else {
        audio.prev_music_track()
    };

    if next_track.is_empty() {
        return None;
    }
    drop(audio);

    if let Some(port) = meta_port {
        port.script_set_music_track(&next_track);
    }
    Some(next_track)
}

fn refresh_drawable_model_conditions(
    ui: &mut crate::message_stream::ReceivingUi<'_>,
    is_night: Option<bool>,
    is_snow: Option<bool>,
) {
    ui.state.pending_model_condition_weather = Some((is_night, is_snow));
}
