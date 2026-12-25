//! W3DRopeDraw - Rope rendering module
//!
//! Port of C++ W3DRopeDraw.h/cpp
//! Reference: /GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/Module/W3DRopeDraw.h
//!
//! C++ parity note: rope segment state is runtime-only and is rebuilt after load.

use generals_game_domain::math::PortableMath as _;
use super::draw_module::*;
use crate::common::*;
use game_engine::common::system::{SceneLineDesc, SceneLineId, SceneSubmission};
use game_engine::common::thing::module::{Module, ModuleData};
use std::any::Any;

pub use game_engine::common::thing::draw_module_data::W3DRopeDrawModuleData;

#[derive(Debug, Clone)]
struct RopeSegment {
    start: Coord3D,
    end: Coord3D,
    wobble_axis_x: Real,
    wobble_axis_y: Real,
}

pub struct W3DRopeDraw {
    _data: game_engine::common::thing::module::ModuleDataHandle,
    segments: Vec<RopeSegment>,
    cur_len: Real,
    max_len: Real,
    width: Real,
    color: RGBColor,
    cur_speed: Real,
    max_speed: Real,
    accel: Real,
    wobble_len: Real,
    wobble_amp: Real,
    wobble_rate: Real,
    cur_wobble_phase: Real,
    cur_z_offset: Real,
    segment_line_ids: Vec<Option<SceneLineId>>,
    scene_line_submission: Option<std::sync::Weak<dyn SceneSubmission>>,
}

impl W3DRopeDraw {
    pub fn new(data: W3DRopeDrawModuleData) -> Self {
        Self::new_with_module_data(game_engine::common::thing::module::ModuleDataHandle::new(
            data,
        ))
    }

    pub fn new_with_module_data(
        data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        Self {
            _data: data,
            segments: Vec::new(),
            cur_len: 0.0,
            max_len: 1.0,
            width: 0.5,
            color: RGBColor::black(),
            cur_speed: 0.0,
            max_speed: 0.0,
            accel: 0.0,
            wobble_len: 1.0,
            wobble_amp: 0.0,
            wobble_rate: 0.0,
            cur_wobble_phase: 0.0,
            cur_z_offset: 0.0,
            segment_line_ids: Vec::new(),
            scene_line_submission: None,
        }
    }

    fn toss_segments(&mut self) {
        self.segments.clear();
        let submission = self
            .scene_line_submission
            .as_ref()
            .and_then(std::sync::Weak::upgrade);
        for id in self.segment_line_ids.drain(..) {
            if let (Some(line_id), Some(submission)) = (id, submission.as_ref()) {
                submission.remove_line(line_id);
            }
        }
        self.scene_line_submission = None;
    }

    fn build_segments(&mut self) {
        self.segments.clear();
        let wobble_len = if self.wobble_len.abs() < 0.001 {
            0.001
        } else {
            self.wobble_len.abs()
        };
        let num_segs = (self.max_len / wobble_len).ceil().max(1.0) as usize;
        let each_len = self.max_len / num_segs as Real;
        let mut z = 0.0;
        for _ in 0..num_segs {
            let axis = crate::system::engine_stores::active_services()
                .client_random_value_real(0.0, 2.0 * std::f32::consts::PI);
            let seg = RopeSegment {
                start: Coord3D::new(0.0, 0.0, z),
                end: Coord3D::new(0.0, 0.0, z + each_len),
                wobble_axis_x: axis.p_cos(),
                wobble_axis_y: axis.p_sin(),
            };
            self.segments.push(seg);
            z += each_len;
        }
    }

    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    pub fn cur_len(&self) -> Real {
        self.cur_len
    }
}

impl Module for W3DRopeDraw {
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_drawable_bound_to_object(&mut self) {}
    fn on_delete(&mut self) {
        self.toss_segments();
    }
    fn get_module_name_key(&self) -> NameKeyType {
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("W3DRopeDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DRopeDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self._data.read().get_module_tag_name_key()
    }
    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self._data)
    }
}

fn draw_rope_with_scene_submission(
    draw: &mut W3DRopeDraw,
    transform_mtx: &Matrix3D,
    submission: Option<std::sync::Arc<dyn SceneSubmission>>,
) {
    if draw.segments.is_empty() {
        draw.build_segments();
    }

    if !draw.segments.is_empty() {
        let (_, _, translation) = transform_mtx.to_scale_rotation_translation();
        let deflection = draw.cur_wobble_phase.p_sin() * draw.wobble_amp;
        let mut start = Coord3D::new(
            translation.x,
            translation.y,
            translation.z + draw.cur_z_offset,
        );
        let each_len = draw.cur_len / draw.segments.len() as Real;
        for seg in &mut draw.segments {
            let end = Coord3D::new(
                translation.x + deflection * seg.wobble_axis_x,
                translation.y + deflection * seg.wobble_axis_y,
                start.z - each_len,
            );
            seg.start = start;
            seg.end = end;
            start = end;
        }

        while draw.segment_line_ids.len() < draw.segments.len() * 2 {
            draw.segment_line_ids.push(None);
        }

        for (i, seg) in draw.segments.iter().enumerate() {
            let start = game_engine::common::system::geometry::Coord3D::new(
                seg.start.x,
                seg.start.y,
                seg.start.z,
            );
            let end = game_engine::common::system::geometry::Coord3D::new(
                seg.end.x, seg.end.y, seg.end.z,
            );
            let lines = [(draw.width * 0.5, 1.0, i * 2), (draw.width, 0.5, i * 2 + 1)];
            for (width, opacity, slot) in lines {
                let desc = SceneLineDesc {
                    start,
                    end,
                    width,
                    color_r: draw.color.r as f32 / 255.0,
                    color_g: draw.color.g as f32 / 255.0,
                    color_b: draw.color.b as f32 / 255.0,
                    opacity,
                    texture_name: None,
                    tile_factor: 0.0,
                    scroll_rate: 0.0,
                    visible: true,
                };
                match draw.segment_line_ids[slot] {
                    None => {
                        if let Some(s) = submission.as_ref() {
                            draw.segment_line_ids[slot] = s.submit_line(0, &desc);
                            if draw.segment_line_ids[slot].is_some() {
                                draw.scene_line_submission = Some(std::sync::Arc::downgrade(s));
                            }
                        }
                    }
                    Some(id) => {
                        let line_submission = draw
                            .scene_line_submission
                            .as_ref()
                            .and_then(std::sync::Weak::upgrade)
                            .or_else(|| submission.clone());
                        if let Some(s) = line_submission {
                            s.update_line(id, &desc);
                        }
                    }
                }
            }
        }
    }

    draw.cur_wobble_phase += draw.wobble_rate;
    if draw.cur_wobble_phase > 2.0 * std::f32::consts::PI {
        draw.cur_wobble_phase -= 2.0 * std::f32::consts::PI;
    }

    draw.cur_z_offset += draw.cur_speed;
    draw.cur_speed += draw.accel;
    if draw.cur_speed > draw.max_speed {
        draw.cur_speed = draw.max_speed;
    } else if draw.cur_speed < -draw.max_speed {
        draw.cur_speed = -draw.max_speed;
    }
}

impl DrawModule for W3DRopeDraw {
    fn do_draw_module(
        &mut self,
        transform_mtx: &Matrix3D,
        _time: &crate::helpers::DrawTimeObservation,
    ) {
        draw_rope_with_scene_submission(
            self,
            transform_mtx,
            crate::helpers::active_scene_submission(),
        );
    }

    fn do_draw_module_for_owner(
        &mut self,
        transform_mtx: &Matrix3D,
        driver: Option<&crate::object::drawable::DrawableRenderOwner<'_>>,
        _time: &crate::helpers::DrawTimeObservation,
    ) {
        let submission = match driver.and_then(|driver| driver.visual_world_services()) {
            Some(services) => crate::lock_or_recover(services.scene_submission()).clone(),
            None => crate::helpers::active_scene_submission(),
        };
        draw_rope_with_scene_submission(self, transform_mtx, submission);
    }

    fn set_shadows_enabled(&mut self, enable: bool) {
        let _ = enable;
    }
    fn release_shadows(&mut self) {}
    fn allocate_shadows(&mut self) {}
    fn set_hidden(&mut self, hidden: bool) {
        let _ = hidden;
    }
    fn set_fully_obscured_by_shroud(&mut self, fully_obscured: bool) {
        let _ = fully_obscured;
    }
    fn react_to_transform_change(
        &mut self,
        _old_mtx: &Matrix3D,
        _old_pos: &Coord3D,
        _old_angle: Real,
    ) {
    }
    fn react_to_geometry_change(&mut self) {}

    fn get_rope_draw_interface(&self) -> Option<&dyn RopeDrawInterface> {
        Some(self)
    }

    fn get_rope_draw_interface_mut(&mut self) -> Option<&mut dyn RopeDrawInterface> {
        Some(self)
    }
}

impl RopeDrawInterface for W3DRopeDraw {
    fn init_rope_parms(
        &mut self,
        length: Real,
        width: Real,
        color: &RGBColor,
        wobble_len: Real,
        wobble_amp: Real,
        wobble_rate: Real,
    ) {
        self.max_len = length.max(1.0);
        self.cur_len = 0.0;
        self.width = width;
        self.color = *color;
        self.wobble_len = self.max_len.min(wobble_len);
        self.wobble_amp = wobble_amp;
        self.wobble_rate = wobble_rate;
        self.cur_z_offset = 0.0;
        self.toss_segments();
        self.build_segments();
    }

    fn set_rope_cur_len(&mut self, length: Real) {
        self.cur_len = length;
    }

    fn set_rope_speed(&mut self, cur_speed: Real, max_speed: Real, accel: Real) {
        self.cur_speed = cur_speed;
        self.max_speed = max_speed;
        self.accel = accel;
    }
}

use super::drawable_archive::DrawableContinuation;
use generals_presentation::drawable_state::{DrawableModuleState, RopeDrawState};

impl DrawableContinuation for W3DRopeDraw {
    fn capture(&self) -> Result<DrawableModuleState, String> {
        Ok(DrawableModuleState::Rope(RopeDrawState {
            cur_len: self.cur_len,
            max_len: self.max_len,
            width: self.width,
            cur_speed: self.cur_speed,
            max_speed: self.max_speed,
            accel: self.accel,
            wobble_len: self.wobble_len,
            wobble_amp: self.wobble_amp,
            wobble_rate: self.wobble_rate,
            cur_wobble_phase: self.cur_wobble_phase,
            cur_z_offset: self.cur_z_offset,
            color: [self.color.r, self.color.g, self.color.b],
        }))
    }

    fn restore(&mut self, state: &DrawableModuleState) -> Result<(), String> {
        let DrawableModuleState::Rope(state) = state else {
            return Err("expected rope continuation".to_owned());
        };
        self.cur_len = state.cur_len;
        self.max_len = state.max_len;
        self.width = state.width;
        self.cur_speed = state.cur_speed;
        self.max_speed = state.max_speed;
        self.accel = state.accel;
        self.wobble_len = state.wobble_len;
        self.wobble_amp = state.wobble_amp;
        self.wobble_rate = state.wobble_rate;
        self.cur_wobble_phase = state.cur_wobble_phase;
        self.cur_z_offset = state.cur_z_offset;
        let [r, g, b] = state.color;
        self.color = RGBColor::new(r, g, b);
        self.toss_segments();
        Ok(())
    }
}
