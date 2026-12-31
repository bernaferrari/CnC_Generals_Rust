//! Read-only, local-player combat observations for the web renderer.
//! Keep host coordinates (Y up), not the particle renderer's Z-up convention.
use crate::wire::{WireDamageField, WireGroundBlast, WireMissileWake, WireNuclearBurst};
use generals_main::fow_rendering::PresentationFowGrid;
use generals_main::game_logic::host_toxin_tractor::{
    AnthraxFieldTier, HostToxinTractorRegistry, TOXIN_MED_FIELD_TICK_FRAMES,
};
use generals_main::game_logic::{CombatParticleKind, GameLogic};
use generals_main::presentation_frame::{
    PresentationFrame, PresentationProjectile, PresentationTerrainMotion,
};
use generals_sim::combat::neutron_missile::is_neutron_missile_flight_template;
use generals_sim::damage::DeathOutcome;
use generals_sim::environment::atmosphere::{BREEZE_SPEED, prevailing};
use generals_sim::special_power_strikes::{
    HostSpecialPowerStrikeRegistry as Strikes, HostStrikePhase, HostSuperweaponKind as Kind,
    NUKE_RADIATION_DAMAGE_PER_TICK, NUKE_RADIATION_RADIUS, NUKE_RADIATION_TICK_INTERVAL_FRAMES,
    SCUD_STORM_MISSILE_OBJECT, neutron_front, toxin_field_death_type_for_template,
};
use glam::Vec3;
use std::collections::HashSet;

/// Combat observations owned by one published frame. Projection must not
/// revisit the match's strike, flight or landscape registries.
pub(crate) struct CombatFrame {
    pub(crate) exhaust: HashSet<u32>,
    pub(crate) nuclear_bursts: Vec<WireNuclearBurst>,
    pub(crate) damage_fields: Vec<WireDamageField>,
    pub(crate) contamination: Vec<[f32; 7]>,
    pub(crate) ground_blasts: Vec<WireGroundBlast>,
}

impl CombatFrame {
    pub(crate) fn capture(frame: &PresentationFrame, world: &GameLogic) -> Self {
        let seen = |p| visible(frame, p);
        let now = frame.frame.0;
        let strikes = world.special_power_strikes();
        Self {
            exhaust: suppressed_exhaust_ids(frame, world),
            nuclear_bursts: nuclear_bursts(strikes, now, &seen),
            damage_fields: damage_fields(world, now, &seen),
            contamination: visible_contamination(world, &seen),
            ground_blasts: ground_blasts(strikes, now, &seen),
        }
    }
}

/// FXList.cpp admits effects at clear local-player cells. Host ground is X/Z.
pub(crate) fn visible(frame: &PresentationFrame, p: Vec3) -> bool {
    p.is_finite()
        && (frame.fow_shell_bypass
            || frame.visibility.fow_grid.state_at_world_xy(p.x, p.z)
                == PresentationFowGrid::CELL_VISIBLE)
}

/// The landscape uses X/Y for map coordinates while the wire scene is Y up.
/// Filter before serialization so the field can never reveal shrouded cells.
fn visible_contamination(world: &GameLogic, seen: &impl Fn(Vec3) -> bool) -> Vec<[f32; 7]> {
    world
        .ground_contamination()
        .filter(|(p, _)| seen(Vec3::new(p.x, 0.0, p.y)))
        .map(|(p, c)| [p.x, p.y, c.fallout, c.gas, c.dissolved, c.water, c.saturation()])
        .collect()
}

/// Main's strike_missile_flights uses a generic DeathExplosion every fifth
/// tick to mark SCUD exhaust. The web client has a continuous wake instead.
/// Ground contact clears the flight state before the actual blast effects.
fn suppressed_exhaust_ids(frame: &PresentationFrame, world: &GameLogic) -> HashSet<u32> {
    // CombatParticleRegistry binds exhaust to the projectile via target_object.
    let hidden: HashSet<_> = frame
        .effects.projectiles
        .iter()
        .filter(|p| p.model_hidden)
        .map(|p| p.id)
        .collect();
    frame
        .effects.particle_systems
        .iter()
        .filter(|p| match p.kind {
            CombatParticleKind::ProjectileExhaust => {
                p.target_object.is_some_and(|id| hidden.contains(&id))
            }
            CombatParticleKind::DeathExplosion => {
                p.template_name == p.kind.template_name()
                    && p.spawned_frame % 5 == 0
                    && p.source_object
                        .and_then(|id| world.host_object(id))
                        .is_some_and(|o| o.aircraft.flights.scud_storm_missile_flight.is_some())
            }
            _ => false,
        })
        .map(|p| p.id)
        .collect()
}

pub fn wind_xz(motion: PresentationTerrainMotion) -> Option<[f32; 2]> {
    // The presentation breeze already includes the current weather's gale.
    let b = motion.breeze?;
    let air = prevailing(
        motion.frame,
        b.direction.into(),
        b.lean,
        b.intensity,
        b.period.max(1) as u32,
    ) * BREEZE_SPEED;
    air.is_finite().then(|| air.to_array())
}

fn nuclear_bursts(
    strikes: &Strikes,
    now: u32,
    seen: &impl Fn(Vec3) -> bool,
) -> Vec<WireNuclearBurst> {
    strikes
        .neutron_slow_death_fields()
        .iter()
        .zip(strikes.neutron_slow_death_meta())
        .filter_map(|(state, meta)| {
            let elapsed_ticks = now.checked_sub(state.activation_frame)?;
            if !state.is_active() || !seen(meta.position) {
                return None;
            }
            let (front_radius, front_strength) = neutron_front(elapsed_ticks as f32);
            Some(WireNuclearBurst {
                id: meta.id,
                center: meta.position.to_array(),
                elapsed_ticks,
                lifetime_ticks: state
                    .destruction_frame()
                    .saturating_sub(state.activation_frame),
                front_radius,
                front_strength,
            })
        })
        .collect()
}

fn damage_fields(
    world: &GameLogic,
    now: u32,
    seen: &impl Fn(Vec3) -> bool,
) -> Vec<WireDamageField> {
    let strikes = world.special_power_strikes();
    let mut fields = registered_fields(strikes, world.toxin_tractor_registry(), now, seen);
    // Tactical registries are internal to Main. Their bound field objects carry
    // the lifetime deadline and disappear immediately on hazard cleanup.
    for o in world.host_objects().registered_values() {
        if !o.effects.area_effect.nuke_radiation_field || !o.is_alive() {
            continue;
        }
        let Some(deadline) = o.effects.area_effect.nuke_radiation_field_expires_frame else {
            continue;
        };
        let position = o.get_position();
        if !seen(position)
            || strikes
                .radiation_fields()
                .iter()
                .any(|f| f.object_id == Some(o.id))
        {
            continue;
        }
        if let Some(field) = tactical_radiation(o.id.0, &o.identity.template_name, position, deadline, now) {
            fields.push(field);
        }
    }
    fields
}

fn tactical_radiation(
    id: u32,
    template: &str,
    center: Vec3,
    expires_frame: u32,
    now: u32,
) -> Option<WireDamageField> {
    use generals_main::game_logic::{host_nuclear_tanks as tank, host_nuke_cannon as cannon};
    let (radius, damage_per_tick, tick_interval_frames, duration) =
        if template.eq_ignore_ascii_case(cannon::MEDIUM_RADIATION_FIELD_OBJECT) {
            (
                cannon::MEDIUM_RADIATION_RADIUS,
                cannon::MEDIUM_RADIATION_DAMAGE_PER_TICK,
                cannon::MEDIUM_RADIATION_TICK_INTERVAL_FRAMES,
                cannon::MEDIUM_RADIATION_DURATION_FRAMES,
            )
        } else if template.eq_ignore_ascii_case(tank::SMALL_RADIATION_FIELD_OBJECT) {
            (
                tank::SMALL_RADIATION_RADIUS,
                tank::SMALL_RADIATION_DAMAGE,
                tank::SMALL_RADIATION_TICK_FRAMES,
                tank::SMALL_RADIATION_DURATION_FRAMES,
            )
        } else {
            return None;
        };
    let spawn_frame = expires_frame.saturating_sub(duration);
    (spawn_frame..expires_frame)
        .contains(&now)
        .then_some(WireDamageField {
            id: (1_u64 << 32) | u64::from(id),
            kind: "radiation",
            toxin_tier: None,
            center: center.to_array(),
            radius,
            spawn_frame,
            expires_frame,
            damage_per_tick,
            tick_interval_frames,
            next_tick_frame: None,
        })
}

fn registered_fields(
    strikes: &Strikes,
    tractors: &HostToxinTractorRegistry,
    now: u32,
    seen: &impl Fn(Vec3) -> bool,
) -> Vec<WireDamageField> {
    let radiation = strikes
        .radiation_fields()
        .iter()
        .filter(|f| f.spawn_frame <= now && !f.is_expired(now) && seen(f.position))
        .map(|f| WireDamageField {
            id: f.id.into(),
            kind: "radiation",
            toxin_tier: None,
            center: f.position.to_array(),
            radius: NUKE_RADIATION_RADIUS,
            spawn_frame: f.spawn_frame,
            expires_frame: f.expires_frame,
            damage_per_tick: NUKE_RADIATION_DAMAGE_PER_TICK,
            tick_interval_frames: NUKE_RADIATION_TICK_INTERVAL_FRAMES,
            next_tick_frame: Some(f.next_tick_frame),
        });
    let toxin = strikes
        .toxin_fields()
        .iter()
        .filter(|f| f.spawn_frame <= now && !f.is_expired(now) && seen(f.position))
        .map(|f| WireDamageField {
            id: f.id.into(),
            kind: "toxin",
            toxin_tier: match toxin_field_death_type_for_template(&f.object_template) {
                DeathOutcome::PoisonedGamma => Some("gamma"),
                DeathOutcome::PoisonedBeta => Some("anthrax"),
                _ => None,
            },
            center: f.position.to_array(),
            radius: f.radius,
            spawn_frame: f.spawn_frame,
            expires_frame: f.expires_frame,
            damage_per_tick: f.damage_per_tick,
            tick_interval_frames: f.tick_interval_frames,
            next_tick_frame: Some(f.next_tick_frame),
        });
    let spray = tractors
        .active_zones()
        .iter()
        .filter(|z| z.activate_frame <= now && !z.is_expired(now) && seen(z.position))
        .map(|z| WireDamageField {
            // Both toxin sources allocate u32 IDs independently.
            id: (1_u64 << 32) | u64::from(z.id),
            kind: "toxin",
            toxin_tier: match z.anthrax_tier {
                AnthraxFieldTier::Gamma => Some("gamma"),
                AnthraxFieldTier::Beta => Some("anthrax"),
                AnthraxFieldTier::None => None,
            },
            center: z.position.to_array(),
            radius: z.radius,
            spawn_frame: z.activate_frame,
            expires_frame: z.expires_frame,
            damage_per_tick: z.damage_per_tick,
            tick_interval_frames: TOXIN_MED_FIELD_TICK_FRAMES,
            next_tick_frame: Some(z.next_tick_frame),
        });
    radiation.chain(toxin).chain(spray).collect()
}

/// Only completed one-shot impacts and committed shells whose actual centers
/// are available. Live delivery actors can miss the target selected at queue
/// time and are deliberately excluded. Never send a future targeting plan.
fn ground_blasts(
    strikes: &Strikes,
    now: u32,
    seen: &impl Fn(Vec3) -> bool,
) -> Vec<WireGroundBlast> {
    let mut blasts = Vec::new();
    for s in strikes.strikes.values() {
        // A short window lets clients that skip a network snapshot catch up.
        let mut emit = |index: u32, center: Vec3, tick: u32| {
            if now.checked_sub(tick).is_some_and(|age| age < 12) && seen(center) {
                blasts.push(WireGroundBlast {
                    // Group each salvo's delivery indices under its strike ID.
                    id: (u64::from(s.id) << 16) | u64::from(index),
                    center: center.to_array(),
                    radius: s.kind.damage_radius(),
                    spawn_frame: tick,
                });
            }
        };
        match s.kind {
            Kind::DaisyCutter | Kind::CruiseMissile | Kind::NapalmStrike
                if s.phase == HostStrikePhase::Completed =>
            {
                emit(0, s.target_position, s.impact_frame);
            }
            Kind::ArtilleryBarrage | Kind::CarpetBomb | Kind::ScudStorm
                if s.delivery.projectiles().is_none()
                    && !s.delivery.is_carpet()
                    && !s.delivery.is_scud() =>
            {
                for &index in &s.result.committed_deliveries {
                    let i = index as usize;
                    if let (Some(&p), Some(&tick)) =
                        (s.targets.points.get(i), s.targets.shell_frames.get(i))
                    {
                        emit(index, p, tick);
                    }
                }
            }
            _ => {}
        }
    }
    blasts.sort_unstable_by_key(|b| b.id);
    blasts
}

// Match Main's gunnery::trace_motors. Its wake cache is private, so sample
// only positions actually published to this session from each logic tick.
const WAKE_TICKS: u32 = 170;
const MOST_WAKES: usize = 90;

/// Retain the visible motor size for objects outside CombatSystem and for
/// trails that outlive their owner. No physical state depends on the scale.
fn wake_scale(name: &str) -> f32 {
    let name = name.to_ascii_lowercase();
    if [
        "neutron",
        "nuclearmissile",
        "nukemissile",
        "icbm",
        "baikonur",
    ]
    .iter()
    .any(|token| name.contains(token))
    {
        3.5
    } else if name.contains("scud") || name.contains("cruise") || name.contains("tomahawk") {
        1.65
    } else {
        1.
    }
}

fn projectile_sample(p: &PresentationProjectile) -> Option<(u32, Vec3, f32)> {
    if p.model_hidden || p.exhaust_name.is_empty() {
        return None;
    }
    let exhaust = p.exhaust_name.to_ascii_lowercase();
    if exhaust == "none" || exhaust == "null" {
        return None;
    }
    let mut at = p.position;
    if exhaust.contains("tomahawk") || exhaust.contains("scud") {
        at -= p.velocity.normalize_or_zero() * 11.5;
    }
    let scale = wake_scale(&p.projectile_object_name).max(wake_scale(&exhaust));
    Some((p.id.0, at, scale))
}

#[derive(Default)]
pub struct MissileHistory {
    revision: u64,
    last_frame: u32,
    wakes: Vec<WireMissileWake>,
}

impl MissileHistory {
    pub fn observe(
        &mut self,
        revision: u64,
        frame: &PresentationFrame,
        seen: &impl Fn(Vec3) -> bool,
    ) -> Vec<WireMissileWake> {
        let missiles = frame.effects.projectiles.iter().filter_map(projectile_sample);
        // Standalone delivery actors are outside CombatSystem. Sample their
        // actual positions, never the orders or intended strike location.
        let payloads = frame
            .objects
            .iter()
            .filter(|o| {
                !o.destroyed
                    && !o.drawable_hidden
                    && !o.stealth.effectively_stealthed
                    && !o.stealth.disguised
                    && o.occupants.contained_by.is_none()
                    && o.visual.opacity.explicit_opacity > 0.
                    && (frame.fow_shell_bypass || o.vision.fow_visibility.visibility_alpha > 0.)
                    && !o.is_structure
                    && o.motion.velocity.length_squared() > 0.
                    && (o
                        .template_name
                        .eq_ignore_ascii_case("A10ThunderboltMissile")
                        || o.template_name
                            .eq_ignore_ascii_case(SCUD_STORM_MISSILE_OBJECT)
                        || is_neutron_missile_flight_template(&o.template_name))
            })
            .map(|o| (o.id.0, o.position, wake_scale(&o.template_name)));
        self.sample(revision, frame.frame.0, missiles.chain(payloads), seen)
    }

    fn sample(
        &mut self,
        revision: u64,
        now: u32,
        missiles: impl Iterator<Item = (u32, Vec3, f32)>,
        seen: &impl Fn(Vec3) -> bool,
    ) -> Vec<WireMissileWake> {
        if revision != self.revision || now < self.last_frame {
            self.wakes.clear();
        }
        self.revision = revision;
        self.last_frame = now;
        for wake in &mut self.wakes {
            // Keep a contiguous visible suffix. Joining across a fogged gap
            // would draw a chord through unseen terrain.
            let hidden = wake.points.iter().rposition(|&(x, y, z, tick)| {
                now - tick >= WAKE_TICKS || !seen(Vec3::new(x, y, z))
            });
            if let Some(i) = hidden {
                wake.points.drain(..=i);
            }
        }
        self.wakes.retain(|w| !w.points.is_empty());
        for (id, at, scale) in missiles {
            if !seen(at) {
                self.wakes.retain(|w| w.id != id);
                continue;
            }
            let point = (at.x, at.y, at.z, now);
            if let Some(wake) = self.wakes.iter_mut().find(|w| w.id == id) {
                if wake.points.last().is_none_or(|&(x, y, z, tick)| {
                    tick < now && at.distance_squared(Vec3::new(x, y, z)) > 0.25
                }) {
                    wake.points.push(point);
                }
            } else if self.wakes.len() < MOST_WAKES {
                self.wakes.push(WireMissileWake {
                    id,
                    scale,
                    points: vec![point],
                });
            }
        }
        self.wakes
            .iter()
            .filter(|w| w.points.len() > 1)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_main::game_logic::{ObjectId, Team};
    use serde_json::json;

    #[test]
    fn captured_combat_keeps_only_visible_fields_after_the_match_changes() {
        use generals_main::parallel_harness::{HeadlessSkirmish, SharedSkirmishAssets};

        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let assets = SharedSkirmishAssets::load_retail().unwrap();
                let mut game = HeadlessSkirmish::start(&assets, 42).unwrap();
                game.advance();
                let source = game.owned_ids(0, "AmericaCommandCenter")[0];
                let now = game.frame();
                let clear = Vec3::new(105., 7., 205.);
                let fog = clear + 10. * Vec3::Z;
                let hidden = clear + 20. * Vec3::Z;
                let strikes = game.scenario_logic_mut().special_power_strikes_mut();
                let id = strikes.spawn_radiation_field(source, Team::USA, clear, now, 1);
                strikes.spawn_toxin_field(source, Team::USA, fog, now, 2);
                strikes.spawn_toxin_field(source, Team::USA, hidden, now, 3);

                let mut frame = game.build_presentation_frame(0).unwrap();
                frame.fow_shell_bypass = false;
                frame.visibility.fow_grid = PresentationFowGrid {
                    width: 1,
                    height: 3,
                    world_origin_xy: [100., 200.],
                    cell_size: 10.,
                    cells: [
                        PresentationFowGrid::CELL_VISIBLE,
                        PresentationFowGrid::CELL_EXPLORED,
                        PresentationFowGrid::CELL_HIDDEN,
                    ]
                    .into(),
                    active: true,
                };
                let captured = CombatFrame::capture(&frame, game.logic());
                frame.fow_shell_bypass = true;
                assert!(!visible(&frame, Vec3::NAN));
                let all = CombatFrame::capture(&frame, game.logic());
                assert_eq!(all.damage_fields.len(), 3);

                *game.scenario_logic_mut().special_power_strikes_mut() = Strikes::new();
                let next = game.build_presentation_frame(0).unwrap();
                assert!(CombatFrame::capture(&next, game.logic()).damage_fields.is_empty());
                drop(game);

                assert_eq!(captured.damage_fields.len(), 1);
                let field = &captured.damage_fields[0];
                assert_eq!((field.id, field.kind), (u64::from(id), "radiation"));
                assert_eq!(field.center, clear.to_array());
                assert_eq!(field.next_tick_frame, Some(now));
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn nuclear_front_tracks_the_host_clock_and_visibility() {
        let mut strikes = Strikes::new();
        let center = Vec3::new(11., 23., 145.);
        let id = strikes.spawn_neutron_slow_death_field_with_dispatch(
            ObjectId(9),
            Team::China,
            center,
            300,
            1,
            &mut |_, _, _, _, _, _| true,
        );
        assert!(nuclear_bursts(&strikes, 299, &|_| true).is_empty());
        assert!(nuclear_bursts(&strikes, 305, &|_| false).is_empty());
        let bursts = nuclear_bursts(&strikes, 305, &|p| p == center);
        assert_eq!(bursts.len(), 1);
        let burst = &bursts[0];
        assert_eq!(burst.id, id);
        assert_eq!(burst.center, [11., 23., 145.]);
        assert_eq!(burst.elapsed_ticks, 5);
        assert_eq!(
            (burst.front_radius, burst.front_strength),
            neutron_front(5.)
        );
        assert_eq!(json!(burst)["lifetimeTicks"], 105);
        strikes.neutron_slow_death_fields[0].done = true;
        assert!(nuclear_bursts(&strikes, 406, &|_| true).is_empty());
    }

    #[test]
    fn zones_keep_their_independent_radii_and_expire_on_the_host_tick() {
        let mut strikes = Strikes::new();
        let mut tractors = HostToxinTractorRegistry::new();
        tractors.spawn_medium_field(
            ObjectId(12),
            Team::GLA,
            Vec3::ZERO,
            11,
            AnthraxFieldTier::Gamma,
        );
        strikes.spawn_radiation_field(ObjectId(7), Team::China, Vec3::Z, 10, 1);
        strikes.spawn_toxin_field(ObjectId(8), Team::China, Vec3::X, 11, 2);
        strikes.toxin_fields[0].radius = 42.;
        assert!(registered_fields(&strikes, &tractors, 9, &|_| true).is_empty());
        let zones = registered_fields(&strikes, &tractors, 11, &|_| true);
        assert_eq!(zones.len(), 3);
        assert_eq!(
            (zones[0].kind, zones[0].radius),
            ("radiation", NUKE_RADIATION_RADIUS)
        );
        assert_eq!((zones[1].kind, zones[1].radius), ("toxin", 42.));
        assert_eq!(zones[0].damage_per_tick, 25.);
        assert_eq!(zones[0].tick_interval_frames, 23);
        assert_eq!(zones[0].next_tick_frame, Some(10));
        assert_eq!(zones[1].tick_interval_frames, 15);
        assert_eq!(zones[2].tick_interval_frames, 15);
        assert_eq!(zones[1].toxin_tier, Some("anthrax"));
        assert_eq!(json!(zones[2])["toxinTier"], "gamma");
        assert_ne!(zones[1].id, zones[2].id);
        assert_eq!(
            registered_fields(&strikes, &tractors, 11, &|p| p.x > 0.).len(),
            1
        );
        assert!(
            registered_fields(&strikes, &tractors, zones[1].expires_frame, &|p| p.x > 0.)
                .is_empty()
        );
    }

    #[test]
    fn tactical_fields_use_their_bound_deadlines_and_distinct_sizes() {
        let at = Vec3::new(15., 5., 120.);
        let medium = tactical_radiation(3, "RadiationFieldMedium", at, 950, 50).unwrap();
        assert_eq!(medium.center, at.to_array());
        assert_eq!((medium.radius, medium.damage_per_tick), (50., 15.));
        assert_eq!((medium.spawn_frame, medium.tick_interval_frames), (50, 23));
        assert!(json!(medium).get("nextTickFrame").is_none());
        let small = tactical_radiation(5, "RadiationFieldSmall", at, 125, 50).unwrap();
        assert_eq!(
            (small.radius, small.damage_per_tick, small.spawn_frame),
            (15., 5., 50)
        );
        assert!(tactical_radiation(5, "RadiationFieldSmall", at, 125, 125).is_none());
        assert!(tactical_radiation(3, "NukeRadiationFieldWeapon", at, 950, 50).is_none());
    }

    #[test]
    fn only_committed_visible_shells_have_an_impact() {
        let mut strikes = Strikes::new();
        let id = strikes.queue(
            Kind::ArtilleryBarrage,
            ObjectId(1),
            Team::China,
            Vec3::ZERO,
            1,
        );
        let s = strikes.strikes.get_mut(&id).unwrap();
        s.targets.points = vec![Vec3::X, Vec3::Z, Vec3::Y];
        s.targets.shell_frames = vec![30, 30, 31];
        s.result.committed_deliveries = vec![0, 2];
        assert!(ground_blasts(&strikes, 30, &|_| false).is_empty());
        let blasts = ground_blasts(&strikes, 30, &|_| true);
        assert_eq!(blasts.len(), 1);
        assert_eq!(blasts[0].center, Vec3::X.to_array());
        assert_eq!(blasts[0].radius, Kind::ArtilleryBarrage.damage_radius());
        let both = ground_blasts(&strikes, 31, &|_| true);
        assert_eq!(both.len(), 2);
        assert_ne!(both[0].id, both[1].id);
        assert!(ground_blasts(&strikes, 43, &|_| true).is_empty());
        strikes.strikes.get_mut(&id).unwrap().delivery = generals_sim::special_power_strikes::StrikeDelivery::Artillery(Vec::new());
        assert!(ground_blasts(&strikes, 31, &|_| true).is_empty());
    }

    #[test]
    fn a_hidden_rocket_has_no_wake_until_its_drawable_is_revealed() {
        let mut missile = PresentationProjectile {
            driver: Default::default(),
            id: ObjectId(7),
            position: Vec3::new(42., 11., 18.),
            velocity: Vec3::X * 3.,
            target_position: Vec3::ZERO,
            shooter_id: ObjectId(2),
            target_id: None,
            damage: 10.,
            lifetime: 0.,
            max_lifetime: 30.,
            is_homing: true,
            projectile_object_name: "TomahawkMissile".into(),
            model_key: String::new(),
            model_hidden: true,
            exhaust_name: "TomahawkExhaust".into(),
        };
        assert_eq!(projectile_sample(&missile), None);
        missile.model_hidden = false;
        assert_eq!(
            projectile_sample(&missile),
            Some((7, Vec3::new(30.5, 11., 18.), 1.65))
        );
        missile.exhaust_name = "None".into();
        assert_eq!(projectile_sample(&missile), None);
    }

    #[test]
    fn missile_wakes_are_pause_safe_and_do_not_cross_fog_or_world_changes() {
        let mut h = MissileHistory::default();
        let sample =
            |x| std::iter::once((13, Vec3::new(x, 23., 45.), wake_scale("NeutronMissile")));
        assert_eq!(wake_scale("ScudStormMissile"), 1.65);
        assert_eq!(wake_scale("A10ThunderboltMissile"), 1.);
        let seen = |p: Vec3| p.x >= 0.;
        assert!(h.sample(1, 10, sample(1.), &seen).is_empty());
        assert!(h.sample(1, 10, sample(3.), &seen).is_empty());
        let wakes = h.sample(1, 11, sample(4.), &seen);
        assert_eq!(
            json!(wakes),
            json!([{"id": 13, "scale":3.5, "points": [[1.,23.,45.,10], [4.,23.,45.,11]]}])
        );
        assert!(h.sample(1, 12, sample(-1.), &seen).is_empty());
        assert!(h.sample(1, 13, sample(5.), &seen).is_empty());
        assert!(h.sample(2, 14, sample(6.), &seen).is_empty());
        assert!(h.sample(2, 1, sample(7.), &seen).is_empty());
        assert_eq!(h.sample(2, 2, sample(9.), &seen).len(), 1);
        assert_eq!(h.sample(2, 3, std::iter::empty(), &seen).len(), 1);
        assert!(
            h.sample(2, 2 + WAKE_TICKS, std::iter::empty(), &seen)
                .is_empty()
        );
    }

    #[test]
    fn wind_uses_velocity_units_and_observes_absent_breeze() {
        assert!(wind_xz(Default::default()).is_none());
        let motion: PresentationTerrainMotion = serde_json::from_value(json!({
            "paused": true, "frame": 30, "gravity": -1.,
            "breeze": {"version":1,"lean":0.25,"intensity":0.,"direction":[0.,-1.],"randomness":0.,"period":30}
        })).unwrap();
        let wind = wind_xz(motion).unwrap();
        assert_eq!(wind[0], 0.);
        assert!((wind[1] + (0.75 + 0.25_f32.sin()) * BREEZE_SPEED).abs() < 0.001);
    }
}
