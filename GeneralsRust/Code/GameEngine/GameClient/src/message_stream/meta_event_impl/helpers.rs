// Split from `message_stream/meta_event.rs` dump. Included by `meta_event_impl/mod.rs`.

fn parse_objective_movie_alias(name: &str) -> Option<i32> {
    let upper = name.to_ascii_uppercase();
    let suffix = upper.strip_prefix("DEMO_PLAY_OBJECTIVE_MOVIE")?;
    let value = suffix.parse::<i32>().ok()?;
    if (1..=6).contains(&value) {
        Some(value)
    } else {
        None
    }
}

fn parse_runscript_alias(name: &str) -> Option<(bool, i32)> {
    let upper = name.to_ascii_uppercase();
    if let Some(suffix) = upper.strip_prefix("CHEAT_RUNSCRIPT") {
        let value = suffix.parse::<i32>().ok()?;
        return (1..=9).contains(&value).then_some((true, value));
    }

    if let Some(suffix) = upper.strip_prefix("DEMO_RUNSCRIPT") {
        let value = suffix.parse::<i32>().ok()?;
        return (1..=9).contains(&value).then_some((false, value));
    }

    None
}

fn audio_debug_display_callback(
    _display: &mut DebugDisplay,
    _user_data: Option<&mut dyn std::any::Any>,
) {
}

fn particle_system_debug_display_callback(
    _display: &mut DebugDisplay,
    _user_data: Option<&mut dyn std::any::Any>,
) {
}

fn stat_debug_display_callback(
    _display: &mut DebugDisplay,
    _user_data: Option<&mut dyn std::any::Any>,
) {
}

fn toggle_script_display_debug_callback(
    receiver: &mut crate::core::script_action_handler::ScriptDisplayReceiver,
    target: DebugDisplayCallback,
) {
    let active = get_script_display_debug_callback(receiver);
    let same_callback = active
        .map(|callback| callback as usize == target as usize)
        .unwrap_or(false);
    let _ = set_script_display_debug_callback(
        receiver,
        if same_callback { None } else { Some(target) },
    );
}

fn toggle_demo_network_runtime() {
    #[cfg(not(feature = "network"))]
    {
        // Offline stub: demo cheat toggles the receiving owner's facade when the
        // meta dispatcher later gains a WindowManagerOwner loan. Until then the
        // cheat is a no-op (no process network singleton).
        log::debug!("DEMO_TOGGLE_NETWORK ignored offline without NetworkCompatState loan");
    }

    #[cfg(feature = "network")]
    {
        let _ = game_network::get_network();
    }
}

fn set_vtune_enabled(demo: &mut MetaDemoState, enabled: bool) {
    demo.vtune_enabled = enabled;
}

#[cfg(test)]
fn is_vtune_enabled_for_tests(demo: &MetaDemoState) -> bool {
    demo.vtune_enabled
}

fn adjust_skate_distance_override(demo: &mut MetaDemoState, delta: f32) -> f32 {
    let next = demo.skate_distance_override + delta;
    demo.skate_distance_override = next;
    next
}

#[cfg(test)]
fn set_skate_distance_override_for_tests(demo: &mut MetaDemoState, value: f32) {
    demo.skate_distance_override = value;
}

fn dump_used_map_assets() -> std::io::Result<()> {
    let mut names = Vec::new();
    with_drawable_manager_ref(|manager| {
        for drawable_id in manager.get_all_drawable_ids() {
            let Some(drawable) = manager.get_drawable(drawable_id) else {
                continue;
            };
            let Some(name) = drawable.get_template_name() else {
                continue;
            };
            if !name.is_empty() {
                names.push(name.to_string());
            }
        }
    });
    names.sort();
    names.dedup();

    let mut output = String::new();
    for name in names {
        output.push_str(&name);
        output.push('\n');
    }
    fs::write("UsedMapAssets.txt", output)
}

fn cycle_dynamic_lod_level(ui: &mut crate::message_stream::ReceivingUi<'_>) {
    let next = match ui.state.meta_demo.cycle_lod_level {
        DynamicGameLODLevel::VeryHigh => DynamicGameLODLevel::High,
        DynamicGameLODLevel::High => DynamicGameLODLevel::Medium,
        DynamicGameLODLevel::Medium => DynamicGameLODLevel::Low,
        _ => DynamicGameLODLevel::VeryHigh,
    };
    ui.state.meta_demo.cycle_lod_level = next;

    game_engine::common::game_lod::set_dynamic_lod_from_string(next.to_str());
    let message = format!("Dynamic Game Detail {}", next.to_str());
    ui.message(&message);
}

#[cfg(test)]
fn set_cycle_lod_level_state_for_tests(demo: &mut MetaDemoState, level: DynamicGameLODLevel) {
    demo.cycle_lod_level = level;
}

fn next_plane_camera_lock_object_id(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    demo: &mut MetaDemoState,
    local_player_id: i32,
) -> Option<u32> {
    let port = meta_port?;
    let mut candidates = port.airborne_object_candidates();
    if candidates.is_empty() {
        candidates.extend(
            port.selected_objects(local_player_id)
                .into_iter()
                .filter(|object_id| port.object_is_airborne_non_projectile(*object_id)),
        );
    }
    let mut seen = std::collections::HashSet::new();
    candidates.retain(|object_id| seen.insert(*object_id));
    if candidates.is_empty() {
        return None;
    }

    let previous = demo.last_plane_lock_object_id;
    let next = if let Some(previous_id) = previous {
        if let Some(index) = candidates.iter().position(|id| *id == previous_id) {
            candidates[(index + 1) % candidates.len()]
        } else {
            candidates[0]
        }
    } else {
        candidates[0]
    };
    demo.last_plane_lock_object_id = Some(next);
    Some(next)
}

#[cfg(test)]
fn set_last_plane_lock_object_id_for_tests(demo: &mut MetaDemoState, object_id: Option<u32>) {
    demo.last_plane_lock_object_id = object_id;
}

fn toggle_bw_color_view(mode: FilterMode) {
    with_tactical_view(|view| {
        if view.get_view_filter_type() == FilterType::BlackAndWhite {
            view.set_view_filter_mode(FilterMode::Null);
            view.set_view_filter(FilterType::Null);
            view.set_fade_parameters(30, -1);
            return;
        }

        view.set_view_filter_mode(mode);
        view.set_view_filter(FilterType::BlackAndWhite);
        view.set_fade_parameters(30, 1);
    });
}

fn toggle_bw_view_mode(meta_port: Option<&ClientMetaEventPort<'_>>, demo: &mut MetaDemoState) {
    let mode = demo.bw_view_mode;
    match mode {
        0 => {
            game_engine::common::global_data::write().writable.wireframe = true;
            with_tactical_view(|view| view.set_3d_wireframe_mode(true));
            demo.bw_view_mode = 1;
        }
        1 => {
            let mut should_disable_wireframe = false;
            with_tactical_view(|view| {
                if view.get_view_filter_type() == FilterType::Crossfade {
                    view.set_view_filter_mode(FilterMode::Null);
                    view.set_view_filter(FilterType::Null);
                    view.set_fade_parameters(0, -1);
                } else {
                    if let Some(port) = meta_port {
                        port.script_freeze_time();
                    }
                    view.set_view_filter_mode(FilterMode::CrossfadeFbMask);
                    view.set_view_filter(FilterType::Crossfade);
                    view.set_fade_parameters(60, -1);
                    view.set_3d_wireframe_mode(false);
                    should_disable_wireframe = true;
                    demo.bw_view_mode = 2;
                }
            });
            if should_disable_wireframe {
                game_engine::common::global_data::write().writable.wireframe = false;
            }
        }
        _ => {
            if let Some(port) = meta_port {
                port.script_unfreeze_time();
            }
            demo.bw_view_mode = 0;
        }
    }
}

fn toggle_motion_blur_zoom_filter(demo: &mut MetaDemoState) {
    with_tactical_view(|view| {
        if view.get_view_filter_type() == FilterType::MotionBlur {
            view.set_view_filter_mode(FilterMode::Null);
            view.set_view_filter(FilterType::Null);
            return;
        }

        let saturate = {
            let current = demo.motion_blur_zoom_saturate;
            demo.motion_blur_zoom_saturate = !current;
            current
        };

        let mut mode = if saturate {
            FilterMode::MBInAndOutSaturate
        } else {
            FilterMode::MBInAndOutAlpha
        };
        if view.camera_lock_id().is_some() {
            mode = FilterMode::MBPanAlpha;
        }

        let mut filter_pos = *view.position();
        filter_pos.x += 200.0;
        filter_pos.y += 200.0;
        view.set_view_filter_pos(&filter_pos);
        view.set_view_filter_mode(mode);
        view.set_view_filter(FilterType::MotionBlur);
    });
}

fn run_key_script_alias(meta_port: Option<&ClientMetaEventPort<'_>>, script_index: i32) {
    if let Some(port) = meta_port {
        port.run_script(&format!("KEY_F{script_index}"));
    }
}

fn local_selection_object_ids(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    local_player_id: i32,
) -> Vec<u32> {
    meta_port
        .map(|port| port.selected_objects(local_player_id))
        .unwrap_or_default()
}

fn dump_player_object_counts(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    include_all_objects: bool,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) {
    let Some(port) = meta_port else {
        return;
    };
    ui.message("*******************************");
    ui.message("Dumping player object counts");
    for line in port.player_object_count_lines(include_all_objects) {
        ui.message(&line);
    }
}

fn report_object_id_lookup_performance(
    meta_port: Option<&ClientMetaEventPort<'_>>,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) {
    let Some(port) = meta_port else {
        return;
    };
    for number_lookups in [10_000_usize, 100_000_usize, 1_000_000_usize] {
        let (elapsed, next_index) = port.measure_object_id_lookup(number_lookups);
        ui.message(&format!(
            "Time to run {number_lookups} ObjectID lookups is {elapsed:.6}. Next index is {next_index}."
        ));
    }
}

fn report_drawable_id_lookup_performance(ui: &mut crate::message_stream::ReceivingUi<'_>) {
    // Wave 1006: dual-world residual — report presentation drawable count instead of
    // hammering empty dual-world id space timing.
    if dual_world_registry_unavailable() {
        let n = TheGameClient::get()
            .map(|c| c.drawable_count())
            .unwrap_or(0);
        ui.message(&format!(
            "Dual-world residual: presentation shell has {n} drawables (no DrawableID lookup timing)."
        ));
        return;
    }

    let maybe_client = TheGameClient::get();
    for number_lookups in [10_000_u32, 100_000_u32, 1_000_000_u32] {
        let start = Instant::now();
        for test_index in 1..number_lookups {
            let value = maybe_client.and_then(|client| client.find_drawable_by_id(test_index));
            black_box(value);
        }
        let elapsed = start.elapsed().as_secs_f64();
        let next_index = Drawable::get_drawable_id_counter();
        ui.message(&format!(
            "Time to run {number_lookups} DrawableID lookups is {elapsed:.6}. Next index is {next_index}."
        ));
    }
}

/// Called only with the presentation recipient supplied by the driving client.
pub(crate) fn execute_display_input_action(
    action: game_engine::common::message_stream::DisplayInputAction,
    receiver: &mut crate::core::script_action_handler::ScriptDisplayReceiver,
    owner: &crate::gui::window_manager::WindowManagerOwner,
    videos: Option<&mut crate::gui::window_video_manager::WindowVideoManager>,
) -> Option<bool> {
    use game_engine::common::message_stream::{
        DisplayDebugKind as Kind, DisplayInputAction as Action,
    };
    Some(match action {
        Action::IsMoviePlaying => {
            crate::core::script_action_handler::is_script_display_movie_playing(receiver)
        }
        Action::StopMovie => stop_script_display_movie(receiver),
        Action::StopRadarMovie => {
            crate::gui::window_video_manager::stop_radar_movie_for_owner(owner, videos?);
            true
        }
        Action::NextObjectiveMovie => videos?.advance_objective_movie(owner),
        Action::PlayObjectiveMovie(index) => videos?.play_objective_movie(owner, index),
        Action::ToggleCameoMovie => videos?.toggle_cameo_movie(owner),
        Action::ToggleLetterbox => toggle_script_display_letter_box(receiver),
        Action::ToggleMovieCapture => toggle_script_display_movie_capture(receiver),
        Action::ToggleDebug(kind) => {
            let target = match kind {
                Kind::Statistics => stat_debug_display_callback,
                Kind::Particles => particle_system_debug_display_callback,
                Kind::Audio => audio_debug_display_callback,
            };
            toggle_script_display_debug_callback(receiver, target);
            true
        }
    })
}

fn dispatch_display_input(
    action: game_engine::common::message_stream::DisplayInputAction,
    dispatch: &mut game_engine::common::message_stream::WindowInputDispatchFn<'_>,

    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> bool {
    matches!(
        ui.dispatch(
            dispatch,
            game_engine::common::message_stream::WindowInputDispatch::Display(action)
        ),
        Some(game_engine::common::message_stream::WindowInputDispatchResult::Display(true))
    )
}

/// A translator's synchronous GUI operation. The caller owns the actual window
/// manager loan; callbacks receive only that same instance's Effects.
pub(crate) fn execute_ui_input_action(
    action: game_engine::common::message_stream::UiInputAction,
    manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    game_ending: bool,
) -> bool {
    use game_engine::common::message_stream::UiInputAction as Action;
    match action {
        Action::DemoMilitarySubtitle => {
            let frame = effects.logic_frame();
            effects.military_subtitle("MSG:Testing", 10_000, manager);
            true
        }
        Action::ToggleDiplomacy { immediate } => {
            crate::gui::callbacks::diplomacy::toggle_diplomacy(immediate, manager, effects, None)
                .is_ok()
        }
        Action::ToggleControlBar => {
            crate::gui::callbacks::control_bar_callbacks::toggle_control_bar(
                false, manager, effects,
            )
            .is_ok()
        }
        Action::ToggleQuitMenu => {
            effects.with_receiving_manager(manager, |effects| {
                crate::gui::callbacks::quit_menu::toggle_quit_menu_receiving(
                    game_ending,
                    effects,
                    None,
                );
            });
            true
        }
        Action::ToggleShellTopVisibility => {
            let owner = effects
                .window_manager_owner
                .expect("Shell operation requires receiving owner");
            let (active, layout) = owner
                .with_shell_ref(|shell| (shell.is_shell_active(), shell.top_layout_receipt()))
                .unwrap_or((false, None));
            if active {
                if let Some(layout) = layout {
                    let hide = !layout.borrow().is_hidden();
                    layout.borrow().hide_with_manager(manager, hide);
                }
            }
            active
        }
        Action::GraphicsMeta(_) => false,
        Action::ActivateHotKey(key) => {
            let Some(key) = char::from_u32(key) else {
                return false;
            };
            let activation = manager.hot_keys.activation(&key.to_string());
            activation.is_some_and(|activation| activation.execute(manager, effects))
        }
    }
}

pub(crate) fn try_dispatch_ui_input(
    action: game_engine::common::message_stream::UiInputAction,
    dispatch: &mut game_engine::common::message_stream::WindowInputDispatchFn<'_>,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> bool {
    match ui.dispatch(
        dispatch,
        game_engine::common::message_stream::WindowInputDispatch::Ui(action),
    ) {
        Some(game_engine::common::message_stream::WindowInputDispatchResult::Ui(handled)) => {
            handled
        }
        _ => false,
    }
}

pub(crate) fn dispatch_ui_input(
    action: game_engine::common::message_stream::UiInputAction,
    dispatch: &mut game_engine::common::message_stream::WindowInputDispatchFn<'_>,

    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> bool {
    match ui.dispatch(
        dispatch,
        game_engine::common::message_stream::WindowInputDispatch::Ui(action),
    ) {
        Some(game_engine::common::message_stream::WindowInputDispatchResult::Ui(handled)) => {
            handled
        }
        _ => panic!("GUI translator operation requires its receiving UI driver"),
    }
}
