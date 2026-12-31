//! Camera Class - Core camera functionality with projection and view matrices
//!
//! This module implements the CameraClass from the original C++ code,
//! providing comprehensive camera control with WGPU integration.

use super::frustum::FrustumClass;
use super::viewport::ViewportClass;
use crate::core::error::Result;
use crate::core::wwstring::StringClass;
use crate::render_object_system::{AABoxClass, SphereClass};
use crate::render_object_system::{
    AABoxCollisionTestClass, AABoxIntersectionTestClass, DecalGeneratorClass, MaterialInfoClass,
    OBBoxCollisionTestClass, OBBoxIntersectionTestClass, RayCollisionTestClass, RenderInfoClass,
    RenderObjClass, SpecialRenderInfoClass,
};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use ww3d_core::RenderObjClassId;

/// Projection type enumeration
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProjectionType {
    /// Perspective projection
    Perspective = 0,
    /// Orthographic projection
    Ortho,
}

/// Projection result type enumeration
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProjectionResType {
    /// Point is inside frustum
    InsideFrustum,
    /// Point is outside frustum
    OutsideFrustum,
    /// Point is outside near clip plane
    OutsideNearClip,
    /// Point is outside far clip plane
    OutsideFarClip,
}

/// Off-center right-handed projection with WGPU depth in [0, 1].
fn frustum_rh(left: f32, right: f32, bottom: f32, top: f32, z_near: f32, z_far: f32) -> Mat4 {
    let sx = (2.0 * z_near) / (right - left);
    let sy = (2.0 * z_near) / (top - bottom);
    let a = (right + left) / (right - left);
    let b = (top + bottom) / (top - bottom);
    let c = z_far / (z_near - z_far);
    let d = (z_near * z_far) / (z_near - z_far);
    Mat4::from_cols(
        Vec4::new(sx, 0.0, 0.0, 0.0),
        Vec4::new(0.0, sy, 0.0, 0.0),
        Vec4::new(a, b, c, -1.0),
        Vec4::new(0.0, 0.0, d, 0.0),
    )
}

/// Camera Class - Core camera with projection and view matrices
#[derive(Debug)]
pub struct CameraClass {
    /// Camera name
    name: StringClass,
    /// Local display choice. Does not affect the view or culling matrices.
    pub(crate) surface_detail: bool,
    pub(crate) night_lighting: bool,
    reef_waterlines: [[f32; 4]; 8],
    /// Transform matrix
    transform: Mat4,
    /// Whether transform is identity
    transform_identity: bool,

    /// Projection type
    projection_type: ProjectionType,
    /// Near clip plane distance
    near_clip: f32,
    /// Far clip plane distance
    far_clip: f32,
    /// Z-buffer minimum value
    zbuffer_min: f32,
    /// Z-buffer maximum value
    zbuffer_max: f32,

    /// View plane minimum point
    view_plane_min: Vec2,
    /// View plane maximum point
    view_plane_max: Vec2,
    /// Horizontal field of view (in radians)
    hfov: f32,
    /// Vertical field of view (in radians)
    vfov: f32,
    /// Aspect ratio
    aspect_ratio: f32,

    /// Viewport
    viewport: ViewportClass,
    /// Depth range start
    depth_start: f32,
    /// Depth range end
    depth_end: f32,

    /// Cached view matrix
    view_matrix: Mat4,
    /// Cached projection matrix
    projection_matrix: Mat4,
    /// Cached view-projection matrix
    view_projection_matrix: Mat4,

    /// Frustum for culling
    frustum: FrustumClass,

    /// Reference count
    ref_count: std::sync::atomic::AtomicU32,
}

impl CameraClass {
    pub fn set_night_lighting(&mut self, night: bool) {
        self.night_lighting = night;
    }

    pub fn set_reef_waterlines(&mut self, reefs: [[f32; 4]; 8]) {
        self.reef_waterlines = reefs;
    }

    pub(crate) fn reef_level(&self, x: f32, z: f32) -> Option<f32> {
        self.reef_waterlines.iter().filter_map(|&[cx, level, cz, radius]| {
            let d2 = (x - cx).powi(2) + (z - cz).powi(2);
            (d2 < radius * radius).then_some((d2, level))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, level)| level)
    }

    pub fn set_surface_detail(&mut self, enabled: bool) {
        self.surface_detail = enabled;
    }

    /// Create new camera with default settings
    pub fn new() -> Self {
        let mut camera = Self {
            name: StringClass::empty(),
            surface_detail: false,
            night_lighting: false,
            reef_waterlines: [[0.; 4]; 8],
            transform: Mat4::IDENTITY,
            transform_identity: true,
            projection_type: ProjectionType::Perspective,
            near_clip: 1.0,
            far_clip: 1000.0,
            zbuffer_min: 0.0,
            zbuffer_max: 1.0,
            view_plane_min: Vec2::new(-1.0, -1.0),
            view_plane_max: Vec2::new(1.0, 1.0),
            hfov: std::f32::consts::PI / 3.0, // 60 degrees
            vfov: std::f32::consts::PI / 3.0, // 60 degrees
            aspect_ratio: 1.0,
            viewport: ViewportClass::new(),
            depth_start: 0.0,
            depth_end: 1.0,
            view_matrix: Mat4::IDENTITY,
            projection_matrix: Mat4::IDENTITY,
            view_projection_matrix: Mat4::IDENTITY,
            frustum: FrustumClass::new(),
            ref_count: std::sync::atomic::AtomicU32::new(1),
        };

        camera.update_aspect_ratio();
        camera.update_matrices();
        camera
    }

    /// Set aspect ratio.
    ///
    /// C++ `Set_Aspect_Ratio` rewrites `ViewPlane.Min.Y/Max.Y = X / AspectRatio`
    /// so the view plane remains the single source of truth for projection,
    /// frustum, FOV, and `Get_Screen_Size`.
    pub fn set_aspect_ratio(&mut self, aspect_ratio: f32) {
        self.aspect_ratio = aspect_ratio;
        if aspect_ratio.abs() > f32::EPSILON {
            self.view_plane_min.y = self.view_plane_min.x / aspect_ratio;
            self.view_plane_max.y = self.view_plane_max.x / aspect_ratio;
        }
        self.update_fov_from_view_plane();
        self.update_matrices();
    }

    /// Set viewport
    pub fn set_viewport(&mut self, min: Vec2, max: Vec2) {
        self.viewport = ViewportClass::from_min_max(min, max);
    }

    /// Get viewport
    pub fn get_viewport(&self) -> &ViewportClass {
        &self.viewport
    }

    /// Get projection matrix
    pub fn get_projection_matrix(&mut self) -> Mat4 {
        self.projection_matrix
    }

    /// Get cached projection matrix
    pub fn get_cached_projection_matrix(&self) -> Mat4 {
        self.projection_matrix
    }

    /// Get view matrix
    pub fn get_view_matrix(&mut self) -> Mat4 {
        self.view_matrix
    }

    /// Get cached view matrix
    pub fn get_cached_view_matrix(&self) -> Mat4 {
        self.view_matrix
    }

    /// Get view-projection matrix
    pub fn get_view_projection_matrix(&mut self) -> Mat4 {
        self.view_projection_matrix
    }

    /// Get cached view-projection matrix
    pub fn get_cached_view_projection_matrix(&self) -> Mat4 {
        self.view_projection_matrix
    }

    /// Get view matrix
    pub fn view_matrix(&mut self) -> Mat4 {
        self.get_view_matrix()
    }

    /// Get projection matrix
    pub fn projection_matrix(&mut self) -> Mat4 {
        self.get_projection_matrix()
    }

    /// Get view-projection matrix
    pub fn view_projection_matrix(&mut self) -> Mat4 {
        self.get_view_projection_matrix()
    }

    /// Get camera position (convenience alias for get_position)
    pub fn position(&self) -> Vec3 {
        self.get_position()
    }

    /// C++ `Matrix3D::Get_Z_Vector` of the camera transform.
    pub fn get_z_vector(&self) -> Vec3 {
        self.transform.z_axis.truncate()
    }

    /// Inside points use normalized attachment coordinates, with Y down.
    /// Clipped points retain the C++ Project result (camera.cpp:330–357).
    pub fn project(&mut self, world_point: Vec3) -> Result<(Vec3, ProjectionResType)> {
        let clip = self.view_projection_matrix * world_point.extend(1.);
        if !clip.is_finite() || clip.w <= 0. || clip.z < 0. {
            return Ok((Vec3::ZERO, ProjectionResType::OutsideNearClip));
        }
        let ndc = clip.truncate() / clip.w;
        if !ndc.is_finite() {
            return Ok((Vec3::ZERO, ProjectionResType::OutsideFrustum));
        }
        if ndc.z > 1. {
            return Ok((ndc, ProjectionResType::OutsideFarClip));
        }
        if ndc.x.abs() > 1. || ndc.y.abs() > 1. {
            return Ok((ndc, ProjectionResType::OutsideFrustum));
        }

        let uv = Vec2::new(1. + ndc.x, 1. - ndc.y) * 0.5;
        let size = self.viewport.size();
        let screen = self.viewport.min + uv * size;
        if !screen.is_finite() || size.min_element() <= 0. {
            return Ok((Vec3::ZERO, ProjectionResType::OutsideFrustum));
        }
        Ok((screen.extend(ndc.z), ProjectionResType::InsideFrustum))
    }

    /// Map a normalized attachment coordinate to the WGPU near plane.
    /// Device_To_View_Space (camera.cpp:588–610) subtracts both viewport
    /// offsets before scaling. Off-viewport coordinates still extrapolate.
    /// A degenerate projection has no point and returns zero.
    pub fn unproject(&mut self, screen_point: Vec2) -> Vec3 {
        let size = self.viewport.size();
        if !screen_point.is_finite() || !size.is_finite() || size.min_element() <= 0. {
            return Vec3::ZERO;
        }
        let Some(inverse) = self.view_projection_matrix.try_inverse() else {
            return Vec3::ZERO;
        };
        let uv = (screen_point - self.viewport.min) / size;
        let point = inverse * Vec4::new(2. * uv.x - 1., 1. - 2. * uv.y, 0., 1.);
        if !point.is_finite() || point.w <= 0. {
            return Vec3::ZERO;
        }
        let world = point.truncate() / point.w;
        if world.is_finite() { world } else { Vec3::ZERO }
    }

    /// Get frustum
    pub fn get_frustum(&self) -> &FrustumClass {
        &self.frustum
    }

    /// C++ `CameraClass::Cull_Sphere` — true when the sphere is outside.
    pub fn cull_sphere(&self, center: Vec3, radius: f32) -> bool {
        !self.frustum.intersects_sphere(&center, radius)
    }

    /// C++ `RenderObjClass::Get_Screen_Size` using this camera's viewport/view-plane.
    pub fn get_screen_size(&self, sphere_center: Vec3, sphere_radius: f32) -> f32 {
        let view_plane_w = self.view_plane_max.x - self.view_plane_min.x;
        let view_plane_h = self.view_plane_max.y - self.view_plane_min.y;
        if view_plane_w <= 0.0 || view_plane_h <= 0.0 {
            return 0.0;
        }
        let width_factor = self.viewport.width() / view_plane_w;
        let height_factor = self.viewport.height() / view_plane_h;
        let dist = (sphere_center - self.get_position()).length();
        let radius = if dist != 0.0 {
            sphere_radius / dist
        } else {
            0.0
        };
        std::f32::consts::PI * radius * radius * width_factor * height_factor
    }

    /// Get camera position
    pub fn get_position(&self) -> Vec3 {
        self.transform.w_axis.truncate()
    }

    /// Look at target
    pub fn look_at(&mut self, target: Vec3, up: Vec3) {
        let position = self.get_position();
        let forward = (target - position).normalize();
        let right = up.cross(forward).normalize();
        let up_corrected = forward.cross(right).normalize();

        // Reconstruct the matrix with new orientation
        let position = self.get_position();
        self.transform = Mat4::from_cols(
            Vec4::new(right.x, up_corrected.x, -forward.x, 0.0),
            Vec4::new(right.y, up_corrected.y, -forward.y, 0.0),
            Vec4::new(right.z, up_corrected.z, -forward.z, 0.0),
            Vec4::new(position.x, position.y, position.z, 1.0),
        );
        self.transform_identity = false;
        self.update_matrices();
    }

    /// Set camera position
    pub fn set_position(&mut self, position: Vec3) {
        self.transform.w_axis.x = position.x;
        self.transform.w_axis.y = position.y;
        self.transform.w_axis.z = position.z;
        self.transform_identity = false;
        self.update_matrices();
    }

    /// Set view matrix directly
    pub fn set_view_matrix(&mut self, view_matrix: Mat4) {
        self.set_matrices(view_matrix, self.projection_matrix);
    }

    /// Set projection matrix directly
    pub fn set_projection_matrix(&mut self, projection_matrix: Mat4) {
        self.projection_matrix = projection_matrix;
        self.refresh_view_projection();
    }

    /// Install the exact host camera as one observation. Rebuilding from
    /// the view plane here would discard the custom tactical projection.
    pub fn set_matrices(&mut self, view: Mat4, projection: Mat4) {
        self.view_matrix = view;
        self.transform = view.inverse();
        self.transform_identity = self.transform == Mat4::IDENTITY;
        self.projection_matrix = projection;
        self.refresh_view_projection();
    }

    /// World transform of the camera (C++ `Get_Transform`).
    pub fn transform_matrix(&self) -> Mat4 {
        self.transform
    }

    // Private helper methods

    /// Update FOV from view plane (does not rewrite the plane).
    fn update_fov_from_view_plane(&mut self) {
        let width = self.view_plane_max.x - self.view_plane_min.x;
        let height = self.view_plane_max.y - self.view_plane_min.y;
        self.hfov = 2.0 * width.atan2(2.0);
        self.vfov = 2.0 * height.atan2(2.0);
    }

    /// Update aspect ratio
    fn update_aspect_ratio(&mut self) {
        let width = self.view_plane_max.x - self.view_plane_min.x;
        let height = self.view_plane_max.y - self.view_plane_min.y;
        if height.abs() > f32::EPSILON {
            self.aspect_ratio = width / height;
        }
    }

    /// Update matrices from the view plane (C++ `Update_Frustum` projection).
    fn update_matrices(&mut self) {
        self.view_matrix = self.transform.inverse();

        match self.projection_type {
            ProjectionType::Perspective => {
                let znear = self.near_clip.max(1.0e-6);
                let left = self.view_plane_min.x * znear;
                let right = self.view_plane_max.x * znear;
                let bottom = self.view_plane_min.y * znear;
                let top = self.view_plane_max.y * znear;
                self.projection_matrix = frustum_rh(
                    left,
                    right,
                    bottom,
                    top,
                    znear,
                    self.far_clip.max(znear + 1.0e-4),
                );
            }
            ProjectionType::Ortho => {
                self.projection_matrix = Mat4::orthographic_rh(
                    self.view_plane_min.x,
                    self.view_plane_max.x,
                    self.view_plane_min.y,
                    self.view_plane_max.y,
                    self.near_clip,
                    self.far_clip,
                );
            }
        }

        self.refresh_view_projection();
    }

    fn refresh_view_projection(&mut self) {
        self.view_projection_matrix = self.projection_matrix * self.view_matrix;
        self.frustum.update_from_matrix(self.view_projection_matrix);
    }

}

impl RenderObjClass for CameraClass {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn class_id(&self) -> RenderObjClassId {
        RenderObjClassId::Camera
    }

    fn clone_render_obj(&self) -> Box<dyn RenderObjClass> {
        Box::new(self.clone())
    }

    fn render(&self, _rinfo: &RenderInfoClass) -> Result<()> {
        // Cameras don't render geometry
        Ok(())
    }

    fn set_transform(&mut self, transform: Mat4) {
        self.transform = transform;
        self.transform_identity = self.transform == Mat4::IDENTITY;
        self.update_matrices();
    }

    fn set_position(&mut self, position: Vec3) {
        // Update position in the matrix (4th column)
        self.transform.w_axis = Vec4::new(position.x, position.y, position.z, 1.0);
        self.transform_identity = false;
        self.update_matrices();
    }

    fn get_transform(&self) -> &Mat4 {
        &self.transform
    }

    fn get_bounding_sphere(&self) -> SphereClass {
        // Camera has no meaningful bounding volume
        SphereClass::new(self.position(), 1.0)
    }

    fn get_bounding_box(&self) -> AABoxClass {
        // Camera has no meaningful bounding volume
        let pos = self.position();
        AABoxClass::from_center_and_extent(pos, Vec3::new(1.0, 1.0, 1.0))
    }

    fn get_name(&self) -> &str {
        self.name.as_str()
    }

    fn set_name(&mut self, name: &str) {
        self.name = StringClass::from(name);
    }

    fn add_engine_ref(&self) {
        self.ref_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn release_engine_ref(&self) {
        let old_count = self
            .ref_count
            .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        if old_count == 1 {
            // Camera will be dropped when this reference goes out of scope
        }
    }

    fn clone_obj(&self) -> Box<dyn RenderObjClass> {
        Box::new(self.clone())
    }

    fn get_num_polys(&self) -> usize {
        0 // Cameras don't have polygons
    }

    fn special_render(&self, _rinfo: &SpecialRenderInfoClass) -> Result<()> {
        // Cameras don't have special rendering
        Ok(())
    }

    fn cast_ray(&self, _raytest: &mut RayCollisionTestClass) -> bool {
        false // Cameras don't intersect rays
    }

    fn cast_aabox(&self, _boxtest: &mut AABoxCollisionTestClass) -> bool {
        false // Cameras don't intersect AABox
    }

    fn cast_obbox(&self, _boxtest: &mut OBBoxCollisionTestClass) -> bool {
        false // Cameras don't intersect OBBox
    }

    fn intersect_aabox(&self, _boxtest: &AABoxIntersectionTestClass) -> bool {
        false // Cameras don't intersect AABox
    }

    fn intersect_obbox(&self, _boxtest: &OBBoxIntersectionTestClass) -> bool {
        false // Cameras don't intersect OBBox
    }

    fn get_obj_space_bounding_sphere(&self) -> SphereClass {
        SphereClass::new(Vec3::ZERO, 1.0) // Default small sphere
    }

    fn get_obj_space_bounding_box(&self) -> AABoxClass {
        AABoxClass::from_center_and_extent(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0))
        // Default small box
    }

    fn scale(&mut self, scale: f32) {
        // Scale the camera transform
        let scale_matrix = Mat4::from_scale(Vec3::splat(scale));
        self.transform = scale_matrix * self.transform;
        self.transform_identity = self.transform == Mat4::IDENTITY;
        self.update_matrices();
    }

    fn scale_xyz(&mut self, scale_x: f32, scale_y: f32, scale_z: f32) {
        // Non-uniform scale the camera transform
        let scale_matrix = Mat4::from_scale(Vec3::new(scale_x, scale_y, scale_z));
        self.transform = scale_matrix * self.transform;
        self.transform_identity = self.transform == Mat4::IDENTITY;
        self.update_matrices();
    }

    fn get_material_info(&self) -> Option<&MaterialInfoClass> {
        None // Cameras don't have materials
    }

    fn get_sort_level(&self) -> i32 {
        0 // Default sort level
    }

    fn set_sort_level(&mut self, _level: i32) {
        // Cameras don't use sort levels
    }

    fn create_decal<'a>(&'a mut self, _generator: &mut DecalGeneratorClass<'a>) {
        // Cameras don't support decals
    }

    fn delete_decal(&mut self, _decal_id: u32) {
        // Cameras don't support decals
    }

    fn transform(&self) -> &Mat4 {
        &self.transform
    }

    fn engine_refs(&self) -> usize {
        self.ref_count.load(std::sync::atomic::Ordering::Relaxed) as usize
    }
}

impl Clone for CameraClass {
    fn clone(&self) -> Self {
        let cloned = Self {
            name: self.name.clone(),
            surface_detail: self.surface_detail,
            night_lighting: self.night_lighting,
            reef_waterlines: self.reef_waterlines,
            transform: self.transform,
            transform_identity: self.transform_identity,
            projection_type: self.projection_type,
            near_clip: self.near_clip,
            far_clip: self.far_clip,
            zbuffer_min: self.zbuffer_min,
            zbuffer_max: self.zbuffer_max,
            view_plane_min: self.view_plane_min,
            view_plane_max: self.view_plane_max,
            hfov: self.hfov,
            vfov: self.vfov,
            aspect_ratio: self.aspect_ratio,
            viewport: self.viewport,
            depth_start: self.depth_start,
            depth_end: self.depth_end,
            view_matrix: self.view_matrix,
            projection_matrix: self.projection_matrix,
            view_projection_matrix: self.view_projection_matrix,
            frustum: self.frustum.clone(),
            ref_count: std::sync::atomic::AtomicU32::new(1),
        };

        cloned
    }
}

impl Default for CameraClass {
    fn default() -> Self {
        Self::new()
    }
}

