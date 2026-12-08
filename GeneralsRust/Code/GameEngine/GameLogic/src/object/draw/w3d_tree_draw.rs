//! W3DTreeDraw - Destructible tree rendering
//!
//! Port of C++ W3DTreeDraw.h
//! Reference: /GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/Module/W3DTreeDraw.h
//!
//! C++ parity note: `W3DTreeDraw` only registers terrain trees once. Tree
//! push/topple/sink behavior is owned by the terrain tree buffer path.

use super::draw_module::*;
use crate::common::*;
use crate::helpers::TheGameClient;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer, XferVersion};
use game_engine::common::thing::module::{Module, ModuleData, ModuleDataHandle, ModuleDataRead};
use generals_presentation::draw::{TerrainTreeAddRequest, TreeModuleData};
use std::any::Any;

#[derive(Debug, Clone)]
pub struct W3DTreeDrawModuleData {
    pub module_tag_name_key: NameKeyType,
    pub model_name: AsciiString,
    pub texture_name: AsciiString,

    // Push aside parameters
    pub frames_to_move_outward: u32,
    pub frames_to_move_inward: u32,
    pub max_outward_movement: Real,
    pub darkening: Real,

    // Topple parameters
    pub topple_fx: Option<AsciiString>,
    pub bounce_fx: Option<AsciiString>,
    pub stump_name: AsciiString,
    pub initial_velocity_percent: Real,
    pub initial_accel_percent: Real,
    pub bounce_velocity_percent: Real,
    pub minimum_topple_speed: Real,
    pub kill_when_toppled: bool,
    pub do_topple: bool,
    pub sink_frames: u32,
    pub sink_distance: Real,

    pub do_shadow: bool,
}

impl W3DTreeDrawModuleData {
    /// Freeze the fields used by the terrain tree buffer.
    pub fn terrain_parameters(&self) -> TreeModuleData {
        TreeModuleData {
            model_name: self.model_name.to_string(),
            texture_name: self.texture_name.to_string(),
            topple_fx: self.topple_fx.as_ref().map(|value| value.to_string()),
            bounce_fx: self.bounce_fx.as_ref().map(|value| value.to_string()),
            frames_to_move_outward: self.frames_to_move_outward,
            frames_to_move_inward: self.frames_to_move_inward,
            max_outward_movement: self.max_outward_movement,
            darkening: self.darkening,
            initial_velocity_percent: self.initial_velocity_percent,
            initial_accel_percent: self.initial_accel_percent,
            bounce_velocity_percent: self.bounce_velocity_percent,
            minimum_topple_speed: self.minimum_topple_speed,
            kill_when_toppled: self.kill_when_toppled,
            do_topple: self.do_topple,
            sink_frames: self.sink_frames,
            sink_distance: self.sink_distance,
            do_shadow: self.do_shadow,
        }
    }

    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            model_name: AsciiString::new(),
            texture_name: AsciiString::new(),
            // C++ defaults from W3DTreeDrawModuleData::W3DTreeDrawModuleData.
            frames_to_move_outward: 1,
            frames_to_move_inward: 1,
            max_outward_movement: 1.0,
            darkening: 0.0,
            topple_fx: None,
            bounce_fx: None,
            stump_name: AsciiString::new(),
            initial_velocity_percent: 0.2,
            initial_accel_percent: 0.01,
            bounce_velocity_percent: 0.3,
            minimum_topple_speed: 0.5,
            kill_when_toppled: true,
            do_topple: false,
            sink_frames: 10 * LOGICFRAMES_PER_SECOND,
            sink_distance: 20.0,
            do_shadow: false,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, W3D_TREE_DRAW_FIELDS)
    }
}

fn parse_field_value<'a>(tokens: &'a [&str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_model_name(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = INI::parse_ascii_string(parse_field_value(tokens)?)?;
    data.model_name = AsciiString::from(value.as_str());
    Ok(())
}

fn parse_texture_name(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = INI::parse_ascii_string(parse_field_value(tokens)?)?;
    data.texture_name = AsciiString::from(value.as_str());
    Ok(())
}

fn parse_move_outward_time(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.frames_to_move_outward = INI::parse_duration_unsigned_int(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_move_inward_time(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.frames_to_move_inward = INI::parse_duration_unsigned_int(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_move_outward_distance_factor(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.max_outward_movement = INI::parse_real(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_darkening_factor(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.darkening = INI::parse_real(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_topple_fx(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let name = INI::parse_ascii_string(parse_field_value(tokens)?)?;
    data.topple_fx = if name.is_empty() {
        None
    } else {
        Some(AsciiString::from(name.as_str()))
    };
    Ok(())
}

fn parse_bounce_fx(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let name = INI::parse_ascii_string(parse_field_value(tokens)?)?;
    data.bounce_fx = if name.is_empty() {
        None
    } else {
        Some(AsciiString::from(name.as_str()))
    };
    Ok(())
}

fn parse_stump_name(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = INI::parse_ascii_string(parse_field_value(tokens)?)?;
    data.stump_name = AsciiString::from(value.as_str());
    Ok(())
}

fn parse_kill_when_finished_toppling(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.kill_when_toppled = INI::parse_bool(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_do_topple(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.do_topple = INI::parse_bool(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_initial_velocity_percent(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.initial_velocity_percent = INI::parse_percent_to_real(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_initial_accel_percent(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.initial_accel_percent = INI::parse_percent_to_real(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_bounce_velocity_percent(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.bounce_velocity_percent = INI::parse_percent_to_real(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_minimum_topple_speed(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = INI::parse_real(parse_field_value(tokens)?)?;
    if value <= 0.0 {
        return Err(INIError::InvalidData);
    }
    data.minimum_topple_speed = value;
    Ok(())
}

fn parse_sink_distance(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = INI::parse_real(parse_field_value(tokens)?)?;
    if value <= 0.0 {
        return Err(INIError::InvalidData);
    }
    data.sink_distance = value;
    Ok(())
}

fn parse_sink_time(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.sink_frames = INI::parse_duration_unsigned_int(parse_field_value(tokens)?)?;
    Ok(())
}

fn parse_do_shadow(
    _ini: &mut INI,
    data: &mut W3DTreeDrawModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.do_shadow = INI::parse_bool(parse_field_value(tokens)?)?;
    Ok(())
}

const W3D_TREE_DRAW_FIELDS: &[FieldParse<W3DTreeDrawModuleData>] = &[
    FieldParse {
        token: "ModelName",
        parse: parse_model_name,
    },
    FieldParse {
        token: "TextureName",
        parse: parse_texture_name,
    },
    FieldParse {
        token: "MoveOutwardTime",
        parse: parse_move_outward_time,
    },
    FieldParse {
        token: "MoveInwardTime",
        parse: parse_move_inward_time,
    },
    FieldParse {
        token: "MoveOutwardDistanceFactor",
        parse: parse_move_outward_distance_factor,
    },
    FieldParse {
        token: "DarkeningFactor",
        parse: parse_darkening_factor,
    },
    FieldParse {
        token: "ToppleFX",
        parse: parse_topple_fx,
    },
    FieldParse {
        token: "BounceFX",
        parse: parse_bounce_fx,
    },
    FieldParse {
        token: "StumpName",
        parse: parse_stump_name,
    },
    FieldParse {
        token: "KillWhenFinishedToppling",
        parse: parse_kill_when_finished_toppling,
    },
    FieldParse {
        token: "DoTopple",
        parse: parse_do_topple,
    },
    FieldParse {
        token: "InitialVelocityPercent",
        parse: parse_initial_velocity_percent,
    },
    FieldParse {
        token: "InitialAccelPercent",
        parse: parse_initial_accel_percent,
    },
    FieldParse {
        token: "BounceVelocityPercent",
        parse: parse_bounce_velocity_percent,
    },
    FieldParse {
        token: "MinimumToppleSpeed",
        parse: parse_minimum_topple_speed,
    },
    FieldParse {
        token: "SinkDistance",
        parse: parse_sink_distance,
    },
    FieldParse {
        token: "SinkTime",
        parse: parse_sink_time,
    },
    FieldParse {
        token: "DoShadow",
        parse: parse_do_shadow,
    },
];

impl Default for W3DTreeDrawModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for W3DTreeDrawModuleData {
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

impl DrawModuleData for W3DTreeDrawModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Snapshotable for W3DTreeDrawModuleData {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum TreeRegistrationOwner {
    Compatibility,
    ReceivingTerrain,
}

pub struct W3DTreeDraw {
    data: ModuleDataHandle,
    drawable_id: u32,
    registration: Option<TreeRegistrationOwner>,
}

impl W3DTreeDraw {
    pub fn new(data: W3DTreeDrawModuleData) -> Self {
        Self::new_with_module_data(ModuleDataHandle::new(data))
    }
    pub fn new_with_module_data(data: ModuleDataHandle) -> Self {
        assert!(data.is::<W3DTreeDrawModuleData>());
        Self {
            data,
            drawable_id: 0,
            registration: None,
        }
    }

    pub fn bind_drawable_id(&mut self, drawable_id: u32) {
        self.drawable_id = drawable_id;
    }

    fn reset_runtime_state(&mut self) {
        self.registration = None;
    }

    fn unregister_tree(&mut self) {
        if self.registration.take() != Some(TreeRegistrationOwner::Compatibility)
            || self.drawable_id == INVALID_ID
        {
            return;
        }
        if let Some(client) = TheGameClient::get() {
            client.remove_tree(self.drawable_id);
        }
    }

    pub fn is_tree_added(&self) -> bool {
        self.registration.is_some()
    }

    /// C++ `W3DTreeDraw::reactToTransformChange` (W3DTreeDraw.cpp:107-129).
    /// The request uses the installed pose with no additional scale randomness.
    pub fn react_to_owned_transform(
        &mut self,
        drawable_id: u32,
        position: Coord3D,
        angle: Real,
        scale: Real,
    ) -> Option<TerrainTreeAddRequest> {
        if self.is_tree_added() || (position.x == 0.0 && position.y == 0.0) {
            return None;
        }
        self.registration = Some(TreeRegistrationOwner::ReceivingTerrain);
        let data = self.data.read();
        let parameters = data
            .as_any()
            .downcast_ref::<W3DTreeDrawModuleData>()
            .expect("W3DTreeDraw module data")
            .terrain_parameters();
        Some(TerrainTreeAddRequest {
            drawable_id,
            position,
            angle,
            scale,
            parameters,
        })
    }

    /// C++ `W3DTreeDraw::reactToTransformChange` (W3DTreeDraw.cpp:107-129).
    fn register_tree_at(&mut self, location: Coord3D, scale: Real, angle: Real) {
        if self.is_tree_added() {
            return;
        }
        if location.x == 0.0 && location.y == 0.0 {
            return;
        }
        let Some(client) = TheGameClient::get() else {
            return;
        };
        // C++ sets `m_treeAdded` before `addTree`.
        self.registration = Some(TreeRegistrationOwner::Compatibility);
        let data = self.data.read();
        let data = data.as_any().downcast_ref::<W3DTreeDrawModuleData>().expect("W3DTreeDraw module data");
        client.add_tree(self.drawable_id, &location, scale, angle, 0.0, data);
    }

    fn register_from_current_drawable(&mut self) {
        if self.is_tree_added() {
            return;
        }
        let Some(client) = TheGameClient::get() else {
            return;
        };
        let Some((location, angle, scale)) = client.drawable_pose_for_tree(self.drawable_id) else {
            return;
        };
        self.register_tree_at(location, scale, angle);
    }
}

impl Module for W3DTreeDraw {
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_drawable_bound_to_object(&mut self) {}
    fn on_delete(&mut self) {
        self.unregister_tree();
    }
    fn get_module_name_key(&self) -> NameKeyType {
        game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("W3DTreeDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DTreeDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }
    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}

impl DrawModule for W3DTreeDraw {
    fn do_draw_module(
        &mut self,
        transform_mtx: &Matrix3D,
        time: &crate::helpers::DrawTimeObservation,
    ) {
        // C++ `doDrawModule` returns immediately. If react never ran, register
        // from the drawable pose (`getScale` == instance scale). Do not use the
        // matrix basis scale; instance scale is no longer in that matrix.
        if self.is_tree_added() {
            return;
        }
        self.register_from_current_drawable();
        if self.is_tree_added() {
            return;
        }
        let (_, rotation, translation) = transform_mtx.to_scale_rotation_translation();
        let (_, _, angle) = rotation.to_euler(glam::EulerRot::XYZ);
        self.register_tree_at(translation, 1.0, angle);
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
        // C++ registers here so shrouded trees (no doDrawModule) still enter
        // `TheTerrainRenderObject->addTree` (W3DTreeDraw.cpp:107-129).
        self.register_from_current_drawable();
    }
    fn react_to_geometry_change(&mut self) {}
}

impl Snapshotable for W3DTreeDraw {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let _ = xfer;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        // C++ W3DTreeDraw::xfer: version 1, DrawModule::xfer, no module payload.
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
        // C++ parity: xfer has no payload for this module; runtime state should be
        // reconstructed from current world transform after load.
        self.reset_runtime_state();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructor_matches_cpp_module_defaults() {
        let data = W3DTreeDrawModuleData::new();

        assert_eq!(data.frames_to_move_inward, 1);
        assert_eq!(data.frames_to_move_outward, 1);
        assert_eq!(data.darkening, 0.0);
        assert_eq!(data.max_outward_movement, 1.0);
        assert_eq!(data.initial_velocity_percent, 0.2);
        assert_eq!(data.initial_accel_percent, 0.01);
        assert_eq!(data.bounce_velocity_percent, 0.3);
        assert_eq!(data.minimum_topple_speed, 0.5);
        assert_eq!(data.sink_frames, 10 * LOGICFRAMES_PER_SECOND);
        assert_eq!(data.sink_distance, 20.0);
        assert!(data.kill_when_toppled);
        assert!(!data.do_topple);
        assert!(!data.do_shadow);
    }

    #[test]
    fn hidden_shadow_shroud_and_geometry_hooks_are_noops() {
        let mut draw = W3DTreeDraw::new(W3DTreeDrawModuleData::new());
        draw.registration = Some(TreeRegistrationOwner::Compatibility);

        draw.set_hidden(true);
        draw.set_fully_obscured_by_shroud(true);
        draw.set_shadows_enabled(false);
        draw.react_to_geometry_change();

        assert!(draw.is_tree_added());
    }

    #[test]
    fn delete_clears_registration_state() {
        let mut draw = W3DTreeDraw::new(W3DTreeDrawModuleData::new());
        draw.registration = Some(TreeRegistrationOwner::Compatibility);

        draw.on_delete();

        assert!(!draw.is_tree_added());
    }

    #[test]
    fn react_to_transform_change_registers_shrouded_tree_without_draw() {
        // C++ W3DTreeDraw::reactToTransformChange (W3DTreeDraw.cpp:107-129)
        // is the addTree path. doDrawModule is a no-op, so shrouded trees
        // that never draw must still register.
        let client = TheGameClient::get().expect("game-client bridge");
        let drawable_id = 0x00EE_7001;
        let location = Coord3D::new(100.0, 200.0, 5.0);
        client.seed_drawable_pose_for_test(drawable_id, location, 0.5);

        let mut draw = W3DTreeDraw::new(W3DTreeDrawModuleData::new());
        draw.bind_drawable_id(drawable_id);
        draw.set_fully_obscured_by_shroud(true);
        draw.react_to_transform_change(&Matrix3D::IDENTITY, &Coord3D::ZERO, 0.0);

        assert!(draw.is_tree_added());
        let registered = client
            .get_registered_tree(drawable_id)
            .expect("shrouded tree must register from reactToTransformChange");
        assert_eq!(registered.location, location);
        assert_eq!(registered.angle, 0.5);
        client.remove_tree(drawable_id);
    }

    #[test]
    fn react_at_origin_does_not_register_like_cpp() {
        // C++ W3DTreeDraw.cpp:115-117 skips x==0 && y==0 and leaves m_treeAdded false.
        let client = TheGameClient::get().expect("game-client bridge");
        let drawable_id = 0x00EE_7002;
        client.seed_drawable_pose_for_test(drawable_id, Coord3D::new(0.0, 0.0, 5.0), 0.0);

        let mut draw = W3DTreeDraw::new(W3DTreeDrawModuleData::new());
        draw.bind_drawable_id(drawable_id);
        draw.react_to_transform_change(&Matrix3D::IDENTITY, &Coord3D::ZERO, 0.0);

        assert!(!draw.is_tree_added());
        assert!(client.get_registered_tree(drawable_id).is_none());
    }

    #[test]
    fn do_draw_module_still_registers_if_react_never_fired() {
        let client = TheGameClient::get().expect("game-client bridge");
        let drawable_id = 0x00EE_7003;
        let mut draw = W3DTreeDraw::new(W3DTreeDrawModuleData::new());
        draw.bind_drawable_id(drawable_id);

        let transform = Matrix3D::from_translation(glam::Vec3::new(11.0, 22.0, 3.0));
        draw.do_draw_module(
            &transform,
            &crate::helpers::DrawTimeObservation::new(None, false, false, true),
        );

        assert!(draw.is_tree_added());
        assert!(client.get_registered_tree(drawable_id).is_some());
        client.remove_tree(drawable_id);
    }
}
