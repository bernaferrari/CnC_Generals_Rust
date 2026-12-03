use super::*;

pub use generals_sim::combat::historic_damage::HistoricBonusRule as HostHistoricBonusPeel;

/// Resolve HistoricBonus peels from leftover Weapon.ini store / seeds.
///
/// Leftover `resolve_historic_bonus_weapon` is RIGHT: Weak → stored
/// `historic_bonus_weapon_name` → store lookup. Live must not substitute
/// hardcoded firestorm seeds when the Weak is dead (INI order).
pub fn host_historic_bonus_for_weapon_name(name: &str) -> HostHistoricBonusPeel {
    use super::with_host_weapon_store as with_weapon_store;
    let from_store = with_weapon_store(|store| {
        store
            .find_weapon_template(name)
            .map(|wt| HostHistoricBonusPeel {
                time_frames: wt.historic_bonus_time,
                count: wt.historic_bonus_count,
                radius: wt.historic_bonus_radius.max(0.0),
                bonus_weapon: leftover_historic_bonus_weapon_name(wt),
            })
    })
    .ok()
    .flatten();
    if let Some(p) = from_store {
        // Store authored HistoricBonusTime/Count: keep leftover name (or empty).
        // Do not seed Firestorm* over HistoricBonusWeapon = None / custom name.
        if p.count > 0 && p.time_frames > 0 {
            return p;
        }
    }
    seed_historic_bonus_for(name)
}

/// Leftover resolve order without re-entering the store lock: live Weak, else
/// authored `historic_bonus_weapon_name` (C++ `INI::parseWeaponTemplate`).
fn leftover_historic_bonus_weapon_name(wt: &WeaponTemplate) -> String {
    if let Some(arc) = wt
        .historic_bonus_weapon
        .as_ref()
        .and_then(|weak| weak.upgrade())
    {
        if !arc.name.is_empty() && !arc.name.eq_ignore_ascii_case(&wt.name) {
            return arc.name.clone();
        }
        return String::new();
    }
    let named = wt.historic_bonus_weapon_name.trim();
    if !named.is_empty()
        && !named.eq_ignore_ascii_case("None")
        && !named.eq_ignore_ascii_case(&wt.name)
    {
        return named.to_string();
    }
    String::new()
}

pub(super) fn seed_historic_bonus_weapon_for(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    if n.contains("upgraded") || n.contains("black") {
        "BlackNapalmFirestormSmallCreationWeapon".into()
    } else {
        "FirestormSmallCreationWeapon".into()
    }
}

pub(super) fn seed_historic_bonus_for(name: &str) -> HostHistoricBonusPeel {
    let n = name.to_ascii_lowercase();
    // InfernoCannonGun: Time 3000ms→90f, Count 3, Radius 20
    if n.contains("infernocannon") {
        return HostHistoricBonusPeel {
            time_frames: 90,
            count: 3,
            radius: 20.0,
            bonus_weapon: seed_historic_bonus_weapon_for(name),
        };
    }
    // MiG NapalmMissile: Count 8, Radius 100, Time 3000ms
    if n.contains("napalmmissile") || (n.contains("mig") && n.contains("napalm")) {
        return HostHistoricBonusPeel {
            time_frames: 90,
            count: 8,
            radius: 100.0,
            bonus_weapon: seed_historic_bonus_weapon_for(name),
        };
    }
    HostHistoricBonusPeel::default()
}

/// C++ Weapon.ini LeechRangeWeapon residual peel.
///
/// Once a leech weapon has entered pre-attack / fired once at proper range,
/// max-range is waived for the remainder of the attack cycle (AI chase residual).
pub fn host_leech_range_weapon_for_weapon_name(name: &str) -> bool {
    use super::with_host_weapon_store as with_weapon_store;
    let from_store = with_weapon_store(|store| {
        store
            .find_weapon_template(name)
            .map(|wt| wt.leech_range_weapon)
    })
    .ok()
    .flatten();
    if let Some(v) = from_store {
        return v;
    }
    seed_leech_range_weapon_for(name)
}

pub(super) fn seed_leech_range_weapon_for(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    // Suicide / melee / knife residual weapons.
    if n.contains("terrorist")
        || n.contains("carbomb")
        || n.contains("demotrap")
        || n.contains("suicide")
        || n.contains("knife")
        || n.contains("melee")
        || n.contains("burton")
        || n.contains("rangerflash")
        || n.contains("stinger")
    {
        return true;
    }
    false
}

/// C++ Weapon.ini ScaleWeaponSpeed / MinWeaponSpeed residual peels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostWeaponSpeedPeel {
    pub weapon_speed: f32,
    pub min_weapon_speed: f32,
    pub scale_weapon_speed: bool,
    pub attack_range: f32,
    pub min_attack_range: f32,
}

impl HostWeaponSpeedPeel {
    /// Compatibility values for a programmatic weapon with no WeaponTemplate.
    ///
    /// This is not catalog data: C++ `Weapon` instances are constructed from a
    /// resolved template, so production authored fire must observe `Some` from
    /// the store lookup rather than silently treating absence as authored zero.
    pub fn unbound_programmatic() -> Self {
        Self {
            weapon_speed: 0.0,
            min_weapon_speed: 0.0,
            scale_weapon_speed: false,
            attack_range: 0.0,
            min_attack_range: 0.0,
        }
    }
}

/// Resolve raw WeaponSpeed / MinWeaponSpeed / ScaleWeaponSpeed / ranges from
/// the catalog. C++ stores the constructor's 999999 dist/frame default and
/// every parsed value without clamping (Weapon.cpp:163-165, 251-253;
/// INI.cpp:1709-1714); DumbProjectileBehavior then reads those exact values
/// (DumbProjectileBehavior.cpp:338-355). This lookup owns catalog selection
/// only and must not turn sentinels into zero, clamp authored negatives, or
/// substitute a synthetic seed for a present template.
pub fn host_weapon_speed_peel_for_weapon_name(name: &str) -> Option<HostWeaponSpeedPeel> {
    use super::with_host_weapon_store as with_weapon_store;
    with_weapon_store(|store| {
        store
            .find_weapon_template(name)
            .map(|wt| HostWeaponSpeedPeel {
            weapon_speed: wt.weapon_speed,
            min_weapon_speed: wt.min_weapon_speed,
            scale_weapon_speed: wt.is_scale_weapon_speed,
            attack_range: wt.attack_range,
            min_attack_range: wt.minimum_attack_range,
        })
    })
    .ok()
    .flatten()
}
