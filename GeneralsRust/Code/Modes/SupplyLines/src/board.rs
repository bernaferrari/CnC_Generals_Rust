use super::*;
use gpui::{PathBuilder, point, rgba};

/// Continuous survey contours cross sector boundaries. Deposits use distinct
/// silhouettes so resource identity is independent of player colors.
pub fn survey(i: usize, kind: usize, hill: bool, ink: u32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |b, _, win, _| {
            let w = f32::from(b.size.width);
            let h = f32::from(b.size.height);
            let pos = |x: f32, y: f32| point(b.origin.x + px(x), b.origin.y + px(y));
            let mut chart = PathBuilder::stroke(px(1.));
            for k in -4..16 {
                for j in 0..=24 {
                    let x = j as f32 / 24.;
                    let t = x + (i % 5) as f32;
                    let y = k as f32 / 10.
                        + (t * 3.2 + k as f32 * 0.11).sin() * 0.19
                        + (t * 7.5).sin() * 0.05;
                    let v = pos(x * w, y * h);
                    if j == 0 {
                        chart.move_to(v)
                    } else {
                        chart.line_to(v)
                    }
                }
            }
            if let Ok(path) = chart.build() {
                win.paint_path(path, rgba(if hill { 0xffd29729 } else { 0xd9e7d911 }));
            }
            let mut icon = PathBuilder::stroke(px(1.8));
            let mut line = |pts: &[(f32, f32)]| {
                for (n, &(x, y)) in pts.iter().enumerate() {
                    let v = pos(w - 21. + x, 19. + y);
                    if n == 0 {
                        icon.move_to(v)
                    } else {
                        icon.line_to(v)
                    }
                }
            };
            match kind {
                0 => {
                    for d in [-5., 0., 5.] {
                        line(&[(-9., d), (0., d - 4.), (9., d), (0., d + 4.), (-9., d)])
                    }
                }
                1 => line(&[
                    (0., -10.),
                    (-6., 0.),
                    (-6., 5.),
                    (-3., 8.),
                    (3., 8.),
                    (6., 5.),
                    (6., 0.),
                    (0., -10.),
                ]),
                2 => line(&[
                    (3., -10.),
                    (-6., 1.),
                    (0., 1.),
                    (-3., 10.),
                    (7., -2.),
                    (1., -2.),
                    (3., -10.),
                ]),
                3 => {
                    line(&[
                        (-9., 8.),
                        (-9., -3.),
                        (0., -9.),
                        (9., -3.),
                        (9., 8.),
                        (-9., 8.),
                    ]);
                    line(&[(-4., 8.), (-4., 1.), (4., 1.), (4., 8.)])
                }
                _ => {
                    line(&[
                        (-8., 9.),
                        (-8., -9.),
                        (8., -9.),
                        (5., -4.),
                        (8., 0.),
                        (-8., 0.),
                    ]);
                }
            }
            if let Ok(path) = icon.build() {
                win.paint_path(path, rgb(ink));
            }
        },
    )
    .absolute()
    .inset_0()
}

pub fn convoy(route: Vec<usize>, travel: Option<f32>) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |b, _, win, _| {
            if route.len() < 2 {
                return;
            }
            let w = (f32::from(b.size.width) + 5.) / WIDTH as f32;
            let h = (f32::from(b.size.height) + 5.) / WIDTH as f32;
            let center = |i: usize| {
                (
                    (i % WIDTH) as f32 * w + w * 0.84 - 2.5,
                    (i / WIDTH) as f32 * h + h * 0.41,
                )
            };
            let pos = |x: f32, y: f32| point(b.origin.x + px(x), b.origin.y + px(y));
            let mut line = PathBuilder::stroke(px(2.));
            for pair in route.windows(2) {
                let (x, y) = center(pair[0]);
                let (dx, dy) = center(pair[1]);
                let pieces = ((dx - x).hypot(dy - y) / 10.).ceil() as usize;
                for i in 0..pieces {
                    let at = |offset: f32| {
                        let t = (i as f32 + offset) / pieces as f32;
                        pos(x + (dx - x) * t, y + (dy - y) * t)
                    };
                    line.move_to(at(0.));
                    line.line_to(at(0.62));
                }
            }
            if let Ok(path) = line.build() {
                win.paint_path(path, rgba(0xa5e3ffc9));
            }
            let step = travel.unwrap_or(1.) * (route.len() - 1) as f32;
            let leg = (step as usize).min(route.len() - 2);
            let (x, y) = center(route[leg]);
            let (dx, dy) = center(route[leg + 1]);
            let t = step - leg as f32;
            let x = x + (dx - x) * t;
            let y = y + (dy - y) * t;
            let mut marker = PathBuilder::fill();
            marker.move_to(pos(x, y - 6.));
            marker.line_to(pos(x + 6., y));
            marker.line_to(pos(x, y + 6.));
            marker.line_to(pos(x - 6., y));
            marker.close();
            if let Ok(path) = marker.build() {
                win.paint_path(path, rgb(GOLD));
            }
        },
    )
    .absolute()
    .inset_0()
}
