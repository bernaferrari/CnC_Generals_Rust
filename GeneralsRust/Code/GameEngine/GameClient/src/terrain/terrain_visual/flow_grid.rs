//! Fixed-cost upload for the current view. Each bit identifies one source.
//! Hash collisions only add candidates. The exact pressure test rejects them.
use glam::{Mat4, Vec2, Vec3};

const CAPACITY: usize = u32::BITS as usize;
pub(super) type Sources = [[f32; 4]; CAPACITY];
const CELL: f32 = 64.;
const SIDE: usize = 8;

#[derive(Default, Debug, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub(super) struct FlowGrid {
    cells: [[[u32; 4]; SIDE]; SIDE],
}

impl FlowGrid {
    pub(super) fn index(&mut self, layer: usize, sources: &Sources, spread: f32) {
        for (i, &[x, _, z, radius]) in sources.iter().enumerate() {
            if radius == 0. {
                break;
            }
            let reach = radius.abs() * spread;
            let range = |v: f32| {
                let lo = ((v - reach) / CELL).floor() as i32;
                let hi = ((v + reach) / CELL).floor() as i32;
                lo..=hi.min(lo.saturating_add(SIDE as i32 - 1))
            };
            for row in range(z) {
                for col in range(x) {
                    self.cells[row as usize & (SIDE - 1)][col as usize & (SIDE - 1)][layer] |=
                        1 << i;
                }
            }
        }
    }

    pub(super) fn candidates(&self, point: Vec2) -> [u32; 4] {
        let cell = (point / CELL).floor().as_ivec2();
        self.cells[cell.y as usize & (SIDE - 1)][cell.x as usize & (SIDE - 1)]
    }
}

/// World history never depends on these bounds. Only the local upload does.
#[derive(Clone, Copy)]
pub struct SurfaceView {
    projection: Mat4,
    margin: Vec2,
}

impl SurfaceView {
    pub fn new(projection: Mat4) -> Self {
        let span =
            |i| projection.row(i).truncate().length() + projection.row(3).truncate().length();
        Self {
            projection,
            margin: Vec2::new(span(0), span(1)),
        }
    }

    /// Favor rotor wash, then the closest screen-space disturbances. Keep
    /// stable order for equal scores and avoid allocating per visible unit.
    pub fn select(self, sources: impl IntoIterator<Item = [f32; 4]>) -> Sources {
        let mut selected = Sources::default();
        let mut scores = [f32::INFINITY; CAPACITY];
        let mut used = 0;
        for source @ [x, y, z, radius] in sources {
            if radius == 0. || !source.iter().all(|x| x.is_finite()) {
                continue;
            }
            // Include the whole column beneath a rotor, even when the rotor
            // itself is outside the view. Residual wash spreads to 1.62r.
            let drop = radius.max(0.) * 1.67;
            let p = self.projection * Vec3::new(x, y - drop, z).extend(1.);
            let reach = self.margin * drop.hypot(radius.abs() * 1.62);
            let d = p.truncate().truncate().abs();
            if d.cmpgt(reach + Vec2::splat(p.w)).any() {
                continue;
            }
            let relative = d / (p.w.abs() + reach).max(Vec2::splat(0.001));
            let score = relative.length_squared() + if radius < 0. { 3. } else { 0. };
            if !score.is_finite() || score >= scores[CAPACITY - 1] {
                continue;
            }
            let i = scores.partition_point(|&old| old <= score);
            used = (used + 1).min(CAPACITY);
            selected[i..used].rotate_right(1);
            scores[i..used].rotate_right(1);
            scores[i] = score;
            selected[i] = source;
        }
        // A pan may change priority, but must not reorder the same puffs
        // during alpha blending. Keep positive sources in the leading slots.
        selected[..used].sort_unstable_by(|a, b| {
            b[3].total_cmp(&a[3])
                .then_with(|| a[0].total_cmp(&b[0]))
                .then_with(|| a[2].total_cmp(&b[2]))
                .then_with(|| a[1].total_cmp(&b[1]))
        });
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pan_changes_priority_without_reordering_visible_dust() {
        let view = |x| {
            SurfaceView::new(
                Mat4::from_scale(Vec3::splat(0.01)) * Mat4::from_translation(Vec3::X * x),
            )
        };
        let sources = [
            [-70., 24., 0., 30.],
            [70., 24., 0., 30.],
            [0., 0., 0., -16.],
        ];
        let first = view(-50.).select(sources);
        assert_eq!(&first[..3], &sources);
        assert_eq!(first, view(50.).select(sources));
    }

    #[test]
    fn every_in_range_source_survives_cell_edges_and_hash_wrap() {
        let sources =
            std::array::from_fn(|i| [i as f32 * 65. - 1024., 20., 384. - i as f32 * 72., 58.]);
        let mut grid = FlowGrid::default();
        grid.index(3, &sources, 1.62);
        for (i, [x, _, z, r]) in sources.into_iter().enumerate() {
            for angle in 0..64 {
                let p = Vec2::new(x, z) + Vec2::from_angle(angle as f32 * 0.1) * (r * 1.619);
                let masks = grid.candidates(p);
                assert_ne!(masks[3] & (1 << i), 0);
                assert_eq!(masks[..3], [0; 3]);
                assert_ne!(masks[3], u32::MAX);
            }
        }
    }
}
