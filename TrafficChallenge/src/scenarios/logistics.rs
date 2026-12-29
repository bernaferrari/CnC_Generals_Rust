//! Region orders and capacity-limited facilities. Coordinates and both ends
//! of every link are transformed together by the common layout pipeline.
use super::*;
use crate::{Facility, Service};

pub const GROUPS: &[&str] = &["rally", "occupied-rally", "split-front"];
pub const LOGISTICS: &[&str] = &["supply", "repair", "transport", "tunnel", "overpass"];

pub(super) fn build(name: &str, layout: &mut generated::Layout) -> Option<Scene> {
    let label = *GROUPS.iter().chain(LOGISTICS).find(|&&n| n == name)?;
    let mut s = course(label, 108, 84, 55);
    let y = 380. + layout.pick(9) as f32 * 10.;
    let entry = vec2(300., y);
    let exit = vec2(780., y);
    let mut link = Facility {
        kind: Service::Supply,
        entry,
        exit,
        radius: 26.,
        dwell: HZ,
        capacity: 1,
    };
    match label {
        "rally" | "occupied-rally" | "split-front" => {
            let radius = 135. + layout.pick(4) as f32 * 5.;
            s.rules.rally_radius = Some(radius);
            for (kind, count, center) in [
                (Kind::Tank, 12, vec2(150., y - 115.)),
                (Kind::Car, 16, vec2(150., y + 120.)),
                (Kind::Infantry, 72, vec2(150., y)),
            ] {
                let foot = kind == Kind::Infantry;
                let start = s.agents.len();
                deploy(
                    &mut s,
                    kind,
                    count,
                    if foot { 12 } else { 6 },
                    if foot { 8. } else { 40. },
                    center,
                    None,
                );
                for actor in &mut s.agents[start..] {
                    actor.goal = Some(vec2(850., y));
                }
            }
            if label == "occupied-rally" {
                deploy(&mut s, Kind::Tank, 6, 3, 40., vec2(850., y), None);
            }
            if label == "split-front" {
                divider(&mut s.grid, 47..62, |r| {
                    (22..29).contains(&r) || (54..63).contains(&r)
                });
            }
            return Some(s);
        }
        "supply" | "repair" => {
            let repair = label == "repair";
            link.kind = if repair {
                Service::Repair
            } else {
                Service::Supply
            };
            link.dwell = if repair { 2 * HZ } else { HZ };
            s.ticks = if repair { 70 * HZ } else { 125 * HZ };
            deploy(
                &mut s,
                if repair { Kind::Tank } else { Kind::Car },
                if repair { 8 } else { 12 },
                3,
                46.,
                vec2(130., y),
                Some(vec2(940., y)),
            );
            divider(&mut s.grid, 50..56, |r| {
                (32..40).contains(&r) || (45..54).contains(&r)
            });
        }
        "transport" => {
            link.kind = Service::Transport;
            link.capacity = 6;
            link.radius = 45.;
            s.ticks = 95 * HZ;
            deploy(&mut s, Kind::Car, 1, 1, 40., vec2(110., y), Some(exit));
            deploy(
                &mut s,
                Kind::Infantry,
                12,
                4,
                14.,
                vec2(180., y - 70.),
                Some(vec2(940., y)),
            );
            divider(&mut s.grid, 48..60, |r| (36..48).contains(&r));
        }
        "tunnel" => {
            link.kind = Service::Tunnel;
            link.dwell = 2 * HZ;
            link.capacity = 2;
            deploy(
                &mut s,
                Kind::Car,
                22,
                4,
                40.,
                vec2(155., y),
                Some(vec2(930., y)),
            );
            divider(&mut s.grid, 45..63, |r| {
                (6..14).contains(&r) || (72..79).contains(&r)
            });
        }
        "overpass" => {
            let x = 510. + layout.pick(7) as f32 * 10.;
            let center = vec2(x, y);
            link.kind = Service::Overpass;
            link.entry = center;
            link.exit = center + vec2(60., 0.);
            link.radius = 110.;
            link.dwell = 0;
            link.capacity = 0;
            for row in 0..s.grid.height {
                for col in 0..s.grid.width {
                    let d = (s.grid.center(col as i32, row as i32) - center).abs();
                    if d.min_element() > 55. {
                        s.grid.block(col, row);
                    }
                }
            }
            deploy(
                &mut s,
                Kind::Tank,
                8,
                4,
                40.,
                vec2(125., y),
                Some(vec2(950., y)),
            );
            deploy(
                &mut s,
                Kind::Car,
                10,
                2,
                38.,
                vec2(x, 130.),
                Some(vec2(x, 710.)),
            );
        }
        _ => return None,
    }
    s.rules.facility = Some(link);
    Some(s)
}
