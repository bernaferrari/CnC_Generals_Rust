use super::*;
use crate::rendering::{frustum, mesh_system::extract_frustum_planes};
use glam::{Mat4, Vec3, Vec4};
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
