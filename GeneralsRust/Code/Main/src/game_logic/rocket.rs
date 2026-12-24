//! What kind of rocket is in the air. Retail drew seven different weapons with
//! one mesh and one puff of smoke. Here the weapon's own name decides its
//! body, the colour of its flame and the trail it leaves. Looks only.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rocket {
    /// Fat cone on a stick. Wobbles.
    Rpg,
    /// China's red and gold tank killer.
    RedArrow,
    /// Black dart with a glass nose.
    Javelin,
    /// Long thin needle.
    Stinger,
    /// Stubby, with big paddle wings.
    Tow,
    Hellfire,
    /// Small unguided rocket out of a pod.
    Hydra,
    /// Welded in a shed from a drain pipe.
    Scrap,
    Patriot,
    /// Slender air-to-air missile.
    Falcon,
    /// A tank of fire with fins.
    Napalm,
    Maverick,
}

/// Smoke and flame. Coil is how far the trail corkscrews.
pub(crate) struct Plume {
    pub smoke: [f32; 3],
    pub thick: f32,
    pub coil: f32,
    pub flame: [f32; 3],
}

impl Rocket {
    pub(crate) const ALL: [Self; 12] = [
        Self::Rpg, Self::RedArrow, Self::Javelin, Self::Stinger, Self::Tow, Self::Hellfire,
        Self::Hydra, Self::Scrap, Self::Patriot, Self::Falcon, Self::Napalm, Self::Maverick,
    ];

    /// Generals prefix the names of their own versions, so the ending decides.
    pub(crate) fn of(projectile: &str) -> Option<Self> {
        let is = |end: &str| {
            projectile.len().checked_sub(end.len()).and_then(|at| projectile.get(at..))
                .is_some_and(|tail| tail.eq_ignore_ascii_case(end))
        };
        Some(if is("TunnelDefenderMissile") || is("TechnicalRPGMissile") { Self::Rpg }
        else if is("TankHunterMissile") { Self::RedArrow }
        else if is("MissileDefenderMissile") { Self::Javelin }
        else if is("StingerMissile") { Self::Stinger }
        else if is("HumveeMissile") { Self::Tow }
        else if is("ComancheAntiTankMissile") { Self::Hellfire }
        else if is("ComancheRocketPodRocket") { Self::Hydra }
        else if is("RocketBuggyMissile") || is("ScorpionMissile") { Self::Scrap }
        else if is("PatriotMissile") || is("PatriotMissileEMP") { Self::Patriot }
        else if is("RaptorJetMissile") { Self::Falcon }
        else if is("NapalmMissile") { Self::Napalm }
        else if is("A10ThunderboltMissile") || is("StealthJetMissile") { Self::Maverick }
        else { return None })
    }

    pub(crate) fn plume(kind: Option<Self>) -> Plume {
        let (smoke, thick, coil, flame) = match kind {
            None => ([0.8; 3], 1., 1., [1.2, 0.36, 0.07]),
            Some(Self::Rpg) => ([0.66, 0.58, 0.46], 1.2, 2.6, [1.3, 0.46, 0.08]),
            Some(Self::RedArrow) => ([0.84, 0.58, 0.50], 1.1, 1.3, [1.5, 0.16, 0.08]),
            Some(Self::Javelin) => ([0.94, 0.95, 0.97], 0.65, 0.3, [0.5, 0.7, 1.4]),
            Some(Self::Stinger) => ([0.92, 0.87, 0.74], 0.75, 0.8, [1.3, 0.6, 0.14]),
            Some(Self::Tow) => ([0.66, 0.72, 0.80], 0.55, 0.5, [1.1, 0.7, 0.3]),
            Some(Self::Hellfire) => ([0.52, 0.53, 0.57], 0.9, 0.3, [1.4, 0.3, 0.06]),
            Some(Self::Hydra) => ([0.86, 0.85, 0.82], 0.4, 0.8, [1.4, 0.8, 0.25]),
            Some(Self::Scrap) => ([0.30, 0.28, 0.25], 1.3, 2.2, [1.4, 0.5, 0.05]),
            Some(Self::Patriot) => ([0.95, 0.95, 0.95], 1.5, 0.4, [1.3, 0.7, 0.3]),
            Some(Self::Falcon) => ([0.88, 0.92, 1.0], 0.7, 0.2, [0.6, 0.65, 1.3]),
            Some(Self::Napalm) => ([0.88, 0.52, 0.30], 1.2, 1., [1.6, 0.4, 0.04]),
            Some(Self::Maverick) => ([0.76, 0.76, 0.72], 1., 0.4, [1.2, 0.4, 0.1]),
        };
        Plume { smoke, thick, coil, flame }
    }
}

#[test]
fn a_rocket_is_known_by_the_end_of_its_name() {
    for (name, kind) in [
        ("TunnelDefenderMissile", Some(Rocket::Rpg)), ("TankHunterMissile", Some(Rocket::RedArrow)),
        ("Chem_StingerMissile", Some(Rocket::Stinger)), ("AirF_PatriotMissile", Some(Rocket::Patriot)),
        ("humveemissile", Some(Rocket::Tow)), ("SCUDMissile", None), ("TomahawkMissile", None), ("", None), ("é", None),
    ] {
        assert_eq!(Rocket::of(name), kind, "{name}");
    }
}
