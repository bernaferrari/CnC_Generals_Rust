//! Authored routes and convoy schedules. Map coordinates are [east, south].
//! Spawn times are relative to the wave's launch, in 30 Hz simulation ticks.

use serde::Serialize;

mod convoys;
mod theaters;

#[derive(Clone, Serialize)]
pub struct Mission {
    pub id: usize,
    pub biome: usize,
    pub name: String,
    pub brief: String,
    pub roads: Vec<Vec<[f32; 2]>>,
    pub pads: Vec<[f32; 2]>,
    pub cash: u32,
    pub waves: Vec<Wave>,
}

#[derive(Clone, Serialize)]
pub struct Wave {
    pub name: String,
    pub spawns: Vec<Spawn>,
}

#[derive(Clone, Serialize)]
pub struct Spawn {
    pub tick: u32,
    pub kind: usize,
    pub lane: usize,
}

/// Return the playable missions in unlock order. Save files use the position
/// in this sequence as their mission ID.
pub fn campaign() -> Vec<Mission> {
    let opening = Mission {
        id: 0,
        biome: 0,
        name: "Copper Bend".into(),
        brief:
            "Protect the oasis transmitter. Cover both sides of a bend to hit each convoy twice."
                .into(),
        roads: vec![vec![
            [1.5, 10.0],
            [5.0, 10.0],
            [6.0, 9.5],
            [7.0, 8.0],
            [7.0, 6.0],
            [8.0, 4.5],
            [9.0, 4.0],
            [12.0, 4.0],
            [13.0, 4.5],
            [14.0, 6.0],
            [14.0, 12.0],
            [15.0, 13.5],
            [16.0, 14.0],
            [20.0, 14.0],
            [21.0, 13.5],
            [22.0, 12.0],
            [22.0, 8.0],
            [23.0, 6.5],
            [24.0, 6.0],
            [26.0, 6.0],
            [27.0, 6.5],
            [28.0, 8.0],
            [30.0, 8.0],
        ]],
        pads: vec![
            [4.5, 7.0],
            [8.0, 11.0],
            [10.5, 6.5],
            [11.5, 10.5],
            [16.5, 6.0],
            [17.5, 11.5],
            [20.0, 8.0],
            [24.5, 10.0],
            [24.0, 14.0],
        ],
        cash: 340,
        waves: first_contact(),
    };
    std::iter::once(opening)
        .chain(theaters::missions())
        .collect()
}

fn first_contact() -> Vec<Wave> {
    [
        ("Dust trail", "jjjjjjjj", 60),
        ("Close formation", "jjjjjjjjjjjj", 43),
        ("Outriders", "bbjjjbbjjjbb", 45),
        ("Blind corner", "jjjjbbbbjjjjbbbb", 34),
        ("Steel nose", "tjjjjbbjjjtjjjj", 41),
        ("The long haul", "tjjjjbbbbtjjjjbbbbtj", 34),
    ]
    .into_iter()
    .map(|(name, convoy, gap)| Wave {
        name: name.into(),
        spawns: convoy
            .bytes()
            .enumerate()
            .map(|(i, unit)| Spawn {
                tick: gap * i as u32,
                kind: convoys::unit(unit),
                lane: 0,
            })
            .collect(),
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn distance([x, z]: [f32; 2], [a, b]: [f32; 2]) -> f32 {
        (x - a).hypot(z - b)
    }

    fn clearance(p: [f32; 2], road: &[[f32; 2]]) -> f32 {
        road.windows(2)
            .map(|edge| {
                let [x, z] = edge[0];
                let [dx, dz] = [edge[1][0] - x, edge[1][1] - z];
                let t = (((p[0] - x) * dx + (p[1] - z) * dz) / (dx * dx + dz * dz)).clamp(0., 1.);
                distance(p, [x + t * dx, z + t * dz])
            })
            .fold(f32::INFINITY, f32::min)
    }

    #[test]
    fn all_routes_reach_hq_and_leave_room_for_every_defense() {
        let mut failures = Vec::new();
        for map in campaign() {
            let hq = *map.roads[0].last().unwrap();
            assert!((8..=15).contains(&map.pads.len()));
            for road in &map.roads {
                assert_eq!(road.last(), Some(&hq));
                assert!(
                    road.windows(2)
                        .all(|edge| distance(edge[0], edge[1]) > 0.05),
                    "{}",
                    map.name
                );
                assert!(
                    road.iter()
                        .all(|[x, z]| (1.5..=30.).contains(x) && (2.0..=16.).contains(z))
                );
            }
            for (i, &p) in map.pads.iter().enumerate() {
                assert!((2.0..=30.).contains(&p[0]) && (2.0..=16.).contains(&p[1]));
                let clean = map
                    .roads
                    .iter()
                    .map(|r| clearance(p, r))
                    .fold(f32::INFINITY, f32::min);
                if !(1.55..=4.2).contains(&clean)
                    || distance(p, hq) < 2.9
                    || map.roads.iter().any(|r| distance(p, r[0]) < 2.5)
                    || map.pads[..i].iter().any(|&q| distance(p, q) < 2.5)
                {
                    failures.push(format!("{} {:?} road clearance {clean:.2}", map.name, p));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn opening_teaches_one_threat_at_a_time_before_splitting_lanes() {
        let maps = campaign();
        let opener = &maps[0];
        let threats = |wave: &Wave| wave.spawns.iter().map(|s| s.kind).collect::<HashSet<_>>();
        assert_eq!(opener.roads.len(), 1);
        assert_eq!(threats(&opener.waves[0]), HashSet::from([0]));
        assert_eq!(threats(&opener.waves[2]), HashSet::from([0, 1]));
        assert_eq!(threats(&opener.waves[4]), HashSet::from([0, 1, 2]));
        let pair = &maps[1].waves[1];
        assert!(pair.spawns.iter().any(|s| s.lane == 0));
        assert!(pair.spawns.iter().any(|s| s.lane == 1));
    }

    #[test]
    fn each_mission_has_a_unique_battlefield_and_uses_every_lane() {
        let maps = campaign();
        assert_eq!(maps.len(), 6 * 6);
        let mut names = HashSet::new();
        for (id, map) in maps.iter().enumerate() {
            assert_eq!(map.id, id);
            assert_eq!(map.biome, id / 6);
            assert!(names.insert(&map.name));
            assert!(maps[..id].iter().all(|other| map.roads != other.roads));
            let mut used = vec![false; map.roads.len()];
            for wave in &map.waves {
                assert_eq!(wave.spawns[0].tick, 0);
                assert!(wave.spawns.windows(2).all(|s| s[0].tick < s[1].tick));
                for spawn in &wave.spawns {
                    assert!(spawn.kind < 8);
                    used[spawn.lane] = true;
                }
            }
            assert!(used.into_iter().all(|b| b), "{}", map.name);
            if (id + 1).is_multiple_of(6) {
                assert!(map.waves.last().unwrap().spawns.iter().any(|s| s.kind == 7));
            }
        }
    }
}
