//! Receiving Drawable client-module phase and original subsequent visual update.
use super::*;
use crate::effects::particle_manager::ParticleSystemManager;
use glam::Vec3 as Coord3D;
use glam::Mat4 as Matrix3D;
use generals_presentation::draw::ClientParticleBoneRuntime;
use crate::drawable::update::AnimatedParticleSysBoneClientUpdateModule;

struct ReceivingBonePose<'a> {
    world: glam::Mat4,
    assets: Option<&'a ww3d_assets::AssetManager>,
}

impl ReceivingBonePose<'_> {
    fn bone_transform(&self, model: &str, index: i32) -> Option<Matrix3D> {
        // C++ reads this selected render object's stored bone index directly.
        // The admitted native source currently supplies static bind poses;
        // live animation remains under Main's existing playback owner.
        let local = crate::drawable::logic_visual_hooks::lookup_w3d_client_bone_index_in_assets(
            self.assets?,
            model,
            index,
        )?;
        Some(self.world * local)
    }
}

struct ReceivingParticleBones<'a, 'b> {
    particles: Option<&'a mut ParticleSystemManager>,
    pose: &'a ReceivingBonePose<'b>,
}

impl ClientParticleBoneRuntime for ReceivingParticleBones<'_, '_> {
    fn particle_system_exists(&mut self, id: u32) -> bool {
        self.particles
            .as_deref()
            .is_some_and(|manager| manager.find_particle_system(id).is_some())
    }

    fn bone_transform(&mut self, model: &str, index: i32, _name: &str) -> Option<Matrix3D> {
        self.pose.bone_transform(model, index)
    }

    fn set_particle_bone_transform(
        &mut self,
        id: u32,
        position: &Coord3D,
        z_rotation: f32,
        transform: &Matrix3D,
    ) {
        let Some(system) = self
            .particles
            .as_deref_mut()
            .and_then(|manager| manager.find_particle_system_mut(id))
        else {
            return;
        };
        apply_cpp_particle_bone_transform(system, position, z_rotation, transform);
    }
}

pub(super) fn update_draw_particle_bones(
    model: &gamelogic::object::draw::W3DModelDraw,
    world: glam::Mat4,
    assets: Option<&ww3d_assets::AssetManager>,
    particles: &mut ParticleSystemManager,
) {
    let pose = ReceivingBonePose { world, assets };
    model.update_particle_bones_with_receiver(&mut ReceivingParticleBones {
        particles: Some(particles),
        pose: &pose,
    });
}

pub(super) fn apply_cpp_particle_bone_transform(
    system: &mut crate::effects::particle_system::ParticleSystem,
    position: &Coord3D,
    z_rotation: f32,
    transform: &Matrix3D,
) {
    // W3DModelDraw.cpp:2687–2693, including the original setter order.
    system.set_position(glam::Vec3::new(position.x, position.y, position.z));
    system.rotate_local_transform_z(z_rotation);
    system.set_local_transform(glam::Mat3::from_mat4(*transform));
    system.set_skip_parent_xfrm(true);
}

impl BasicDrawable {
    /// C++ Drawable::getTransformMatrix returns the underlying Thing/Object
    /// transform, separate from instance scale and render-only recoil.
    pub(crate) fn native_particle_parent_transform(&self) -> glam::Mat4 {
        Matrix4::translation(self.pose.position)
            .mul(&self.pose.base_transform)
            .to_glam()
    }

    /// Installed native ClientUpdate phase, before fade/decal/tint. The manager
    /// is borrowed by the driving Client; callbacks never rediscover its owner.
    pub(crate) fn update_native_client_modules(
        &mut self,
        mut particles: Option<&mut ParticleSystemManager>,
        host_projection: bool,
        assets: Option<&ww3d_assets::AssetManager>,
        breeze: Option<&crate::terrain::BreezeInfo>,
    ) -> Result<(), String> {
        if let Some(manager) = particles.as_deref_mut() {
            self.synchronize_native_particle_visibility(manager);
        } else if self.native_state_particle_count() != 0 {
            return Err(
                "receiving particle manager is absent for installed native emitters".into(),
            );
        }
        let mut world = self.get_transform().to_glam();
        if host_projection {
            // Main direct visuals are Y-up; authored particles/bones are C++ Z-up.
            let swizzle =
                glam::Mat4::from_cols(glam::Vec4::X, glam::Vec4::Z, glam::Vec4::Y, glam::Vec4::W);
            world = swizzle * world * swizzle;
        }
        let pose = ReceivingBonePose { world, assets };
        for index in 0..self.model.draw_modules.len() {
            let is_visible = self.is_visible();
            let mut sway_xfrm = self.get_instance_transform().to_glam();
            let installed = &mut self.model.draw_modules[index];
            if installed.drawable_module_type_index() != 1 {
                continue;
            }
            if let Some(sway) = installed.logic_module_mut().and_then(|module| {
                module
                    .as_any_mut()
                    .downcast_mut::<crate::drawable::update::SwayClientUpdateModule>()
            }) {
                let updated = breeze.is_some_and(|breeze| {
                    sway.client_update_for_drawable(is_visible, false, breeze, &mut sway_xfrm)
                });
                if updated {
                    self.set_instance_transform(crate::drawable::Matrix4::from_glam(sway_xfrm));
                }
                continue;
            }
            let Some(animated) = installed.logic_module_mut().and_then(|module| {
                module.as_any_mut().downcast_mut::<AnimatedParticleSysBoneClientUpdateModule>()
            }) else {
                continue;
            };
            // Life belongs to this admitted module. It is deliberately absent
            // from native Xfer, matching the original version-only payload.
            animated.client_update_with(|| {});
            for draw_index in 0..self.model.draw_modules.len() {
                if self.model.draw_modules[draw_index].drawable_module_type_index() != 0 {
                    continue;
                }
                let Some(module) = self.model.draw_modules[draw_index].logic_module_mut() else {
                    continue;
                };
                let mut runtime = ReceivingParticleBones {
                    particles: particles.as_deref_mut(),
                    pose: &pose,
                };
                if gamelogic::object::drawable::update_client_particle_bones(module, &mut runtime) {
                    break;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn update_after_client_modules(&mut self, logic_frame: u32) {
        let _ = self.update_after_client_modules_inner(logic_frame, None);
    }

    pub(crate) fn update_after_client_modules_with_ambient(
        &mut self,
        logic_frame: u32,
        ambient: &mut crate::drawable::drawable::NativeAmbientUpdate<'_>,
        audio_device: Option<
            &std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>,
        >,
        instance: &game_engine::common::audio::AudioInstance,
    ) -> Result<(), String> {
        self.update_after_client_modules_inner(logic_frame, Some((ambient, audio_device, instance)))
    }

    fn update_after_client_modules_inner(
        &mut self,
        logic_frame: u32,
        ambient: Option<(
            &mut crate::drawable::drawable::NativeAmbientUpdate<'_>,
            Option<&std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>>,
            &game_engine::common::audio::AudioInstance,
        )>,
    ) -> Result<(), String> {
        self.logic_frame = logic_frame;
        self.update_fade();

        if self.decal.kind != TerrainDecalType::None {
            // C++ updateDrawable requests Draw modules only in the decal branch.
            self.flush_dirty_model_condition();
            if let Some(index) = self.first_terrain_decal_draw_index() {
                if self.decal.opacity_fade_rate != 0.0 {
                    self.model.draw_modules[index].set_terrain_decal_opacity(self.decal.opacity);
                    if let Some(handle) = &self.decal.handle {
                        handle.set_opacity((self.decal.opacity.clamp(0.0, 1.0) * 255.0) as i32);
                    }
                    self.decal.opacity += self.decal.opacity_fade_rate;
                    if self.decal.opacity_fade_rate < 0.0 && self.decal.opacity <= 0.0 {
                        self.decal.opacity_fade_rate = 0.0;
                        self.decal.opacity = 0.0;
                        self.set_terrain_decal(TerrainDecalType::None);
                    } else if self.decal.opacity_fade_rate > 0.0 && self.decal.opacity >= 1.0 {
                        self.decal.opacity = 1.0;
                        self.decal.opacity_fade_rate = 0.0;
                        self.model.draw_modules[index].set_terrain_decal_opacity(self.decal.opacity);
                    }
                }
            }
            if let Some(handle) = &self.decal.handle {
                handle.set_position(self.pose.position.x, self.pose.position.y, self.pose.position.z);
            }
        } else {
            self.decal.opacity = 0.0;
        }

        // C++ Drawable.cpp:1209-1213 — `m_expirationDate != 0 && now >= m_expirationDate`
        // uses Logic time and returns before flash and tint. The caller owns
        // retirement; the receiving Client clock below still drives flashing.
        if self.is_expired(logic_frame) {
            return Ok(());
        }

        if self.tint.flash_count > 0 && self.current_frame.is_multiple_of(DRAWABLE_FRAMES_PER_FLASH) {
            self.color_flash_envelope(Some(self.tint.flash_color), DEF_DECAY_FRAMES, 0, 0);
            self.tint.flash_count = self.tint.flash_count.saturating_sub(1);
        }

        self.update_tint_status();

        // C++ `updateDrawable` ticks both envelopes every frame so EMP/status
        // tints and selection flash actually fade instead of sticking.
        if let Some(envelope) = self.tint.envelope.as_mut() {
            envelope.update();
        }
        if let Some(envelope) = self.tint.selection_flash_envelope.as_mut() {
            envelope.update();
        }

        if let Some(icon_info) = self.icon_info.as_mut() {
            icon_info.update(logic_frame);
        }

        if let Some((ambient, audio_device, instance)) = ambient {
            ambient.update_after_client_modules(self, audio_device, instance)?;
        } else {
            self.apply_pending_time_of_day();
            self.restart_ambient_if_dropped();
        }
        Ok(())
    }
}
