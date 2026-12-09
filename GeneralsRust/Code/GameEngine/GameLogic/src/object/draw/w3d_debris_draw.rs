//! W3DDebrisDraw - Debris particle rendering
//!
//! Port of C++ W3DDebrisDraw.h
//! Reference: /GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/Module/W3DDebrisDraw.h
//!
//! Renders flying debris from explosions and destruction

use super::draw_module::{
    DebrisDrawInterface, DrawModule, DrawModuleBindingContext, DrawModuleData, ModelDrawContext,
    ShadowType,
};
use crate::common::*;
use crate::effects::FXList;
use crate::helpers::{TheGameClient, TheGameLogic};
use generals_presentation::draw::{ModelDrawState, TerrainDecalDesc};
use game_engine::common::system::{Snapshotable, Xfer, XferVersion};
use game_engine::common::thing::module::{Module, ModuleData};
use log::debug;
use std::any::Any;

#[derive(Debug, Clone)]
pub struct W3DDebrisDrawModuleData {
    module_tag_name_key: NameKeyType,
    // No template data, all set at runtime
}

impl W3DDebrisDrawModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
        }
    }
}

impl Default for W3DDebrisDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DDebrisDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl DrawModuleData for W3DDebrisDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Snapshotable for W3DDebrisDrawModuleData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DebrisAnimState {
    Initial,
    Flying,
    Final,
}

fn debris_state_to_i32(state: DebrisAnimState) -> i32 {
    match state {
        DebrisAnimState::Initial => 0,
        DebrisAnimState::Flying => 1,
        DebrisAnimState::Final => 2,
    }
}

fn debris_state_from_i32(value: i32) -> DebrisAnimState {
    match value {
        1 => DebrisAnimState::Flying,
        2 => DebrisAnimState::Final,
        _ => DebrisAnimState::Initial,
    }
}

fn color_to_packed_i32(color: Color) -> i32 {
    color.to_argb_u32() as i32
}

fn color_from_packed_i32(value: i32) -> Color {
    let packed = value as u32;
    Color::new(
        (packed & 0xFF) as u8,
        ((packed >> 8) & 0xFF) as u8,
        ((packed >> 16) & 0xFF) as u8,
        ((packed >> 24) & 0xFF) as u8,
    )
}

const MIN_FINAL_FRAMES: u32 = 3;

fn shadow_type_to_bits(shadow_type: ShadowType) -> u32 {
    const SHADOW_DECAL: u32 = 0x0000_0001;
    const SHADOW_VOLUME: u32 = 0x0000_0002;
    match shadow_type {
        ShadowType::None => 0,
        ShadowType::Decal | ShadowType::Blob => SHADOW_DECAL,
        ShadowType::Volume => SHADOW_VOLUME,
        ShadowType::Hybrid => SHADOW_DECAL | SHADOW_VOLUME,
    }
}

pub struct W3DDebrisDraw {
    _data: game_engine::common::thing::module::ModuleDataHandle,
    model_name: AsciiString,
    model_color: Color,
    model_created: bool,
    shadow_type: ShadowType,
    shadow_allocated: bool,
    shadow_enabled: bool,
    hidden: bool,
    fully_obscured_by_shroud: bool,
    anim_initial: AsciiString,
    anim_flying: AsciiString,
    anim_final: AsciiString,
    final_fx: Option<FXList>,
    current_state: DebrisAnimState,
    state_frame_count: u32,
    final_stopped: bool,
    anim_time: Real,
    last_submitted_anim: AsciiString,
    owner_id: Option<ObjectID>,
    visual_owner: Option<crate::helpers::DrawableVisualOwner>,
}

impl W3DDebrisDraw {
    pub fn new(data: W3DDebrisDrawModuleData) -> Self {
        Self::new_with_module_data(game_engine::common::thing::module::ModuleDataHandle::new(data))
    }

    pub fn new_with_module_data(data: game_engine::common::thing::module::ModuleDataHandle) -> Self {
        Self {
            _data: data,
            model_name: AsciiString::new(),
            model_color: Color::white(),
            model_created: false,
            shadow_type: ShadowType::None,
            shadow_allocated: false,
            shadow_enabled: true,
            hidden: false,
            fully_obscured_by_shroud: false,
            anim_initial: AsciiString::new(),
            anim_flying: AsciiString::new(),
            anim_final: AsciiString::new(),
            final_fx: None,
            current_state: DebrisAnimState::Initial,
            state_frame_count: 0,
            final_stopped: false,
            anim_time: 0.0,
            last_submitted_anim: AsciiString::new(),
            owner_id: None,
            visual_owner: None,
        }
    }

    pub fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.owner_id = Some(owner_id);
        if self.model_created && self.shadow_type != ShadowType::None {
            self.allocate_debris_shadow();
        }
    }

    fn visual_hook_port(&self) -> Option<crate::helpers::ClientVisualHookPort> {
        if let Some(owner) = self.visual_owner.as_ref() {
            return owner.visual_hook_port();
        }
        crate::system::engine_stores::try_active_services()
            .map(|services| crate::helpers::ClientVisualHandle::new(services).visual_hook_port())
    }

    fn allocate_debris_shadow(&mut self) {
        if self.shadow_allocated || !self.model_created {
            return;
        }
        let shadow_bits = shadow_type_to_bits(self.shadow_type);
        if shadow_bits == 0 {
            return;
        }
        let Some(owner_id) = self.owner_id else {
            return;
        };
        let Some(visual_hooks) = self.visual_hook_port() else {
            return;
        };
        let (position, angle, layer_height, geom_x, geom_y) =
            if let Some(object) = TheGameLogic::find_object_by_id(owner_id) {
                if let Ok(obj) = object.read() {
                    let pos = *obj.get_position();
                    let geom = obj.get_geometry_info();
                    let lh = visual_hooks.projected_decal_layer_height(pos.x, pos.y, obj.get_layer());
                    (
                        pos,
                        obj.get_orientation(),
                        lh,
                        geom.shape.width.abs() * 2.0,
                        geom.shape.depth.abs() * 2.0,
                    )
                } else {
                    (Coord3D::origin(), 0.0, None, 0.0, 0.0)
                }
            } else {
                (Coord3D::origin(), 0.0, None, 0.0, 0.0)
            };
        let (size_x, size_y) = visual_hooks
            .lookup_model_obj_bounds(self.model_name.as_str())
            .map(|(_, extent)| (extent[0].abs() * 2.0, extent[1].abs() * 2.0))
            .unwrap_or((geom_x, geom_y));
        visual_hooks.add_unit_shadow(&TerrainDecalDesc {
            object_id: owner_id,
            texture_name: String::new(),
            size_x,
            size_y,
            opacity: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            position,
            angle,
            hidden: self.hidden,
            shrouded: self.fully_obscured_by_shroud,
            shadow_enabled: self.shadow_enabled,
            is_unit_blob: true,
            shadow_type: shadow_bits,
            layer_height,
        });
        self.shadow_allocated = true;
    }

    fn release_debris_shadow(&mut self) {
        if !self.shadow_allocated {
            return;
        }
        if let Some(owner_id) = self.owner_id {
            if let Some(visual_hooks) = self.visual_hook_port() {
                visual_hooks.release_unit_shadow(owner_id);
            }
        }
        self.shadow_allocated = false;
    }

    fn sync_debris_shadow_pose(&self, transform_mtx: &Matrix3D) {
        if !self.shadow_allocated {
            return;
        }
        let Some(owner_id) = self.owner_id else {
            return;
        };
        let Some(visual_hooks) = self.visual_hook_port() else {
            return;
        };
        let position = Coord3D::new(
            transform_mtx.w_axis.x,
            transform_mtx.w_axis.y,
            transform_mtx.w_axis.z,
        );
        let angle = transform_mtx.x_axis.y.atan2(transform_mtx.x_axis.x);
        visual_hooks.set_terrain_decal_pose(owner_id, position, angle);
    }

    pub fn model_name(&self) -> &AsciiString {
        &self.model_name
    }

    pub fn model_color(&self) -> Color {
        self.model_color
    }

    pub fn shadow_type(&self) -> ShadowType {
        self.shadow_type
    }

    pub fn anim_initial(&self) -> &AsciiString {
        &self.anim_initial
    }

    pub fn anim_flying(&self) -> &AsciiString {
        &self.anim_flying
    }

    pub fn anim_final(&self) -> &AsciiString {
        &self.anim_final
    }

    fn transition_to_flying(&mut self) {
        if self.current_state == DebrisAnimState::Initial {
            self.current_state = DebrisAnimState::Flying;
        }
    }

    fn should_play_final_fx(&self) -> bool {
        // C++ W3DDebrisDraw.cpp:222-233: FINAL FX only fires inside
        // `if (hanim != NULL && ...)`, i.e. when a final animation exists.
        !self.anim_final.is_empty() && self.final_fx.is_some()
    }

    fn transition_to_final(&mut self, position: &Coord3D, _transform: &Matrix3D) {
        if self.current_state == DebrisAnimState::Final {
            return;
        }
        self.current_state = DebrisAnimState::Final;

        if !self.should_play_final_fx() {
            return;
        }
        if let Some(fx_list) = &self.final_fx {
            debug!(
                "W3DDebrisDraw: Playing final FX at ({:.2}, {:.2}, {:.2})",
                position.x, position.y, position.z
            );
            let _ = fx_list.do_fx_at_position(position);
        }
    }

    fn get_current_animation(&self) -> &AsciiString {
        match self.current_state {
            DebrisAnimState::Initial => &self.anim_initial,
            DebrisAnimState::Flying => &self.anim_flying,
            DebrisAnimState::Final => &self.anim_final,
        }
    }

    fn owner_terrain_state(&self) -> Option<(bool, Coord3D)> {
        let owner_id = self.owner_id?;
        let owner = TheGameLogic::find_object_by_id(owner_id)?;
        let owner_guard = owner.read().ok()?;
        Some((owner_guard.is_above_terrain(), *owner_guard.get_position()))
    }

    fn should_transition_to_final(
        state: DebrisAnimState,
        frames: u32,
        is_above_terrain: bool,
    ) -> bool {
        state != DebrisAnimState::Final && frames > MIN_FINAL_FRAMES && !is_above_terrain
    }

    fn is_animation_complete(&self) -> bool {
        let name = self.get_current_animation();
        if name.is_empty() {
            return true;
        }
        self.anim_time >= 1.0
    }

    fn animation_mode(&self) -> i32 {
        match self.current_state {
            DebrisAnimState::Initial => 2,
            DebrisAnimState::Flying => 1,
            DebrisAnimState::Final if self.final_stopped => 0,
            DebrisAnimState::Final => 2,
        }
    }

    fn submit_mesh(&mut self, transform_mtx: &Matrix3D) {
        let Some(owner_id) = self.owner_id else {
            return;
        };
        let Some(client) = TheGameClient::get() else {
            return;
        };
        let mut scale = 1.0;
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object(owner_id, |owner_guard| {
            if let Some(drawable) = owner_guard.get_drawable() {
                if let Ok(drawable_guard) = drawable.read() {
                    scale = drawable_guard.get_instance_scale();
                }
            }
        });
        let world_transform = if (scale - 1.0).abs() < f32::EPSILON {
            *transform_mtx
        } else {
            // C++ Matrix3D::Scale scales the basis only. `from_scale * mtx` also moves translation.
            Matrix3D::from_cols(
                transform_mtx.x_axis * scale,
                transform_mtx.y_axis * scale,
                transform_mtx.z_axis * scale,
                transform_mtx.w_axis,
            )
        };
        let anim = self.get_current_animation().clone();
        if anim.as_str() != self.last_submitted_anim.as_str() {
            self.anim_time = 0.0;
            self.last_submitted_anim = anim.clone();
        } else if self.animation_mode() != 0 {
            self.anim_time = (self.anim_time + 1.0 / 30.0).min(1.0);
        }
        let color = if self.model_color.to_argb_u32() == 0 {
            None
        } else {
            Some(self.model_color.to_argb_u32() | 0xFF00_0000)
        };
        let state = ModelDrawState {
            source: Default::default(),
            logic_drawable_id: 0,
            model_name: self.model_name.to_string(),
            world_transform,
            render_object_scale: Some(scale),
            render_object_color: color,
            condition_flags_bits: 0,
            bone_overrides: Vec::new(),
            animation_name: if anim.is_empty() {
                None
            } else {
                Some(anim.to_string())
            },
            animation_time: self.anim_time,
            animation_mode: self.animation_mode(),
            mesh_uv_overrides: Vec::new(),
            sub_object_visibility: Vec::new(),
            weapon_bone_bindings: Default::default(),
        };
        client.set_active_object_model_draw(owner_id, state);
    }
}

impl Module for W3DDebrisDraw {
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_drawable_bound_to_object(&mut self) {}
    fn on_delete(&mut self) {
        self.release_debris_shadow();
    }
    fn get_module_name_key(&self) -> NameKeyType {
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("W3DDebrisDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DDebrisDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self._data.read().get_module_tag_name_key()
    }
    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self._data)
    }
}

impl DrawModule for W3DDebrisDraw {
    fn on_drawable_bound_to_object_with_context(
        &mut self,
        binding: &DrawModuleBindingContext,
        _drawable: &ModelDrawContext,
    ) -> bool {
        self.visual_owner = binding.visual_owner.clone();
        self.bind_owner_id(binding.owner_id);
        true
    }

    fn bind_owner_id(&mut self, owner_id: ObjectID) {
        W3DDebrisDraw::bind_owner_id(self, owner_id);
    }

    fn do_draw_module(
        &mut self,
        transform_mtx: &Matrix3D,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        if !self.model_created {
            return;
        }
        let _ = time;

        let old_state = self.current_state;
        if let Some((is_above_terrain, owner_pos)) = self.owner_terrain_state() {
            if Self::should_transition_to_final(
                self.current_state,
                self.state_frame_count,
                is_above_terrain,
            ) {
                self.transition_to_final(&owner_pos, transform_mtx);
            }
        }
        if self.current_state != DebrisAnimState::Final && self.is_animation_complete() {
            if self.current_state == DebrisAnimState::Initial {
                self.transition_to_flying();
            } else if self.current_state == DebrisAnimState::Flying {
                let pos = self
                    .owner_terrain_state()
                    .map(|(_, pos)| pos)
                    .unwrap_or(Coord3D::origin());
                self.transition_to_final(&pos, transform_mtx);
            }
        }
        if self.current_state != old_state {
            self.anim_time = 0.0;
        }
        self.state_frame_count += 1;
        self.submit_mesh(transform_mtx);
        self.sync_debris_shadow_pose(transform_mtx);
    }

    fn set_shadows_enabled(&mut self, enable: bool) {
        self.shadow_enabled = enable;
        if self.shadow_allocated {
            if let Some(owner_id) = self.owner_id {
                if let Some(visual_hooks) = self.visual_hook_port() {
                    visual_hooks.set_terrain_blob_render(owner_id, enable && !self.hidden);
                }
            }
        }
    }

    fn release_shadows(&mut self) {
        self.release_debris_shadow();
    }

    fn allocate_shadows(&mut self) {
        self.allocate_debris_shadow();
    }

    fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        if self.shadow_allocated {
            if let Some(owner_id) = self.owner_id {
                if let Some(visual_hooks) = self.visual_hook_port() {
                    visual_hooks.set_terrain_blob_render(owner_id, !hidden && self.shadow_enabled);
                }
            }
        }
    }

    fn set_fully_obscured_by_shroud(&mut self, fully_obscured: bool) {
        self.fully_obscured_by_shroud = fully_obscured;
        if self.shadow_allocated {
            if let Some(owner_id) = self.owner_id {
                if let Some(visual_hooks) = self.visual_hook_port() {
                    visual_hooks.set_terrain_decal_shrouded(owner_id, fully_obscured);
                }
            }
        }
    }
    fn react_to_transform_change(
        &mut self,
        _old_mtx: &Matrix3D,
        _old_pos: &Coord3D,
        _old_angle: Real,
    ) {
        if !self.model_created {
            return;
        }
        let Some(owner_id) = self.owner_id else {
            return;
        };
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object(owner_id, |owner_guard| {
            if let Some(drawable) = owner_guard.get_drawable() {
                if let Ok(drawable_guard) = drawable.read() {
                    let transform = drawable_guard.get_transform_matrix();
                    drop(drawable_guard);
                    self.submit_mesh(&transform);
                    self.sync_debris_shadow_pose(&transform);
                }
            }
        });
    }
    fn react_to_geometry_change(&mut self) {}

    fn get_debris_draw_interface(&self) -> Option<&dyn DebrisDrawInterface> {
        Some(self)
    }

    fn get_debris_draw_interface_mut(&mut self) -> Option<&mut dyn DebrisDrawInterface> {
        Some(self)
    }
}

impl DebrisDrawInterface for W3DDebrisDraw {
    fn set_model_name(&mut self, name: AsciiString, color: Color, shadow_type: ShadowType) {
        if self.model_created || name.is_empty() {
            return;
        }
        self.model_name = name;
        self.model_color = color;
        self.model_created = true;
        self.shadow_type = shadow_type;
        if shadow_type != ShadowType::None {
            self.allocate_debris_shadow();
        } else {
            self.release_debris_shadow();
        }
    }

    fn set_anim_names(
        &mut self,
        initial: AsciiString,
        flying: AsciiString,
        mut final_anim: AsciiString,
        final_fx: Option<&FXList>,
    ) {
        // Matches C++ W3DDebrisDraw.cpp:127-156

        self.anim_initial = initial;
        self.anim_flying = flying.clone();

        // Matches C++ lines 138-146: Handle special "STOP" animation
        // If final animation is "STOP", reuse flying animation and set m_finalStop flag
        if final_anim.as_str().eq_ignore_ascii_case("STOP") {
            self.final_stopped = true;
            final_anim = flying; // Use flying animation, but stop it in ANIM_MODE_MANUAL
        } else {
            self.final_stopped = false;
        }

        self.anim_final = final_anim;

        // Reset state machine (C++ lines 148-149)
        self.current_state = DebrisAnimState::Initial;
        self.state_frame_count = 0;
        self.anim_time = 0.0;
        self.last_submitted_anim = AsciiString::new();

        // Store FX list reference (C++ line 150)
        // Matches C++: m_fxFinal = finalFX
        self.final_fx = final_fx.cloned();
    }
}

use super::drawable_archive::DrawableContinuation;
use generals_presentation::drawable_state::{DrawableModuleState, DebrisDrawState};

impl DrawableContinuation for W3DDebrisDraw {
    fn capture(&self) -> Result<DrawableModuleState, String> {
        Ok(DrawableModuleState::Debris(DebrisDrawState {
            model_name: self.model_name.as_str().to_owned(),
            model_color: color_to_packed_i32(self.model_color),
            anim_initial: self.anim_initial.as_str().to_owned(),
            anim_flying: self.anim_flying.as_str().to_owned(),
            anim_final: self.anim_final.as_str().to_owned(),
            state: debris_state_to_i32(self.current_state) as u8,
            state_frame_count: (self.state_frame_count as i32).max(0) as u32,
            final_stopped: self.final_stopped,
        }))
    }

    fn restore(&mut self, state: &DrawableModuleState) -> Result<(), String> {
        let DrawableModuleState::Debris(state) = state else {
            return Err("expected debris continuation".to_owned());
        };
        self.model_name = AsciiString::from(state.model_name.as_str());
        self.model_color = color_from_packed_i32(state.model_color);
        self.model_created = false;
        self.set_model_name(self.model_name.clone(), self.model_color, ShadowType::None);
        self.set_anim_names(
            AsciiString::from(state.anim_initial.as_str()),
            AsciiString::from(state.anim_flying.as_str()),
            AsciiString::from(state.anim_final.as_str()),
            None,
        );
        self.current_state = debris_state_from_i32(i32::from(state.state));
        self.state_frame_count = state.state_frame_count;
        self.final_stopped = state.final_stopped;
        Ok(())
    }
}

impl Snapshotable for W3DDebrisDraw {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        // W3DDebrisDraw::crc only calls DrawModule::crc, which writes nothing.
        let _ = xfer;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        const CURRENT_VERSION: XferVersion = 1;
        let mut version = CURRENT_VERSION;
        xfer.xfer_version(&mut version, CURRENT_VERSION)
            .map_err(|e| e.to_string())?;

        // C++ parity: DrawModule::xfer -> DrawableModule::xfer -> Module::xfer
        // Each writes a version(1) byte. Match the 3-byte base class chain.
        let mut draw_module_version: XferVersion = 1;
        xfer.xfer_version(&mut draw_module_version, 1)
            .map_err(|e| e.to_string())?;
        let mut drawable_module_version: XferVersion = 1;
        xfer.xfer_version(&mut drawable_module_version, 1)
            .map_err(|e| e.to_string())?;
        let mut module_version: XferVersion = 1;
        xfer.xfer_version(&mut module_version, 1)
            .map_err(|e| e.to_string())?;

        let mut model_name = self.model_name.as_str().to_string();
        xfer.xfer_ascii_string(&mut model_name)
            .map_err(|e| e.to_string())?;
        if xfer.is_reading() {
            self.model_name = AsciiString::from(model_name.as_str());
            self.model_created = !self.model_name.is_empty();
        }

        let mut packed_color = color_to_packed_i32(self.model_color);
        xfer.xfer_color(&mut packed_color)
            .map_err(|e| e.to_string())?;
        if xfer.is_reading() {
            self.model_color = color_from_packed_i32(packed_color);
        }
        if xfer.is_reading() {
            self.model_created = false;
            self.set_model_name(self.model_name.clone(), self.model_color, ShadowType::None);
        }

        let mut anim_initial = self.anim_initial.as_str().to_string();
        xfer.xfer_ascii_string(&mut anim_initial)
            .map_err(|e| e.to_string())?;
        if xfer.is_reading() {
            self.anim_initial = AsciiString::from(anim_initial.as_str());
        }

        let mut anim_flying = self.anim_flying.as_str().to_string();
        xfer.xfer_ascii_string(&mut anim_flying)
            .map_err(|e| e.to_string())?;
        if xfer.is_reading() {
            self.anim_flying = AsciiString::from(anim_flying.as_str());
        }

        let mut anim_final = self.anim_final.as_str().to_string();
        xfer.xfer_ascii_string(&mut anim_final)
            .map_err(|e| e.to_string())?;
        if xfer.is_reading() {
            self.anim_final = AsciiString::from(anim_final.as_str());
            self.set_anim_names(
                self.anim_initial.clone(),
                self.anim_flying.clone(),
                self.anim_final.clone(),
                None,
            );
        }

        let mut state = debris_state_to_i32(self.current_state);
        xfer.xfer_int(&mut state).map_err(|e| e.to_string())?;
        if xfer.is_reading() {
            self.current_state = debris_state_from_i32(state);
        }

        let mut frames = self.state_frame_count as i32;
        xfer.xfer_int(&mut frames).map_err(|e| e.to_string())?;
        if xfer.is_reading() {
            self.state_frame_count = frames.max(0) as u32;
        }

        xfer.xfer_bool(&mut self.final_stopped)
            .map_err(|e| e.to_string())?;

        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{DebrisAnimState, W3DDebrisDraw, W3DDebrisDrawModuleData};
    use crate::common::{AsciiString, Color};
    use crate::object::draw::{DebrisDrawInterface, DrawModule, ShadowType};
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::thing::module::Module;

    #[test]
    fn should_transition_to_final_when_landed_after_min_frames() {
        assert!(W3DDebrisDraw::should_transition_to_final(
            DebrisAnimState::Flying,
            4,
            false
        ));
    }

    #[test]
    fn should_transition_to_final_from_initial_like_cpp() {
        assert!(W3DDebrisDraw::should_transition_to_final(
            DebrisAnimState::Initial,
            4,
            false
        ));
    }

    #[test]
    fn should_not_transition_to_final_when_still_above_terrain() {
        assert!(!W3DDebrisDraw::should_transition_to_final(
            DebrisAnimState::Flying,
            10,
            true
        ));
    }

    #[test]
    fn model_name_is_only_set_once() {
        let mut draw = W3DDebrisDraw::new(W3DDebrisDrawModuleData::new());

        draw.set_model_name(
            AsciiString::from("FIRST"),
            Color::new(1, 2, 3, 4),
            ShadowType::Blob,
        );
        draw.set_model_name(
            AsciiString::from("SECOND"),
            Color::new(5, 6, 7, 8),
            ShadowType::None,
        );

        assert_eq!(draw.model_name.as_str(), "FIRST");
        assert_eq!(draw.shadow_type, ShadowType::Blob);
    }

    #[test]
    fn geometry_and_visibility_hooks_do_not_reset_runtime_state() {
        let mut draw = W3DDebrisDraw::new(W3DDebrisDrawModuleData::new());
        draw.state_frame_count = 9;

        draw.set_hidden(true);
        draw.set_fully_obscured_by_shroud(true);
        draw.set_shadows_enabled(false);
        draw.react_to_geometry_change();

        assert_eq!(draw.state_frame_count, 9);
    }

    #[test]
    fn module_name_key_matches_debris_draw() {
        let draw = W3DDebrisDraw::new(W3DDebrisDrawModuleData::new());
        assert_eq!(
            draw.get_module_name_key(),
            NameKeyGenerator::name_to_key("W3DDebrisDraw")
        );
    }

    #[test]
    fn final_fx_is_suppressed_when_final_animation_is_empty() {
        let mut draw = W3DDebrisDraw::new(W3DDebrisDrawModuleData::new());
        let fx = crate::effects::FXList::new("DebrisLandFX");
        draw.set_anim_names(
            AsciiString::from("INIT"),
            AsciiString::from("FLY"),
            AsciiString::new(),
            Some(&fx),
        );
        assert!(
            !draw.should_play_final_fx(),
            "C++ W3DDebrisDraw.cpp:222-233 skips final FX when m_anims[FINAL] == NULL"
        );

        draw.set_anim_names(
            AsciiString::from("INIT"),
            AsciiString::from("FLY"),
            AsciiString::from("FINAL"),
            Some(&fx),
        );
        assert!(
            draw.should_play_final_fx(),
            "final FX fires when a final animation is present"
        );

        draw.set_anim_names(
            AsciiString::from("INIT"),
            AsciiString::from("FLY"),
            AsciiString::from("STOP"),
            Some(&fx),
        );
        assert!(
            draw.should_play_final_fx(),
            "STOP reuses non-empty flying animation as final animation, so final FX fires"
        );
    }

    #[test]
    fn debris_shadow_hooks_track_requested_shadow_state() {
        let mut draw = W3DDebrisDraw::new(W3DDebrisDrawModuleData::new());
        draw.set_model_name(
            AsciiString::from("EXDebris01"),
            Color::white(),
            ShadowType::Decal,
        );
        assert_eq!(draw.shadow_type(), ShadowType::Decal);
        assert_eq!(super::shadow_type_to_bits(ShadowType::Decal), 0x0000_0001);
        assert_eq!(super::shadow_type_to_bits(ShadowType::Volume), 0x0000_0002);
        assert_eq!(super::shadow_type_to_bits(ShadowType::None), 0);

        draw.set_shadows_enabled(false);
        assert!(!draw.shadow_enabled);
        draw.set_fully_obscured_by_shroud(true);
        assert!(draw.fully_obscured_by_shroud);
        draw.set_hidden(true);
        assert!(draw.hidden);
    }
}
