// Lifecycle: main InGame command ladder (steps 0..=58) and finalization (step >= 59).

use super::*;

fn send_smoke_control(path: &Path, lines: &[&str]) {
    if let Err(error) = write_control(path, lines) {
        log::warn!("Could not write smoke control file {}: {error}", path.display());
    }
}

fn train_ranger_at_scaffold(control: &Path, id: u32) {
    let request = format!("train_unit|template=AmericaInfantryRanger|construction_id={id}");
    send_smoke_control(control, &[&request]);
}

/// Straight-line steps wait for a reply to the previous command, then submit
/// the next one. Multi-part replies, pauses and dialog transitions stay in the driver.
struct CommandStep<'a> {
    prefix: &'static str,
    timeout_secs: u64,
    next: &'static str,
    succeeded: &'a mut bool,
    detail: &'a mut String,
}

impl CommandStep<'_> {
    fn record(&mut self, reply: &str) {
        if let Some(status) = reply.strip_prefix(self.prefix) {
            *self.succeeded |= status.starts_with("ok");
            self.detail.clear();
            self.detail.push_str(reply);
        }
    }

    fn ready(&self, reply: &str, sent: Option<Instant>) -> bool {
        reply
            .strip_prefix(self.prefix)
            .is_some_and(|status| status.starts_with("ok") || status.starts_with("fail"))
            || sent.is_some_and(|time| time.elapsed() > Duration::from_secs(self.timeout_secs))
    }
}

fn command_step(st: &mut SmokeRunState, index: u8) -> Option<CommandStep<'_>> {
    let (prefix, timeout_secs, next, succeeded, detail) = match index {
        8 => (
            "stop_",
            4,
            "sell|auto_target=1",
            &mut st.saw_stop_ok,
            &mut st.stop_detail,
        ),
        9 => (
            "sell_",
            5,
            "guard|x=120|y=0|z=120|auto_target=1",
            &mut st.saw_sell_ok,
            &mut st.sell_detail,
        ),
        10 => (
            "guard_",
            5,
            "attack_move|x=150|y=0|z=150|auto_target=1",
            &mut st.saw_guard_ok,
            &mut st.guard_detail,
        ),
        11 => (
            "attack_move_",
            5,
            "scatter|auto_target=1",
            &mut st.saw_attack_move_ok,
            &mut st.attack_move_detail,
        ),
        12 => (
            "scatter_",
            5,
            "patrol",
            &mut st.saw_scatter_ok,
            &mut st.scatter_detail,
        ),
        13 => (
            "patrol_",
            4,
            "deploy",
            &mut st.saw_patrol_ok,
            &mut st.patrol_detail,
        ),
        14 => (
            "deploy_",
            4,
            "cheer",
            &mut st.saw_deploy_ok,
            &mut st.deploy_detail,
        ),
        15 => (
            "cheer_",
            4,
            "formation|spawn_buddy=1",
            &mut st.saw_cheer_ok,
            &mut st.cheer_detail,
        ),
        16 => (
            "formation_",
            5,
            "capture",
            &mut st.saw_formation_ok,
            &mut st.formation_detail,
        ),
        17 => (
            "capture_",
            4,
            "return_supplies|auto_target=1",
            &mut st.saw_capture_ok,
            &mut st.capture_detail,
        ),
        18 => (
            "return_supplies_",
            4,
            "evacuate",
            &mut st.saw_return_supplies_ok,
            &mut st.return_supplies_detail,
        ),
        19 => (
            "evacuate_",
            4,
            "repair",
            &mut st.saw_evacuate_ok,
            &mut st.evacuate_detail,
        ),
        20 => (
            "repair_",
            4,
            "return_to_base",
            &mut st.saw_repair_ok,
            &mut st.repair_detail,
        ),
        21 => (
            "return_to_base_",
            4,
            "attitude_aggressive",
            &mut st.saw_return_to_base_ok,
            &mut st.return_to_base_detail,
        ),
        22 => (
            "attitude_",
            4,
            "rally|x=90|y=0|z=90|auto_target=1",
            &mut st.saw_attitude_ok,
            &mut st.attitude_detail,
        ),
        23 => (
            "rally_",
            4,
            "switch_weapons",
            &mut st.saw_rally_ok,
            &mut st.rally_detail,
        ),
        24 => (
            "switch_weapons_",
            4,
            "view_cc",
            &mut st.saw_switch_weapons_ok,
            &mut st.switch_weapons_detail,
        ),
        25 => (
            "view_cc_",
            4,
            "clear_mines",
            &mut st.saw_view_cc_ok,
            &mut st.view_cc_detail,
        ),
        26 => (
            "clear_mines_",
            4,
            "place_beacon|x=60|y=0|z=60",
            &mut st.saw_clear_mines_ok,
            &mut st.clear_mines_detail,
        ),
        27 => (
            "beacon_",
            4,
            "hack_internet",
            &mut st.saw_beacon_ok,
            &mut st.beacon_detail,
        ),
        28 => (
            "hack_",
            4,
            "cleanup_area",
            &mut st.saw_hack_ok,
            &mut st.hack_detail,
        ),
        29 => (
            "cleanup_",
            4,
            "combat_drop|x=75|y=0|z=75",
            &mut st.saw_cleanup_ok,
            &mut st.cleanup_detail,
        ),
        30 => (
            "combat_drop_",
            4,
            "toggle_overcharge|auto_target=1",
            &mut st.saw_combat_drop_ok,
            &mut st.combat_drop_detail,
        ),
        31 => (
            "overcharge_",
            4,
            "special_power",
            &mut st.saw_overcharge_ok,
            &mut st.overcharge_detail,
        ),
        32 => (
            "special_power_",
            4,
            "remove_beacon",
            &mut st.saw_special_power_ok,
            &mut st.special_power_detail,
        ),
        33 => (
            "remove_beacon_",
            4,
            "demo_suicide",
            &mut st.saw_remove_beacon_ok,
            &mut st.remove_beacon_detail,
        ),
        35 => (
            "view_radar_",
            4,
            "force_attack|x=110|y=0|z=110",
            &mut st.saw_view_radar_ok,
            &mut st.view_radar_detail,
        ),
        37 => (
            "force_attack_object_",
            4,
            "select_all",
            &mut st.saw_force_attack_object_ok,
            &mut st.force_attack_object_detail,
        ),
        43 => (
            "box_select_",
            4,
            "select_similar",
            &mut st.saw_box_select_ok,
            &mut st.box_select_detail,
        ),
        44 => (
            "select_similar_",
            4,
            "select_on_screen",
            &mut st.saw_select_similar_ok,
            &mut st.select_similar_detail,
        ),
        45 => (
            "select_on_screen_",
            4,
            "select_structures",
            &mut st.saw_select_on_screen_ok,
            &mut st.select_on_screen_detail,
        ),
        46 => (
            "select_structures_",
            4,
            "select_aircraft",
            &mut st.saw_select_structures_ok,
            &mut st.select_structures_detail,
        ),
        47 => (
            "select_aircraft_",
            4,
            "select_idle_harvesters",
            &mut st.saw_select_aircraft_ok,
            &mut st.select_aircraft_detail,
        ),
        48 => (
            "select_idle_",
            4,
            "camera_reset",
            &mut st.saw_select_idle_ok,
            &mut st.select_idle_detail,
        ),
        49 => (
            "camera_reset_",
            4,
            "camera_zoom|z=1.25",
            &mut st.saw_camera_reset_ok,
            &mut st.camera_reset_detail,
        ),
        50 => (
            "camera_zoom_",
            4,
            "toggle_pause",
            &mut st.saw_camera_zoom_ok,
            &mut st.camera_zoom_detail,
        ),
        53 => (
            "cancel_production_",
            4,
            "request_capture",
            &mut st.saw_cancel_production_ok,
            &mut st.cancel_production_detail,
        ),
        54 => (
            "request_capture_",
            4,
            "auto_attack|on=1",
            &mut st.saw_request_capture_ok,
            &mut st.request_capture_detail,
        ),
        55 => (
            "auto_attack_",
            4,
            "attack_nearest_enemy",
            &mut st.saw_auto_attack_ok,
            &mut st.auto_attack_detail,
        ),
        _ => return None,
    };
    Some(CommandStep {
        prefix,
        timeout_secs,
        next,
        succeeded,
        detail,
    })
}

/// Phase 2: InGame host command chain (select + move, then exit).
/// Not WND widget clicks — still not playable_claim.
///
/// Steps 0..=7 drive select/move/construct/train/upgrade/save/load,
/// steps 8..=58 walk the retail command ladder (stop/sell/guard/...), and
/// step >= 59 latches every residual into the result, formats detail, and
/// sends the exit command (windowed keeps retrying the RMB inject for the
/// fifth retail claim flag first).
pub(super) fn smoke_drive_gameplay_chain(
    st: &mut SmokeRunState,
    result: &mut ExecutableSmokeResult,
    snap: &StatusSnap,
    control_path: &Path,
    launch: ExecutableSmokeLaunch,
) {
    // P0 orders gate: select → move → attack, then exit (no construct ladder).
    if st.orders_goal {
        smoke_drive_orders_only_chain(st, result, snap, control_path);
        return;
    }
    // P0 AI gate: select → move, then require AI activity residual.
    if st.ai_activity_goal {
        smoke_drive_ai_activity_chain(st, result, snap, control_path);
        return;
    }
    // P0 save/load gate: orders → N ticks → save → load → restore assert → post-load order.
    if st.save_load_goal {
        smoke_drive_save_load_chain(st, result, snap, control_path);
        return;
    }
    // P0 present-frame gate: select, sit ≥60s with stable render items, screenshot.
    if st.present_frame_goal {
        smoke_drive_present_frame_chain(st, result, snap, control_path);
        return;
    }
    let index = st.gameplay_step;
    let sent = st.commanded_at;
    if let Some(mut step) = command_step(st, index) {
        if step.ready(&snap.last_gameplay_cmd, sent) {
            step.record(&snap.last_gameplay_cmd);
            if let Err(error) = write_control(control_path, &[step.next]) {
                log::warn!("Smoke command {} could not be sent: {error}", step.next);
                return;
            }
            st.gameplay_step += 1;
            st.commanded_at = Some(Instant::now());
        }
        return;
    }
    if st.gameplay_step == 0 {
        send_smoke_control(control_path, &["select_local_unit"]);
        st.gameplay_step = 1;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 1
        && (snap.last_gameplay_cmd.starts_with("select_ok")
            || snap.last_gameplay_cmd.starts_with("select_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(6))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("select_ok") {
            st.saw_select_ok = true;
        }
        send_smoke_control(control_path, &["move_selected|x=100|y=0|z=100"]);
        st.gameplay_step = 2;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 2
        && (snap.last_gameplay_cmd.starts_with("move_ok")
            || snap.last_gameplay_cmd.starts_with("move_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(6))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("move_ok") {
            st.saw_move_ok = true;
        }
        // Windowed navigation can leave the initial order settling.
        let can_construct = launch != ExecutableSmokeLaunch::Windowed
            || st
                .commanded_at
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        if can_construct {
            send_smoke_control(
                control_path,
                &["construct|template=AmericaBarracks|auto_target=1"],
            );
            let now = Instant::now();
            st.gameplay_step = 3;
            st.construct_wait_started = Some(now);
            st.commanded_at = Some(now);
        }
    } else if st.gameplay_step == 3
        && (snap.last_gameplay_cmd.starts_with("construct_ok")
            || snap.last_gameplay_cmd.starts_with("construct_fail")
            || snap.last_gameplay_cmd.starts_with("construct_")
            || st
                .commanded_at
                .map(|t| {
                    t.elapsed()
                        > if launch == ExecutableSmokeLaunch::Windowed {
                            Duration::from_secs(45)
                        } else {
                            Duration::from_secs(5)
                        }
                })
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("construct_ok") {
            if let Some(status) = snap.construction {
                st.saw_construct_ok = true;
                st.construction_target.get_or_insert(status.id);
            }
        }
        if snap.last_gameplay_cmd.starts_with("construct_") {
            st.construct_detail = snap.last_gameplay_cmd.clone();
        }
        if launch == ExecutableSmokeLaunch::Windowed
            && snap.last_gameplay_cmd.starts_with("construct_fail_no_building")
            && st
                .construct_wait_started
                .is_none_or(|started| started.elapsed() <= Duration::from_secs(90))
            && st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(3))
                .unwrap_or(false)
        {
            send_smoke_control(
                control_path,
                &["construct|template=AmericaBarracks|auto_target=1"],
            );
            st.commanded_at = Some(Instant::now());
        }
        // Wait for a published scaffold and its completion before training.
        let elapsed = st
            .construct_wait_started
            .get_or_insert_with(Instant::now)
            .elapsed();
        match construction_wait(
            st.construction_target,
            snap.construction,
            elapsed,
            construction_timeout(
                std::env::var("EXECUTABLE_SMOKE_CONSTRUCTION_TIMEOUT_SECS")
                    .ok()
                    .as_deref(),
            ),
        ) {
            ConstructionWait::Pending => {}
            ConstructionWait::Ready(id) => {
                train_ranger_at_scaffold(control_path, id);
                st.train_sent = true;
                st.train_retry_started = Some(Instant::now());
                st.gameplay_step = 4;
                st.commanded_at = Some(Instant::now());
            }
            ConstructionWait::TimedOut => {
                st.train_detail = "train_skipped_barracks_not_ready".into();
                st.gameplay_step = 4;
                st.commanded_at = Some(Instant::now());
            }
        }
    } else if st.gameplay_step == 4
        && (snap.last_gameplay_cmd.starts_with("train_ok")
            || snap.last_gameplay_cmd.starts_with("train_fail")
            || snap.last_gameplay_cmd.starts_with("train_")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(8))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("train_ok") {
            st.saw_train_ok = true;
        }
        if snap.last_gameplay_cmd.starts_with("train_") {
            st.train_detail = snap.last_gameplay_cmd.clone();
        }
        // Barracks not ready yet — retry train, do not advance.
        if !st.saw_train_ok
            && snap.last_gameplay_cmd.starts_with("train_fail_no_ready_barracks")
            && st
                .train_retry_started
                .map(|t| t.elapsed() < Duration::from_secs(75))
                .unwrap_or(false)
        {
            if st
                .commanded_at
                .map(|t| t.elapsed() >= Duration::from_secs(4))
                .unwrap_or(false)
            {
                if let Some(id) = st.construction_target {
                    train_ranger_at_scaffold(control_path, id);
                }
                st.commanded_at = Some(Instant::now());
            }
            // stay on step 4 — bounded by train_retry_started
        } else {
            // Host residual: train_ok queues production; wait until a second
            // local mobile exits so later formation/select residuals are honest.
            // Fail-closed timeout still advances so the chain cannot hang forever.
            let train_mobile_ready = snap.local_mobile_units >= 2;
            let train_wait_expired = st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(20))
                .unwrap_or(false);
            if !train_mobile_ready && !train_wait_expired {
                // keep polling; do not advance yet
            } else if !st.saw_early_combat_cmd {
                // Issue combat early while InGame so match_damage
                // counters have time to accumulate before late options steps.
                send_smoke_control(control_path, &["attack_nearest_enemy|auto_target=1"]);
                st.saw_early_combat_cmd = true;
                st.commanded_at = Some(Instant::now());
            } else if st
                .commanded_at
                .map(|t| t.elapsed() < Duration::from_secs(12))
                .unwrap_or(false)
            {
                // Longer window for attack residual + damage
                // counters (2s/6s were flaky under load; still fail-closed).
                // Re-issue attack mid-window so FOW/retarget lag
                // still has a chance to apply host_damage_log totals.
                if snap.last_gameplay_cmd.starts_with("attack_ok") {
                    st.saw_attack_ok = true;
                }
                if snap.match_damage_applied > 0.0 || snap.match_kills > 0 {
                    st.saw_combat_damage = true;
                }
                let elapsed = st.commanded_at.map(|t| t.elapsed()).unwrap_or_default();
                if !st.saw_combat_damage
                    && elapsed >= Duration::from_secs(4)
                    && elapsed < Duration::from_secs(5)
                {
                    send_smoke_control(control_path, &["attack_nearest_enemy|auto_target=1"]);
                }
            } else if launch == ExecutableSmokeLaunch::Windowed {
                send_smoke_control(
                    control_path,
                    &["upgrade|name=UpgradeAmericaRangerCaptureBuilding|auto_target=1"],
                );
                st.gameplay_step = 5;
                st.commanded_at = Some(Instant::now());
            } else {
                send_smoke_control(
                    control_path,
                    &[
                        "upgrade|name=UpgradeAmericaRangerCaptureBuilding|grant_supplies=1|alias_fallback=1|auto_target=1",
                    ],
                );
                st.gameplay_step = 5;
                st.commanded_at = Some(Instant::now());
            }
        }
    } else if st.gameplay_step == 5
        && (snap.last_gameplay_cmd.starts_with("upgrade_ok")
            || snap.last_gameplay_cmd.starts_with("upgrade_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(6))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("upgrade_ok") {
            st.saw_upgrade_ok = true;
        }
        if snap.last_gameplay_cmd.starts_with("upgrade_") {
            st.upgrade_detail = snap.last_gameplay_cmd.clone();
        }
        // Step 8: windowed drives Pause → PopupSaveLoad.wnd (or quit-menu
        // SaveLoad gadget) so save_cmd_ok / load_cmd_ok come from the WND
        // path. Headless keeps host quicksave. Do not fake a pass if the
        // layout is missing (`save_fail_wnd_missing`).
        if launch == ExecutableSmokeLaunch::Windowed {
            send_smoke_control(
                control_path,
                &["pause_save|slot=wnd_pause|via=PopupSaveLoad.wnd"],
            );
        } else {
            send_smoke_control(control_path, &["quicksave"]);
        }
        st.gameplay_step = 6;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 6
        && launch == ExecutableSmokeLaunch::Windowed
        && snap.last_gameplay_cmd.starts_with("save_wait_wnd_quit")
        && st
            .save_retry_started
            .map(|start| start.elapsed() < Duration::from_secs(30))
            .unwrap_or(true)
    {
        st.save_retry_started.get_or_insert_with(Instant::now);
        if st
            .commanded_at
            .map(|sent| sent.elapsed() >= Duration::from_secs(1))
            .unwrap_or(true)
        {
            send_smoke_control(control_path, &["pause_save|slot=wnd_pause|via=PopupSaveLoad.wnd"]);
            st.commanded_at = Some(Instant::now());
        }
    } else if st.gameplay_step == 6
        && (snap.last_gameplay_cmd.starts_with("save_ok")
            || snap.last_gameplay_cmd.starts_with("save_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(5))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("save_ok") {
            st.saw_save_ok = true;
        }
        if snap.last_gameplay_cmd.starts_with("save_") {
            st.save_detail = snap.last_gameplay_cmd.clone();
        }
        // Round-trip: windowed Pause/PopupSaveLoad load; headless quickload.
        if launch == ExecutableSmokeLaunch::Windowed {
            send_smoke_control(
                control_path,
                &["pause_load|slot=wnd_pause|via=PopupSaveLoad.wnd"],
            );
        } else {
            send_smoke_control(control_path, &["quickload"]);
        }
        st.gameplay_step = 7;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 7
        && (snap.last_gameplay_cmd.starts_with("load_ok")
            || snap.last_gameplay_cmd.starts_with("load_fail")
            || snap.last_gameplay_cmd.starts_with("load_wait_wnd_quit")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(20))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("load_ok") {
            st.saw_load_ok = true;
        }
        if snap.last_gameplay_cmd.starts_with("load_") {
            st.load_detail = snap.last_gameplay_cmd.clone();
        }
        if launch == ExecutableSmokeLaunch::Windowed && !st.saw_load_ok && st.saw_save_ok {
            if st.load_retry_started.is_none() {
                st.load_retry_started = Some(Instant::now());
            }
            let retry_budget = st
                .load_retry_started
                .map(|t| t.elapsed() < Duration::from_secs(18))
                .unwrap_or(false);
            if retry_budget
                && (snap.last_gameplay_cmd.starts_with("load_fail")
                    || snap.last_gameplay_cmd.starts_with("load_wait_wnd_quit"))
                && st
                    .commanded_at
                    .map(|t| t.elapsed() >= Duration::from_secs(2))
                    .unwrap_or(false)
            {
                send_smoke_control(
                    control_path,
                    &["pause_load|slot=wnd_pause|via=PopupSaveLoad.wnd"],
                );
                st.commanded_at = Some(Instant::now());
            } else if !retry_budget {
                send_smoke_control(control_path, &["stop_all"]);
                st.gameplay_step = 8;
                st.commanded_at = Some(Instant::now());
            }
            // stay on step 7 until load_ok or retry budget
        } else {
            send_smoke_control(control_path, &["stop_all"]);
            st.gameplay_step = 8;
            st.commanded_at = Some(Instant::now());
        }
    } else if st.gameplay_step == 34
        && (snap.last_gameplay_cmd.starts_with("demo_suicide_ok")
            || snap.last_gameplay_cmd.starts_with("demo_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(4))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("demo_suicide_ok") {
            st.saw_demo_ok = true;
        }
        if snap.last_gameplay_cmd.starts_with("demo_") {
            st.demo_detail = snap.last_gameplay_cmd.clone();
        }
        send_smoke_control(control_path, &["view_radar"]);
        st.gameplay_step = 35;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 36
        && (snap.last_gameplay_cmd.starts_with("force_attack_ok")
            || snap.last_gameplay_cmd.starts_with("force_attack_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(4))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("force_attack_ok") {
            st.saw_force_attack_ok = true;
        }
        if snap.last_gameplay_cmd.starts_with("force_attack_")
            && !snap.last_gameplay_cmd.starts_with("force_attack_object")
        {
            st.force_attack_detail = snap.last_gameplay_cmd.clone();
        }
        send_smoke_control(control_path, &["force_attack_object"]);
        st.gameplay_step = 37;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 38
        && (snap.last_gameplay_cmd.starts_with("select_all_ok")
            || snap.last_gameplay_cmd.starts_with("select_all_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(8))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("select_all_ok") {
            st.saw_select_all_ok = true;
        }
        if snap.last_gameplay_cmd.starts_with("select_all_")
            && !snap.last_gameplay_cmd.starts_with("select_all_combat")
        {
            st.select_all_detail = snap.last_gameplay_cmd.clone();
        }
        send_smoke_control(control_path, &["assign_control_group|group=1"]);
        st.gameplay_step = 39;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 39
        && (snap.last_gameplay_cmd.starts_with("control_group_assign_ok")
            || snap.last_gameplay_cmd.starts_with("control_group_assign_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(4))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("control_group_assign_ok") {
            // partial — need recall too
            st.control_group_detail = snap.last_gameplay_cmd.clone();
        }
        if snap.last_gameplay_cmd.starts_with("control_group_") {
            st.control_group_detail = snap.last_gameplay_cmd.clone();
        }
        send_smoke_control(control_path, &["recall_control_group|group=1"]);
        st.gameplay_step = 40;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 40
        && (snap.last_gameplay_cmd.starts_with("control_group_recall_ok")
            || snap.last_gameplay_cmd.starts_with("control_group_recall_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(4))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("control_group_recall_ok") {
            st.saw_control_group_ok = true;
        }
        if snap.last_gameplay_cmd.starts_with("control_group_") {
            st.control_group_detail.push(';');
            st.control_group_detail.push_str(&snap.last_gameplay_cmd);
        }
        send_smoke_control(control_path, &["waypoint_mode|on=1"]);
        st.gameplay_step = 41;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 41
        && (snap.last_gameplay_cmd.starts_with("waypoint_mode_ok")
            || snap.last_gameplay_cmd.starts_with("waypoint_mode_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(4))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("waypoint_mode_") {
            st.waypoint_detail = snap.last_gameplay_cmd.clone();
        }
        send_smoke_control(control_path, &["add_waypoint|x=130|y=0|z=130"]);
        st.gameplay_step = 42;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 42
        && (snap.last_gameplay_cmd.starts_with("waypoint_ok")
            || snap.last_gameplay_cmd.starts_with("waypoint_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(4))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("waypoint_ok") {
            st.saw_waypoint_ok = true;
        }
        if snap.last_gameplay_cmd.starts_with("waypoint_") {
            st.waypoint_detail = format!("{};{}", st.waypoint_detail, snap.last_gameplay_cmd);
        }
        send_smoke_control(
            control_path,
            &["box_select|min_x=-8000|max_x=8000|min_z=-8000|max_z=8000"],
        );
        st.gameplay_step = 43;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 51 {
        if snap.last_gameplay_cmd.starts_with("pause_ok") {
            st.pause_detail = snap.last_gameplay_cmd.clone();
            st.saw_pause_ok = true;
            send_smoke_control(control_path, &["toggle_pause"]);
            st.gameplay_step = 52;
            st.commanded_at = Some(Instant::now());
        } else if snap.last_gameplay_cmd.starts_with("pause_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(12))
                .unwrap_or(false)
        {
            if snap.last_gameplay_cmd.starts_with("pause_") {
                st.pause_detail = snap.last_gameplay_cmd.clone();
            }
            send_smoke_control(control_path, &["cancel_production"]);
            st.gameplay_step = 53;
            st.commanded_at = Some(Instant::now());
        } else if st
            .commanded_at
            .map(|t| t.elapsed() > Duration::from_millis(1500))
            .unwrap_or(false)
        {
            send_smoke_control(control_path, &["toggle_pause"]);
            st.commanded_at = Some(Instant::now());
        }
    } else if st.gameplay_step == 52 {
        if snap.last_gameplay_cmd.starts_with("pause_ok") {
            st.pause_detail = format!("{};{}", st.pause_detail, snap.last_gameplay_cmd);
            st.saw_pause_ok = true;
            send_smoke_control(control_path, &["cancel_production"]);
            st.gameplay_step = 53;
            st.commanded_at = Some(Instant::now());
        } else if snap.last_gameplay_cmd.starts_with("pause_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(12))
                .unwrap_or(false)
        {
            send_smoke_control(control_path, &["cancel_production"]);
            st.gameplay_step = 53;
            st.commanded_at = Some(Instant::now());
        } else if st
            .commanded_at
            .map(|t| t.elapsed() > Duration::from_millis(1500))
            .unwrap_or(false)
        {
            send_smoke_control(control_path, &["toggle_pause"]);
            st.commanded_at = Some(Instant::now());
        }
    } else if st.gameplay_step == 56
        && (snap.last_gameplay_cmd.starts_with("attack_ok")
            || snap.last_gameplay_cmd.starts_with("attack_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(6))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("attack_ok") {
            st.saw_attack_ok = true;
        }
        send_smoke_control(control_path, &["options_probe"]);
        st.gameplay_step = 57;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 57
        && (snap.last_gameplay_cmd.starts_with("options_probe_ok")
            || snap.last_gameplay_cmd.starts_with("options_ok")
            || snap.last_gameplay_cmd.starts_with("options_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(6))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("options_probe_ok")
            || snap.last_gameplay_cmd.starts_with("options_ok")
        {
            st.saw_options_ok = true;
        }
        if snap.last_gameplay_cmd.starts_with("options_") {
            st.options_detail = snap.last_gameplay_cmd.clone();
        }
        send_smoke_control(control_path, &["open_diplomacy"]);
        st.gameplay_step = 58;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 58
        && (snap.last_gameplay_cmd.starts_with("diplomacy_ok")
            || snap.last_gameplay_cmd.starts_with("diplomacy_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(4))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("diplomacy_ok") {
            st.saw_diplomacy_ok = true;
        }
        if snap.last_gameplay_cmd.starts_with("diplomacy_") {
            st.diplomacy_detail = snap.last_gameplay_cmd.clone();
        }
        st.gameplay_step = 59;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step >= 59 {
        finish_gameplay_chain(st, result, snap, control_path, launch);
    }
}

fn finish_gameplay_chain(
    st: &mut SmokeRunState,
    result: &mut ExecutableSmokeResult,
    snap: &StatusSnap,
    control_path: &Path,
    launch: ExecutableSmokeLaunch,
) {
    // Accept late replies for the same pre-selection commands as the
    // original driver. A missing reply must never erase an earlier success.
    for index in 8..=37 {
        if let Some(mut step) = command_step(st, index) {
            step.record(&snap.last_gameplay_cmd);
        }
    }
    if snap.last_gameplay_cmd.starts_with("move_ok") {
        st.saw_move_ok = true;
    }
    if snap.last_gameplay_cmd.starts_with("construct_") {
        st.construct_detail = snap.last_gameplay_cmd.clone();
    }
    if snap.last_gameplay_cmd.starts_with("train_ok") {
        st.saw_train_ok = true;
        st.train_detail = snap.last_gameplay_cmd.clone();
    } else if snap.last_gameplay_cmd.starts_with("train_") {
        st.train_detail = snap.last_gameplay_cmd.clone();
    }
    if snap.last_gameplay_cmd.starts_with("save_ok") {
        st.saw_save_ok = true;
        st.save_detail = snap.last_gameplay_cmd.clone();
    } else if snap.last_gameplay_cmd.starts_with("save_") {
        st.save_detail = snap.last_gameplay_cmd.clone();
    }
    if snap.last_gameplay_cmd.starts_with("load_ok") {
        st.saw_load_ok = true;
        st.load_detail = snap.last_gameplay_cmd.clone();
    } else if snap.last_gameplay_cmd.starts_with("load_") {
        st.load_detail = snap.last_gameplay_cmd.clone();
    }
    if snap.last_gameplay_cmd.starts_with("upgrade_ok") {
        st.saw_upgrade_ok = true;
        st.upgrade_detail = snap.last_gameplay_cmd.clone();
    } else if snap.last_gameplay_cmd.starts_with("upgrade_") {
        st.upgrade_detail = snap.last_gameplay_cmd.clone();
    }
    if snap.last_gameplay_cmd.starts_with("demo_suicide_ok") {
        st.saw_demo_ok = true;
        st.demo_detail = snap.last_gameplay_cmd.clone();
    } else if snap.last_gameplay_cmd.starts_with("demo_") {
        st.demo_detail = snap.last_gameplay_cmd.clone();
    }
    if snap.last_gameplay_cmd.starts_with("force_attack_ok") {
        st.saw_force_attack_ok = true;
        st.force_attack_detail = snap.last_gameplay_cmd.clone();
    } else if snap.last_gameplay_cmd.starts_with("force_attack_")
        && !snap.last_gameplay_cmd.starts_with("force_attack_object")
    {
        st.force_attack_detail = snap.last_gameplay_cmd.clone();
    }
    if snap.last_gameplay_cmd.starts_with("select_all_ok") {
        st.saw_select_all_ok = true;
        st.select_all_detail = snap.last_gameplay_cmd.clone();
    } else if snap.last_gameplay_cmd.starts_with("select_all_")
        && !snap.last_gameplay_cmd.starts_with("select_all_combat")
    {
        st.select_all_detail = snap.last_gameplay_cmd.clone();
    }
    if snap.last_gameplay_cmd.starts_with("control_group_") {
        st.saw_control_group_ok |= snap.last_gameplay_cmd.starts_with("control_group_recall_ok");
        st.control_group_detail.push(';');
        st.control_group_detail.push_str(&snap.last_gameplay_cmd);
    }
    record_attack_success(&mut st.saw_attack_ok, &snap.last_gameplay_cmd);
    if snap.last_gameplay_cmd.starts_with("select_ok") {
        st.saw_select_ok = true;
    }
    // A completed scaffold can arrive during the independent late checks.
    if !st.saw_train_ok
        && st.saw_construct_ok
        && let Some(id) = st
            .construction_target
            .filter(|id| snap.construction.is_some_and(|status| status.is_ready_for(*id)))
        && st
            .commanded_at
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(4))
        && st
            .train_retry_started
            .is_none_or(|t| t.elapsed() < Duration::from_secs(75))
    {
        train_ranger_at_scaffold(control_path, id);
        let now = Instant::now();
        st.train_sent = true;
        st.train_retry_started.get_or_insert(now);
        st.commanded_at = Some(now);
    }
    let combat = st.saw_attack_ok || st.saw_attack_move_ok;
    result.gameplay_cmd_ok = (st.saw_select_ok && st.saw_move_ok && (combat || st.saw_construct_ok))
        || (st.saw_construct_ok && (combat || st.saw_combat_damage));
    result.construct_cmd_ok = st.saw_construct_ok;
    result.train_cmd_ok = st.saw_train_ok;
    result.physical_build_and_produce = st.saw_physical_build_and_produce;
    result.save_cmd_ok = st.saw_save_ok;
    result.load_cmd_ok = st.saw_load_ok;
    result.stop_cmd_ok = st.saw_stop_ok;
    result.sell_cmd_ok = st.saw_sell_ok;
    result.upgrade_cmd_ok = st.saw_upgrade_ok;
    result.guard_cmd_ok = st.saw_guard_ok;
    result.attack_move_cmd_ok = st.saw_attack_move_ok;
    result.combat_damage_ok = st.saw_combat_damage;
    result.scatter_cmd_ok = st.saw_scatter_ok;
    result.patrol_cmd_ok = st.saw_patrol_ok;
    result.deploy_cmd_ok = st.saw_deploy_ok;
    result.cheer_cmd_ok = st.saw_cheer_ok;
    result.formation_cmd_ok = st.saw_formation_ok;
    result.capture_cmd_ok = st.saw_capture_ok;
    result.return_supplies_cmd_ok = st.saw_return_supplies_ok;
    result.physical_gather_resources = st.saw_physical_gather_resources;
    result.physical_save_load_continue = st.saw_physical_save_load_continue;
    result.evacuate_cmd_ok = st.saw_evacuate_ok;
    result.repair_cmd_ok = st.saw_repair_ok;
    result.return_to_base_cmd_ok = st.saw_return_to_base_ok;
    result.attitude_cmd_ok = st.saw_attitude_ok;
    result.rally_cmd_ok = st.saw_rally_ok;
    result.switch_weapons_cmd_ok = st.saw_switch_weapons_ok;
    result.view_cc_cmd_ok = st.saw_view_cc_ok;
    result.clear_mines_cmd_ok = st.saw_clear_mines_ok;
    result.beacon_cmd_ok = st.saw_beacon_ok;
    result.hack_cmd_ok = st.saw_hack_ok;
    result.cleanup_cmd_ok = st.saw_cleanup_ok;
    result.combat_drop_cmd_ok = st.saw_combat_drop_ok;
    result.overcharge_cmd_ok = st.saw_overcharge_ok;
    result.special_power_cmd_ok = st.saw_special_power_ok;
    result.remove_beacon_cmd_ok = st.saw_remove_beacon_ok;
    result.demo_cmd_ok = st.saw_demo_ok;
    result.view_radar_cmd_ok = st.saw_view_radar_ok;
    result.force_attack_cmd_ok = st.saw_force_attack_ok;
    result.force_attack_object_cmd_ok = st.saw_force_attack_object_ok;
    result.select_all_cmd_ok = st.saw_select_all_ok;
    result.control_group_cmd_ok = st.saw_control_group_ok;
    result.waypoint_cmd_ok = st.saw_waypoint_ok;
    result.box_select_cmd_ok = st.saw_box_select_ok;
    result.presentation_frame_ok = st.saw_presentation_frame_ok;
    result.presentation_live_fallback_ok = st.saw_presentation_live_fallback_ok;
    result.max_shared_presentation_objects = st.max_shared_presentation_objects;
    result.shell_wnd_ok = st.saw_shell_wnd_ok;
    result.max_render_item_count = st.max_render_item_count;
    result.max_render_alive_objects = st.max_render_alive_objects;
    // Stable = at least 3 InGame polls with items (not a one-frame flash).
    result.render_items_stable_ok = st.render_items_nonzero_polls >= 3 && st.max_render_item_count > 0;
    result.select_similar_cmd_ok = st.saw_select_similar_ok;
    result.select_on_screen_cmd_ok = st.saw_select_on_screen_ok;
    result.select_structures_cmd_ok = st.saw_select_structures_ok;
    result.select_aircraft_cmd_ok = st.saw_select_aircraft_ok;
    result.select_idle_cmd_ok = st.saw_select_idle_ok;
    result.camera_reset_cmd_ok = st.saw_camera_reset_ok;
    result.camera_zoom_cmd_ok = st.saw_camera_zoom_ok;
    result.pause_cmd_ok = st.saw_pause_ok;
    result.cancel_production_cmd_ok = st.saw_cancel_production_ok;
    result.diplomacy_cmd_ok = st.saw_diplomacy_ok;
    result.live_frame_ok = st.saw_live_frame_ok;
    result.window_visible = st.saw_window_visible;
    result.wnd_widget_tree_nav = st.saw_wnd_widget_tree_nav;
    result.interactive_gameplay = st.saw_interactive_gameplay;
    result.auto_attack_cmd_ok = st.saw_auto_attack_ok;
    result.options_cmd_ok = st.saw_options_ok;
    result.request_capture_cmd_ok = st.saw_request_capture_ok;
    result.skirmish_start_wnd_ok = st.saw_skirmish_start_wnd_ok || result.skirmish_start_wnd_ok;
    for (key, value) in [
        ("presentation", &st.presentation_detail),
        ("last_cmd", &snap.last_gameplay_cmd),
        ("construct", &st.construct_detail),
        ("train", &st.train_detail),
        ("save", &st.save_detail),
        ("load", &st.load_detail),
    ] {
        if key == "last_cmd" || !value.is_empty() {
            result.detail.push_str("; ");
            result.detail.push_str(key);
            result.detail.push('=');
            result.detail.push_str(value);
        }
    }

    let waiting_for_deferred_train = launch == ExecutableSmokeLaunch::Windowed
        && st.train_sent
        && !st.saw_train_ok
        && st
            .train_retry_started
            .is_some_and(|started| started.elapsed() < Duration::from_secs(10));
    if waiting_for_deferred_train {
        // Let the runtime consume the train request before replacing it.
        return;
    }
    if launch == ExecutableSmokeLaunch::Windowed
        && !st.saw_interactive_gameplay
        && result.reached_ingame
        && st.windowed_inject_step < 90
        && st
            .commanded_at
            .map(|t| t.elapsed() > Duration::from_secs(2))
            .unwrap_or(true)
    {
        if st.windowed_inject_step % 2 == 0 {
            send_smoke_control(control_path, &["select_local_unit"]);
        } else {
            send_smoke_control(control_path, &["winit_gameplay_order"]);
            result.detail.push_str(" windowed_late_winit_gameplay_order;");
        }
        st.windowed_inject_step = st.windowed_inject_step.saturating_add(1);
        st.commanded_at = Some(Instant::now());
    } else {
        send_smoke_control(control_path, &["exit"]);
        st.phase = 3;
    }
}
