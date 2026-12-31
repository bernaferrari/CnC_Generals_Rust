/// Scene graph and camera system for WW3D
///
/// This module implements the scene graph, camera system, and rendering layers.
use crate::errors::{W3DError, W3DResult};
use crate::render_object::{BoundingSphere, RenderInfo, RenderObject};
use glam::{Mat4, Quat, Vec3};

/// Camera projection type
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectionType {
    Perspective,
    Orthographic,
}

/// Camera class for viewing the scene
#[derive(Debug, Clone)]
pub struct Camera {
    name: String,
    position: Vec3,
    rotation: Quat,
    projection_type: ProjectionType,
    fov: f32,
    aspect_ratio: f32,
    near_plane: f32,
    far_plane: f32,
    ortho_width: f32,
    ortho_height: f32,
    view_matrix: Mat4,
    projection_matrix: Mat4,
    view_projection_matrix: Mat4,
    frustum: Frustum,
    matrices_dirty: bool,
}

impl Camera {
    pub fn new(name: String) -> Self {
        Self {
            name,
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            projection_type: ProjectionType::Perspective,
            fov: 60.0_f32.to_radians(),
            aspect_ratio: 16.0 / 9.0,
            near_plane: 0.1,
            far_plane: 1000.0,
            ortho_width: 10.0,
            ortho_height: 10.0,
            view_matrix: Mat4::IDENTITY,
            projection_matrix: Mat4::IDENTITY,
            view_projection_matrix: Mat4::IDENTITY,
            frustum: Frustum::default(),
            matrices_dirty: true,
        }
    }

    pub fn perspective(name: String, fov: f32, aspect: f32, near: f32, far: f32) -> Self {
        let mut camera = Self::new(name);
        camera.set_perspective(fov, aspect, near, far);
        camera
    }

    pub fn orthographic(name: String, width: f32, height: f32, near: f32, far: f32) -> Self {
        let mut camera = Self::new(name);
        camera.set_orthographic(width, height, near, far);
        camera
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_position(&mut self, position: Vec3) {
        self.position = position;
        self.matrices_dirty = true;
    }

    pub fn position(&self) -> Vec3 {
        self.position
    }

    pub fn set_rotation(&mut self, rotation: Quat) {
        self.rotation = rotation;
        self.matrices_dirty = true;
    }

    pub fn rotation(&self) -> Quat {
        self.rotation
    }

    pub fn look_at(&mut self, target: Vec3, up: Vec3) {
        let forward = (target - self.position).normalize();
        let right = forward.cross(up).normalize();
        let new_up = right.cross(forward);

        self.rotation = Quat::from_mat3(&glam::Mat3::from_cols(right, new_up, -forward));
        self.matrices_dirty = true;
    }

    pub fn set_perspective(&mut self, fov: f32, aspect: f32, near: f32, far: f32) {
        self.projection_type = ProjectionType::Perspective;
        self.fov = fov;
        self.aspect_ratio = aspect;
        self.near_plane = near;
        self.far_plane = far;
        self.matrices_dirty = true;
    }

    pub fn set_orthographic(&mut self, width: f32, height: f32, near: f32, far: f32) {
        self.projection_type = ProjectionType::Orthographic;
        self.ortho_width = width;
        self.ortho_height = height;
        self.near_plane = near;
        self.far_plane = far;
        self.matrices_dirty = true;
    }

    pub fn forward(&self) -> Vec3 {
        self.rotation * Vec3::NEG_Z
    }

    pub fn right(&self) -> Vec3 {
        self.rotation * Vec3::X
    }

    pub fn up(&self) -> Vec3 {
        self.rotation * Vec3::Y
    }

    pub fn update_matrices(&mut self) {
        if !self.matrices_dirty {
            return;
        }

        // Build view matrix
        let transform = Mat4::from_rotation_translation(self.rotation, self.position);
        self.view_matrix = transform.inverse();

        // Build projection matrix
        self.projection_matrix = match self.projection_type {
            ProjectionType::Perspective => {
                glam::camera::rh::proj::directx::perspective(self.fov, self.aspect_ratio, self.near_plane, self.far_plane)
            }
            ProjectionType::Orthographic => {
                let half_width = self.ortho_width * 0.5;
                let half_height = self.ortho_height * 0.5;
                glam::camera::rh::proj::directx::orthographic(
                    -half_width,
                    half_width,
                    -half_height,
                    half_height,
                    self.near_plane,
                    self.far_plane,
                )
            }
        };

        self.view_projection_matrix = self.projection_matrix * self.view_matrix;
        self.frustum = Frustum::from_view_projection(self.view_projection_matrix);
        self.matrices_dirty = false;
    }

    pub fn view_matrix(&mut self) -> Mat4 {
        self.update_matrices();
        self.view_matrix
    }

    pub fn projection_matrix(&mut self) -> Mat4 {
        self.update_matrices();
        self.projection_matrix
    }

    pub fn view_projection_matrix(&mut self) -> Mat4 {
        self.update_matrices();
        self.view_projection_matrix
    }

    pub fn is_sphere_visible(&mut self, sphere: &BoundingSphere) -> bool {
        self.update_matrices();
        self.frustum.is_sphere_visible(sphere)
    }

}

/// Rendering layer for organizing objects
#[derive(Debug)]
pub struct Layer {
    name: String,
    objects: Vec<Box<dyn RenderObject>>,
    visible: bool,
    sort_level: i32,
}

impl Layer {
    pub fn new(name: String) -> Self {
        Self {
            name,
            objects: Vec::new(),
            visible: true,
            sort_level: 0,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn add_object(&mut self, object: Box<dyn RenderObject>) {
        self.objects.push(object);
    }

    pub fn remove_object(&mut self, index: usize) -> Option<Box<dyn RenderObject>> {
        if index < self.objects.len() {
            Some(self.objects.remove(index))
        } else {
            None
        }
    }

    pub fn clear(&mut self) {
        self.objects.clear();
    }

    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    pub fn sort_level(&self) -> i32 {
        self.sort_level
    }

    pub fn set_sort_level(&mut self, level: i32) {
        self.sort_level = level;
    }

    pub fn render(&mut self, info: &RenderInfo) -> W3DResult<()> {
        if !self.visible {
            return Ok(());
        }

        for object in &mut self.objects {
            object.render(info)?;
        }

        Ok(())
    }

    pub fn objects_slice(&self) -> &[Box<dyn RenderObject>] {
        &self.objects
    }

}

/// Scene class for managing the scene graph
#[derive(Debug)]
pub struct Scene {
    name: String,
    layers: Vec<Layer>,
    cameras: Vec<Camera>,
    active_camera: Option<usize>,
    ambient_light: Vec3,
}

impl Scene {
    pub fn new(name: String) -> Self {
        Self {
            name,
            layers: Vec::new(),
            cameras: Vec::new(),
            active_camera: None,
            ambient_light: Vec3::splat(0.2),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn add_layer(&mut self, layer: Layer) -> usize {
        let index = self.layers.len();
        self.layers.push(layer);
        index
    }

    pub fn get_layer(&self, index: usize) -> Option<&Layer> {
        self.layers.get(index)
    }

    pub fn get_layer_mut(&mut self, index: usize) -> Option<&mut Layer> {
        self.layers.get_mut(index)
    }

    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }

    pub fn add_camera(&mut self, camera: Camera) -> usize {
        let index = self.cameras.len();
        self.cameras.push(camera);
        if self.active_camera.is_none() {
            self.active_camera = Some(index);
        }
        index
    }

    pub fn get_camera(&self, index: usize) -> Option<&Camera> {
        self.cameras.get(index)
    }

    pub fn active_camera(&self) -> Option<&Camera> {
        self.active_camera.and_then(|idx| self.cameras.get(idx))
    }

    pub fn active_camera_mut(&mut self) -> Option<&mut Camera> {
        self.active_camera.and_then(|idx| self.cameras.get_mut(idx))
    }

    pub fn ambient_light(&self) -> Vec3 {
        self.ambient_light
    }

    pub fn render(&mut self, delta_time: f32, elapsed_time: f32) -> W3DResult<()> {
        let camera = self
            .active_camera_mut()
            .ok_or(W3DError::NotInitialized("No active camera".to_string()))?;

        camera.update_matrices();

        let render_info = RenderInfo {
            view_projection: camera.view_projection_matrix,
            view: camera.view_matrix,
            projection: camera.projection_matrix,
            camera_position: camera.position,
            delta_time,
            elapsed_time,
        };

        // Sort layers by sort level
        self.layers.sort_by_key(|layer| layer.sort_level());

        // Render each layer
        for layer in &mut self.layers {
            layer.render(&render_info)?;
        }

        Ok(())
    }

    pub fn clear(&mut self) {
        self.layers.clear();
        self.cameras.clear();
        self.active_camera = None;
    }

}

/// Scene builder for constructing scenes
#[derive(Debug)]
pub struct SceneBuilder {
    scene: Scene,
}

impl SceneBuilder {
    pub fn new(name: String) -> Self {
        Self {
            scene: Scene::new(name),
        }
    }

    pub fn with_camera(mut self, camera: Camera) -> Self {
        self.scene.add_camera(camera);
        self
    }

    pub fn build(self) -> Scene {
        self.scene
    }
}

/// Inward planes for WGPU clip space. A default frustum admits all objects.
#[derive(Debug, Clone, Copy, Default)]
pub struct Frustum {
    planes: [FrustumPlane; 6],
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FrustumPlane {
    pub normal: Vec3,
    pub distance: f32,
}

impl FrustumPlane {
    pub fn distance_to_point(&self, point: Vec3) -> f32 {
        self.normal.dot(point) + self.distance
    }
}

/// Left, right, bottom, top, near, far. The plane equation is n·p + d >= 0.
/// DirectX and WGPU clip depth to 0 <= z <= w, so the near plane is row 2.
/// Normalize all four coefficients so sphere radii stay in world units.
pub fn extract_frustum_planes(vp: &Mat4) -> [FrustumPlane; 6] {
    let [x, y, z, w] = [0, 1, 2, 3].map(|i| vp.row(i));
    [w + x, w - x, w + y, w - y, z, w - z].map(|plane| {
        let length = plane.truncate().length();
        // Infinite far planes have no normal. A zero plane leaves culling
        // conservative without sending infinities to the GPU.
        if !plane.is_finite() || !length.is_finite() || length <= f32::EPSILON {
            return FrustumPlane::default();
        }
        FrustumPlane {
            normal: plane.truncate() / length,
            distance: plane.w / length,
        }
    })
}

impl Frustum {
    pub fn from_view_projection(vp: Mat4) -> Self {
        Self { planes: extract_frustum_planes(&vp) }
    }

    pub fn is_sphere_visible(&self, sphere: &BoundingSphere) -> bool {
        for plane in &self.planes {
            let dist = plane.distance_to_point(sphere.center);
            if dist < -sphere.radius {
                return false;
            }
        }
        true
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_camera_creation() {
        let camera = Camera::perspective(
            "main".to_string(),
            60.0_f32.to_radians(),
            16.0 / 9.0,
            0.1,
            1000.0,
        );
        assert_eq!(camera.name(), "main");
        assert_eq!(camera.position(), Vec3::ZERO);
    }

    #[test]
    fn test_camera_transform() {
        let mut camera = Camera::new("test".to_string());
        camera.set_position(Vec3::new(0.0, 5.0, 10.0));
        camera.look_at(Vec3::ZERO, Vec3::Y);

        let forward = camera.forward();
        let expected_forward = (Vec3::ZERO - camera.position()).normalize();

        assert!((forward - expected_forward).length() < 0.1);
    }

    #[test]
    fn test_layer() {
        let layer = Layer::new("test_layer".to_string());

        assert_eq!(layer.name(), "test_layer");
        assert_eq!(layer.object_count(), 0);
        assert!(layer.is_visible());
    }

    #[test]
    fn camera_rebuilds_visibility_with_position_and_projection() {
        let mut camera = Camera::orthographic("map".into(), 8., 6., 1., 100.);
        let target = BoundingSphere::new(Vec3::new(20., 0., -4.), 0.5);
        assert!(!camera.is_sphere_visible(&target));
        camera.set_position(Vec3::X * 20.);
        assert!(camera.is_sphere_visible(&target));
        camera.set_perspective(1., 1., 5., 100.);
        assert!(!camera.is_sphere_visible(&target));
        assert!(camera.is_sphere_visible(&BoundingSphere::new(Vec3::new(20., 0., -4.75), 0.5)));
    }

    #[test]
    fn infinite_far_plane_does_not_poison_the_remaining_planes() {
        let projection = Mat4::perspective_infinite_rh(1., 1., 1.);
        let planes = extract_frustum_planes(&projection);
        assert!(planes.iter().all(|p| p.normal.is_finite() && p.distance.is_finite()));
        assert_eq!(planes[5].normal, Vec3::ZERO);
        let frustum = Frustum::from_view_projection(projection);
        assert!(frustum.is_sphere_visible(&BoundingSphere::new(-Vec3::Z * 1e8, 1.)));
        assert!(!frustum.is_sphere_visible(&BoundingSphere::new(-Vec3::Z * 0.5, 0.1)));
    }

    #[test]
    fn test_frustum_sphere_culling() {
        let vp = Mat4::IDENTITY;
        let frustum = Frustum::from_view_projection(vp);

        let sphere = BoundingSphere::new(Vec3::ZERO, 1.0);
        assert!(frustum.is_sphere_visible(&sphere));
    }
}
