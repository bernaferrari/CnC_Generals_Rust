//! Shared physical description of every world participant and surface.
//!
//! Systems never ask "is this a rock" or "is this a beach" by name. They ask
//! for a [`Material`] once at the data boundary and then read properties.
//! Every table here is immutable content: no clock, RNG or ambient state, so
//! a restored world derives the same answers from the same templates.
//!
//! Classic gameplay never reads these values unless a caller already had a
//! matching behaviour; enhanced presentation reads them freely.

/// What a body or surface is made of. The numeric codes are stable and may
/// be packed into GPU lanes; append new variants only at the end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Material {
    #[default]
    Soil,
    Turf,
    Sand,
    Snow,
    Stone,
    Concrete,
    Metal,
    Wood,
    Foliage,
    Flesh,
    Water,
    Mud,
}

/// Immutable per-material constants. Units are dimensionless 0..1 unless noted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialProps {
    /// Relative bulk density (water = 1).
    pub density: f32,
    /// Tangential traction a wheel or foot gets from this surface.
    pub friction: f32,
    /// Fraction of normal speed kept after an impact.
    pub restitution: f32,
    /// Resistance to cratering, fracture and wear.
    pub hardness: f32,
    /// How readily the material ignites and sustains a flame.
    pub flammability: f32,
    /// Fraction of a surface that can be lifted as fine airborne particles.
    pub dust_yield: f32,
    /// How long water stays in the surface (0 = sheds instantly).
    pub porosity: f32,
    /// How much a passing air current moves a standing element (foliage high).
    pub airflow_response: f32,
    /// Surface albedo used to tint light bounce and debris.
    pub albedo: [f32; 3],
}

impl Material {
    /// The same liquid film connects otherwise insulating neighbours.
    pub fn conductance(self, saturation: f32) -> f32 {
        let dry = match self {
            Self::Metal => 1.,
            Self::Water => 0.85,
            Self::Flesh => 0.48,
            Self::Mud => 0.32,
            _ => 0.,
        };
        f32::max(dry, saturation.clamp(0., 1.) * 0.78)
    }

    pub fn thermal_capacity(self) -> f32 {
        match self {
            Self::Water => 3.,
            Self::Snow => 1.6,
            _ => (self.props().density / 1.5).sqrt().clamp(0.65, 1.6),
        }
    }

    pub const ALL: [Material; 12] = [
        Material::Soil,
        Material::Turf,
        Material::Sand,
        Material::Snow,
        Material::Stone,
        Material::Concrete,
        Material::Metal,
        Material::Wood,
        Material::Foliage,
        Material::Flesh,
        Material::Water,
        Material::Mud,
    ];

    pub const fn props(self) -> MaterialProps {
        #[allow(clippy::too_many_arguments)]
        const fn p(
            density: f32,
            friction: f32,
            restitution: f32,
            hardness: f32,
            flammability: f32,
            dust_yield: f32,
            porosity: f32,
            airflow_response: f32,
            albedo: [f32; 3],
        ) -> MaterialProps {
            MaterialProps {
                density,
                friction,
                restitution,
                hardness,
                flammability,
                dust_yield,
                porosity,
                airflow_response,
                albedo,
            }
        }
        match self {
            Material::Soil => p(1.5, 0.70, 0.10, 0.30, 0.0, 0.55, 0.55, 0.0, [0.42, 0.33, 0.24]),
            Material::Turf => p(1.3, 0.75, 0.12, 0.25, 0.25, 0.20, 0.65, 0.35, [0.33, 0.40, 0.21]),
            Material::Sand => p(1.6, 0.55, 0.05, 0.10, 0.0, 1.00, 0.25, 0.0, [0.76, 0.67, 0.50]),
            Material::Snow => p(0.4, 0.30, 0.02, 0.05, 0.0, 0.80, 0.90, 0.0, [0.92, 0.94, 0.97]),
            Material::Stone => p(2.6, 0.80, 0.45, 0.90, 0.0, 0.10, 0.05, 0.0, [0.50, 0.48, 0.45]),
            Material::Concrete => p(2.4, 0.85, 0.35, 0.80, 0.0, 0.25, 0.15, 0.0, [0.60, 0.59, 0.56]),
            Material::Metal => p(7.8, 0.60, 0.55, 1.00, 0.0, 0.0, 0.0, 0.0, [0.45, 0.46, 0.48]),
            Material::Wood => p(0.7, 0.65, 0.30, 0.40, 0.70, 0.15, 0.35, 0.10, [0.45, 0.32, 0.20]),
            Material::Foliage => p(0.5, 0.50, 0.10, 0.05, 0.90, 0.05, 0.50, 1.00, [0.25, 0.36, 0.16]),
            Material::Flesh => p(1.0, 0.70, 0.15, 0.15, 0.10, 0.0, 0.40, 0.05, [0.55, 0.42, 0.36]),
            Material::Water => p(1.0, 0.10, 0.0, 0.0, 0.0, 0.0, 1.00, 0.60, [0.18, 0.27, 0.30]),
            Material::Mud => p(1.7, 0.35, 0.02, 0.15, 0.0, 0.05, 0.95, 0.0, [0.30, 0.24, 0.17]),
        }
    }

    /// Classify a terrain tile class or template name by its words. This is
    /// the single place names become properties; callers cache the result.
    pub fn classify(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        Self::classify_lower(&name)
    }

    fn classify_lower(name: &str) -> Self {
        Self::classify_words(
            |words| words.iter().any(|word| name.contains(word)),
            || has_rock(name),
        )
    }

    fn classify_words(has: impl Fn(&[&str]) -> bool, rock: impl FnOnce() -> bool) -> Self {
        if has(&["water", "ocean", "river", "lake"]) {
            Material::Water
        } else if has(&["mud", "swamp", "marsh"]) {
            Material::Mud
        } else if has(&["snow", "ice", "frost"]) {
            Material::Snow
        } else if has(&["sand", "dune", "beach", "desert"]) {
            Material::Sand
        } else if has(&["grass", "meadow", "field", "lawn"]) {
            Material::Turf
        } else if has(&["tree", "shrub", "bush", "palm", "hedge", "foliage", "plant", "cactus"]) {
            Material::Foliage
        } else if has(&["stone", "boulder", "cliff", "granite"]) || rock() {
            Material::Stone
        } else if has(&["pavement", "concrete", "asphalt", "road", "brick", "cement"]) {
            Material::Concrete
        } else if has(&["metal", "steel", "iron", "barrel", "container", "fence"]) {
            Material::Metal
        } else if has(&["wood", "plank", "crate", "log", "hut"]) {
            Material::Wood
        } else {
            Material::Soil
        }
    }

    fn classify_body_lower(lower: &str) -> Self {
        let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
        if has(&["stone", "boulder"]) || has_rock(lower) {
            Material::Stone
        } else if has(&["tree", "shrub", "bush", "palm", "hedge", "cactus"]) {
            Material::Foliage
        } else {
            Self::classify_lower(lower)
        }
    }

    /// Classify a body (scenery, prop) by name. Solid bodies win over the
    /// coating words of their variants: a snowy rock is still a rock.
    pub fn classify_body(name: &str) -> Self {
        if name.is_ascii() && name.len() <= 128 {
            let mut buf = [0u8; 128];
            let len = name.len();
            for (dst, &src) in buf[..len].iter_mut().zip(name.as_bytes()) {
                *dst = src.to_ascii_lowercase();
            }
            // SAFETY: all input bytes are ASCII, and to_ascii_lowercase preserves ASCII validity.
            let lower = std::str::from_utf8(&buf[..len]).expect("ascii lowercase bytes");
            return Self::classify_body_lower(lower);
        }
        let lower = name.to_ascii_lowercase();
        Self::classify_body_lower(&lower)
    }

    /// Ground names can combine several materials. Prefer the travelled
    /// surface of a road over the landscape in its name.
    pub fn from_tile(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        let has = |words: &[&str]| {
            words.iter().any(|word| tile_has_word(name, &lower, word))
        };
        if has(&["dirt", "gravel"]) {
            Self::Soil
        } else if has(&["sand"]) {
            Self::Sand
        } else if has(&[
            "asphalt", "pavement", "road", "lane", "sidewalk", "parking", "parkspace",
            "helipad", "cobble", "street",
        ]) {
            Self::Concrete
        } else {
            Self::classify_words(has, || has(&["rock"]))
        }
    }

    /// Authored drive acceleration assumes firm paving. Normalize the
    /// geometric mean contact friction against the same tyre on paving.
    pub fn drive_grip(self, wetness: f32) -> f32 {
        (self.props().friction / Self::Concrete.props().friction).sqrt().min(1.)
            * self.wet_grip_factor(wetness)
    }

    fn wet_grip_factor(self, wetness: f32) -> f32 {
        1. - 0.35 * wetness.clamp(0., 1.) * (1. - self.props().porosity)
    }

    /// Walking pace on this ground relative to the authored infantry speed,
    /// which assumes firm footing. Feet sink in sand, snow and mud and wade
    /// through shallows; rain turns porous loose ground heavier still.
    pub fn footing(self, wetness: f32) -> f32 {
        let base = match self {
            Material::Sand => 0.85,
            Material::Snow => 0.75,
            Material::Mud => 0.65,
            Material::Water => 0.7,
            Material::Foliage => 0.9,
            _ => 1.,
        };
        let soak = if self.is_loose_ground() { 0.15 * self.props().porosity } else { 0. };
        base * (1. - soak * wetness.clamp(0., 1.))
    }

    /// Rebound of a falling body relative to the authored ground stiffness,
    /// which assumes ordinary soil. Hard ground returns more, sand, snow and
    /// mud swallow the impact, and water in the pores deadens any of them.
    pub fn ground_rebound(self, wetness: f32) -> f32 {
        let soil = Self::Soil.props().restitution;
        let props = self.props();
        (props.restitution / soil).sqrt().clamp(0.5, 1.6)
            * (1. - 0.3 * wetness.clamp(0., 1.) * props.porosity)
    }

    /// Material of a thrown debris chunk from its model name. Retail W3D
    /// names lead with a side letter, then V for vehicles and B for
    /// buildings; anything else falls back to the words in the name.
    /// Unknown chunks keep the authored behaviour.
    pub fn classify_debris(model: &str) -> Option<Self> {
        let bytes = model.as_bytes();
        if bytes.len() >= 2 {
            match (bytes[0].to_ascii_lowercase(), bytes[1].to_ascii_lowercase()) {
                (b'a' | b'n' | b'u' | b'c', b'v') => return Some(Material::Metal),
                (b'a' | b'n' | b'u' | b'c', b'b') => return Some(Material::Concrete),
                _ => {}
            }
        }
        let named = Self::classify_body(model);
        (named != Material::Soil).then_some(named)
    }

    /// Rebound of a thrown chunk relative to the authored stiffness, which
    /// was tuned on masonry rubble: metal rings back up, wood and flesh
    /// land dead.
    pub fn body_rebound(self) -> f32 {
        (self.props().restitution / Material::Concrete.props().restitution).sqrt().clamp(0.6, 1.3)
    }

    /// Sliding drag on a thrown chunk relative to the authored friction,
    /// which was tuned on firm ground. Chunks plough into sand and mud,
    /// skate on snow and wet paving, and metal slides further than rubble.
    pub fn slide_drag(self, wetness: f32, chunk: Material) -> f32 {
        let plough = match self {
            Material::Mud => 2.2,
            Material::Water => 2.5,
            Material::Sand => 1.8,
            Material::Soil | Material::Foliage => 1.3,
            Material::Turf => 1.2,
            Material::Snow => 0.7,
            _ => 1.,
        };
        let body = (chunk.props().friction / Material::Concrete.props().friction).sqrt();
        let slick = if self.is_loose_ground() { 1. } else { self.wet_grip_factor(wetness) };
        (plough * body * slick).clamp(0.4, 2.5)
    }

    /// Soft or flooded ground swallows the knock of a landing body.
    pub fn muffles_impacts(self) -> bool {
        matches!(self, Material::Sand | Material::Snow | Material::Mud | Material::Water)
    }

    /// Soft surfaces deform, hold tracks and throw a dense plume.
    pub fn is_loose_ground(self) -> bool {
        matches!(self, Material::Soil | Material::Sand | Material::Snow | Material::Mud)
    }

    /// Fraction of the dry value retained once the surface is fully wet.
    pub fn wet_dust_factor(self) -> f32 {
        1. - 0.85 * self.props().porosity.min(1.)
    }
}

// Template names concatenate words. A rocket is not rock scenery.
fn has_rock(name: &str) -> bool {
    name.split("rocket").any(|part| part.contains("rock"))
}

/// Material stems usually start an asset word (GrassRock, Ice_02).
/// Some archives fold the case. Accept the authored compound qualifiers
/// there too, without treating arbitrary suffixes like office as ice.
fn tile_has_word(name: &str, lower: &str, word: &str) -> bool {
    let bytes = name.as_bytes();
    lower.match_indices(word).any(|(start, _)| {
        if word == "rock" && lower[start..].starts_with("rocket") {
            return false;
        }
        if start == 0 || !bytes[start - 1].is_ascii_alphabetic() {
            return true;
        }
        // A single variant letter can follow a number (Type17bsnowy).
        if start >= 2 && bytes[start - 2].is_ascii_digit() {
            return true;
        }
        if bytes[start].is_ascii_uppercase()
            && (bytes[start - 1].is_ascii_lowercase()
                || bytes.get(start + 1).is_some_and(u8::is_ascii_lowercase))
        {
            return true;
        }
        let prefix = &lower[..start];
        prefix == "t"
            || [
                "one", "two", "four", "six", "paved", "bridge", "wide", "greece", "strip",
                "grass", "sand", "road", "snow", "dark", "light", "wet", "dry", "rock",
            ]
            .iter()
            .any(|qualifier| prefix.ends_with(qualifier))
    })
}

/// Coarse size class read from authored names or extents. Mass, looseness
/// and the debris a body sheds all follow from this one value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum SizeClass {
    Small,
    #[default]
    Medium,
    Large,
}

impl SizeClass {
    pub fn classify(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        if name.contains("small") || name.contains("tiny") {
            SizeClass::Small
        } else if name.contains("large") || name.contains("huge") || name.contains("big") {
            SizeClass::Large
        } else {
            SizeClass::Medium
        }
    }

    pub fn from_radius(radius: f32) -> Self {
        if radius < 4. {
            SizeClass::Small
        } else if radius < 12. {
            SizeClass::Medium
        } else {
            SizeClass::Large
        }
    }
}

/// How a participant may move when another body touches it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mobility {
    /// Anchored scenery or structures. Never displaced by contact.
    Fixed,
    /// Unanchored scenery a chassis can shove along the ground.
    Loose,
    /// Legged bodies that step aside.
    Walker,
    /// Wheeled or tracked hulls.
    Chassis,
    /// Free aircraft that yield in three dimensions.
    Flying,
    /// Thrown or falling bodies owned by ballistic integration.
    Ballistic,
}

/// What currently carries a body's weight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Support {
    #[default]
    Terrain,
    Deck,
    Roof,
    Water,
    Air,
}

/// The complete physical description one system hands another. Derived per
/// query from immutable content plus the body's current state; never stored
/// in save games, so it cannot drift from the fields it summarizes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicalProfile {
    pub material: Material,
    pub size: SizeClass,
    pub mobility: Mobility,
    pub support: Support,
    pub mass: f32,
    pub radius: f32,
    pub height: f32,
    /// Heat above ambient, 0 = cold, 1 = burning.
    pub heat: f32,
    /// World velocity in units per second (Y up).
    pub velocity: [f32; 3],
    /// Water held by the body or its footing, 0 = dry, 1 = soaked.
    pub moisture: f32,
    /// Remaining structural integrity, 1 = intact, 0 = destroyed.
    pub integrity: f32,
}

/// What one body does to another when they meet. Every field is derived from
/// the two [`PhysicalProfile`]s and the closing speed, never from names.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ImpactOutcome {
    /// Kinetic energy available in the contact (mass units x (units/s)^2).
    pub energy: f32,
    /// Fraction of the struck body's integrity the contact removes.
    pub struck_damage: f32,
    /// Fraction of the striker's integrity the contact removes.
    pub striker_damage: f32,
    /// The struck body is unanchored and light enough to be pushed aside.
    pub displaces: bool,
    /// The struck body gives way completely (snaps, shatters, collapses).
    pub breaks: bool,
}

/// Fraction of a separation taken by the first mobile body. Bodies with
/// no specified inertia split the correction instead of producing NaNs.
pub fn mobile_yield_share(first: f32, second: f32) -> f32 {
    let total = first + second;
    if total > 0. { (second / total).clamp(0., 1.) } else { 0.5 }
}

impl PhysicalProfile {
    pub fn props(&self) -> MaterialProps {
        self.material.props()
    }

    /// Combined restitution of a contact (geometric mean, symmetric).
    pub fn restitution_with(&self, other: &PhysicalProfile) -> f32 {
        (self.props().restitution * other.props().restitution).sqrt()
    }

    /// Mass share this body yields in a two-body positional correction.
    pub fn yield_share(&self, other: &PhysicalProfile) -> f32 {
        match (self.mobility, other.mobility) {
            (Mobility::Fixed, _) => 0.,
            (_, Mobility::Fixed) => 1.,
            _ => mobile_yield_share(self.mass, other.mass),
        }
    }

    /// Inelastic contact between two surfaces. Return the changes in world
    /// velocity along their common normal, ordered (self, other). A resting
    /// pair or one sliding apart transmits no impulse. The caller owns any
    /// positional correction needed to undo this tick's overlap.
    pub fn couple(&self, other: &Self, toward_other: glam::Vec3) -> (glam::Vec3, glam::Vec3) {
        let Some(normal) = toward_other.try_normalize() else {
            return (glam::Vec3::ZERO, glam::Vec3::ZERO);
        };
        let relative = glam::Vec3::from(self.velocity) - glam::Vec3::from(other.velocity);
        let closing = normal * relative.dot(normal).max(0.);
        (-closing * self.yield_share(other), closing * other.yield_share(self))
    }

    /// Horizontal and vertical speed magnitude.
    pub fn speed(&self) -> f32 {
        let [x, y, z] = self.velocity;
        (x * x + y * y + z * z).sqrt()
    }

    pub fn momentum(&self) -> f32 {
        self.mass * self.speed()
    }

    /// How readily the body fails under load, 0 = indestructible, 1 = gives
    /// way at a touch. Soft materials and damaged bodies are fragile.
    pub fn fragility(&self) -> f32 {
        let hard = self.props().hardness;
        (1. - hard * (0.35 + 0.65 * self.integrity.clamp(0., 1.))).clamp(0., 1.)
    }

    /// Energy the body absorbs before it breaks: bulk times toughness.
    pub fn resistance(&self) -> f32 {
        let toughness = 0.05 + 0.95 * (1. - self.fragility());
        self.mass.max(1.0e-3) * toughness * BREAK_ENERGY_PER_MASS
    }

    /// Current readiness to catch fire, 0..1: flammable, dry and hot bodies
    /// ignite; water and stone do not.
    pub fn ignition_readiness(&self) -> f32 {
        let props = self.props();
        let dry = 1. - self.moisture.clamp(0., 1.);
        (props.flammability * dry * (0.5 + 0.5 * self.heat.clamp(0., 1.))).clamp(0., 1.)
    }

    /// Resolve this body striking `struck` at `closing_speed` (units/s along
    /// the contact normal). One rule for helicopters landing on tanks, hulls
    /// pushing rocks and logs, and debris hitting a wall.
    pub fn strike(&self, struck: &PhysicalProfile, closing_speed: f32) -> ImpactOutcome {
        let v = closing_speed.max(0.);
        if v <= 0. || self.mass <= 0. {
            return ImpactOutcome::default();
        }
        let m1 = self.mass.max(1.0e-3);
        let m2 = if struck.mobility == Mobility::Fixed {
            // Anchored bodies take the whole blow.
            f32::INFINITY
        } else {
            struck.mass.max(1.0e-3)
        };
        let reduced = if m2.is_finite() { m1 * m2 / (m1 + m2) } else { m1 };
        let bounce = self.restitution_with(struck);
        let energy = 0.5 * reduced * v * v * (1. - bounce * bounce);
        // Share the absorbed energy by how much each side yields.
        let (fs, ft) = (struck.fragility(), self.fragility());
        let struck_share = (fs + 0.05) / (fs + ft + 0.1);
        let struck_damage = (energy * struck_share / struck.resistance()).clamp(0., 1.);
        let striker_damage = (energy * (1. - struck_share) / self.resistance()).clamp(0., 1.);
        let breaks = struck_damage >= struck.integrity.clamp(0., 1.) && struck.integrity > 0.;
        let displaces = !breaks
            && matches!(struck.mobility, Mobility::Loose | Mobility::Ballistic)
            // Only relative motion into the contact does work. Two bodies
            // travelling together do not strike harder at highway speed.
            && m1 * v > struck.mass * struck.props().friction * DISPLACE_SPEED;
        ImpactOutcome { energy, struck_damage, striker_damage, displaces, breaks }
    }

    /// Radius used to resolve a contact against this body's footprint.
    pub fn contact_radius(&self) -> f32 {
        match (self.mobility, self.size) {
            (Mobility::Fixed, _) => self.radius.min(6.),
            _ => self.radius,
        }
    }
}

/// Kinetic energy per unit mass a fully tough body absorbs before failing.
/// One unit mass at 20 units/s carries 200; a hardened hull of the same mass
/// survives that, a sapling does not.
pub const BREAK_ENERGY_PER_MASS: f32 = 400.;
/// Speed at which a striker's momentum overcomes a loose body's footing.
pub const DISPLACE_SPEED: f32 = 2.;

/// Scenery that is neither authored nor alive: decide looseness from what it
/// is and how big it is, instead of a list of template names.
pub fn scenery_mobility(material: Material, size: SizeClass) -> Option<Mobility> {
    match material {
        Material::Stone => Some(if size == SizeClass::Small {
            Mobility::Loose
        } else {
            Mobility::Fixed
        }),
        _ => None,
    }
}

/// Representative mass for scenery without a PhysicsBehavior.
pub fn scenery_mass(material: Material, size: SizeClass) -> f32 {
    let volume = match size {
        SizeClass::Small => 1.,
        SizeClass::Medium => 8.,
        SizeClass::Large => 40.,
    };
    volume * material.props().density
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paved_tiles_and_roads_are_concrete_whatever_they_are_called() {
        for name in ["FourLane", "FourLaneDark", "Sidewalk", "ParkingLotType1a", "AsphaltType1", "Cobble01"] {
            assert_eq!(Material::from_tile(name), Material::Concrete, "{name}");
        }
        assert_eq!(Material::from_tile("DirtRoad2"), Material::Soil);
        assert_eq!(Material::from_tile("SandRoad1"), Material::Sand);
    }

    #[test]
    fn tile_words_respect_boundaries_and_case_folded_compounds() {
        for name in ["Office", "OFFICE_01", "Airplane", "Broadway", "Driver", "Rocket", "Spice"] {
            assert_eq!(Material::from_tile(name), Material::Soil, "{name}");
        }
        for (name, material) in [
            ("FourLaneDark", Material::Concrete),
            ("EuropeanBridgeTwoLane", Material::Concrete),
            ("EuropeanBridgeWideSNOWDeep", Material::Snow),
            ("GrassStripSnow", Material::Snow),
            ("CliffMediumType17bsnowy", Material::Snow),
            ("GrassSandTransitionType", Material::Sand),
            ("TBeachSand02", Material::Sand),
            ("StreetHoleCover", Material::Concrete),
            ("Ice_02", Material::Snow),
            ("PavedRoad", Material::Concrete),
            ("Airplane_Grass", Material::Turf),
            ("OfficeBrick", Material::Concrete),
        ] {
            assert_eq!(Material::from_tile(name), material, "{name}");
        }
        for name in ["fourlanedark", "europeanbridgetwolane", "pavedroad"] {
            assert_eq!(Material::from_tile(name), Material::Concrete, "{name}");
        }
    }

    #[test]
    fn names_become_materials_once() {
        assert_eq!(Material::classify("RockClusterSmall01"), Material::Stone);
        assert_eq!(Material::classify("RockClusterLargeSnow01"), Material::Snow);
        assert_eq!(Material::classify("TBeachSand02"), Material::Sand);
        assert_eq!(Material::classify("GrassMeadow"), Material::Turf);
        assert_eq!(Material::classify("TreePalm03"), Material::Foliage);
        assert_eq!(Material::classify("AsphaltRoad"), Material::Concrete);
        assert_eq!(Material::classify("Unknown"), Material::Soil);
        assert_eq!(Material::classify_body("RockClusterLargeSnow01"), Material::Stone);
        assert_eq!(Material::classify_body("Rocks2Brown"), Material::Stone);
        assert_eq!(Material::classify_body("TreeSnowPine"), Material::Foliage);
        assert_eq!(SizeClass::classify("RockClusterSmallSnow01"), SizeClass::Small);
        assert_eq!(SizeClass::classify("Rocks1Brown"), SizeClass::Medium);
    }

    #[test]
    fn equipment_does_not_acquire_scenery_contacts() {
        for name in ["GLAVehicleRocketBuggy", "RocketPodSmall", "RocketFence"] {
            assert_ne!(Material::classify(name), Material::Stone);
            assert_ne!(Material::classify_body(name), Material::Stone);
        }
        assert_eq!(Material::classify_body("RockClusterSmall01"), Material::Stone);
    }

    #[test]
    fn scenery_looseness_follows_material_and_size() {
        assert_eq!(scenery_mobility(Material::Stone, SizeClass::Small), Some(Mobility::Loose));
        assert_eq!(scenery_mobility(Material::Stone, SizeClass::Large), Some(Mobility::Fixed));
        assert_eq!(scenery_mobility(Material::Foliage, SizeClass::Small), None);
        assert!(scenery_mass(Material::Stone, SizeClass::Large) > scenery_mass(Material::Stone, SizeClass::Small));
    }

    fn body(material: Material, mobility: Mobility, mass: f32) -> PhysicalProfile {
        PhysicalProfile {
            material,
            size: SizeClass::Medium,
            mobility,
            support: Support::Terrain,
            mass,
            radius: 3.,
            height: 2.,
            heat: 0.,
            velocity: [0.; 3],
            moisture: 0.,
            integrity: 1.,
        }
    }

    #[test]
    fn inelastic_contact_is_symmetric_and_preserves_tangential_motion() {
        use glam::Vec3;
        let mut hull = body(Material::Metal, Mobility::Chassis, 40.);
        let mut load = body(Material::Wood, Mobility::Loose, 10.);
        hull.velocity = [14., -3., 57.];
        load.velocity = [4., 0., -11.];
        let (a, b) = hull.couple(&load, Vec3::X * 5.);
        assert_eq!(a, -2. * Vec3::X);
        assert_eq!(b, 8. * Vec3::X);
        assert_eq!(a * hull.mass + b * load.mass, Vec3::ZERO);
        assert_eq!(load.couple(&hull, -Vec3::X), (b, a));
        assert_eq!(load.couple(&hull, Vec3::X), (Vec3::ZERO, Vec3::ZERO));
        assert_eq!(hull.couple(&load, Vec3::ZERO), (Vec3::ZERO, Vec3::ZERO));
        assert!(!hull.strike(&load, 0.01).displaces);
        load.mobility = Mobility::Fixed;
        assert_eq!(hull.couple(&load, Vec3::X), (-10. * Vec3::X, Vec3::ZERO));
    }

    #[test]
    fn outcomes_follow_properties_not_names() {
        let tank = body(Material::Metal, Mobility::Chassis, 60.);
        let tree = body(Material::Foliage, Mobility::Fixed, 4.);
        let stone = body(Material::Stone, Mobility::Loose, 6.);
        let wall = body(Material::Concrete, Mobility::Fixed, 400.);
        let soldier = body(Material::Flesh, Mobility::Walker, 1.);

        // A tank snaps a tree at walking pace; a soldier does not.
        assert!(tank.strike(&tree, 6.).breaks);
        assert!(!soldier.strike(&tree, 6.).breaks);
        // A small stone gives way to a hull, not to a walker's brush.
        assert!(tank.strike(&stone, 4.).displaces);
        assert!(!soldier.strike(&stone, 1.).displaces);
        // A wall survives a crawl but takes damage from a fast heavy body.
        let crawl = tank.strike(&wall, 1.);
        assert!(!crawl.breaks && !crawl.displaces);
        assert!(tank.strike(&wall, 30.).struck_damage > crawl.struck_damage);
        // Harder strikes always do at least as much.
        for v in [0., 1., 5., 20., 60.] {
            let a = tank.strike(&tree, v);
            let b = tank.strike(&tree, v + 1.);
            assert!(b.energy >= a.energy && b.struck_damage >= a.struck_damage);
        }
        // Nothing happens without closing speed.
        assert_eq!(tank.strike(&wall, 0.), ImpactOutcome::default());
    }

    #[test]
    fn damage_weakens_and_water_protects() {
        let tank = body(Material::Metal, Mobility::Chassis, 60.);
        let mut house = body(Material::Wood, Mobility::Fixed, 200.);
        let fresh = tank.strike(&house, 10.).struck_damage;
        house.integrity = 0.3;
        assert!(house.fragility() > body(Material::Wood, Mobility::Fixed, 200.).fragility());
        assert!(tank.strike(&house, 10.).struck_damage >= fresh);
        let mut grass = body(Material::Foliage, Mobility::Fixed, 1.);
        let dry = grass.ignition_readiness();
        grass.moisture = 1.;
        assert!(grass.ignition_readiness() < dry && grass.ignition_readiness() == 0.);
        assert_eq!(body(Material::Stone, Mobility::Fixed, 1.).ignition_readiness(), 0.);
        grass.moisture = 0.;
        grass.heat = 1.;
        assert!(grass.ignition_readiness() > dry);
    }

    #[test]
    fn hard_ground_returns_more_of_a_fall_than_loose_or_wet_ground() {
        let r = |m: Material| m.ground_rebound(0.);
        assert_eq!(r(Material::Soil), 1.);
        assert!(r(Material::Concrete) > r(Material::Turf) && r(Material::Turf) > r(Material::Soil));
        assert!(r(Material::Soil) > r(Material::Sand) && r(Material::Sand) > r(Material::Mud));
        assert!(Material::Sand.ground_rebound(1.) < r(Material::Sand));
        assert_eq!(Material::Metal.ground_rebound(1.), r(Material::Metal), "no pores, no water");
        for m in Material::ALL {
            assert!((0.3..=1.6).contains(&m.ground_rebound(1.)), "{m:?}");
        }
    }

    #[test]
    fn feet_sink_in_soft_ground_and_rain_makes_it_heavier() {
        assert_eq!(Material::Concrete.footing(1.), 1.);
        assert_eq!(Material::Soil.footing(0.), 1.);
        assert!(Material::Sand.footing(0.) > Material::Snow.footing(0.));
        assert!(Material::Snow.footing(0.) > Material::Mud.footing(0.));
        assert!(Material::Soil.footing(1.) < Material::Soil.footing(0.));
        for m in Material::ALL {
            assert!((0.5..=1.).contains(&m.footing(1.)), "{m:?}");
        }
    }

    #[test]
    fn debris_chunks_take_their_material_from_the_model_name() {
        assert_eq!(Material::classify_debris("AVTankDebris1"), Some(Material::Metal));
        assert_eq!(Material::classify_debris("NBBarracks_D"), Some(Material::Concrete));
        assert_eq!(Material::classify_debris("DebrisBarrel"), Some(Material::Metal));
        assert_eq!(Material::classify_debris("WoodCrateChunk"), Some(Material::Wood));
        assert_eq!(Material::classify_debris("GenericChunk"), None);
        assert_eq!(Material::Concrete.body_rebound(), 1.);
        assert!(Material::Metal.body_rebound() > 1.);
        assert!(Material::Wood.body_rebound() < 1.);
    }

    #[test]
    fn chunks_plough_into_soft_ground_and_skate_on_snow() {
        let rubble = Material::Concrete;
        assert_eq!(Material::Concrete.slide_drag(0., rubble), 1.);
        assert!(Material::Sand.slide_drag(0., rubble) > Material::Soil.slide_drag(0., rubble));
        assert!(Material::Snow.slide_drag(0., rubble) < 1.);
        assert!(Material::Concrete.slide_drag(1., rubble) < 1., "wet paving is slick");
        assert!(Material::Concrete.slide_drag(0., Material::Metal) < 1., "metal slides further");
        assert!(Material::Mud.muffles_impacts() && !Material::Stone.muffles_impacts());
    }
}
