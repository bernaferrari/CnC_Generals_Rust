//! The access roads, landmarks and timings of the Generals campaign.
use switchback::campaign::{Mission, campaign};

pub fn operations() -> Vec<Mission> {
    let mut missions = campaign();
    let m = &mut missions[0];
    m.brief = "Cover the north road first. The southern convoy climbs past the oil field. At the junction, hold both columns with Rangers or send a squad to secure the derrick.".into();
    // Keep long straight approaches to the junction. Its arms must be long
    // enough for the stock renderer to inset the intersection texture.
    let finish = [
        [22., 8.],
        [26.25, 8.],
        [27.5, 8.7],
        [28.15, 9.35],
        [29., 9.78],
        [30., 9.85],
    ];
    let mut north = vec![
        [1.5, 5.],
        [5., 5.],
        [7., 4.5],
        [9., 3.25],
        [11., 2.75],
        [17., 2.75],
        [22., 2.75],
    ];
    let mut south = vec![
        [1.5, 14.],
        [5., 14.],
        [7.5, 13.5],
        [10., 12.],
        [12., 9.5],
        [13.5, 8.5],
        [15., 8.],
    ];
    north.extend(finish);
    south.extend(finish);
    m.roads = vec![north, south];
    m.pads = vec![
        [4., 8.],
        [9., 7.],
        [17.5, 5.],
        [22., 10.5],
        [10., 15.],
        [24.5, 5.5],
        [15., 15.],
        [27., 14.5],
        [28., 8.],
    ];
    let names = [
        "North scouts",
        "South column",
        "Pincer",
        "False alarm",
        "Armored escort",
        "Last convoy",
    ];
    for (w, wave) in m.waves.iter_mut().enumerate() {
        wave.name = names[w].into();
        for (i, s) in wave.spawns.iter_mut().enumerate() {
            s.lane = match w {
                0 => 0,
                1 => 1,
                2 => i % 2,
                3 => usize::from(i >= 4),
                4 => usize::from(s.kind == 2 || i % 3 == 0),
                _ => (i / 2) % 2,
            };
        }
    }
    missions
}

pub fn catalog() -> String {
    let entries: Vec<_> = operations()
        .into_iter()
        .map(|m| {
            (
                m.id,
                m.biome,
                m.name,
                m.brief,
                m.waves.len(),
                m.roads,
                Vec::<[f32; 2]>::new(),
            )
        })
        .collect();
    serde_json::to_string(&(entries, switchback::COST, switchback::RANGE)).unwrap()
}
