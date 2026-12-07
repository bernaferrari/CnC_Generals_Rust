// Lifecycle: runtime-host status protocol — StatusSnap, parse_status, and
// control-file writes.

#[derive(Debug, Default, Clone)]
struct StatusSnap {
    state: String,
    ui_screen: String,
    /// Sticky host residual: skirmish menu was opened (survives InGame clear).
    skirmish_menu_ok: bool,
    map: String,
    frame: u32,
    startup_progress: f32,
    startup_phase: String,
    selected_count: u32,
    local_mobile_units: u32,
    construction: Option<ConstructionStatus>,
    match_damage_applied: f32,
    match_kills: u32,
    last_gameplay_cmd: String,
    match_over: bool,
    victory_label: String,
    presentation_frame_ok: bool,
    presentation_frame_shared: bool,
    presentation_object_count: u32,
    shell_screen_count: u32,
    shell_top_wnd: String,
    shell_active: bool,
    presentation_live_fallback_reads: u32,
    waypoint_mode: bool,
    live_frame_ok: bool,
    window_visible: bool,
    wnd_widget_tree_nav: bool,
    interactive_gameplay: bool,
    /// Physical workflow evidence. These intentionally have no fallback to
    /// `last_gameplay_cmd`, which is a runtime-host control-channel diagnostic.
    physical_build_and_produce: bool,
    physical_gather_resources: bool,
    physical_save_load_continue: bool,
    retail_sit_through_missing: String,
    render_item_count: u32,
    render_terrain_chunks: u32,
    render_models: u32,
    render_ui: u32,
    render_selection: u32,
    render_alive_objects: u32,
    render_fow_filtered: u32,
    render_frustum_culled: u32,
    render_model_missing: u32,
    fow_summary: String,
    camera_pos: String,
    camera_target: String,
    camera_constraints: String,
    camera_local_base: String,
    sample_unit_pos: String,
    radar_pixels: u32,
    radar_capture_reference: String,
    present_ms: f32,
    present_collect_ms: f32,
    present_terrain_ms: f32,
    present_forward_ms: f32,
    update_cpu_ms: f32,
    boot_stages: Vec<(u32, String)>,
}

fn parse_status(path: &Path) -> Option<StatusSnap> {
    let text = fs::read_to_string(path).ok()?;
    if text.trim().is_empty() {
        return None;
    }
    let mut snap = StatusSnap::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if k.trim().starts_with("bootstage.") {
            if let Some((ms, stage)) = v.trim().split_once('|') {
                snap.boot_stages
                    .push((ms.trim().parse().unwrap_or(0), stage.to_string()));
            }
            continue;
        }
        match k.trim() {
            "state" => snap.state = v.trim().to_string(),
            "ui_screen" => snap.ui_screen = v.trim().to_string(),
            "skirmish_menu_ok" => {
                snap.skirmish_menu_ok =
                    matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes");
            }
            "map" => snap.map = v.trim().to_string(),
            "frame" => snap.frame = v.trim().parse().unwrap_or(0),
            "startup_progress" => snap.startup_progress = v.trim().parse().unwrap_or(0.0),
            "startup_phase" => snap.startup_phase = v.trim().to_string(),
            "update_cpu_ms" => snap.update_cpu_ms = v.trim().parse().unwrap_or(0.0),
            "selected_count" => snap.selected_count = v.trim().parse().unwrap_or(0),
            "local_mobile_units" => snap.local_mobile_units = v.trim().parse().unwrap_or(0),
            "construction" => snap.construction = ConstructionStatus::decode(v.trim()),
            "match_damage_applied" => {
                snap.match_damage_applied = v.trim().parse().unwrap_or(0.0);
            }
            "match_kills" => snap.match_kills = v.trim().parse().unwrap_or(0),
            "last_gameplay_cmd" => snap.last_gameplay_cmd = v.trim().to_string(),
            "presentation_frame_ok" => {
                snap.presentation_frame_ok = matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            "presentation_frame_shared" => {
                snap.presentation_frame_shared = matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            "presentation_object_count" => {
                snap.presentation_object_count = v.trim().parse().unwrap_or(0);
            }
            "shell_screen_count" => {
                snap.shell_screen_count = v.trim().parse().unwrap_or(0);
            }
            "shell_top_wnd" => snap.shell_top_wnd = v.trim().to_string(),
            "shell_active" => {
                snap.shell_active = matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            "presentation_live_fallback_reads" => {
                snap.presentation_live_fallback_reads = v.trim().parse().unwrap_or(0);
            }
            "waypoint_mode" => {
                snap.waypoint_mode = matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            "live_frame_ok" => {
                snap.live_frame_ok = matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            "window_visible" => {
                snap.window_visible = matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            "wnd_widget_tree_nav" => {
                snap.wnd_widget_tree_nav = matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            "gameplay" | "interactive_gameplay" => {
                snap.interactive_gameplay = matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            "physical_build_and_produce" => {
                snap.physical_build_and_produce = matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            "physical_gather_resources" => {
                snap.physical_gather_resources = matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            "physical_save_load_continue" => {
                snap.physical_save_load_continue = matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                );
            }
            "retail_sit_through_missing" => {
                snap.retail_sit_through_missing = v.trim().to_string();
            }
            "render_item_count" => {
                snap.render_item_count = v.trim().parse().unwrap_or(0);
            }
            "render_terrain_chunks" => {
                snap.render_terrain_chunks = v.trim().parse().unwrap_or(0);
            }
            "render_models" => {
                snap.render_models = v.trim().parse().unwrap_or(0);
            }
            "render_ui" => {
                snap.render_ui = v.trim().parse().unwrap_or(0);
            }
            "render_selection" => {
                snap.render_selection = v.trim().parse().unwrap_or(0);
            }
            "render_alive_objects" => {
                snap.render_alive_objects = v.trim().parse().unwrap_or(0);
            }
            "render_fow_filtered" => {
                snap.render_fow_filtered = v.trim().parse().unwrap_or(0);
            }
            "render_frustum_culled" => {
                snap.render_frustum_culled = v.trim().parse().unwrap_or(0);
            }
            "render_model_missing" => snap.render_model_missing = v.trim().parse().unwrap_or(0),
            "fow_summary" => snap.fow_summary = v.trim().to_string(),
            "camera_pos" => snap.camera_pos = v.trim().to_string(),
            "camera_target" => snap.camera_target = v.trim().to_string(),
            "camera_constraints" => snap.camera_constraints = v.trim().to_string(),
            "camera_local_base" => snap.camera_local_base = v.trim().to_string(),
            "sample_unit_pos" => snap.sample_unit_pos = v.trim().to_string(),
            "radar_pixels" => {
                snap.radar_pixels = v.trim().parse().unwrap_or(0);
            }
            "radar_capture_reference" => snap.radar_capture_reference = v.trim().to_string(),
            "present_ms" => {
                snap.present_ms = v.trim().parse().unwrap_or(0.0);
            }
            "present_collect_ms" => {
                snap.present_collect_ms = v.trim().parse().unwrap_or(0.0);
            }
            "present_terrain_ms" => {
                snap.present_terrain_ms = v.trim().parse().unwrap_or(0.0);
            }
            "present_forward_ms" => {
                snap.present_forward_ms = v.trim().parse().unwrap_or(0.0);
            }
            "match_over" => snap.match_over = matches!(v.trim(), "true" | "1" | "True"),
            "victory_label" => snap.victory_label = v.trim().to_string(),
            _ => {}
        }
    }
    Some(snap)
}

fn write_control(path: &Path, lines: &[&str]) -> std::io::Result<()> {
    let mut f = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)?;
    for line in lines {
        writeln!(f, "{line}")?;
    }
    f.flush()
}
