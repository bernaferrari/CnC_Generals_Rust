use generals_game_domain::math::PortableMath as _;
use super::draw_module::*;
use super::w3d_model_draw::*;
use crate::common::*;
use crate::helpers::{
    BoneOverrideState, DrawWheelInfo, TheAudio, TheGameLogic,
    TheParticleSystemManager,
};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType, TimeOfDay};
use std::any::Any;

/// C++ `W3DTruckDraw.cpp:380-614` emitter/audio inputs (hoisted to
/// `generals_presentation::client_dto`).
pub(crate) use generals_presentation::client_dto::TruckDrawLivePhysics;

pub(crate) use game_engine::common::thing::draw_module_data::W3DTruckDrawModuleData;

fn truck_data(data: &dyn ModuleData) -> Option<&W3DTruckDrawModuleData> {
    let any = data as &dyn Any;
    any.downcast_ref::<W3DTruckDrawModuleData>()
        .or_else(|| Some(&any.downcast_ref::<super::W3DTankTruckDrawModuleData>()?.base))
        .or_else(|| Some(&any.downcast_ref::<super::W3DOverlordTruckDrawModuleData>()?.base))
        .or_else(|| Some(&any.downcast_ref::<super::W3DPoliceCarDrawModuleData>()?.base))
}

pub struct W3DTruckDraw {
    data: ModuleDataHandle,
    base: W3DModelDraw,
    dust_effect: Option<u32>,
    dirt_effect: Option<u32>,
    powerslide_effect: Option<u32>,
    effects_initialized: bool,
    was_airborne: bool,
    is_powersliding: bool,
    front_wheel_rotation: Real,
    rear_wheel_rotation: Real,
    mid_front_wheel_rotation: Real,
    mid_rear_wheel_rotation: Real,
    cur_cab_rotation: Real,
    cur_trailer_rotation: Real,
    landing_sound: Option<game_engine::common::audio::AudioEventRts>,
    powerslide_sound: Option<game_engine::common::audio::AudioEventRts>,
    powerslide_handle: u32,
    last_live_speed: Real,
}

impl W3DTruckDraw {

    pub fn new(data: W3DTruckDrawModuleData) -> Self {
        Self::new_with_module_data(ModuleDataHandle::new(data))
    }
    pub fn new_with_module_data(data: ModuleDataHandle) -> Self {
        Self {
            base: W3DModelDraw::new_with_module_data(data.clone()),
            data,
            dust_effect: None,
            dirt_effect: None,
            powerslide_effect: None,
            effects_initialized: false,
            was_airborne: false,
            is_powersliding: false,
            front_wheel_rotation: 0.0,
            rear_wheel_rotation: 0.0,
            mid_front_wheel_rotation: 0.0,
            mid_rear_wheel_rotation: 0.0,
            cur_cab_rotation: 0.0,
            cur_trailer_rotation: 0.0,
            landing_sound: None,
            powerslide_sound: None,
            powerslide_handle: 0,
            last_live_speed: 0.0,
        }
    }
    pub(crate) fn fx_bone_name_for_shot(
        &self,
        weapon_slot: usize,
        barrel_index: i32,
    ) -> Option<String> {
        self.base.fx_bone_name_for_shot(weapon_slot, barrel_index)
    }
    pub fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.base.bind_owner_id(owner_id);
    }

    pub(crate) fn owner_id(&self) -> Option<ObjectID> {
        self.base.owner_id()
    }

    pub(crate) fn peek_hlod_live_child_states_for_owner(
        &self,
        object_id: ObjectID,
    ) -> Option<Vec<HlodLiveChildState>> {
        self.base.peek_hlod_live_child_states_for_owner(object_id)
    }

    /// C++ `TheAudio` of the engine that owns this drawable's Object.
    fn owner_audio(&self) -> Option<TheAudio> {
        let owner_id = self.base.owner_id()?;
        None
    }

    pub(crate) fn has_render_model(&self) -> bool {
        self.base.has_render_model()
    }
    pub(crate) fn anim_frame_count(&self) -> i32 {
        self.base.anim_frame_count()
    }
    pub(crate) fn has_bound_animation(&self) -> bool {
        self.base.has_bound_animation()
    }

    /// Exact receiving template observation; absent authored sounds remain absent.
    pub(crate) fn on_created_with_receiving_sounds(
        &mut self,
        landing: Option<&str>,
        powerslide: Option<&str>,
    ) {
        self.base.on_object_created();
        self.landing_sound = landing.map(game_engine::common::audio::AudioEventRts::with_event_name);
        self.powerslide_sound = powerslide.map(game_engine::common::audio::AudioEventRts::with_event_name);
    }

    /// Bind `TruckLandingSound` / `TruckPowerslideSound` from leftover ThingFactory.
    pub fn bind_sounds_from_template(&mut self, template_name: &str) {
        if template_name.is_empty() {
            return;
        }
        if self.landing_sound.is_some() && self.powerslide_sound.is_some() {
            return;
        }
        let Ok(guard) = game_engine::common::thing::get_thing_factory() else {
            return;
        };
        let Some(factory) = guard.as_ref() else {
            return;
        };
        let Some(template) = factory.find_effective_template(template_name) else {
            return;
        };
        if self.landing_sound.is_none()
            && let Some(sound) = template.get_per_unit_sound(&String::from("TruckLandingSound")) {
                let name = sound.get_event_name();
                if !name.is_empty() {
                    self.landing_sound = Some(game_engine::common::audio::AudioEventRts::with_event_name(name));
                }
            }
        if self.powerslide_sound.is_none()
            && let Some(sound) = template.get_per_unit_sound(&String::from("TruckPowerslideSound"))
            {
                let name = sound.get_event_name();
                if !name.is_empty() {
                    self.powerslide_sound = Some(game_engine::common::audio::AudioEventRts::with_event_name(name));
                }
            }
    }

    pub(crate) fn fully_obscured_by_shroud(&self) -> bool {
        self.base.fully_obscured_by_shroud()
    }

    pub(crate) fn set_animation_loop_duration(&mut self, num_frames: u32) {
        self.base.set_animation_loop_duration(num_frames);
    }

    pub(crate) fn set_animation_completion_time(&mut self, num_frames: u32) {
        self.base.set_animation_completion_time(num_frames);
    }

    pub(crate) fn set_animation_frame(&mut self, frame: i32) {
        self.base.set_animation_frame(frame);
    }

    pub(crate) fn show_sub_object(&mut self, name: &str, show: bool) {
        self.base.show_sub_object(name, show);
    }

    pub(crate) fn update_sub_objects(&mut self) {
        self.base.update_sub_objects();
    }

    fn create_emitters(&mut self) {
        if self.base.is_hidden() || self.base.fully_obscured_by_shroud() {
            return;
        }
        let Some(ps) = TheParticleSystemManager::get() else {
            return;
        };
        let owner = self.base.owner_id();
        let guard = self.data.read();
        let Some(data) = truck_data(&*guard) else {return};
        for (slot, name) in [
            (&mut self.dust_effect, &data.dust_effect_name),
            (&mut self.dirt_effect, &data.dirt_effect_name),
            (
                &mut self.powerslide_effect,
                &data.powerslide_effect_name,
            ),
        ] {
            if slot.is_none() && !name.is_empty()
                && let Some(id) = ps.create_particle_system(Some(name.as_str())) {
                    if let Some(owner_id) = owner {
                        // C++ `ParticleSystem::attachToObject`.
                        ps.attach_particle_system_to_object(id, owner_id);
                    }
                    ps.set_particle_system_saveable(id, false);
                    ps.stop_particle_system(id);
                    *slot = Some(id);
                }
        }
    }
    fn toss_emitters(&mut self) {
        if self.dust_effect.is_none()
            && self.dirt_effect.is_none()
            && self.powerslide_effect.is_none()
        {
            return;
        }
        let ids = [
            self.dust_effect.take(),
            self.dirt_effect.take(),
            self.powerslide_effect.take(),
        ];
        if let Some(manager) = TheParticleSystemManager::get() {
            for id in ids.into_iter().flatten() {
                manager.destroy_particle_system(id);
            }
        }
    }
    fn enable_emitters(&mut self, enable: bool) {
        let effective_enable =
            enable && !self.base.is_hidden() && !self.base.fully_obscured_by_shroud();
        // C++ always calls createEmitters (hidden-first-time tunnel case).
        self.create_emitters();
        self.effects_initialized = true;
        if let Some(ps) = TheParticleSystemManager::get() {
            for id in [self.dust_effect, self.dirt_effect].into_iter().flatten() {
                if effective_enable {
                    ps.start_particle_system(id)
                } else {
                    ps.stop_particle_system(id)
                }
            }
            if !effective_enable
                && let Some(id) = self.powerslide_effect {
                    ps.stop_particle_system(id);
                }
        }
    }

    /// Live host pose. Dust/dirt/powerslide ids and speed stay on this module.
    pub fn tick_live_host(
        &mut self,
        template_name: &str,
        mut physics: TruckDrawLivePhysics,
        hidden: bool,
    ) {
        if hidden {
            self.enable_emitters(false);
            return;
        }
        self.bind_sounds_from_template(template_name);
        let delta = physics.speed - self.last_live_speed;
        if physics.speed > 0.0001 {
            physics.accel_x = physics.vel_x / physics.speed * delta;
            physics.accel_y = physics.vel_y / physics.speed * delta;
        } else {
            physics.accel_x = delta;
            physics.accel_y = 0.0;
        }
        self.tick_live_host_with_receiving_sounds(physics, hidden);
    }

    /// Native caller already supplied this receiving template's sounds at creation.
    pub fn tick_live_host_with_receiving_sounds(
        &mut self,
        physics: TruckDrawLivePhysics,
        hidden: bool,
    ) {
        if hidden {
            self.enable_emitters(false);
            return;
        }
        self.tick_live(physics);
    }
    /// C++ `W3DTruckDraw::doDrawModule` dust/dirt/powerslide + landing/slide audio.
    pub(crate) fn tick_live(&mut self, physics: TruckDrawLivePhysics) {
        if self.base.is_hidden() || self.base.fully_obscured_by_shroud() {
            self.enable_emitters(false);
            self.is_powersliding = false;
            return;
        }
        const ACCEL_THRESHOLD: Real = 0.01;
        const SIZE_CAP: Real = 2.0;
        let frames_airborne = physics.frames_airborne;

        let was_powersliding = self.is_powersliding;
        self.is_powersliding = false;
        if physics.is_motive && !physics.airborne {
            self.enable_emitters(true);
            let accel_len =
                (physics.accel_x * physics.accel_x + physics.accel_y * physics.accel_y).sqrt();
            let mut accelerating = accel_len > ACCEL_THRESHOLD;
            if accelerating {
                let dot = physics.accel_x * physics.vel_x + physics.accel_y * physics.vel_y;
                if dot < 0.0 {
                    accelerating = false;
                }
            }
            let speed = physics.speed;
            if let Some(ps) = TheParticleSystemManager::get() {
                if let Some(id) = self.dust_effect {
                    let size = speed.min(SIZE_CAP);
                    ps.set_particle_system_size_multiplier(id, size);
                    ps.set_particle_system_burst_count_multiplier(id, size);
                }
                if self.dirt_effect.is_some() {
                    if frames_airborne > 3 {
                        if let Some(id) = self.dust_effect {
                            let factor = (1.0 + frames_airborne as Real / 16.0).min(2.0);
                            ps.set_particle_system_size_multiplier(id, factor * SIZE_CAP);
                            ps.set_particle_system_burst_count_multiplier(id, factor * SIZE_CAP);
                            ps.trigger_particle_system(id);
                        }
                        if let (Some(audio), Some(mut sound)) =
                            (self.owner_audio(), self.landing_sound.clone())
                        {
                            if let Some(owner_id) = self.base.owner_id() {
                                sound.set_object_id(owner_id);
                            }
                            audio.add_audio_event(&sound);
                        }
                    } else if (!accelerating || speed > 2.0)
                        && let Some(id) = self.dirt_effect {
                            ps.stop_particle_system(id);
                        }
                }
                if let Some(id) = self.powerslide_effect {
                    if physics.turning.abs() <= 0.0001 {
                        ps.stop_particle_system(id);
                    } else {
                        self.is_powersliding = true;
                        ps.start_particle_system(id);
                    }
                }
                if let Some(id) = self.dirt_effect
                    && (!accelerating || speed > 2.0) {
                        ps.stop_particle_system(id);
                    }
            }
            // C++ dirt stop is already applied above.
        } else {
            self.enable_emitters(false);
        }

        if let Some(audio) = self.owner_audio() {
            if !was_powersliding && self.is_powersliding {
                if let Some(mut sound) = self.powerslide_sound.clone() {
                    if let Some(owner_id) = self.base.owner_id() {
                        sound.set_object_id(owner_id);
                    }
                    self.powerslide_handle = audio.add_audio_event(&sound);
                }
            } else if was_powersliding && !self.is_powersliding && self.powerslide_handle != 0 {
                audio.remove_audio_event(self.powerslide_handle);
                self.powerslide_handle = 0;
            }
        }
        self.was_airborne = physics.airborne;
        self.last_live_speed = physics.speed;
    }
    fn append_bone_overrides(&mut self, _speed: Real, turning: Real, _backwards: bool) {
        let Some(owner_id) = self.base.owner_id() else {
            return;
        };
        return;
    }
}

impl Drop for W3DTruckDraw {
    fn drop(&mut self) {
        self.toss_emitters();
    }
}

impl Module for W3DTruckDraw {
    fn validate_initialization(&self) -> Result<(), String> {
        truck_data(&*self.data.read())
            .map(|_| ())
            .ok_or_else(|| "incompatible W3DTruckDraw definition".into())
    }

    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_object_created(&mut self) {
        self.base.on_object_created();
    }
    fn on_drawable_bound_to_object(&mut self) {
        self.base.on_drawable_bound_to_object();
        self.create_emitters();
    }
    fn preload_assets(&mut self, time_of_day: TimeOfDay) {
        self.base.preload_assets(time_of_day);
    }
    fn on_delete(&mut self) {
        self.toss_emitters();
        self.base.on_delete();
    }
    fn get_module_name_key(&self) -> NameKeyType {
        NameKeyGenerator::name_to_key("W3DTruckDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DTruckDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}

impl DrawModule for W3DTruckDraw {
    fn bind_owner_id(&mut self, owner_id: ObjectID) {
        W3DTruckDraw::bind_owner_id(self, owner_id);
    }

    fn on_created_with_receiving_sounds(
        &mut self,
        landing: Option<&str>,
        powerslide: Option<&str>,
    ) {
        W3DTruckDraw::on_created_with_receiving_sounds(self, landing, powerslide);
    }

    fn native_state_particle_count(&self) -> usize {
        self.base.native_state_particle_count()
            + [self.dust_effect, self.dirt_effect, self.powerslide_effect]
                .into_iter()
                .flatten()
                .count()
    }

    fn retire_native_state_particles(&mut self, receiver: &mut dyn ClientParticleStateRuntime) {
        // Derived vehicle emitters retire before W3DModelDraw's state emitters.
        // Clear the actual slots before callbacks so Drop cannot rediscover a manager.
        let ids = [
            self.dust_effect.take(),
            self.dirt_effect.take(),
            self.powerslide_effect.take(),
        ];
        for id in ids.into_iter().flatten() {
            receiver.destroy_particle_system(id);
        }
        self.base.retire_native_state_particles(receiver);
    }

    fn on_drawable_bound_to_object_with_context(
        &mut self,
        binding: &DrawModuleBindingContext,
        drawable: &ModelDrawContext,
    ) -> bool {
        let handled = self
            .base
            .on_drawable_bound_to_object_with_context(binding, drawable);
        self.create_emitters();
        handled
    }


    fn set_shadows_enabled(&mut self, enable: bool) {
        self.base.set_shadows_enabled(enable);
    }
    fn release_shadows(&mut self) {
        self.base.release_shadows();
    }
    fn allocate_shadows(&mut self) {
        self.base.allocate_shadows();
    }
    fn set_fully_obscured_by_shroud(&mut self, fully_obscured: bool) {
        let changed = self.base.fully_obscured_by_shroud() != fully_obscured;
        self.base.set_fully_obscured_by_shroud(fully_obscured);
        if changed {
            if fully_obscured {
                self.toss_emitters();
            } else {
                self.create_emitters();
            }
        }
    }
    fn set_hidden(&mut self, hidden: bool) {
        DrawModule::set_hidden(&mut self.base, hidden);
        if hidden {
            self.enable_emitters(false);
        }
    }
    fn is_visible(&self) -> bool {
        self.base.is_visible()
    }
    fn react_to_transform_change(
        &mut self,
        old_mtx: &Matrix3D,
        old_pos: &Coord3D,
        old_angle: Real,
    ) {
        self.base
            .react_to_transform_change(old_mtx, old_pos, old_angle);
    }
    fn react_to_geometry_change(&mut self) {
        // C++ W3DTruckDraw overrides this as a no-op.
    }
    fn get_object_draw_interface(&self) -> Option<&dyn ObjectDrawInterface> {
        Some(&self.base)
    }
    fn get_object_draw_interface_mut(&mut self) -> Option<&mut dyn ObjectDrawInterface> {
        Some(&mut self.base)
    }
}

super::drawable_archive::delegate_model_continuation!(W3DTruckDraw);

