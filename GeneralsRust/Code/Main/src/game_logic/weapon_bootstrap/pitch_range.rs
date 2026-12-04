use super::*;

/// C++ Weapon.ini MinTargetPitch / MaxTargetPitch residual (radians).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostTargetPitchLimits {
    pub min_pitch: f32,
    pub max_pitch: f32,
}

impl Default for HostTargetPitchLimits {
    fn default() -> Self {
        Self {
            min_pitch: -std::f32::consts::PI,
            max_pitch: std::f32::consts::PI,
        }
    }
}

impl HostTargetPitchLimits {
    /// True when the peel is the full-sphere default (no pitch limit).
    pub fn is_unlimited(&self) -> bool {
        !generals_sim::weapon::target_pitch_is_limited(self.min_pitch, self.max_pitch)
    }
}

/// Resolve Min/MaxTargetPitch for a weapon name.
/// C++ Weapon.ini ContinueAttackRange residual (world units).
///
/// After destroying a target (esp. mines), look for another similar object
/// controlled by the same player within this radius of the original victim pos.
/// C++ PATHFIND_CELL_SIZE residual (world units; Sage default cell).
pub const PATHFIND_CELL_SIZE: f32 = generals_sim::pathfinding::PATHFIND_CELL_SIZE_F;
/// C++ approach standoff fudge for non-contact weapons.
pub const ATTACK_RANGE_APPROACH_FUDGE: f32 = 0.9;

/// Convert Main's XZ-ground/elevation-Y position into the axis-neutral point
/// consumed by sim weapon approach arithmetic.
pub(crate) fn main_weapon_approach_point(
    pos: glam::Vec3,
) -> generals_sim::weapon::WeaponApproachPoint {
    generals_sim::weapon::WeaponApproachPoint::new(pos.x, pos.z, pos.y)
}

/// Convert a sim approach point back into Main's XZ-ground/elevation-Y order.
pub(crate) fn world_pos_from_weapon_approach(
    point: generals_sim::weapon::WeaponApproachPoint,
) -> glam::Vec3 {
    glam::Vec3::new(point.ground.x, point.height, point.ground.y)
}

/// Leftover `WeaponTemplate::is_contact_weapon` (Weapon.cpp:531-537).
///
/// `RATIONALIZE_ATTACK_RANGE` is on: `(authored - ¼ cell) < PATHFIND_CELL_SIZE`
/// → contact when authored range < 12.5. The `#else ATTACK_RANGE_FUDGE=1.05`
/// branch is not compiled.
pub fn is_contact_weapon_range(attack_range: f32) -> bool {
    generals_sim::weapon::is_contact_weapon(attack_range)
}

/// Contact check on leftover `get_attack_range` (already −¼ cell).
/// C++ `isContactWeapon` ≡ `getAttackRange(identity RANGE) < PATHFIND_CELL_SIZE`.
pub fn is_contact_effective_range(effective_range: f32) -> bool {
    effective_range < PATHFIND_CELL_SIZE
}

/// Leftover `WeaponTemplate::is_contact_weapon` from the live WeaponStore.
pub fn host_is_contact_weapon_name(name: &str) -> bool {

    let leftover = read_legacy_weapon_definition(name, |rule| {
        rule
            .map(|wt| wt.is_contact_weapon())
    })
    .ok()
    .flatten();
    if let Some(contact) = leftover {
        return contact;
    }
    seed_is_contact_weapon_name(name)
}

pub fn seed_is_contact_weapon_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    // Explicit short-range residual weapons.
    if n.contains("minedisarm")
        || n.contains("mine_disarm")
        || n.contains("disarming")
        || n.contains("carbomb")
        || n.contains("car_bomb")
        || n.contains("terrorist")
        || n.contains("suicide")
        || n.contains("demotrap") && n.contains("detonation")
        || n.contains("dynamite")
        || n.contains("combatbike")
        || n.contains("battlebus") && n.contains("crash")
    {
        return true;
    }
    // Range peel from seed tables when known.
    let r = seed_attack_range_for_contact(name);
    is_contact_weapon_range(r)
}

pub(super) fn seed_attack_range_for_contact(name: &str) -> f32 {
    let n = name.to_ascii_lowercase();
    if n.contains("minedisarm") || n.contains("disarming") {
        return 5.0;
    }
    if n.contains("carbomb") || n.contains("terrorist") || n.contains("suicide") {
        return 5.0;
    }
    // Default non-contact.
    100.0
}

/// C++ Weapon::computeApproachTarget residual (simplified 2D).
///
/// Contact weapons approach the target position itself. Non-contact weapons
/// stand off at `attackRange * 0.9` along the source→target line.
pub fn compute_approach_target_pos(
    source_pos: glam::Vec3,
    target_pos: glam::Vec3,
    attack_range: f32,
) -> glam::Vec3 {
    compute_approach_target_pos_at(source_pos, target_pos, attack_range, true)
}

/// `classify_contact` is for direct callers that pass a raw range (`5.0` is contact).
/// The chase already classified from the raw slot range and passes the bonused
/// standoff distance, so it sets this false.
pub fn compute_approach_target_pos_at(
    source_pos: glam::Vec3,
    target_pos: glam::Vec3,
    attack_range: f32,
    classify_contact: bool,
) -> glam::Vec3 {
    // This compatibility helper has no minimum-range or geometry inputs. It
    // therefore delegates only the close/contact/normal branch arithmetic as
    // a position target with zero radii; full production callers supply those
    // facts to evaluate_weapon_approach directly.
    let evaluation = generals_sim::weapon::evaluate_weapon_approach(
        generals_sim::weapon::WeaponApproachFacts {
            source_position: main_weapon_approach_point(source_pos),
            source_bounding_radius: 0.0,
            source_orientation: 0.0,
            source_above_terrain: false,
            target: generals_sim::weapon::WeaponApproachTarget::Position(
                main_weapon_approach_point(target_pos),
            ),
            attack_range: attack_range.max(0.0),
            minimum_attack_range: 0.0,
            contact_weapon: classify_contact && is_contact_effective_range(attack_range),
            angle_offset: 0.0,
        },
    );
    world_pos_from_weapon_approach(evaluation.position)
}

/// C++ `Weapon::isGoalPosWithinAttackRange` (Weapon.cpp:2241-2287).
/// 2D bounding-sphere distance, −¼ cell on max / +¼ cell on min.
pub fn is_goal_pos_within_attack_range(
    goal: glam::Vec3,
    target: glam::Vec3,
    attack_range: f32,
    min_range: f32,
    source_radius: f32,
    target_radius: f32,
) -> bool {
    let dist = generals_sim::weapon::boundary_distance_2d(
        (goal.x, goal.z),
        source_radius,
        (target.x, target.z),
        target_radius,
    );
    // `attack_range` is already getAttackRange (one undersize). `min_range`
    // remains the raw template minimum here, so rationalize it once before
    // the sim applies the C++ goal-destination oversize.
    generals_sim::weapon::within_goal_destination_attack_range_squared(
        dist * dist,
        attack_range,
        generals_sim::weapon::minimum_attack_range(min_range),
    )
}

pub fn seed_continue_attack_range_for(name: &str) -> f32 {
    let n = name.to_ascii_lowercase();
    // Worker / Dozer mine disarm residual (ContinueAttackRange = 100).
    if n.contains("minedisarm") || n.contains("mine_disarm") || n.contains("disarming") {
        return 100.0;
    }
    if n.contains("dozer") && n.contains("mine") {
        return 100.0;
    }
    if n.contains("worker") && (n.contains("mine") || n.contains("disarm")) {
        return 100.0;
    }
    0.0
}

#[cfg(test)]
pub fn host_target_pitch_limits_for_weapon_name(name: &str) -> HostTargetPitchLimits {

    let from_store = read_legacy_weapon_definition(name, |rule| {
        rule
            .map(|wt| HostTargetPitchLimits {
                // INI parsing already applies C++ parseAngleReal; these are radians.
                min_pitch: wt.min_target_pitch,
                max_pitch: wt.max_target_pitch,
            })
    })
    .ok()
    .flatten();
    if let Some(lim) = from_store {
        // Prefer store when not the pure default, or when seed has no special case.
        if !lim.is_unlimited() {
            return lim;
        }
    }
    seed_target_pitch_limits_for(name)
}

pub fn seed_target_pitch_limits_for(name: &str) -> HostTargetPitchLimits {
    let n = name.to_ascii_lowercase();
    // Strategy Center artillery: steep loft residual (45°–80°).
    if n.contains("strategycenter") || (n.contains("artillery") && n.contains("center")) {
        return HostTargetPitchLimits {
            min_pitch: 45f32.to_radians(),
            max_pitch: 80f32.to_radians(),
        };
    }
    // Fire base / howitzer lob residual often -15..79 or similar.
    if n.contains("firebase") || n.contains("howitzer") || n.contains("inferno") {
        return HostTargetPitchLimits {
            min_pitch: (-15f32).to_radians(),
            max_pitch: 79f32.to_radians(),
        };
    }
    // Common tank guns residual ±15°.
    if n.contains("tankgun")
        || n.contains("tankshell")
        || n.contains("crusader")
        || n.contains("paladin")
        || n.contains("battlemaster")
        || n.contains("scorpion")
        || n.contains("marauder")
        || n.contains("overlord")
        || n.contains("tomahawk")
    {
        return HostTargetPitchLimits {
            min_pitch: (-15f32).to_radians(),
            max_pitch: 15f32.to_radians(),
        };
    }
    HostTargetPitchLimits::default()
}

/// C++ Weapon pitch check residual (center-to-center simplified geometry).
///
/// Pitch is elevation angle from source to target in the vertical plane:
/// `atan2(dy, horizontal_xz)`. Unlimited peels always pass.
pub fn is_pitch_within_limits(
    source_pos: glam::Vec3,
    target_pos: glam::Vec3,
    limits: &HostTargetPitchLimits,
) -> bool {
    // No geometry extents available — treat target as a point (height 0).
    is_pitch_within_limits_geom(source_pos, target_pos, limits, 0.0, 0.0, 0.0)
}

/// C++ `Weapon` pitch check with `GeometryInfo::calcPitches` residual.
///
/// `source_half_height`: half of source geometry height (center above position).
/// `target_height_above` / `target_height_below`: C++ getMaxHeightAbove/BelowPosition.
pub fn is_pitch_within_limits_geom(
    source_pos: glam::Vec3,
    target_pos: glam::Vec3,
    limits: &HostTargetPitchLimits,
    source_center_height: f32,
    target_height_above: f32,
    target_height_below: f32,
) -> bool {
    let point = |pos: glam::Vec3| {
        generals_sim::weapon::WeaponPitchPoint::new(pos.x, pos.z, pos.y)
    };
    generals_sim::weapon::within_target_pitch(generals_sim::weapon::WeaponTargetPitchFacts {
        source_position: point(source_pos),
        source_center_height,
        target_position: point(target_pos),
        target_height_above,
        target_height_below,
        minimum_pitch: limits.min_pitch,
        maximum_pitch: limits.max_pitch,
        // Contact is admitted by callers before this scalar helper, matching
        // the concrete Weapon slot being evaluated.
        contact_weapon: false,
    })
}
