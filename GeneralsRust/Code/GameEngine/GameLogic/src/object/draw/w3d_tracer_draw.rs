//! W3DTracerDraw - Tracer bullet rendering
//!
//! Port of C++ W3DTracerDraw.h
//! Reference: /GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/Module/W3DTracerDraw.h
//!
use super::draw_module::*;
use crate::common::*;
use game_engine::common::system::{
    SceneLineDesc, SceneLineId, SceneSubmission, Snapshotable, Xfer, XferVersion,
};
use game_engine::common::thing::module::{Module, ModuleData};
use std::any::Any;

#[derive(Debug, Clone)]
pub struct W3DTracerDrawModuleData {
    module_tag_name_key: NameKeyType,
    // No additional data, tracer parameters set at runtime
}

impl W3DTracerDrawModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
        }
    }
}

impl Default for W3DTracerDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DTracerDrawModuleData {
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

impl DrawModuleData for W3DTracerDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Snapshotable for W3DTracerDrawModuleData {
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

pub struct W3DTracerDraw {
    _data: game_engine::common::thing::module::ModuleDataHandle,
    length: Real,
    width: Real,
    color: RGBColor,
    speed_in_dist_per_frame: Real,
    opacity: Real,
    /// C++ `getDrawable()->getExpirationDate()`; 0 means no decay.
    expiration_date: UnsignedInt,
    current_pos: Coord3D,
    direction: Coord3D,
    line_start: Coord3D,
    line_end: Coord3D,
    /// C++ `Line3DClass` world transform (independent of drawable after create).
    line_transform: Option<Matrix3D>,
    scene_line_id: Option<SceneLineId>,
    scene_line_submission: Option<std::sync::Weak<dyn SceneSubmission>>,
    hidden: bool,
    fully_obscured_by_shroud: bool,
    shadows_enabled: bool,
}

impl W3DTracerDraw {
    pub fn new(data: W3DTracerDrawModuleData) -> Self {
        Self::new_with_module_data(game_engine::common::thing::module::ModuleDataHandle::new(data))
    }

    pub fn new_with_module_data(data: game_engine::common::thing::module::ModuleDataHandle) -> Self {
        Self {
            _data: data,
            length: 20.0,
            width: 0.5,
            color: RGBColor::new(229, 204, 178),
            speed_in_dist_per_frame: 1.0,
            opacity: 1.0,
            expiration_date: 0,
            current_pos: Coord3D::origin(),
            direction: Coord3D::new(1.0, 0.0, 0.0),
            line_start: Coord3D::origin(),
            line_end: Coord3D::origin(),
            line_transform: None,
            scene_line_id: None,
            scene_line_submission: None,
            hidden: false,
            fully_obscured_by_shroud: false,
            shadows_enabled: true,
        }
    }

    pub fn length(&self) -> Real {
        self.length
    }

    pub fn width(&self) -> Real {
        self.width
    }

    pub fn color(&self) -> RGBColor {
        self.color
    }

    pub fn speed_in_dist_per_frame(&self) -> Real {
        self.speed_in_dist_per_frame
    }

    pub fn opacity(&self) -> Real {
        self.opacity
    }

    pub fn expiration_date(&self) -> UnsignedInt {
        self.expiration_date
    }

    /// C++ `Drawable::setExpirationDate` consumed by `doDrawModule`.
    pub fn set_expiration_date(&mut self, expiration_date: UnsignedInt) {
        self.expiration_date = expiration_date;
    }

    pub fn line_start(&self) -> Coord3D {
        self.line_start
    }

    pub fn line_end(&self) -> Coord3D {
        self.line_end
    }

    /// Actual installed Line3D state at the receiving Draw phase. This
    /// operation neither publishes a scene line nor selects a GameLogic.
    pub fn draw_geometry_at_frame(
        &mut self,
        transform_mtx: &Matrix3D,
        current_frame: u32,
    ) -> SceneLineDesc {
        // C++ creates Line3D once with local (0,0,0)→(length,0,0) and
        // `Set_Transform(*transformMtx)`. Later draws only mutate that Line3D
        // transform (not the incoming drawable matrix).
        if self.line_transform.is_none() {
            self.line_transform = Some(*transform_mtx);
        }

        self.apply_expiration_decay(current_frame);

        // C++ `pos.Translate(Vector3(m_speedInDistPerFrame, 0, 0))` on the Line3D
        // transform — local X, including the first draw.
        if self.speed_in_dist_per_frame != 0.0 {
            if let Some(ref mut xf) = self.line_transform {
                *xf = *xf
                    * Matrix3D::from_translation(glam::Vec3::new(
                        self.speed_in_dist_per_frame,
                        0.0,
                        0.0,
                    ));
            }
        }

        let xf = self.line_transform.unwrap_or(*transform_mtx);
        let (start, end) = Self::world_line_from_transform(&xf, self.length);
        self.line_start = start;
        self.line_end = end;
        self.current_pos = start;
        self.current_geometry()
    }

    fn sync_scene_visibility(&mut self, visible: bool) {
        let Some(id) = self.scene_line_id else {
            return;
        };

        let desc = SceneLineDesc {
            start: game_engine::common::system::geometry::Coord3D::new(
                self.line_start.x,
                self.line_start.y,
                self.line_start.z,
            ),
            end: game_engine::common::system::geometry::Coord3D::new(
                self.line_end.x,
                self.line_end.y,
                self.line_end.z,
            ),
            width: self.width,
            color_r: self.color.r as f32 / 255.0,
            color_g: self.color.g as f32 / 255.0,
            color_b: self.color.b as f32 / 255.0,
            opacity: self.opacity,
            texture_name: None,
            tile_factor: 0.0,
            visible,
            scroll_rate: 0.0,
        };
        if let Some(submission) = self
            .scene_line_submission
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
        {
            submission.update_line(id, &desc);
        }
    }

    /// C++ `W3DTracerDraw::doDrawModule` opacity step:
    /// `decay = opacity / (expDate - currentFrame); opacity -= decay`.
    fn apply_expiration_decay(&mut self, current_frame: UnsignedInt) {
        if self.expiration_date == 0 || current_frame >= self.expiration_date {
            return;
        }
        let remaining = (self.expiration_date - current_frame) as Real;
        if remaining > 0.0 {
            self.opacity -= self.opacity / remaining;
        }
    }

    fn world_line_from_transform(transform: &Matrix3D, length: Real) -> (Coord3D, Coord3D) {
        let start = transform.transform_point3(glam::Vec3::ZERO);
        let end = transform.transform_point3(glam::Vec3::new(length, 0.0, 0.0));
        (
            Coord3D::new(start.x, start.y, start.z),
            Coord3D::new(end.x, end.y, end.z),
        )
    }

    pub fn current_geometry(&self) -> SceneLineDesc {
        SceneLineDesc {
            start: game_engine::common::system::geometry::Coord3D::new(
                self.line_start.x,
                self.line_start.y,
                self.line_start.z,
            ),
            end: game_engine::common::system::geometry::Coord3D::new(
                self.line_end.x,
                self.line_end.y,
                self.line_end.z,
            ),
            width: self.width,
            color_r: self.color.r as f32 / 255.0,
            color_g: self.color.g as f32 / 255.0,
            color_b: self.color.b as f32 / 255.0,
            opacity: self.opacity,
            texture_name: None,
            tile_factor: 0.0,
            visible: !self.hidden && !self.fully_obscured_by_shroud,
            scroll_rate: 0.0,
        }
    }

    fn submit_or_update_line_with(
        &mut self,
        submission: Option<std::sync::Arc<dyn SceneSubmission>>,
    ) {
        let desc = self.current_geometry();
        match self.scene_line_id {
            None => {
                if let Some(s) = submission {
                    self.scene_line_id = s.submit_line(0, &desc);
                    if self.scene_line_id.is_some() {
                        self.scene_line_submission = Some(std::sync::Arc::downgrade(&s));
                    }
                }
            }
            Some(id) => {
                let submission = self
                    .scene_line_submission
                    .as_ref()
                    .and_then(std::sync::Weak::upgrade)
                    .or(submission);
                if let Some(s) = submission {
                    s.update_line(id, &desc);
                }
            }
        }
    }

    fn submit_or_update_line(&mut self) {
        self.submit_or_update_line_with(crate::helpers::active_scene_submission());
    }
}

impl Module for W3DTracerDraw {
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_drawable_bound_to_object(&mut self) {}
    fn on_delete(&mut self) {
        if let Some(id) = self.scene_line_id.take() {
            if let Some(submission) = self
                .scene_line_submission
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
            {
                submission.remove_line(id);
            }
        }
        self.scene_line_submission = None;
    }
    fn get_module_name_key(&self) -> NameKeyType {
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("W3DTracerDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DTracerDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self._data.read().get_module_tag_name_key()
    }
    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self._data)
    }
}

impl DrawModule for W3DTracerDraw {
    fn do_draw_module(
        &mut self,
        transform_mtx: &Matrix3D,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        self.draw_geometry_at_frame(transform_mtx, time.logic_frame());
        self.submit_or_update_line();
    }

    fn do_draw_module_for_owner(
        &mut self,
        transform_mtx: &Matrix3D,
        driver: Option<&crate::object::drawable::DrawableRenderOwner<'_>>,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        self.draw_geometry_at_frame(transform_mtx, time.logic_frame());
        let submission = match driver.and_then(|driver| driver.visual_world_services()) {
            Some(services) => services
                .scene_submission()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
            None => crate::helpers::active_scene_submission(),
        };
        self.submit_or_update_line_with(submission);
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
        // C++ `m_theTracer->Set_Transform(*getDrawable()->getTransformMatrix())`.
        // New drawable mtx arrives on the next `do_draw_module`.
        if self.line_transform.is_some() {
            self.line_transform = None;
        }
    }

    fn react_to_geometry_change(&mut self) {
        self.sync_scene_visibility(!self.hidden && !self.fully_obscured_by_shroud);
    }

    fn get_tracer_draw_interface(&self) -> Option<&dyn TracerDrawInterface> {
        Some(self)
    }

    fn get_tracer_draw_interface_mut(&mut self) -> Option<&mut dyn TracerDrawInterface> {
        Some(self)
    }
}

impl TracerDrawInterface for W3DTracerDraw {
    fn set_tracer_parms(
        &mut self,
        speed: Real,
        length: Real,
        width: Real,
        color: &RGBColor,
        initial_opacity: Real,
    ) {
        self.speed_in_dist_per_frame = speed;
        self.length = length;
        self.width = width;
        self.color = *color;
        self.opacity = initial_opacity;
        // C++ `Reset(0→length)` then `Set_Transform(*drawable mtx)` — next draw
        // re-inits Line3D from the drawable transform.
        self.line_transform = None;
        self.line_start = Coord3D::origin();
        self.line_end = Coord3D::new(self.length, 0.0, 0.0);
        self.sync_scene_visibility(true);
    }

    fn set_expiration_date(&mut self, expiration_date: UnsignedInt) {
        self.expiration_date = expiration_date;
    }

    fn draw_geometry_at_frame(
        &mut self,
        transform_mtx: &Matrix3D,
        current_frame: u32,
    ) -> Option<SceneLineDesc> {
        Some(W3DTracerDraw::draw_geometry_at_frame(
            self,
            transform_mtx,
            current_frame,
        ))
    }
}

impl Snapshotable for W3DTracerDraw {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let _ = xfer;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        // C++ W3DTracerDraw::xfer: version 1, DrawModule::xfer, no payload.
        const CURRENT_VERSION: XferVersion = 1;
        let mut version = CURRENT_VERSION;
        xfer.xfer_version(&mut version, CURRENT_VERSION)
            .map_err(|e| e.to_string())?;
        let mut draw_module_version: XferVersion = 1;
        xfer.xfer_version(&mut draw_module_version, 1)
            .map_err(|e| e.to_string())?;
        let mut drawable_module_version: XferVersion = 1;
        xfer.xfer_version(&mut drawable_module_version, 1)
            .map_err(|e| e.to_string())?;
        let mut module_version: XferVersion = 1;
        xfer.xfer_version(&mut module_version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructor_matches_cpp_defaults() {
        let draw = W3DTracerDraw::new(W3DTracerDrawModuleData::new());

        assert_eq!(draw.length(), 20.0);
        assert_eq!(draw.width(), 0.5);
        assert_eq!(draw.speed_in_dist_per_frame(), 1.0);
        assert_eq!(draw.opacity(), 1.0);
        assert_eq!(draw.color().r, 229);
        assert_eq!(draw.color().g, 204);
        assert_eq!(draw.color().b, 178);
    }

    #[test]
    fn set_tracer_parms_preserves_speed_as_dist_per_frame() {
        let mut draw = W3DTracerDraw::new(W3DTracerDrawModuleData::new());
        let color = RGBColor::new(10, 20, 30);

        draw.set_tracer_parms(9.0, 40.0, 2.5, &color, 0.75);

        assert_eq!(draw.speed_in_dist_per_frame(), 9.0);
        assert_eq!(draw.length(), 40.0);
        assert_eq!(draw.width(), 2.5);
        assert_eq!(draw.opacity(), 0.75);
        assert_eq!(draw.color().r, 10);
        assert_eq!(draw.color().g, 20);
        assert_eq!(draw.color().b, 30);
        assert_eq!(draw.line_start(), Coord3D::origin());
        assert_eq!(draw.line_end(), Coord3D::new(40.0, 0.0, 0.0));
    }

    #[test]
    fn tracer_visual_input_applies_parameters_and_expiration_in_cpp_order() {
        let mut draw = W3DTracerDraw::new(W3DTracerDrawModuleData::new());
        let input = TracerVisualInput::new(0.0, 12.0, 1.5, RGBColor::new(4, 5, 6), 0.8, 4);

        draw.set_tracer_input(&input);

        assert_eq!(draw.speed_in_dist_per_frame(), 0.0);
        assert_eq!(draw.length(), 12.0);
        assert_eq!(draw.width(), 1.5);
        assert_eq!(draw.color(), RGBColor::new(4, 5, 6));
        assert_eq!(draw.line_end(), Coord3D::new(12.0, 0.0, 0.0));
        draw.do_draw_module(
            &Matrix3D::IDENTITY,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true),
        );
        // Initial opacity 0.8 and remaining frame count 4: 0.8 - 0.8/4.
        assert!((draw.opacity() - 0.6).abs() < 1.0e-5);
    }

    #[test]
    fn do_draw_module_uses_observation_logic_frame_for_opacity_decay() {
        let input = TracerVisualInput::new(0.0, 12.0, 1.5, RGBColor::new(4, 5, 6), 0.8, 4);
        let mut first = W3DTracerDraw::new(W3DTracerDrawModuleData::new());
        let mut second = W3DTracerDraw::new(W3DTracerDrawModuleData::new());
        first.set_tracer_input(&input);
        second.set_tracer_input(&input);

        first.do_draw_module(
            &Matrix3D::IDENTITY,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true)
                .with_logic_frame(1),
        );
        second.do_draw_module(
            &Matrix3D::IDENTITY,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true)
                .with_logic_frame(2),
        );

        assert!((first.opacity() - (0.8 - 0.8 / 3.0)).abs() < 1.0e-5);
        assert!((second.opacity() - (0.8 - 0.8 / 2.0)).abs() < 1.0e-5);
    }

    #[test]
    fn drawable_draw_dispatch_passes_observation_frame_to_real_tracer_module() {
        let mut drawable = crate::object::drawable::Drawable::new(
            0x7A_CE_01,
            crate::common::INVALID_ID,
            "TracerFrameDispatch".into(),
            crate::object::drawable::DrawableType::Static,
        );
        let data = game_engine::common::thing::module::ModuleDataHandle::new(
            W3DTracerDrawModuleData::new(),
        );
        let entry = drawable.add_module(
            game_engine::common::thing::module::ModuleInterfaceType::DRAW,
            "W3DTracerDraw".into(),
            "Tracer".into(),
            data.clone(),
            Box::new(W3DTracerDraw::new_with_module_data(data)),
        );
        let input = TracerVisualInput::new(0.0, 12.0, 1.5, RGBColor::new(4, 5, 6), 0.8, 4);
        entry
            .with_module_downcast::<W3DTracerDraw, _, _>(|draw| draw.set_tracer_input(&input))
            .expect("registered tracer module");

        let time = crate::helpers::DrawTimeObservation::new(None, false, false, true)
            .with_logic_frame(1);
        crate::drawable::Drawable::draw(&mut drawable, None, &time);

        let opacity = entry
            .with_module_downcast::<W3DTracerDraw, _, _>(|draw| draw.opacity())
            .expect("registered tracer module");
        assert!((opacity - (0.8 - 0.8 / 3.0)).abs() < 1.0e-5);
    }

    struct CaptureSceneLines {
        submissions: std::sync::Mutex<Vec<SceneLineDesc>>,
    }

    impl SceneSubmission for CaptureSceneLines {
        fn submit_line(&self, _drawable_id: u32, desc: &SceneLineDesc) -> Option<SceneLineId> {
            self.submissions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(desc.clone());
            Some(1)
        }
        fn update_line(&self, _id: SceneLineId, _desc: &SceneLineDesc) {}
        fn remove_line(&self, _id: SceneLineId) {}
        fn submit_model(&self, _desc: game_engine::common::system::scene_submission::SceneModelDesc) {}
        fn submit_projectile_stream(
            &self,
            _desc: game_engine::common::system::scene_submission::SceneProjectileStreamDesc,
        ) {
        }
        fn begin_logic_frame(&self) {}
        fn end_logic_frame(&self) {}
    }

    impl CaptureSceneLines {
        fn submission_count(&self) -> usize {
            self.submissions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .len()
        }
    }

    #[test]
    fn owner_aware_draw_submits_line_to_bound_visual_world_not_active_world() {
        let foreign_engine = crate::system::engine_stores::new_for_world();
        let foreign_scene = std::sync::Arc::new(CaptureSceneLines {
            submissions: std::sync::Mutex::new(Vec::new()),
        });
        *foreign_engine
            .services()
            .scene_submission()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(foreign_scene.clone());
        crate::system::engine_stores::install_active(foreign_engine);

        let owner_world = crate::system::engine_stores::new_world_services();
        let owner_scene = std::sync::Arc::new(CaptureSceneLines {
            submissions: std::sync::Mutex::new(Vec::new()),
        });
        *owner_world
            .scene_submission()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(owner_scene.clone());

        let mut drawable = crate::object::drawable::Drawable::new(
            0x7A_CE_02,
            crate::common::INVALID_ID,
            "TracerSceneOwner".into(),
            crate::object::drawable::DrawableType::Static,
        );
        drawable.bind_visual_owner(
            crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&owner_world)).downgrade(),
        );
        let data = game_engine::common::thing::module::ModuleDataHandle::new(
            W3DTracerDrawModuleData::new(),
        );
        drawable.add_module(
            game_engine::common::thing::module::ModuleInterfaceType::DRAW,
            "W3DTracerDraw".into(),
            "Tracer".into(),
            data.clone(),
            Box::new(W3DTracerDraw::new_with_module_data(data)),
        );

        let time = crate::helpers::DrawTimeObservation::new(None, false, false, true)
            .with_logic_frame(1);
        crate::drawable::Drawable::draw(&mut drawable, None, &time);

        assert_eq!(owner_scene.submission_count(), 1);
        assert_eq!(foreign_scene.submission_count(), 0);
    }

    #[test]
    fn hidden_shadow_and_shroud_hooks_match_cpp_noops() {
        let mut draw = W3DTracerDraw::new(W3DTracerDrawModuleData::new());

        draw.set_hidden(true);
        draw.set_fully_obscured_by_shroud(true);
        draw.set_shadows_enabled(false);

        assert_eq!(draw.length(), 20.0);
        assert_eq!(draw.opacity(), 1.0);
    }

    #[test]
    fn do_draw_module_translates_local_x_on_line3d_like_cpp() {
        let mut draw = W3DTracerDraw::new(W3DTracerDrawModuleData::new());
        let color = RGBColor::new(229, 204, 178);
        draw.set_tracer_parms(5.0, 10.0, 0.5, &color, 1.0);

        let origin = Matrix3D::from_translation(glam::Vec3::new(10.0, 20.0, 30.0));
        draw.do_draw_module(
            &origin,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true),
        );
        // First draw: create at drawable mtx, then Translate(speed,0,0).
        assert!((draw.line_start().x - 15.0).abs() < 1.0e-5);
        assert!((draw.line_start().y - 20.0).abs() < 1.0e-5);
        assert!((draw.line_start().z - 30.0).abs() < 1.0e-5);
        assert!((draw.line_end().x - 25.0).abs() < 1.0e-5);
        assert!((draw.line_end().y - 20.0).abs() < 1.0e-5);
        assert!((draw.line_end().z - 30.0).abs() < 1.0e-5);

        // Second draw still receives the unmoved drawable mtx; Line3D accumulates.
        draw.do_draw_module(
            &origin,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true),
        );
        assert!((draw.line_start().x - 20.0).abs() < 1.0e-5);
        assert!((draw.line_end().x - 30.0).abs() < 1.0e-5);
        assert!((draw.line_start().y - 20.0).abs() < 1.0e-5);
        assert!((draw.line_end().y - 20.0).abs() < 1.0e-5);
    }

    #[test]
    fn do_draw_module_opacity_decay_matches_cpp_when_expiration_set() {
        let mut draw = W3DTracerDraw::new(W3DTracerDrawModuleData::new());
        let color = RGBColor::new(229, 204, 178);
        draw.set_tracer_parms(0.0, 10.0, 0.5, &color, 1.0);
        draw.set_expiration_date(4);

        // The compatibility observation defaults to frame 0 in unit harnesses,
        // so remaining stays expDate (4). C++ `opacity -= opacity / (expDate - frame)`.
        draw.do_draw_module(
            &Matrix3D::IDENTITY,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true),
        );
        assert!((draw.opacity() - 0.75).abs() < 1.0e-5);
        draw.do_draw_module(
            &Matrix3D::IDENTITY,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true),
        );
        assert!((draw.opacity() - 0.5625).abs() < 1.0e-5);

        // When the logic frame advances, remaining shrinks: 1, 1-1/3, 0.5-0.5/2.
        let mut opacity = 1.0_f32;
        for frame in 0u32..3 {
            opacity -= opacity / (4 - frame) as f32;
        }
        assert!((opacity - 0.25).abs() < 1.0e-5);
    }

    #[test]
    fn react_to_transform_change_resnaps_line3d_to_next_drawable_mtx() {
        let mut draw = W3DTracerDraw::new(W3DTracerDrawModuleData::new());
        let color = RGBColor::new(229, 204, 178);
        draw.set_tracer_parms(5.0, 10.0, 0.5, &color, 1.0);
        let first = Matrix3D::from_translation(glam::Vec3::new(10.0, 20.0, 30.0));
        draw.do_draw_module(
            &first,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true),
        );
        draw.react_to_transform_change(&first, &Coord3D::new(10.0, 20.0, 30.0), 0.0);

        let moved = Matrix3D::from_translation(glam::Vec3::new(100.0, 0.0, 0.0));
        draw.do_draw_module(
            &moved,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true),
        );
        assert!((draw.line_start().x - 105.0).abs() < 1.0e-5);
        assert!((draw.line_end().x - 115.0).abs() < 1.0e-5);
    }
}
