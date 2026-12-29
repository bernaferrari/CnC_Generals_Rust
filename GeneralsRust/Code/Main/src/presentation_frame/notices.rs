//! What the whole table is told: a crate on its way, who is taking it, and
//! whose last buildings lie open. Frozen with the frame that shows them.
use crate::game_logic::GameLogic;
use crate::game_logic::air_drops::{CIRCLE, HOLD, Prize, Stage};
use glam::Vec3;
use serde::{Deserialize, Serialize};

const SECOND: u32 = 30;
const TAKEN_SHOWS: u32 = 7 * SECOND;
const BASE_SHOWS: u32 = 12 * SECOND;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MatchNotices {
    pub drop: Option<DropNotice>,
    pub bases: Vec<BaseNotice>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DropState {
    /// Seconds until it is on the ground.
    Coming(u32),
    /// On the ground, and nobody has it.
    Waiting,
    Contested,
    /// How much of the time is done.
    Held { by: Side, share: f32 },
    /// Over, and who got it.
    Taken(Option<Side>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Side { pub name: String, pub color: (u8, u8, u8), pub local: bool }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DropNotice {
    pub at: Vec3,
    pub money: u32,
    /// Who jumps out of the crate, and how many.
    pub template: String,
    pub count: u32,
    /// Their picture, by name.
    pub art: Option<String>,
    pub state: DropState,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BaseNotice { pub of: Side, pub buildings: usize, pub at: Vec3 }

impl DropNotice {
    /// The ground that has to be held, and whose colour it has for now.
    pub(crate) fn circle(&self) -> Option<(f32, [f32; 4])> {
        let warm = [1., 0.72, 0.3, 0.55];
        let color = match &self.state {
            DropState::Coming(_) | DropState::Waiting => warm,
            DropState::Contested => [1., 0.3, 0.2, 0.7],
            DropState::Held { by, .. } => {
                let (r, g, b) = by.color;
                // Dark player colours would vanish on the ground.
                let lift = |c: u8| f32::from(c) / 255. * 0.75 + 0.25;
                [lift(r), lift(g), lift(b), 0.75]
            }
            DropState::Taken(_) => return None,
        };
        Some((CIRCLE, color))
    }
}

impl MatchNotices {
    pub(super) fn read(world: &GameLogic, viewer: u32) -> Self {
        let now = world.get_frame();
        let side = |id: u32| world.get_player(id)
            .map(|p| Side { name: p.name.clone(), color: p.color_rgb, local: id == viewer });
        let notice = |at, prize: &Prize, state| {
            let (money, template, count) = match prize {
                Prize::Money(amount) => (*amount, String::new(), 0),
                Prize::Squad { template, count } => (0, template.clone(), *count),
                Prize::Vehicle { template } => (0, template.clone(), 1),
            };
            let art = world.planned_cameo(&template);
            DropNotice { at, money, template, count, art, state }
        };
        let drops = &world.logistics.field_operations.air_drops;
        let drop = if let Some(live) = &drops.live {
            let state = if !matches!(live.stage, Stage::Landed { .. }) {
                DropState::Coming(live.lands.saturating_sub(now).div_ceil(SECOND))
            } else if live.contested {
                DropState::Contested
            } else {
                live.holder.filter(|_| live.held > 0).and_then(side)
                    .map_or(DropState::Waiting, |by| DropState::Held { by, share: (live.held as f32 / HOLD as f32).min(1.) })
            };
            Some(notice(live.site, &live.prize, state))
        } else {
            drops.last.as_ref().filter(|t| now < t.frame + TAKEN_SHOWS)
                .map(|t| notice(t.at, &t.prize, DropState::Taken(t.by.and_then(side))))
        };
        let bases = world.logistics.field_operations.last_bases.cornered()
            .filter(|(id, c)| *id != viewer && now < c.since + BASE_SHOWS)
            .filter_map(|(id, c)| Some(BaseNotice { of: side(id)?, buildings: c.buildings, at: c.at })).collect();
        Self { drop, bases }
    }
}
