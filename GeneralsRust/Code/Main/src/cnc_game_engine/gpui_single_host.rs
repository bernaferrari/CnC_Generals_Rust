//! GPUI owns the desktop window and event loop. The Mac compositor mounts
//! a dedicated Metal subview behind the UI. The portable compositor uses
//! the engine's offscreen target and GPUI's own native swapchain.

mod alert_history;
pub(super) mod build_plans;
mod factory_tools;
mod native_bar;
mod native_briefing;
mod native_commands;
mod native_dock;
mod native_economy;
mod native_promotions;
mod native_radar;
mod native_side;
mod portable;
pub(super) mod transport;
use super::gpui_menu_host::{GpuiMenuHost, MenuProjection};
use super::host_window::{GpuiNativeHostWindow, HostWindow};
use super::input::MouseInputOrigin;
use super::{CnCGameEngine, StartupLoadState};
use crate::command_line::CommandLineArgs;
use crate::gpui_menu::{MenuAction, MenuEvent, MenuEventDispatcher, MenuView};
use crate::presentation_frame::interpolation::{
    BudgetReport, FrameBudgetMonitor, FramePassTimings, PresentationInterpolator, TickScheduler,
};
use gpui_kit::base::actions::Cancel;
use gpui_kit::prelude::*;
use gpui_kit::{
    self as gpui, App, Bounds, Context, Entity, FocusHandle, MouseButton, ScrollDelta,
    SharedString, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, div, px, rgba,
    size,
};
use log::{error, info, warn};
#[cfg(target_os = "macos")]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{MouseButton as NativeButton, MouseScrollDelta};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

fn activation_event(window_id: winit::window::WindowId, active: bool) -> winit::event::Event<()> {
    winit::event::Event::WindowEvent {
        window_id,
        event: winit::event::WindowEvent::Focused(active),
    }
}

fn forward_activation(engine: &mut CnCGameEngine, active: bool) {
    // Use the same input, audio and movie focus path as the winit host.
    if let Err(error) = engine.process_platform_event(&activation_event(engine.window.id(), active)) {
        warn!("GPUI activation failed: {error}");
    }
}

// WND scales layouts at creation. Keep a per-window reference rectangle across
// live resizes so rounding hundreds of intermediate macOS sizes cannot drift.
// A script or animation moving a control establishes a new reference.
#[derive(Default)]
struct WindowLayoutScale {
    rects: std::collections::HashMap<usize, LayoutReference>,
}

struct LayoutReference {
    window: std::rc::Weak<std::cell::RefCell<game_client::gui::GameWindow>>,
    original: [i32; 4],
    extent: (i32, i32),
    last: [i32; 4],
}

fn scaled_bounds(rect: [i32; 4], from: (i32, i32), to: (i32, i32)) -> [i32; 4] {
    let x = |v: i32| (f64::from(v) * f64::from(to.0) / f64::from(from.0)).round() as i32;
    let y = |v: i32| (f64::from(v) * f64::from(to.1) / f64::from(from.1)).round() as i32;
    let [left, top, width, height] = rect;
    [x(left), y(top), x(left + width) - x(left), y(top + height) - y(top)]
}

impl LayoutReference {
    fn update(&mut self, before: [i32; 4], from: (i32, i32), to: (i32, i32)) {
        if self.last != before {
            self.original = before;
            self.extent = from;
        }
        self.last = scaled_bounds(self.original, self.extent, to);
    }
}

impl WindowLayoutScale {
    fn resize(&mut self, engine: &mut CnCGameEngine, to: (i32, i32)) {
        let owner = engine.game_client.window_manager_owner_ref();
        let from = owner.with_manager_ref(|manager| manager.screen_size());
        if from == to || from.0 <= 0 || from.1 <= 0 {
            return;
        }
        engine.restore_gpui_roster_layout();
        self.rects.retain(|_, entry| entry.window.strong_count() != 0);
        // Resize notifications (e.g. a list box updating its scrollbar) can
        // borrow the manager again. Snapshot the tree and release it first.
        let mut pending = engine.game_client.window_manager_owner().with_manager(|manager| {
            manager.set_screen_size(to.0, to.1);
            manager.get_window_list().to_vec()
        });
        let mut changes = Vec::new();
        while let Some(handle) = pending.pop() {
            let win = handle.borrow();
            pending.extend(win.children().iter().cloned());
            let (x, y) = win.get_position();
            let (w, h) = win.get_size();
            let before = [x, y, w, h];
            drop(win);
            let entry = self.rects.entry(std::rc::Rc::as_ptr(&handle) as usize)
                .or_insert_with(|| LayoutReference {
                    window: std::rc::Rc::downgrade(&handle),
                    original: before, extent: from, last: before,
                });
            entry.update(before, from, to);
            if entry.last != before {
                changes.push((handle, entry.last));
            }
        }
        let facts = engine.receiving_menu_world_facts();
        engine.game_client.with_window_and_control_bar_effects(Some(facts), |effects, _| {
            // Composite controls get the final say over their child layout.
            for (handle, [left, top, width, height]) in changes.into_iter().rev() {
                let mut win = handle.borrow_mut();
                if win.get_position() != (left, top) {
                    let _ = win.set_position(left, top);
                }
                if win.get_size() != (width, height) {
                    let _ = win.set_size(width, height, effects);
                }
            }
        });
        engine.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
            gamelogic::system::engine_stores::with_world_services(&engine.game_logic.world_services, || {
                engine.control_bar.resize_control_bar_display(manager, from);
            });
        });
    }
}

/// A plain Space press belongs to the game until the user starts a hand
/// gesture. Keep the drag captured through mouse-up even if Space is released
/// first, so neither edge of that click can issue a gameplay command.
#[derive(Default)]
struct HandTool {
    pinned: bool,
    cancelled: bool,
    held: bool,
    plane: f32,
    used: bool,
    anchor: Option<(NativeButton, gpui::Point<gpui::Pixels>)>,
}

impl HandTool {
    fn active(&self) -> bool {
        self.pinned || self.held
    }

    fn cancel(&mut self) -> bool {
        if !self.active() && self.anchor.is_none() {
            return false;
        }
        self.pinned = false;
        self.used = true;
        // Keep swallowing the captured release. Dropping the owner here
        // could send half a click to the selection or command handler.
        if self.anchor.is_some() {
            self.cancelled = true;
        }
        true
    }

    fn press(&mut self) {
        self.held = true;
        self.used = self.anchor.is_some();
    }

    fn release_is_tap(&mut self) -> bool {
        std::mem::take(&mut self.held) && !self.used
    }

    fn wants_pan(&self, button: NativeButton, alt: bool) -> bool {
        match button {
            NativeButton::Left => self.active(),
            NativeButton::Middle => !alt,
            _ => false,
        }
    }

    fn begin_drag(&mut self, button: NativeButton, position: gpui::Point<gpui::Pixels>) {
        self.used = true;
        self.cancelled = false;
        self.anchor = Some((button, position));
    }

    fn owns(&self, button: NativeButton) -> bool {
        self.anchor.is_some_and(|(owner, _)| owner == button)
    }

    fn drag_to(&mut self, position: gpui::Point<gpui::Pixels>) -> Option<(f32, f32)> {
        if self.cancelled {
            return None;
        }
        let (_, anchor) = self.anchor.as_mut()?;
        let previous = std::mem::replace(anchor, position);
        Some((f32::from(position.x - previous.x), f32::from(position.y - previous.y)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BattlefieldMotion {
    Hover,
    Drag,
    Recover,
    Ignore,
}

// GPUI routes events by the hitbox under the cursor. A drag, however, belongs
// to the surface that received the press. Never adopt a drag from the radar.
fn battlefield_motion(hovered: bool, captured: bool, pressed: bool) -> BattlefieldMotion {
    match (hovered, captured, pressed) {
        (_, true, true) => BattlefieldMotion::Drag,
        (_, true, false) => BattlefieldMotion::Recover,
        (true, false, false) => BattlefieldMotion::Hover,
        _ => BattlefieldMotion::Ignore,
    }
}

fn inside_game_window(position: gpui::Point<gpui::Pixels>, size: gpui::Size<gpui::Pixels>) -> bool {
    position.x >= px(0.) && position.y >= px(0.)
        && position.x < size.width && position.y < size.height
}

// Opt-in, isolated benchmark. Use normal object creation and orders so the
// same frame pays for AI, collision, weapons, effects and mesh submission.
// Available in both debug and release builds, strictly gated by
// GENERALS_CROWD_PROBE and the local-skirmish / non-multiplayer / non-replay guard.
const CROWD_DIGEST_CHECKPOINT_INTERVAL: u32 = 30;
const CROWD_DIGEST_POS_SCALE: f64 = 16.0;
const CROWD_DIGEST_ANGLE_SCALE: f64 = 1024.0;
const CROWD_DIGEST_HP_SCALE: f64 = 1024.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CrowdDigestUnit {
    id: u32,
    pos_q: [i64; 3],
    orientation_q: i64,
    hp_q: i64,
    alive: bool,
}

impl CrowdDigestUnit {
    fn quantize(value: f32, scale: f64) -> i64 {
        if value.is_finite() {
            (f64::from(value) * scale).round() as i64
        } else {
            i64::MIN
        }
    }

    fn from_raw(
        id: u32,
        position: glam::Vec3,
        orientation: f32,
        hp: f32,
        alive: bool,
    ) -> Self {
        Self {
            id,
            pos_q: [
                Self::quantize(position.x, CROWD_DIGEST_POS_SCALE),
                Self::quantize(position.y, CROWD_DIGEST_POS_SCALE),
                Self::quantize(position.z, CROWD_DIGEST_POS_SCALE),
            ],
            orientation_q: Self::quantize(orientation, CROWD_DIGEST_ANGLE_SCALE),
            hp_q: Self::quantize(hp, CROWD_DIGEST_HP_SCALE),
            alive,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CrowdDigest {
    logic_frame: u32,
    unit_count: usize,
    rng_words: [u32; 6],
    hash: u64,
}

fn compute_crowd_digest(
    logic_frame: u32,
    rng_words: [u32; 6],
    units: &mut [CrowdDigestUnit],
) -> CrowdDigest {
    fn mix(hash: &mut u64, bytes: &[u8]) {
        for &byte in bytes {
            *hash ^= u64::from(byte);
            *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    units.sort_unstable_by_key(|unit| unit.id);
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    mix(&mut hash, &logic_frame.to_le_bytes());
    mix(&mut hash, &(units.len() as u64).to_le_bytes());
    for word in rng_words {
        mix(&mut hash, &word.to_le_bytes());
    }
    for unit in units.iter() {
        mix(&mut hash, &unit.id.to_le_bytes());
        for coord in unit.pos_q {
            mix(&mut hash, &coord.to_le_bytes());
        }
        mix(&mut hash, &unit.orientation_q.to_le_bytes());
        mix(&mut hash, &unit.hp_q.to_le_bytes());
        mix(&mut hash, &[u8::from(unit.alive)]);
    }
    CrowdDigest {
        logic_frame,
        unit_count: units.len(),
        rng_words,
        hash,
    }
}

fn crowd_battle_digest_from_engine(engine: &CnCGameEngine) -> CrowdDigest {
    let logic = engine.host_game_logic();
    let logic_frame = logic.get_frame();
    let rng_words = logic.logic_random.seed_words();
    let objects = logic.host_objects();
    let mut units = Vec::with_capacity(objects.registered_len());
    for object in objects.registered_values() {
        units.push(CrowdDigestUnit::from_raw(
            object.id.0,
            object.get_position(),
            object.get_orientation(),
            object.health.current,
            object.is_alive(),
        ));
    }
    compute_crowd_digest(logic_frame, rng_words, &mut units)
}

fn crowd_probe_next_checkpoint(frame: u32) -> u32 {
    (frame / CROWD_DIGEST_CHECKPOINT_INTERVAL)
        .saturating_add(1)
        .saturating_mul(CROWD_DIGEST_CHECKPOINT_INTERVAL)
}

struct CrowdProbeState {
    status_path: std::path::PathBuf,
    active: bool,
    auto_trigger: Option<(u32, String)>,
    next_checkpoint_frame: u32,
    last_status_suffix: String,
}

/// Maps an unsplit measured `present_ms` wall duration from `RenderPipeline::execute`
/// into [`FramePassTimings`] without fabricating per-pass GPU timestamps.
///
/// [`FramePassTimings::total_ms`] sums all seven pass fields; placing `present_ms`
/// in `units_buildings_ms` and leaving the six unmeasured sub-fields
/// (`terrain_vegetation_ms`, `shadows_ms`, `explosions_atmosphere_ms`,
/// `lighting_post_ms`, `water_ms`, `ui_composite_ms`) at `0.0` keeps `total_ms()`
/// exact for percentile and over-120 Hz reporting until per-pass GPU timestamps
/// are available.
fn frame_timings_from_present_ms(present_ms: f32) -> FramePassTimings {
    let total_ms = if present_ms.is_finite() && present_ms > 0.0 {
        present_ms
    } else {
        0.0
    };
    FramePassTimings {
        units_buildings_ms: total_ms,
        ..FramePassTimings::ZERO
    }
}

fn format_budget_status_suffix(report: &BudgetReport) -> String {
    if report.sample_count == 0 {
        return String::new();
    }
    format!(
        "budget_p50_ms={:.3}\nbudget_p95_ms={:.3}\nbudget_p99_ms={:.3}\nbudget_over_120hz={}\n",
        report.p50_ms, report.p95_ms, report.p99_ms, report.over_budget_frames,
    )
}

impl CrowdProbeState {
    fn new(status_path: std::path::PathBuf) -> Self {
        let auto_trigger = std::env::var("GENERALS_CROWD_AUTO_TRIGGER")
            .ok()
            .and_then(|raw| parse_crowd_auto_trigger(&raw));
        Self {
            status_path,
            active: false,
            auto_trigger,
            next_checkpoint_frame: 0,
            last_status_suffix: String::new(),
        }
    }

    fn activate(&mut self, digest: CrowdDigest) {
        self.active = true;
        self.record_digest(digest, true);
    }

    fn record_digest(&mut self, digest: CrowdDigest, advance_checkpoint: bool) {
        if advance_checkpoint {
            self.next_checkpoint_frame = crowd_probe_next_checkpoint(digest.logic_frame);
        }
        self.last_status_suffix = format!(
            "crowd_digest={:016x}\ncrowd_digest_frame={}\ncrowd_digest_units={}\ncrowd_digest_rng={:08x},{:08x},{:08x},{:08x},{:08x},{:08x}\n",
            digest.hash,
            digest.logic_frame,
            digest.unit_count,
            digest.rng_words[0],
            digest.rng_words[1],
            digest.rng_words[2],
            digest.rng_words[3],
            digest.rng_words[4],
            digest.rng_words[5],
        );
    }

    fn format_status_suffix(&self, budget: Option<&BudgetReport>) -> String {
        if self.last_status_suffix.is_empty() {
            return String::new();
        }
        if !self.active {
            return self.last_status_suffix.clone();
        }
        let Some(report) = budget.filter(|report| report.sample_count > 0) else {
            return self.last_status_suffix.clone();
        };
        let mut out = self.last_status_suffix.clone();
        out.push_str(&format_budget_status_suffix(report));
        out
    }

    fn append_status(&self, budget: Option<&BudgetReport>) {
        let suffix = self.format_status_suffix(budget);
        if suffix.is_empty() {
            return;
        }
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .append(true)
            .open(&self.status_path)
        {
            let _ = file.write_all(suffix.as_bytes());
        }
    }
}

fn parse_crowd_auto_trigger(raw: &str) -> Option<(u32, String)> {
    let (command, frame_str) = raw.trim().split_once('@')?;
    if !matches!(
        command,
        "probe_skirmish_crowd" | "probe_nuclear_crowd" | "probe_extreme_crowd"
    ) {
        return None;
    }
    let frame = frame_str.parse::<u32>().ok()?;
    Some((frame, command.to_owned()))
}

fn crowd_probe_allowed(engine: &CnCGameEngine) -> bool {
    use crate::game_logic::GameMode;
    engine.presentation_or_live_game_mode() == GameMode::Skirmish
        && engine.live_multiplayer.is_none()
        && !engine.presentation_or_boot_in_replay_game()
}

fn crowd_probe(engine: &mut CnCGameEngine, command: &str) -> String {
    if std::env::var_os("GENERALS_CROWD_PROBE").is_none() {
        return "crowd_probe_disabled".into();
    }
    let extreme = command == "probe_extreme_crowd";
    let nuclear = extreme || command == "probe_nuclear_crowd";
    use crate::game_logic::Team;
    use game_engine::common::game_common::Relationship;
    if !crowd_probe_allowed(engine) {
        return "crowd_requires_local_skirmish".into();
    }
    let player = engine
        .presentation_or_boot_local_player_id()
        .unwrap_or(engine.current_player_id);
    let result = engine.with_native_camera_input_effects(|world, effects, _| {
        let Some(enemy) = world.player_ids().into_iter().find(|&id| {
            world
                .get_player(id)
                .is_some_and(|p| p.team != Team::Neutral && !p.is_observer)
                && world.player_relationship(player, id) == Relationship::Enemies
        }) else {
            return "crowd_no_opponent".into();
        };
        for name in ["AmericaInfantryRanger", "AmericaInfantryMissileDefender"] {
            if !world.ensure_host_spawn_template(name) {
                return format!("crowd_missing_{name}");
            }
        }
        if nuclear && !world.ensure_host_spawn_template("AmericaTankCrusader") {
            return "crowd_missing_tank".into();
        }
        // Validate the entire engagement corridor, including both marches.
        // The initial camera usually points at the command center itself.
        let grid = &world.pathfinding_system.grid;
        let origin = world.session_view.target;
        let reach: i32 = if extreme { 40 } else { 10 };
        let mut sites = (-reach..=reach)
            .flat_map(|x| (-reach..=reach).map(move |z| (x, z)))
            .collect::<Vec<_>>();
        sites.sort_by_key(|&(x, z)| x * x + z * z);
        let Some(mut center) = sites.into_iter().find_map(|(x, z)| {
            let site = origin + glam::Vec3::new(x as f32 * 40., 0., z as f32 * 40.);
            let margin = if extreme {
                glam::Vec3::new(213., 0., 165.)
            } else if nuclear {
                glam::Vec3::new(169., 0., 151.)
            } else {
                glam::Vec3::new(148., 0., 130.)
            };
            let lo = grid.world_to_grid(site - margin);
            let hi = grid.world_to_grid(site + margin);
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let cell = crate::game_logic::pathfinding::GridPos::new(x, y);
                    if grid.is_blocked(cell)
                        || grid.cell_type(cell) != generals_sim::pathfinding::PathfindCellType::Clear
                    {
                        return None;
                    }
                }
            }
            Some(site)
        }) else {
            return "crowd_no_clear_ground".into();
        };
        center.y = world.raw_terrain_ground_height_at(center);
        world.session_view.target = center;
        // Isolate track contact and moving foliage from weapon effects.
        if !extreme && nuclear && std::env::var_os("GENERALS_MEADOW_PROBE").is_some() {
            let mut start = center - glam::Vec3::X * 142.;
            let mut goal = center + glam::Vec3::X * 142.;
            start.y = world.raw_terrain_ground_height_at(start);
            goal.y = world.raw_terrain_ground_height_at(goal);
            let Ok(Some(id)) = world.create_object_for_player_with_effects_checked(
                "AmericaTankCrusader", player, start, None, effects,
            ) else { return "crowd_rejected_tank".into() };
            let moved = world.unit_command_attack_move_to_with_effects(id, goal, effects).unwrap_or(false);
            return format!("crowd_ready:1:{}", u8::from(moved));
        }
        // Per army, 28 × 18 infantry and two four-tank flanks. Keep the
        // original fixtures' spacing, order and RNG consumption unchanged.
        let (rows, columns, ranks, front, dx, dz, lane) = if extreme {
            (28, 18, 4, 54., 8., 9., 146.)
        } else if nuclear {
            (16, 8, 3, 66., 12., 14., 133.)
        } else {
            (16, 4, 0, 78., 15., 14., 0.)
        };
        let mut units = Vec::with_capacity(2 * (rows * columns + 2 * ranks));
        let mut launches = 0;
        for (owner, side) in [(player, -1.), (enemy, 1.)] {
            for row in 0..rows {
                for column in 0..columns {
                    let mut at = center
                        + glam::Vec3::new(
                            side * (front + column as f32 * dx + (row % 3) as f32 * 2.),
                            0.,
                            (row as f32 - (rows - 1) as f32 * 0.5) * dz
                                + (column % 2) as f32 * (dz * 0.5) - dz * 0.25,
                        );
                    at.y = world.raw_terrain_ground_height_at(at);
                    let name = if column >= columns * 3 / 4 {
                        "AmericaInfantryMissileDefender"
                    } else {
                        "AmericaInfantryRanger"
                    };
                    let id = match world.create_object_for_player_with_effects_checked(
                        name, owner, at, None, effects,
                    ) {
                        Ok(Some(id)) => id,
                        Ok(None) => return format!("crowd_rejected_{name}"),
                        Err(error) => return format!("crowd_error_{error}"),
                    };
                    if let Some((unit, partition)) = world.host_object_and_partition_mut(id) {
                        unit.set_orientation_with_partition_owner(
                            if side < 0. { 0. } else { std::f32::consts::PI },
                            partition,
                        );
                    }
                    // Translate the formation intact, preserving rank spacing.
                    let mut goal = at;
                    goal.x -= side * 163.;
                    goal.y = world.raw_terrain_ground_height_at(goal);
                    units.push((id, goal));
                }
            }
            if nuclear {
                // Leave separate lanes for armor along both flanks. Launch
                // through the live OCL path so detonation exercises the real field.
                for flank in [-1., 1.] {
                    for rank in 0..ranks {
                        let mut at = center + glam::Vec3::new(
                            side * (74. + rank as f32 * 35.), 0., flank * lane,
                        );
                        at.y = world.raw_terrain_ground_height_at(at);
                        let Ok(Some(id)) = world.create_object_for_player_with_effects_checked(
                            "AmericaTankCrusader", owner, at, None, effects,
                        ) else { return "crowd_rejected_tank".into() };
                        let mut goal = at - glam::Vec3::X * side * 156.;
                        goal.y = world.raw_terrain_ground_height_at(goal);
                        units.push((id, goal));
                        let fire = if extreme { rank < 3 } else { rank == 2 };
                        if owner == player && fire && flank < 0. {
                            let mut target = center;
                            if extreme {
                                target.z += (rank as f32 - 1.) * 94.;
                                target.x += [42., 0., -42.][rank];
                                target.y = world.raw_terrain_ground_height_at(target);
                            }
                            // Start at the normal dive waypoint. A ground tank has no silo
                            // launch bone and otherwise detonates the round at its feet.
                            use generals_sim::combat::neutron_missile::NEUTRON_TARGET_FROM_ABOVE;
                            let drop_at = glam::Vec3::new(target.x, target.y.max(0.) + NEUTRON_TARGET_FROM_ABOVE, target.z);
                            let Some(missile) = world.execute_ocl_fire_weapon_with_effects(
                                "SUPERWEAPON_NeutronMissile", id, drop_at, target, effects,
                            ) else { return "crowd_rejected_nuke".into() };
                            let Some((_, flight)) = world.objects.object_and_neutron_missile_flight_mut(missile)
                            else { return "crowd_missing_flight".into() };
                            flight.phase = generals_sim::combat::neutron_missile::NeutronMissileFlightPhase::AttackDive;
                            flight.reached_intermediate = true;
                            flight.no_turn_dist_left = 0.;
                            flight.launch_frame = 0;
                            flight.special_frames_left = 0;
                            flight.vel = -glam::Vec3::Y * 8.;
                            flight.is_armed = true;
                            flight.launch_fx_played = true;
                            flight.ignition_fx_played = true;
                            launches += 1;
                        }
                    }
                }
            }
        }
        if extreme && launches != 3 { return format!("crowd_incomplete_strikes:{launches}"); }
        let ordered = units
            .iter()
            .filter(|&&(id, goal)| {
                world
                    .unit_command_attack_move_to_with_effects(id, goal, effects)
                    .unwrap_or(false)
            })
            .count();
        format!("crowd_ready:{}:{ordered}", units.len())
    });
    if result.starts_with("crowd_ready:") && engine.set_native_camera_transform().is_err() {
        return "crowd_camera_error".into();
    }
    result
}

#[cfg(debug_assertions)]
fn probe_pointer(args: &str, size: gpui::Size<gpui::Pixels>) -> Option<(gpui::Point<gpui::Pixels>, bool)> {
    let mut fields = args.split('|');
    let click = match fields.next()? {
        "move" | "right_down" | "right_drag" | "right_up" | "shift_down" | "shift_drag" | "shift_up" => false,
        "click" | "shift_click" | "right_click" | "shift_right_click" => true,
        _ => return None,
    };
    let point = gpui::point(px(fields.next()?.parse().ok()?), px(fields.next()?.parse().ok()?));
    (fields.next().is_none() && inside_game_window(point, size)).then_some((point, click))
}

fn side_scroll_edge((x, y): (f32, f32), (width, height): (u32, u32), left: bool) -> bool {
    let edge = super::mouse::EDGE_SCROLL_SIZE;
    (0.0..height as f32).contains(&y)
        && (0.0..width as f32).contains(&x)
        && if left { x < edge } else { x >= width as f32 - edge }
}

#[derive(Debug, PartialEq)]
enum Navigation {
    Pan(f32, f32),
    Zoom(f32),
    Reset,
    FrameForces,
    FrameSelection,
    PreviousView,
    History(bool),
    FollowUnit,
}

fn modern_scroll(delta: ScrollDelta, mods: gpui::Modifiers) -> Option<Navigation> {
    // AppKit precise deltas and engine.mouse_position are both in points.
    // Multiplying only the deltas by the Retina scale doubles pan speed.
    let (x, y) = match delta {
        ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
        ScrollDelta::Lines(p) if mods.shift && !mods.platform && !mods.control => {
            (p.x * 32., p.y * 32.)
        }
        ScrollDelta::Lines(_) => return None, // retain native wheel zoom
    };
    Some(if mods.platform || mods.control {
        Navigation::Zoom(-y / 40.)
    } else if mods.shift {
        // AppKit already swaps the axes for some Shift-wheel devices.
        Navigation::Pan(if x.abs() >= y.abs() { x } else { y }, 0.)
    } else {
        Navigation::Pan(x, y)
    })
}

fn modern_shortcut(key: &str, mods: gpui::Modifiers) -> Option<Navigation> {
    if mods.alt && !mods.platform && !mods.control && !mods.shift {
        return match key {
            "left" => Some(Navigation::History(false)),
            "right" => Some(Navigation::History(true)),
            _ => None,
        };
    }
    if mods.alt || !(mods.platform || mods.control) {
        return None;
    }
    match key {
        "+" | "=" => Some(Navigation::Zoom(-1.)),
        "-" | "_" => Some(Navigation::Zoom(1.)),
        // Control + digits still assign groups. Shift + digits add to selection.
        "1" if mods.platform && !mods.control && !mods.shift => Some(Navigation::FrameForces),
        "2" if mods.platform && !mods.control && !mods.shift => Some(Navigation::FrameSelection),
        "3" if mods.platform && !mods.control && !mods.shift => Some(Navigation::PreviousView),
        "4" if mods.platform && !mods.control && !mods.shift => Some(Navigation::FollowUnit),
        "0" if mods.platform && !mods.control && !mods.shift => Some(Navigation::Reset),
        _ => None,
    }
}

struct GeneralsGpuiHostView {
    portable: Option<portable::Frames>,
    #[cfg(target_os = "macos")]
    icon_dark: Option<bool>,
    layout_scale: WindowLayoutScale,
    gpui_host: Option<Arc<GpuiNativeHostWindow>>,
    engine: Option<Box<CnCGameEngine>>,
    services: Option<crate::subsystem_manager::ApplicationServices>,
    menu_view: Option<Entity<MenuView>>,
    menu_visible: bool,
    startup_art: Option<Arc<gpui::RenderImage>>,
    awaiting_main_menu: bool,
    deployment_paint: Option<Instant>,
    menu_events: Receiver<MenuEvent>,
    game_focus: FocusHandle,
    crowd_probe_4k: bool,
    crowd_probe: Option<CrowdProbeState>,
    budget_monitor: FrameBudgetMonitor,
    tick_scheduler: TickScheduler,
    pose_interpolator: Option<PresentationInterpolator>,
    last_physical_size: (u32, u32),
    runtime_bridge: Option<super::RuntimeHostBridge>,
    last_frame_start: Option<Instant>,
    last_modifiers: gpui::Modifiers,
    held_buttons: Vec<winit::event::MouseButton>,
    pending_pan: Option<gpui::Point<gpui::Pixels>>,
    radar: super::gpui_menu_host::radar::Radar,
    housing: native_side::Housing,
    dock: native_dock::DockHousing,
    hovered_order: Option<usize>,
    factory_tools: factory_tools::FactoryTools,
    economy: native_economy::Economy,
    cancelled_site: Option<native_bar::CancelledSite>,
    hand: HandTool,
    // Hold the translated identity until key-up, including across modifier changes.
    translated: std::collections::HashMap<String, Option<(PhysicalKey, Key)>>,
    last_cursor: gpui::CursorStyle,
    init_error: Option<String>,
    _activation_sub: Option<gpui::Subscription>,
}

impl GeneralsGpuiHostView {
    fn new(
        window: &mut Window,
        portable: bool,
        cx: &mut Context<Self>,
        cmd_args: Arc<CommandLineArgs>,
        archive_images: Vec<crate::assets::archive::ArchiveImage>,
        menu_events: Receiver<MenuEvent>,
    ) -> Result<Self, String> {
        let scale = f64::from(window.scale_factor()).max(0.5);
        let viewport = window.viewport_size();
        let phys_w = (f64::from(f32::from(viewport.width)) * scale)
            .round()
            .max(1.0) as u32;
        let phys_h = (f64::from(f32::from(viewport.height)) * scale)
            .round()
            .max(1.0) as u32;

        let gpui_host = if portable {
            info!("GPUI portable compositor active");
            GpuiNativeHostWindow::portable(phys_w, phys_h, scale)
        } else {
            #[cfg(target_os = "macos")]
            {
                let handle = window
                    .window_handle()
                    .map_err(|err| format!("GPUI window handle unavailable: {err}"))?;
                let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
                    return Err("GPUI Metal compositor requires an AppKit view".to_owned());
                };
                GpuiNativeHostWindow::attach_below_gpui_view(
                    appkit.ns_view.as_ptr(), phys_w, phys_h, scale,
                )?
            }
            #[cfg(not(target_os = "macos"))]
            return Err("Metal compositor unavailable on this platform".into());
        };
        let host_window = Arc::new(HostWindow::Gpui(Arc::clone(&gpui_host)));

        super::register_real_game_client_bootstrap();
        let prewarmed =
            CnCGameEngine::start_prewarmed_startup_workers(&host_window, cmd_args.as_ref());
        let startup_sources =
            CnCGameEngine::load_startup_game_data_with_images(None, &archive_images)?;
        let paths = crate::config::startup_paths::StartupUserData::admit(
            &startup_sources
                .iter()
                .map(|(_, text)| text.clone())
                .collect::<Vec<_>>(),
            &cmd_args,
        )
        .map_err(|err| format!("{err:?}"))?;
        let mut services = crate::subsystem_manager::ApplicationServices::new();

        let mut engine = Box::new(
            pollster::block_on(CnCGameEngine::new_for_application(
                host_window,
                Arc::clone(&cmd_args),
                startup_sources,
                paths,
                &mut services,
                &archive_images,
                Some(prewarmed),
            ))
            .map_err(|err| format!("{err:?}"))?,
        );
        let startup_art = engine.startup_art();
        engine.gpui_menu = Some(GpuiMenuHost::new_in_process(
            services.user_data_root(),
            cmd_args.get_option_value("hud_backend").map(String::as_str),
        ));

        if let Some(host) = engine.gpui_menu.as_mut() {
            host.modern_camera = engine.ui_manager.options_preferences_mut()
                .get_bool_or("ModernCamera", true);
            host.pending_modern_camera = host.modern_camera;
            host.read_play_options(engine.ui_manager.options_preferences_mut());
            engine.use_alternate_mouse = game_client::gui::callbacks::menu_callbacks::right_click_orders(
                engine.ui_manager.options_preferences_mut(), host.modern_camera,
            );
        }
        if cmd_args.width.is_none() && cmd_args.height.is_none()
            && let Some(host) = engine.gpui_menu.as_mut()
        {
            host.requested_window_size = game_client::gui::callbacks::ProjectedWindowSize::saved(
                engine.ui_manager.options_preferences_mut(),
            );
        }

        let game_focus = cx.focus_handle();
        game_focus.focus(window, cx);

        // GPUI owns the native window, so no winit focus event will arrive.
        // Seed activation too, since the window may already be key at boot.
        forward_activation(&mut engine, window.is_window_active());
        let activation_sub = cx.observe_window_activation(window, |view, window, _cx| {
            let active = window.is_window_active();
            view.last_modifiers = gpui::Modifiers::default();
            if let Some(engine) = view.engine.as_mut() {
                forward_activation(engine, active);
            }
            if !active {
                view.translated.clear();
                view.cancel_mouse_capture();
            } else if !view.menu_visible {
                view.forward_modifiers(window.modifiers());
            }
        });

        Ok(Self {
            gpui_host: Some(gpui_host),
            engine: Some(engine),
            services: Some(services),
            menu_view: None,
            menu_visible: false,
            startup_art,
            awaiting_main_menu: true,
            deployment_paint: None,
            menu_events,
            game_focus,
            portable: portable.then(portable::Frames::default),
            #[cfg(target_os = "macos")]
            icon_dark: None,
            layout_scale: WindowLayoutScale::default(),
            crowd_probe_4k: false,
            crowd_probe: cmd_args
                .get_option_value("gpui_status")
                .filter(|_| {
                    super::RuntimeHostBridge::is_runtime_host_requested(&cmd_args)
                        && std::env::var_os("GENERALS_CROWD_PROBE").is_some()
                })
                .map(|status_path| CrowdProbeState::new(std::path::PathBuf::from(status_path))),
            budget_monitor: FrameBudgetMonitor::new(),
            tick_scheduler: TickScheduler::default(),
            pose_interpolator: None,
            last_physical_size: (phys_w, phys_h),
            runtime_bridge: super::RuntimeHostBridge::from_command_line(&cmd_args),
            last_frame_start: None,
            last_modifiers: gpui::Modifiers::default(),
            held_buttons: Vec::new(),
            pending_pan: None,
            radar: Default::default(),
            housing: Default::default(),
            dock: Default::default(),
            hovered_order: None,
            factory_tools: Default::default(),
            economy: Default::default(),
            cancelled_site: None,
            hand: HandTool::default(),
            translated: Default::default(),
            last_cursor: gpui::CursorStyle::Arrow,
            init_error: None,
            _activation_sub: Some(activation_sub),
        })
    }

    fn shutdown(&mut self) {
        self.menu_view = None;
        self.engine = None;
        self.services = None;
    }

    fn drain_and_apply_menu_events(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let mut pending_actions: Vec<(MenuAction, Vec<crate::gpui_menu::MenuTextEdit>)> =
            Vec::new();
        let Some(menu) = self.menu_view.as_ref().filter(|_| self.menu_visible) else {
            // Late menu events must never become gameplay input.
            self.menu_events.try_iter().for_each(drop);
            return Ok(());
        };
        let view = menu.read(cx);
        let current_layout = view.current_layout();
        let revision = view.revision();
        // Credits advance every frame, including between paint and dispatch.
        let credits = current_layout == "creditsmenu.wnd";
        while let Ok(event) = self.menu_events.try_recv() {
            match event {
                MenuEvent::Escape(id) if id == revision || credits => {
                    if let Some(action) = view.escape_action() {
                        pending_actions.push((action, Vec::new()));
                    }
                }
                MenuEvent::Activate {
                    revision: id,
                    action,
                    edits,
                } if id == revision
                    || (credits && matches!(action, MenuAction::DismissCredits)) =>
                {
                    // Coalesce consecutive SetSlider drags on the same slider.
                    if let MenuAction::SetSlider { ref name, .. } = action
                        && let Some((MenuAction::SetSlider { name: prev, .. }, _)) =
                            pending_actions.last()
                        && prev == name
                    {
                        pending_actions.pop();
                    }
                    pending_actions.push((action, edits));
                }
                _ => continue,
            }
        }

        if let Some(engine) = self.engine.as_mut() {
            for (action, edits) in pending_actions {
                // Presses can replace the active WND or open a confirmation
                // in-place. Do not replay a double-click into the new controls.
                let may_navigate = matches!(
                    action,
                    MenuAction::Press(_) | MenuAction::SubmitText(_) | MenuAction::DismissCredits
                );
                engine.apply_gpui_menu_action(current_layout, action, edits)?;
                if may_navigate {
                    break;
                }
            }
        }
        Ok(())
    }

    fn step_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        #[cfg(target_os = "macos")]
        {
            let dark = matches!(
                window.appearance(),
                gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
            );
            if self.icon_dark != Some(dark) {
                super::app_icon::dock(dark);
                self.icon_dark = Some(dark);
            }
        }
        if self.init_error.is_some() {
            return false;
        }
        let scale = f64::from(window.scale_factor()).max(0.5);
        let viewport = window.viewport_size();
        let phys_w = (f64::from(f32::from(viewport.width)) * scale)
            .round()
            .max(1.0) as u32;
        let phys_h = (f64::from(f32::from(viewport.height)) * scale)
            .round()
            .max(1.0) as u32;
        // Benchmark a fixed backing surface independently of the display's
        // available desktop area. Only the opt-in crowd probe command sets it.
        let (phys_w, phys_h) = if self.crowd_probe_4k {
            (3840, 2160)
        } else {
            (phys_w, phys_h)
        };
        let Some(gpui_host) = self.gpui_host.as_ref() else {
            return false;
        };
        let scale_changed = gpui_host.scale_factor() != scale;
        let fullscreen = window.is_fullscreen();
        // GPUI and AppKit size the content view in logical points. The
        // existing resize notification below remains the sole place that
        // changes the WGPU target, HUD layout and input scale.
        if let Some(host) = self.engine.as_mut().and_then(|engine| engine.gpui_menu.as_mut()) {
            let current = (
                f32::from(viewport.width).round() as i32,
                f32::from(viewport.height).round() as i32,
            );
            if host.projected_window.is_none() || scale_changed
                || (phys_w, phys_h) != self.last_physical_size
                || gpui_host.is_fullscreen() != fullscreen
            {
                let limit = window.display(cx).map_or(current, |display| {
                    let visible = display.visible_bounds().size;
                    let title = (f32::from(window.bounds().size.height) - f32::from(viewport.height))
                        .max(32.);
                    ((f32::from(visible.width) as i32).max(860),
                     ((f32::from(visible.height) - title) as i32).max(600))
                });
                let windowed = if fullscreen {
                    host.requested_window_size.or_else(|| host.projected_window.map(|w| w.current))
                        .unwrap_or((1280.min(limit.0), 800.min(limit.1)))
                } else {
                    current
                };
                host.projected_window = Some(game_client::gui::callbacks::ProjectedWindowSize {
                    current: windowed,
                    limit,
                });
            }
            if let Some(display) = host.projected_window.as_mut()
                && let Some((width, height)) = host.requested_window_size
            {
                let target = (width.min(display.limit.0), height.min(display.limit.1));
                if fullscreen {
                    // Native fullscreen always follows the display. Remember
                    // the selected size for the next return to windowed mode.
                    display.current = target;
                } else {
                    host.requested_window_size = None;
                    if target != current {
                        window.resize(size(px(target.0 as f32), px(target.1 as f32)));
                    }
                }
            }
        }
        if gpui_host.is_fullscreen() != fullscreen && let Some(engine) = self.engine.as_mut() {
            // The green AppKit button can change modes without a game command.
            engine.is_windowed = !fullscreen;
            engine.message_processor.set_fullscreen(fullscreen);
        }
        gpui_host.update_metrics(phys_w, phys_h, scale, fullscreen);
        if let Some(engine) = self.engine.as_mut() {
            engine.sync_hud_position();
        }

        // Progress is already visible on the startup art. Keep the native
        // title stable while the loader reports individual asset names.
        if let Some(title) = gpui_host.take_pending_title()
            && !(self.awaiting_main_menu && title.contains(" - Loading "))
        {
            window.set_window_title(&title);
        }
        if gpui_host.take_pending_fullscreen_toggle() {
            window.toggle_fullscreen();
        }

        if scale_changed || (phys_w, phys_h) != self.last_physical_size {
            self.last_physical_size = (phys_w, phys_h);
            if let Some(engine) = self.engine.as_mut() {
                let size = PhysicalSize::new(phys_w, phys_h);
                let (w, h) = super::types::logical_surface_extent(size, scale);
                self.layout_scale.resize(engine, (w as i32, h as i32));
                engine.resize(size);
            }
        }

        // Advance background startup loading while keeping the window responsive.
        if let Some(engine) = self.engine.as_mut()
            && matches!(
                engine.startup_load_state,
                StartupLoadState::InProgress { .. }
            )
        {
            if engine.game_client.host_startup_notice_active() {
                cx.notify();
                return true;
            }
            if let Err(err) = engine.update_startup_loading() {
                error!("GPUI single-host startup loading error: {err:#}");
                self.init_error = Some(format!("{err:#}"));
                cx.notify();
                return false;
            }
            cx.notify();
            return true;
        }

        // The chosen file is fixed by the original handler, including Ctrl+L.
        // Let GPUI present its preview before entering synchronous map admission.
        let mut restoring = false;
        if let Some(engine) = self.engine.as_mut()
            && let Some(restore) = engine.gpui_menu.as_mut().and_then(|host| host.restore.as_mut())
        {
            self.menu_events.try_iter().for_each(drop);
            restoring = true;
            if restore.waiting() {
                let Some(slot) = restore.begin(Instant::now()) else {
                    cx.notify();
                    return true;
                };
                let popup = restore.popup_confirmation;
                let result = engine.load_game_from_ui(&slot);
                // Time spent decoding a save is not elapsed simulation time.
                self.last_frame_start = None;
                self.tick_scheduler.reset();
                self.budget_monitor.reset();
                if let Some(interpolator) = self.pose_interpolator.as_mut() {
                    interpolator.clear();
                }
                if let Some(eligible) = popup {
                    engine.finish_popup_restore(&slot, eligible, result.clone());
                }
                let host = engine.gpui_menu.as_mut();
                if let Err(error) = &result {
                    error!("GPUI restore failed: {error}");
                    if engine.current_state == super::GameState::Exiting {
                        self.init_error = Some(error.clone());
                        cx.notify();
                        return false;
                    }
                }
                cx.notify();
                if let Some(host) = host {
                    if result.is_ok() && host.restore.as_ref().is_some_and(|r| r.accepted()) {
                        // Publish the admitted roster before the first new world frame.
                        return true;
                    }
                    // Rejection or a campaign checkpoint that queued a fresh start.
                    if let Some(restore) = host.restore.take() { restore.retire(window); }
                }
            }
        }
        // Let GPUI resolve the image paths requested by the first paint.
        // Bound this wait even when AppKit stops painting a hidden window.
        if let Some(queued) = self.deployment_paint {
            if queued.elapsed() < Duration::from_millis(80) {
                cx.notify();
                return true;
            }
            self.deployment_paint = None;
        }
        if let Some(engine) = self.engine.as_mut()
            && let Some(prepared) = engine.gpui_menu.as_mut().and_then(|host| host.prepared_map.take())
        {
            self.menu_events.try_iter().for_each(drop);
            if let Err(error) = engine.load_prepared_map(prepared) {
                self.init_error = Some(error);
                cx.notify();
                return false;
            }
            self.last_frame_start = None;
            self.tick_scheduler.reset();
            self.budget_monitor.reset();
            if let Some(interpolator) = self.pose_interpolator.as_mut() {
                interpolator.clear();
            }
        } else if !restoring && let Err(err) = self.drain_and_apply_menu_events(cx) {
            error!("GPUI menu action failed: {err}");
            // A failed retirement can invalidate the old world. Never keep
            // ticking or forwarding input into a partially dismantled session.
            if self.engine.as_ref().is_some_and(|engine| engine.current_state == super::GameState::Exiting) {
                self.init_error = Some(err);
                cx.notify();
                return false;
            }
        }

        if self.restore_waiting() {
            cx.notify();
            return true;
        }

        let started = Instant::now();
        if let Some(position) = self.pending_pan.take() {
            self.forward_motion(position);
        }
        let mut update_ms = 0.;
        let projection = if let Some(engine) = self.engine.as_mut() {
            engine.with_build_plans(|plans, engine| plans.run_schedule(engine));
            // The same opt-in, per-process test channel as the Winit host.
            // A normal GPUI session neither polls files nor builds snapshots.
            if let Some(bridge) = self.runtime_bridge.as_mut() {
                for command in bridge.drain_commands() {
                    // Opt-in crowd benchmarks and deterministic state digests
                    // are active in both debug and release builds only when
                    // GENERALS_CROWD_PROBE is set for a local skirmish.
                    if let Some(probe) = self.crowd_probe.as_mut() {
                        if matches!(
                            command.as_str(),
                            "probe_skirmish_crowd" | "probe_nuclear_crowd" | "probe_extreme_crowd"
                        ) {
                            engine.runtime_host_last_gameplay_cmd = crowd_probe(engine, &command);
                            if engine.runtime_host_last_gameplay_cmd.starts_with("crowd_ready:") {
                                let digest = crowd_battle_digest_from_engine(engine);
                                probe.activate(digest);
                                self.budget_monitor.reset();
                                self.pose_interpolator
                                    .get_or_insert_with(PresentationInterpolator::default);
                                self.crowd_probe_4k = std::env::var_os("GENERALS_CROWD_4K").is_some();
                            } else {
                                self.crowd_probe_4k = false;
                            }
                            continue;
                        }
                        if command == "probe_crowd_digest" {
                            if crowd_probe_allowed(engine) {
                                let digest = crowd_battle_digest_from_engine(engine);
                                probe.record_digest(digest, false);
                                engine.runtime_host_last_gameplay_cmd = format!(
                                    "crowd_digest:{}:{}:{:016x}",
                                    digest.logic_frame, digest.unit_count, digest.hash
                                );
                            } else {
                                engine.runtime_host_last_gameplay_cmd =
                                    "crowd_requires_local_skirmish".into();
                            }
                            bridge.publish_status(&engine.runtime_host_status_snapshot());
                            let report = probe.active.then(|| self.budget_monitor.report());
                            probe.append_status(report.as_ref());
                            continue;
                        }
                    }
                    #[cfg(debug_assertions)]
                    if let Some(code) = command.strip_prefix("gpui_blueprint|") {
                        let (anchor, code) = code.split_once('|').and_then(|(coords, code)| {
                            let (x, z) = coords.split_once(',')?;
                            let point = glam::Vec3::new(x.parse().ok()?, 0., z.parse().ok()?);
                            point.is_finite().then_some((Some(point), code))
                        }).unwrap_or((None, code));
                        engine.with_build_plans(|plans, engine| plans.import_code(engine, code, anchor));
                        continue;
                    }
                    #[cfg(debug_assertions)]
                    if command == "gpui_queue_blueprint" {
                        engine.with_build_plans(|plans, engine| plans.probe_queue(engine));
                        continue;
                    }
                    #[cfg(debug_assertions)]
                    if let Some(args) = command.strip_prefix("gpui_pointer|") {
                        if let Some((position, click)) = probe_pointer(args, window.viewport_size()) {
                            let modifiers = gpui::Modifiers {
                                shift: args.starts_with("shift_"),
                                ..Default::default()
                            };
                            let button = if args.starts_with("right_") || args.starts_with("shift_right_click|") { gpui::MouseButton::Right } else { gpui::MouseButton::Left };
                            let down = click || args.starts_with("shift_down|") || args.starts_with("right_down|");
                            let up = click || args.starts_with("shift_up|") || args.starts_with("right_up|");
                            let drag = args.starts_with("shift_drag|") || args.starts_with("right_drag|") || (up && !click);
                            window.defer(cx, move |window, cx| {
                                use gpui::PlatformInput;
                                window.dispatch_event(PlatformInput::MouseMove(gpui::MouseMoveEvent {
                                    position, pressed_button: drag.then_some(button), modifiers,
                                }), cx);
                                if down {
                                    window.dispatch_event(PlatformInput::MouseDown(gpui::MouseDownEvent {
                                        position, button, click_count: 1,
                                        first_mouse: false, modifiers,
                                    }), cx);
                                }
                                if up {
                                    window.dispatch_event(PlatformInput::MouseUp(gpui::MouseUpEvent {
                                        position, button, click_count: 1,
                                        modifiers,
                                    }), cx);
                                }
                            });
                        }
                        continue;
                    }
                    if let Err(error) = engine.apply_runtime_host_command(&command) {
                        warn!("GPUI runtime command failed: {error}");
                    }
                    bridge.publish_status(&engine.runtime_host_status_snapshot());
                    if let Some(probe) = self.crowd_probe.as_ref() {
                        let report = probe.active.then(|| self.budget_monitor.report());
                        probe.append_status(report.as_ref());
                    }
                }
                if engine.take_runtime_host_pending_capture() {
                    bridge.force_capture_request(&engine.ww3d);
                }
            }
            if let Some(host) = engine.gpui_menu.as_mut()
                && host.session_epoch != Some(engine.host_direct_visual_world_epoch)
            {
                host.session_epoch = Some(engine.host_direct_visual_world_epoch);
                host.freeze = engine.replay_seek_target.is_some();
                host.fork_prompt = false;
                host.transport_error = None;
            }
            engine.update_replay_timeline();
            let hud_world = (engine.current_state == super::GameState::InGame
                && engine.gpui_menu.as_ref().is_some_and(|host| host.hud_enabled))
                .then_some(engine.host_direct_visual_world_epoch);
            if let Some(renderer) = engine.game_client.ui_renderer_mut() {
                renderer.set_screen_hud_projection(hud_world);
            }
            let mut before_logic =
                |_: &mut CnCGameEngine, _: &super::FrameTiming| -> Result<(), String> { Ok(()) };
            let prev_frame_start = self.last_frame_start;
            if engine.begin_window_frame(started, true)
                && let Err(err) = engine.drive_frame_update(&mut self.last_frame_start, &mut before_logic)
            {
                error!("Engine update failed: {err}");
                self.init_error = Some(err);
                cx.notify();
                return false;
            }
            if let (Some(prev), Some(curr)) = (prev_frame_start, self.last_frame_start)
                && curr > prev
            {
                let _ = self
                    .tick_scheduler
                    .advance(curr.duration_since(prev).as_secs_f64());
            }
            if engine.gpui_menu.as_ref().and_then(|host| host.restore.as_ref())
                .is_some_and(|r| r.waiting())
            {
                cx.notify();
                return true;
            }
            if let Some(bridge) = self.runtime_bridge.as_mut() {
                let elapsed = started.elapsed();
                update_ms = elapsed.as_secs_f32() * 1000.;
                bridge.note_update_cpu(elapsed);
            }
            engine.offer_context_tip();
            let projection = engine.project_in_process_gpui_menu();
            if let Some(host) = engine.gpui_menu.as_mut()
                && host.loading_video.finish(window, &projection)
            {
                cx.notify();
            }
            Some(projection)
        } else {
            return false;
        };

        #[cfg(feature = "network")]
        if self.lan_loading_status().is_some() {
            if !self.game_focus.is_focused(window) {
                self.game_focus.focus(window, cx);
            }
            self.menu_visible = false;
            self.menu_view = None;
            cx.notify();
            return true;
        }

        if let Some(projection) = projection {
            let was_visible = self.menu_visible;
            match projection {
                MenuProjection::Active(screen) => {
                    if screen.layout == "mainmenu.wnd" {
                        // Test hosts can admit a map as soon as startup catalogs
                        // exist, before creating or painting the first menu.
                        if self.awaiting_main_menu
                            && self.runtime_bridge.is_some()
                            && let Ok(map) = std::env::var("GENERALS_PROBE_DIRECT_MAP")
                            && let Some(engine) = self.engine.as_mut()
                        {
                            self.awaiting_main_menu = false;
                            let command = format!("queue_new_game|mode=skirmish|faction=USA|map={map}");
                            if let Err(error) = engine.apply_runtime_host_command(&command) {
                                self.init_error = Some(format!("Direct skirmish failed {error}"));
                                return false;
                            }
                            cx.notify();
                            return true;
                        }
                        self.awaiting_main_menu = false;
                        if let Some(art) = self.startup_art.take() {
                            let _ = window.drop_image(art);
                        }
                    }
                    if let Some(menu) = &self.menu_view {
                        menu.update(cx, |view, cx| {
                            let changed = view.replaces_controls(&screen);
                            view.update_screen(screen, cx);
                            if changed {
                                view.focus_menu(window, cx);
                            }
                        });
                    } else {
                        let menu = cx.new(|cx| MenuView::new_in_process(screen, true, window, cx));
                        self.menu_view = Some(menu);
                    }
                    self.menu_visible = true;
                    if !was_visible {
                        // Key-up events now go to the overlay. Clear the
                        // gameplay keyboard without synthesizing HUD hotkeys.
                        self.cancel_mouse_capture();
                        self.last_modifiers = gpui::Modifiers::default();
                        if let Some(engine) = self.engine.as_mut() {
                            engine.keys_pressed.clear();
                            self.translated.clear();
                            engine.game_client.reset_keyboard_keys();
                        }
                        cx.notify();
                    }
                }
                MenuProjection::Transitioning => {}
                MenuProjection::Close => {
                    if was_visible {
                        self.menu_visible = false;
                        self.menu_view = None;
                        self.game_focus.focus(window, cx);
                        self.forward_modifiers(window.modifiers());
                        cx.notify();
                    }
                }
            }
        }

        if let Some(engine) = self.engine.as_mut() {
            // The replay card is projected before admission, while skirmish
            // waits for the resolved roster. Give both thumbnails a paint.
            if engine.gpui_menu.as_ref().is_some_and(|host| host.prepared_map.is_some())
                || (self.menu_visible && engine.pending_match_start.as_ref()
                    .is_some_and(|start| start.request.mode == super::GameMode::Replay))
            {
                self.deployment_paint = Some(Instant::now());
                cx.notify();
                return true;
            }
            let present = engine.render_limit.due(started) && engine.should_present_w3d_frame();
            if present && engine.update_gpui_hud(!self.menu_visible, window) {
                cx.notify();
            }
            let render_start = self.runtime_bridge.as_ref().map(|_| Instant::now());
            let mut presented = false;
            if present {
                if let Err(err) = engine.render() {
                    warn!("Engine render failed: {err:#}");
                    match err.downcast_ref::<ww3d_gpu::GpuError>() {
                        Some(ww3d_gpu::GpuError::SurfaceLost) => {
                            engine.resize(PhysicalSize::new(phys_w, phys_h));
                        }
                        Some(ww3d_gpu::GpuError::OutOfMemory) => {
                            self.init_error = Some(format!("{err:#}"));
                            cx.notify();
                            return false;
                        }
                        _ => {}
                    }
                } else {
                    presented = true;
                    let present_ms = engine.render_pipeline.debug_last_present_ms();
                    if present_ms.is_finite() && present_ms > 0.0 {
                        self.budget_monitor
                            .record(frame_timings_from_present_ms(present_ms));
                    }
                    if self.radar.update_native(engine, !self.menu_visible, window) {
                        cx.notify();
                    }
                }
            }
            if let (Some(bridge), Some(render_start)) = (self.runtime_bridge.as_mut(), render_start) {
                let render_ms = render_start.elapsed().as_secs_f32() * 1000.;
                if presented && let Some(output) = engine.render_pipeline.last_window_frame_output() {
                    bridge.note_windowed_gpu_frame(output);
                }
                let status_start = Instant::now();
                let mut snapshot = engine.runtime_host_status_snapshot();
                snapshot.status_build_ms = status_start.elapsed().as_secs_f32() * 1000.;
                snapshot.host_update_ms = update_ms;
                snapshot.host_render_ms = render_ms;
                snapshot.present_period_ms = engine.render_limit.period().map(|p| p.as_secs_f32() * 1000.);
                if let Some(probe) = self.crowd_probe.as_mut() {
                    if !probe.active
                        && let Some((trigger_frame, _)) = probe.auto_trigger.as_ref()
                        && crowd_probe_allowed(engine)
                        && engine.host_game_logic().get_frame() >= *trigger_frame
                        && let Some((_, command)) = probe.auto_trigger.take()
                    {
                        engine.runtime_host_last_gameplay_cmd = crowd_probe(engine, &command);
                        if engine.runtime_host_last_gameplay_cmd.starts_with("crowd_ready:") {
                            let digest = crowd_battle_digest_from_engine(engine);
                            probe.activate(digest);
                            self.budget_monitor.reset();
                            self.pose_interpolator
                                .get_or_insert_with(PresentationInterpolator::default);
                            self.crowd_probe_4k = std::env::var_os("GENERALS_CROWD_4K").is_some();
                        }
                    }
                    if probe.active {
                        let frame = engine.host_game_logic().get_frame();
                        if frame >= probe.next_checkpoint_frame {
                            let digest = crowd_battle_digest_from_engine(engine);
                            probe.record_digest(digest, true);
                        }
                    }
                }
                bridge.publish_runtime(&engine.ww3d, &snapshot);
                if let Some(probe) = self.crowd_probe.as_ref() {
                    let report = probe.active.then(|| self.budget_monitor.report());
                    probe.append_status(report.as_ref());
                }
            }
            if let Some(frames) = self.portable.as_mut() {
                match frames.update(window, engine.host_direct_visual_world_epoch, &engine.ww3d, presented) {
                    Ok(true) => cx.notify(),
                    Ok(false) => {}
                    Err(error) => {
                        error!("GPUI compositor failed: {error}");
                        self.init_error = Some(error);
                        cx.notify();
                        return false;
                    }
                }
            }
            // Keep the restore preview until this world's first frame has
            // actually reached the compositor, including asynchronous copies.
            let visible = self.portable.as_ref().map_or(presented, |frames| frames.has_frame());
            if visible && restoring
                && let Some(restore) = engine.gpui_menu.as_mut().and_then(|host| host.restore.take())
            {
                restore.retire(window);
                cx.notify();
            }
            if let Some(host) = engine.gpui_menu.as_mut()
                && host.surface.finish(window, !self.menu_visible && host.hud_enabled)
            {
                cx.notify();
            }
            if engine.is_quit_requested() || engine.current_state == super::GameState::Exiting {
                self.shutdown();
                cx.quit();
                return false;
            }
        }
        if !self.menu_visible
            && let Some(host) = &self.gpui_host
        {
            let current = if self.hand.anchor.is_some() {
                gpui::CursorStyle::ClosedHand
            } else if self.hand.active() && self.can_navigate(true) {
                gpui::CursorStyle::OpenHand
            } else {
                map_winit_cursor(host.current_cursor())
            };
            if self.last_cursor != current {
                self.last_cursor = current;
                cx.notify();
            }
        }
        true
    }

    fn restore_waiting(&self) -> bool {
        self.engine.as_ref().and_then(|engine| engine.gpui_menu.as_ref())
            .and_then(|host| host.restore.as_ref()).is_some_and(|r| r.waiting())
    }

    fn forward_cursor(&mut self, position: gpui::Point<gpui::Pixels>) {
        if self.menu_visible {
            return;
        }
        let scale = self
            .gpui_host
            .as_ref()
            .map_or(1.0, |h| h.scale_factor().max(0.5) as f32);
        if let Some(engine) = self.engine.as_mut() {
            let _ = engine.apply_cursor_position(
                f32::from(position.x) * scale,
                f32::from(position.y) * scale,
            );
        }
    }

    fn can_navigate(&self, check_pointer: bool) -> bool {
        let Some(engine) = self.engine.as_ref() else { return false };
        !self.menu_visible
            && self.held_buttons.is_empty()
            && self.radar.pan_button.is_none()
            && engine.modern_camera_enabled()
            && engine.lookat_input_enabled()
            && engine.communicator_accepts_key()
            && !engine.game_client.diplomacy().is_active()
            && !engine.game_client.quit_menu_visible()
            && !engine.control_bar.get_science_state().is_visible
            && !engine.is_rmb_scrolling
            && !engine.is_mmb_rotating
            && !engine.is_dragging
            && engine.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
                manager.get_capture().is_none() && manager.get_grab_window().is_none()
            })
            && (!check_pointer || !engine.host_pixel_blocked_by_opaque_window(engine.mouse_position))
    }

    fn navigate(&mut self, navigation: Navigation) {
        let Some(engine) = self.engine.as_mut() else { return };
        match navigation {
            Navigation::Pan(x, y) if x.is_finite() && y.is_finite() && (x != 0. || y != 0.) => {
                engine.modern_pan_pixels(x, y, self.hand.anchor.map(|_| self.hand.plane));
            }
            Navigation::Zoom(steps) if steps.is_finite() && steps != 0. => {
                engine.modern_zoom_at_cursor(steps);
            }
            Navigation::Reset => engine.modern_reset_zoom(),
            Navigation::FrameForces => engine.modern_frame_units(false),
            Navigation::FrameSelection => engine.modern_frame_units(true),
            Navigation::PreviousView => engine.modern_swap_view(),
            Navigation::History(forward) => engine.modern_visit_view(forward),
            Navigation::FollowUnit => engine.modern_follow_unit(),
            _ => return,
        }
        self.hand.used = true;
    }

    fn forward_motion(&mut self, position: gpui::Point<gpui::Pixels>) {
        self.pending_pan = None;
        if self.hand.anchor.is_none() {
            self.forward_cursor(position);
            return;
        }
        if let Some((x, y)) = self.hand.drag_to(position) {
            // A captured drag can cross the HUD, but a newly opened modal
            // must terminate it without moving again when the modal closes.
            if self.can_navigate(false) {
                // The hand owns this motion. Pick once against the moved view,
                // without sending a second gameplay move against the old view.
                if let Some(engine) = self.engine.as_mut() {
                    engine.mouse_position = (position.x.into(), position.y.into());
                    engine.mouse_cursor_seen = true;
                }
                self.navigate(Navigation::Pan(x, y));
            } else {
                self.hand.cancel();
            }
        }
    }

    fn battlefield_motion(&mut self, event: &gpui::MouseMoveEvent, hovered: bool) {
        // The pointer may return from outside the window directly over the
        // battlefield, bypassing the radar's own release and move handlers.
        if event.pressed_button.is_none() {
            self.radar.pan_button = None;
        }
        let captured = self.hand.anchor.is_some() || !self.held_buttons.is_empty();
        match battlefield_motion(hovered, captured, event.pressed_button.is_some()) {
            // Keep the first excursion past click tolerance synchronous, even
            // if the pointer returns to the press pixel before the next frame.
            BattlefieldMotion::Drag if self.hand.anchor.is_some()
                || (self.held_buttons.as_slice() == [NativeButton::Right]
                    && self.engine.as_ref().is_some_and(|engine| engine.can_batch_pan())) =>
            {
                self.pending_pan = Some(event.position);
            }
            BattlefieldMotion::Hover | BattlefieldMotion::Drag => self.forward_motion(event.position),
            BattlefieldMotion::Recover => {
                // A release outside the application can be missing on reentry.
                self.cancel_mouse_capture();
                if hovered {
                    self.forward_cursor(event.position);
                }
            }
            BattlefieldMotion::Ignore => {}
        }
        if !hovered {
            // A full-height sidebar would otherwise make one direction
            // unreachable. Only pass the physical edge to the camera. Never
            // forward a hover, button or placement action into the battlefield.
            let position = (f32::from(event.position.x), f32::from(event.position.y));
            let scrolling = !captured
                && event.pressed_button.is_none()
                && self.engine.as_ref().is_some_and(|engine| {
                    !engine.is_windowed && engine.native_bar_visible() && engine.side_hud()
                        && side_scroll_edge(position, engine.game_logic.session_view.camera.viewport.display_size(), engine.left_hud())
                        && engine.modern_setting("ModernEdges", 0) > 0
                })
                && self.can_navigate(false);
            if let Some(engine) = self.engine.as_mut() {
                engine.mouse_cursor_seen = scrolling;
                if scrolling {
                    engine.mouse_position = position;
                }
            }
        }
    }

    fn release_over_hud(&mut self, position: gpui::Point<gpui::Pixels>, button: NativeButton) {
        if self.engine.as_ref().is_some_and(|engine| {
            engine.game_client.diplomacy().is_active() || engine.game_client.quit_menu_visible()
                || engine.control_bar.get_science_state().is_visible || !engine.lookat_input_enabled()
        }) {
            self.cancel_mouse_capture();
            return;
        }
        // WindowXlat.cpp keeps an anchored building's release even over UI.
        // A marquee or secondary order, in contrast, must never fire there.
        let anchored = button == NativeButton::Left && self.engine.as_ref().is_some_and(|engine| {
            engine.pending_structure_placement.as_ref().is_some_and(|p| p.anchor.is_some())
        });
        if self.hand.owns(button) || anchored {
            self.forward_mouse_button(position, button, false);
        } else {
            self.forward_motion(position);
            self.cancel_captured_button(button);
        }
        if let Some(engine) = self.engine.as_mut() {
            engine.mouse_cursor_seen = false;
        }
    }

    fn cancel_captured_button(&mut self, button: NativeButton) {
        let Some(index) = self.held_buttons.iter().position(|held| *held == button) else {
            return;
        };
        self.held_buttons.remove(index);
        let Some(engine) = self.engine.as_mut() else { return };
        engine.inject_game_client_mouse_button(button, false);
        match button {
            NativeButton::Left => {
                // A grabbed legacy widget still needs an outside release.
                if engine.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
                    manager.get_grab_window().is_some() && manager.get_capture().is_none()
                }) {
                    let _ = engine.dispatch_os_mouse_to_window_manager(
                        button, false, -1, -1, MouseInputOrigin::Injected,
                    );
                }
                engine.lmb_context_started_physically = false;
                if engine.is_dragging || engine.selection_start_screen.is_some()
                    || engine.pending_structure_placement.as_ref().is_some_and(|p| p.anchor.is_some())
                {
                    engine.cancel_area_select_from_control_bar();
                }
            }
            NativeButton::Right => {
                engine.rmb_scroll_started_physically = false;
                engine.rmb_deselect_down_screen = None;
                engine.rmb_deselect_down_at = None;
                engine.rmb_deselect_down_camera = None;
                if engine.is_rmb_scrolling {
                    engine.stop_rmb_lookat_scroll();
                }
            }
            NativeButton::Middle => {
                // end_mmb_lookat_rotate also interprets a tap as a camera
                // reset. A cancelled gesture must never trigger that action.
                engine.cancel_mmb_lookat_rotate();
            }
            _ => {}
        }
    }

    // Losing capture must stop scrolling and selection without issuing
    // an order at the last in-bounds cursor position (LookAt/SelectionXlat).
    fn cancel_mouse_capture(&mut self) {
        self.hovered_order = None;
        self.pending_pan = None;
        self.hand = HandTool::default();
        self.radar.pan_button = None;
        // Reset the translator before draining individual latches. Otherwise
        // cancelling Middle/Right first can leave the camera keyboard lock set.
        if let Some(engine) = self.engine.as_mut()
            && (engine.is_rmb_scrolling || engine.is_mmb_rotating)
        {
            engine.apply_look_at_reset_modes();
        }
        while let Some(&button) = self.held_buttons.last() {
            self.cancel_captured_button(button);
        }
        if let Some(engine) = self.engine.as_mut() {
            engine.mouse_cursor_seen = false;
            if engine.is_dragging || engine.selection_start_screen.is_some() {
                engine.cancel_area_select_from_control_bar();
            }
        }
    }

    fn forward_mouse_button(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        button: winit::event::MouseButton,
        pressed: bool,
    ) {
        if self.menu_visible {
            return;
        }
        if self.hand.anchor.is_some() {
            if !pressed && self.hand.owns(button) {
                self.forward_motion(position);
                self.hand.anchor = None;
            }
            return;
        }
        self.pending_pan = None; // The button carries a newer absolute position.
        let modern = self.engine.as_ref().is_some_and(|engine| engine.modern_camera_enabled());
        if pressed && modern && (button == NativeButton::Middle || self.hand.active()) {
            self.hand.used = true;
            let logical = (f32::from(position.x), f32::from(position.y));
            let world = self.can_navigate(false) && self.engine.as_ref().is_some_and(|engine| {
                !engine.host_pixel_blocked_by_opaque_window(logical)
            });
            if world && self.hand.wants_pan(button, self.last_modifiers.alt) {
                self.forward_cursor(position);
                self.hand.plane = self
                    .engine
                    .as_ref()
                    .map_or(0., |engine| engine.mouse_world_position.y);
                self.hand.begin_drag(button, position);
                return;
            }
            // The HUD ignores middle clicks, so forwarding one over a panel
            // would fall through to LookAt and unexpectedly reset the camera.
            // Alt+Middle on the battlefield retains the original rotation.
            if !world && button == NativeButton::Middle {
                return;
            }
        }
        if pressed {
            if !self.held_buttons.contains(&button) {
                self.held_buttons.push(button);
            }
        } else if let Some(index) = self.held_buttons.iter().position(|held| *held == button) {
            self.held_buttons.remove(index);
        } else {
            return;
        }
        self.forward_cursor(position);
        if let Some(engine) = self.engine.as_mut() {
            let _ = engine.handle_mouse_button_input(button, pressed, MouseInputOrigin::Physical);
            // A widget under the release can consume MiddleUp after the
            // battlefield accepted MiddleDown. Don't leave rotation latched.
            if modern && !pressed && button == NativeButton::Middle && engine.is_mmb_rotating {
                engine.end_mmb_lookat_rotate();
            }
        }
    }

    fn forward_scroll(&mut self, event: &gpui::ScrollEvent) {
        if self.menu_visible || self.hand.anchor.is_some() || self.radar.pan_button.is_some()
            || self.engine.as_ref().is_some_and(|engine| {
                engine.modern_camera_enabled() && (engine.is_mmb_rotating || !self.held_buttons.is_empty())
            })
        {
            return;
        }
        self.forward_cursor(event.position);
        let delta = match event.delta {
            ScrollDelta::Lines(pt) => MouseScrollDelta::LineDelta(pt.x, pt.y),
            ScrollDelta::Pixels(pt) => MouseScrollDelta::PixelDelta(PhysicalPosition::new(
                f64::from(f32::from(pt.x)),
                f64::from(f32::from(pt.y)),
            )),
        };
        let modern = self.engine.as_ref().is_some_and(|engine| engine.modern_camera_enabled());
        if modern && !self.can_navigate(true) {
            // Give a captured list its wheel event without zooming the terrain
            // underneath it. This applies equally to detents and trackpads.
            if let Some(engine) = self.engine.as_mut() {
                let (x, y) = engine.mouse_position;
                let _ = engine.dispatch_os_mouse_wheel(&delta, x as i32, y as i32);
            }
            return;
        }
        if modern && let Some(gesture) = modern_scroll(event.delta, event.modifiers) {
            let Some(engine) = self.engine.as_mut() else { return };
            let (x, y) = engine.mouse_position;
            if matches!(engine.dispatch_os_mouse_wheel(&delta, x as i32, y as i32), Ok(false))
                && self.can_navigate(true)
            {
                let factor = self
                    .engine
                    .as_ref()
                    .and_then(|e| e.gpui_menu.as_ref())
                    .map_or(1., |host| host.play_value("ModernTouch") as f32 / 100.);
                self.navigate(match gesture {
                    Navigation::Pan(x, y) => Navigation::Pan(x * factor, y * factor),
                    Navigation::Zoom(z) => Navigation::Zoom(z * factor),
                    other => other,
                });
            }
            return;
        }
        if let Some(engine) = self.engine.as_mut() {
            let _ = engine.handle_mouse_wheel_input(&delta);
        }
    }

    fn forward_key(&mut self, keystroke: &gpui::Keystroke, pressed: bool, repeat: bool) {
        if self.menu_visible {
            return;
        }
        let mods = keystroke.modifiers;
        if pressed && let Some(engine) = self.engine.as_mut()
            && engine.with_build_plans(|plans, engine| plans.name_key(engine,keystroke)) {
            self.translated.insert(keystroke.key.clone(),None);
            return;
        }
        if pressed && keystroke.key == "escape" && self.hand.cancel() {
            return;
        }
        if keystroke.key == "space" {
            // Shift+Space latches the temporary hand. Leave authored and
            // user-remapped hotkeys alone, including plain Space on tap.
            if pressed && mods.shift && !mods.platform && !mods.control && !mods.alt
                && !self.hand.held && self.hand.anchor.is_none() && self.can_navigate(false)
                && let Some(engine) = self.engine.as_ref()
                && engine.lookup_command_map_remap(
                    &Key::Named(NamedKey::Space), Some(&PhysicalKey::Code(KeyCode::Space)),
                    false, true,
                ).is_none()
            {
                if !repeat {
                    self.hand.pinned = !self.hand.pinned;
                    self.translated.insert(keystroke.key.clone(), None);
                }
                return;
            }
            if self.hand.held {
                if !pressed && self.hand.release_is_tap() && self.can_navigate(false)
                    && let Some(engine) = self.engine.as_mut()
                {
                    let physical = PhysicalKey::Code(KeyCode::Space);
                    let logical = Key::Named(NamedKey::Space);
                    let _ = engine.handle_keyboard_input(&logical, &physical, true, false);
                    let _ = engine.handle_keyboard_input(&logical, &physical, false, false);
                }
                return;
            }
            if pressed && !repeat && !mods.platform && !mods.control && !mods.shift && !mods.alt
                && self.can_navigate(false)
            {
                self.hand.press();
                return;
            }
        }
        if pressed && let Some(gesture) = modern_shortcut(&keystroke.key, mods)
            && self.hand.anchor.is_none() && self.can_navigate(false)
            && let Some((physical, logical)) = map_gpui_keystroke(keystroke)
            && let Some(engine) = self.engine.as_ref()
            && (mods.platform || engine.lookup_command_map_remap(
                &logical, Some(&physical), false, true,
            ).is_none())
        {
            if !repeat || matches!(gesture, Navigation::Zoom(_)) {
                self.navigate(gesture);
            }
            return;
        }
        // Leave Command shortcuts to AppKit. A key already held by the
        // battlefield still needs its release if Command was pressed later.
        if pressed && keystroke.modifiers.platform {
            return;
        }
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        // Keep the same match state when switching HUD presentation.
        if pressed
            && mods.control
            && mods.shift
            && !mods.alt
            && keystroke.key.eq_ignore_ascii_case("h")
            && engine.current_state == super::GameState::InGame
            && let Some(host) = engine.gpui_menu.as_mut()
        {
            if !repeat {
                host.hud_enabled = !host.hud_enabled;
                host.freeze = false;
                host.fork_prompt = false;
                let native = host.hud_enabled && engine.game_client.host_presents_startup();
                engine.switch_native_hud(native);
            }
            return;
        }
        let mapped = if !pressed {
            self.translated
                .remove(&keystroke.key)
                .unwrap_or_else(|| map_gpui_keystroke(keystroke))
        } else if let Some(held) = self.translated.get(&keystroke.key) {
            held.clone()
        } else if !repeat
            && engine.modern_camera_enabled()
            && engine.communicator_accepts_key()
            && engine.lookat_input_enabled()
            && !engine.chat_panel.is_open()
            && !engine.game_client.diplomacy().is_active()
            && !engine.control_bar.get_science_state().is_visible
            && engine.current_state == super::GameState::InGame
        {
            let layout = engine.modern_setting("ModernKeys", 0);
            let key = keystroke.key.as_str();
            let mut translated = keystroke.clone();
            let plain = !mods.control && !mods.alt && !mods.shift;
            let replacement = match layout {
                0 => engine.gpui_menu.as_ref().and_then(|h| h.mapped_letter(key)),
                2 if plain => wasd_swap(key),
                _ => None,
            };
            if let Some(replacement) = replacement {
                translated.key = replacement.into();
            }
            if self.held_buttons.is_empty() && self.hand.anchor.is_none()
                && (engine.with_build_plans(|plans, engine| plans.key(engine, keystroke))
                    || (mods.control && mods.shift && !mods.alt && self.factory_tools.shortcut(engine, key)))
            {
                self.translated.insert(keystroke.key.clone(), None);
                return;
            }
            if mods.control && !mods.alt && !mods.shift && key == "h" && self.held_buttons.is_empty() {
                self.economy.open = false;
                engine.toggle_alert_history();
                self.translated.insert(keystroke.key.clone(), None);
                return;
            }
            if translated.key == "p"
                && !mods.alt
                && !mods.shift
                && !mods.control
                && engine.modern_setting("ModernPlanning", 0) == 1
                && !engine.presentation_or_boot_in_replay_game()
                && engine.live_multiplayer.is_none()
                && !engine.game_logic.cinematic_letterbox()
                && let Some(host) = engine.gpui_menu.as_mut().filter(|h| h.hud_enabled)
            {
                host.freeze = !host.freeze;
                self.translated.insert(keystroke.key.clone(), None);
                return;
            }
            if translated.key == "g" && plain && self.held_buttons.is_empty()
                && engine.native_bar_visible()
                && engine.cycle_placement_grid()
            {
                self.translated.insert(keystroke.key.clone(), None);
                return;
            }
            if translated.key == "r"
                && !mods.control
                && !mods.alt
                && self.held_buttons.is_empty()
                && let Some(pending) = engine.pending_structure_placement.as_ref()
            {
                let quarter = std::f32::consts::FRAC_PI_2;
                let angle = pending.facing + if mods.shift { quarter } else { -quarter };
                engine.apply_structure_placement_angle(angle.rem_euclid(std::f32::consts::TAU));
                engine.sync_pending_structure_placement_cursor();
                self.translated.insert(keystroke.key.clone(), None);
                return;
            }
            let pick = translated.key == "q"
                && !mods.control
                && !mods.shift
                && (mods.alt || layout != 1)
                && self.held_buttons.is_empty()
                && self.hand.anchor.is_none()
                && !engine.host_pixel_blocked_by_opaque_window(engine.mouse_position)
                && engine.pick_construction();
            let grid = !pick
                && layout == 1
                && !mods.control
                && !mods.alt
                && self.held_buttons.is_empty()
                && !engine.selected_objects.is_empty()
                && grid_slot(key).is_some_and(|slot| engine.activate_grid_command(slot));
            let mapped = if pick || grid {
                None
            } else {
                map_gpui_keystroke(&translated)
            };
            if pick || grid || replacement.is_some_and(|k| k != key) {
                self.translated
                    .insert(keystroke.key.clone(), mapped.clone());
            }
            mapped
        } else {
            map_gpui_keystroke(keystroke)
        };
        if let Some((physical, logical)) = mapped {
            // Enter/Escape can dismiss a menu before the physical key
            // comes up. Only gameplay presses own repeats and releases.
            if (repeat || !pressed) && !engine.keys_pressed.contains(&logical) {
                return;
            }
            // GeneralsExpPoints.cpp consumes Escape. This overlay deliberately
            // declines keyboard focus, so give it first refusal before OPTIONS.
            if pressed && logical == Key::Named(NamedKey::Escape)
                && engine.current_state == super::GameState::InGame
                && !engine.chat_panel.is_open()
                && engine.control_bar.get_science_state().is_visible
            {
                let owner = engine.game_client.window_manager_owner_ref();
                owner.with_manager(|manager| engine.control_bar.hide_purchase_science(manager));
                return;
            }
            let _ = engine.handle_keyboard_input(&logical, &physical, pressed, repeat);
        }
    }

    fn forward_modifiers(&mut self, next: gpui::Modifiers) {
        let prev = self.last_modifiers;
        self.last_modifiers = next;
        if self.menu_visible {
            return;
        }
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        if prev.control != next.control {
            let _ = engine.handle_keyboard_input(
                &Key::Named(NamedKey::Control),
                &PhysicalKey::Code(KeyCode::ControlLeft),
                next.control,
                false,
            );
        }
        if prev.shift != next.shift {
            let _ = engine.handle_keyboard_input(
                &Key::Named(NamedKey::Shift),
                &PhysicalKey::Code(KeyCode::ShiftLeft),
                next.shift,
                false,
            );
        }
        if prev.alt != next.alt {
            let _ = engine.handle_keyboard_input(
                &Key::Named(NamedKey::Alt),
                &PhysicalKey::Code(KeyCode::AltLeft),
                next.alt,
                false,
            );
        }
    }
}

// Keep the full diagnostic in the log. A Rust backtrace can push both the
// cause and the exit button outside the window on a failed launch.
fn visible_error(error: &str) -> &str {
    error.split_once("\nStack backtrace:").map_or(error, |(cause, _)| cause).trim_end()
}

impl Render for GeneralsGpuiHostView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let foreground = self.foreground(window, cx);
        let Some(frames) = self.portable.as_ref() else {
            return foreground;
        };
        div().relative().size_full().bg(rgba(0x000000ff))
            .children(frames.image().map(|frame| {
                gpui::img(frame).absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Fill)
            }))
            .child(foreground)
            .into_any_element()
    }
}

impl GeneralsGpuiHostView {
    #[cfg(feature = "network")]
    fn lan_loading_status(&self) -> Option<crate::live_multiplayer::LoadingStatus> {
        let engine = self.engine.as_ref()?;
        if engine.current_state != super::GameState::Loading { return None; }
        engine.live_multiplayer.as_ref()?.loading_status()
    }

    #[cfg(feature = "network")]
    fn leave_loading_match(&mut self, cx: &mut Context<Self>) {
        if self.lan_loading_status().is_some()
            && let Some(engine) = self.engine.as_mut()
            && let Err(error) = engine.return_to_main_menu_after_match()
        {
            self.init_error = Some(error);
        }
        cx.notify();
    }

    fn foreground(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        if let Some(err) = &self.init_error {
            return div()
                .size_full()
                .bg(rgba(0x09111dff))
                .flex()
                .items_center()
                .justify_center()
                .p_8()
                .child(div().w(px(500.)).max_w_full().flex().flex_col().gap_4()
                    .p_6().bg(rgba(0x101f32ff)).border_1().border_color(rgba(0x37516cff))
                    .child(div().text_xl().font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgba(0xffd38aff)).child("Unable to continue"))
                    .child(div().id("session-error-detail").max_h(px(180.)).overflow_y_scroll()
                        .text_sm().text_color(rgba(0xd0dceaff))
                        .child(SharedString::from(visible_error(err).to_owned())))
                    .child(div().id("exit-failed-session").cursor_pointer().px_4().py_2()
                        .bg(rgba(0xffd38aff)).text_color(rgba(0x09111dff)).text_center()
                        .hover(|s| s.bg(rgba(0xffe2acff))).child("Exit game")
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.shutdown();
                            cx.quit();
                        }))))
                .into_any_element();
        }

        if let Some(engine) = self.engine.as_ref()
            && (matches!(engine.startup_load_state, StartupLoadState::InProgress { .. })
                || (self.awaiting_main_menu && !self.menu_visible
                    && engine.current_state == super::GameState::Menu))
        {
            return engine.startup_screen(window, self.startup_art.clone()).into_any_element();
        }

        #[cfg(feature = "network")]
        if let Some(status) = self.lan_loading_status() {
            let left = status.remaining.as_secs_f32();
            let fraction = (left / status.timeout.as_secs_f32().max(0.001)).clamp(0., 1.);
            let seconds = left.ceil() as u32;
            let accent = if seconds <= 10 { 0xff966bff } else { 0xf3c77bff };
            let deployment = self.engine.as_ref().and_then(|e| e.gpui_menu.as_ref())
                .and_then(|host| host.deployment.as_ref());
            let compact = f32::from(window.viewport_size().width) < 600.;
            let image = deployment.and_then(|(map, _)| map.image.as_deref());
            // Paint an opaque deployment scene. The original loading screen
            // has its own roster and should never bleed through this view.
            return div().size_full().relative().overflow_hidden().bg(rgba(0x071422ff))
                .flex().items_center().justify_center().p_4()
                .track_focus(&self.game_focus)
                .on_action(cx.listener(|view, _: &Cancel, _, cx| view.leave_loading_match(cx)))
                .children(image.map(|path| gpui::img(path).absolute().inset_0().size_full()
                    .object_fit(gpui::ObjectFit::Cover).opacity(0.21)))
                .child(div().absolute().inset_0().bg(gpui::linear_gradient(155.,
                    gpui::linear_color_stop(rgba(0x08192e55), 0.),
                    gpui::linear_color_stop(rgba(0x030b16f5), 1.))))
                .child(div().relative().w(px(684.)).max_w_full().max_h_full().flex()
                    .rounded_lg().overflow_hidden().border_1().border_color(rgba(0x42627eff))
                    .bg(rgba(0x0b1929ff))
                    .children(image.filter(|_| !compact).map(|path|
                        div().relative().w(px(246.)).flex_shrink_0().overflow_hidden()
                            .child(gpui::img(path).absolute().inset_0().size_full()
                                .object_fit(gpui::ObjectFit::Cover))))
                    .child(div().min_w(px(0.)).flex_1().flex().flex_col().gap_4().p_6()
                    .children(deployment.map(|(map, _)| div().flex().flex_col().gap_1()
                        .child(div().text_xs().font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(0xe6bc76ff)).child("LOCAL NETWORK"))
                        .child(div().text_2xl().font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgba(0xf4f8fcff)).child(map.name.clone()))))
                    .children(deployment.map(|(_, names)| div().min_h(px(0.)).flex().flex_col()
                        .id("lan-deployment-roster").overflow_y_scroll()
                        .children(names.iter().map(|(index, name)| {
                            let ready = status.loaded_slots & (1u16 << *index) != 0;
                            div().flex().flex_shrink_0().gap_3().items_center().py_2().border_b_1()
                                .border_color(rgba(0x243c52ff)).text_sm()
                                .child(div().flex_1().truncate().text_color(rgba(0xe5eff7ff)).child(name.clone()))
                                .child(div().text_color(if ready { rgba(0x78d7aeff) } else { rgba(0xb5c8daff) })
                                    .child(if ready { "Ready" } else { "Loading…" }))
                        }))))
                    .child(div().flex().items_center().justify_between().gap_3()
                        .child(div().flex().flex_col().gap_1()
                            .child(div().text_lg().font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgba(0xe5eff7ff)).child("Waiting for players"))
                            .child(div().text_sm().text_color(rgba(0xaac0d5ff))
                                .child(format!("{} of {} ready", status.ready, status.total))))
                        .child(div().text_xl().font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(accent)).child(format!("{}:{:02}", seconds / 60, seconds % 60))))
                    .child(div().id("leave-loading-match").tab_index(0).cursor_pointer()
                        .role(gpui::accesskit::Role::Button).aria_label("Leave game".to_string())
                        .relative().overflow_hidden().rounded_sm().border_1().border_color(rgba(0x48617aff))
                        .h(px(44.)).flex().justify_center().items_center().bg(rgba(0x16293fff))
                        .hover(|d| d.bg(rgba(0x29455fff))).focus_visible(|d| d.border_color(rgba(accent)))
                        .child(div().absolute().left_0().top_0().bottom_0().w(gpui::relative(fraction))
                            .bg(rgba((accent & 0xffffff00) | 0x30)).border_r_2().border_color(rgba(accent)))
                        .child(div().relative().text_color(rgba(0xf2f7fcff)).child("Leave game"))
                        .on_click(cx.listener(|view,_,_,cx|view.leave_loading_match(cx))))))
                .into_any_element();
        }

        if let Some(restore) = self.engine.as_mut()
            .and_then(|engine| engine.gpui_menu.as_mut())
            .and_then(|host| host.restore.as_mut())
        {
            return restore.render(window);
        }

        if self.menu_visible
            && let Some(menu) = &self.menu_view
        {
            if let Some(movie) = self.engine.as_ref()
                .and_then(|engine| engine.gpui_menu.as_ref())
                .and_then(|host| host.loading_video.render(window))
            {
                // The original prelude includes its own text, progress and portraits.
                return div().relative().size_full().child(movie).into_any_element();
            }
            return div().size_full().child(menu.clone()).into_any_element();
        }

        // Active 3D gameplay: transparent overlay forwarding all mouse/key
        // input straight to the live WGPU game view right beneath GPUI.
        // The HUD is a sibling of the battlefield. Listen in the capture
        // phase so occlusion never breaks an existing drag, even over the
        // radar. A normal hitbox leaves HUD clicks and wheel events untouched.
        let owner = cx.entity().downgrade();
        let pointer = gpui::canvas(
            |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                    if phase.bubble() { return; }
                    let Some(view) = owner.upgrade() else { return };
                    let hovered = hitbox.is_hovered(window);
                    view.update(cx, |view, _| view.battlefield_motion(event, hovered));
                });
            },
        ).absolute().inset_0().size_full();
        let mut viewport = div()
            .id("generals-live-3d-viewport")
            .key_context("GeneralsBattlefield")
            .size_full()
            .relative()
            .children(self.engine.as_ref().and_then(|engine| engine.gpui_menu.as_ref())
                .and_then(|host| host.surface.render_with_hud(window, Some(&host.hud))))
            .cursor(self.last_cursor)
            .track_focus(&self.game_focus)
            .child(pointer)
            .on_mouse_exit(cx.listener(|view, _: &gpui::MouseExitEvent, _, _| {
                view.hovered_order = None;
                if let Some(engine) = view.engine.as_mut() {
                    engine.mouse_cursor_seen = false;
                }
            }));
        for (button, native) in [
            (MouseButton::Left, winit::event::MouseButton::Left),
            (MouseButton::Right, winit::event::MouseButton::Right),
            (MouseButton::Middle, winit::event::MouseButton::Middle),
        ] {
            viewport = viewport
                .on_mouse_down(
                    button,
                    cx.listener(move |view, ev: &gpui::MouseDownEvent, window, cx| {
                        // A grid rebuild between press and release must never
                        // turn a production click into a battlefield order.
                        if view.engine.as_ref().filter(|e| e.native_bar_visible())
                            .and_then(|e| e.side_layout(window))
                            .is_some_and(|side| side.covers_deck(ev.position)) {
                            return;
                        }
                        view.game_focus.focus(window, cx);
                        view.forward_modifiers(ev.modifiers);
                        if view.economy.open {
                            view.economy.open = false;
                            cx.notify();
                        }
                        view.forward_mouse_button(ev.position, native, true);
                    }),
                )
                .on_mouse_up(
                    button,
                    cx.listener(move |view, ev: &gpui::MouseUpEvent, _, _| {
                        view.forward_mouse_button(ev.position, native, false);
                    }),
                )
                .on_mouse_up_out(
                    button,
                    cx.listener(move |view, ev: &gpui::MouseUpEvent, window, cx| {
                        if view.held_buttons.contains(&native) || view.hand.owns(native) {
                            if inside_game_window(ev.position, window.viewport_size()) {
                                view.release_over_hud(ev.position, native);
                            } else {
                                view.cancel_mouse_capture();
                            }
                            cx.stop_propagation();
                        }
                    }),
                );
        }
        let viewport = viewport
            .on_pinch(cx.listener(|view, ev: &gpui::PinchEvent, _, _| {
                if view.hand.anchor.is_none() && view.can_navigate(false) {
                    view.forward_cursor(ev.position);
                    if view.can_navigate(true) {
                        let factor = view
                            .engine
                            .as_ref()
                            .and_then(|e| e.gpui_menu.as_ref())
                            .map_or(1., |host| host.play_value("ModernTouch") as f32 / 100.);
                        view.navigate(Navigation::Zoom(-ev.delta * 10. * factor));
                    }
                }
            }))
            .on_scroll_wheel(cx.listener(|view, ev: &gpui::ScrollEvent, _, _| {
                view.forward_scroll(ev);
            }))
            // GPUI normally uses Tab for focus traversal. In an offline match
            // it belongs to the communicator unless a field or remap owns it.
            .capture_key_down(cx.listener(|view, ev: &gpui::KeyDownEvent, window, cx| {
                let Some(engine) = view.engine.as_mut() else { return };
                if view.economy.open && !view.menu_visible
                    && ev.keystroke.key == "escape" && engine.native_bar_visible()
                    && !engine.game_client.diplomacy().is_active()
                    && !engine.control_bar.get_science_state().is_visible
                {
                    view.economy.open = false;
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                let mods = ev.keystroke.modifiers;
                let tab = ev.keystroke.key == "tab" && !mods.control && !mods.shift
                    && !mods.alt && !mods.platform;
                if view.menu_visible || (!tab && ev.keystroke.key != "escape")
                    || !engine.communicator_accepts_key()
                    || (!tab && !engine.game_client.diplomacy().is_active())
                {
                    return;
                }
                if tab {
                    let map = engine.game_client.meta_map();
                    let binding = engine.lookup_command_map_remap(&Key::Named(NamedKey::Tab),
                        Some(&PhysicalKey::Code(KeyCode::Tab)), false, true);
                    if !binding.as_deref().map_or_else(
                        || !map.binds_command("DIPLOMACY"),
                        |command| command.eq_ignore_ascii_case("DIPLOMACY"),
                    ) {
                        return;
                    }
                }
                if !ev.is_held {
                    if tab {
                        engine.toggle_diplomacy_panel_hotkey();
                    } else {
                        engine.dismiss_communicator();
                    }
                    cx.notify();
                }
                window.prevent_default();
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(|view, ev: &gpui::KeyDownEvent, window, cx| {
                if !ev.is_held
                    && !view.menu_visible
                    && view.held_buttons.is_empty()
                    && let Some(engine) = view.engine.as_mut()
                    && engine.with_build_plans(|plans, engine| plans.clipboard_key(engine, &ev.keystroke, cx))
                {
                    view.translated.insert(ev.keystroke.key.clone(), None);
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                view.forward_key(&ev.keystroke, true, ev.is_held);
            }))
            .on_key_up(cx.listener(|view, ev: &gpui::KeyUpEvent, _, _| {
                view.forward_key(&ev.keystroke, false, false);
            }))
            .on_modifiers_changed(cx.listener(|view, ev: &gpui::ModifiersChangedEvent, _, cx| {
                view.forward_modifiers(ev.modifiers);
                cx.notify();
            }));
        div()
            .relative()
            .size_full()
            .child(viewport)
            .when(self.engine.as_ref().is_some_and(|e| e.native_bar_visible()), |view| {
                view.children(self.factory_tools.overlay(self.engine.as_deref(), window, self.last_modifiers.alt))
                    .children(self.native_damage(window, cx))
                    .children(self.native_bar(window, cx))
                    .children(self.native_radar(window, cx))
                    .children(self.native_command_grid(window, cx))
                    .children(self.build_plan_overlay(window, cx))
                    .children(self.native_observer(window, cx))
                    .children(self.production_browser(window, cx))
                    .children(self.alert_history(window, cx))
            })
            .children(self.transport(window, cx))
            .children(self.native_briefing(window, cx))
            .children(self.promotions(window, cx))
            .into_any_element()
    }
}

fn map_winit_cursor(icon: Option<winit::window::CursorIcon>) -> gpui::CursorStyle {
    use winit::window::CursorIcon;
    match icon {
        Some(CursorIcon::Crosshair) => gpui::CursorStyle::Crosshair,
        Some(CursorIcon::Pointer) => gpui::CursorStyle::PointingHand,
        Some(CursorIcon::NotAllowed | CursorIcon::NoDrop) => gpui::CursorStyle::OperationNotAllowed,
        Some(CursorIcon::AllScroll | CursorIcon::Move) => gpui::CursorStyle::OpenHand,
        Some(CursorIcon::Grabbing) => gpui::CursorStyle::ClosedHand,
        Some(CursorIcon::Text) => gpui::CursorStyle::IBeam,
        _ => gpui::CursorStyle::Arrow,
    }
}

fn grid_slot(key: &str) -> Option<usize> {
    let [k] = key.as_bytes() else { return None };
    // ControlBar.wnd numbers top then bottom within each column.
    super::gpui_menu_host::GRID_KEYS
        .iter()
        .position(|v| v == k)
        .map(|i| i + 1)
}

fn wasd_swap(key: &str) -> Option<&'static str> {
    [("w", "up"), ("s", "down"), ("a", "left"), ("d", "right")]
        .into_iter()
        .find_map(|(k, dir)| {
            if key == k {
                Some(dir)
            } else if key == dir {
                Some(k)
            } else {
                None
            }
        })
}

#[test]
fn modern_grid_and_camera_follow_the_authored_columns() {
    for (column, (top, bottom)) in "qwertyu".chars().zip("asdfghj".chars()).enumerate() {
        assert_eq!(grid_slot(&top.to_string()), Some(2 * column + 1));
        assert_eq!(grid_slot(&bottom.to_string()), Some(2 * column + 2));
    }
    assert_eq!(grid_slot("left"), None);
    for key in ["w", "a", "s", "d"] {
        assert_eq!(wasd_swap(wasd_swap(key).unwrap()), Some(key));
    }
}

fn map_gpui_keystroke(keystroke: &gpui::Keystroke) -> Option<(PhysicalKey, Key)> {
    // AppKit reports shifted punctuation as the key itself. CommandMap
    // addresses physical number-row keys for Shift+digit (ADD_TEAM).
    let k = keystroke.key.as_str();
    let mapped = match k {
        "escape" => (KeyCode::Escape, Key::Named(NamedKey::Escape)),
        "enter" => (KeyCode::Enter, Key::Named(NamedKey::Enter)),
        "space" => (KeyCode::Space, Key::Named(NamedKey::Space)),
        "backspace" => (KeyCode::Backspace, Key::Named(NamedKey::Backspace)),
        "tab" => (KeyCode::Tab, Key::Named(NamedKey::Tab)),
        "delete" => (KeyCode::Delete, Key::Named(NamedKey::Delete)),
        "insert" => (KeyCode::Insert, Key::Named(NamedKey::Insert)),
        "up" => (KeyCode::ArrowUp, Key::Named(NamedKey::ArrowUp)),
        "down" => (KeyCode::ArrowDown, Key::Named(NamedKey::ArrowDown)),
        "left" => (KeyCode::ArrowLeft, Key::Named(NamedKey::ArrowLeft)),
        "right" => (KeyCode::ArrowRight, Key::Named(NamedKey::ArrowRight)),
        "home" => (KeyCode::Home, Key::Named(NamedKey::Home)),
        "end" => (KeyCode::End, Key::Named(NamedKey::End)),
        "pageup" => (KeyCode::PageUp, Key::Named(NamedKey::PageUp)),
        "pagedown" => (KeyCode::PageDown, Key::Named(NamedKey::PageDown)),
        "f1" => (KeyCode::F1, Key::Named(NamedKey::F1)),
        "f2" => (KeyCode::F2, Key::Named(NamedKey::F2)),
        "f3" => (KeyCode::F3, Key::Named(NamedKey::F3)),
        "f4" => (KeyCode::F4, Key::Named(NamedKey::F4)),
        "f5" => (KeyCode::F5, Key::Named(NamedKey::F5)),
        "f6" => (KeyCode::F6, Key::Named(NamedKey::F6)),
        "f7" => (KeyCode::F7, Key::Named(NamedKey::F7)),
        "f8" => (KeyCode::F8, Key::Named(NamedKey::F8)),
        "f9" => (KeyCode::F9, Key::Named(NamedKey::F9)),
        "f10" => (KeyCode::F10, Key::Named(NamedKey::F10)),
        "f11" => (KeyCode::F11, Key::Named(NamedKey::F11)),
        "f12" => (KeyCode::F12, Key::Named(NamedKey::F12)),
        "a" => (KeyCode::KeyA, Key::Character("a".into())),
        "b" => (KeyCode::KeyB, Key::Character("b".into())),
        "c" => (KeyCode::KeyC, Key::Character("c".into())),
        "d" => (KeyCode::KeyD, Key::Character("d".into())),
        "e" => (KeyCode::KeyE, Key::Character("e".into())),
        "f" => (KeyCode::KeyF, Key::Character("f".into())),
        "g" => (KeyCode::KeyG, Key::Character("g".into())),
        "h" => (KeyCode::KeyH, Key::Character("h".into())),
        "i" => (KeyCode::KeyI, Key::Character("i".into())),
        "j" => (KeyCode::KeyJ, Key::Character("j".into())),
        "k" => (KeyCode::KeyK, Key::Character("k".into())),
        "l" => (KeyCode::KeyL, Key::Character("l".into())),
        "m" => (KeyCode::KeyM, Key::Character("m".into())),
        "n" => (KeyCode::KeyN, Key::Character("n".into())),
        "o" => (KeyCode::KeyO, Key::Character("o".into())),
        "p" => (KeyCode::KeyP, Key::Character("p".into())),
        "q" => (KeyCode::KeyQ, Key::Character("q".into())),
        "r" => (KeyCode::KeyR, Key::Character("r".into())),
        "s" => (KeyCode::KeyS, Key::Character("s".into())),
        "t" => (KeyCode::KeyT, Key::Character("t".into())),
        "u" => (KeyCode::KeyU, Key::Character("u".into())),
        "v" => (KeyCode::KeyV, Key::Character("v".into())),
        "w" => (KeyCode::KeyW, Key::Character("w".into())),
        "x" => (KeyCode::KeyX, Key::Character("x".into())),
        "y" => (KeyCode::KeyY, Key::Character("y".into())),
        "z" => (KeyCode::KeyZ, Key::Character("z".into())),
        "0" | ")" => (KeyCode::Digit0, Key::Character("0".into())),
        "1" | "!" => (KeyCode::Digit1, Key::Character("1".into())),
        "2" | "@" => (KeyCode::Digit2, Key::Character("2".into())),
        "3" | "#" => (KeyCode::Digit3, Key::Character("3".into())),
        "4" | "$" => (KeyCode::Digit4, Key::Character("4".into())),
        "5" | "%" => (KeyCode::Digit5, Key::Character("5".into())),
        "6" | "^" => (KeyCode::Digit6, Key::Character("6".into())),
        "7" | "&" => (KeyCode::Digit7, Key::Character("7".into())),
        "8" | "*" => (KeyCode::Digit8, Key::Character("8".into())),
        "9" | "(" => (KeyCode::Digit9, Key::Character("9".into())),
        "-" | "_" => (KeyCode::Minus, Key::Character("-".into())),
        "=" | "+" => (KeyCode::Equal, Key::Character("=".into())),
        "[" | "{" => (KeyCode::BracketLeft, Key::Character("[".into())),
        "]" | "}" => (KeyCode::BracketRight, Key::Character("]".into())),
        ";" | ":" => (KeyCode::Semicolon, Key::Character(";".into())),
        "\\" | "|" => (KeyCode::Backslash, Key::Character("\\".into())),
        "'" | "\"" => (KeyCode::Quote, Key::Character("'".into())),
        "," | "<" => (KeyCode::Comma, Key::Character(",".into())),
        "." | ">" => (KeyCode::Period, Key::Character(".".into())),
        "/" | "?" => (KeyCode::Slash, Key::Character("/".into())),
        "`" | "~" => (KeyCode::Backquote, Key::Character("`".into())),
        _ => return None,
    };
    Some((PhysicalKey::Code(mapped.0), mapped.1))
}

/// Entry point when `-menu_backend gpui` is requested on desktop.
/// Runs GPUI as the sole OS window and event loop with live 3D WGPU embedded.
pub fn run_cnc_game_in_gpui(
    width: u32,
    height: u32,
    cmd_args: Arc<CommandLineArgs>,
    archive_images: Vec<crate::assets::archive::ArchiveImage>,
) -> anyhow::Result<()> {
    let _main_services_scope = crate::main_services::MainServicesScope::new();
    info!(
        "🎮 Starting Command & Conquer Generals Zero Hour (single-process GPUI + live 3D WGPU, {}x{})",
        width, height
    );

    let startup_error: Arc<std::sync::Mutex<Option<String>>> =
        Arc::new(std::sync::Mutex::new(None));
    let startup_error_out = Arc::clone(&startup_error);

    gpui::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |app: &mut App| {
            gpui::init(app);
            crate::gpui_menu::configure_menu_theme(app);
            app.bind_keys([
                gpui::KeyBinding::new("escape", Cancel, Some("GeneralsMenu")),
                // Suppress the toolkit root's Tab action only on the battlefield.
                gpui::KeyBinding::new("tab", gpui::NoAction {}, Some("GeneralsBattlefield")),
            ]);
            let (tx, rx) = std::sync::mpsc::sync_channel::<MenuEvent>(64);
            app.set_global(MenuEventDispatcher { tx });

            let bounds = Bounds::centered(None, size(px(width as f32), px(height as f32)), app);
            let err_slot = Arc::clone(&startup_error);
            let mut built_root: Option<Entity<GeneralsGpuiHostView>> = None;
            let portable = !cfg!(target_os = "macos")
                || std::env::var("GENERALS_GPUI_COMPOSITOR").as_deref() == Ok("portable");
            let opened = app.open_window(
                WindowOptions {
                    window_bounds: Some(if cmd_args.last_window_mode_override() == Some(false) {
                        WindowBounds::Fullscreen(bounds)
                    } else {
                        WindowBounds::Windowed(bounds)
                    }),
                    window_min_size: Some(size(px(860.), px(600.))),
                    window_background: if portable {
                        WindowBackgroundAppearance::Opaque
                    } else {
                        WindowBackgroundAppearance::Transparent
                    },
                    app_id: Some("generals".into()),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some(SharedString::from(
                            "Command & Conquer: Generals — Zero Hour",
                        )),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    let host_view = cx.new(|cx| {
                        match GeneralsGpuiHostView::new(window, portable, cx, cmd_args, archive_images, rx) {
                            Ok(view) => {
                                let entity = cx.entity().downgrade();
                                window.on_window_should_close(cx, move |_window, cx| {
                                    if let Some(entity) = entity.upgrade() {
                                        entity.update(cx, |v, _| v.shutdown());
                                    }
                                    cx.quit();
                                    true
                                });
                                view
                            }
                            Err(err) => {
                                if let Ok(mut slot) = err_slot.lock() {
                                    *slot = Some(err.clone());
                                }
                                error!("Single-process GPUI boot failed: {err}");
                                GeneralsGpuiHostView {
                                    gpui_host: None,
                                    engine: None,
                                    services: None,
                                    menu_view: None,
                                    menu_visible: false,
                                    startup_art: None,
                                    awaiting_main_menu: true,
                                    deployment_paint: None,
                                    menu_events: std::sync::mpsc::sync_channel(1).1,
                                    game_focus: cx.focus_handle(),
                                    portable: None,
                                    #[cfg(target_os = "macos")]
                                    icon_dark: None,
                                    layout_scale: WindowLayoutScale::default(),
                                    crowd_probe_4k: false,
                                    crowd_probe: None,
                                    budget_monitor: FrameBudgetMonitor::new(),
                                    tick_scheduler: TickScheduler::default(),
                                    pose_interpolator: None,
                                    last_physical_size: (width, height),
                                    runtime_bridge: None,
                                    last_frame_start: None,
                                    last_modifiers: gpui::Modifiers::default(),
                                    held_buttons: Vec::new(),
                                    pending_pan: None,
                                    radar: Default::default(),
                                    housing: Default::default(),
                                    dock: Default::default(),
                                    hovered_order: None,
                                    factory_tools: Default::default(),
                                    economy: Default::default(),
                                    cancelled_site: None,
                                    hand: HandTool::default(),
                                    translated: Default::default(),
                                    last_cursor: gpui::CursorStyle::Arrow,
                                    init_error: Some(err),
                                    _activation_sub: None,
                                }
                            }
                        }
                    });
                    built_root = Some(host_view.clone());
                    // Override gpui-component Root's opaque theme.background so
                    // GPUI's transparent CAMetalLayer composites cleanly over
                    // our live 3D wgpu subview inside this single NSWindow.
                    cx.new(|cx| {
                        gpui_kit::base::Root::new(host_view, window, cx)
                            .bg(gpui::transparent_black())
                    })
                },
            );

            let (handle, root_view) = match (opened, built_root) {
                (Ok(handle), Some(root_view)) => (handle, root_view),
                (Err(err), _) => {
                    if let Ok(mut slot) = startup_error.lock() {
                        *slot = Some(format!("Failed to open GPUI game window: {err}"));
                    }
                    app.quit();
                    return;
                }
                (Ok(_), None) => {
                    app.quit();
                    return;
                }
            };

            app.activate(true);
            let timer = app.background_executor().clone();
            app.spawn(async move |app| {
                loop {
                    let started = Instant::now();
                    let delay = app
                        .update_window(handle.into(), |_, window, app| {
                            root_view.update(app, |view, cx| {
                                if !view.step_frame(window, cx) {
                                    return None;
                                }
                                let engine = view.engine.as_ref()?;
                                let deadline = if matches!(
                                    engine.startup_load_state,
                                    StartupLoadState::InProgress { .. }
                                ) {
                                    started + Duration::from_millis(16)
                                } else {
                                    engine.window_deadline(started)
                                };
                                // Yield to AppKit even if GPU work ran late.
                                Some(deadline.saturating_duration_since(Instant::now())
                                    .max(Duration::from_micros(100)))
                            })
                        })
                        .ok()
                        .flatten();
                    let Some(delay) = delay else { break };
                    timer.timer(delay).await;
                }
            })
            .detach();
        });

    if let Ok(mut slot) = startup_error_out.lock()
        && let Some(err) = slot.take()
    {
        anyhow::bail!("{err}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crowd_digest_is_deterministic_and_independent_of_object_order() {
        let a = CrowdDigestUnit::from_raw(10, glam::Vec3::new(1.0, 2.0, 3.0), 0.5, 100.0, true);
        let b = CrowdDigestUnit::from_raw(2, glam::Vec3::new(-4.25, 0.0, 7.5), 1.25, 75.5, true);
        let c = CrowdDigestUnit::from_raw(30, glam::Vec3::new(9.0, 0.5, -1.0), 3.0, 0.0, false);
        let rng = [1, 2, 3, 4, 5, 6];
        let d1 = compute_crowd_digest(120, rng, &mut [a, b, c]);
        let d2 = compute_crowd_digest(120, rng, &mut [c, a, b]);
        let d3 = compute_crowd_digest(120, rng, &mut [b, c, a]);
        assert_eq!(d1, d2);
        assert_eq!(d2, d3);
        assert_eq!(d1.logic_frame, 120);
        assert_eq!(d1.unit_count, 3);
        assert_eq!(d1.rng_words, rng);
    }

    #[test]
    fn crowd_digest_is_sensitive_to_state_changes_and_normalizes_sub_quantization() {
        let base_unit =
            CrowdDigestUnit::from_raw(7, glam::Vec3::new(10.0, 0.0, 20.0), 0.25, 100.0, true);
        let rng = [11, 22, 33, 44, 55, 66];
        let baseline = compute_crowd_digest(60, rng, &mut [base_unit]);

        // Sub-quantization noise (< 1/32 unit) and -0.0 match identically.
        let noise_unit = CrowdDigestUnit::from_raw(
            7,
            glam::Vec3::new(10.001, -0.0, 19.999),
            0.25,
            100.0,
            true,
        );
        assert_eq!(compute_crowd_digest(60, rng, &mut [noise_unit]), baseline);

        let moved =
            CrowdDigestUnit::from_raw(7, glam::Vec3::new(10.125, 0.0, 20.0), 0.25, 100.0, true);
        assert_ne!(compute_crowd_digest(60, rng, &mut [moved]).hash, baseline.hash);

        let turned =
            CrowdDigestUnit::from_raw(7, glam::Vec3::new(10.0, 0.0, 20.0), 0.30, 100.0, true);
        assert_ne!(compute_crowd_digest(60, rng, &mut [turned]).hash, baseline.hash);

        let damaged =
            CrowdDigestUnit::from_raw(7, glam::Vec3::new(10.0, 0.0, 20.0), 0.25, 99.5, true);
        assert_ne!(compute_crowd_digest(60, rng, &mut [damaged]).hash, baseline.hash);

        let dead =
            CrowdDigestUnit::from_raw(7, glam::Vec3::new(10.0, 0.0, 20.0), 0.25, 100.0, false);
        assert_ne!(compute_crowd_digest(60, rng, &mut [dead]).hash, baseline.hash);

        assert_ne!(compute_crowd_digest(61, rng, &mut [base_unit]).hash, baseline.hash);
        assert_ne!(
            compute_crowd_digest(60, [11, 22, 33, 44, 55, 67], &mut [base_unit]).hash,
            baseline.hash
        );
        assert_eq!(crowd_probe_next_checkpoint(0), 30);
        assert_eq!(crowd_probe_next_checkpoint(24), 30);
        assert_eq!(crowd_probe_next_checkpoint(30), 60);
        assert_eq!(crowd_probe_next_checkpoint(59), 60);
    }

    #[test]
    fn frame_timings_from_present_ms_preserves_unsplit_total_without_fabricating_passes() {
        let timings = frame_timings_from_present_ms(6.25);
        assert_eq!(timings.units_buildings_ms, 6.25);
        assert_eq!(timings.terrain_vegetation_ms, 0.0);
        assert_eq!(timings.shadows_ms, 0.0);
        assert_eq!(timings.explosions_atmosphere_ms, 0.0);
        assert_eq!(timings.lighting_post_ms, 0.0);
        assert_eq!(timings.water_ms, 0.0);
        assert_eq!(timings.ui_composite_ms, 0.0);
        assert_eq!(timings.total_ms(), 6.25);

        for invalid in [0.0, -2.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                frame_timings_from_present_ms(invalid),
                FramePassTimings::ZERO
            );
        }
    }

    #[test]
    fn crowd_probe_status_suffix_formats_budget_metrics_and_omits_empty_reports() {
        let unit = CrowdDigestUnit::from_raw(1, glam::Vec3::new(2.0, 0.0, 3.0), 0.0, 100.0, true);
        let digest = compute_crowd_digest(30, [1, 2, 3, 4, 5, 6], &mut [unit]);

        let empty_monitor = FrameBudgetMonitor::new();
        let empty_report = empty_monitor.report();
        assert_eq!(empty_report.sample_count, 0);
        assert!(format_budget_status_suffix(&empty_report).is_empty());

        let mut monitor = FrameBudgetMonitor::new();
        for ms in [4.0, 6.0, 8.0, 10.0] {
            monitor.record(frame_timings_from_present_ms(ms));
        }
        let report = monitor.report();
        assert_eq!(report.sample_count, 4);
        assert_eq!(
            format_budget_status_suffix(&report),
            "budget_p50_ms=6.000\nbudget_p95_ms=10.000\nbudget_p99_ms=10.000\nbudget_over_120hz=1\n"
        );

        let mut probe = CrowdProbeState::new(std::path::PathBuf::from("unused-status.txt"));
        assert!(probe.format_status_suffix(Some(&report)).is_empty());

        probe.record_digest(digest, false);
        assert!(!probe.active);
        assert!(
            !probe
                .format_status_suffix(Some(&report))
                .contains("budget_")
        );

        probe.activate(digest);
        assert!(probe.active);
        assert!(!probe.format_status_suffix(None).contains("budget_"));
        assert!(
            !probe
                .format_status_suffix(Some(&empty_report))
                .contains("budget_")
        );

        let expected = format!(
            "{}budget_p50_ms=6.000\nbudget_p95_ms=10.000\nbudget_p99_ms=10.000\nbudget_over_120hz=1\n",
            probe.last_status_suffix
        );
        assert_eq!(probe.format_status_suffix(Some(&report)), expected);
        assert_eq!(probe.format_status_suffix(Some(&report)), expected);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn probe_pointer_stays_inside_the_receiving_window() {
        let size = gpui::size(px(960.), px(600.));
        assert_eq!(probe_pointer("move|0|0", size), Some((gpui::point(px(0.), px(0.)), false)));
        assert!(probe_pointer("click|870|442", size).unwrap().1);
        assert!(probe_pointer("shift_click|220|310", size).unwrap().1);
        for bad in ["click|960|2", "click|0|600", "click|-1|0", "move|NaN|1",
                    "move|1|inf", "move|2|3|4", "other|1|1"] {
            assert_eq!(probe_pointer(bad, size), None);
        }
    }

    #[test]
    fn side_scroll_edge_uses_only_the_outer_three_logical_points() {
        let size = (1200, 800);
        for (x, left) in [(0., true), (2.99, true), (1197., false), (1199.9, false)] {
            assert!(side_scroll_edge((x, 440.), size, left));
            assert!(!side_scroll_edge((x, 440.), size, !left));
            assert!(!side_scroll_edge((x, 800.), size, left));
        }
        for x in [-1., 3., 215., 984., 1196.9, 1200.] {
            assert!(!side_scroll_edge((x, 440.), size, true));
            assert!(!side_scroll_edge((x, 440.), size, false));
        }
    }

    #[test]
    fn pointer_capture_belongs_to_the_press_surface_until_release() {
        use BattlefieldMotion::*;
        assert_eq!(battlefield_motion(true, false, false), Hover);
        assert_eq!(battlefield_motion(false, false, false), Ignore);
        for hovered in [false, true] {
            assert_eq!(battlefield_motion(hovered, true, true), Drag);
            assert_eq!(battlefield_motion(hovered, false, true), Ignore);
            assert_eq!(battlefield_motion(hovered, true, false), Recover);
        }
    }

    #[test]
    fn release_on_the_hud_is_distinct_from_leaving_the_game_window() {
        let size = gpui::size(px(960.), px(600.));
        let inside = |x, y| inside_game_window(gpui::point(px(x), px(y)), size);
        assert!(inside(0., 0.));
        assert!(inside(959.5, 599.5));
        assert!(!inside(960., 599.5));
        assert!(!inside(10., 600.));
        assert!(!inside(-0.1, 200.));
        assert!(!inside(800., -1.));
    }

    #[test]
    fn modern_scroll_preserves_logical_distance_and_wheel_zoom() {
        let mods = gpui::Modifiers::default();
        let trackpad = ScrollDelta::Pixels(gpui::point(px(1.5), px(-3.25)));
        let wheel = ScrollDelta::Lines(gpui::point(0., -1.));
        assert_eq!(modern_scroll(trackpad, mods), Some(Navigation::Pan(1.5, -3.25)));
        assert_eq!(modern_scroll(wheel, mods), None);
        let shift = gpui::Modifiers { shift: true, ..mods };
        assert_eq!(modern_scroll(wheel, shift), Some(Navigation::Pan(-32., 0.)));
        let horizontal = ScrollDelta::Pixels(gpui::point(px(5.), px(0.)));
        assert_eq!(modern_scroll(horizontal, shift), Some(Navigation::Pan(5., 0.)));
        for modifier in [
            gpui::Modifiers { platform: true, ..mods },
            gpui::Modifiers { control: true, ..mods },
        ] {
            let delta = ScrollDelta::Pixels(gpui::point(px(0.), px(20.)));
            assert_eq!(modern_scroll(delta, modifier), Some(Navigation::Zoom(-0.5)));
        }
    }

    #[test]
    fn modern_shortcuts_keep_control_group_zero_and_unmodified_keys() {
        let mods = gpui::Modifiers::default();
        let command = gpui::Modifiers { platform: true, ..mods };
        let control = gpui::Modifiers { control: true, ..mods };
        for key in ["-", "=", "0"] {
            assert_eq!(modern_shortcut(key, mods), None);
        }
        for digit in ["0", "1", "2", "3", "4"] {
            assert_eq!(modern_shortcut(digit, control), None);
        }
        assert_eq!(modern_shortcut("1", command), Some(Navigation::FrameForces));
        assert_eq!(modern_shortcut("2", command), Some(Navigation::FrameSelection));
        assert_eq!(modern_shortcut("3", command), Some(Navigation::PreviousView));
        assert_eq!(modern_shortcut("4", command), Some(Navigation::FollowUnit));
        assert_eq!(modern_shortcut("0", command), Some(Navigation::Reset));
        assert_eq!(modern_shortcut("+", command), Some(Navigation::Zoom(-1.)));
        assert_eq!(modern_shortcut("-", control), Some(Navigation::Zoom(1.)));
    }

    #[test]
    fn modern_middle_pan_preserves_alt_rotation_and_captures_only_its_button() {
        let mut hand = HandTool::default();
        let point = |x, y| gpui::point(px(x), px(y));
        assert!(hand.wants_pan(NativeButton::Middle, false));
        assert!(!hand.wants_pan(NativeButton::Middle, true));
        assert!(!hand.wants_pan(NativeButton::Left, false));
        assert!(!hand.wants_pan(NativeButton::Right, false));
        hand.begin_drag(NativeButton::Middle, point(10., 20.));
        hand.press();
        assert!(hand.owns(NativeButton::Middle));
        assert!(!hand.owns(NativeButton::Left));
        assert!(!hand.release_is_tap());
        assert_eq!(hand.drag_to(point(14., 18.5)), Some((4., -1.5)));
        hand.anchor = None;
        assert!(!hand.owns(NativeButton::Middle));
        assert_eq!(hand.drag_to(point(13., 25.)), None);
    }

    #[test]
    fn pinned_hand_keeps_drag_ownership_until_release_even_when_cancelled() {
        let mut hand = HandTool { pinned: true, ..Default::default() };
        assert!(hand.wants_pan(NativeButton::Left, false));
        assert!(!hand.wants_pan(NativeButton::Right, false));
        hand.begin_drag(NativeButton::Left, gpui::point(gpui::px(0.), gpui::px(0.)));
        assert!(hand.cancel());
        assert!(hand.owns(NativeButton::Left));
        assert!(!hand.wants_pan(NativeButton::Left, false));
        assert_eq!(hand.drag_to(gpui::point(gpui::px(8.), gpui::px(2.))), None);
    }

    #[test]
    fn modern_hand_tool_pairs_clicks_and_never_fires_space_after_drag() {
        let mut hand = HandTool::default();
        let point = |x, y| gpui::point(px(x), px(y));
        assert_eq!(hand.drag_to(point(0., 0.)), None);
        hand.press();
        assert!(hand.release_is_tap());
        assert!(!hand.release_is_tap());
        hand.press();
        hand.begin_drag(NativeButton::Left, point(40., 80.));
        assert_eq!(hand.drag_to(point(41.5, 79.)), Some((1.5, -1.)));
        assert!(!hand.release_is_tap());
        assert_eq!(hand.drag_to(point(42., 79.)), Some((0.5, 0.)));
        hand.anchor = None;
        hand.press();
        hand.begin_drag(NativeButton::Left, point(0., 0.));
        hand.anchor = None;
        assert!(!hand.release_is_tap());
        hand.press();
        assert!(hand.release_is_tap());
    }

    #[test]
    fn repeated_resizes_preserve_authored_edges_and_accept_script_moves() {
        let rect = [7, 641, 113, 39];
        let mut layout = LayoutReference {
            window: std::rc::Weak::new(), original: rect, extent: (1280, 800), last: rect,
        };
        let mut from = layout.extent;
        for width in (860..=1280).rev().chain(860..=1280) {
            let to = (width, 800);
            layout.update(layout.last, from, to);
            from = to;
        }
        assert_eq!(layout.last, rect);
        let moved = [7, 720, 113, 39];
        layout.update(moved, from, (2560, 1600));
        assert_eq!(layout.last, [14, 1440, 226, 78]);
    }

    #[test]
    fn hud_edges_follow_window_fullscreen_and_retina_sizes() {
        let original = (1280, 800);
        for size in [(860, 600), (2560, 1440), (3840, 2160), original] {
            let left = scaled_bounds([0, 640, 311, 160], original, size);
            let right = scaled_bounds([311, 640, 969, 160], original, size);
            assert_eq!(left[0] + left[2], right[0]);
            assert_eq!(right[0] + right[2], size.0);
            assert_eq!(right[1] + right[3], size.1);
        }
    }

    #[test]
    fn session_error_preserves_causes_without_debug_frames() {
        let cause = "Could not load data\nMissing Object.ini";
        assert_eq!(visible_error(cause), cause);
        assert_eq!(visible_error(&format!("{cause}\n\nStack backtrace:\n  0: main")), cause);
    }

    #[test]
    fn gpui_activation_controls_movie_focus_from_startup_through_reactivation() {
        use crate::platform::{WindowMessageProcessor, create_platform_message_handler};
        let mut processor = WindowMessageProcessor::new(create_platform_message_handler());
        let id = winit::window::WindowId::dummy();
        for active in [true, true, false, true] {
            processor.process_event(&activation_event(id, active)).unwrap();
            assert_eq!(processor.is_active(), active);
        }
    }

    #[test]
    fn shifted_control_groups_keep_the_same_slot_when_shift_is_released_first() {
        for (slot, symbol) in ")!@#$%^&*(".chars().enumerate() {
            let key = |key: String| {
                map_gpui_keystroke(&gpui::Keystroke {
                    key,
                    ..Default::default()
                })
                .unwrap()
            };
            let down = key(symbol.to_string());
            let up = key(slot.to_string());
            assert_eq!(down, up);
            assert_eq!(
                CnCGameEngine::control_group_from_physical_number_row(&down.0),
                Some(slot as u8)
            );
        }
    }
}
