use super::draw_module::*;
use super::w3d_model_draw::*;
use crate::common::*;
use game_engine::common::ini::{INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer, XferVersion};
use game_engine::common::thing::module::{Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType, TimeOfDay};
use std::any::Any;

#[derive(Debug, Clone)]
pub struct W3DSupplyDrawModuleData {
    pub base: W3DModelDrawModuleData,
    pub supply_bone_prefix: AsciiString,
}
impl W3DSupplyDrawModuleData {
    pub fn new() -> Self {
        Self {
            base: W3DModelDrawModuleData::new(),
            supply_bone_prefix: AsciiString::new(),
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
            let value_tokens = tokens
                .iter()
                .map(String::as_str)
                .skip(1)
                .filter(|t| *t != "=")
                .collect::<Vec<_>>();
            match key.to_ascii_uppercase().as_str() {
                "SUPPLYBONEPREFIX" => {
                    let parsed = INI::parse_ascii_string(required_value(&value_tokens)?)?;
                    self.supply_bone_prefix = AsciiString::from(parsed.as_str())
                }
                _ => {
                    if !self
                        .base
                        .parse_ini_field(ini, key.as_str(), &value_tokens)?
                    {
                        return Err(INIError::UnknownToken);
                    }
                }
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
impl Default for W3DSupplyDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}
impl ModuleData for W3DSupplyDrawModuleData {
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
impl DrawModuleData for W3DSupplyDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}
impl Snapshotable for W3DSupplyDrawModuleData {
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

pub struct W3DSupplyDraw {
    data: ModuleDataHandle,
    base: W3DModelDraw,
    total_bones: i32,
    last_number_shown: i32,
}
impl W3DSupplyDraw {
    pub fn new(data: W3DSupplyDrawModuleData) -> Self {
        Self::new_with_module_data(ModuleDataHandle::new(data))
    }
    pub fn new_with_module_data(data: ModuleDataHandle) -> Self {
        assert!(data.is::<W3DSupplyDrawModuleData>());
        Self {
            base: W3DModelDraw::new_with_module_data(data.clone()),
            data,
            total_bones: -1,
            last_number_shown: 0,
        }
    }
    pub fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.base.bind_owner_id(owner_id);
    }

    pub fn total_bones(&self) -> i32 {
        self.total_bones
    }
}
impl Module for W3DSupplyDraw {
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_object_created(&mut self) {
        self.base.on_object_created();
    }
    fn on_drawable_bound_to_object(&mut self) {
        self.base.on_drawable_bound_to_object();
    }
    fn preload_assets(&mut self, time_of_day: TimeOfDay) {
        self.base.preload_assets(time_of_day);
    }
    fn on_delete(&mut self) {
        self.base.on_delete();
    }
    fn get_module_name_key(&self) -> NameKeyType {
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("W3DSupplyDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DSupplyDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}
impl DrawModule for W3DSupplyDraw {
    fn bind_owner_id(&mut self, owner_id: ObjectID) {
        W3DSupplyDraw::bind_owner_id(self, owner_id);
    }

    fn on_drawable_bound_to_object_with_context(
        &mut self,
        binding: &DrawModuleBindingContext,
        drawable: &ModelDrawContext,
    ) -> bool {
        let handled = self
            .base
            .on_drawable_bound_to_object_with_context(binding, drawable);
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
        self.base.set_fully_obscured_by_shroud(fully_obscured);
    }
    fn set_hidden(&mut self, hidden: bool) {
        DrawModule::set_hidden(&mut self.base, hidden);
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
    fn react_to_geometry_change(&mut self) {}
    fn get_object_draw_interface(&self) -> Option<&dyn ObjectDrawInterface> {
        Some(self)
    }
    fn get_object_draw_interface_mut(&mut self) -> Option<&mut dyn ObjectDrawInterface> {
        Some(self)
    }
}
impl ObjectDrawInterface for W3DSupplyDraw {
    fn native_state_particle_count(&self) -> usize {
        self.base.native_state_particle_count()
    }
    fn set_native_particle_visibility(
        &mut self,
        hidden: bool,
        fully_obscured: bool,
        receiver: &mut dyn ClientParticleStateRuntime,
    ) {
        self.base
            .set_native_particle_visibility(hidden, fully_obscured, receiver);
    }
    fn retire_native_state_particles(&mut self, receiver: &mut dyn ClientParticleStateRuntime) {
        self.base.retire_native_state_particles(receiver);
    }

    fn prepare_state_particles_with_receiver(
        &mut self,
        context: &NativeStateParticleContext,
        receiver: &mut dyn ClientParticleStateRuntime,
    ) -> Result<NativeStateParticlePreparation, String> {
        self.base
            .prepare_state_particles_with_receiver(context, receiver)
    }

    fn update_particle_bones_with_receiver(
        &mut self,
        receiver: &mut dyn ClientParticleBoneRuntime,
    ) -> bool {
        self.base.update_particle_bones_with_receiver(receiver)
    }

    fn client_only_get_render_obj_info(
        &self,
        pos: &mut Coord3D,
        r: &mut Real,
        transform: &mut Matrix3D,
    ) -> bool {
        self.base.client_only_get_render_obj_info(pos, r, transform)
    }
    fn client_only_get_render_obj_bound_box(&self, boundbox: &mut BoundingBox) -> bool {
        self.base.client_only_get_render_obj_bound_box(boundbox)
    }
    fn client_only_get_render_obj_bone_transform(
        &self,
        bone_name: &AsciiString,
        transform: &mut Matrix3D,
    ) -> bool {
        self.base
            .client_only_get_render_obj_bone_transform(bone_name, transform)
    }
    fn client_only_get_render_obj_bone_transform_for_owner(
        &self,
        owner: &crate::object::drawable::DrawableRenderOwner<'_>,
        bone_name: &AsciiString,
        transform: &mut Matrix3D,
    ) -> bool {
        self.base
            .client_only_get_render_obj_bone_transform_for_owner(owner, bone_name, transform)
    }
    fn get_pristine_bone_positions(
        &self,
        condition: &ModelConditionFlags,
        bone_name_prefix: &str,
        start_index: i32,
        positions: &mut [Coord3D],
        transforms: &mut [Matrix3D],
        max_bones: usize,
    ) -> usize {
        self.base.get_pristine_bone_positions(
            condition,
            bone_name_prefix,
            start_index,
            positions,
            transforms,
            max_bones,
        )
    }
    fn get_current_bone_positions(
        &self,
        bone_name_prefix: &str,
        start_index: i32,
        positions: &mut [Coord3D],
        transforms: &mut [Matrix3D],
        max_bones: usize,
    ) -> usize {
        self.base.get_current_bone_positions(
            bone_name_prefix,
            start_index,
            positions,
            transforms,
            max_bones,
        )
    }
    fn get_projectile_launch_offset(
        &self,
        condition: &ModelConditionFlags,
        weapon_slot: usize,
        barrel_index: i32,
        launch_pos: &mut Matrix3D,
        turret_type: TurretType,
        turret_rot_pos: &mut Coord3D,
        turret_pitch_pos: &mut Coord3D,
    ) -> bool {
        self.base.get_projectile_launch_offset(
            condition,
            weapon_slot,
            barrel_index,
            launch_pos,
            turret_type,
            turret_rot_pos,
            turret_pitch_pos,
        )
    }
    fn prepare_projectile_launch_offset(
        &self,
        condition: &ModelConditionFlags,
        weapon_slot: usize,
        barrel_index: i32,
        turret_type: TurretType,
    ) -> Option<ProjectileLaunchPlan> {
        self.base.prepare_projectile_launch_offset(
            condition,
            weapon_slot,
            barrel_index,
            turret_type,
        )
    }

    fn cache_projectile_attachment(&mut self, bone: &str, offset: Coord3D) -> Coord3D {
        self.base.cache_projectile_attachment(bone, offset)
    }

    fn update_projectile_clip_status(
        &mut self,
        shots_remaining: u32,
        max_shots: u32,
        weapon_slot: usize,
    ) {
        self.base
            .update_projectile_clip_status(shots_remaining, max_shots, weapon_slot);
    }
    fn update_supply_status(&mut self, max_supply: i32, current_supply: i32) {
        self.base.update_supply_status(max_supply, current_supply);
        if max_supply <= 0 {
            return;
        }
        let prefix = self.data.read().as_any().downcast_ref::<W3DSupplyDrawModuleData>().expect("W3DSupplyDraw module data").supply_bone_prefix.clone();
        if self.total_bones == -1 {
            let mut positions = vec![Coord3D::origin(); 1024];
            let mut transforms = vec![Matrix3D::IDENTITY; 1024];
            self.total_bones = self.base.get_pristine_bone_positions(
                &self.base.last_model_conditions(),
                prefix.as_str(),
                1,
                &mut positions,
                &mut transforms,
                1024,
            ) as i32;
            self.last_number_shown = self.total_bones;
        }
        let ratio = (current_supply as Real) / (max_supply as Real);
        let bones_to_show = ((self.total_bones as Real) * ratio).ceil() as i32;
        let bones_to_show = bones_to_show.min(self.total_bones);
        if bones_to_show == self.last_number_shown {
            return;
        }
        let low = self.last_number_shown.min(bones_to_show);
        let high = self.last_number_shown.max(bones_to_show);
        let hide = bones_to_show < self.last_number_shown;
        let entries = ((low + 1)..=high)
            .map(|index| (format!("{prefix}{index:02}"), hide))
            .collect();
        self.base.merge_unsaved_subobject_hides(entries);
        self.base.update_sub_objects();
        self.last_number_shown = bones_to_show;
    }
    fn set_hidden(&mut self, hidden: bool) {
        ObjectDrawInterface::set_hidden(&mut self.base, hidden);
    }
    fn replace_model_condition_state(&mut self, condition: &ModelConditionFlags) {
        self.base.replace_model_condition_state(condition);
    }
    fn replace_model_condition_state_with_context(
        &mut self,
        condition: &ModelConditionFlags,
        drawable: &ModelDrawContext,
    ) {
        self.base
            .replace_model_condition_state_with_context(condition, drawable);
    }
    fn replace_indicator_color_with_context(&mut self, color: i32, drawable: &ModelDrawContext) {
        self.base
            .replace_indicator_color_with_context(color, drawable);
    }
    fn replace_indicator_color(&mut self, color: i32) {
        self.base.replace_indicator_color(color);
    }

    fn handle_weapon_fire_fx(
        &mut self,
        weapon_slot: usize,
        barrel_index: i32,
        fx: Option<&crate::effects::FXList>,
        victim_pos: &Coord3D,
        weapon_speed: f32,
        damage_radius: f32,
        source_pose: Option<&super::draw_module::WeaponFireFxSource>,
        live_bone: Option<&crate::common::Matrix3D>,
    ) -> bool {
        self.base.handle_weapon_fire_fx(
            weapon_slot,
            barrel_index,
            fx,
            victim_pos,
            weapon_speed,
            damage_radius,
            source_pose,
            live_bone,
        )
    }
    fn get_barrel_count(&self, weapon_slot: usize) -> i32 {
        self.base.get_barrel_count(weapon_slot)
    }
}
super::drawable_archive::delegate_model_continuation!(W3DSupplyDraw);

impl Snapshotable for W3DSupplyDraw {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }
    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let current_version: XferVersion = 1;
        let mut version = current_version;
        xfer.xfer_version(&mut version, current_version)
            .map_err(|e| e.to_string())?;
        self.base.xfer(xfer)
    }
    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::name_key_generator::NameKeyGenerator;

    #[test]
    fn constructor_matches_cpp_runtime_defaults() {
        let draw = W3DSupplyDraw::new(W3DSupplyDrawModuleData::new());
        assert_eq!(draw.total_bones(), -1);
        assert_eq!(draw.last_number_shown, 0);
    }

    #[test]
    fn geometry_change_hook_is_noop() {
        let mut draw = W3DSupplyDraw::new(W3DSupplyDrawModuleData::new());
        draw.total_bones = 7;

        draw.react_to_geometry_change();

        assert_eq!(draw.total_bones(), 7);
    }

    #[test]
    fn module_name_key_is_supply_draw_not_base_model_draw() {
        let draw = W3DSupplyDraw::new(W3DSupplyDrawModuleData::new());
        assert_eq!(
            draw.get_module_name_key(),
            NameKeyGenerator::name_to_key("W3DSupplyDraw")
        );
    }
}
