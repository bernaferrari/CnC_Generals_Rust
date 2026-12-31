//! Pixel coordinates shared by the opaque pass and sun shadow receivers.
//! WGPU samples depth in attachment space. Only the scissor is integral.

use crate::CameraClass;
use glam::{Mat4, Vec3, Vec4};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneViewport {
    /// Upper-left origin and extent, in pixels.
    pub rect: [f32; 4],
    /// Integer origin and extent used by the mesh pass.
    pub scissor: [u32; 4],
}

impl SceneViewport {
    pub(crate) fn new(camera: &CameraClass, size: (u32, u32)) -> Self {
        let (width, height) = size;
        if width == 0 || height == 0 {
            return Self {
                rect: [0., 0., width as f32, height as f32],
                scissor: [0, 0, width, height],
            };
        }
        let rect = camera.get_viewport().attachment_rect(size);
        // Preserve the original tactical pass truncation, including the
        // one-pixel minimum for a non-empty attachment.
        let [left, top, w, h] = rect;
        let x = (left as u32).min(width - 1);
        let y = (top as u32).min(height - 1);
        Self {
            rect,
            scissor: [
                x,
                y,
                (w as u32).clamp(1, width - x),
                (h as u32).clamp(1, height - y),
            ],
        }
    }

    pub(crate) fn apply(self, pass: &mut wgpu::RenderPass<'_>) {
        let [sx, sy, sw, sh] = self.scissor;
        if sw == 0 || sh == 0 {
            return;
        }
        let [x, y, w, h] = self.rect;
        pass.set_viewport(x, y, w, h, 0., 1.);
        pass.set_scissor_rect(sx, sy, sw, sh);
    }
}

/// Derived from the same planned camera as the sampled scene depth.
/// The inverse is needed only when a shadow technique reconstructs receivers.
#[derive(Debug, Clone, Copy)]
pub struct SunShadowReceivers {
    pub viewport: SceneViewport,
    pub world_from_clip: Mat4,
}

impl SunShadowReceivers {
    pub fn new(viewport: SceneViewport, view_projection: Mat4) -> Option<Self> {
        let [_, _, w, h] = viewport.rect;
        let [_, _, sw, sh] = viewport.scissor;
        if !viewport.rect.into_iter().all(f32::is_finite)
            || w <= 0.
            || h <= 0.
            || sw == 0
            || sh == 0
        {
            return None;
        }
        Some(Self {
            viewport,
            world_from_clip: view_projection.try_inverse()?,
        })
    }

    /// Reconstruct a world position at an attachment pixel's center. The
    /// scene clears to 1.0. Geometry uses WGPU depth directly in [0, 1).
    pub fn world_at(self, pixel: [u32; 2], depth: f32) -> Option<Vec3> {
        let [sx, sy, sw, sh] = self.viewport.scissor;
        let [x, y] = pixel;
        if !(0.0..1.0).contains(&depth) || x.checked_sub(sx)? >= sw || y.checked_sub(sy)? >= sh {
            return None;
        }
        let [left, top, w, h] = self.viewport.rect;
        let u = (x as f32 + 0.5 - left) / w;
        let v = (y as f32 + 0.5 - top) / h;
        // An offset scissor can include a pixel center outside the view.
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return None;
        }
        let point = self.world_from_clip * Vec4::new(2. * u - 1., 1. - 2. * v, depth, 1.);
        if !point.is_finite() || point.w <= 0. {
            return None;
        }
        let world = point.truncate() / point.w;
        world.is_finite().then_some(world)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    #[test]
    fn fractional_tactical_view_uses_pixel_centers_and_integer_work_bounds() {
        let mut camera = CameraClass::new();
        camera.set_viewport(
            Vec2::new(2.75 / 16., 1.25 / 8.),
            Vec2::new(11.25 / 16., 6.75 / 8.),
        );
        let viewport = SceneViewport::new(&camera, (16, 8));
        assert_eq!(viewport.rect, [2.75, 1.25, 8.5, 5.5]);
        assert_eq!(viewport.scissor, [2, 1, 8, 5]);
        let scene = SunShadowReceivers::new(viewport, Mat4::IDENTITY).unwrap();
        let p = scene.world_at([5, 3], 0.375).unwrap();
        assert!(p.abs_diff_eq(Vec3::new(-6. / 17., 2. / 11., 0.375), 1e-6));
        assert!(scene.world_at([2, 3], 0.5).is_none()); // outside fractional view
        assert!(scene.world_at([10, 3], 0.5).is_none()); // outside scissor
        assert!(scene.world_at([5, 0], 0.5).is_none());
        assert!(scene.world_at([5, 6], 0.5).is_none());
    }

    #[test]
    fn perspective_depth_reconstructs_the_receiving_camera_after_a_move() {
        let viewport = SceneViewport::new(&CameraClass::new(), (5, 5));
        let eye = Vec3::new(8., 4., 12.);
        let projection = Mat4::perspective_rh(std::f32::consts::FRAC_PI_2, 1., 1., 9.);
        let view_projection = projection * Mat4::from_translation(-eye);
        let scene = SunShadowReceivers::new(viewport, view_projection).unwrap();
        // At distance five the right and top edges are five world units
        // from center. Pixel (3, 1) is 40% of the way to both edges.
        let world = eye + Vec3::new(2., 2., -5.);
        let depth = view_projection.project_point3(world).z;
        let peer = SunShadowReceivers::new(viewport, projection).unwrap();
        assert!(
            peer.world_at([3, 1], depth)
                .unwrap()
                .abs_diff_eq(world - eye, 1e-5)
        );
        assert!(
            scene
                .world_at([3, 1], depth)
                .unwrap()
                .abs_diff_eq(world, 1e-5)
        );
    }

    #[test]
    fn invalid_views_and_clear_depth_have_no_shadow_receiver() {
        let camera = CameraClass::new();
        for size in [(0, 0), (8, 0), (0, 8)] {
            assert!(
                SunShadowReceivers::new(SceneViewport::new(&camera, size), Mat4::IDENTITY)
                    .is_none()
            );
        }
        let viewport = SceneViewport::new(&camera, (3, 3));
        assert!(SunShadowReceivers::new(viewport, Mat4::ZERO).is_none());
        let scene = SunShadowReceivers::new(viewport, Mat4::IDENTITY).unwrap();
        assert_eq!(scene.world_at([1, 1], 0.), Some(Vec3::ZERO));
        for depth in [1., -0.01, 1.01, f32::NAN, f32::INFINITY] {
            assert!(scene.world_at([1, 1], depth).is_none());
        }
        // Swap z and w. A near-plane sample now maps to a point at infinity.
        let swap = Mat4::from_cols(Vec4::X, Vec4::Y, Vec4::W, Vec4::Z);
        let scene = SunShadowReceivers::new(viewport, swap).unwrap();
        assert!(scene.world_at([1, 1], 0.).is_none());
    }
}
