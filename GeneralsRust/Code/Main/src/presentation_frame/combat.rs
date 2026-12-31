//! Freeze completed combat observations on the same match and tick as command offers.
//! Ground positions use X/Z. Only the native particle adapter uses Z-up coordinates.

use super::{CommandFrame, PresentationFrame};
use crate::fow_rendering::PresentationFowGrid;
use crate::game_logic::host_toxin_tractor::{
    AnthraxFieldTier, HostToxinTractorRegistry, TOXIN_MED_FIELD_TICK_FRAMES,
};
use crate::game_logic::{CombatParticleKind, GameLogic, ObjectId};
use generals_presentation::combat::{DamageField, GroundBlast, NuclearBurst};
use generals_sim::damage::DeathOutcome;
use generals_sim::special_power_strikes::{
    HostSpecialPowerStrikeRegistry as Strikes, HostStrikePhase, HostSuperweaponKind as Kind,
    NUKE_RADIATION_DAMAGE_PER_TICK, NUKE_RADIATION_RADIUS, NUKE_RADIATION_TICK_INTERVAL_FRAMES,
    neutron_front, toxin_field_death_type_for_template,
};
use glam::Vec3;
use std::collections::HashSet;

/// Extra scene facts are requested only by clients that consume them. A capture
/// can outlive the host, and its parts cannot come from different matches.
pub struct SceneCapture {
    commands: CommandFrame,
    combat: CombatObservations,
}

impl SceneCapture {
    pub(crate) fn capture(
        world: &mut GameLogic,
        player: u32,
        selected: Vec<ObjectId>,
    ) -> Result<Self, String> {
        let commands = CommandFrame::capture(world, player, selected)?;
        let combat = CombatObservations::freeze(commands.frame(), world);
        Ok(Self { commands, combat })
    }

    /// The immutable selection, roster, fog and command offers for this scene.
    pub fn commands(&self) -> &CommandFrame {
        &self.commands
    }

    /// Transfer the completed rows to a presenter without cloning them.
    pub fn into_parts(self) -> (CommandFrame, CombatObservations) {
        (self.commands, self.combat)
    }
}

/// Combat observations owned by one published frame. Projection must not
/// revisit the match's strike, flight or landscape registries.
pub struct CombatObservations {
    pub exhaust: HashSet<u32>,
    pub nuclear_bursts: Vec<NuclearBurst>,
    pub damage_fields: Vec<DamageField>,
    pub contamination: Vec<[f32; 7]>,
    pub ground_blasts: Vec<GroundBlast>,
}

impl CombatObservations {
    fn freeze(frame: &PresentationFrame, world: &GameLogic) -> Self {
        let seen = |p| frame.effect_is_visible(p);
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

impl PresentationFrame {
    /// FXList.cpp:781–789 admits positional effects at clear local-player cells.
    pub fn effect_is_visible(&self, p: Vec3) -> bool {
        p.is_finite()
            && (self.fow_shell_bypass
                || self.visibility.fow_grid.state_at_world_xy(p.x, p.z)
                    == PresentationFowGrid::CELL_VISIBLE)
    }
}

/// The landscape uses X/Y for map coordinates while the wire scene is Y up.
/// Filter before serialization so the field can never reveal shrouded cells.
fn visible_contamination(world: &GameLogic, seen: &impl Fn(Vec3) -> bool) -> Vec<[f32; 7]> {
    world
        .ground_contamination()
        .filter(|(p, _)| seen(Vec3::new(p.x, 0.0, p.y)))
        .map(|(p, c)| {
            [
                p.x,
                p.y,
                c.fallout,
                c.gas,
                c.dissolved,
                c.water,
                c.saturation(),
            ]
        })
        .collect()
}

/// Main's strike_missile_flights uses a generic DeathExplosion every fifth
/// tick to mark SCUD exhaust. The web client has a continuous wake instead.
/// Ground contact clears the flight state before the actual blast effects.
fn suppressed_exhaust_ids(frame: &PresentationFrame, world: &GameLogic) -> HashSet<u32> {
    // CombatParticleRegistry binds exhaust to the projectile via target_object.
    let hidden: HashSet<_> = frame
        .effects
        .projectiles
        .iter()
        .filter(|p| p.model_hidden)
        .map(|p| p.id)
        .collect();
    frame
        .effects
        .particle_systems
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

/// NeutronMissileSlowDeathUpdate.cpp:207–249 starts the effect at activation.
/// Both renderers sample the same live state and destruction deadline.
pub(super) fn active_bursts(
    strikes: &Strikes,
    now: u32,
) -> impl Iterator<Item = NuclearBurst> + '_ {
    strikes
        .neutron_slow_death_fields()
        .iter()
        .zip(strikes.neutron_slow_death_meta())
        .filter_map(move |(state, meta)| {
            let elapsed_ticks = now.checked_sub(state.activation_frame)?;
            if !state.is_active() {
                return None;
            }
            let (front_radius, front_strength) = neutron_front(elapsed_ticks as f32);
            Some(NuclearBurst {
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
}

fn nuclear_bursts(strikes: &Strikes, now: u32, seen: &impl Fn(Vec3) -> bool) -> Vec<NuclearBurst> {
    active_bursts(strikes, now)
        .filter(|b| seen(b.center.into()))
        .collect()
}

fn damage_fields(world: &GameLogic, now: u32, seen: &impl Fn(Vec3) -> bool) -> Vec<DamageField> {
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
        if let Some(field) =
            tactical_radiation(o.id.0, &o.identity.template_name, position, deadline, now)
        {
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
) -> Option<DamageField> {
    use crate::game_logic::{host_nuclear_tanks as tank, host_nuke_cannon as cannon};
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
        .then_some(DamageField {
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
) -> Vec<DamageField> {
    let radiation = strikes
        .radiation_fields()
        .iter()
        .filter(|f| f.spawn_frame <= now && !f.is_expired(now) && seen(f.position))
        .map(|f| DamageField {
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
        .map(|f| DamageField {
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
        .map(|z| DamageField {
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
fn ground_blasts(strikes: &Strikes, now: u32, seen: &impl Fn(Vec3) -> bool) -> Vec<GroundBlast> {
    let mut blasts = Vec::new();
    for s in strikes.strikes.values() {
        // A short window lets clients that skip a network snapshot catch up.
        let mut emit = |index: u32, center: Vec3, tick: u32| {
            if now.checked_sub(tick).is_some_and(|age| age < 12) && seen(center) {
                blasts.push(GroundBlast {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::Team;
    use serde_json::json;

    #[test]
    fn only_clear_cells_freeze_strikes_and_ground_deposits() {
        use generals_sim::environment::landscape::Deposit;
        let mut world = GameLogic::new();
        let clear = Vec3::new(125., 7., 225.);
        for index in 0..3 {
            let at = clear + Vec3::Z * 50. * index as f32;
            world.special_power_strikes_mut().spawn_radiation_field(
                ObjectId(4),
                Team::USA,
                at,
                0,
                index + 1,
            );
            world.battle.environment.landscape.ground.deposit(
                glam::Vec2::new(at.x, at.z),
                Deposit::Fallout,
                1.,
            );
        }
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        frame.fow_shell_bypass = false;
        frame.visibility.fow_grid = PresentationFowGrid {
            width: 1,
            height: 3,
            world_origin_xy: [100., 200.],
            cell_size: 50.,
            cells: [
                PresentationFowGrid::CELL_VISIBLE,
                PresentationFowGrid::CELL_EXPLORED,
                PresentationFowGrid::CELL_HIDDEN,
            ]
            .into(),
            active: true,
        };
        let visible = CombatObservations::freeze(&frame, &world);
        assert_eq!(visible.damage_fields.len(), 1);
        assert_eq!(visible.damage_fields[0].center, clear.to_array());
        assert_eq!(visible.contamination.len(), 1);
        assert!(visible.contamination[0][1] < 250.);
        frame.fow_shell_bypass = true;
        let all = CombatObservations::freeze(&frame, &world);
        assert_eq!(all.damage_fields.len(), 3);
        assert_eq!(all.contamination.len(), 3);
        frame.fow_shell_bypass = false;
        std::sync::Arc::make_mut(&mut frame.visibility.fow_grid.cells)
            .fill(PresentationFowGrid::CELL_HIDDEN);
        let hidden = CombatObservations::freeze(&frame, &world);
        assert!(hidden.contamination.is_empty() && hidden.damage_fields.is_empty());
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
        strikes.strikes.get_mut(&id).unwrap().delivery =
            generals_sim::special_power_strikes::StrikeDelivery::Artillery(Vec::new());
        assert!(ground_blasts(&strikes, 31, &|_| true).is_empty());
    }
}
