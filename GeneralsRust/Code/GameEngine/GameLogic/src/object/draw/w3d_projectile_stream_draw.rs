//! W3DProjectileStreamDraw - Projectile stream rendering
//!
//! Port of C++ W3DProjectileStreamDraw.h/cpp
//! Reference: /GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/Module/W3DProjectileStreamDraw.h

use super::draw_module::*;
use crate::common::*;
use crate::helpers::TheGameClient;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::Module;
use std::any::Any;

pub use game_engine::common::thing::draw_module_data::W3DProjectileStreamDrawModuleData;

pub struct W3DProjectileStreamDraw {
    data: game_engine::common::thing::module::ModuleDataHandle,
    cached_lines: Vec<Vec<Coord3D>>,
    owner_id: Option<ObjectID>,
}

impl W3DProjectileStreamDraw {
    pub fn new(data: W3DProjectileStreamDrawModuleData) -> Self {
        Self::new_with_module_data(game_engine::common::thing::module::ModuleDataHandle::new(
            data,
        ))
    }

    pub fn new_with_module_data(
        data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        Self {
            data,
            cached_lines: Vec::new(),
            owner_id: None,
        }
    }

    pub fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.owner_id = Some(owner_id);
    }

    pub fn owner_id(&self) -> Option<ObjectID> {
        self.owner_id
    }

    pub fn cached_lines(&self) -> &[Vec<Coord3D>] {
        &self.cached_lines
    }

    fn sync_client_projectile_stream(&self, lines: Vec<Vec<Coord3D>>) {
        let Some(owner_id) = self.owner_id else {
            return;
        };

        if let Some(client) = TheGameClient::get() {
            let (texture, width, tile_factor, scroll_rate) = {
                let guard = self.data.read();
                let Some(data) = guard
                    .as_any()
                    .downcast_ref::<W3DProjectileStreamDrawModuleData>()
                else {
                    return;
                };
                (
                    data.texture_name.clone(),
                    data.width,
                    data.tile_factor,
                    data.scroll_rate,
                )
            };
            client.set_drawable_projectile_stream(
                owner_id,
                lines,
                texture,
                width,
                tile_factor,
                scroll_rate,
            );
        }
    }
}

/// W3DProjectileStreamDraw.cpp:115–159. Cap the ordered points first, so
/// holes count toward MaxSegments. Never bridge a hole or draw a singleton.
pub(crate) fn stream_lines(points: &[Coord3D], max_segments: i32) -> Vec<Vec<Coord3D>> {
    let start = if max_segments > 0 {
        points.len().saturating_sub(max_segments as usize)
    } else {
        0
    };
    points[start..]
        .split(|p| *p == Coord3D::ZERO)
        .filter(|run| run.len() > 1)
        .map(<[_]>::to_vec)
        .collect()
}

impl Module for W3DProjectileStreamDraw {
    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_drawable_bound_to_object(&mut self) {}
    fn on_delete(&mut self) {}
    fn get_module_name_key(&self) -> NameKeyType {
        NameKeyGenerator::name_to_key("W3DProjectileStreamDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DProjectileStreamDraw")
    }
    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }
    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.data)
    }
}

impl DrawModule for W3DProjectileStreamDraw {
    fn bind_owner_id(&mut self, owner_id: ObjectID) {
        W3DProjectileStreamDraw::bind_owner_id(self, owner_id);
    }

    fn do_draw_module(
        &mut self,
        _transform_mtx: &Matrix3D,
        _time: &crate::helpers::DrawTimeObservation,
    ) {
        let Some(owner_id) = self.owner_id else {
            return;
        };

        let Some(object) = crate::helpers::TheGameLogic::find_object_by_id(owner_id) else {
            return;
        };
        let Ok(obj_guard) = object.try_read() else {
            return;
        };
        let Some(module) = obj_guard.find_update_module("ProjectileStreamUpdate") else {
            return;
        };
        drop(obj_guard);
        let Some(Some(points)) = module.try_with_module(|module| {
            let stream = module.get_projectile_stream_draw_interface()?;
            Some(
                stream
                    .projectile_stream_points()
                    .into_iter()
                    .map(Coord3D::from_array)
                    .collect::<Vec<_>>(),
            )
        }) else {
            return;
        };
        let max_segments = {
            let guard = self.data.read();
            let Some(data) = guard
                .as_any()
                .downcast_ref::<W3DProjectileStreamDrawModuleData>()
            else {
                return;
            };
            data.max_segments
        };
        let lines = stream_lines(&points, max_segments);
        self.cached_lines = lines.clone();
        self.sync_client_projectile_stream(lines);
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
        if fully_obscured {
            self.sync_client_projectile_stream(Vec::new());
        } else {
            self.sync_client_projectile_stream(self.cached_lines.clone());
        }
    }
    fn react_to_transform_change(
        &mut self,
        _old_mtx: &Matrix3D,
        _old_pos: &Coord3D,
        _old_angle: Real,
    ) {
    }
    fn react_to_geometry_change(&mut self) {}
}
