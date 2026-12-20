// Lifecycle: minimal orders-only (select/move/attack) and AI-activity smoke chains.

use super::*;

/// Minimal live-host order path for hq-x1j4u.9.3: select → move → attack → exit.
///
/// Advances only on `*_ok` residuals. Retries on fail. If no FOW-clear enemy is
/// available, falls back to `attack_move` (still a live attack-class order).
pub(super) fn smoke_drive_orders_only_chain(
    st: &mut SmokeRunState,
    result: &mut ExecutableSmokeResult,
    snap: &StatusSnap,
    control_path: &Path,
) {
    if snap.last_gameplay_cmd.starts_with("select_ok") {
        st.saw_select_ok = true;
    }
    if snap.last_gameplay_cmd.starts_with("move_ok") {
        st.saw_move_ok = true;
    }
    if snap.last_gameplay_cmd.starts_with("attack_ok")
        || snap.last_gameplay_cmd.starts_with("attack_move_ok")
        || snap.last_gameplay_cmd.starts_with("force_attack_ok")
    {
        st.saw_attack_ok = true;
    }
    // Keep a breadcrumb of the latest host residual for failure reports.
    if !snap.last_gameplay_cmd.is_empty() {
        result.detail = format!(
            "orders_step={} last_cmd={} mobiles={} selected={} select={} move={} attack={}",
            st.gameplay_step,
            snap.last_gameplay_cmd,
            snap.local_mobile_units,
            snap.selected_count,
            st.saw_select_ok,
            st.saw_move_ok,
            st.saw_attack_ok
        );
    }
    if st.saw_select_ok && st.saw_move_ok && st.saw_attack_ok {
        result.gameplay_cmd_ok = true;
        result.detail.push_str(" orders_select_move_attack;");
        let _ = write_control(&control_path, &["exit"]);
        st.commanded_at = Some(Instant::now());
        st.phase = 3;
        return;
    }

    let retry_due = st
        .commanded_at
        .map(|t| t.elapsed() > Duration::from_secs(6))
        .unwrap_or(true);

    // 0: wait until presentation publishes a local mobile, then select.
    if !st.saw_select_ok {
        if st.gameplay_step == 0 {
            if snap.local_mobile_units == 0 && snap.selected_count == 0 {
                // Stay on step 0 until a unit exists (map admission can lag).
                if retry_due {
                    st.commanded_at = Some(Instant::now());
                }
                return;
            }
            let _ = write_control(&control_path, &["select_local_unit"]);
            st.gameplay_step = 1;
            st.commanded_at = Some(Instant::now());
            return;
        }
        // step >= 1: wait for select_ok; retry select on fail/timeout.
        if snap.last_gameplay_cmd.starts_with("select_fail") || retry_due {
            let _ = write_control(&control_path, &["select_local_unit"]);
            st.commanded_at = Some(Instant::now());
            st.gameplay_step = st.gameplay_step.saturating_add(1).min(20);
        }
        return;
    }

    // Selected: issue move and wait for move_ok.
    if !st.saw_move_ok {
        if st.gameplay_step < 30 {
            let _ = write_control(&control_path, &["move_selected|x=100|y=0|z=100"]);
            st.gameplay_step = 30;
            st.commanded_at = Some(Instant::now());
            return;
        }
        if snap.last_gameplay_cmd.starts_with("move_fail") || retry_due {
            // Reselect then move — selection can be cleared by host ticks.
            let _ = write_control(
                &control_path,
                &["select_local_unit", "move_selected|x=120|y=0|z=120"],
            );
            st.commanded_at = Some(Instant::now());
            st.gameplay_step = st.gameplay_step.saturating_add(1).min(39);
        }
        return;
    }

    // Moved: issue attack (enemy if possible, else attack-move).
    if !st.saw_attack_ok {
        if st.gameplay_step < 40 {
            let _ = write_control(&control_path, &["attack_nearest_enemy|auto_target=1"]);
            st.gameplay_step = 40;
            st.commanded_at = Some(Instant::now());
            return;
        }
        if snap.last_gameplay_cmd.starts_with("attack_fail_no_enemy") {
            let _ = write_control(
                &control_path,
                &["attack_move|x=200|y=0|z=200"],
            );
            st.commanded_at = Some(Instant::now());
            st.gameplay_step = 41;
            return;
        }
        if snap.last_gameplay_cmd.starts_with("attack_fail") || retry_due {
            let _ = write_control(
                &control_path,
                &[
                    "select_local_unit",
                    "attack_nearest_enemy|auto_target=1",
                    "attack_move|x=220|y=0|z=220",
                ],
            );
            st.commanded_at = Some(Instant::now());
            st.gameplay_step = st.gameplay_step.saturating_add(1).min(50);
        }
    }
}


pub(super) fn smoke_drive_ai_activity_chain(
    st: &mut SmokeRunState,
    result: &mut ExecutableSmokeResult,
    snap: &StatusSnap,
    control_path: &Path,
) {
    if snap.last_gameplay_cmd.starts_with("select_ok") {
        st.saw_select_ok = true;
    }
    if snap.last_gameplay_cmd.starts_with("move_ok") {
        st.saw_move_ok = true;
    }
    if snap.last_gameplay_cmd.starts_with("ai_activity_ok") {
        let act = snap
            .last_gameplay_cmd
            .split(':')
            .find_map(|part| part.strip_prefix("act=")?.parse::<u64>().ok())
            .unwrap_or(0);
        let structs = snap
            .last_gameplay_cmd
            .split(':')
            .find_map(|part| part.strip_prefix("struct=")?.parse::<u64>().ok())
            .unwrap_or(0);
        let units = snap
            .last_gameplay_cmd
            .split(':')
            .find_map(|part| part.strip_prefix("units=")?.parse::<u64>().ok())
            .unwrap_or(0);
        let ai = snap
            .last_gameplay_cmd
            .split(':')
            .find_map(|part| part.strip_prefix("ai=")?.parse::<u64>().ok())
            .unwrap_or(0);
        // AI present and either activity counter moved, multi-structure base, or units/queue.
        if ai >= 1 && (act >= 1 || structs >= 2 || units >= 1) {
            st.saw_ai_activity_ok = true;
        }
        result.detail = format!(
            "ai_probe act={act} struct={structs} units={units} ai={ai} select={} move={}",
            st.saw_select_ok, st.saw_move_ok
        );
    }

    if st.saw_select_ok && st.saw_move_ok && st.saw_ai_activity_ok {
        result.gameplay_cmd_ok = true;
        result.detail.push_str(" ai_activity_pass;");
        let _ = write_control(&control_path, &["exit"]);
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
            let _ = write_control(&control_path, &["select_local_unit"]);
            st.gameplay_step = 1;
            st.commanded_at = Some(Instant::now());
        }
        return;
    }

    if !st.saw_move_ok {
        if st.gameplay_step < 10 {
            let _ = write_control(&control_path, &["move_selected|x=100|y=0|z=100"]);
            st.gameplay_step = 10;
            st.commanded_at = Some(Instant::now());
            return;
        }
        if snap.last_gameplay_cmd.starts_with("move_fail") || retry_due {
            let _ = write_control(
                &control_path,
                &["select_local_unit", "move_selected|x=120|y=0|z=120"],
            );
            st.commanded_at = Some(Instant::now());
        }
        return;
    }

    // Player has ordered; poll AI activity.
    if st.gameplay_step < 20 {
        let _ = write_control(&control_path, &["report_ai_activity"]);
        st.gameplay_step = 20;
        st.commanded_at = Some(Instant::now());
        return;
    }
    if retry_due {
        let _ = write_control(&control_path, &["report_ai_activity"]);
        st.commanded_at = Some(Instant::now());
        st.gameplay_step = st.gameplay_step.saturating_add(1).min(40);
    }
}
