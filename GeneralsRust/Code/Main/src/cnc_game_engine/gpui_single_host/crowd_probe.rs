//! Opt-in crowd benchmark probe, deterministic state digests, and budget reporting.
use super::*;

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
pub(super) struct CrowdDigest {
    pub(super) logic_frame: u32,
    pub(super) unit_count: usize,
    rng_words: [u32; 6],
    pub(super) hash: u64,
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

pub(super) fn crowd_battle_digest_from_engine(engine: &CnCGameEngine) -> CrowdDigest {
    let logic = engine.host_game_logic();
    let logic_frame = logic.get_frame();
    let rng_words = logic.timing.logic_random.seed_words();
    let objects = logic.host_objects();
    let mut units = Vec::with_capacity(objects.registered_len());
    for object in objects.registered_values() {
        units.push(CrowdDigestUnit::from_raw(
            object.id.0,
            object.get_position(),
            object.get_orientation(),
            object.active_body_ledger.health.current,
            object.is_alive(),
        ));
    }
    let digest = compute_crowd_digest(logic_frame, rng_words, &mut units);
    // Opt-in checkpoint detail for locating the first divergent object
    // across frame rates. No formatting or additional sorting in play.
    if log::log_enabled!(target: "crowd_state", log::Level::Trace) {
        for unit in &units {
            log::trace!(target: "crowd_state", "tick={logic_frame} {unit:?}");
        }
    }
    digest
}

fn crowd_probe_next_checkpoint(frame: u32) -> u32 {
    (frame / CROWD_DIGEST_CHECKPOINT_INTERVAL)
        .saturating_add(1)
        .saturating_mul(CROWD_DIGEST_CHECKPOINT_INTERVAL)
}

pub(super) struct CrowdProbeState {
    status_path: std::path::PathBuf,
    pub(super) active: bool,
    sequence: u32,
    fixture: String,
    failure: Option<String>,
    pub(super) auto_trigger: Option<(u32, String)>,
    pub(super) next_checkpoint_frame: u32,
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
pub(super) fn frame_timings_from_present_ms(present_ms: f32) -> FramePassTimings {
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
    pub(super) fn new(status_path: std::path::PathBuf) -> Self {
        let auto_trigger = std::env::var("GENERALS_CROWD_AUTO_TRIGGER")
            .ok()
            .and_then(|raw| parse_crowd_auto_trigger(&raw));
        Self {
            status_path,
            sequence: 0,
            fixture: std::env::var("GENERALS_CROWD_WORKLOAD").ok().unwrap_or_else(|| {
                for (key, name) in [("GENERALS_SHORE_PROBE", "shore"), ("GENERALS_TOWN_PROBE", "town"),
                                    ("GENERALS_MEADOW_PROBE", "meadow")] {
                    if std::env::var_os(key).is_some() { return name.into(); }
                }
                String::new()
            }),
            failure: None,
            active: false,
            auto_trigger,
            next_checkpoint_frame: 0,
            last_status_suffix: String::new(),
        }
    }

    // Only the private local benchmark host owns a probe. Retire the
    // previous world through the same checked boundary as the game menu.
    pub(super) fn next_match(&mut self, engine: &mut CnCGameEngine, request: &str) {
        if let Err(error) = self.begin_match(engine, request) {
            self.failure = Some(error.replace(['\n', '\r'], " "));
        }
    }

    fn begin_match(&mut self, engine: &mut CnCGameEngine, request: &str) -> Result<(), String> {
        let [seq, map, fixture, tick] = request.split('|').collect::<Vec<_>>()
            .try_into().map_err(|_| "invalid benchmark request")?;
        let seq = seq.parse::<u32>().map_err(|_| "invalid benchmark sequence")?;
        let tick = tick.parse::<u32>().map_err(|_| "invalid trigger frame")?;
        if self.sequence.checked_add(1) != Some(seq)
            || !matches!(map, "Heartland Shield" | "Lone Eagle" | "Heartland")
            || !crowd_probe_allowed(engine)
        {
            return Err("benchmark restart requires a local skirmish and the next sequence".into());
        }
        let trigger = match fixture {
            "scene" => None,
            "crowd" => Some("probe_skirmish_crowd"),
            "nuclear" | "shore" | "town" | "meadow" | "forest" => Some("probe_nuclear_crowd"),
            "extreme" | "march" | "chain" | "battle" | "idle" => Some("probe_extreme_crowd"),
            _ => return Err("unknown benchmark fixture".into()),
        };
        engine.sync_sim_worker()?;
        engine.simulation.observe_sim_frame = None;
        engine.return_to_main_menu_after_match()?;
        engine.host.last_gameplay_cmd.clear();
        self.active = false;
        self.next_checkpoint_frame = 0;
        self.last_status_suffix.clear();
        self.auto_trigger = trigger.map(|command| (tick, command.to_owned()));
        self.fixture = fixture.to_owned();
        self.sequence = seq;
        engine.apply_runtime_host_command(&format!(
            "queue_new_game|mode=skirmish|faction=USA|map=Maps/{map}/{map}.map"
        ))
    }

    pub(super) fn activate(&mut self, digest: CrowdDigest) {
        self.active = true;
        self.record_digest(digest, true);
    }

    pub(super) fn record_digest(&mut self, digest: CrowdDigest, advance_checkpoint: bool) {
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

    /// A terminal frame failure stops the status pump. Wake a waiting
    /// benchmark even when the first match never reached InGame.
    pub(super) fn report_frame_failure(&self, error: &str) {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&self.status_path) {
            let _ = writeln!(file, "probe_error={}", error.replace(['\n', '\r'], " "));
        }
    }

    pub(super) fn append_status(&self, budget: Option<&BudgetReport>) {
        let suffix = self.format_status_suffix(budget);

        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .append(true)
            .open(&self.status_path)
        {
            if let Some(error) = &self.failure {
                let _ = writeln!(file, "probe_error={error}");
            }
            let _ = file.write_all(suffix.as_bytes());
            // Publish last so a poll cannot admit a stale or partial match.
            let _ = writeln!(file, "probe_sequence={}", self.sequence);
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

pub(super) fn crowd_probe_allowed(engine: &CnCGameEngine) -> bool {
    use crate::game_logic::GameMode;
    engine.presentation_or_live_game_mode() == GameMode::Skirmish
        && engine.live_multiplayer.is_none()
        && !engine.presentation_or_boot_in_replay_game()
}

pub(super) fn crowd_probe(engine: &mut CnCGameEngine, command: &str, probe: &CrowdProbeState) -> String {
    if std::env::var_os("GENERALS_CROWD_PROBE").is_none() {
        return "crowd_probe_disabled".into();
    }
    let fixture = probe.fixture.as_str();
    let workload = match fixture {
        "idle" | "march" | "battle" | "chain" | "forest" => fixture,
        _ => "",
    };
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
        let origin = world.view.session_view.target;
        if workload == "idle" {
            // Populate real free cells, with no movement orders or synthetic
            // sleep flags. Failure to admit every unit invalidates the sample.
            let mut sites = Vec::with_capacity(10_000);
            'rows: for y in 0..grid.height() {
                for x in 0..grid.width() {
                    let cell = crate::game_logic::pathfinding::GridPos::new(x, y);
                    if !grid.in_logical_extent(cell) || grid.is_blocked(cell)
                        || grid.cell_type(cell) != generals_sim::pathfinding::PathfindCellType::Clear
                    {
                        continue;
                    }
                    let mut at = grid.origin() + glam::Vec3::new(x as f32 + 0.5, 0., y as f32 + 0.5) * grid.grid_size();
                    at.y = world.raw_terrain_ground_height_at(at);
                    sites.push(at);
                    if sites.len() == 10_000 { break 'rows; }
                }
            }
            for &at in &sites {
                if !matches!(world.create_object_for_player_with_effects_checked(
                    "AmericaInfantryRanger", player, at, None, effects,
                ), Ok(Some(_))) {
                    return "crowd_rejected_idle_unit".into();
                }
            }
            return format!("crowd_ready:{}:0:idle", sites.len());
        }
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
        world.view.session_view.target = center;
        // Isolate track contact and moving foliage from weapon effects.
        if !extreme && nuclear && fixture == "meadow" {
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
        let (rows, columns, ranks, front, dx, dz, lane) = if workload == "march" {
            (50, 20, 0, 42., 8., 6., 0.)
        } else if workload == "battle" {
            (25, 20, 0, 42., 8., 9., 0.)
        } else if extreme {
            (28, 18, 4, 54., 8., 9., 146.)
        } else if nuclear {
            (16, 8, 3, 66., 12., 14., 133.)
        } else {
            (16, 4, 0, 78., 15., 14., 0.)
        };
        let mut units = Vec::with_capacity(2 * (rows * columns + 2 * ranks));
        let mut launches = 0;
        let second_owner = if workload == "march" { player } else { enemy };
        for (owner, side) in [(player, -1.), (second_owner, 1.)] {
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
                        let launch = if workload == "chain" {
                            rank < if owner == player { 3 } else { 2 }
                        } else {
                            owner == player && fire && flank < 0.
                        };
                        if launch {
                            let mut target = center;
                            if extreme {
                                target.z += (rank as f32 - 1.) * 94.;
                                target.x += [42., 0., -42.][rank];
                                if workload == "chain" {
                                    target.z += flank * 19.;
                                    target.x += side * 25.;
                                }
                                target.y = world.raw_terrain_ground_height_at(target);
                            }
                            // Optional shoreline replay. Keep the formations on clear
                            // ground and aim the single strike at nearby exposed water.
                            if workload == "forest" {
                                #[cfg(feature = "game_client")]
                                {
                                    // Pick the densest grove, breaking ties in stable map order.
                                    let Some(stand) = effects.terrain.as_deref_mut().and_then(|t| t.simulation_trees()) else {
                                        return "crowd_no_tree_stand".into();
                                    };
                                    let mut groves = std::collections::BTreeMap::new();
                                    for tree in stand.trees() {
                                        let p = tree.location;
                                        let key = ((p.x / 80.).floor() as i32, (p.y / 80.).floor() as i32);
                                        let group = groves.entry(key).or_insert((0u32, glam::Vec3::ZERO));
                                        group.0 += 1;
                                        group.1 += glam::Vec3::new(p.x, p.z, p.y);
                                    }
                                    let Some((count, sum)) = groves.into_values().max_by_key(|g| g.0) else {
                                        return "crowd_no_forest".into();
                                    };
                                    target = sum / count as f32;
                                    target.y = world.raw_terrain_ground_height_at(target);
                                }
                                #[cfg(not(feature = "game_client"))]
                                return "crowd_no_tree_stand".into();
                            } else if !extreme && fixture == "shore" {
                                let shore = (1..=180).find_map(|r| (0..128).find_map(|i| {
                                    let dir = glam::Vec2::from_angle(i as f32 * std::f32::consts::TAU / 128.);
                                    let p = center + glam::Vec3::new(dir.x, 0., dir.y) * (r as f32 * 10.);
                                    let grid = &world.pathfinding_system.grid;
                                    if !grid.in_logical_extent(grid.world_to_grid(p)) { return None; }
                                    let level = world.water_surface_at(p)?;
                                    (level > world.terrain_height_at(p)? + 1.).then_some(p.with_y(level))
                                }));
                                let Some(wet) = shore else { return "crowd_no_shore".into() };
                                target = wet;
                            } else if !extreme && fixture == "town" {
                                // Prefer a tall civilian building with a real collapse module.
                                // The original missile, damage path and simulation clock drive the fall.
                                let building = world.host_objects().registered_values()
                                    .filter(|o| o.is_alive() && o.is_kind_of(crate::game_logic::KindOf::Structure)
                                        && o.team == crate::game_logic::Team::Neutral && o.geometry_info().height >= 12.)
                                    .min_by_key(|o| (o.display.collapse.structure_collapse_data.is_none(),
                                        (o.get_position().distance(center) / o.geometry_info().height) as u32, o.id.0))
                                    .map(|o| o.get_position());
                                let Some(at) = building else { return "crowd_no_town".into() };
                                target = at;
                            }
                            if !extreme && target != center {
                                // A remote target can lie outside the staging army's sight.
                                if let Ok(mut shroud) = world.services.world_services.shroud().lock() {
                                    let _ = shroud.reveal_map_for_player_permanently(player);
                                }
                                world.view.session_view.target = target;
                                log::info!("Strike probe: impact {target:?}, staged at {center:?}");
                            }
                            // Start at the normal dive waypoint. A ground tank has no silo
                            // launch bone and otherwise detonates the round at its feet.
                            use generals_sim::combat::neutron_missile::NEUTRON_TARGET_FROM_ABOVE;
                            let drop_at = glam::Vec3::new(target.x, target.y.max(0.) + NEUTRON_TARGET_FROM_ABOVE, target.z);
                            let Some(missile) = world.execute_ocl_fire_weapon_with_effects(
                                "SUPERWEAPON_NeutronMissile", id, drop_at, target, effects,
                            ) else { return "crowd_rejected_nuke".into() };
                            // An in-progress dive has already passed the launch loft.
                            // Its elapsed clock uses wrapping frame arithmetic, including
                            // when this probe starts before the end of the loft window.
                            let launch = world.get_frame().wrapping_sub(
                                generals_sim::combat::neutron_missile::NEUTRON_SPECIAL_SPEED_TIME_FRAMES + 1,
                            );
                            let Some((_, flight)) = world.objects.object_and_neutron_missile_flight_mut(missile)
                            else { return "crowd_missing_flight".into() };
                            flight.phase = generals_sim::combat::neutron_missile::NeutronMissileFlightPhase::AttackDive;
                            flight.reached_intermediate = true;
                            flight.no_turn_dist_left = 0.;
                            flight.launch_frame = launch;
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
        let expected = match workload {
            "chain" => 10,
            "march" | "battle" => 0,
            _ if extreme => 3,
            _ => usize::from(nuclear),
        };
        if launches != expected { return format!("crowd_incomplete_strikes:{launches}"); }
        let ordered = units
            .iter()
            .filter(|&&(id, goal)| {
                world
                    .unit_command_attack_move_to_with_effects(id, goal, effects)
                    .unwrap_or(false)
            })
            .count();
        let mut result = format!("crowd_ready:{}:{ordered}", units.len());
        if !workload.is_empty() {
            result.push(':');
            result.push_str(workload);
        }
        result
    });
    if result.starts_with("crowd_ready:") && engine.set_native_camera_transform().is_err() {
        return "crowd_camera_error".into();
    }
    result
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
}
