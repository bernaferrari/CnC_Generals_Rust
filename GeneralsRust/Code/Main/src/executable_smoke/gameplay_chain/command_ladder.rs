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
struct CommandStep {
    prefix: &'static str,
    timeout_secs: u64,
    next: &'static str,
    command: SmokeCommand,
}

impl CommandStep {
    fn record(&self, st: &mut SmokeRunState, reply: &str) {
        if let Some(status) = reply.strip_prefix(self.prefix) {
            if status.starts_with("ok") {
                st.accepted.insert(self.command);
            }
            reply.clone_into(st.detail_mut(self.command));
        }
    }

    fn ready(&self, reply: &str, sent: Option<Instant>) -> bool {
        reply
            .strip_prefix(self.prefix)
            .is_some_and(|status| status.starts_with("ok") || status.starts_with("fail"))
            || sent.is_some_and(|time| time.elapsed() > Duration::from_secs(self.timeout_secs))
    }
}

fn command_step(index: u8) -> Option<CommandStep> {
    let (prefix, timeout_secs, next, command) = match index {
        8 => (
            "stop_",
            4,
            "sell|auto_target=1",
            SmokeCommand::Stop,
        ),
        9 => (
            "sell_",
            5,
            "guard|x=120|y=0|z=120|auto_target=1",
            SmokeCommand::Sell,
        ),
        10 => (
            "guard_",
            5,
            "attack_move|x=150|y=0|z=150|auto_target=1",
            SmokeCommand::Guard,
        ),
        11 => (
            "attack_move_",
            5,
            "scatter|auto_target=1",
            SmokeCommand::AttackMove,
        ),
        12 => (
            "scatter_",
            5,
            "patrol",
            SmokeCommand::Scatter,
        ),
        13 => (
            "patrol_",
            4,
            "deploy",
            SmokeCommand::Patrol,
        ),
        14 => (
            "deploy_",
            4,
            "cheer",
            SmokeCommand::Deploy,
        ),
        15 => (
            "cheer_",
            4,
            "formation|spawn_buddy=1",
            SmokeCommand::Cheer,
        ),
        16 => (
            "formation_",
            5,
            "capture",
            SmokeCommand::Formation,
        ),
        17 => (
            "capture_",
            4,
            "return_supplies|auto_target=1",
            SmokeCommand::Capture,
        ),
        18 => (
            "return_supplies_",
            4,
            "evacuate",
            SmokeCommand::ReturnSupplies,
        ),
        19 => (
            "evacuate_",
            4,
            "repair",
            SmokeCommand::Evacuate,
        ),
        20 => (
            "repair_",
            4,
            "return_to_base",
            SmokeCommand::Repair,
        ),
        21 => (
            "return_to_base_",
            4,
            "attitude_aggressive",
            SmokeCommand::ReturnToBase,
        ),
        22 => (
            "attitude_",
            4,
            "rally|x=90|y=0|z=90|auto_target=1",
            SmokeCommand::Attitude,
        ),
        23 => (
            "rally_",
            4,
            "switch_weapons",
            SmokeCommand::Rally,
        ),
        24 => (
            "switch_weapons_",
            4,
            "view_cc",
            SmokeCommand::SwitchWeapons,
        ),
        25 => (
            "view_cc_",
            4,
            "clear_mines",
            SmokeCommand::ViewCc,
        ),
        26 => (
            "clear_mines_",
            4,
            "place_beacon|x=60|y=0|z=60",
            SmokeCommand::ClearMines,
        ),
        27 => (
            "beacon_",
            4,
            "hack_internet",
            SmokeCommand::Beacon,
        ),
        28 => (
            "hack_",
            4,
            "cleanup_area",
            SmokeCommand::Hack,
        ),
        29 => (
            "cleanup_",
            4,
            "combat_drop|x=75|y=0|z=75",
            SmokeCommand::Cleanup,
        ),
        30 => (
            "combat_drop_",
            4,
            "toggle_overcharge|auto_target=1",
            SmokeCommand::CombatDrop,
        ),
        31 => (
            "overcharge_",
            4,
            "special_power",
            SmokeCommand::Overcharge,
        ),
        32 => (
            "special_power_",
            4,
            "remove_beacon",
            SmokeCommand::SpecialPower,
        ),
        33 => (
            "remove_beacon_",
            4,
            "demo_suicide",
            SmokeCommand::RemoveBeacon,
        ),
        35 => (
            "view_radar_",
            4,
            "force_attack|x=110|y=0|z=110",
            SmokeCommand::ViewRadar,
        ),
        37 => (
            "force_attack_object_",
            4,
            "select_all",
            SmokeCommand::ForceAttackObject,
        ),
        43 => (
            "box_select_",
            4,
            "select_similar",
            SmokeCommand::BoxSelect,
        ),
        44 => (
            "select_similar_",
            4,
            "select_on_screen",
            SmokeCommand::SelectSimilar,
        ),
        45 => (
            "select_on_screen_",
            4,
            "select_structures",
            SmokeCommand::SelectOnScreen,
        ),
        46 => (
            "select_structures_",
            4,
            "select_aircraft",
            SmokeCommand::SelectStructures,
        ),
        47 => (
            "select_aircraft_",
            4,
            "select_idle_harvesters",
            SmokeCommand::SelectAircraft,
        ),
        48 => (
            "select_idle_",
            4,
            "camera_reset",
            SmokeCommand::SelectIdle,
        ),
        49 => (
            "camera_reset_",
            4,
            "camera_zoom|z=1.25",
            SmokeCommand::CameraReset,
        ),
        50 => (
            "camera_zoom_",
            4,
            "toggle_pause",
            SmokeCommand::CameraZoom,
        ),
        53 => (
            "cancel_production_",
            4,
            "request_capture",
            SmokeCommand::CancelProduction,
        ),
        54 => (
            "request_capture_",
            4,
            "auto_attack|on=1",
            SmokeCommand::RequestCapture,
        ),
        55 => (
            "auto_attack_",
            4,
            "attack_nearest_enemy",
            SmokeCommand::AutoAttack,
        ),
        _ => return None,
    };
    Some(CommandStep {
        prefix,
        timeout_secs,
        next,
        command,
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
    if let Some(step) = command_step(index) {
        if step.ready(&snap.last_gameplay_cmd, sent) {
            step.record(st, &snap.last_gameplay_cmd);
            if let Err(error) = write_control(control_path, &[step.next]) {
                log::warn!("Smoke command {} could not be sent: {error}", step.next);
                return;
            }
            st.gameplay_step += 1;
            st.commanded_at = Some(Instant::now());
        }
        return;
    }
    match index {
        0..=4 => drive_unit_production(st, snap, control_path, launch),
        5..=7 => drive_upgrade_and_save(st, snap, control_path, launch),
        34..=58 => drive_special_orders(st, snap, control_path),
        59.. => finish_gameplay_chain(st, result, snap, control_path, launch),
        _ => debug_assert!(false, "missing command step {index}"),
    }
}

fn drive_unit_production(
    st: &mut SmokeRunState,
    snap: &StatusSnap,
    control_path: &Path,
    launch: ExecutableSmokeLaunch,
) {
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
                st.accepted.insert(SmokeCommand::Construct);
                st.construction_target.get_or_insert(status.id);
            }
        }
        if snap.last_gameplay_cmd.starts_with("construct_") {
            st.detail_mut(SmokeCommand::Construct).clone_from(&snap.last_gameplay_cmd);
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
                *st.detail_mut(SmokeCommand::Train) = "train_skipped_barracks_not_ready".into();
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
            st.accepted.insert(SmokeCommand::Train);
        }
        if snap.last_gameplay_cmd.starts_with("train_") {
            st.detail_mut(SmokeCommand::Train).clone_from(&snap.last_gameplay_cmd);
        }
        // Barracks not ready yet — retry train, do not advance.
        if !st.accepted.contains(SmokeCommand::Train)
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
    }
}

fn drive_upgrade_and_save(
    st: &mut SmokeRunState,
    snap: &StatusSnap,
    control_path: &Path,
    launch: ExecutableSmokeLaunch,
) {
    if st.gameplay_step == 5
        && (snap.last_gameplay_cmd.starts_with("upgrade_ok")
            || snap.last_gameplay_cmd.starts_with("upgrade_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(6))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("upgrade_ok") {
            st.accepted.insert(SmokeCommand::Upgrade);
        }
        if snap.last_gameplay_cmd.starts_with("upgrade_") {
            st.detail_mut(SmokeCommand::Upgrade).clone_from(&snap.last_gameplay_cmd);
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
            st.accepted.insert(SmokeCommand::Save);
        }
        if snap.last_gameplay_cmd.starts_with("save_") {
            st.detail_mut(SmokeCommand::Save).clone_from(&snap.last_gameplay_cmd);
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
            st.accepted.insert(SmokeCommand::Load);
        }
        if snap.last_gameplay_cmd.starts_with("load_") {
            st.detail_mut(SmokeCommand::Load).clone_from(&snap.last_gameplay_cmd);
        }
        if launch == ExecutableSmokeLaunch::Windowed && !st.accepted.contains(SmokeCommand::Load) && st.accepted.contains(SmokeCommand::Save) {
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
    }
}

fn drive_special_orders(
    st: &mut SmokeRunState,
    snap: &StatusSnap,
    control_path: &Path,
) {
    if st.gameplay_step == 34
        && (snap.last_gameplay_cmd.starts_with("demo_suicide_ok")
            || snap.last_gameplay_cmd.starts_with("demo_fail")
            || st
                .commanded_at
                .map(|t| t.elapsed() > Duration::from_secs(4))
                .unwrap_or(false))
    {
        if snap.last_gameplay_cmd.starts_with("demo_suicide_ok") {
            st.accepted.insert(SmokeCommand::Demo);
        }
        if snap.last_gameplay_cmd.starts_with("demo_") {
            st.detail_mut(SmokeCommand::Demo).clone_from(&snap.last_gameplay_cmd);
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
            st.accepted.insert(SmokeCommand::ForceAttack);
        }
        if snap.last_gameplay_cmd.starts_with("force_attack_")
            && !snap.last_gameplay_cmd.starts_with("force_attack_object")
        {
            st.detail_mut(SmokeCommand::ForceAttack).clone_from(&snap.last_gameplay_cmd);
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
            st.accepted.insert(SmokeCommand::SelectAll);
        }
        if snap.last_gameplay_cmd.starts_with("select_all_")
            && !snap.last_gameplay_cmd.starts_with("select_all_combat")
        {
            st.detail_mut(SmokeCommand::SelectAll).clone_from(&snap.last_gameplay_cmd);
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
            st.detail_mut(SmokeCommand::ControlGroup).clone_from(&snap.last_gameplay_cmd);
        }
        if snap.last_gameplay_cmd.starts_with("control_group_") {
            st.detail_mut(SmokeCommand::ControlGroup).clone_from(&snap.last_gameplay_cmd);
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
            st.accepted.insert(SmokeCommand::ControlGroup);
        }
        if snap.last_gameplay_cmd.starts_with("control_group_") {
            st.detail_mut(SmokeCommand::ControlGroup).push(';');
            st.detail_mut(SmokeCommand::ControlGroup).push_str(&snap.last_gameplay_cmd);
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
            st.detail_mut(SmokeCommand::Waypoint).clone_from(&snap.last_gameplay_cmd);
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
            st.accepted.insert(SmokeCommand::Waypoint);
        }
        if snap.last_gameplay_cmd.starts_with("waypoint_") {
            *st.detail_mut(SmokeCommand::Waypoint) = format!("{};{}", st.detail(SmokeCommand::Waypoint), snap.last_gameplay_cmd);
        }
        send_smoke_control(
            control_path,
            &["box_select|min_x=-8000|max_x=8000|min_z=-8000|max_z=8000"],
        );
        st.gameplay_step = 43;
        st.commanded_at = Some(Instant::now());
    } else if st.gameplay_step == 51 {
        if snap.last_gameplay_cmd.starts_with("pause_ok") {
            st.detail_mut(SmokeCommand::Pause).clone_from(&snap.last_gameplay_cmd);
            st.accepted.insert(SmokeCommand::Pause);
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
                st.detail_mut(SmokeCommand::Pause).clone_from(&snap.last_gameplay_cmd);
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
            *st.detail_mut(SmokeCommand::Pause) = format!("{};{}", st.detail(SmokeCommand::Pause), snap.last_gameplay_cmd);
            st.accepted.insert(SmokeCommand::Pause);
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
            st.accepted.insert(SmokeCommand::Options);
        }
        if snap.last_gameplay_cmd.starts_with("options_") {
            st.detail_mut(SmokeCommand::Options).clone_from(&snap.last_gameplay_cmd);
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
            st.accepted.insert(SmokeCommand::Diplomacy);
        }
        if snap.last_gameplay_cmd.starts_with("diplomacy_") {
            st.detail_mut(SmokeCommand::Diplomacy).clone_from(&snap.last_gameplay_cmd);
        }
        st.gameplay_step = 59;
        st.commanded_at = Some(Instant::now());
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
        if let Some(step) = command_step(index) {
            step.record(st, &snap.last_gameplay_cmd);
        }
    }
    if snap.last_gameplay_cmd.starts_with("move_ok") {
        st.saw_move_ok = true;
    }
    if snap.last_gameplay_cmd.starts_with("construct_") {
        st.detail_mut(SmokeCommand::Construct).clone_from(&snap.last_gameplay_cmd);
    }
    if snap.last_gameplay_cmd.starts_with("train_ok") {
        st.accepted.insert(SmokeCommand::Train);
        st.detail_mut(SmokeCommand::Train).clone_from(&snap.last_gameplay_cmd);
    } else if snap.last_gameplay_cmd.starts_with("train_") {
        st.detail_mut(SmokeCommand::Train).clone_from(&snap.last_gameplay_cmd);
    }
    if snap.last_gameplay_cmd.starts_with("save_ok") {
        st.accepted.insert(SmokeCommand::Save);
        st.detail_mut(SmokeCommand::Save).clone_from(&snap.last_gameplay_cmd);
    } else if snap.last_gameplay_cmd.starts_with("save_") {
        st.detail_mut(SmokeCommand::Save).clone_from(&snap.last_gameplay_cmd);
    }
    if snap.last_gameplay_cmd.starts_with("load_ok") {
        st.accepted.insert(SmokeCommand::Load);
        st.detail_mut(SmokeCommand::Load).clone_from(&snap.last_gameplay_cmd);
    } else if snap.last_gameplay_cmd.starts_with("load_") {
        st.detail_mut(SmokeCommand::Load).clone_from(&snap.last_gameplay_cmd);
    }
    if snap.last_gameplay_cmd.starts_with("upgrade_ok") {
        st.accepted.insert(SmokeCommand::Upgrade);
        st.detail_mut(SmokeCommand::Upgrade).clone_from(&snap.last_gameplay_cmd);
    } else if snap.last_gameplay_cmd.starts_with("upgrade_") {
        st.detail_mut(SmokeCommand::Upgrade).clone_from(&snap.last_gameplay_cmd);
    }
    if snap.last_gameplay_cmd.starts_with("demo_suicide_ok") {
        st.accepted.insert(SmokeCommand::Demo);
        st.detail_mut(SmokeCommand::Demo).clone_from(&snap.last_gameplay_cmd);
    } else if snap.last_gameplay_cmd.starts_with("demo_") {
        st.detail_mut(SmokeCommand::Demo).clone_from(&snap.last_gameplay_cmd);
    }
    if snap.last_gameplay_cmd.starts_with("force_attack_ok") {
        st.accepted.insert(SmokeCommand::ForceAttack);
        st.detail_mut(SmokeCommand::ForceAttack).clone_from(&snap.last_gameplay_cmd);
    } else if snap.last_gameplay_cmd.starts_with("force_attack_")
        && !snap.last_gameplay_cmd.starts_with("force_attack_object")
    {
        st.detail_mut(SmokeCommand::ForceAttack).clone_from(&snap.last_gameplay_cmd);
    }
    if snap.last_gameplay_cmd.starts_with("select_all_ok") {
        st.accepted.insert(SmokeCommand::SelectAll);
        st.detail_mut(SmokeCommand::SelectAll).clone_from(&snap.last_gameplay_cmd);
    } else if snap.last_gameplay_cmd.starts_with("select_all_")
        && !snap.last_gameplay_cmd.starts_with("select_all_combat")
    {
        st.detail_mut(SmokeCommand::SelectAll).clone_from(&snap.last_gameplay_cmd);
    }
    if snap.last_gameplay_cmd.starts_with("control_group_") {
        if snap.last_gameplay_cmd.starts_with("control_group_recall_ok") {
            st.accepted.insert(SmokeCommand::ControlGroup);
        }
        st.detail_mut(SmokeCommand::ControlGroup).push(';');
        st.detail_mut(SmokeCommand::ControlGroup).push_str(&snap.last_gameplay_cmd);
    }
    record_attack_success(&mut st.saw_attack_ok, &snap.last_gameplay_cmd);
    if snap.last_gameplay_cmd.starts_with("select_ok") {
        st.saw_select_ok = true;
    }
    // A completed scaffold can arrive during the independent late checks.
    if !st.accepted.contains(SmokeCommand::Train)
        && st.accepted.contains(SmokeCommand::Construct)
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
    let combat = st.saw_attack_ok || st.accepted.contains(SmokeCommand::AttackMove);
    result.gameplay_cmd_ok = (st.saw_select_ok && st.saw_move_ok && (combat || st.accepted.contains(SmokeCommand::Construct)))
        || (st.accepted.contains(SmokeCommand::Construct) && (combat || st.saw_combat_damage));
    result.accepted = st.accepted;
    result.physical_build_and_produce = st.saw_physical_build_and_produce;
    result.combat_damage_ok = st.saw_combat_damage;
    result.physical_gather_resources = st.saw_physical_gather_resources;
    result.physical_save_load_continue = st.saw_physical_save_load_continue;
    result.presentation_frame_ok = st.saw_presentation_frame_ok;
    result.presentation_live_fallback_ok = st.saw_presentation_live_fallback_ok;
    result.max_shared_presentation_objects = st.max_shared_presentation_objects;
    result.shell_wnd_ok = st.saw_shell_wnd_ok;
    result.max_render_item_count = st.max_render_item_count;
    result.max_render_alive_objects = st.max_render_alive_objects;
    // Stable = at least 3 InGame polls with items (not a one-frame flash).
    result.render_items_stable_ok = st.render_items_nonzero_polls >= 3 && st.max_render_item_count > 0;
    result.live_frame_ok = st.saw_live_frame_ok;
    result.window_visible = st.saw_window_visible;
    result.wnd_widget_tree_nav = st.saw_wnd_widget_tree_nav;
    result.interactive_gameplay = st.saw_interactive_gameplay;
    result.skirmish_start_wnd_ok = st.saw_skirmish_start_wnd_ok || result.skirmish_start_wnd_ok;
    for (key, value) in [
        ("presentation", st.presentation_detail.as_str()),
        ("last_cmd", snap.last_gameplay_cmd.as_str()),
        ("construct", st.detail(SmokeCommand::Construct)),
        ("train", st.detail(SmokeCommand::Train)),
        ("save", st.detail(SmokeCommand::Save)),
        ("load", st.detail(SmokeCommand::Load)),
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
        && !st.accepted.contains(SmokeCommand::Train)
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
