//! What kind of war the computer player wants to fight.
//!
//! Every match he takes up a style: masses of infantry, tanks, the air, early
//! raids, or a long build-up. He keeps to it for some minutes and then thinks
//! again, sooner when he is losing with it. Within his style he buys what
//! answers the army he has seen: rockets against tanks, guns against infantry.
use super::*;
use crate::game_logic::ThingTemplate;
use generals_sim::damage::DamageType;
use generals_sim::weapon::WeaponAntiMask;

/// The three kinds of troops, in the order used by all the tables here.
pub(super) const ARMS: usize = 3;
const FOOT: usize = 0;
const ARMOR: usize = 1;
const AIR: usize = 2;

pub(super) fn arm(is: impl Fn(KindOf) -> bool) -> usize {
    if is(KindOf::Aircraft) { AIR } else if is(KindOf::Infantry) { FOOT } else { ARMOR }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum Style {
    /// A bit of everything.
    #[default]
    Mixed,
    /// Many men, cheap and everywhere.
    Infantry,
    /// Tanks and whatever else rolls.
    Armor,
    /// Planes and helicopters, with just enough on the ground.
    Air,
    /// Small groups, early and often, after supplies.
    Raids,
    /// Few battles at first, then one big one.
    BuildUp,
}

impl Style {
    const ALL: [Self; 6] = [Self::Mixed, Self::Infantry, Self::Armor, Self::Air, Self::Raids, Self::BuildUp];

    /// How much he likes infantry, vehicles and aircraft.
    fn taste(self) -> [f32; ARMS] {
        match self {
            Self::Mixed => [1.0, 1.0, 1.0],
            Self::Infantry => [2.6, 0.6, 0.6],
            Self::Armor => [0.5, 2.2, 0.6],
            Self::Air => [0.8, 0.7, 3.5],
            Self::Raids => [1.2, 1.4, 0.8],
            Self::BuildUp => [0.8, 1.3, 1.5],
        }
    }

    /// Size of his marches, compared to a mixed army's.
    pub(super) fn wave(self) -> f32 {
        match self {
            Self::Raids => 0.65,
            Self::BuildUp => 1.5,
            Self::Infantry => 1.25,
            _ => 1.0,
        }
    }

    /// How much better he wants to be before he leaves.
    pub(super) fn caution(self) -> f32 {
        match self {
            Self::Raids => 0.75,
            Self::BuildUp => 1.15,
            _ => 1.0,
        }
    }

    /// Raiders go for what earns the enemy his money.
    pub(super) fn hunts_supplies(self) -> f32 {
        if self == Self::Raids { 1.7 } else { 1.0 }
    }

    pub(super) fn planes(self) -> usize {
        match self {
            Self::Air => 14,
            Self::Infantry | Self::Armor => 5,
            _ => 8,
        }
    }

    /// Factories worth another one when there is money to spare, best first.
    pub(super) fn factories(self) -> [(KindOf, usize); 4] {
        use KindOf::{FSAirfield as Air, FSBarracks as Barracks, FSWarFactory as War};
        match self {
            Self::Infantry => [(Barracks, 3), (War, 2), (Air, 1), (War, 3)],
            Self::Armor => [(War, 3), (Air, 1), (War, 4), (Barracks, 2)],
            Self::Air => [(Air, 2), (War, 2), (Air, 3), (War, 3)],
            _ => [(Air, 1), (War, 3), (Barracks, 2), (Air, 2)],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Strategy {
    pub(super) style: Style,
    /// When he thinks again. Zero before the first time.
    until: u32,
    /// Marches that ended in retreat since he took up this style.
    pub(super) beaten: u32,
    /// The enemy's infantry, vehicles and aircraft, as far as he has seen them.
    pub(super) seen: [f32; ARMS],
}

impl Strategy {
    /// A mixed army for the whole test.
    #[cfg(test)]
    pub(super) fn settled() -> Self { Self { until: u32::MAX, ..Self::default() } }

    /// What he sees now, and slowly less of what he saw before.
    pub(super) fn remember(&mut self, now: [f32; ARMS]) {
        for (old, now) in self.seen.iter_mut().zip(now) { *old = (*old * 0.996).max(now); }
    }

    /// Whether it is time for something else, and what.
    pub(super) fn think(&mut self, world: &GameLogic, can_fly: bool) {
        // A style that loses is given up early, but not at the first setback.
        const LOST: u32 = 2;
        const MINUTE: u32 = 60 * 30;
        let now = world.timing.frame;
        let first = self.until == 0;
        if now < self.until && self.beaten < LOST { return; }
        let beaten = self.beaten >= LOST;
        self.beaten = 0;
        self.until = now + world.timing.logic_random.next_int(3 * MINUTE as i32, 6 * MINUTE as i32) as u32;
        // What has worked may well go on for another while.
        if !first && !beaten && world.timing.logic_random.next_int(0, 2) == 0 { return; }
        let styles: Vec<_> = Style::ALL.into_iter().filter(|&style| (first || style != self.style)
            && (can_fly || style != Style::Air)
            // Building up in peace is something for the beginning.
            && (style != Style::BuildUp || now < 10 * MINUTE)).collect();
        // Rather one that suits the enemy he has seen, but never surely.
        let weight = |style: Style| 100 + (100. * self.suits(style)) as i32;
        let total: i32 = styles.iter().map(|&style| weight(style)).sum();
        let mut draw = world.timing.logic_random.next_int(0, total - 1);
        for style in styles {
            if draw < weight(style) { self.style = style; return; }
            draw -= weight(style);
        }
    }

    /// How well a style goes against the enemy's army, from 0 to about 2.
    fn suits(&self, style: Style) -> f32 {
        let all: f32 = self.seen.iter().sum();
        if all < 1_000. { return 1.; }
        let [foot, armor, air] = self.seen.map(|part| part / all);
        match style {
            // Rocket teams are cheap and tanks are not.
            Style::Infantry => 2. * armor + 0.5 * air,
            Style::Armor => 1.4 * foot + 0.7 * armor,
            // Few eyes on the sky.
            Style::Air => 1.6 * armor + 0.4 * foot,
            Style::Mixed => 0.6 + 1.4 * air,
            Style::Raids | Style::BuildUp => 0.8,
        }
    }

    /// How gladly he buys one of these now.
    pub(super) fn wants(&self, world: &GameLogic, template: &ThingTemplate) -> f32 {
        let taste = self.style.taste()[arm(|kind| template.is_kind_of(kind))];
        let all: f32 = self.seen.iter().sum();
        // Nothing seen yet: any army will do.
        let known = (all / 4_000.).min(1.);
        if known <= 0. { return taste; }
        let good = good_against(world, template);
        let answer: f32 = self.seen.iter().zip(good).map(|(seen, good)| seen / all * good).sum();
        taste * (1. - known + known * answer * answer)
    }
}

/// How much a unit does against infantry, vehicles and aircraft: 1 is fair.
fn good_against(world: &GameLogic, template: &ThingTemplate) -> [f32; ARMS] {
    let names = [&template.weapons.primary_weapon_name, &template.weapons.secondary_weapon_name];
    let mut good = [0f32; ARMS];
    for rule in names.into_iter().flatten().filter_map(|name| world.rules.combat_rules.weapon_definitions.as_ref()?.get_by_name(name)) {
        let [foot, armor] = match rule.damage_type {
            DamageType::SmallArms | DamageType::Gattling | DamageType::ComancheVulcan | DamageType::Sniper | DamageType::Flame
            | DamageType::MolotovCocktail | DamageType::Poison | DamageType::Radiation | DamageType::Melee => [1.5, 0.5],
            DamageType::ArmorPiercing | DamageType::InfantryMissile | DamageType::JetMissiles | DamageType::StealthJetMissiles => [0.5, 1.5],
            _ => [1.0, 1.0],
        };
        if rule.anti_mask.contains(WeaponAntiMask::GROUND) {
            good[FOOT] = good[FOOT].max(foot);
            good[ARMOR] = good[ARMOR].max(armor);
        }
        if rule.anti_mask.contains(WeaponAntiMask::AIRBORNE_VEHICLE) { good[AIR] = 1.8; }
    }
    if good == [0.; ARMS] { [1.; ARMS] } else { good.map(|part| part.max(0.2)) }
}

impl AIPlayer {
    /// Which of several scripted teams to raise next. The scripts name the good
    /// mixtures and their rank; his style and the enemy decide among them.
    pub(super) fn pick_team(&self, world: &GameLogic, teams: &[(String, i32)]) -> Option<String> {
        let highest = teams.iter().map(|team| team.1).max()?;
        let weights: Vec<i32> = teams.iter().map(|(name, rank)| {
            let (mut price, mut liked) = (0., 0.);
            for (unit, least, most) in self.prototype_unit_infos(name) {
                let Some(template) = world.definitions.templates.get(&unit) else { continue };
                let cost = template.construction.build_cost.supplies.max(100) as f32 * (least + most).max(1) as f32;
                price += cost;
                liked += cost * self.general.strategy.wants(world, template);
            }
            let liked = if price > 0. { liked / price } else { 1. };
            let rank = 1. / (1. + (highest - rank).max(0) as f32 / 5.);
            1 + (1_000. * liked * liked * rank) as i32
        }).collect();
        let mut draw = world.timing.logic_random.next_int(0, weights.iter().sum::<i32>() - 1);
        teams.iter().zip(weights).find(|(_, weight)| { let here = draw < *weight; draw -= weight; here }).map(|(team, _)| team.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_does_not_last_and_a_losing_one_even_less() {
        let mut world = GameLogic::new();
        world.set_logic_random_seed(7);
        let mut strategy = Strategy::default();
        let mut tried = std::collections::BTreeSet::new();
        for minute in 0..60 {
            world.timing.frame = minute * 60 * 30;
            strategy.think(&world, true);
            tried.insert(format!("{:?}", strategy.style));
        }
        assert!(tried.len() >= 4, "only {tried:?} in an hour");
        let (before, until) = (strategy.style, strategy.until);
        strategy.beaten = 2;
        strategy.think(&world, true);
        assert_ne!(strategy.style, before);
        assert!(world.timing.frame <= until, "long before he would have thought again");
    }

    #[test]
    fn matches_do_not_open_alike() {
        let first = |seed| {
            let mut world = GameLogic::new();
            world.set_logic_random_seed(seed);
            let mut strategy = Strategy::default();
            strategy.think(&world, false);
            format!("{:?}", strategy.style)
        };
        let openings: std::collections::BTreeSet<_> = (1..40).map(first).collect();
        assert_eq!(openings.len(), 5, "every style but the air: {openings:?}");
    }
}
