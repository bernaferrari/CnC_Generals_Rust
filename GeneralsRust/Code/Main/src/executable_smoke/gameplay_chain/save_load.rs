// Lifecycle: save/load round-trip smoke chain and world-snapshot comparison.

use super::*;

/// Parse `key=value` fragments from a `world_snap_ok:...` residual.
fn world_snap_field<'a>(cmd: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    cmd.split(':').find_map(|part| part.strip_prefix(&prefix))
}

fn world_snaps_match(pre: &str, post: &str) -> Result<(), String> {
    if !pre.starts_with("world_snap_ok:") || !post.starts_with("world_snap_ok:") {
        return Err(format!("bad snap residuals pre={pre} post={post}"));
    }
    let units: u64 = world_snap_field(pre, "units")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if units == 0 {
        return Err("unit count is 0 (empty world — not a retail skirmish restore)".into());
    }
    for key in ["map", "p0", "units", "id", "owner"] {
        let a = world_snap_field(pre, key).unwrap_or("");
        let b = world_snap_field(post, key).unwrap_or("");
        if a != b {
            return Err(format!("{key} mismatch pre={a} post={b}"));
        }
    }
    for key in ["hp", "x", "y", "z"] {
        let a: f32 = world_snap_field(pre, key)
            .and_then(|s| s.parse().ok())
            .unwrap_or(f32::NAN);
        let b: f32 = world_snap_field(post, key)
            .and_then(|s| s.parse().ok())
            .unwrap_or(f32::NAN);
        if !a.is_finite() || !b.is_finite() || (a - b).abs() > 0.05 {
            return Err(format!("{key} mismatch pre={a} post={b}"));
        }
    }
    let fa = world_snap_field(pre, "frame").unwrap_or("");
    let fb = world_snap_field(post, "frame").unwrap_or("");
    if fa != fb {
        return Err(format!("frame mismatch pre={fa} post={fb}"));
    }
    Ok(())
}

/// Retail Lone Eagle save → load into staged fresh GameLogic,
/// assert map/resources/units, then prove orders still accept.
pub(super) fn smoke_drive_save_load_chain(
    st: &mut SmokeRunState,
    result: &mut ExecutableSmokeResult,
    snap: &StatusSnap,
    control_path: &Path,
) {
    if snap.last_gameplay_cmd.starts_with("select_ok") {
        st.saw_select_ok = true;
    }
    if snap.last_gameplay_cmd.starts_with("move_ok") {
        if st.gameplay_step >= 80 {
            st.saw_post_load_move_ok = true;
        } else {
            st.saw_move_ok = true;
        }
    }
    if snap.last_gameplay_cmd.starts_with("save_ok") {
        st.accepted.insert(SmokeCommand::Save);
    }
    if snap.last_gameplay_cmd.starts_with("load_ok") {
        st.accepted.insert(SmokeCommand::Load);
    }
    if snap.last_gameplay_cmd.starts_with("world_snap_ok:") {
        if st.pre_world_snap.is_empty() && st.gameplay_step < 50 {
            st.pre_world_snap = snap.last_gameplay_cmd.clone();
        } else if !st.pre_world_snap.is_empty()
            && st.accepted.contains(SmokeCommand::Load)
            && st.gameplay_step >= 60
            && !st.saw_world_restore_ok
        {
            match world_snaps_match(&st.pre_world_snap, &snap.last_gameplay_cmd) {
                Ok(()) => st.saw_world_restore_ok = true,
                Err(err) => {
                    result.detail = format!(
                        "world_restore_fail:{err}; pre={}; post={}",
                        st.pre_world_snap, snap.last_gameplay_cmd
                    );
                }
            }
        }
    }

    let breadcrumb = format!(
        "save_load_step={} last_cmd={} select={} move={} save={} load={} restore={} post_move={}",
        st.gameplay_step,
        snap.last_gameplay_cmd,
        st.saw_select_ok,
        st.saw_move_ok,
        st.accepted.contains(SmokeCommand::Save),
        st.accepted.contains(SmokeCommand::Load),
        st.saw_world_restore_ok,
        st.saw_post_load_move_ok
    );
    if !result.detail.starts_with("world_restore_fail:") {
        result.detail = breadcrumb;
    }

    // Save/load errors can show modal dialogs. A reported failure is terminal
    // for this round-trip, not an invitation to repeat the same operation.
    if (st.gameplay_step == 40 && snap.last_gameplay_cmd.starts_with("save_fail"))
        || (st.gameplay_step == 50 && snap.last_gameplay_cmd.starts_with("load_fail"))
    {
        result.status = "save_load_command_failed".into();
        result.detail = format!("save_load command failed: {}", snap.last_gameplay_cmd);
        return;
    }

    if st.saw_select_ok
        && st.saw_move_ok
        && st.accepted.contains(SmokeCommand::Save)
        && st.accepted.contains(SmokeCommand::Load)
        && st.saw_world_restore_ok
        && st.saw_post_load_move_ok
    {
        result.gameplay_cmd_ok = true;
        result.accepted.insert(SmokeCommand::Save);
        result.accepted.insert(SmokeCommand::Load);
        result.detail.push_str(" save_load_pass;");
        let _ = write_control(control_path, &["exit"]);
        st.commanded_at = Some(Instant::now());
        st.phase = 3;
        return;
    }

    let retry_due = st
        .commanded_at
        .map(|t| t.elapsed() > Duration::from_secs(8))
        .unwrap_or(true);

    if !st.saw_select_ok {
        if snap.local_mobile_units == 0 && st.gameplay_step == 0 && !retry_due {
            return;
        }
        if st.gameplay_step == 0 || snap.last_gameplay_cmd.starts_with("select_fail") || retry_due {
            let _ = write_control(control_path, &["select_local_unit"]);
            st.gameplay_step = 1;
            st.commanded_at = Some(Instant::now());
        }
        return;
    }

    if !st.saw_move_ok {
        if st.gameplay_step < 10 {
            let _ = write_control(control_path, &["move_selected|x=100|y=0|z=100"]);
            st.gameplay_step = 10;
            st.commanded_at = Some(Instant::now());
            return;
        }
        if snap.last_gameplay_cmd.starts_with("move_fail") || retry_due {
            let _ = write_control(
                control_path,
                &["select_local_unit", "move_selected|x=120|y=0|z=120"],
            );
            st.commanded_at = Some(Instant::now());
        }
        return;
    }

    // Advance N logic ticks after the order before freezing the world.
    const SAVE_LOAD_TICK_WAIT: u32 = 45;
    if st.gameplay_step < 20 {
        st.save_load_tick_anchor = Some(snap.frame);
        st.gameplay_step = 20;
        st.commanded_at = Some(Instant::now());
        return;
    }
    if st.gameplay_step == 20 {
        let anchor = st.save_load_tick_anchor.unwrap_or(snap.frame);
        let advanced = snap.frame.saturating_sub(anchor);
        let waited = st
            .commanded_at
            .map(|t| t.elapsed() >= Duration::from_secs(3))
            .unwrap_or(false);
        if advanced < SAVE_LOAD_TICK_WAIT && !waited {
            return;
        }
        // Pause so pre-snap / save / load / post-snap share one logic frame.
        let _ = write_control(control_path, &["pause"]);
        st.gameplay_step = 25;
        st.commanded_at = Some(Instant::now());
        return;
    }
    if st.gameplay_step == 25 {
        if snap.last_gameplay_cmd.starts_with("pause_ok") || retry_due {
            st.gameplay_step = 30;
            st.commanded_at = Some(Instant::now());
        } else if retry_due {
            let _ = write_control(control_path, &["pause"]);
            st.commanded_at = Some(Instant::now());
        }
        return;
    }

    if st.pre_world_snap.is_empty() {
        if st.gameplay_step < 30 {
            st.gameplay_step = 30;
        }
        if st.gameplay_step == 30 || retry_due {
            let _ = write_control(control_path, &["report_world_snapshot"]);
            st.gameplay_step = 31;
            st.commanded_at = Some(Instant::now());
        }
        return;
    }

    if !st.accepted.contains(SmokeCommand::Save) {
        if st.gameplay_step < 40 {
            let _ = write_control(control_path, &["quicksave"]);
            st.gameplay_step = 40;
            st.commanded_at = Some(Instant::now());
            return;
        }
        // Do not reissue an unacknowledged save: it may already have opened a
        // modal error dialog. The overall wall budget bounds a missing reply.
        return;
    }

    if !st.accepted.contains(SmokeCommand::Load) {
        if st.gameplay_step < 50 {
            let _ = write_control(control_path, &["quickload"]);
            st.gameplay_step = 50;
            st.commanded_at = Some(Instant::now());
            return;
        }
        // Like save, load may have side effects even if status is delayed.
        return;
    }

    if !st.saw_world_restore_ok {
        if st.gameplay_step < 60 {
            let _ = write_control(control_path, &["report_world_snapshot"]);
            st.gameplay_step = 60;
            st.commanded_at = Some(Instant::now());
            return;
        }
        if retry_due {
            let _ = write_control(control_path, &["report_world_snapshot"]);
            st.commanded_at = Some(Instant::now());
            st.gameplay_step = st.gameplay_step.saturating_add(1).min(69);
        }
        return;
    }

    // Resume then prove orders still accept on the restored world.
    if st.gameplay_step < 75 {
        let _ = write_control(control_path, &["pause"]); // toggle → resume if still paused
        st.gameplay_step = 75;
        st.commanded_at = Some(Instant::now());
        return;
    }
    if st.gameplay_step == 75 {
        if snap.last_gameplay_cmd.starts_with("pause_ok") || retry_due {
            st.gameplay_step = 80;
            st.commanded_at = Some(Instant::now());
        }
        return;
    }

    if !st.saw_post_load_move_ok {
        if st.gameplay_step == 80 {
            let _ = write_control(
                control_path,
                &["select_local_unit", "move_selected|x=140|y=0|z=140"],
            );
            st.gameplay_step = 81;
            st.commanded_at = Some(Instant::now());
            return;
        }
        if snap.last_gameplay_cmd.starts_with("move_fail")
            || snap.last_gameplay_cmd.starts_with("select_fail")
            || retry_due
        {
            let _ = write_control(
                control_path,
                &["select_local_unit", "move_selected|x=150|y=0|z=150"],
            );
            st.commanded_at = Some(Instant::now());
            st.gameplay_step = st.gameplay_step.saturating_add(1).min(89);
        }
    }
}
