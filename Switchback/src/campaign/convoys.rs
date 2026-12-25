//! Convoy schedules. Each map chooses its own sequence of formations. The
//! timetable stretches each formation to its place in that mission's arc.

use super::{Spawn, Wave};

#[derive(Clone, Copy)]
pub(super) enum Attack {
    Patrol,
    Sprint,
    Pack,
    Fork,
    Tanks,
    Chase,
    Feint,
    Ambush,
    Anvil,
    Shield,
    Wedge,
    Screen,
    Repairs,
    Escort,
    Hospital,
    Siege,
    Flyby,
    Swarm,
    Riders,
    Tailwind,
    Blackout,
    Pulse,
    Static,
    Outage,
    SiegeTrain,
    Avalanche,
    Horizon,
    Crosswind,
    Breakers,
    Evacuation,
    Hammer,
    Twins,
    Flurry,
    Floes,
    Whiteout,
    Icebreaker,
    Ash,
    Furnace,
    Molten,
    Wildfire,
    Echo,
    Eclipse,
    Mirror,
    Dawn,
    LastStand,
}

#[derive(Clone, Copy)]
enum Route {
    // One column, simultaneous columns, alternating groups, or diversion.
    Single,
    Split,
    Relay,
    Decoy,
    // Start wide, then concentrate on one lane. Or move a single
    // column onto a different lane behind a fast diversion.
    Funnel,
    Switch,
    // Hit the main road, spread to every approach, then regroup.
    Fan,
}

// A shared shorthand for the handwritten march orders.
pub(super) fn unit(code: u8) -> usize {
    match code {
        b'j' => 0, // jeep
        b'b' => 1, // bike
        b't' => 2, // tank
        b's' => 3, // shield
        b'r' => 4, // repair
        b'd' => 5, // drone
        b'x' => 6, // jammer
        _ => unreachable!("unknown formation member"),
    }
}

impl Attack {
    // Characters repeat in march order. The final two entries control
    // platoon size and the lull between platoons, in ticks.
    fn formation(self) -> (&'static str, &'static [u8], Route, usize, u32) {
        use Attack::*;
        use Route::*;
        match self {
            Patrol => ("Lookouts", b"jjjjbj", Single, 3, 18),
            Sprint => ("Redline", b"bbbbjj", Single, 4, 54),
            Pack => ("Tailgate", b"jjjjjjjj", Single, 8, 95),
            Fork => ("Two fronts", b"jjbbjj", Split, 6, 22),
            Tanks => ("Tracks in the dust", b"tjjbjj", Single, 6, 40),
            Chase => ("Hot pursuit", b"tjjbbb", Relay, 6, 72),
            Feint => ("False alarm", b"bbjjjjtj", Decoy, 8, 35),
            Ambush => ("Switch hitters", b"jjbbbbjj", Relay, 4, 64),
            Anvil => ("Twin anvils", b"ttjjjjbb", Split, 8, 65),
            Shield => ("Blue shell", b"sjjjjbj", Single, 7, 77),
            Wedge => ("Flying wedge", b"stjjjbb", Relay, 7, 77),
            Screen => ("Smoke screen", b"ssjjbbjj", Split, 8, 35),
            Repairs => ("Field hospital", b"tjrjjjjj", Single, 8, 45),
            Escort => ("Life support", b"ttrjjbb", Relay, 7, 64),
            Hospital => ("Second wind", b"stjrjtjb", Single, 8, 82),
            Siege => ("Siege engine", b"tjjbbjjjtj", Split, 10, 88),
            Flyby => ("First flight", b"djjjdb", Single, 6, 40),
            Swarm => ("Hornet nest", b"dddbbd", Relay, 6, 92),
            Riders => ("Slipstream", b"tjddbb", Decoy, 6, 47),
            Tailwind => ("Cover from above", b"sjddtjdj", Split, 8, 42),
            Blackout => ("Radio silence", b"xjjjjjbj", Single, 8, 63),
            Pulse => ("Dead air", b"xtjjjjdb", Relay, 8, 96),
            Static => ("Static charge", b"xxjjbbjj", Split, 8, 54),
            Outage => ("Cut the line", b"sxtjjdbb", Single, 8, 61),
            SiegeTrain => ("The iron road", b"tstjrjjjtbb", Single, 11, 118),
            Avalanche => ("Rockslide", b"tjtjttbjj", Relay, 9, 84),
            Horizon => ("Low horizon", b"txdddjjrrjjj", Split, 12, 98),
            Crosswind => ("Crosswind", b"ddsdbbbjj", Decoy, 9, 88),
            Breakers => ("Breakwater", b"xtjjrjbdjj", Relay, 10, 52),
            Evacuation => ("Fighting retreat", b"rjsjtrjjbbb", Split, 11, 82),
            Hammer => ("Wrecking crew", b"tjrjjbbjsjtj", Decoy, 12, 77),
            Twins => ("Double trouble", b"ttjjbbddsjrj", Split, 12, 95),
            Flurry => ("Snow flurry", b"ddbbbbdd", Fan, 8, 112),
            Floes => ("Drift ice", b"bbbjjtjtsxjj", Switch, 6, 105),
            Whiteout => ("Whiteout", b"ddjjxjssjddj", Funnel, 6, 62),
            Icebreaker => ("Hull crusher", b"tjstjbrjddjj", Fan, 12, 95),
            Ash => ("Ash cloud", b"ddjxxjjdbb", Switch, 5, 65),
            Furnace => ("Blast furnace", b"jjstjrjtxtjj", Funnel, 12, 87),
            Molten => ("Molten steel", b"tsrjjtjttjbj", Relay, 12, 108),
            Wildfire => ("Wildfire", b"bbddjxjsjj", Fan, 5, 52),
            Echo => ("Echo chamber", b"jjrddjjxbb", Switch, 5, 73),
            Eclipse => ("Total eclipse", b"xdxjsjrdjjtj", Funnel, 12, 94),
            Mirror => ("Mirror image", b"ssddttjjrrbb", Split, 12, 112),
            Dawn => ("First light", b"bbjxsrjttjdd", Fan, 6, 69),
            LastStand => ("End of transmission", b"stxjrjjddbbj", Relay, 12, 86),
        }
    }

    pub(super) fn wave(self, id: usize, lanes: usize, index: usize, total: usize) -> Wave {
        let (name, order, route, platoon, rest) = self.formation();
        let count = 9 + id * 6 / 35 + index * (13 + id * 20 / 35) / (total - 1);
        let span = (17 + id / 5 + index * 15 / (total - 1)) as u32 * 30;
        // Extend the line by a quarter at the same approximate vehicle density.
        let count = count * 5 / 4;
        let span = span * 5 / 4;
        let breaks = (count - 1) / platoon;
        // Leave at least 12 ticks between vehicles even in the last theater.
        let interval = (span.saturating_sub(breaks as u32 * rest) / (count - 1) as u32).max(12);
        let lead = (id + index) % lanes;
        let mut spawns = Vec::with_capacity(count);

        for n in 0..count {
            let tick = n as u32 * interval + (n / platoon) as u32 * rest;
            let column = match route {
                Route::Single => 0,
                Route::Split => n,
                Route::Relay => n / platoon,
                Route::Funnel => {
                    if n * 3 < count {
                        n
                    } else {
                        0
                    }
                }
                Route::Switch => usize::from(n * 3 >= count),
                Route::Fan => match (n * 4) / count {
                    0 => 0,
                    3 => 1,
                    _ => n,
                },
                Route::Decoy => {
                    if n.is_multiple_of(5) {
                        1 + n / 5 % (lanes - 1).max(1)
                    } else {
                        0
                    }
                }
            };
            let lane = (lead + column) % lanes;
            let kind = unit(order[n % order.len()]);
            spawns.push(Spawn { tick, kind, lane });
        }
        // Bosses emerge among their escort, never as a straggler at the end.
        match self {
            Attack::Siege | Attack::Icebreaker | Attack::Hammer => spawns[count / 3].kind = 7,
            Attack::Twins | Attack::LastStand => {
                let first = count / 4;
                let second = count * 3 / 5;
                spawns[first].kind = 7;
                spawns[second].kind = 7;
                spawns[second].lane = (spawns[first].lane + 1) % lanes;
            }
            _ => {}
        }
        Wave {
            name: name.into(),
            spawns,
        }
    }
}
