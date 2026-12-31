//! Per-view missile trail history for the web renderer.
use crate::wire::WireMissileWake;
use generals_main::presentation_frame::{
    PresentationFrame, PresentationProjectile, PresentationTerrainMotion,
};
use generals_sim::combat::neutron_missile::is_neutron_missile_flight_template;
use generals_sim::environment::atmosphere::{BREEZE_SPEED, prevailing};
use generals_sim::special_power_strikes::SCUD_STORM_MISSILE_OBJECT;
use glam::Vec3;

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
        let missiles = frame
            .effects
            .projectiles
            .iter()
            .filter_map(projectile_sample);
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
        use generals_main::match_host::{HeadlessSkirmish, SharedSkirmishAssets};
        use generals_sim::special_power_strikes::HostSpecialPowerStrikeRegistry;

        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let assets = SharedSkirmishAssets::load_retail().unwrap();
                let mut game = HeadlessSkirmish::start(&assets, 42).unwrap();
                let mut peer = HeadlessSkirmish::start(&assets, 42).unwrap();
                game.advance();
                peer.advance();
                let source = game.owned_ids(0, "AmericaCommandCenter")[0];
                assert_eq!(peer.owned_ids(0, "AmericaCommandCenter")[0], source);
                let now = game.frame();
                let clear = game.logic().host_object(source).unwrap().get_position();
                let strikes = game.scenario_logic_mut().special_power_strikes_mut();
                let id = strikes.spawn_radiation_field(source, Team::USA, clear, now, 1);
                let captured = game.capture_scene(0, vec![source]).unwrap();
                assert!(captured.commands().frame().effect_is_visible(clear));
                assert!(!captured.commands().frame().effect_is_visible(Vec3::NAN));
                let other = peer.capture_scene(0, vec![source]).unwrap();
                assert!(other.into_parts().1.damage_fields.is_empty());
                *game.scenario_logic_mut().special_power_strikes_mut() =
                    HostSpecialPowerStrikeRegistry::new();
                game.advance();
                let next = game.capture_scene(0, vec![]).unwrap();
                assert!(next.into_parts().1.damage_fields.is_empty());
                drop((game, peer));

                let (commands, combat) = captured.into_parts();
                assert_eq!(commands.frame().frame.0, now);
                assert_eq!(combat.damage_fields.len(), 1);
                let field = &combat.damage_fields[0];
                assert_eq!((field.id, field.kind), (u64::from(id), "radiation"));
                assert_eq!(field.center, clear.to_array());
                assert_eq!(field.next_tick_frame, Some(now));
            })
            .unwrap()
            .join()
            .unwrap();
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
