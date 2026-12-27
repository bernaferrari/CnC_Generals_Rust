//! The whole visible life of a building, from the first plan to the last
//! plank. Everything around a building asks here and nowhere else: the
//! see-through plan, the fence, the scaffolding, the people, the crane, the
//! dust and the way the walls appear. So all of it starts, stops and turns
//! round together, for every building of every side.
//!
//! Pure functions of what the simulation says and of time. Nothing here is
//! ever read back by the simulation.

/// How see-through a plan is, wherever it is drawn.
pub(crate) const PLAN_OPACITY: f32 = 0.45;
/// The walls stay clear of the scaffolding for this share of the work.
const WALLS_FROM: f32 = 0.12;
const WALLS_TO: f32 = 0.88;
/// Seconds that a fence takes to unfold around the site.
const FENCE_UP: f32 = 1.2;
/// Until everybody has left a finished site.
const TIDY: f32 = 8.;
/// Until nothing is left of a site that came down.
const WRECK: f32 = 10.;
/// The simulation holds a sold building for a while, takes it down, and
/// waits again before it removes it.
const SALE_WAITS: f32 = 1.5;
const SALE_TAKES: f32 = 3.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Ordered, and nobody has touched the ground yet.
    #[default]
    Planned,
    Building,
    /// Done. The site around it is cleared away.
    Finishing,
    /// Taken down in good order, from the roof to the ground.
    Selling,
    /// Killed before it was done.
    Falling,
    /// Called off: everything folds up again and leaves.
    Dropped,
    /// Nothing around it any more.
    Quiet,
}

/// What the simulation says about a building right now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Facts {
    pub under_construction: bool,
    pub sold: bool,
    pub killed: bool,
    /// The simulation no longer has it.
    pub gone: bool,
    /// Still only a plan, and not one that this player may see.
    pub secret: bool,
    /// 0 to 1.
    pub percent: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Life {
    pub stage: Stage,
    /// Share of the building that stands.
    pub done: f32,
    /// Seconds in this stage.
    pub since: f32,
    /// Seconds that builders were at work here.
    pub worked: f32,
    /// Seconds since the last bit of progress.
    pub idle: f32,
    /// Seconds that the fence has had to unfold. It goes up with the plan,
    /// and there is only ever one.
    pub fenced: f32,
    /// How far the work was when it ended. What did not stand by then does not
    /// go up any more, however sudden the end was.
    pub reached: f32,
    secret: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hands { None, Working, Leaving, Fleeing }

/// What to show of the building and around it. Shares run from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    /// How clearly the plan shows where nothing stands yet.
    pub plan: f32,
    /// Steel frame, and the cladding that follows it.
    pub steel: f32,
    pub walls: f32,
    /// The building's own fences and gratings are fitted last.
    pub trim: f32,
    pub fence: f32,
    pub scaffold: f32,
    pub crane: f32,
    pub hands: Hands,
    /// A gleam that runs up the finished building.
    pub gleam: Option<f32>,
    /// Seconds since the site was struck down.
    pub fall: Option<f32>,
}

pub(crate) fn ease(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Life {
    /// First sight of a building, at whatever point of its life.
    pub(crate) fn begin(facts: Facts) -> Self {
        let midway = facts.percent > 0.04;
        if facts.sold {
            // Loaded in the middle of a sale: take up where it was.
            let since = if facts.percent < 0.998 { SALE_WAITS + (1. - facts.percent) * SALE_TAKES } else { 0. };
            return Self { stage: Stage::Selling, done: facts.percent, since, reached: facts.percent, ..Self::default() };
        }
        let stage = if facts.percent > 0. { Stage::Building } else { Stage::Planned };
        let worked = if midway { 60. } else { 0. };
        Self { stage, done: facts.percent, since: worked, worked, idle: 0., fenced: worked, reached: facts.percent, secret: facts.secret }
    }

    /// Take in what the simulation says now.
    pub(crate) fn hear(&mut self, facts: Facts) {
        use Stage::*;
        let stage = match self.stage {
            // The end of a building is final.
            Falling | Dropped | Quiet => self.stage,
            _ if facts.killed => Falling,
            Selling => Selling,
            _ if facts.sold => Selling,
            _ if facts.gone => Dropped,
            Finishing => Finishing,
            _ if !facts.under_construction => if self.done > 0. { Finishing } else { Quiet },
            _ if facts.percent > 0. => Building,
            _ => Planned,
        };
        if stage == Building && facts.percent > self.done { self.idle = 0.; }
        if matches!(stage, Planned | Building) { self.reached = facts.percent; }
        self.secret = facts.secret;
        self.done = match stage {
            // A half-built site that is sold has no more to give than stands.
            Selling => facts.percent.min(self.done),
            Finishing => 1.,
            Falling | Dropped | Quiet => self.done,
            _ => facts.percent,
        };
        if stage != self.stage { (self.stage, self.since) = (stage, 0.); }
    }

    pub(crate) fn pass(&mut self, seconds: f32) {
        self.since += seconds;
        self.idle += seconds;
        if self.stage == Stage::Building && self.busy() { self.worked += seconds; }
        if matches!(self.stage, Stage::Planned | Stage::Building) && !self.secret { self.fenced += seconds; }
        let over = match self.stage {
            Stage::Finishing | Stage::Dropped => TIDY,
            Stage::Selling => SALE_WAITS + SALE_TAKES + TIDY,
            Stage::Falling => WRECK,
            _ => f32::INFINITY,
        };
        if self.since > over { self.stage = Stage::Quiet; }
    }

    /// Somebody is at work on it.
    pub(crate) fn busy(&self) -> bool {
        match self.stage {
            Stage::Building => self.idle < 0.4,
            Stage::Selling => self.since < SALE_WAITS + SALE_TAKES,
            _ => false,
        }
    }

    pub(crate) fn look(&self) -> Look {
        let (done, since) = (self.done, self.since);
        let around = if self.stage == Stage::Finishing { self.reached } else { done };
        // The same heights on the way up and on the way down.
        let mut look = Look {
            plan: 0.,
            steel: (done / 0.3).clamp(0., 1.),
            walls: ((done - WALLS_FROM) / (WALLS_TO - WALLS_FROM)).clamp(0., 1.),
            trim: ease(0.75, 0.96, done),
            fence: ease(0., FENCE_UP, self.fenced),
            // Always a storey ahead of the walls, and loose before they are dry.
            scaffold: ((around - 0.03) / 0.40).clamp(0., 1.) * (1. - 0.35 * ease(0.92, 1., around)),
            crane: ease(0., 0.13, around),
            hands: Hands::None,
            gleam: None,
            fall: None,
        };
        match self.stage {
            Stage::Planned => look.plan = 1.,
            Stage::Building => {
                look.plan = 1. - ease(0., 0.2, done);
                look.hands = if done < 0.86 { Hands::Working } else { Hands::Leaving };
            }
            Stage::Finishing => {
                look.fence *= 1. - ease(1.1, 3.0, since);
                look.scaffold *= 1. - ease(0., 1.4, since);
                look.crane *= 1. - ease(0., 2.4, since);
                look.gleam = (since < 1.3).then_some(since / 1.3);
                look.hands = Hands::Leaving;
            }
            Stage::Selling => {
                let end = SALE_WAITS + SALE_TAKES;
                look.fence = look.fence.max(ease(0., FENCE_UP, since)) * (1. - ease(end + 0.2, end + 1.7, since));
                look.scaffold = ease(0.1, 1.4, since) * (done * 1.1 + 0.08).min(1.) * (1. - ease(end - 0.1, end + 0.5, since));
                look.crane *= 1. - ease(0., 2., since);
                look.hands = if since < end - 0.8 { Hands::Working } else { Hands::Leaving };
            }
            Stage::Falling => {
                look.hands = Hands::Fleeing;
                look.fall = Some(since);
            }
            Stage::Dropped => {
                look.plan = 1. - ease(0., 0.8, since);
                // Called off: the little that stands is taken down as it went up.
                let left = 1. - ease(0., 1.4, since);
                (look.steel, look.walls, look.trim) = (look.steel * left, look.walls * left, look.trim * left);
                look.fence *= 1. - ease(0.3, 1.8, since);
                look.scaffold *= 1. - ease(0., 1., since);
                look.crane *= 1. - ease(0., 2.4, since);
                look.hands = Hands::Leaving;
            }
            Stage::Quiet => (look.fence, look.scaffold, look.crane) = (0., 0., 0.),
        }
        look
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: f32 = 1. / 30.;

    fn at_work(percent: f32) -> Facts { Facts { under_construction: true, percent, ..Default::default() } }

    /// Largest step of any share from one tick to the next.
    fn step(a: Look, b: Look) -> f32 {
        [(a.steel, b.steel), (a.walls, b.walls), (a.trim, b.trim), (a.fence, b.fence), (a.scaffold, b.scaffold)]
            .into_iter().map(|(a, b)| (a - b).abs()).fold(0., f32::max)
    }

    /// Play a life tick by tick, and hand every look on.
    fn play(seconds: f32, life: &mut Life, mut facts: impl FnMut(f32) -> Facts, mut see: impl FnMut(&Life, Look)) {
        for tick in 0..(seconds / TICK) as u32 {
            life.hear(facts(tick as f32 * TICK));
            life.pass(TICK);
            see(life, life.look());
        }
    }

    #[test]
    fn nothing_jumps_from_the_plan_to_the_finished_building() {
        for build in [5., 10., 45.] {
            let mut life = Life::begin(at_work(0.));
            let mut before = life.look();
            assert_eq!((before.plan, before.fence), (1., 0.));
            play(build + 14., &mut life, |t| {
                let p = ((t - 2.) / build).clamp(0., 1.);
                Facts { under_construction: p < 1., percent: p, ..Default::default() }
            }, |_, now| {
                assert!(step(before, now) < 0.10 && (before.plan - now.plan).abs() < 0.1 && (before.crane - now.crane).abs() < 0.12, "{before:?} {now:?}");
                before = now;
            });
            assert_eq!(life.stage, Stage::Quiet);
            assert_eq!((before.fence, before.scaffold, before.crane, before.plan), (0., 0., 0., 0.));
        }
    }

    #[test]
    fn a_site_is_fenced_in_from_the_first_spade_to_the_last_plank() {
        for build in [5., 10., 45.] {
            let mut life = Life::begin(at_work(0.));
            play(build, &mut life, |t| at_work((t / build).clamp(0.001, 0.999)), |life, now| {
                assert!(now.fence > 0.);
                if life.fenced > FENCE_UP { assert_eq!(now.fence, 1.); }
            });
        }
        // Loaded in the middle, it was up long ago.
        for percent in [0.05, 0.5, 0.99] { assert_eq!(Life::begin(at_work(percent)).look().fence, 1.); }
    }

    #[test]
    fn nothing_goes_up_once_the_work_is_over() {
        // Done in the ordinary way, in a rush, and all at once.
        for (build, last) in [(10., 1.), (0.6, 1.), (10., 0.05), (10., 0.5)] {
            let mut life = Life::begin(at_work(0.));
            let mut before: Option<Look> = None;
            play(build + 14., &mut life, |t| if t / build < last { at_work(t / build) } else { Facts { percent: 1., ..Default::default() } }, |life, now| {
                if let Some(was) = before.filter(|_| matches!(life.stage, Stage::Finishing | Stage::Quiet)) {
                    assert!(now.fence <= was.fence && now.scaffold <= was.scaffold && now.crane <= was.crane, "{was:?} {now:?}");
                }
                before = Some(now);
            });
            assert_eq!(life.stage, Stage::Quiet);
        }
    }

    #[test]
    fn the_fence_goes_up_with_the_plan_and_an_enemy_plan_stays_secret() {
        let mut life = Life::begin(at_work(0.));
        play(3., &mut life, |_| at_work(0.), |_, _| ());
        assert_eq!((life.stage, life.look().fence), (Stage::Planned, 1.));
        let hidden = Facts { secret: true, ..at_work(0.) };
        let mut life = Life::begin(hidden);
        play(3., &mut life, |_| hidden, |_, now| assert_eq!(now.fence, 0.));
        // From the first spade on everybody sees it go up.
        play(2., &mut life, |t| at_work(0.01 + 0.01 * t), |_, _| ());
        assert_eq!(life.look().fence, 1.);
    }

    #[test]
    fn a_break_keeps_everything_where_it_is() {
        let mut life = Life::begin(at_work(0.));
        play(4., &mut life, |t| at_work(0.05 * (1. + t)), |_, _| ());
        assert!(life.busy());
        let before = life.look();
        play(60., &mut life, |_| at_work(0.249), |_, now| assert!(step(before, now) < 0.1 && now.fence == 1.));
        assert!(!life.busy() && life.stage == Stage::Building);
    }

    #[test]
    fn a_sale_runs_backwards_and_never_gains() {
        let sale = |t: f32| Facts {
            sold: true, gone: t > 6., percent: (0.999 - (t - SALE_WAITS).max(0.) / SALE_TAKES).max(0.), ..Default::default()
        };
        let mut life = Life::begin(sale(0.));
        let mut before = life.look();
        play(14., &mut life, sale, |_, now| {
            assert!(now.walls <= before.walls && now.steel <= before.steel && step(before, now) < 0.12);
            before = now;
        });
        assert_eq!((life.stage, before.fence), (Stage::Quiet, 0.));
        // Half a building does not become whole because it is sold.
        let mut life = Life::begin(at_work(0.4));
        life.hear(sale(0.));
        assert_eq!((life.stage, life.done), (Stage::Selling, 0.4));
    }

    #[test]
    fn what_is_killed_falls_and_what_is_called_off_folds() {
        let mut life = Life::begin(at_work(0.5));
        life.hear(Facts { killed: true, gone: true, ..at_work(0.5) });
        assert!(life.stage == Stage::Falling && life.look().fall.is_some());
        let mut life = Life::begin(at_work(0.));
        life.hear(Facts { gone: true, ..at_work(0.) });
        assert!(life.stage == Stage::Dropped && life.look().plan == 1.);
        life.pass(1.);
        assert_eq!(life.look().plan, 0.);
    }
}
