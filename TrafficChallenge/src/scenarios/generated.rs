//! Courses with clear deployment areas on both sides of a generated obstacle field.
use super::*;

pub(super) struct Layout(u64);

impl Layout {
    pub(super) fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(0x9e37_79b9_7f4a_7c15))
    }

    fn pick(&mut self, choices: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((self.0 >> 32) % choices as u64) as usize
    }

    pub(super) fn gate(&mut self) -> Range<usize> {
        let y = 10 + self.pick(20);
        y..y + 3
    }

    pub(super) fn roads(&mut self) -> [Range<usize>; 5] {
        // Partition 104 open cells and 52 blocked cells. Each gap has room
        // for at least two tanks. Leave land at the top and bottom.
        let mut gaps = [6usize; 5];
        let narrow = self.pick(5);
        let mut banks = [3usize; 6];
        for _ in 0..37 {
            let index = (narrow + 1 + self.pick(4)) % 5;
            gaps[index] += 2;
        }
        for _ in 0..34 {
            banks[self.pick(6)] += 1;
        }
        let mut y = 0;
        std::array::from_fn(|i| {
            let start = y + banks[i];
            y = start + gaps[i];
            start..y
        })
    }

    pub(super) fn intersection(&mut self) -> Scene {
        let mut s = course("intersection", 110, 110, 34);
        let shoulder = 14 + self.pick(10);
        for x in 0usize..110 {
            for y in 0usize..110 {
                if x.abs_diff(55usize) > shoulder && y.abs_diff(55usize) > shoulder {
                    s.grid.block(x, y);
                }
            }
        }
        for (i, axis) in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y]
            .into_iter()
            .enumerate()
        {
            let kind = if i % 2 == 0 { Kind::Car } else { Kind::Tank };
            let middle = Vec2::splat(550.) + axis.perp() * 56.;
            deploy(
                &mut s,
                kind,
                9,
                3,
                38.,
                middle - axis * 400.,
                Some(middle + axis * 400.),
            );
        }
        s
    }

    pub(super) fn warehouse(&mut self) -> Scene {
        let mut s = course("warehouse", 128, 84, 46);
        for col in [30, 50, 70, 90] {
            let row = 4 + self.pick(8);
            for first in [row, row + 24, row + 48] {
                for x in col..col + 8 {
                    for y in first..first + 14 {
                        s.grid.block(x, y);
                    }
                }
            }
        }
        for (kind, count, spacing, start, end) in [
            (Kind::Car, 25, 34., vec2(150., 280.), vec2(1120., 510.)),
            (Kind::Infantry, 64, 9., vec2(1120., 650.), vec2(150., 190.)),
        ] {
            deploy(
                &mut s,
                kind,
                count,
                count.isqrt(),
                spacing,
                start,
                Some(end),
            );
        }
        s
    }

    pub(super) fn chicane(&mut self) -> Scene {
        let mut s = course("chicane", 126, 74, 55);
        for (i, x) in [34, 60, 86].into_iter().enumerate() {
            let start = if i == 1 { 46 } else { 7 } + self.pick(9);
            let gap = start..start + 8 + self.pick(5);
            divider(&mut s.grid, x..x + 4, |y| gap.contains(&y));
        }
        deploy(
            &mut s,
            Kind::Tank,
            16,
            4,
            42.,
            vec2(145., 360.),
            Some(vec2(1115., 360.)),
        );
        s
    }

    pub(super) fn bypass(&mut self) -> Scene {
        let mut s = course("bypass", 124, 80, 42);
        let upper = 8 + self.pick(15);
        let lower = 58 + self.pick(15);
        divider(&mut s.grid, 38..86, |y| !(upper..lower).contains(&y));
        for direction in [1., -1.] {
            let center = vec2(620., 400. + direction * 60.);
            let offset = vec2(direction * 450., 0.);
            deploy(
                &mut s,
                Kind::Car,
                36,
                6,
                34.,
                center - offset,
                Some(center + offset),
            );
        }
        s
    }

    pub(super) fn merge(&mut self) -> Scene {
        let mut s = course("merge", 112, 80, 46);
        let y = 31 + self.pick(11);
        let gap = y..y + 6 + self.pick(5);
        divider(&mut s.grid, 48..66, |row| gap.contains(&row));
        for (i, kind) in [Kind::Tank, Kind::Car].into_iter().enumerate() {
            let side = i as f32 * 2. - 1.;
            deploy(
                &mut s,
                kind,
                25,
                5,
                40.,
                vec2(170., 400. + side * 225.),
                Some(vec2(920., 400. + side * 120.)),
            );
        }
        s
    }

    pub(super) fn evacuation(&mut self) -> Scene {
        let mut s = course("evacuation", 112, 80, 38);
        for x in [36, 66] {
            let a = 8 + self.pick(18);
            let b = 48 + self.pick(18);
            divider(&mut s.grid, x..x + 3, |y| {
                (a..a + 6).contains(&y) || (b..b + 6).contains(&y)
            });
        }
        for y in [150., 400., 650.] {
            deploy(
                &mut s,
                Kind::Infantry,
                144,
                12,
                9.,
                vec2(190., y),
                Some(vec2(910., 800. - y)),
            );
        }
        s
    }

    pub(super) fn redirect(&mut self) -> Scene {
        let mut s = course("redirect", 116, 86, 36);
        let start = vec2(160., 430.);
        let end = vec2(970., 210.);
        deploy(&mut s, Kind::Tank, 25, 5, 40., start, Some(end));
        // An initial order toward the lower exit is replaced mid-approach.
        let delta = vec2(0., 440.);
        s.redirect = Some(crate::Redirect {
            tick: (3 + self.pick(4) as u32) * HZ,
            initial_offset: delta,
        });
        for a in &mut s.agents {
            a.heading = (end + delta - start).to_angle();
        }
        let edge = 27 + self.pick(7);
        divider(&mut s.grid, 55..65, |y| !(edge..86 - edge).contains(&y));
        s
    }

    pub(super) fn stress(&mut self) -> Scene {
        let mut s = course("stress", 150, 100, 14);
        deploy(
            &mut s,
            Kind::Infantry,
            10000,
            100,
            9.,
            vec2(500., 500.),
            Some(vec2(900., 500.)),
        );
        s
    }
}
