use super::*;
use crate::rendering::{frustum, mesh_system::extract_frustum_planes};
use glam::{Mat4, Vec2, Vec3, Vec4};
use ww3d_core::{render_object::BoundingSphere, scene};

#[test]
fn changing_only_the_view_refreshes_projection_culling_and_shadow_receivers() {
    let mut camera = CameraClass::new();
    let projection = Mat4::orthographic_rh(-2., 2., -3., 3., 1., 10.);
    camera.set_projection_matrix(projection);
    let eye = Vec3::new(20., 2., 1.);
    let view = Mat4::from_translation(-eye);
    camera.set_view_matrix(view);
    let center = eye - Vec3::Z * 5.;
    assert_eq!(
        camera.get_cached_view_projection_matrix(),
        projection * view
    );
    assert!(camera.get_frustum().contains_point(&center));
    assert!(!camera.get_frustum().contains_point(&(center - eye)));
    let viewport = crate::SceneViewport::new(&camera, (3, 3));
    let receivers = crate::shadow_receivers::SunShadowReceivers::new(
        viewport,
        camera.get_cached_view_projection_matrix(),
    )
    .unwrap();
    let depth = (projection * view).project_point3(center).z;
    assert!(
        receivers
            .world_at([1, 1], depth)
            .unwrap()
            .abs_diff_eq(center, 1e-5)
    );
}

#[test]
fn visibility_matches_wgpu_clip_inequalities_in_every_camera_path() {
    let eye = Vec3::new(10., -3., 5.);
    let view = Mat4::look_at_rh(eye, eye + Vec3::X, Vec3::Y);
    for projection in [
        Mat4::perspective_rh(1.2, 1.8, 1., 30.),
        Mat4::orthographic_rh(-3., 5., -2., 4., 1., 30.),
    ] {
        let vp = projection * view;
        let camera = Frustum::from_matrix(&vp);
        let mut collision = frustum::FrustumClass::new();
        collision.update_from_matrix(&vp);
        let scene = scene::Frustum::from_view_projection(vp);
        let gpu = extract_frustum_planes(&vp);
        for z in [-0.25, 0.25, 0.95, 1.01] {
            for (x, y) in [(0., 0.), (-1.1, 0.), (0.99, 0.), (0., -1.01), (0., 1.1)] {
                let p = vp.inverse().project_point3(Vec3::new(x, y, z));
                let clip = vp * p.extend(1.);
                let inside = clip.x.abs() <= clip.w
                    && clip.y.abs() <= clip.w
                    && clip.z >= 0.
                    && clip.z <= clip.w;
                let results = [
                    camera.contains_point(&p),
                    camera.intersects_aabb(&p, &p),
                    collision.intersects_sphere(p, 0.),
                    scene.is_sphere_visible(&BoundingSphere::new(p, 0.)),
                    gpu.iter()
                        .all(|v| Vec4::from_array(*v).dot(p.extend(1.)) >= 0.),
                ];
                assert_eq!(results, [inside; 5], "clip {clip:?}");
            }
        }
    }
}

#[test]
fn world_radius_does_not_depend_on_clip_matrix_scale() {
    for scale in [0.125, 1., 8.] {
        let view = Frustum::from_matrix(&(Mat4::IDENTITY * scale));
        assert!(view.intersects_sphere(&Vec3::new(1.25, 0., 0.5), 0.25));
        assert!(!view.intersects_sphere(&Vec3::new(1.26, 0., 0.5), 0.25));
    }
}

#[test]
fn normalized_projection_matches_fractional_attachment_and_near_plane() {
    let eye = Vec3::new(8., 4., 12.);
    let mut camera = CameraClass::new();
    // Fractional origin (2.5, 1.5) and extent (8, 4) on a 16x8 attachment.
    camera.set_viewport(
        Vec2::new(2.5 / 16., 1.5 / 8.),
        Vec2::new(10.5 / 16., 5.5 / 8.),
    );
    let screen = Vec2::new(4.5 / 16., 2.5 / 8.);
    let near = eye + Vec3::new(-0.5, 0.5, -1.);
    for (projection, point) in [
        (
            Mat4::perspective_rh(std::f32::consts::FRAC_PI_2, 1., 1., 9.),
            eye + Vec3::new(-2., 2., -4.),
        ),
        (
            Mat4::orthographic_rh(-1., 1., -1., 1., 1., 9.),
            eye + Vec3::new(-0.5, 0.5, -4.),
        ),
    ] {
        camera.set_matrices(Mat4::from_translation(-eye), projection);
        let (projected, status) = camera.project(point).unwrap();
        assert_eq!(status, ProjectionResType::InsideFrustum);
        assert!(projected.truncate().abs_diff_eq(screen, 1e-6));
        let unprojected = camera.unproject(screen);
        assert!(unprojected.abs_diff_eq(near, 1e-5));
        let (round_trip, status) = camera.project(unprojected).unwrap();
        assert_eq!(status, ProjectionResType::InsideFrustum);
        assert!(round_trip.abs_diff_eq(screen.extend(0.), 1e-5));

        let receivers = crate::shadow_receivers::SunShadowReceivers::new(
            crate::SceneViewport::new(&camera, (16, 8)),
            camera.get_cached_view_projection_matrix(),
        )
        .unwrap();
        assert!(
            receivers
                .world_at([4, 2], projected.z)
                .unwrap()
                .abs_diff_eq(point, 1e-5)
        );
    }
}

#[test]
fn invalid_clip_and_degenerate_viewport_never_publish_nonfinite_points() {
    let mut camera = CameraClass::new();
    for point in [
        Vec3::ZERO,
        Vec3::Z,
        -Vec3::Z * 0.5,
        Vec3::NAN,
        Vec3::INFINITY,
    ] {
        assert_eq!(
            camera.project(point).unwrap(),
            (Vec3::ZERO, ProjectionResType::OutsideNearClip)
        );
    }
    let (far, status) = camera.project(-Vec3::Z * 2000.).unwrap();
    assert_eq!(status, ProjectionResType::OutsideFarClip);
    assert!(far.z > 1.);
    let (outside, status) = camera.project(Vec3::new(5., 0., -2.)).unwrap();
    assert_eq!(status, ProjectionResType::OutsideFrustum);
    assert!(outside.x > 1.);
    assert_eq!(camera.unproject(Vec2::NAN), Vec3::ZERO);
    camera.set_projection_matrix(Mat4::ZERO);
    assert_eq!(camera.unproject(Vec2::splat(0.5)), Vec3::ZERO);
    camera.set_projection_matrix(Mat4::IDENTITY);
    camera.set_viewport(Vec2::ZERO, Vec2::X);
    assert_eq!(camera.unproject(Vec2::ZERO), Vec3::ZERO);
    assert_eq!(
        camera.project(Vec3::ZERO).unwrap(),
        (Vec3::ZERO, ProjectionResType::OutsideFrustum)
    );
}
