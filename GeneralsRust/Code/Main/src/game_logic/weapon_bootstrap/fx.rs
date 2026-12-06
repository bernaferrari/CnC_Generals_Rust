use super::*;

/// Fail-closed: name residual only; not full drawable bone matrix lookup.
pub fn host_laser_bone_name_for_weapon_name(name: &str) -> String {
    use super::with_host_weapon_store as with_weapon_store;
    let from_store = with_weapon_store(|store| {
        store.find_weapon_template(name).and_then(|wt| {
            let n = wt.laser_bone_name.trim();
            if n.is_empty() {
                None
            } else {
                Some(n.to_string())
            }
        })
    })
    .ok()
    .flatten();
    if let Some(s) = from_store {
        return s;
    }
    seed_laser_bone_name_for(name)
}

/// Resolve LaserBoneName for a host unit weapon slot.
pub fn host_laser_bone_name_for_unit_slot(
    template_name: &str,
    primary_weapon_name: Option<&str>,
    secondary_weapon_name: Option<&str>,
    slot: u8,
) -> String {
    let wname = if slot == 1 {
        secondary_weapon_name
            .or(primary_weapon_name)
    } else {
        primary_weapon_name
    };
    wname
        .map(host_laser_bone_name_for_weapon_name)
        .unwrap_or_default()
}

pub(super) fn seed_laser_bone_name_for(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    // Only meaningful when LaserName peels non-empty.
    if seed_laser_name_for(name).is_empty() {
        return String::new();
    }
    if n.contains("microwave") {
        return "WEAPON02".into();
    }
    if n.contains("ecm") || n.contains("frequencyjammer") || n.contains("jammer") {
        return "WEAPONA01".into();
    }
    if n.contains("avenger") && n.contains("target") {
        return "TurretFX03".into();
    }
    if n.contains("avenger") && (n.contains("pointdefense") || n.contains("pdl")) {
        return "LazerSpot01".into();
    }
    if n.contains("avenger") {
        return "TurretFX01".into();
    }
    if n.contains("lazr") {
        if n.contains("patriot") {
            return "WEAPONA01".into();
        }
        return "TurretMS01".into();
    }
    if n.contains("pointdefense")
        || n.contains("point_defense")
        || n.contains("pdl")
        || n.contains("paladin")
    {
        return "LASER".into();
    }
    if n.contains("supw") {
        return "MUZZLE01".into();
    }
    if n.contains("airf") {
        return "WeaponA01".into();
    }
    // Generic laser weapon residual bone.
    "LASER".into()
}

/// C++ Weapon.ini LaserName residual (Regular) — laser drawable / beam template.
///
/// Fail-closed: name + host residual beam spawn only; not full ThingFactory
/// laser object / LaserUpdate bone attach matrix.
pub fn host_laser_name_for_weapon_name(name: &str) -> String {
    use super::with_host_weapon_store as with_weapon_store;
    let from_store = with_weapon_store(|store| {
        store.find_weapon_template(name).and_then(|wt| {
            let n = wt.laser_name.trim();
            if n.is_empty() {
                None
            } else {
                Some(n.to_string())
            }
        })
    })
    .ok()
    .flatten();
    if let Some(s) = from_store {
        return s;
    }
    seed_laser_name_for(name)
}

/// Classify a mapless or programmatic named weapon at fire acceptance.
pub(in crate::game_logic) fn legacy_weapon_is_laser(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && (!seed_laser_name_for(name).is_empty()
            || super::with_host_weapon_store(|store| {
                store
                    .find_weapon_template_ci(name)
                    .is_some_and(|weapon| weapon.is_laser())
            })
            .unwrap_or(false))
}

/// Resolve LaserName for a host unit weapon slot.
pub fn host_laser_name_for_unit_slot(
    template_name: &str,
    primary_weapon_name: Option<&str>,
    secondary_weapon_name: Option<&str>,
    slot: u8,
) -> String {
    let wname = if slot == 1 {
        secondary_weapon_name
            .or(primary_weapon_name)
    } else {
        primary_weapon_name
    };
    wname
        .map(host_laser_name_for_weapon_name)
        .unwrap_or_default()
}

pub(super) fn seed_laser_name_for(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    if n.contains("microwave") {
        return "MicrowaveDisableStream".into();
    }
    if n.contains("ecm") || n.contains("frequencyjammer") || n.contains("jammer") {
        return "ECMDisableStream".into();
    }
    if n.contains("avenger") && n.contains("target") {
        return "AvengerTargetingLaserBeam".into();
    }
    if n.contains("avenger")
        && (n.contains("pointdefense") || n.contains("point_defense") || n.contains("pdl"))
    {
        return "AvengerPointDefenseLaserBeam".into();
    }
    if n.contains("avenger") {
        return "AvengerLaserBeam".into();
    }
    if n.contains("lazr") && n.contains("crusader") {
        return "Lazr_CrusaderLaserBeam".into();
    }
    if n.contains("lazr") && n.contains("patriot") {
        return "Lazr_PatriotLaserBeam".into();
    }
    if n.contains("lazr") && (n.contains("paladin") || n.contains("tank")) {
        return "Lazr_PaladinLaserBeam".into();
    }
    if n.contains("airf") && n.contains("pointdefense") {
        return "AirF_PointDefenseLaserBeam".into();
    }
    if n.contains("supw") && n.contains("pointdefense") {
        return "SupW_PointDefenseDroneLaserBeam".into();
    }
    if n.contains("pointdefense") || n.contains("point_defense") || n.contains("pdl") {
        return "PointDefenseLaserBeam".into();
    }
    if n.contains("paladin") && n.contains("laser") {
        return "PointDefenseLaserBeam".into();
    }
    String::new()
}
