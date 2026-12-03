use super::*;

/// C++ Weapon.ini ScatterRadius residual (base).
pub fn host_scatter_radius_for_weapon_name(name: &str) -> f32 {
    let from_store =
        read_legacy_weapon_definition(name, |rule| rule.map(|wt| wt.scatter_radius.max(0.0)))
            .ok()
            .flatten();
    if let Some(v) = from_store {
        if v > 0.0 {
            return v;
        }
    }
    seed_scatter_radius_for(name)
}

/// C++ Weapon.ini ScatterRadiusVsInfantry residual (added for infantry targets).
pub fn host_scatter_radius_vs_infantry_for_weapon_name(name: &str) -> f32 {
    let from_store = read_legacy_weapon_definition(name, |rule| {
        rule.map(|wt| {
            // field may be infantry_inaccuracy_dist on template
            wt.infantry_inaccuracy_dist.max(0.0)
        })
    })
    .ok()
    .flatten();
    if let Some(v) = from_store {
        if v > 0.0 {
            return v;
        }
    }
    seed_scatter_radius_vs_infantry_for(name)
}

/// Effective scatter radius residual (C++ effective_scatter_radius).
pub fn host_effective_scatter_radius(name: &str, target_is_infantry: bool) -> f32 {
    let base = host_scatter_radius_for_weapon_name(name);
    if !target_is_infantry {
        return base;
    }
    let vs = host_scatter_radius_vs_infantry_for_weapon_name(name);
    if vs > 0.0 { base + vs } else { base }
}

/// Authored `ScatterTarget` XY pairs from the live WeaponStore.
pub fn host_scatter_targets_for_weapon_name(name: &str) -> Vec<(f32, f32)> {
    read_legacy_weapon_definition(name, |rule| {
        rule.map(|wt| {
            wt.scatter_targets
                .iter()
                .map(|coord| (coord.x, coord.y))
                .collect()
        })
        .unwrap_or_default()
    })
    .unwrap_or_default()
}

/// C++ `WeaponTemplate::m_scatterTargetScalar`.
pub fn host_scatter_target_scalar_for_weapon_name(name: &str) -> f32 {
    read_legacy_weapon_definition(name, |rule| rule.map(|wt| wt.scatter_target_scalar))
        .ok()
        .flatten()
        .unwrap_or(0.0)
}

pub(crate) fn seed_scatter_radius_for(name: &str) -> f32 {
    let n = name.to_ascii_lowercase();
    // Most combat shells use ScatterRadius 0 + ScatterRadiusVsInfantry only.
    if n.contains("scudstorm") && n.contains("weapon") && !n.contains("damage") {
        return 0.0;
    }
    // Flashbang residual ScatterRadius **4** (applies to all targets).
    if n.contains("flashbang") || n.contains("flash_bang") {
        return 4.0;
    }
    // Strategy Center artillery residual ScatterRadius **15**.
    if n.contains("strategycenter") || n.contains("strategy_center") {
        return 15.0;
    }
    0.0
}

pub(crate) fn seed_scatter_radius_vs_infantry_for(name: &str) -> f32 {
    let n = name.to_ascii_lowercase();
    if n.contains("laser") || n.contains("machinegun") || n.contains("minigun") {
        return 0.0;
    }
    // Fire Base howitzer residual ScatterRadiusVsInfantry **15**.
    if n.contains("firebase") || (n.contains("howitzer") && !n.contains("neutron")) {
        return 15.0;
    }
    // Strategy Center gun residual ScatterRadiusVsInfantry **15**.
    if n.contains("strategycenter") || n.contains("strategy_center") {
        return 15.0;
    }
    // SupW_EMPBlast residual ScatterRadiusVsInfantry **10**. There is no
    // retail Weapon.ini weapon named EMPPatriotEffectSpheroid; the spheroid is
    // the projectile detonation OCL, not a weapon template.
    if n.contains("empblast") {
        return 10.0;
    }
    // Neutron shell residual ScatterRadiusVsInfantry **10** (before NukeCannon primary 30).
    if n.contains("neutron") {
        return 10.0;
    }
    // Nuke Cannon residual ScatterRadiusVsInfantry **30**.
    if n.contains("nukecannon") || n.contains("nuke_cannon") {
        return 30.0;
    }
    // SCUD Launcher residual ScatterRadiusVsInfantry **30** (not ScudStorm).
    if (n.contains("scudlauncher") || n.contains("scud_launcher") || n.contains("scudmissile"))
        && !n.contains("scudstorm")
    {
        return 30.0;
    }
    // Inferno Cannon residual ScatterRadiusVsInfantry **30**.
    if n.contains("infernocannon") || n.contains("inferno_cannon") || n.contains("infernotank") {
        return 30.0;
    }
    // Comanche anti-tank missiles use ScatterRadiusVsInfantry **20**.
    if n.contains("comancheantitankmissileweapon") {
        return 20.0;
    }
    // Superweapon Patriot primary/air weapons use **5**; the assist weapon
    // remains covered by the common 10 below.
    if n == "supw_patriotmissileweapon" || n == "supw_patriotmissileweaponair" {
        return 5.0;
    }
    // MiG napalm/nuke missile rows have no ScatterRadiusVsInfantry field.
    if n.contains("napalmmissileweapon") || n == "nuke_migmissileweapon" {
        return 0.0;
    }
    // Laser-general Patriot air is a laser row with no scatter field.
    if n == "lazr_patriotmissileweaponair" {
        return 0.0;
    }
    // Tomahawk residual ScatterRadiusVsInfantry **20** (not the common 10).
    if n.contains("tomahawk") {
        return 20.0;
    }
    // Rocket Buggy residual ScatterRadiusVsInfantry **20** (BuggyRocketWeapon).
    if n.contains("buggyrocket") || n.contains("rocketbuggy") || n.contains("buggy_rocket") {
        return 20.0;
    }
    // Common ZH residual: tank/missile shells vs infantry inaccuracy ~10.
    if n.contains("tankgun")
        || n.contains("tankshell")
        || n.contains("crusader")
        || n.contains("paladin")
        || n.contains("battlemaster")
        || n.contains("scorpion")
        || n.contains("marauder")
        || n.contains("overlord")
        || n.contains("raptor")
        || n.contains("missile")
        || n.contains("rpg")
        || n.contains("tankhunter")
        || n.contains("tunneldefender")
        || n.contains("rocketweapon")
        || n.contains("technical")
        || n.contains("humvee")
        || n.contains("hellfire")
        || n.contains("stinger")
    {
        return 10.0;
    }
    0.0
}

/// Default geometry hit radius residual when object selection radius is unset.
pub const DEFAULT_SCATTER_HIT_RADIUS: f32 = 5.0;

/// One shot's live scatter draws.
///
/// `radius_fraction` is the raw `[0,1)` fraction consumed by C++
/// `GameLogicRandomValueReal(0, scatterRadius)` before range scaling. Because
/// `SessionRandom::next_real` is strictly linear, multiplying that fraction by
/// the radius at the use point is bit-identical to drawing directly in the
/// radius range, while allowing weapon-specific legacy rows to resolve their
/// effective radius after the two-stream consumption order is fixed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScatterShotDraw {
    pub radius_fraction: f32,
    pub angle_radians: f32,
}

/// Draw the two independent values consumed by Weapon.cpp:979-981 from the
/// live logic stream, in retail order: radius first, then angle.
pub fn scatter_shot_draw_logic(
    random: &game_engine::common::random_value::SessionRandom,
) -> ScatterShotDraw {
    let radius_fraction = random.next_real(0.0, 1.0);
    let angle_radians = random.next_real(0.0, std::f32::consts::TAU);
    ScatterShotDraw {
        radius_fraction,
        angle_radians,
    }
}

/// Input accepted by the pure scatter geometry helpers. `u32` is the legacy
/// index-seeded test oracle; [`ScatterShotDraw`] is the live-stream draw.
pub trait ScatterDrawInput: Copy {
    fn radius_fraction(self) -> f32;
    fn angle_radians(self) -> f32;
}

impl ScatterDrawInput for u32 {
    fn radius_fraction(self) -> f32 {
        crate::game_logic::host_rng_residual::pure_logic_random_real(self, 0, 0.0, 1.0)
    }
    fn angle_radians(self) -> f32 {
        crate::game_logic::host_rng_residual::pure_logic_random_real(
            self,
            1,
            0.0,
            std::f32::consts::TAU,
        )
    }
}

impl ScatterDrawInput for ScatterShotDraw {
    fn radius_fraction(self) -> f32 {
        self.radius_fraction
    }
    fn angle_radians(self) -> f32 {
        self.angle_radians
    }
}

/// C++ ScatterRadius residual for instant-hit weapons (no projectile flight).
///
/// Aim is offset by `scatter_aim_offset`; if the 2D offset exceeds the target's
/// hit radius the intended target is missed (damage skipped / applied at ground).
pub fn scatter_misses_intended_target(
    scatter_radius: f32,
    seed: impl ScatterDrawInput,
    target_hit_radius: f32,
) -> bool {
    if scatter_radius <= 0.0 {
        return false;
    }
    let offset = scatter_aim_offset(seed, scatter_radius);
    let miss_dist = (offset.x * offset.x + offset.z * offset.z).sqrt();
    let hit_r = target_hit_radius.max(1.0);
    miss_dist > hit_r
}

/// Draw-independent contract of every "scatter misses infantry" predicate: misses
/// only shrink as the hit radius grows, and a radius far beyond any scatter cone
/// never misses. Holds for whatever draw the seed yields.
#[cfg(test)]
pub(crate) fn assert_scatter_miss_is_monotone_in_hit_radius(misses: impl Fn(f32) -> bool) {
    let radii = [0.5_f32, 1.0, 2.0, 5.0, 10.0, 20.0, 100.0];
    let results: Vec<bool> = radii.iter().map(|r| misses(*r)).collect();
    for pair in results.windows(2) {
        assert!(
            pair[0] || !pair[1],
            "a larger hit radius cannot start missing: {results:?}"
        );
    }
    assert!(
        !results[results.len() - 1],
        "a 100-wide hit radius never misses"
    );
}

/// 2D scatter aim offset residual (Y cleared — ground-plane miss).
pub fn scatter_impact_offset(seed: impl ScatterDrawInput, scatter_radius: f32) -> glam::Vec3 {
    let mut o = scatter_aim_offset(seed, scatter_radius);
    o.y = 0.0;
    o
}

/// Pure ADC/test input or live-stream draw offset. Prefer
/// `scatter_shot_draw_logic` / `scatter_aim_offset_logic` on live fire paths.
pub fn scatter_aim_offset(seed: impl ScatterDrawInput, scatter_radius: f32) -> glam::Vec3 {
    if scatter_radius <= 0.0 {
        return glam::Vec3::ZERO;
    }
    let r = seed.radius_fraction() * scatter_radius;
    let ang = seed.angle_radians();
    // Gameplay XZ plane residual (Y up).
    glam::Vec3::new(r * ang.cos(), 0.0, r * ang.sin())
}

/// C++ `Weapon.cpp:979-989` — each shot rolls radius + angle from the logic RNG.
pub(crate) fn scatter_aim_offset_logic(
    scatter_radius: f32,
    random: &game_engine::common::random_value::SessionRandom,
) -> (f32, glam::Vec3) {
    if scatter_radius <= 0.0 {
        return (0.0, glam::Vec3::ZERO);
    }
    let r = random.next_real(0.0, scatter_radius);
    let ang = random.next_real(0.0, std::f32::consts::TAU);
    (r, glam::Vec3::new(r * ang.cos(), 0.0, r * ang.sin()))
}

/// C++ `GeometryInfo::getCenterPosition` (Y-up host). Sphere Z-delta is 0.
pub fn structure_scatter_aim_origin(
    pos: glam::Vec3,
    geom: &crate::game_logic::HostGeometryInfo,
) -> glam::Vec3 {
    let dy = match geom.geom_type {
        crate::game_logic::HostGeometryType::Sphere => 0.0,
        _ => geom.height * 0.5,
    };
    glam::Vec3::new(pos.x, pos.y + dy, pos.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_scatter_targets_read_authored_store_table() {
        // C++ Weapon.cpp:2584-2609 rebuildScatterTargets / unused pick.
        ensure_host_weapon_store();
        const NAME: &str = "Hunt4ScatterPatternWeapon";
        let _ = gamelogic::weapon::with_weapon_store_mut(|store| {
            let mut template = WeaponTemplate::new(NAME.to_string());
            template.primary_damage = 10.0;
            template.attack_range = 100.0;
            template.scatter_target_scalar = 50.0;
            template.scatter_targets = vec![
                generals_sim::weapon::Coord2D { x: 1.0, y: 0.0 },
                generals_sim::weapon::Coord2D { x: 0.0, y: 1.0 },
            ];
            store.add_weapon_template(template);
        });
        let targets = host_scatter_targets_for_weapon_name(NAME);
        assert_eq!(targets, vec![(1.0, 0.0), (0.0, 1.0)]);
        assert!((host_scatter_target_scalar_for_weapon_name(NAME) - 50.0).abs() < 0.01);
    }

    #[test]
    fn structure_scatter_origin_lifts_box_not_sphere() {
        let pos = glam::Vec3::new(10.0, 2.0, 4.0);
        let mut box_geom = crate::game_logic::HostGeometryInfo::default();
        box_geom.geom_type = crate::game_logic::HostGeometryType::Box;
        box_geom.height = 20.0;
        let lifted = structure_scatter_aim_origin(pos, &box_geom);
        assert!((lifted.y - 12.0).abs() < 1e-4);
        let sphere = crate::game_logic::HostGeometryInfo::default();
        let same = structure_scatter_aim_origin(pos, &sphere);
        assert!((same.y - pos.y).abs() < 1e-4);
    }

    #[test]
    fn logic_scatter_is_not_pairing_deterministic() {
        let random = game_engine::common::random_value::SessionRandom::default();
        let (_, a) = scatter_aim_offset_logic(15.0, &random);
        let (_, b) = scatter_aim_offset_logic(15.0, &random);
        assert!(
            (a - b).length() > 1e-4,
            "successive logic RNG shots must not land on the same offset"
        );
    }
}
