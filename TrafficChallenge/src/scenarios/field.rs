//! Situations drawn from live play. Everything here uses the same commands,
//! terrain costs and objective descriptors that a submitted planner sees.
use super::{generated::Layout, *};
use crate::{Capture, Ground, Redirect};

pub const NAMES: &[&str] = &[
    "airdrop",
    "withdrawal",
    "relief",
    "causeway",
    "crossfire",
    "civilian",
    "motorpool",
];

#[cfg(test)]
pub(super) const ROSTER: &[(usize, usize)] = &[
    (25, 0),
    (72, 0),
    (60, 40),
    (109, 0),
    (60, 0),
    (72, 0),
    (48, 0),
];

pub(super) fn build_field(name: &str, layout: &mut Layout) -> Option<Scene> {
    Some(match name {
        "airdrop" => layout.airdrop(),
        "withdrawal" => layout.withdrawal(),
        "relief" => layout.relief(),
        "causeway" => layout.causeway(),
        "crossfire" => layout.crossfire(),
        "civilian" => layout.civilian(),
        "motorpool" => layout.motorpool(),
        _ => return None,
    })
}

impl Layout {
    pub(super) fn airdrop(&mut self) -> Scene {
        let mut s = course("airdrop", 128, 90, 52);
        let site = vec2(
            605. + self.pick(9) as f32 * 10.,
            315. + self.pick(25) as f32 * 10.,
        );
        let exit = vec2(1090., 450.);
        let start = vec2(140., 450.);
        deploy(&mut s, Kind::Infantry, 25, 5, 13., start, Some(exit));
        // The squad is told to assemble at the crate. Extraction is a new
        // order, hidden until the pickup window has actually closed.
        let closes = (23 + self.pick(4) as u32) * HZ;
        s.rules.capture = Some(Capture {
            center: site,
            radius: 75.,
            group: 0,
            quorum: 13,
            hold_ticks: 6 * HZ,
            closes,
        });
        s.redirect = Some(Redirect {
            tick: closes,
            initial_offset: site - exit,
        });
        for a in &mut s.agents {
            a.heading = (site - start).to_angle();
        }
        let gate = (site.y / 10.) as usize;
        divider(&mut s.grid, 35..41, |y| {
            (gate - 5..gate + 5).contains(&y) || (68..79).contains(&y)
        });
        divider(&mut s.grid, 82..88, |y| {
            (16..29).contains(&y) || (58..74).contains(&y)
        });
        s
    }

    pub(super) fn withdrawal(&mut self) -> Scene {
        let mut s = course("withdrawal", 118, 92, 43);
        let delta = vec2(900., -120.);
        s.redirect = Some(Redirect {
            tick: (6 + self.pick(5) as u32) * HZ,
            initial_offset: delta,
        });
        for (kind, n, cols, pitch, y) in [
            (Kind::Tank, 24, 4, 40., 350.),
            (Kind::Infantry, 48, 8, 10., 600.),
        ] {
            let from = vec2(340., y);
            let to = vec2(142., y + 75.);
            deploy(&mut s, kind, n, cols, pitch, from, Some(to));
            for a in s.agents.iter_mut().rev().take(n) {
                a.heading = (to + delta - from).to_angle();
            }
        }
        let mid = 38 + self.pick(9);
        divider(&mut s.grid, 52..60, |y| {
            (mid - 8..mid + 5).contains(&y) || (65..72).contains(&y)
        });
        s
    }

    pub(super) fn relief(&mut self) -> Scene {
        // Two reinforcement waves rendezvous with a platoon already in place.
        let mut s = course("relief", 108, 84, 46);
        let y = 390. + self.pick(7) as f32 * 10.;
        deploy(&mut s, Kind::Infantry, 40, 8, 11., vec2(780., y), None);
        deploy(
            &mut s,
            Kind::Tank,
            8,
            2,
            43.,
            vec2(130., y - 90.),
            Some(vec2(898., y)),
        );
        deploy(
            &mut s,
            Kind::Car,
            12,
            4,
            34.,
            vec2(130., y + 125.),
            Some(vec2(765., y - 100.)),
        );
        s.rules.releases.push((2, (5 + self.pick(6) as u32) * HZ));
        divider(&mut s.grid, 47..55, |r| {
            (35..46).contains(&r) || (56..62).contains(&r)
        });
        s
    }

    pub(super) fn causeway(&mut self) -> Scene {
        let mut s = course("causeway", 142, 92, 46);
        let road = 15 + self.pick(10);
        let offset = self.pick(9) as f32 * 10.;
        // The broad ford is slow for wheels. A firm causeway adds distance
        // and competes with oncoming traffic. Foot troops lose much less.
        for y in 0..s.grid.height {
            for x in 42..100 {
                if !(road..road + 7).contains(&y) {
                    s.grid.ground[y * s.grid.width + x] = Ground::Mud;
                }
            }
        }
        for (kind, n, cols, pitch, from, to) in [
            (
                Kind::Car,
                30,
                6,
                32.,
                vec2(180., 400. + offset),
                vec2(1240., 215.),
            ),
            (
                Kind::Tank,
                15,
                5,
                40.,
                vec2(1240., 210.),
                vec2(180., 445. + offset),
            ),
            (
                Kind::Infantry,
                64,
                8,
                10.,
                vec2(200., 640.),
                vec2(1220., 640.),
            ),
        ] {
            deploy(&mut s, kind, n, cols, pitch, from, Some(to));
        }
        s
    }

    pub(super) fn crossfire(&mut self) -> Scene {
        let mut s = course("crossfire", 136, 92, 46);
        // The short crossing is watched. Two flanks are safe but constricted.
        let center = 40 + self.pick(11);
        let band = 12 + self.pick(7);
        for y in center - band..center + band {
            for x in 44..92 {
                s.grid.ground[y * s.grid.width + x] = Ground::Exposed;
            }
        }
        divider(&mut s.grid, 64..72, |y| {
            (center - band..center + band).contains(&y)
                || (8..15).contains(&y)
                || (76..86).contains(&y)
        });
        deploy(
            &mut s,
            Kind::Car,
            24,
            4,
            34.,
            vec2(175., 415.),
            Some(vec2(1185., 470.)),
        );
        deploy(
            &mut s,
            Kind::Infantry,
            36,
            6,
            9.,
            vec2(190., 585.),
            Some(vec2(1170., 605.)),
        );
        s
    }

    pub(super) fn civilian(&mut self) -> Scene {
        let mut s = course("civilian", 126, 128, 38);
        // A neutral column has its own driver. Player commands cannot stop
        // the column or move it off the road to manufacture a green light.
        let offset = self.pick(9) as f32 * 10.;
        deploy(
            &mut s,
            Kind::Car,
            16,
            2,
            40.,
            vec2(610. + offset, 220.),
            Some(vec2(610. + offset, 1060.)),
        );
        s.rules.independent = Some(0);
        deploy(
            &mut s,
            Kind::Tank,
            20,
            4,
            40.,
            vec2(160., 620.),
            Some(vec2(1100., 620.)),
        );
        deploy(
            &mut s,
            Kind::Infantry,
            36,
            6,
            10.,
            vec2(180., 760.),
            Some(vec2(1080., 760.)),
        );
        let half = 13 + self.pick(4);
        for x in 0usize..126 {
            for y in 0usize..128 {
                if x.abs_diff(64) > half && y.abs_diff(66) > 20 {
                    s.grid.block(x, y);
                }
            }
        }
        s
    }

    pub(super) fn motorpool(&mut self) -> Scene {
        let mut s = course("motorpool", 136, 102, 56);
        // Units leave different assembly yards as earlier orders drain.
        // Each yard has an offset exit onto a shared arterial road.
        for i in 0..3 {
            let top = 6 + i * 30;
            let width = [8, 16, 11][i] + self.pick(4);
            let exit = top + (28 - width) / 2 + self.pick(5) - 2;
            for x in 6..39 {
                for y in [top, top + 28] {
                    s.grid.block(x, y);
                }
            }
            for y in top..=top + 28 {
                if !(exit..exit + width).contains(&y) {
                    s.grid.block(38, y);
                }
            }
            let y = (top + 14) as f32 * 10.;
            let kind = [Kind::Tank, Kind::Car, Kind::Tank][i];
            deploy(
                &mut s,
                kind,
                16,
                4,
                40.,
                vec2(198., y),
                Some(vec2(1150., 1020. - y)),
            );
            if i > 0 {
                s.rules
                    .releases
                    .push((i as u16, (3 * i + self.pick(3)) as u32 * HZ));
            }
        }
        divider(&mut s.grid, 71..81, |y| {
            (19..25).contains(&y) || (43..55).contains(&y) || (74..81).contains(&y)
        });
        s
    }
}
