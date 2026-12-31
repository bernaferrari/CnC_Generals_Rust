//! Deterministic golden-frame capture (renderer plan R0, "Golden-R").
//!
//! Enabled by `GENERALS_GOLDEN_CAPTURE=<out.png>`. The engine runs normally
//! until the logic frame reaches `GENERALS_GOLDEN_LOGIC_FRAME` (default 90).
//! From then on logic and client updates stop, the WW3D clock is pinned to
//! that logic frame's time, and after `GENERALS_GOLDEN_SETTLE_FRAMES` frozen
//! presents (default 4) the next present is captured to `<out.png>`. The last
//! frame's counters go to `<out>.stats.txt`, then the engine exits.
//! `GENERALS_GOLDEN_VIEW=<x>,<z>[,<zoom>]` uncovers the map and looks there.
//! `GENERALS_GOLDEN_STRIKES=<weapon>@<x>,<z>@<frame>[;...]` fires real weapons
//! (`+Unit` and `-Unit*25` place some for the local player or an opponent first,
//! `move` and `attack` order all local units there as one group,
//! `build:Structure` sends the newest local builder to raise one,
//! `nuke` is the strategic warhead, `...FX_...` an effect list) so a capture can show a blast at any age.
//! `GENERALS_GOLDEN_STATE=menu` freezes the shell map instead of a match.
//!
//! Logic steps are capped so the freeze lands exactly on the requested frame;
//! with no input and a fixed seed the captured world state is reproducible.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// C++ `LOGICFRAMES_PER_SECOND` = 30.
const LOGIC_FRAME: Duration = Duration::from_nanos(33_333_333);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Logic advances toward the freeze frame.
    Running,
    /// Logic stopped; counting frozen presents before the capture.
    Frozen { presents: u32 },
    /// Screenshot requested; waiting for the PNG to land.
    Capturing { presents: u32 },
    /// Capture written; the engine is exiting.
    Done,
}

/// Golden capture request and progress for one engine instance.
#[derive(Debug, Clone)]
pub(crate) struct GoldenCapture {
    out: PathBuf,
    /// Freeze only in the shell (`menu`, ShellMapMD) or in a match (`ingame`).
    in_shell: bool,
    freeze_logic_frame: u32,
    settle_presents: u32,
    /// Ground position and zoom to look at, until it has been applied.
    view: Option<[f32; 3]>,
    /// First frame that must already see the scene: an impact or the freeze.
    view_needed: u32,
    /// Weapons still to be fired, by logic frame.
    strikes: Vec<Strike>,
    phase: Phase,
    pub(super) movie: Option<super::golden_movie::GoldenMovie>,
}

/// One staged weapon impact.
#[derive(Debug, Clone, PartialEq)]
struct Strike {
    weapon: String,
    at: [f32; 2],
    frame: u32,
}

/// `weapon@x,z@frame`, separated by `;`. One bad entry rejects the request.
fn parse_strikes(text: &str) -> Option<Vec<Strike>> {
    text.split(';')
        .map(|entry| {
            let mut parts = entry.trim().split('@');
            let weapon = parts.next().filter(|name| !name.is_empty())?.to_owned();
            let [x, z, _] = parse_view(parts.next()?)?;
            let frame = parts.next()?.parse().ok()?;
            parts.next().is_none().then_some(Strike { weapon, at: [x, z], frame })
        })
        .collect()
}

/// `x,z` or `x,z,zoom`.
fn parse_view(text: &str) -> Option<[f32; 3]> {
    let mut parts = text.split(',').map(|part| part.trim().parse::<f32>().ok());
    let view = [
        parts.next()??,
        parts.next()??,
        parts.next().unwrap_or(Some(1.))?,
    ];
    (parts.next().is_none() && view.iter().all(|v| v.is_finite())).then_some(view)
}

/// Ticks between moving the camera and the freeze, so the uncovered map and
/// the streamed terrain are both on screen.
const VIEW_LEAD: u32 = 45;

impl GoldenCapture {
    /// Read the request from the process environment (`None` when disabled).
    pub(crate) fn from_env() -> Option<Self> {
        let out = PathBuf::from(std::env::var_os("GENERALS_GOLDEN_CAPTURE")?);
        let number = |key: &str, default: u32| {
            std::env::var(key)
                .ok()
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(default)
        };
        let in_shell = std::env::var("GENERALS_GOLDEN_STATE")
            .is_ok_and(|state| state.trim().eq_ignore_ascii_case("menu"));
        let strikes = std::env::var("GENERALS_GOLDEN_STRIKES")
            .ok()
            .and_then(|text| parse_strikes(&text))
            .unwrap_or_default();
        let freeze_logic_frame = number("GENERALS_GOLDEN_LOGIC_FRAME", 90);
        Some(Self {
            view_needed: strikes.iter().map(|s| s.frame).min().unwrap_or(u32::MAX).min(freeze_logic_frame),
            out,
            in_shell,
            freeze_logic_frame,
            settle_presents: number("GENERALS_GOLDEN_SETTLE_FRAMES", 4),
            view: std::env::var("GENERALS_GOLDEN_VIEW").ok().and_then(|text| parse_view(&text)),
            strikes,
            phase: Phase::Running,
            movie: super::golden_movie::GoldenMovie::from_env(),
        })
    }

    /// True while the world must not advance. After the capture the engine
    /// updates again so its pending `Exiting` transition is processed.
    pub(crate) fn logic_frozen(&self) -> bool {
        matches!(self.phase, Phase::Frozen { .. } | Phase::Capturing { .. })
    }

    /// Logic steps still allowed before the freeze frame (`None` once the
    /// capture is done and the engine runs on to exit).
    pub(crate) fn remaining_logic_steps(&self, logic_frame: u32) -> Option<usize> {
        match self.phase {
            Phase::Running => Some(
                usize::try_from(self.freeze_logic_frame.saturating_sub(logic_frame))
                    .unwrap_or(usize::MAX),
            ),
            Phase::Frozen { .. } | Phase::Capturing { .. } => Some(0),
            Phase::Done => None,
        }
    }

    /// Fixed WW3D clock for the frozen frame: the logic frame's game time.
    pub(crate) fn frozen_clock(&self) -> ww3d_engine::FixedClock {
        ww3d_engine::FixedClock {
            total_time: LOGIC_FRAME * self.freeze_logic_frame,
            delta_time: Duration::ZERO,
        }
    }

    /// Freeze when the logic frame has been reached. Returns true on the
    /// transition so the caller can pin the render clock once.
    pub(crate) fn observe_logic_frame(&mut self, logic_frame: u32) -> bool {
        if self.phase == Phase::Running && logic_frame >= self.freeze_logic_frame {
            log::info!(
                "golden capture: logic frozen at frame {logic_frame} (requested {})",
                self.freeze_logic_frame
            );
            self.phase = Phase::Frozen { presents: 0 };
            return true;
        }
        false
    }

    /// Advance after one present. Returns what the engine must do next.
    pub(crate) fn after_present(&mut self) -> GoldenAction {
        match self.phase {
            Phase::Running | Phase::Done => GoldenAction::None,
            Phase::Frozen { presents } => {
                let presents = presents + 1;
                if presents >= self.settle_presents {
                    let _ = std::fs::remove_file(&self.out);
                    self.phase = Phase::Capturing { presents: 0 };
                    GoldenAction::RequestCapture(self.out.clone())
                } else {
                    self.phase = Phase::Frozen { presents };
                    GoldenAction::None
                }
            }
            Phase::Capturing { presents } => {
                if self.out.is_file() || presents > 40 {
                    self.phase = Phase::Done;
                    GoldenAction::Finish(stats_path(&self.out))
                } else {
                    self.phase = Phase::Capturing {
                        presents: presents + 1,
                    };
                    GoldenAction::None
                }
            }
        }
    }
}

impl super::CnCGameEngine {
    pub(super) fn golden_source_frame(&self) -> Option<u32> {
        let golden = self.host.golden_capture.as_ref()?;
        match (golden.in_shell, self.transition.current_state) {
            (true, super::GameState::Menu)
                if self.game_logic.isInShellGame() && self.game_logic.isInGame() =>
            {
                // Menu wakeups can skip simulation. Use the installed
                // shell map's clock so captures land on the requested tick.
                Some(self.game_logic.get_current_frame() as u32)
            }
            (false, super::GameState::InGame) => Some(self.presentation_or_boot_logic_frame()),
            _ => None,
        }
    }

    /// Fire the staged weapons whose frame has come, through the same paths a
    /// superweapon or bomb uses in play.
    fn fire_golden_strikes(&mut self, frame: u32) {
        let Some(golden) = self.host.golden_capture.as_mut().filter(|golden| !golden.strikes.is_empty())
        else {
            return;
        };
        let (due, later): (Vec<_>, Vec<_>) =
            std::mem::take(&mut golden.strikes).into_iter().partition(|strike| strike.frame <= frame);
        golden.strikes = later;
        let fired = !due.is_empty();
        for strike in due {
            let result = self.with_native_camera_effects(|world, effects| {
                let player = world.local_player_id();
                let staged = strike.weapon.strip_prefix('+').map(|name| (name, true))
                    .or_else(|| strike.weapon.strip_prefix('-').map(|name| (name, false)));
                if let Some((name, ours)) = staged {
                    let mut at = glam::Vec3::new(strike.at[0], 0., strike.at[1]);
                    at.y = world.terrain_ground_height_at(at).unwrap_or_default();
                    let owner = world.get_objects().registered_values()
                        .filter(|o| o.is_kind_of(crate::game_logic::KindOf::Structure))
                        .filter_map(|o| o.owner_player_id)
                        .filter(|&id| (Some(id) == player) == ours && world.get_player(id)
                            .is_some_and(|p| p.team != crate::game_logic::Team::Neutral))
                        .min().ok_or("no such player to own it")?;
                    // `Unit*25` is a loose crowd of them around the spot.
                    let (name, count) = name.split_once('*')
                        .and_then(|(name, n)| Some((name, n.parse::<u32>().ok()?))).unwrap_or((name, 1));
                    let mut gap = 9f32;
                    for i in 0..count {
                        let out = glam::Vec2::from_angle(i as f32 * 2.4) * (gap * (i as f32).sqrt());
                        let mut at = at + glam::Vec3::new(out.x, 0., out.y);
                        at.y = world.terrain_ground_height_at(at).unwrap_or_default();
                        let id = world.create_object_for_player_with_effects(name, owner, at, None, effects)
                            .ok_or("the unit was not created")?;
                        // Vehicles need more room than men.
                        if let Some(o) = world.host_object(id).filter(|o| !o.is_kind_of(crate::game_logic::KindOf::Infantry)) {
                            gap = gap.max(o.geometry_info().bounding_circle_radius() * 1.1);
                        }
                    }
                    return Ok(());
                }
                if strike.weapon == "move" || strike.weapon == "attack" {
                    // Order everything the local player can move, as one group.
                    let mut group: Vec<_> = world.get_objects().registered_values()
                        .filter(|o| o.owner_player_id == player && o.is_alive() && o.is_mobile()
                            && !o.is_kind_of(crate::game_logic::KindOf::Structure))
                        .map(|o| o.id).collect();
                    group.sort_unstable_by_key(|id| id.0);
                    let mut to = glam::Vec3::new(strike.at[0], 0., strike.at[1]);
                    to.y = world.terrain_ground_height_at(to).unwrap_or_default();
                    if strike.weapon == "attack" {
                        // Someone else's building at that spot is the target itself.
                        let target = world.get_objects().registered_values()
                            .filter(|o| o.owner_player_id != player && o.is_alive() && o.is_kind_of(crate::game_logic::KindOf::Structure))
                            .map(|o| (o.id, o.get_position().distance_squared(to))).filter(|(_, far)| *far < 1600.)
                            .min_by(|a, b| a.1.total_cmp(&b.1)).map(|(id, _)| id);
                        let Some(target) = target else {
                            return crate::command_executor::CommandExecutor::new(world, player.unwrap_or(0))
                                .execute_attack_move(&group, to, i32::MAX).map(|_| ()).map_err(|error| error.to_string());
                        };
                        for id in group {
                            world.unit_command_attack_with_effects(id, target, effects).map_err(|error| error.to_string())?;
                        }
                        return Ok(());
                    }
                    return crate::command_executor::CommandExecutor::new(world, player.unwrap_or(0))
                        .execute_move(&group, to).map(|_| ()).map_err(|error| error.to_string());
                }
                if strike.weapon == "bolt" {
                    world.strike_lightning_near(world.get_frame(), glam::Vec2::from(strike.at));
                    return Ok(());
                }
                if strike.weapon == "ignite" {
                    world.battle.environment.landscape.ground.burn(strike.at.into(), 1.2);
                    return Ok(());
                }
                // `drop`, or with a wish: `drop:Soldier*5`, `drop:Tank`, `drop:4000`.
                if let Some(wish) = strike.weapon.strip_prefix("drop") {
                    world.set_match_extras(game_engine::common::system::skirmish_game_info::MatchExtras { air_drops: true, reveal_last_bases: true });
                    world.stage_air_drop(glam::Vec3::new(strike.at[0], 0., strike.at[1]), wish.trim_start_matches(':'));
                    return Ok(());
                }
                // `sky:rain`, `sky:sandstorm`, `sky:dusk`.
                if let Some(name) = strike.weapon.strip_prefix("sky:") {
                    world.set_weather_state(name, 1., 0., 0.);
                    return Ok(());
                }
                if let Some(name) = strike.weapon.strip_prefix("build:") {
                    let builder = world.get_objects().registered_values()
                        .filter(|o| o.owner_player_id == player && o.is_alive() && o.is_kind_of(crate::game_logic::KindOf::Dozer))
                        .map(|o| o.id).max_by_key(|id| id.0).ok_or("no one here can build")?;
                    let mut at = glam::Vec3::new(strike.at[0], 0., strike.at[1]);
                    at.y = world.terrain_ground_height_at(at).unwrap_or_default();
                    // Slopes and trees refuse a pad: take the nearest good one.
                    let legal = |at: glam::Vec3| world.legal_build_code_at_for_builder(crate::game_logic::Team::USA, at, name, Some(builder)) == 0;
                    let at = (0..400).map(|i| {
                        let out = glam::Vec2::from_angle(i as f32 * 2.4) * (12. * (i as f32).sqrt());
                        let mut near = at + glam::Vec3::new(out.x, 0., out.y);
                        near.y = world.terrain_ground_height_at(near).unwrap_or_default();
                        near
                    }).find(|at| legal(*at)).ok_or("no level ground nearby")?;
                    eprintln!("golden capture: building {name} at {at}");
                    return match crate::command_executor::CommandExecutor::new_with_effects(world, player.unwrap_or(0), effects.reborrow())
                        .execute_build(&[builder], name, at, 0.) {
                        Ok(crate::command_system::CommandResult::Success) => Ok(()),
                        other => Err(format!("{other:?}")),
                    };
                }
                let source = world
                    .get_objects()
                    .registered_values()
                    .filter(|object| object.owner_player_id == player)
                    .map(|object| object.id)
                    .min()
                    .ok_or("the local player owns nothing to fire from")?;
                let mut at = glam::Vec3::new(strike.at[0], 0., strike.at[1]);
                at.y = world.terrain_ground_height_at(at).unwrap_or_default();
                if let Some(name) = strike.weapon.strip_prefix("power:") {
                    use crate::game_logic::special_power_strikes::HostSuperweaponKind as Kind;
                    let power = [
                        Kind::DaisyCutter, Kind::A10Strike, Kind::ScudStorm, Kind::ParticleCannon, Kind::NuclearMissile,
                        Kind::AnthraxBomb, Kind::SpectreGunship, Kind::CarpetBomb, Kind::ArtilleryBarrage, Kind::CruiseMissile,
                        Kind::NapalmStrike,
                    ].into_iter().find(|kind| kind.label() == name).and_then(Kind::command_power_for_notify)
                        .ok_or("no such power")?;
                    // The newest building of ours: a staged command center of the right side.
                    let source = world.get_objects().registered_values()
                        .filter(|o| o.owner_player_id == player && o.is_kind_of(crate::game_logic::KindOf::Structure))
                        .map(|o| o.id).max_by_key(|id| id.0).unwrap_or(source);
                    return world.queue_special_power_strike_with_effects(&power, source, at, effects)
                        .map(|_| ()).ok_or_else(|| "the power did not start".into());
                }
                if strike.weapon == "nuke" {
                    return world
                        .activate_baikonur_detonation_with_effects(source, at, effects)
                        .then_some(())
                        .ok_or_else(|| "the warhead did not detonate".into());
                }
                if strike.weapon.contains("FX_") {
                    return world
                        .dispatch_fx_list_at_host_position_with_effects(&strike.weapon, at, effects)
                        .then_some(())
                        .ok_or_else(|| "the effect list did not play".into());
                }
                world
                    .fire_owned_temporary_weapon_at(source, &strike.weapon, at, effects)
                    .map_err(|error| error.to_string())
            });
            match result {
                Ok(()) => log::info!("golden capture: fired {strike:?} at frame {frame}"),
                Err(error) => log::error!("golden capture: {strike:?} failed: {error}"),
            }
        }
        #[cfg(feature = "game_client")]
        if fired {
            // Weapons in play land inside a tick. These land between two, so
            // hand their ground contacts over before the next tick clears them.
            let mut contacts = Vec::new();
            crate::presentation_frame::WorldEnvironment::collect_impacts(
                &self.game_logic, self.game_logic.local_player_id().unwrap_or_default(), &mut contacts,
            );
            self.effects.world_environment.enqueue_impacts(contacts);
        }
    }

    /// Inspect the current capture phase without firing strikes or advancing it.
    pub(super) fn golden_frame_frozen(&self) -> bool {
        self.host.golden_capture.as_ref().is_some_and(GoldenCapture::logic_frozen)
    }

    /// Freeze the world once the golden logic frame is reached. Returns true
    /// while frozen: the caller must skip every logic/client update.
    pub(super) fn golden_logic_frozen(&mut self) -> bool {
        let source_frame = self.golden_source_frame();
        if let Some(frame) = source_frame {
            self.fire_golden_strikes(frame);
        }
        if let (Some(frame), Some(golden)) = (source_frame, self.host.golden_capture.as_mut())
            && !golden.in_shell
            && frame + VIEW_LEAD >= golden.view_needed
            && let Some([x, z, zoom]) = golden.view.take()
        {
            if let Some(player) = self.game_logic.local_player_id()
                && let Ok(mut shroud) = self.game_logic.services.world_services.shroud().lock()
            {
                let _ = shroud.reveal_map_for_player_permanently(player);
            }
            self.game_logic.view.session_view.camera.invalidate_constraints();
            self.game_logic.view.session_view.camera.camera_zoom = zoom.clamp(0.2, 4.);
            self.host_player_look_at(glam::Vec3::new(x, 0., z));
            self.apply_camera_orbit_transform();
        }
        let Some(golden) = self.host.golden_capture.as_mut() else {
            return false;
        };
        if source_frame.is_some_and(|frame| golden.observe_logic_frame(frame)) {
            self.render.ww3d.lock().set_fixed_clock(Some(golden.frozen_clock()));
        }
        golden.logic_frozen()
    }

    /// Logic steps the golden capture still allows (`None` = unlimited).
    pub(super) fn golden_remaining_logic_steps(&self) -> Option<usize> {
        self.host.golden_capture
            .as_ref()?
            .remaining_logic_steps(self.golden_source_frame()?)
    }

    /// Drive the capture after a successful present.
    pub(super) fn golden_after_present(&mut self) {
        let Some(golden) = self.host.golden_capture.as_mut() else {
            return;
        };
        match golden.after_present() {
            GoldenAction::None => {}
            GoldenAction::RequestCapture(path) => {
                log::info!("golden capture: requesting {}", path.display());
                self.render.ww3d.lock().make_screenshot(&path);
            }
            GoldenAction::Finish(stats) => {
                let line = self.render.ww3d.lock().last_frame_stats().to_string();
                if let Err(err) = std::fs::write(&stats, format!("{line}\n")) {
                    log::error!("golden capture: cannot write {}: {err}", stats.display());
                }
                log::info!("golden capture: done ({line})");
                self.request_state_change(super::GameState::Exiting);
            }
        }
    }
}

/// Engine follow-up for one golden capture step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GoldenAction {
    None,
    /// Queue a screenshot of the next present into this path.
    RequestCapture(PathBuf),
    /// Write frame counters to this path and exit.
    Finish(PathBuf),
}

fn stats_path(out: &Path) -> PathBuf {
    let mut name = out.file_stem().unwrap_or_default().to_os_string();
    name.push(".stats.txt");
    out.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture(freeze: u32, settle: u32) -> GoldenCapture {
        GoldenCapture {
            out: std::env::temp_dir().join("golden_capture_unit_never_written.png"),
            in_shell: false,
            freeze_logic_frame: freeze,
            settle_presents: settle,
            view: None,
            view_needed: freeze,
            strikes: Vec::new(),
            phase: Phase::Running,
            movie: None,
        }
    }

    #[test]
    fn views_need_two_finite_coordinates_and_allow_a_zoom() {
        assert_eq!(parse_view("120, 80"), Some([120., 80., 1.]));
        assert_eq!(parse_view("120,80,0.6"), Some([120., 80., 0.6]));
        for bad in ["", "1", "1,x", "1,2,3,4", "nan,2"] {
            assert_eq!(parse_view(bad), None, "{bad}");
        }
    }

    #[test]
    fn strikes_name_a_weapon_a_place_and_a_frame() {
        let strikes = parse_strikes("nuke@10,20@30; MOABDetonationWeapon@1.5,2@40").unwrap();
        assert_eq!(strikes[0], Strike { weapon: "nuke".into(), at: [10., 20.], frame: 30 });
        assert_eq!((strikes[1].weapon.as_str(), strikes[1].frame), ("MOABDetonationWeapon", 40));
        for bad in ["", "nuke", "nuke@1,2", "@1,2@3", "nuke@1@3", "nuke@1,2@3@4", "nuke@1,2@3;"] {
            assert_eq!(parse_strikes(bad), None, "{bad}");
        }
    }

    #[test]
    fn logic_steps_are_capped_at_the_freeze_frame() {
        let mut golden = capture(90, 2);
        assert_eq!(golden.remaining_logic_steps(86), Some(4));
        assert_eq!(golden.remaining_logic_steps(90), Some(0));
        assert!(!golden.observe_logic_frame(89));
        assert!(golden.observe_logic_frame(90));
        assert!(golden.logic_frozen());
        assert_eq!(golden.remaining_logic_steps(0), Some(0));
        assert_eq!(golden.frozen_clock().total_time, LOGIC_FRAME * 90);
        assert_eq!(golden.frozen_clock().delta_time, Duration::ZERO);
    }

    #[test]
    fn capture_is_requested_after_settle_presents_then_finishes() {
        let mut golden = capture(1, 2);
        assert_eq!(golden.after_present(), GoldenAction::None);
        golden.observe_logic_frame(1);
        assert_eq!(golden.after_present(), GoldenAction::None);
        assert!(matches!(golden.after_present(), GoldenAction::RequestCapture(_)));
        // The PNG never appears here; the capture gives up after 40 presents.
        let finish = (0..60)
            .map(|_| golden.after_present())
            .find(|action| matches!(action, GoldenAction::Finish(_)));
        assert!(matches!(finish, Some(GoldenAction::Finish(path))
            if path.to_string_lossy().ends_with("golden_capture_unit_never_written.stats.txt")));
    }
}
