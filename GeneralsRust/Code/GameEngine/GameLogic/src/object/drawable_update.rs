//! Per-frame drawable updates: animation, particles, effects, and attachments.
//!
//! This is the GameLogic-side update loop corresponding to the C++ drawable
//! update path; it deliberately keeps frame ordering and fail-open behavior.

use generals_game_domain::math::PortableMath as _;
use super::*;

impl Drawable {
    /// Update drawable for one frame
    pub fn update(
        &mut self,
        delta_time: Real,
        client_frame: u32,
        logic_frame: u32,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Drawable.cpp runs fade and decal on every call, before expiration.
        // ClientUpdate dispatch still requires a receiving Core runtime.
        self.update_fade();

        // Update terrain decal opacity fade, only when a draw module exists.
        if self.decal.kind != TerrainDecalType::None {
            if let Some(first) = self
                .get_draw_modules_with_interface(ModuleInterfaceType::DRAW)
                .first()
                .cloned()
            {
                if self.decal.opacity_fade_rate != 0.0 {
                    first.with_module(|module| {
                        with_draw_module_mut(module, |draw| {
                            draw.set_terrain_decal_opacity(self.decal.opacity)
                        });
                    });
                    self.decal.opacity += self.decal.opacity_fade_rate;
                }
                if self.decal.opacity_fade_rate < 0.0 && self.decal.opacity <= 0.0 {
                    self.decal.opacity_fade_rate = 0.0;
                    self.decal.opacity = 0.0;
                    self.set_terrain_decal(TerrainDecalType::None);
                } else if self.decal.opacity_fade_rate > 0.0 && self.decal.opacity >= 1.0 {
                    self.decal.opacity = 1.0;
                    self.decal.opacity_fade_rate = 0.0;
                    first.with_module(|module| {
                        with_draw_module_mut(module, |draw| {
                            draw.set_terrain_decal_opacity(self.decal.opacity)
                        });
                    });
                }
            }
        } else {
            self.decal.opacity = 0.0;
        }

        // C++ Drawable::updateDrawable destroys when `m_expirationDate` is reached
        // (after fade and decal, before the rest of the frame). Callers drop the
        // drawable write lock and then use TheGameClient::destroy_drawable.
        if self.expiration_date != 0 && logic_frame >= self.expiration_date {
            return Ok(());
        }

        // Each invocation at a flash boundary emits a pulse.
        if self.tint.flash_count > 0 && client_frame % 15 == 0 {
            self.color_flash(Some(self.tint.flash_color), 4, 0, false);
            self.tint.flash_count -= 1;
        }

        self.update_animation(delta_time)?;
        self.update_particle_systems(delta_time)?;
        self.update_visual_effects(delta_time)?;

        // Update damage visualization
        self.update_damage_state()?;

        // Update level of detail
        self.update_level_of_detail()?;

        // Update stealth effects
        self.update_stealth_effects(delta_time)?;

        // Update environmental effects
        self.update_environmental_effects(delta_time)?;

        // Update attachments
        self.update_attachments(delta_time, client_frame, logic_frame)?;

        Ok(())
    }

    /// C++ `Drawable::getExpirationDate`.
    pub fn expiration_date(&self) -> u32 {
        self.expiration_date
    }

    /// C++ `Drawable::setExpirationDate`.
    pub fn set_expiration_date(&mut self, expiration_date: u32) {
        self.expiration_date = expiration_date;
    }

    /// C++ TracerFXNugget: walk draw modules, apply the renderer-owned input
    /// snapshot, then stamp expiration on the drawable + tracer modules.
    pub fn apply_tracer_input(
        &mut self,
        input: &generals_presentation::draw::TracerVisualInput,
    ) -> usize {
        self.expiration_date = input.expiration_date;
        let mut applied = 0usize;
        for module_handle in self.get_draw_modules_with_interface(ModuleInterfaceType::DRAW) {
            module_handle.with_module(|module| {
                with_draw_module_mut(module, |draw| {
                    if let Some(tdi) = draw.get_tracer_draw_interface_mut() {
                        tdi.set_tracer_input(input);
                        applied += 1;
                    }
                });
            });
        }
        applied
    }

    /// Set the world transform
    pub fn set_transform(&mut self, transform: Matrix3D) {
        let old_mtx = self.pose.transform;
        let old_pos = self.pose.world_position;
        let old_angle = self.pose.world_rotation.y;

        self.pose.transform = transform;
        let (scale, rotation, translation) = transform.to_scale_rotation_translation();
        self.pose.world_position = translation;
        self.pose.world_scale = scale;
        let (rx, ry, rz) = rotation.to_euler(EulerRot::XYZ);
        self.pose.world_rotation = Coord3D::new(rx, ry, rz);

        // Update bounding volumes
        self.update_bounding_volumes();

        self.react_to_transform_change(&old_mtx, &old_pos, old_angle);
    }

    /// Notify draw modules that the world transform changed.
    ///
    /// Mirrors C++ `Drawable::reactToTransformChange`.
    pub fn react_to_transform_change(
        &mut self,
        old_mtx: &Matrix3D,
        old_pos: &Coord3D,
        old_angle: Real,
    ) {
        for module_handle in self.get_draw_modules_with_interface(ModuleInterfaceType::DRAW) {
            module_handle.with_module(|module| {
                with_draw_module_mut(module, |draw| {
                    draw.react_to_transform_change(old_mtx, old_pos, old_angle);
                });
            });
        }
    }

    /// Notify draw modules that geometry changed.
    ///
    /// Mirrors C++ `Drawable::reactToGeometryChange`.
    pub fn react_to_geometry_change(&mut self) {
        for module_handle in self.get_draw_modules_with_interface(ModuleInterfaceType::DRAW) {
            module_handle.with_module(|module| {
                with_draw_module_mut(module, |draw| draw.react_to_geometry_change());
            });
        }
    }

    /// Play animation
    pub fn play_animation(
        &mut self,
        animation_name: &str,
        _loop_animation: bool,
        blend_time: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.animation.clips.contains_key(animation_name) {
            if let Some(current) = &self.animation.current_animation {
                if current == animation_name {
                    return Ok(()); // Already playing this animation
                }

                // Start blending from current animation
                if blend_time > 0.0 {
                    self.animation.blend_animations.push(AnimationBlend {
                        animation_name: current.clone(),
                        weight: 1.0,
                        fade_time: blend_time,
                        current_fade: 0.0,
                    });
                }
            }

            self.animation.current_animation = Some(animation_name.to_string());
            self.animation.time = 0.0;
        }

        Ok(())
    }

    /// Set visibility
    pub fn set_visible(&mut self, visible: bool) {
        self.visibility.is_visible = visible;
        self.update_hidden_status();
    }

    /// Set selection state
    /// Flash this drawable as if selected (short-lived visual cue).
    pub fn flash_as_selected(&mut self) {
        self.flash_as_selected_with_color(Color::new(255, 255, 255, 255));
    }

    /// C++ `Drawable::flashAsSelected(&color)` — explicit house/script color.
    pub fn flash_as_selected_with_color(&mut self, color: Color) {
        let effect = VisualEffect {
            effect_type: "SelectionFlash".to_string(),
            bone_attachment: None,
            offset: Coord3D::new(0.0, 0.0, 0.0),
            scale: 1.0,
            color,
            parameters: HashMap::new(),
        };

        // Short flash; rendering layer can interpret this effect as a selection blink.
        self.add_effect(effect, Some(0.25));
    }

    /// Flash this drawable with a script-defined color for a duration.
    /// C++ parity path: ScriptActions::doNamedFlash/doTeamFlash.
    pub fn script_flash(&mut self, color: Color, duration_seconds: Real) {
        if duration_seconds <= 0.0 {
            return;
        }

        let effect = VisualEffect {
            effect_type: "ScriptFlash".to_string(),
            bone_attachment: None,
            offset: Coord3D::new(0.0, 0.0, 0.0),
            scale: 1.0,
            color,
            parameters: HashMap::new(),
        };

        self.add_effect(effect, Some(duration_seconds.max(0.1)));
    }

    pub fn set_selected(&mut self, selected: bool) {
        self.selection.is_selected = selected;

        if selected && self.selection.selection_circle.is_none() {
            // Create default selection circle
            self.selection.selection_circle = Some(SelectionCircle {
                radius: self.geometry.bounding_sphere.radius * 1.2,
                color: Color::new(0, 255, 0, 204),
                texture: "SelectionRing.tga".to_string(),
                animation_speed: 2.0,
            });
        } else if !selected {
            self.selection.selection_circle = None;
        }
    }

    /// C++ `Drawable::setSelectable`.
    pub fn set_selectable(&mut self, selectable: bool) {
        if !selectable {
            self.set_selected(false);
        }
    }

    /// Add visual effect
    pub fn add_effect(&mut self, effect: VisualEffect, duration: Option<Real>) {
        if let Some(dur) = duration {
            self.effects.timed_effects.push(TimedEffect {
                effect,
                duration: dur,
                elapsed_time: 0.0,
                fade_in_time: 0.2,
                fade_out_time: 0.2,
            });
        } else {
            self.effects.active_effects.push(effect);
        }
    }

    /// Get bone world transform by name
    pub fn get_bone_transform(&self, bone_name: &str) -> Option<Matrix3D> {
        // Find bone index
        for (index, bone) in self.animation.skeleton.iter().enumerate() {
            if bone.name == bone_name {
                if index < self.animation.bone_transforms.len() {
                    let local_transform = self.animation.bone_transforms[index];
                    return Some(self.pose.transform * local_transform);
                }
                break;
            }
        }
        None
    }

    /// Get bone local transform by name (without applying object transform).
    pub fn get_bone_local_transform(&self, bone_name: &str) -> Option<Matrix3D> {
        for (index, bone) in self.animation.skeleton.iter().enumerate() {
            if bone.name == bone_name {
                if index < self.animation.bone_transforms.len() {
                    return Some(self.animation.bone_transforms[index]);
                }
                break;
            }
        }
        None
    }

    /// Get pristine bone transforms from ordered draw-module results.
    pub fn get_pristine_bone_transforms(
        &self,
        bone_name_prefix: &str,
        start_index: usize,
        max_bones: usize,
    ) -> Vec<Matrix3D> {
        self.query_pristine_bones_for_active(None, bone_name_prefix, start_index, max_bones)
            .1
    }

    /// Get pristine bone positions (local space) from ordered draw-module results.
    pub fn get_pristine_bone_positions(
        &self,
        bone_name_prefix: &str,
        start_index: usize,
        max_bones: usize,
    ) -> Vec<Coord3D> {
        self.get_pristine_bone_positions_for_active(None, bone_name_prefix, start_index, max_bones)
    }

    pub(super) fn get_pristine_bone_positions_for_active(
        &self,
        active: Option<(&DrawModuleEntry, &dyn ObjectDrawInterface)>,
        bone_name_prefix: &str,
        start_index: usize,
        max_bones: usize,
    ) -> Vec<Coord3D> {
        self.query_pristine_bones_for_active(active, bone_name_prefix, start_index, max_bones)
            .0
    }

    /// C++ Drawable.cpp:747-770 appends both outputs in the original module
    /// order. Every module receives the same condition and start index; only
    /// its output cursor and remaining capacity change after a positive result.
    fn query_pristine_bones_for_active(
        &self,
        active: Option<(&DrawModuleEntry, &dyn ObjectDrawInterface)>,
        bone_name_prefix: &str,
        start_index: usize,
        max_bones: usize,
    ) -> (Vec<Coord3D>, Vec<Matrix3D>) {
        let condition = self.material.model_conditions;
        let mut positions = vec![Coord3D::origin(); max_bones];
        let mut transforms = vec![Matrix3D::IDENTITY; max_bones];
        let mut total = 0;
        for entry in &self.modules {
            let remaining = max_bones - total;
            if remaining == 0 {
                break;
            }
            let count = if let Some((_, interface)) =
                active.filter(|(current, _)| std::ptr::eq(entry.as_ref(), *current))
            {
                interface.get_pristine_bone_positions(
                    &condition,
                    bone_name_prefix,
                    start_index as i32,
                    &mut positions[total..],
                    &mut transforms[total..],
                    remaining,
                )
            } else {
                entry.with_module(|module| {
                    let mut count = 0;
                    with_object_draw_interface_mut(module, |draw_module| {
                        count = draw_module.get_pristine_bone_positions(
                            &condition,
                            bone_name_prefix,
                            start_index as i32,
                            &mut positions[total..],
                            &mut transforms[total..],
                            remaining,
                        );
                    });
                    count
                })
            };
            // A module may only return the prefix it filled in the supplied
            // slices. Keep the cursor bounded even if a module violates that contract.
            total += count.min(remaining);
        }
        positions.truncate(total);
        transforms.truncate(total);
        (positions, transforms)
    }

    // Private helper methods

    fn update_animation(
        &mut self,
        delta_time: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if let Some(anim_name) = &self.animation.current_animation.clone() {
            if let Some(clip) = self.animation.clips.get(anim_name).cloned() {
                self.animation.time += delta_time * self.animation.speed;

                // Handle looping
                if self.animation.time >= clip.duration {
                    if clip.loop_animation {
                        self.animation.time = self.animation.time % clip.duration;
                    } else {
                        self.animation.time = clip.duration;
                        // Animation finished - could trigger callback here
                    }
                }

                // Update bone transforms based on current animation time
                self.update_bone_transforms(&clip)?;
            }
        }

        // Update animation blends
        self.animation.blend_animations.retain_mut(|blend| {
            blend.current_fade += delta_time;
            blend.weight = 1.0 - (blend.current_fade / blend.fade_time);
            blend.weight > 0.0
        });

        Ok(())
    }

    fn update_bone_transforms(
        &mut self,
        clip: &AnimationClip,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if clip.keyframes.is_empty() {
            return Ok(());
        }

        if self.animation.time <= clip.keyframes[0].time {
            self.animation.bone_transforms = clip.keyframes[0].bone_transforms.clone();
            return Ok(());
        }

        for window in clip.keyframes.windows(2) {
            let previous = &window[0];
            let next = &window[1];
            if self.animation.time > next.time {
                continue;
            }

            let span = (next.time - previous.time).max(f32::EPSILON);
            let t = ((self.animation.time - previous.time) / span).clamp(0.0, 1.0);
            self.animation.bone_transforms =
                interpolate_bone_transforms(&previous.bone_transforms, &next.bone_transforms, t);
            return Ok(());
        }

        self.animation.bone_transforms = clip
            .keyframes
            .last()
            .map(|keyframe| keyframe.bone_transforms.clone())
            .unwrap_or_default();
        Ok(())
    }

    fn update_particle_systems(
        &mut self,
        _delta_time: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        for particle_system in &mut self.effects.particle_systems {
            if particle_system.is_active {
                // Update particle system parameters
                // Real implementation would update particle positions, spawn new particles, etc.
            }
        }
        Ok(())
    }

    fn update_visual_effects(
        &mut self,
        delta_time: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Update timed effects
        self.effects.timed_effects.retain_mut(|effect| {
            effect.elapsed_time += delta_time;
            effect.elapsed_time < effect.duration
        });

        Ok(())
    }

    fn update_damage_state(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // This would be called by the associated Object when health changes
        Ok(())
    }

    fn update_level_of_detail(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Calculate distance to camera and select appropriate LOD.
        // Until the camera system is exposed in GameLogic, use origin as a stable reference.
        let distance_to_camera = {
            let pos = self.pose.world_position;
            (pos.x * pos.x + pos.y * pos.y + pos.z * pos.z).sqrt()
        };

        self.visibility.current_lod = if distance_to_camera < self.visibility.lod_distances[0] {
            LevelOfDetail::High
        } else if distance_to_camera < self.visibility.lod_distances[1] {
            LevelOfDetail::Medium
        } else if distance_to_camera < self.visibility.lod_distances[2] {
            LevelOfDetail::Low
        } else {
            LevelOfDetail::Impostor
        };

        Ok(())
    }

    fn update_stealth_effects(
        &mut self,
        delta_time: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Update stealth visual effects like shimmering
        let stealth_blend = (1.0 - self.stealth.effective_stealth_opacity).clamp(0.0, 1.0);
        if stealth_blend > 0.0 && !self.visibility.hidden_by_stealth {
            // Add subtle animation to distortion
            self.stealth.distortion_amount += (delta_time * 2.0).p_sin() * 0.01;
        }

        Ok(())
    }

    fn update_environmental_effects(
        &mut self,
        _delta_time: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Update weather effects
        if self.weather.weather_affected {
            // This would query the weather system
            // self.wetness_factor = weather_system.get_rain_intensity();
            // self.snow_accumulation += weather_system.get_snow_rate() * delta_time;
        }

        Ok(())
    }

    fn update_attachments(
        &mut self,
        delta_time: Real,
        client_frame: u32,
        logic_frame: u32,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let attachment_keys: Vec<String> = self.effects.attachments.keys().cloned().collect();
        let mut expired_attachments = Vec::new();
        for key in attachment_keys {
            // Update attachment position based on bone transform
            let bone_name = if let Some(attachment) = self.effects.attachments.get(&key) {
                attachment.bone_name.clone()
            } else {
                continue;
            };

            if let Some(bone_transform) = self.get_bone_transform(&bone_name) {
                if let Some(attachment) = self.effects.attachments.get_mut(&key) {
                    let attachment_transform =
                        bone_transform * Matrix3D::from_translation(attachment.offset);

                    if let Ok(mut attached_drawable) = attachment.drawable.write() {
                        attached_drawable.set_transform(attachment_transform);
                        attached_drawable.update(
                            delta_time,
                            client_frame,
                            logic_frame,
                        )?;
                        let expiration = attached_drawable.expiration_date();
                        if expiration != 0 && logic_frame >= expiration {
                            expired_attachments
                                .push((key.clone(), attached_drawable.get_drawable_id()));
                        }
                    }
                }
            }
        }
        for (key, id) in expired_attachments {
            if let Some(client) = crate::helpers::TheGameClient::get() {
                client.destroy_drawable(id);
            }
            self.effects.attachments.remove(&key);
        }

        Ok(())
    }

    fn update_bounding_volumes(&mut self) {
        // Update bounding sphere center
        self.geometry.bounding_sphere.center = self.pose.world_position;

        // Update bounding box (simplified)
        let half_size = Coord3D::new(1.0, 1.0, 1.0); // Would be calculated from model
        self.geometry.bounding_box.min = self.pose.world_position - half_size;
        self.geometry.bounding_box.max = self.pose.world_position + half_size;
    }

    fn start_particle_system(&mut self, particle_name: &str) {
        for particle_system in &mut self.effects.particle_systems {
            if particle_system.name == particle_name {
                particle_system.is_active = true;
                break;
            }
        }
    }
}
