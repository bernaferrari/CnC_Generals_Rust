use super::*;

const PAD: Plot = Plot { at: Vec3::ZERO, yaw: 0.4, half: Vec2::new(36., 28.), height: 30. };
const TICK: f32 = 1. / 60.;

fn level(_: Vec3) -> Option<f32> { Some(0.) }

fn hut(x: f32, z: f32, half: Vec2) -> Plot { Plot { at: Quat::from_rotation_y(PAD.yaw) * Vec3::new(x, 0., z), half, ..PAD } }

fn dozer() -> Neighbour {
    let at = Quat::from_rotation_y(PAD.yaw) * Vec3::X * 58.;
    Neighbour { plot: Plot { at, yaw: 0., half: Vec2::splat(8.), height: 10. }, building: false, builder: true }
}

/// A building of `seconds`, watched from the plan until nothing is left.
fn watch(style: Style, pad: Plot, blocks: Vec<Plot>, near: &[Neighbour], ground: Ground, seconds: f32, mut see: impl FnMut(&Site, &[Prop])) -> Site {
    let facts = |t: f32| {
        let percent = ((t - 1.) / seconds).clamp(0., 1.);
        Facts { under_construction: percent < 1., percent, ..Default::default() }
    };
    let mut site = Site::new(pad, style, 0x51D3_77A1, facts(0.));
    site.trace(blocks);
    let mut props = Vec::new();
    // The last man of a great site has a long way home.
    for i in 0..((seconds + 45.) / TICK) as u32 {
        if site.over() { break; }
        site.hear(facts(i as f32 * TICK), near.iter().copied());
        site.pass(TICK, ground);
        props.clear();
        site.props(&mut props);
        see(&site, &props);
    }
    site
}

fn kind(p: &Prop) -> usize { if p.model == MODEL { p.part % STYLE } else { usize::MAX } }

fn panels(props: &[Prop]) -> usize { props.iter().filter(|p| (parts::PANEL..parts::STAIR).contains(&kind(p))).count() }

#[test]
fn every_kind_of_building_is_fenced_in_all_the_way_round() {
    let tower = Plot { half: Vec2::splat(9.), height: 16., ..PAD };
    let great = Plot { half: Vec2::new(90., 70.), height: 60., ..PAD };
    let next = Neighbour { plot: hut(62., 0., Vec2::new(20., 20.)), building: true, builder: false };
    let hill = |p: Vec3| Some(p.x * 0.18);
    let grounds: [Ground; 2] = [&level, &hill];
    for style in [Style::Steel, Style::Bamboo, Style::Timber] {
        for (pad, blocks) in [(PAD, vec![hut(-14., 0., Vec2::new(12., 20.)), hut(18., 6., Vec2::new(9., 14.))]), (tower, vec![]), (great, vec![great])] {
            for (near, ground) in [(vec![], grounds[0]), (vec![next, dozer()], grounds[0]), (vec![dozer()], grounds[1])] {
                let mut most = 0;
                let site = watch(style, pad, blocks.clone(), &near, ground, 8., |site, props| {
                    if site.life.stage != Stage::Building { return; }
                    assert!(panels(props) > 0, "no fence at {}", site.life.done);
                    most = most.max(panels(props));
                    let ring = &site.lay.as_ref().unwrap().ring;
                    let wanted = ring.panels.iter().filter(|p| !p.taken).count();
                    if site.life.worked > 1.3 { assert_eq!(panels(props), wanted); }
                    // One closed line, whatever it stands on.
                    for (i, p) in ring.panels.iter().enumerate() { assert!(p.b.distance(ring.panels[(i + 1) % ring.panels.len()].a) < 0.1); }
                });
                assert!(most >= 8);
                let mut left = Vec::new();
                site.props(&mut left);
                assert!(left.is_empty() && site.men.is_empty() && site.over(), "{} left", left.len());
            }
        }
    }
}

#[test]
fn people_walk_and_climb_and_never_jump() {
    for style in [Style::Steel, Style::Timber] {
        for seconds in [8., 40.] {
            let mut was: Vec<(u32, Vec3)> = Vec::new();
            let (mut up, mut crowd) = (0_f32, 0);
            let site = watch(style, PAD, vec![hut(0., 0., Vec2::new(24., 18.))], &[dozer()], &level, seconds, |site, _| {
                let now: Vec<_> = site.men.iter().map(|m| (m.who(), m.at)).collect();
                for (who, at) in &now {
                    match was.iter().find(|w| w.0 == *who) {
                        Some(w) => assert!(w.1.distance(*at) < 48. * TICK, "{who} jumped {} to {at}", w.1),
                        // Out of the hull, or out of the ground.
                        None => assert!(at.y < -8. || site.near[0].plot.gap(*at) < 1., "{at} out of thin air"),
                    }
                    up = up.max(at.y);
                }
                for w in was.iter().filter(|w| !now.iter().any(|n| n.0 == w.0)) {
                    assert!(w.1.y < -8. || site.near[0].plot.gap(w.1) < 1., "{} into thin air", w.1);
                }
                crowd = crowd.max(now.len());
                was = now;
            });
            assert!(crowd >= 4 && up > STOREY * 0.9, "{crowd} men, {up} up");
            assert!(site.men.is_empty());
        }
    }
}

#[test]
fn nobody_stands_on_a_deck_that_is_not_there() {
    watch(Style::Bamboo, PAD, vec![hut(0., 0., Vec2::new(24., 18.))], &[dozer()], &level, 9., |site, _| {
        for m in &site.men {
            let Some((side, deck)) = m.needs() else { continue };
            let level = site.lay.as_ref().unwrap().sides[side].level;
            assert!(level + 1e-3 >= (m.at.y / STOREY - 0.05).ceil().min(deck as f32), "deck {deck} at {} with {level}", m.at.y);
        }
    });
}

#[test]
fn a_site_that_is_struck_down_leaves_nothing_in_the_air() {
    let facts = |percent| Facts { under_construction: true, percent, ..Default::default() };
    let mut site = Site::new(PAD, Style::Steel, 77, facts(0.));
    site.trace(vec![hut(0., 0., Vec2::new(24., 18.))]);
    for i in 0..400 { site.hear(facts(i as f32 / 800.), [dozer()].into_iter()); site.pass(TICK, &level); }
    for _ in 0..240 { site.hear(Facts { killed: true, gone: true, ..facts(0.5) }, [dozer()].into_iter()); site.pass(TICK, &level); }
    let mut props = Vec::new();
    site.props(&mut props);
    assert!(site.men.is_empty() && panels(&props) > 8);
    for p in props.iter().filter(|p| p.model == MODEL && kind(p) >= parts::PANEL) { assert!(p.at.w_axis.y < 8., "{} at {}", kind(p), p.at.w_axis); }
    for _ in 0..500 { site.hear(Facts { killed: true, gone: true, ..facts(0.5) }, [].into_iter()); site.pass(TICK, &level); }
    props.clear();
    site.props(&mut props);
    assert!(props.is_empty());
}

/// America builds in steel, China in bamboo, the GLA in timber.
#[test]
fn nothing_shows_up_at_a_site_once_its_building_is_done() {
    for style in [Style::Steel, Style::Bamboo, Style::Timber] {
        for seconds in [2., 9., 30.] {
            // Panels, scaffolding, everything of the machine, and people.
            let mut last: Option<[usize; 4]> = None;
            let mut fence = Vec::new();
            watch(style, PAD, vec![hut(0., 0., Vec2::new(24., 18.))], &[dozer()], &level, seconds, |site, props| {
                let count = |f: &dyn Fn(&Prop) -> bool| props.iter().filter(|p| f(p)).count();
                let now = [
                    panels(props),
                    count(&|p| p.model == MODEL && (parts::FRAME..parts::DECKS).contains(&kind(p))),
                    count(&|p| p.model == crane::MODEL),
                    site.men.len(),
                ];
                if matches!(site.life.stage, Stage::Finishing | Stage::Quiet) {
                    let was = last.unwrap();
                    assert!(now.iter().zip(&was).all(|(n, w)| n <= w), "{seconds} s: {was:?} became {now:?} {} s after the end", site.life.since);
                }
                if site.life.stage != Stage::Quiet { fence.push(site.look.fence); }
                last = Some(now);
            });
            // Up once, down once.
            let top = (0..fence.len()).max_by(|a, b| fence[*a].total_cmp(&fence[*b])).unwrap();
            assert!(fence[top] > 0.99);
            assert!(fence[..top].is_sorted() && fence[top..].is_sorted_by(|a, b| a >= b));
        }
    }
}
