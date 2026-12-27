//! Camera projection, world/screen conversion, pick rays and region selection.

use super::*;

impl View {
    pub(super) fn build_camera_eye_and_target(&self) -> (Point3, Point3) {
        if self.is_camera_slaved {
            if let (Some(eye), Some(target)) = (self.slave_eye, self.slave_target) {
                return (eye, target);
            }
        }

        let mut pos = self.position;
        pos.x += self.shake_offset.x;
        pos.y += self.shake_offset.y;
        if self.camera_constraint_valid {
            pos.x = pos
                .x
                .clamp(self.camera_constraint_lo.x, self.camera_constraint_hi.x);
            pos.y = pos
                .y
                .clamp(self.camera_constraint_lo.y, self.camera_constraint_hi.y);
        }

        let mut source = if self.use_real_zoom_cam {
            Vec3::new(
                self.camera_offset.x,
                self.camera_offset.y,
                self.camera_offset.z,
            )
        } else {
            Vec3::new(
                self.camera_offset.x * self.zoom,
                self.camera_offset.y * self.zoom,
                self.camera_offset.z * self.zoom,
            )
        };
        if source.z.abs() < 1.0e-4 {
            source.z = DEFAULT_CAMERA_HEIGHT.max(1.0);
        }

        let factor = 1.0 - (self.ground_level / source.z);
        source = rotate_vec_around_x(source, self.pitch_angle);
        source = rotate_vec_around_z(source, self.angle);
        source *= factor;
        source.x += pos.x;
        source.y += pos.y;
        source.z += self.ground_level;

        let mut target = Vec3::new(pos.x, pos.y, self.ground_level);
        let mut fx_pitch = self.fx_pitch;
        if self.use_real_zoom_cam {
            let mut pitch_adjust = 1.0;
            if !self.display_letter_boxed {
                let capped = self.zoom.clamp(MIN_CAPPED_ZOOM, 1.0);
                source.z *= 0.5 + capped * 0.5;
                pitch_adjust = capped;
            }
            fx_pitch = 0.25 + pitch_adjust * 0.75;
            let denom = fx_pitch.max(1.0e-4);
            source.x = target.x + (source.x - target.x) / denom;
            source.y = target.y + (source.y - target.y) / denom;
        } else if fx_pitch <= 1.0 {
            let height = (source.z - target.z) * fx_pitch;
            target.z = source.z - height;
        } else {
            source.x = target.x + (source.x - target.x) / fx_pitch;
            source.y = target.y + (source.y - target.y) / fx_pitch;
        }

        (
            Point3::new(source.x, source.y, source.z),
            Point3::new(target.x, target.y, target.z),
        )
    }

    pub(super) fn camera_position_vec3(&self) -> Vec3 {
        let camera = self.get_3d_camera_position();
        Vec3::new(camera.x, camera.y, camera.z)
    }

    pub(super) fn camera_target_vec3(&self) -> Vec3 {
        let target = self.build_camera_eye_and_target().1;
        Vec3::new(target.x, target.y, target.z)
    }

    fn view_matrix(&self) -> Mat4 {
        let eye = self.camera_position_vec3();
        let mut target = self.camera_target_vec3();

        // Keep look-at stable when eye and target converge.
        if (target - eye).length_squared() < 1.0e-6 {
            target = eye + Vec3::Y;
        }

        Mat4::look_at_rh(eye, target, Vec3::Z)
    }

    fn projection_matrix(&self) -> Mat4 {
        let width = self.width.max(1) as f32;
        let height = self.height.max(1) as f32;
        let aspect = width / height;

        match self.projection_mode {
            ProjectionMode::Perspective => {
                let hfov = self.fov.clamp(0.1, PI - 0.1);
                let vfov = vertical_fov_from_horizontal(hfov, aspect);
                Mat4::perspective_rh_gl(vfov, aspect, DEFAULT_NEAR_CLIP, DEFAULT_FAR_CLIP)
            }
            ProjectionMode::Orthographic => {
                let ortho_scale = self.zoom.max(0.1);
                let half_w = width * 0.5 * ortho_scale;
                let half_h = height * 0.5 * ortho_scale;
                Mat4::orthographic_rh_gl(
                    -half_w,
                    half_w,
                    -half_h,
                    half_h,
                    DEFAULT_NEAR_CLIP,
                    DEFAULT_FAR_CLIP,
                )
            }
        }
    }

    fn view_projection_matrix(&self) -> Mat4 {
        self.projection_matrix() * self.view_matrix()
    }

    /// Basic world-to-screen transformation
    pub fn world_to_screen(&self, world: &Point3) -> Option<IPoint2> {
        match self.world_to_screen_tri_return(world) {
            (WorldToScreenReturn::InsideFrustum, Some(screen)) => Some(screen),
            _ => None,
        }
    }

    /// Transform world coordinate to screen with detailed return information
    pub fn world_to_screen_tri_return(
        &self,
        world: &Point3,
    ) -> (WorldToScreenReturn, Option<IPoint2>) {
        if self.width <= 0 || self.height <= 0 {
            return (WorldToScreenReturn::Invalid, None);
        }

        let world_vec = Vec4::new(world.x, world.y, world.z, 1.0);
        let clip = self.view_projection_matrix() * world_vec;
        if !clip.is_finite() || clip.w.abs() < 1.0e-6 {
            return (WorldToScreenReturn::Invalid, None);
        }
        if self.projection_mode == ProjectionMode::Perspective && clip.w <= 0.0 {
            return (WorldToScreenReturn::Invalid, None);
        }

        let ndc = clip.truncate() / clip.w;
        if !ndc.is_finite() {
            return (WorldToScreenReturn::Invalid, None);
        }

        let screen_x = ((ndc.x + 1.0) * 0.5 * self.width as f32 + self.origin_x as f32).round();
        let screen_y = ((1.0 - ndc.y) * 0.5 * self.height as f32 + self.origin_y as f32).round();

        let in_bounds = ndc.x >= -1.0
            && ndc.x <= 1.0
            && ndc.y >= -1.0
            && ndc.y <= 1.0
            && ndc.z >= -1.0
            && ndc.z <= 1.0;

        let return_type = if in_bounds {
            WorldToScreenReturn::InsideFrustum
        } else {
            WorldToScreenReturn::OutsideFrustum
        };

        (
            return_type,
            Some(IPoint2::new(screen_x as i32, screen_y as i32)),
        )
    }

    /// Transform screen coordinate to world coordinate at specific Z height
    pub fn screen_to_world_at_z(&self, screen: &IPoint2, z: f32) -> Result<Point3, ViewError> {
        if self.width <= 0 || self.height <= 0 {
            return Err(ViewError::NotInitialized);
        }

        let x = ((screen.x - self.origin_x) as f32 / self.width as f32) * 2.0 - 1.0;
        let y = 1.0 - ((screen.y - self.origin_y) as f32 / self.height as f32) * 2.0;

        let inverse = self.view_projection_matrix().inverse();
        if !inverse.is_finite() {
            return Err(ViewError::InvalidTransformation);
        }

        let near_clip = Vec4::new(x, y, -1.0, 1.0);
        let far_clip = Vec4::new(x, y, 1.0, 1.0);

        let near_world4 = inverse * near_clip;
        let far_world4 = inverse * far_clip;
        if near_world4.w.abs() < 1.0e-6 || far_world4.w.abs() < 1.0e-6 {
            return Err(ViewError::InvalidTransformation);
        }

        let near_world = near_world4.truncate() / near_world4.w;
        let far_world = far_world4.truncate() / far_world4.w;
        let direction = far_world - near_world;

        if direction.z.abs() < 1.0e-6 {
            return Err(ViewError::OutOfRange);
        }

        let t = (z - near_world.z) / direction.z;
        if !t.is_finite() {
            return Err(ViewError::InvalidTransformation);
        }

        let hit = near_world + direction * t;
        Ok(Point3::new(hit.x, hit.y, z))
    }

    /// Transform screen coordinate to world coordinate (on terrain)
    pub fn screen_to_world(&self, screen: &IPoint2) -> Result<Point3, ViewError> {
        self.screen_to_world_at_z(screen, 0.0)
    }

    /// Transform screen coordinate to a point on the 3D heightmap.
    ///
    /// C++ `W3DView::screenToTerrain`: pick ray through `TheTerrainRenderObject->Cast_Ray`.
    pub fn screen_to_terrain(&self, screen: &IPoint2) -> Result<Point3, ViewError> {
        if let Some((_, world)) = self
            .location_requests
            .iter()
            .rev()
            .find(|(cached, _)| cached.x == screen.x && cached.y == screen.y)
        {
            return Ok(*world);
        }

        let (ray_start, ray_end) = self.get_pick_ray(screen)?;
        let hit = if let Some(intersection) = intersect_terrain_ray(ray_start, ray_end) {
            Point3::new(intersection.x, intersection.y, intersection.z)
        } else {
            self.screen_to_world_at_z(screen, 0.0)?
        };
        Ok(hit)
    }

    /// C++ `W3DView::getPickRay`.
    pub fn get_pick_ray(&self, screen: &IPoint2) -> Result<(Vec3, Vec3), ViewError> {
        if self.width <= 0 || self.height <= 0 {
            return Err(ViewError::NotInitialized);
        }
        let x = ((screen.x - self.origin_x) as f32 / self.width as f32) * 2.0 - 1.0;
        let y = 1.0 - ((screen.y - self.origin_y) as f32 / self.height as f32) * 2.0;
        let inverse = self.view_projection_matrix().inverse();
        if !inverse.is_finite() {
            return Err(ViewError::InvalidTransformation);
        }
        let near_clip = Vec4::new(x, y, -1.0, 1.0);
        let far_clip = Vec4::new(x, y, 1.0, 1.0);
        let near_world4 = inverse * near_clip;
        let far_world4 = inverse * far_clip;
        if near_world4.w.abs() < 1.0e-6 || far_world4.w.abs() < 1.0e-6 {
            return Err(ViewError::InvalidTransformation);
        }
        let near_world = near_world4.truncate() / near_world4.w;
        let far_world = far_world4.truncate() / far_world4.w;
        let mut dir = far_world - near_world;
        if dir.length_squared() < 1.0e-12 {
            return Err(ViewError::InvalidTransformation);
        }
        dir = dir.normalize() * DEFAULT_FAR_CLIP;
        let start = self.camera_position_vec3();
        Ok((start, start + dir))
    }

    /// C++ `W3DView::pickDrawable`: skip opaque GUI, cast a 3D ray through drawables.
    pub fn pick_drawable(
        &self,
        screen: &IPoint2,
        _force_attack: bool,
        _pick_type: PickType,
        window_query: &mut dyn FnMut(i32, i32) -> bool,
    ) -> Option<u32> {
        with_drawable_manager_ref(|manager| {
            self.pick_drawable_with_manager(
                screen,
                _force_attack,
                _pick_type,
                window_query,
                manager,
            )
        })
    }

    pub fn pick_drawable_with_manager(
        &self,
        screen: &IPoint2,
        _force_attack: bool,
        _pick_type: PickType,
        window_query: &mut dyn FnMut(i32, i32) -> bool,
        manager: &crate::drawable::DrawableManager,
    ) -> Option<u32> {
        if window_query(screen.x, screen.y) {
            return None;
        }
        let (ray_start, ray_end) = self.get_pick_ray(screen).ok()?;
        let dir = ray_end - ray_start;
        let dir_len_sq = dir.length_squared();
        if dir_len_sq < 1.0e-8 {
            return None;
        }

        let mut best_id = None;
        let mut best_t = f32::MAX;
        for id in manager.get_all_drawable_ids() {
            let Some(drawable) = manager.get_drawable(id) else {
                continue;
            };
            if !drawable.is_visible() {
                continue;
            }
            let (center, radius) = drawable.get_bounding_sphere();
            let sphere_center = Vec3::new(center.x, center.y, center.z);
            let radius = radius.max(1.0);
            if let Some(t) = ray_sphere_t(ray_start, dir, sphere_center, radius) {
                if t >= 0.0 && t <= 1.0 && t < best_t {
                    best_t = t;
                    best_id = Some(drawable.get_object_id().unwrap_or(drawable.get_id().0));
                }
            }
        }
        best_id
    }

    /// C++ `W3DView::iterateDrawablesInRegion`: project drawable centers into the screen box.
    pub fn iterate_drawables_in_region(
        &self,
        region: Option<(IPoint2, IPoint2)>,
        window_query: &mut dyn FnMut(i32, i32) -> bool,
    ) -> Vec<u32> {
        with_drawable_manager_ref(|manager| {
            self.iterate_drawables_in_region_with_manager(region, window_query, manager)
        })
    }

    pub fn iterate_drawables_in_region_with_manager(
        &self,
        region: Option<(IPoint2, IPoint2)>,
        window_query: &mut dyn FnMut(i32, i32) -> bool,
        manager: &crate::drawable::DrawableManager,
    ) -> Vec<u32> {
        if let Some((lo, hi)) = region {
            if lo.x == hi.x && lo.y == hi.y {
                return self
                    .pick_drawable_with_manager(
                        &lo,
                        true,
                        PickType::Selectable,
                        window_query,
                        manager,
                    )
                    .into_iter()
                    .collect();
            }
        }

        let mut ids = Vec::new();
        for id in manager.get_all_drawable_ids() {
            let Some(drawable) = manager.get_drawable(id) else {
                continue;
            };
            if !drawable.is_visible() {
                continue;
            }
            let pos = drawable.get_position();
            let point = Point3::new(pos.x, pos.y, pos.z);
            let Some(screen) = self.world_to_screen(&point) else {
                continue;
            };
            let inside = match region {
                None => true,
                Some((lo, hi)) => {
                    let min_x = lo.x.min(hi.x);
                    let max_x = lo.x.max(hi.x);
                    let min_y = lo.y.min(hi.y);
                    let max_y = lo.y.max(hi.y);
                    screen.x >= min_x && screen.x <= max_x && screen.y >= min_y && screen.y <= max_y
                }
            };
            if inside {
                ids.push(drawable.get_object_id().unwrap_or(drawable.get_id().0));
            }
        }
        ids
    }
}
