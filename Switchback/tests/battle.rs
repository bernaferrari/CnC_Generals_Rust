//! Player-facing behavior through the same orders and clock as the browser.
use switchback::campaign::{Mission, Spawn, Wave};
use switchback::{Battle, Phase};

fn field(traffic: &[(u32, usize)], waves: usize) -> Mission {
    let wave = Wave {
        name: "Convoy".into(),
        spawns: traffic
            .iter()
            .map(|&(tick, kind)| Spawn {
                tick,
                kind,
                lane: 0,
            })
            .collect(),
    };
    Mission {
        id: 0,
        biome: 0,
        name: "Range".into(),
        brief: String::new(),
        roads: vec![vec![[1., 6.], [20., 6.]], vec![[1., 15.], [20., 6.]]],
        pads: vec![[3., 8.], [10., 8.], [10., 17.]],
        cash: 500,
        waves: vec![wave; waves],
    }
}

fn order(g: &mut Battle, op: &str, a: usize, b: usize) -> bool {
    g.order(op, a, b, 0., 0.)
}

fn launch(g: &mut Battle) {
    assert!(order(g, "start", 0, 0));
}

#[test]
fn interleaved_battles_and_tick_batches_produce_independent_identical_frames() {
    let map = field(&[(0, 2), (14, 4), (47, 1)], 1);
    let mut a = Battle::new(map.clone(), 0);
    let mut b = Battle::new(map, 0);
    assert!(order(&mut a, "build", 0, 0));
    launch(&mut a);
    a.advance(60);
    assert_eq!(b.state().plan.cash, 500);
    assert_eq!(b.state().plan.phase, Phase::Plan);
    assert!(order(&mut b, "build", 0, 0));
    launch(&mut b);
    b.advance(17);
    a.advance(15);
    b.advance(58);
    assert!(!a.state().events.is_empty());
    assert_eq!(a.frame(), b.frame());
    assert!(a.state().events.is_empty());
    assert!(!a.state().units.is_empty());
}

#[test]
fn specialization_charges_once_and_resale_depends_on_combat_time() {
    let mut g = Battle::new(field(&[(0, 2)], 1), 0);
    assert!(!order(&mut g, "start", 0, 0));
    assert!(order(&mut g, "build", 0, 0));
    assert!(!order(&mut g, "build", 0, 1));
    assert_eq!(g.price(0), 100);
    assert!(!order(&mut g, "upgrade", 0, 2));
    assert!(order(&mut g, "upgrade", 0, 0));
    assert_eq!(g.price(0), 150);
    assert!(!order(&mut g, "upgrade", 0, 0));
    assert!(order(&mut g, "upgrade", 0, 2));
    assert_eq!(g.price(0), 0);
    assert!(!order(&mut g, "upgrade", 0, 1));
    assert_eq!(g.state().plan.cash, 150);
    assert_eq!(g.refund(0), 350);
    assert!(order(&mut g, "sell", 0, 0));
    assert_eq!(g.state().plan.cash, 500);
    assert!(order(&mut g, "build", 0, 0));
    launch(&mut g);
    g.advance(1);
    assert_eq!(g.refund(0), 75);
    assert!(order(&mut g, "sell", 0, 0));
    assert_eq!(g.state().plan.cash, 475);
}

#[test]
fn first_strongest_and_fastest_select_different_targets() {
    for (priority, victim) in [(0, 0), (1, 2), (2, 1)] {
        let mut g = Battle::new(field(&[(0, 0), (10, 2), (10, 1)], 1), 0);
        // Keep the first jeep under the gun without firing until the others arrive.
        assert!(order(&mut g, "build", 2, 0));
        launch(&mut g);
        g.advance(10);
        assert!(order(&mut g, "build", 0, 0));
        assert!(order(&mut g, "target", 0, priority));
        g.advance(1);
        let damaged: Vec<_> = g
            .state()
            .units
            .iter()
            .filter(|u| u.hp < u.max)
            .map(|u| u.kind)
            .collect();
        assert_eq!(damaged, [victim]);
    }
}

#[test]
fn cryo_splash_slows_the_jeep_but_the_drone_keeps_flying() {
    let mut g = Battle::new(field(&[(0, 0), (0, 5)], 1), 0);
    assert!(order(&mut g, "build", 0, 2));
    launch(&mut g);
    g.advance(1);
    let units = &g.state().units;
    assert!(units.iter().all(|u| u.hp < u.max));
    assert!(units[0].slow > 0);
    assert_eq!(units[1].slow, 0);
}

#[test]
fn live_swap_and_strike_have_independent_tick_cooldowns() {
    let mut g = Battle::new(field(&[(0, 0), (900, 0)], 1), 0);
    assert!(order(&mut g, "build", 0, 0));
    assert!(order(&mut g, "swap", 0, 1));
    assert_eq!(g.state().swap_cd, 0);
    assert!(!g.order("strike", 0, 0, 1., 6.));
    launch(&mut g);
    g.advance(1);
    assert!(order(&mut g, "swap", 1, 0));
    assert!(g.state().plan.towers[0].as_ref().unwrap().boost > 0);
    assert!(g.order("strike", 0, 0, 1., 6.));
    assert_eq!(g.state().plan.kills, 1);
    g.advance(329);
    assert!(!order(&mut g, "swap", 0, 1));
    g.advance(1);
    assert!(order(&mut g, "swap", 0, 1));
    g.advance(569);
    assert!(!g.order("strike", 0, 0, 1., 6.));
    g.advance(1);
    assert!(g.order("strike", 0, 0, 1., 6.));
    g.advance(1);
    assert_eq!(g.state().plan.kills, 2);
    assert_eq!(g.state().plan.phase, Phase::Won);
}

#[test]
fn draft_checkpoint_restores_the_choice_and_finishes_identically() {
    let map = field(&[(0, 0)], 4);
    let mut g = Battle::new(map.clone(), 0);
    assert!(order(&mut g, "build", 0, 3));
    assert!(order(&mut g, "upgrade", 0, 0));
    for _ in 0..3 {
        launch(&mut g);
        assert!(g.checkpoint().is_empty());
        g.advance(1000);
    }
    assert_eq!(g.state().plan.phase, Phase::Draft);
    assert!(!order(&mut g, "start", 0, 0));
    assert!(!order(&mut g, "pick", 99, 0));
    let save = g.checkpoint();
    let pick = g.state().plan.choices[0];
    let mut restored = Battle::new(map.clone(), 0);
    assert!(!Battle::new(map, 1).restore(&save));
    assert!(!restored.restore("invalid"));
    assert!(restored.restore(&save));
    assert_eq!(restored.checkpoint(), save);
    for battle in [&mut g, &mut restored] {
        assert!(order(battle, "pick", pick, 0));
        assert_eq!(battle.state().plan.mods, [pick]);
        battle.frame(); // Clear effects produced before the checkpoint.
        launch(battle);
        battle.advance(1000);
        assert_eq!(battle.rating(), 3);
        assert!(battle.checkpoint().is_empty());
    }
    assert_eq!(g.frame(), restored.frame());
}

#[test]
fn breaches_reduce_stars_and_destroyed_hq_ends_combat() {
    // Tower deliberately out of range. One scout costs 1 life, one boss costs 10.
    for (traffic, stars, remaining) in [
        (vec![(0, 0)], 2, 19),
        (vec![(0, 7)], 1, 10),
        (vec![(0, 7), (40, 7)], 0, 0),
    ] {
        let mut g = Battle::new(field(&traffic, 1), 0);
        assert!(order(&mut g, "build", 2, 0));
        launch(&mut g);
        g.advance(1000);
        assert_eq!(g.state().plan.life, remaining);
        assert_eq!(g.rating(), stars);
        assert_eq!(
            g.state().plan.phase,
            if remaining == 0 {
                Phase::Lost
            } else {
                Phase::Won
            }
        );
        assert!(!order(&mut g, "build", 0, 0));
    }
}

#[test]
fn rush_adds_early_escorts_and_siege_sends_armor_and_a_third_wave_boss() {
    let map = field(&[(0, 0), (60, 0)], 3);
    let mut rush = Battle::new(map.clone(), 1);
    let siege = Battle::new(map, 2);
    assert!(order(&mut rush, "build", 2, 0));
    launch(&mut rush);
    rush.advance(49);
    let group: Vec<_> = rush
        .state()
        .units
        .iter()
        .map(|u| (u.kind, u.lane))
        .collect();
    assert_eq!(group, [(0, 0), (1, 1), (0, 0)]);
    let waves = &siege.map().waves;
    assert_eq!(waves[0].spawns[0].kind, 2);
    assert_eq!(waves[0].spawns.len(), 2);
    assert_eq!(waves[2].spawns.last().unwrap().kind, 7);
}
