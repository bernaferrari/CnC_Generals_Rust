// Lifecycle: windowed present-frame sit-through and screenshot validation chain.

use super::*;

/// P0 hq-x1j4u.9.6: windowed Lone Eagle present sit-through with a selected unit,
/// non-zero stable render items, and a saved screenshot under the worktree.
pub(super) fn smoke_drive_present_frame_chain(
    st: &mut SmokeRunState,
    result: &mut ExecutableSmokeResult,
    snap: &StatusSnap,
    control_path: &Path,
) {
    if snap.last_gameplay_cmd.starts_with("select_ok") {
        st.saw_select_ok = true;
    }
    if snap.selected_count > 0 {
        st.saw_select_ok = true;
    }
    if snap.render_item_count > 0 {
        st.max_render_item_count = st.max_render_item_count.max(snap.render_item_count);
        st.render_items_nonzero_polls = st.render_items_nonzero_polls.saturating_add(1);
    }
    if snap.window_visible {
        st.saw_window_visible = true;
        result.window_visible = true;
    }
    if snap.presentation_frame_ok {
        st.saw_presentation_frame_ok = true;
        result.presentation_frame_ok = true;
    }
    if snap.live_frame_ok {
        st.saw_live_frame_ok = true;
        result.live_frame_ok = true;
    }

    result.detail = format!(
        "present_step={} select={} selected={} window_visible={} render_items={} terrain={} models={} ui={} selection={} stable_polls={} sit_secs={} last_cmd={}",
        st.gameplay_step,
        st.saw_select_ok,
        snap.selected_count,
        st.saw_window_visible,
        st.max_render_item_count,
        st.max_terrain_chunks,
        st.max_render_models,
        st.max_render_ui,
        st.max_render_selection,
        st.render_items_nonzero_polls,
        st.present_frame_ingame_since
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0),
        snap.last_gameplay_cmd
    );

    let retry_due = st
        .commanded_at
        .map(|t| t.elapsed() > Duration::from_secs(6))
        .unwrap_or(true);

    // Select a local unit once InGame.
    if !st.saw_select_ok || snap.selected_count == 0 {
        if st.gameplay_step == 0 || snap.last_gameplay_cmd.starts_with("select_fail") || retry_due {
            let _ = write_control(control_path, &["select_local_unit"]);
            st.gameplay_step = 1;
            st.commanded_at = Some(Instant::now());
        }
        return;
    }

    if st.present_frame_ingame_since.is_none() {
        let _ = write_control(control_path, &["view_command_center"]);
        st.present_frame_ingame_since = Some(Instant::now());
        st.gameplay_step = 10;
        st.commanded_at = Some(Instant::now());
    }

    let sit = st
        .present_frame_ingame_since
        .map(|t| t.elapsed())
        .unwrap_or_default();
    // Peak per-category draws (weak render_item_count alone is not enough).
    st.max_terrain_chunks = st.max_terrain_chunks.max(snap.render_terrain_chunks);
    st.max_render_models = st.max_render_models.max(snap.render_models);
    st.max_render_ui = st.max_render_ui.max(snap.render_ui);
    st.max_render_selection = st.max_render_selection.max(snap.render_selection);
    st.max_radar_pixels = st.max_radar_pixels.max(snap.radar_pixels);
    if snap.present_ms > 0.0 {
        st.sum_present_ms += f64::from(snap.present_ms);
        st.sum_collect_ms += f64::from(snap.present_collect_ms);
        st.sum_terrain_ms += f64::from(snap.present_terrain_ms);
        st.sum_forward_ms += f64::from(snap.present_forward_ms);
        st.present_timing_samples = st.present_timing_samples.saturating_add(1);
    }

    // Only actual model pass submissions establish that the world has models.
    // Alive objects and generic render-item counts also include invisible objects
    // and non-model items, respectively.
    let categories_ok = st.max_terrain_chunks > 0
        && st.max_render_models >= 3
        && st.max_render_ui > 0
        && st.max_render_selection > 0
        && st.max_radar_pixels > 0
        && snap.selected_count > 0;
    let stable = st.render_items_nonzero_polls >= 3 && st.max_render_item_count > 0;

    // Sit through at least 60s with selection held; keep focusing camera on CC.
    if sit < Duration::from_secs(60) {
        if retry_due {
            if snap.selected_count == 0 {
                let _ = write_control(
                    control_path,
                    &["view_command_center", "select_local_unit"],
                );
            } else if sit.as_secs() % 15 == 0 {
                let _ = write_control(control_path, &["view_command_center"]);
            }
            st.commanded_at = Some(Instant::now());
        }
        return;
    }

    if (!stable || !categories_ok) && sit < Duration::from_secs(120) {
        if retry_due {
            let _ = write_control(
                control_path,
                &["view_command_center", "select_local_unit"],
            );
            st.commanded_at = Some(Instant::now());
        }
        return;
    }
    // Capture even a failed scene: the actual window image is essential evidence
    // when counters are nonzero but the world is black.

    // Request a capture, then copy frame.png into the worktree artifacts dir.
    if st.gameplay_step < 20 {
        // Discard the previously published frame before requesting this capture.
        // A sticky live_frame_ok only proves that some earlier capture succeeded,
        // not that frame.png contains the current in-game scene.
        if let Some(parent) = control_path.parent() {
            let _ = fs::remove_file(parent.join("frame.png"));
        }
        let _ = write_control(control_path, &["request_capture"]);
        st.gameplay_step = 20;
        st.commanded_at = Some(Instant::now());
        return;
    }
    if st.gameplay_step == 20 {
        let ready = (snap.last_gameplay_cmd.starts_with("request_capture_ok")
            && (snap.live_frame_ok || st.saw_live_frame_ok))
            || st.commanded_at.map(|t| t.elapsed() > Duration::from_secs(20)).unwrap_or(false);
        if !ready {
            return;
        }
        let frame_src = control_path
            .parent()
            .map(|p| p.join("frame.png"))
            .unwrap_or_else(|| PathBuf::from("frame.png"));
        // Worktree-relative artifacts/ (gitignored), unless this run overrides it.
        let dest = st.screenshot_path.clone()
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../artifacts/present_frame_lone_eagle.png")
            });
        if let Some(parent) = dest.parent() {
            let _ = fs::create_dir_all(parent);
        }
        // Wait briefly for the PNG to appear after the capture request.
        let mut copied = false;
        for _ in 0..50 {
            if frame_src.is_file()
                && !is_procedural_runtime_fallback_png(&frame_src)
                && fs::copy(&frame_src, &dest).is_ok()
            {
                copied = true;
                break;
            }
            let _ = write_control(control_path, &["request_capture"]);
            thread::sleep(Duration::from_millis(200));
        }
        st.present_screenshot_path = if copied {
            dest.canonicalize()
                .unwrap_or_else(|_| dest.clone())
                .to_string_lossy()
                .into_owned()
        } else {
            format!("capture_missing:{}", frame_src.display())
        };
        let screenshot = Path::new(&st.present_screenshot_path);
        let radar_image_ok = copied
            && png_minimap_on_screen_has_terrain(screenshot, &snap.radar_capture_reference);
        let terrain_image_ok = copied && png_terrain_view_has_retail_tile_variance(screenshot);
        let image_ok = copied
            && !is_procedural_runtime_fallback_png(screenshot)
            && png_lower_half_has_texture_variance(screenshot)
            && radar_image_ok
            && terrain_image_ok
            && (snap.live_frame_ok || st.saw_live_frame_ok);
        if !image_ok || !stable || !categories_ok || !st.saw_window_visible {
            result.detail = format!(
                "present_frame_fail; image or scene categories short; screenshot={} terrain={} models={} ui={} selection={} radar_pixels={} radar_image_ok={} terrain_image_ok={} radar_probe_count={} radar_reference={} alive={} fow_filtered={} frustum_culled={} model_missing={} fow=[{}] camera_pos={} camera_target={} camera_constraints={} camera_local_base={} sample_unit_pos={}",
                st.present_screenshot_path,
                st.max_terrain_chunks,
                st.max_render_models,
                st.max_render_ui,
                st.max_render_selection,
                st.max_radar_pixels,
                radar_image_ok,
                terrain_image_ok,
                snap.radar_capture_reference.split(';').count().saturating_sub(1),
                snap.radar_capture_reference,
                snap.render_alive_objects,
                snap.render_fow_filtered,
                snap.render_frustum_culled,
                snap.render_model_missing,
                snap.fow_summary,
                snap.camera_pos,
                snap.camera_target,
                snap.camera_constraints,
                snap.camera_local_base,
                snap.sample_unit_pos
            );
            // Keep failing closed: do not latch present_frame_ok on sky-only frames.
            let _ = write_control(control_path, &["exit"]);
            st.commanded_at = Some(Instant::now());
            st.phase = 3;
            return;
        }
        result.present_capture_ok = true;
        result.gameplay_cmd_ok = true;
        result.render_items_stable_ok = true;
        result.max_render_item_count = st.max_render_item_count;
        let n = st.present_timing_samples.max(1) as f64;
        let avg_present = st.sum_present_ms / n;
        let avg_collect = st.sum_collect_ms / n;
        let avg_terrain = st.sum_terrain_ms / n;
        let avg_forward = st.sum_forward_ms / n;
        result.detail = format!(
            "present_frame_pass; window_visible={} terrain={} models={} ui={} selection={} radar_pixels={} items={} screenshot={} present_ms={:.3} collect_ms={:.3} terrain_ms={:.3} forward_ms={:.3} present_samples={} alive={} fow_filtered={} frustum_culled={} model_missing={} fow=[{}] camera_pos={} camera_target={} camera_constraints={} camera_local_base={} sample_unit_pos={}",
            st.saw_window_visible,
            st.max_terrain_chunks,
            st.max_render_models,
            st.max_render_ui,
            st.max_render_selection,
            st.max_radar_pixels,
            st.max_render_item_count,
            st.present_screenshot_path,
            avg_present,
            avg_collect,
            avg_terrain,
            avg_forward,
            st.present_timing_samples,
            snap.render_alive_objects,
            snap.render_fow_filtered,
            snap.render_frustum_culled,
            snap.render_model_missing,
            snap.fow_summary,
            snap.camera_pos,
            snap.camera_target,
            snap.camera_constraints,
            snap.camera_local_base,
            snap.sample_unit_pos
        );
        let _ = write_control(control_path, &["exit"]);
        st.commanded_at = Some(Instant::now());
        st.phase = 3;
    }
}
