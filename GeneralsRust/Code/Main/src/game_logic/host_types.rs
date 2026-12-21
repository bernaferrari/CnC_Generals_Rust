//! Core host gameplay types (`ObjectId`, `Team`, `KindOf`, `Health`, …).
//!
//! Re-exported from `crate::game_logic` so public paths stay stable.

pub use generals_game_domain::{ObjectId, Team};
pub use generals_sim::kind_of::KindOf;
use serde::{Deserialize, Serialize};

/// Invalid object ID constant
pub const INVALID_OBJECT_ID: ObjectId = ObjectId(0);

pub use generals_sim::object::{ObjectStatus, PilotFindVehicleState};

pub use generals_sim::object::GeometryInfo;
pub use generals_sim::object::body::Health;
pub use generals_sim::object::Movement;

/// Economic resources
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Resources {
    pub supplies: u32,
    pub power: i32, // Can be negative
}

/// Experience and veterancy system
pub use generals_sim::object::VeterancyLevel;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Experience {
    pub current: f32,
    pub level: VeterancyLevel,
}

impl Default for Experience {
    fn default() -> Self {
        Self {
            current: 0.0,
            level: VeterancyLevel::Rookie,
        }
    }
}

pub use generals_sim::weapon::Weapon;

/// Converts milliseconds to logic frames at 30 FPS (`(ms * 30.0 / 1000.0).round()`).
pub(crate) fn host_ms_to_frames_round_mul(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * 30.0 / 1000.0).round() as u32
}

/// Converts milliseconds to logic frames at 30 FPS (`(ms * 30.0 / 1000.0).ceil()`).
#[cfg(test)]
pub(crate) fn host_ms_to_frames_ceil_mul(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * 30.0 / 1000.0).ceil() as u32
}

/// Converts milliseconds to logic frames at 30 FPS (`(ms * (30.0 / 1000.0)).ceil()`).
pub(crate) fn host_ms_to_frames_ceil_pre_mul(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * (30.0 / 1000.0)).ceil() as u32
}

/// Converts milliseconds to logic frames at 30 FPS (`(ms / (1000.0 / 30.0)).round()`).
pub(crate) fn host_ms_to_frames_round_div(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) / (1000.0 / 30.0)).round() as u32
}

/// Inclusive 2D XZ radius test (`dx*dx + dz*dz <= r*r`).
pub(crate) fn host_in_radius_2d(center: (f32, f32), target: (f32, f32), radius: f32) -> bool {
    let dx = center.0 - target.0;
    let dz = center.1 - target.1;
    dx * dx + dz * dz <= radius * radius
}

/// Euclidean 2D XZ distance between `(ax, az)` and `(bx, bz)`.
pub(crate) fn host_distance_2d_xz(ax: f32, az: f32, bx: f32, bz: f32) -> f32 {
    let dx = ax - bx;
    let dz = az - bz;
    (dx * dx + dz * dz).sqrt()
}

/// Strips non-ASCII-alphanumeric characters and lowercases.
pub(crate) fn host_alnum_lower(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// ASCII case-insensitive substring test against an already-lowercased needle.
pub(crate) fn host_contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    !n.is_empty() && h.len() >= n.len() && h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

/// Splits a comma/whitespace-delimited INI name list, dropping empty and `"None"` entries.
pub(crate) fn host_split_names(raw: &str) -> Vec<String> {
    raw.split(|c: char| c == ',' || c.is_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("None"))
        .map(|s| s.to_string())
        .collect()
}

/// Trims an INI string token, returning `None` when empty or `"None"`.
pub(crate) fn host_opt_name(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("None") {
        None
    } else {
        Some(t.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::{KindOf, Weapon};

    #[test]
    fn linebuild_kindof_is_appended_and_accepts_authored_token() {
        assert_eq!(KindOf::from_ini_token("LINEBUILD"), Some(KindOf::LineBuild));
        assert_eq!(
            KindOf::from_ini_token("line_build"),
            Some(KindOf::LineBuild)
        );
        assert_eq!(KindOf::LineBuild.name(), "LineBuild");
        assert_eq!(
            crate::game_logic::host_radar_stealth_vision_residual::live_kind_of_cpp_mask(
                KindOf::LineBuild
            ),
            1u128 << 15,
        );
        assert!(KindOf::ALL_KIND_OF.contains(&KindOf::LineBuild));
        assert_eq!(KindOf::ALL_KIND_OF.last(), Some(&KindOf::CanRappel));
        // Existing serde discriminants remain stable even where Xfer uses a
        // different established order (CliffJumper precedes CleanupHazard).
        for (kind, ordinal) in [
            (KindOf::Structure, 0u32),
            (KindOf::CliffJumper, 83),
            (KindOf::CleanupHazard, 84),
            (KindOf::LineBuild, 85),
            (KindOf::Hulk, 86),
            (KindOf::RejectUnmanned, 87),
            (KindOf::SpawnsAreTheWeapons, 88),
            (KindOf::PortableStructure, 89),
            (KindOf::BoobyTrap, 90),
        ] {
            let bytes = generals_save::codec::encode(&kind).unwrap();
            assert_eq!(bytes, generals_save::codec::encode(&ordinal).unwrap());
            assert_eq!(generals_save::codec::decode_exact::<KindOf>(&bytes).unwrap(), kind);
        }
    }

    #[test]
    fn spawns_are_the_weapons_kindof_is_append_only_and_recognizes_authored_token() {
        assert_eq!(
            KindOf::from_ini_token("SPAWNS_ARE_THE_WEAPONS"),
            Some(KindOf::SpawnsAreTheWeapons)
        );
        assert_eq!(KindOf::SpawnsAreTheWeapons.name(), "SpawnsAreTheWeapons");
        assert!(KindOf::ALL_KIND_OF.contains(&KindOf::SpawnsAreTheWeapons));
        assert_eq!(
            crate::game_logic::host_radar_stealth_vision_residual::live_kind_of_cpp_mask(
                KindOf::SpawnsAreTheWeapons
            ),
            1u128 << 79,
        );
    }

    #[test]
    fn portable_structure_kindof_keeps_cpp_bit_and_append_only_save_id() {
        assert_eq!(
            KindOf::from_ini_token("PORTABLE_STRUCTURE"),
            Some(KindOf::PortableStructure)
        );
        assert_eq!(KindOf::PortableStructure.name(), "PortableStructure");
        assert!(KindOf::ALL_KIND_OF.contains(&KindOf::PortableStructure));
        assert_eq!(
            crate::game_logic::host_radar_stealth_vision_residual::live_kind_of_cpp_mask(
                KindOf::PortableStructure
            ),
            1u128 << 52,
        );
    }

    #[test]
    fn suspend_fx_frame_is_an_absolute_logic_frame_and_clone_preserves_it() {
        let mut weapon = Weapon::default();
        weapon.set_suspend_fx_frame(42);
        assert!(weapon.fire_fx_is_suspended_at(41));
        assert!(!weapon.fire_fx_is_suspended_at(42));
        assert_eq!(weapon.clone().suspend_fx_frame, 42);
    }

    #[test]
    fn host_kindof_maps_cpp_always_selectable_and_mp_count_tokens() {
        // C++ KindOf.h:63-67,86 — live host bits, not an FS-kind union.
        assert_eq!(
            KindOf::from_ini_token("ALWAYS_SELECTABLE"),
            Some(KindOf::AlwaysSelectable)
        );
        assert_eq!(
            KindOf::from_ini_token("mp_count_for_victory"),
            Some(KindOf::MpCountForVictory)
        );
        assert_eq!(KindOf::from_ini_token("SCORE"), Some(KindOf::Score));
        assert_eq!(
            KindOf::from_ini_token("SCORE_CREATE"),
            Some(KindOf::ScoreCreate)
        );
        assert_eq!(
            KindOf::from_ini_token("SCORE_DESTROY"),
            Some(KindOf::ScoreDestroy)
        );
        assert_eq!(
            KindOf::from_ini_token("NO_GARRISON"),
            Some(KindOf::NoGarrison)
        );
        assert_eq!(
            KindOf::from_ini_token("GARRISONABLE_UNTIL_DESTROYED"),
            Some(KindOf::GarrisonableUntilDestroyed)
        );
        assert_eq!(
            KindOf::from_ini_token("STEALTH_GARRISON"),
            Some(KindOf::StealthGarrison)
        );
        assert_eq!(
            KindOf::from_ini_token("AUTO_RALLYPOINT"),
            Some(KindOf::AutoRallypoint)
        );
        assert_eq!(KindOf::from_ini_token("MOB_NEXUS"), Some(KindOf::MobNexus));
        assert_eq!(
            KindOf::from_ini_token("NO_COLLIDE"),
            Some(KindOf::NoCollide)
        );
        assert_eq!(
            KindOf::from_ini_token("FORCEATTACKABLE"),
            Some(KindOf::ForceAttackable)
        );
        assert_eq!(KindOf::from_ini_token("SHRUBBERY"), Some(KindOf::Shrubbery));
        assert_eq!(
            KindOf::from_ini_token("CLEARED_BY_BUILD"),
            Some(KindOf::ClearedByBuild)
        );
        assert_eq!(
            KindOf::from_ini_token("BLAST_CRATER"),
            Some(KindOf::BlastCrater)
        );
        assert_eq!(
            KindOf::from_ini_token("HUGE_VEHICLE"),
            Some(KindOf::HugeVehicle)
        );
        assert_eq!(
            KindOf::from_ini_token("CLEANUP_HAZARD"),
            Some(KindOf::CleanupHazard)
        );

        assert_eq!(KindOf::from_ini_token("FS_FACTORY"), None);
    }
}

#[cfg(test)]
mod reject_unmanned_kind_tests {
    use super::KindOf;
    #[test]
    fn reject_unmanned_keeps_cpp_bit_and_append_only_save_ordinal() {
        assert_eq!(
            KindOf::from_ini_token("REJECT_UNMANNED"),
            Some(KindOf::RejectUnmanned)
        );
        assert_eq!(KindOf::RejectUnmanned.name(), "RejectUnmanned");
        assert_eq!(
            crate::game_logic::host_radar_stealth_vision_residual::live_kind_of_cpp_mask(
                KindOf::RejectUnmanned
            ),
            1u128 << 109
        );
        let bytes = generals_save::codec::encode(&KindOf::RejectUnmanned).unwrap();
        assert_eq!(bytes, generals_save::codec::encode(&87u32).unwrap());
        assert_eq!(
            generals_save::codec::decode_exact::<KindOf>(&bytes).unwrap(),
            KindOf::RejectUnmanned
        );
    }
}
