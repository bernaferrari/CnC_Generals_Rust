use super::draw_module::*;
use super::w3d_truck_draw::*;
use crate::common::*;
use crate::helpers::{MeshUvOverrideState, TheGameClient, TheGameLogic, TheParticleSystemManager};
use game_engine::common::ini::{INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::{Snapshotable, Xfer, XferVersion};
use game_engine::common::thing::module::{Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType, TimeOfDay};
use std::any::Any;

#[derive(Debug, Clone)]
pub struct W3DTankTruckDrawModuleData {
    pub base: W3DTruckDrawModuleData,
    pub tread_debris_name_left: AsciiString,
    pub tread_debris_name_right: AsciiString,
    pub tread_animation_rate: Real,
    pub tread_pivot_speed_fraction: Real,
    pub tread_drive_speed_fraction: Real,
}

impl W3DTankTruckDrawModuleData {
    pub fn new() -> Self {
        Self {
            base: W3DTruckDrawModuleData::new(),
            tread_debris_name_left: AsciiString::from("TrackDebrisDirtLeft"),
            tread_debris_name_right: AsciiString::from("TrackDebrisDirtRight"),
            tread_animation_rate: 0.0,
            tread_pivot_speed_fraction: 0.6,
            tread_drive_speed_fraction: 0.3,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        loop {
            ini.read_line()?;
            if ini.is_eof() {
                return Err(INIError::EndOfFile);
            }
            let tokens = ini
                .get_line_tokens()
                .into_iter()
                .map(|t| t.to_string())
                .collect::<Vec<_>>();
            let Some(key) = tokens.first().cloned() else {
                continue;
            };
            if key.eq_ignore_ascii_case("End") {
                break;
            }
            let values = tokens
                .iter()
                .map(String::as_str)
                .skip(1)
                .filter(|t| *t != "=")
                .collect::<Vec<_>>();
            let handled = match key.to_ascii_uppercase().as_str() {
                "DUST" => {
                    self.base.dust_effect_name = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "DIRTSPRAY" => {
                    self.base.dirt_effect_name = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "POWERSLIDESPRAY" => {
                    self.base.powerslide_effect_name = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "LEFTFRONTTIREBONE" => {
                    self.base.front_left_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "RIGHTFRONTTIREBONE" => {
                    self.base.front_right_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "LEFTREARTIREBONE" => {
                    self.base.rear_left_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "RIGHTREARTIREBONE" => {
                    self.base.rear_right_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "MIDLEFTFRONTTIREBONE" => {
                    self.base.mid_front_left_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "MIDRIGHTFRONTTIREBONE" => {
                    self.base.mid_front_right_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "MIDLEFTREARTIREBONE" => {
                    self.base.mid_rear_left_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "MIDRIGHTREARTIREBONE" => {
                    self.base.mid_rear_right_tire_bone_name = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "TIREROTATIONMULTIPLIER" => {
                    self.base.rotation_speed_multiplier =
                        INI::parse_real(required_value(&values)?)?;
                    true
                }
                "POWERSLIDEROTATIONADDITION" => {
                    self.base.powerslide_rotation_addition =
                        INI::parse_real(required_value(&values)?)?;
                    true
                }
                "TREADDEBRISLEFT" => {
                    self.tread_debris_name_left = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "TREADDEBRISRIGHT" => {
                    self.tread_debris_name_right = AsciiString::from(
                        INI::parse_ascii_string(required_value(&values)?)?.as_str(),
                    );
                    true
                }
                "TREADANIMATIONRATE" => {
                    self.tread_animation_rate = INI::parse_velocity_real(required_value(&values)?)?;
                    true
                }
                "TREADPIVOTSPEEDFRACTION" => {
                    self.tread_pivot_speed_fraction = INI::parse_real(required_value(&values)?)?;
                    true
                }
                "TREADDRIVESPEEDFRACTION" => {
                    self.tread_drive_speed_fraction = INI::parse_real(required_value(&values)?)?;
                    true
                }
                _ => false,
            };
            if !handled && !self.base.base.parse_ini_field(ini, key.as_str(), &values)? {
                return Err(INIError::UnknownToken);
            }
        }
        Ok(())
    }
}

fn required_value<'a>(tokens: &'a [&str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|t| !t.is_empty())
        .ok_or(INIError::InvalidData)
}

impl Default for W3DTankTruckDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DTankTruckDrawModuleData {
    fn get_minimum_required_game_lod(
        &self,
    ) -> game_engine::common::thing::module::StaticGameLodLevel {
        self.base.get_minimum_required_game_lod()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl DrawModuleData for W3DTankTruckDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Snapshotable for W3DTankTruckDrawModuleData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.xfer(xfer)
    }
    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

pub struct W3DTankTruckDraw {
    data: ModuleDataHandle,
    base: W3DTruckDraw,
    tread_uv_offsets: Vec<Real>,
    tread_mesh_names: Vec<String>,
    last_direction: Coord3D,
    tread_debris_left: Option<u32>,
    tread_debris_right: Option<u32>,
    tread_debris_active: bool,
    current_velocity: Real,
    max_velocity: Real,
}

impl W3DTankTruckDraw {
    pub fn new(data: W3DTankTruckDrawModuleData) -> Self {
        Self::new_with_module_data(ModuleDataHandle::new(data))
    }
    pub fn new_with_module_data(data: ModuleDataHandle) -> Self {
        Self {
            base: W3DTruckDraw::new_with_module_data(data.clone()),
            data,
            tread_uv_offsets: Vec::new(),
            tread_mesh_names: Vec::new(),
            last_direction: Coord3D::new(1.0, 0.0, 0.0),
            tread_debris_left: None,
            tread_debris_right: None,
            tread_debris_active: false,
            current_velocity: 0.0,
            max_velocity: 1.0,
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

    pub fn owner_id(&self) -> Option<ObjectID> {
        self.base.owner_id()
    }

    pub fn on_created_with_receiving_sounds(
        &mut self,
        landing: Option<&str>,
        powerslide: Option<&str>,
    ) {
        self.base
            .on_created_with_receiving_sounds(landing, powerslide);
    }

    pub fn tick_live_host_dust_with_receiving_sounds(
        &mut self,
        physics: TruckDrawLivePhysics,
        hidden: bool,
    ) {
        self.base
            .tick_live_host_with_receiving_sounds(physics, hidden);
    }

    pub fn tick_live_host_dust(
        &mut self,
        template_name: &str,
        physics: TruckDrawLivePhysics,
        hidden: bool,
    ) {
        self.base.tick_live_host(template_name, physics, hidden);
    }

    pub fn set_animation_loop_duration(&mut self, num_frames: u32) {
        self.base.set_animation_loop_duration(num_frames);
    }

    pub fn set_animation_completion_time(&mut self, num_frames: u32) {
        self.base.set_animation_completion_time(num_frames);
    }

    pub fn set_animation_frame(&mut self, frame: i32) {
        self.base.set_animation_frame(frame);
    }

    pub fn show_sub_object(&mut self, name: &str, show: bool) {
        self.base.show_sub_object(name, show);
    }

    pub fn update_sub_objects(&mut self) {
        self.base.update_sub_objects();
    }

    fn update_tread_objects(&mut self) {
        let guard = self.data.read();
        let data = (&*guard as &dyn Any).downcast_ref::<W3DTankTruckDrawModuleData>().expect("expected tank truck draw data");
        if data.tread_animation_rate == 0.0 {
            self.tread_uv_offsets.clear();
            self.tread_mesh_names.clear();
            return;
        }
        let Some(owner_id) = self.base.owner_id() else {
            self.tread_uv_offsets.clear();
            self.tread_mesh_names.clear();
            return;
        };
        let Some(children) = self.base.peek_hlod_live_child_states_for_owner(owner_id) else {
            return;
        };
        if children.is_empty() {
            return;
        }
        let any_linear_offset = children.iter().any(|child| child.uv_animations_disabled);
        let previous_names = std::mem::take(&mut self.tread_mesh_names);
        let previous_uvs = std::mem::take(&mut self.tread_uv_offsets);
        for child in children {
            if self.tread_uv_offsets.len() >= 4 {
                break;
            }
            let Some((_, leaf)) = child.name.rsplit_once('.') else {
                continue;
            };
            if leaf.len() < 6 || !leaf[..6].eq_ignore_ascii_case("TREADS") {
                continue;
            }
            if any_linear_offset && !child.uv_animations_disabled {
                continue;
            }
            let uv = previous_names
                .iter()
                .position(|name| name.eq_ignore_ascii_case(leaf))
                .and_then(|index| previous_uvs.get(index).copied())
                .unwrap_or(0.0);
            self.tread_mesh_names.push(leaf.to_string());
            self.tread_uv_offsets.push(uv);
        }
    }

    fn update_tread_animation(
        &mut self,
        velocity: Real,
        max_velocity: Real,
        is_motive: bool,
        direction: &Coord3D,
    ) {
        let guard = self.data.read();
        let data = (&*guard as &dyn Any).downcast_ref::<W3DTankTruckDrawModuleData>().expect("expected tank truck draw data");
        if data.tread_animation_rate == 0.0 {
            self.last_direction = *direction;
            return;
        }

        let speed_fraction = if max_velocity > 0.0 {
            velocity / max_velocity
        } else {
            0.0
        };

        if self.tread_uv_offsets.is_empty() {
            self.last_direction = *direction;
            return;
        }

        // C++ W3DTankTruckDraw deliberately disables pivot differential scrolling:
        // wheel+tread vehicles only scroll treads while driving above the threshold.
        if is_motive && speed_fraction >= data.tread_drive_speed_fraction {
            let tread_scroll_speed = data.tread_animation_rate;
            for uv_offset in &mut self.tread_uv_offsets {
                let offset = *uv_offset - tread_scroll_speed;
                *uv_offset = wrap_uv_offset(offset);
            }
        }

        self.last_direction = *direction;
    }

    fn publish_tread_uv_overrides(&self) {
        let Some(owner_id) = self.base.owner_id() else {
            return;
        };
        let Some(client) = TheGameClient::get() else {
            return;
        };
        let overrides: Vec<MeshUvOverrideState> = self
            .tread_mesh_names
            .iter()
            .zip(self.tread_uv_offsets.iter())
            .map(|(name, uv)| MeshUvOverrideState {
                mesh_name_prefix: name.clone(),
                u_offset: *uv,
                v_offset: 0.0,
            })
            .collect();
        if overrides.is_empty() {
            return;
        }
        let _ = client.with_active_object_model_draw(owner_id, |state| {
            state.mesh_uv_overrides = overrides;
        });
    }

    fn create_tread_emitters(&mut self) {
        // C++ tank-truck tread debris is compiled out unless SHOW_TANK_DEBRIS is enabled.
    }

    fn toss_tread_emitters(&mut self) {
        if let Some(ps_manager) = TheParticleSystemManager::get() {
            for id in [self.tread_debris_left, self.tread_debris_right]
                .into_iter()
                .flatten()
            {
                ps_manager.destroy_particle_system(id);
            }
        }
        self.tread_debris_left = None;
        self.tread_debris_right = None;
        self.tread_debris_active = false;
    }

    fn start_move_debris(&mut self) {
        // SHOW_TANK_DEBRIS is disabled in the shipped C++ source.
    }

    fn stop_move_debris(&mut self) {
        self.tread_debris_active = false;
    }

    fn update_tread_debris(&mut self) {
        // SHOW_TANK_DEBRIS is disabled in the shipped C++ source.
    }
}

impl Module for W3DTankTruckDraw {
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_object_created(&mut self) {
        self.base.on_object_created();
    }
    fn on_drawable_bound_to_object(&mut self) {
        self.base.on_drawable_bound_to_object();
        self.create_tread_emitters();
        self.update_tread_objects();
    }
    fn preload_assets(&mut self, time_of_day: TimeOfDay) {
        self.base.preload_assets(time_of_day);
    }
    fn on_delete(&mut self) {
        self.toss_tread_emitters();
        self.base.on_delete();
    }
    fn get_module_name_key(&self) -> NameKeyType {
        NameKeyGenerator::name_to_key("W3DTankTruckDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DTankTruckDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}

impl DrawModule for W3DTankTruckDraw {
    fn bind_owner_id(&mut self, owner_id: ObjectID) {
        W3DTankTruckDraw::bind_owner_id(self, owner_id);
    }

    fn on_created_with_receiving_sounds(
        &mut self,
        landing: Option<&str>,
        powerslide: Option<&str>,
    ) {
        W3DTankTruckDraw::on_created_with_receiving_sounds(self, landing, powerslide);
    }

    fn set_animation_loop_duration(&mut self, num_frames: u32) {
        W3DTankTruckDraw::set_animation_loop_duration(self, num_frames);
    }

    fn set_animation_completion_time(&mut self, num_frames: u32) {
        W3DTankTruckDraw::set_animation_completion_time(self, num_frames);
    }

    fn set_animation_frame(&mut self, frame: i32) {
        W3DTankTruckDraw::set_animation_frame(self, frame);
    }

    fn show_sub_object(&mut self, name: &str, show: bool) {
        W3DTankTruckDraw::show_sub_object(self, name, show);
    }

    fn update_sub_objects(&mut self) {
        W3DTankTruckDraw::update_sub_objects(self);
    }

    fn fx_bone_name_for_shot(&self, weapon_slot: usize, barrel_index: i32) -> Option<String> {
        W3DTankTruckDraw::fx_bone_name_for_shot(self, weapon_slot, barrel_index)
    }

    fn native_state_particle_count(&self) -> usize {
        DrawModule::native_state_particle_count(&self.base)
            + [self.tread_debris_left, self.tread_debris_right]
                .into_iter()
                .flatten()
                .count()
    }

    fn retire_native_state_particles(&mut self, receiver: &mut dyn ClientParticleStateRuntime) {
        for id in [
            self.tread_debris_left.take(),
            self.tread_debris_right.take(),
        ]
        .into_iter()
        .flatten()
        {
            receiver.destroy_particle_system(id);
        }
        self.tread_debris_active = false;
        DrawModule::retire_native_state_particles(&mut self.base, receiver);
    }

    fn on_drawable_bound_to_object_with_context(
        &mut self,
        binding: &DrawModuleBindingContext,
        drawable: &ModelDrawContext,
    ) -> bool {
        let handled = self
            .base
            .on_drawable_bound_to_object_with_context(binding, drawable);
        self.create_tread_emitters();
        self.update_tread_objects();
        handled
    }

    fn do_draw_module(
        &mut self,
        transform_mtx: &Matrix3D,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        self.do_draw_module_for_owner(transform_mtx, None, time);
    }

    fn do_draw_module_for_owner(
        &mut self,
        transform_mtx: &Matrix3D,
        driver: Option<&crate::object::drawable::DrawableRenderOwner<'_>>,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        self.base
            .do_draw_module_for_owner(transform_mtx, driver, time);
        self.update_tread_objects();

        let mut direction = Coord3D::new(transform_mtx.x_axis.x, transform_mtx.x_axis.y, 0.0);
        let mut is_motive = false;
        if let Some(owner_id) = self.base.owner_id() {
            let _ = crate::object::registry::OBJECT_REGISTRY.with_object(owner_id, |owner_guard| {
                let (dir_x, dir_y) = owner_guard.get_unit_direction_vector_2d();
                if dir_x != 0.0 || dir_y != 0.0 {
                    direction = Coord3D::new(dir_x, dir_y, 0.0);
                }
                if let Some(physics) = owner_guard.get_physics() {
                    if let Ok(physics_guard) = physics.access() {
                        let velocity = physics_guard.get_velocity();
                        self.current_velocity =
                            (velocity.x * velocity.x + velocity.y * velocity.y).sqrt();
                        is_motive = self.current_velocity > 0.0;
                    }
                }
                if let Some(ai) = owner_guard.get_ai_update_interface() {
                    if let Ok(ai_guard) = ai.lock() {
                        let locomotor_speed = owner_guard.cur_locomotor_speed_with_ai(&*ai_guard);
                        if locomotor_speed > 0.0 {
                            self.max_velocity = locomotor_speed;
                        }
                    }
                }
            });
        }
        if self.max_velocity <= 0.0 {
            self.max_velocity = 1.0;
        }
        self.update_tread_animation(
            self.current_velocity,
            self.max_velocity,
            is_motive,
            &direction,
        );
        self.publish_tread_uv_overrides();
        self.update_tread_debris();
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
        if self.base.fully_obscured_by_shroud() != fully_obscured {
            if fully_obscured {
                self.stop_move_debris();
            } else {
                self.create_tread_emitters();
            }
        }
        self.base.set_fully_obscured_by_shroud(fully_obscured);
    }
    fn set_hidden(&mut self, hidden: bool) {
        DrawModule::set_hidden(&mut self.base, hidden);
        if hidden {
            self.stop_move_debris();
            self.toss_tread_emitters();
        } else {
            self.create_tread_emitters();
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
        // C++ W3DTankTruckDraw overrides this as a no-op.
    }
    fn get_object_draw_interface(&self) -> Option<&dyn ObjectDrawInterface> {
        self.base.get_object_draw_interface()
    }
    fn get_object_draw_interface_mut(&mut self) -> Option<&mut dyn ObjectDrawInterface> {
        self.base.get_object_draw_interface_mut()
    }
}

super::drawable_archive::delegate_model_continuation!(W3DTankTruckDraw);

impl Snapshotable for W3DTankTruckDraw {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let current_version: XferVersion = 1;
        let mut version = current_version;
        xfer.xfer_version(&mut version, current_version)
            .map_err(|e| e.to_string())?;
        self.base.xfer_model_draw(xfer)
    }
    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()?;
        self.toss_tread_emitters();
        self.update_tread_objects();
        Ok(())
    }
}

fn wrap_uv_offset(offset: Real) -> Real {
    offset - offset.floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_tread_objects_does_not_fabricate_tanktruck_treads() {
        let mut draw = W3DTankTruckDraw::new(W3DTankTruckDrawModuleData {
            tread_animation_rate: 1.0,
            ..W3DTankTruckDrawModuleData::default()
        });
        draw.tread_uv_offsets.push(0.0);

        draw.update_tread_objects();

        assert!(draw.tread_uv_offsets.is_empty());
    }

    #[test]
    fn tanktruck_treads_scroll_only_when_driving_above_threshold() {
        let mut draw = W3DTankTruckDraw::new(W3DTankTruckDrawModuleData {
            tread_animation_rate: 0.25,
            tread_drive_speed_fraction: 0.3,
            ..W3DTankTruckDrawModuleData::default()
        });
        draw.tread_uv_offsets.push(0.0);
        let direction = Coord3D::new(1.0, 0.0, 0.0);

        draw.update_tread_animation(2.0, 10.0, true, &direction);
        assert_eq!(draw.tread_uv_offsets[0], 0.0);

        draw.update_tread_animation(4.0, 10.0, true, &direction);
        assert_eq!(draw.tread_uv_offsets[0], 0.75);
    }

    #[test]
    fn tanktruck_treads_use_uniform_drive_scroll() {
        let mut draw = W3DTankTruckDraw::new(W3DTankTruckDrawModuleData {
            tread_animation_rate: 0.25,
            tread_drive_speed_fraction: 0.0,
            ..W3DTankTruckDrawModuleData::default()
        });
        draw.tread_uv_offsets.extend([0.0, 0.5, 0.9]);
        let direction = Coord3D::new(1.0, 0.0, 0.0);

        draw.update_tread_animation(1.0, 10.0, true, &direction);

        assert_eq!(draw.tread_uv_offsets, vec![0.75, 0.25, 0.65]);
    }

    #[test]
    fn stop_move_debris_clears_active_flag_without_particle_manager() {
        let mut draw = W3DTankTruckDraw::new(W3DTankTruckDrawModuleData::default());
        draw.tread_debris_active = true;

        draw.stop_move_debris();

        assert!(!draw.tread_debris_active);
    }

    #[test]
    fn module_name_key_is_tank_truck_draw() {
        let draw = W3DTankTruckDraw::new(W3DTankTruckDrawModuleData::new());
        assert_eq!(
            draw.get_module_name_key(),
            NameKeyGenerator::name_to_key("W3DTankTruckDraw")
        );
    }

    #[test]
    fn bind_owner_id_forwards_to_truck_base() {
        let mut draw = W3DTankTruckDraw::new(W3DTankTruckDrawModuleData::new());
        draw.bind_owner_id(144);
        assert_eq!(draw.owner_id(), Some(144));
    }
    #[test]
    fn receiving_vehicle_wrapper_retirement_reaches_actual_truck_slots() {
        use super::super::w3d_tank_draw::retirement_test_support::Receiver;
        let mut draw = W3DTankTruckDraw::new(W3DTankTruckDrawModuleData::new());
        let mut peer = W3DTankTruckDraw::new(W3DTankTruckDrawModuleData::new());
        let mut receiver = Receiver::default();
        let mut peer_receiver = Receiver::default();
        draw.base.seed_retirement_test_particles(&mut receiver);
        peer.base.seed_retirement_test_particles(&mut peer_receiver);
        // SHOW_TANK_DEBRIS is normally disabled; nevertheless retire any
        // actual slots before the Truck base, as the original destructor does.
        draw.tread_debris_left = Some(51);
        draw.tread_debris_right = Some(52);
        peer.tread_debris_left = Some(51);
        peer.tread_debris_right = Some(52);
        let expected = [51, 52, 41, 42, 43, 91];
        assert_eq!(
            crate::object::drawable::native_state_particle_count(&mut draw),
            expected.len()
        );
        crate::object::drawable::retire_native_state_particles(&mut draw, &mut receiver);
        assert_eq!(receiver.destroyed, expected);
        assert_eq!(
            crate::object::drawable::native_state_particle_count(&mut draw),
            0
        );
        assert_eq!(
            crate::object::drawable::native_state_particle_count(&mut peer),
            expected.len()
        );
        assert!(peer_receiver.destroyed.is_empty());
        crate::object::drawable::retire_native_state_particles(&mut draw, &mut receiver);
        assert_eq!(receiver.destroyed, expected);
        drop(draw);
        crate::object::drawable::retire_native_state_particles(&mut peer, &mut peer_receiver);
        assert_eq!(peer_receiver.destroyed, expected);
    }

    #[test]
    fn update_tread_objects_reads_bound_world_hlod_state_while_foreign_active() {
        use super::super::w3d_model_draw::{
            publish_hlod_live_child_states_in, take_hlod_live_child_states_in,
            HlodLiveChildState,
        };

        let _serial = crate::test_sync::lock();
        let owner_world = crate::system::engine_stores::new_world_services();
        let foreign_world = crate::system::engine_stores::new_world_services();
        let object_id = 8902;
        publish_hlod_live_child_states_in(
            &owner_world,
            object_id,
            vec![HlodLiveChildState {
                name: "OwnerTruck.TREADSL".to_string(),
                hidden: false,
                local_transform: Matrix3D::IDENTITY,
                uv_animations_disabled: true,
            }],
        );
        publish_hlod_live_child_states_in(
            &foreign_world,
            object_id,
            vec![HlodLiveChildState {
                name: "ForeignTruck.TREADSR".to_string(),
                hidden: false,
                local_transform: Matrix3D::IDENTITY,
                uv_animations_disabled: true,
            }],
        );

        let mut draw = W3DTankTruckDraw::new(W3DTankTruckDrawModuleData {
            tread_animation_rate: 0.25,
            ..W3DTankTruckDrawModuleData::default()
        });
        let visual_owner =
            crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&owner_world)).downgrade();
        let binding = DrawModuleBindingContext {
            owner_id: object_id,
            indicator_color: Color::white(),
            visual_owner: Some(visual_owner),
        };
        let facts = ModelDrawContext {
            instance_scale: 1.0,
            state_particles: true,
        };
        crate::system::engine_stores::with_world_services(&foreign_world, || {
            DrawModule::on_drawable_bound_to_object_with_context(&mut draw, &binding, &facts);
        });

        assert_eq!(draw.tread_mesh_names, vec!["TREADSL".to_string()]);
        let _ = take_hlod_live_child_states_in(&owner_world, object_id);
        let _ = take_hlod_live_child_states_in(&foreign_world, object_id);
    }
}

#[cfg(test)]
mod owned_locomotor_speed_tests;
