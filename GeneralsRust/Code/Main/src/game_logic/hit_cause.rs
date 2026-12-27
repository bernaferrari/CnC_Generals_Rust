//! What a hit does to a wall depends on what hit it. Bullets chip, fire eats,
//! shells punch, explosions throw. The simulation notes which one it was, and
//! everything that breaks or flies afterwards asks here how hard.
use super::combat::DamageType;
use glam::Vec3;

/// From the gentlest to the most violent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub(crate) enum Cause {
    /// Rifles, machine guns, knives, and whatever leaves no mark of its own.
    #[default]
    Bullet,
    /// Flames, acids and beams. They weaken and blacken.
    Fire,
    /// Something heavy ran into it or fell on it.
    Weight,
    /// A shell or a rocket.
    Shell,
    /// An explosion that takes in the whole wall.
    Blast,
}

impl Cause {
    pub(crate) fn of(damage: DamageType) -> Self {
        use DamageType::*;
        match damage {
            Fire | Flame | Laser | ParticleBeam | Toxin | Anthrax | Radiation | Microwave | EMP | Water => Self::Fire,
            Crush | Falling | Toppling => Self::Weight,
            ArmorPiercing | InfantryMissile | JetMissiles | StealthJetMissiles => Self::Shell,
            Explosive | AuroraBomb | LandMine => Self::Blast,
            _ => Self::Bullet,
        }
    }

    /// Share of the damage that takes whole pieces out of a wall.
    pub(crate) fn breaks(self) -> f32 {
        match self {
            Self::Bullet => 0.,
            Self::Fire => 0.3,
            Self::Weight | Self::Shell | Self::Blast => 1.,
        }
    }

    /// A building that this finished off is pushed over by it. After anything
    /// gentler it sags and comes down on itself.
    pub(crate) fn throws(self) -> bool { self >= Self::Shell }
}

/// Speed that a blast of this much damage gives to a piece of this half size.
/// The same push hardly moves a slab that sends a chip across the yard.
pub(crate) fn fling(damage: f32, half: Vec3) -> f32 {
    let bulk = (8. * half.x * half.y * half.z).max(0.4);
    60. * damage / (damage + 14. * bulk.powf(0.8)).max(1e-3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_push_grows_with_the_weapon_and_shrinks_with_the_weight() {
        let slab = Vec3::new(0.65, 5., 5.);
        let pushes = [2., 60., 300., 900., 2200.].map(|d| fling(d, slab));
        assert!(pushes.windows(2).all(|w| w[1] > 1.4 * w[0] || w[1] > 30.), "{pushes:?}");
        assert!(pushes[0] < 1. && pushes[1] < 8. && pushes[3] > 25., "{pushes:?}");
        assert!(fling(60., Vec3::splat(0.6)) > 5. * fling(60., slab));
    }

    #[test]
    fn bullets_break_nothing_off_and_push_nothing_over() {
        for d in [DamageType::Bullet, DamageType::Gattling, DamageType::Sniper, DamageType::Melee] {
            assert!(Cause::of(d).breaks() == 0. && !Cause::of(d).throws());
        }
        assert!(!Cause::of(DamageType::Flame).throws() && Cause::of(DamageType::ArmorPiercing).throws());
        assert!(Cause::Blast > Cause::Shell && Cause::Shell > Cause::Fire);
    }
}
