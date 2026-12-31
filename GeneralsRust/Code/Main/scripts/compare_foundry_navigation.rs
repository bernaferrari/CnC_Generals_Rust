//! AIPathfind.cpp:2042,2274. Compare static, cardinal connectivity only.
//! Generals keeps its own zone IDs, diagonal costs, decks, footprints,
//! moving obstacles, path budgets, and order-dependent A* tie breaks.
use generals_sim::pathfinding::{
    PathfindCellType as Cell, SURFACE_CLIFF, SURFACE_GROUND, SURFACE_RUBBLE, SURFACE_WATER,
    ZoneConnectivity,
};
use rts_foundry_nav::{FlowField, Grid, Navigator, Route, TieBreak};

fn main() {
    let mut zones = ZoneConnectivity::default();
    let mut nav = Navigator::default();
    let mut queries = 0u64;
    let mut disconnected = 0u64;
    // Exhaust every three-by-three partition and both orientations of a
    // narrow passage. Reuse both owners across changes of shape and terrain.
    for (width, height) in [(3, 3), (5, 2), (2, 5), (1, 7), (7, 1)] {
        let n = width * height;
        let mut labels = vec![0; n];
        let layers = vec![0; n];
        for mask in 0..1usize << n {
            for (kind, surface) in [
                (Cell::Obstacle, 0),
                (Cell::Water, SURFACE_WATER),
                (Cell::Cliff, SURFACE_CLIFF),
                (Cell::Rubble, SURFACE_RUBBLE),
            ] {
                let special = |i: usize| mask & (1 << i) != 0;
                zones.rebuild(
                    &mut labels,
                    width,
                    |i| if special(i) { kind } else { Cell::Clear },
                    |_| true,
                    &layers,
                );
                // A single secondary material can be mapped to a binary
                // mask. Crusher permission applies only to fences here.
                for allowed in [false, true] {
                    let blocked: Vec<_> = (0..n).map(|i| special(i) && !allowed).collect();
                    let grid = Grid::new(width, &blocked).unwrap();
                    let zone = |i| {
                        zones.effective_zone(
                            SURFACE_GROUND | if allowed { surface } else { 0 },
                            allowed && kind == Cell::Obstacle,
                            labels[i],
                        )
                    };
                    for goal in (0..n).filter(|&i| !blocked[i]) {
                        let field = FlowField::new(grid, goal, 0).unwrap();
                        for start in (0..n).filter(|&i| !blocked[i]) {
                            let connected = zone(start) == zone(goal);
                            queries += 1;
                            disconnected += u64::from(!connected);
                            for tie in [TieBreak::EastFirst, TieBreak::WestFirst] {
                                let route = nav.route(grid, start, goal, 0, tie).unwrap();
                                let expected = match route {
                                    Route::Approach(_) => Route::Unreachable,
                                    other => other,
                                };
                                assert_eq!(
                                    field.step(start, tie).unwrap(),
                                    expected,
                                    "field {width}x{height} mask={mask} {start}->{goal} {tie:?}"
                                );
                                assert_eq!(
                                    connected,
                                    expected != Route::Unreachable,
                                    "zones {width}x{height} mask={mask} {kind:?} allowed={allowed} {start}->{goal} {tie:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(disconnected > 0 && disconnected < queries);
    println!(
        "{queries} ordered ground queries matched ({disconnected} disconnected), both tie orders"
    );
}
