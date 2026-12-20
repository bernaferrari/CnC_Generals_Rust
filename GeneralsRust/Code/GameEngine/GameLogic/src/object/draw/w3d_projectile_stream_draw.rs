//! W3DProjectileStreamDraw - Projectile stream rendering
//!
//! Port of C++ W3DProjectileStreamDraw.h/cpp
//! Reference: /GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/Module/W3DProjectileStreamDraw.h

use super::draw_module::*;
use crate::common::*;
use crate::helpers::TheGameClient;
use crate::object::behavior::projectile_stream_update::MAX_PROJECTILE_STREAM;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, ModuleData};
use std::any::Any;

pub use game_engine::common::thing::draw_module_data::W3DProjectileStreamDrawModuleData;


pub struct W3DProjectileStreamDraw {
    data: game_engine::common::thing::module::ModuleDataHandle,
    cached_lines: Vec<Vec<Coord3D>>,
    owner_id: Option<ObjectID>,
}

impl W3DProjectileStreamDraw {
    pub fn new(data: W3DProjectileStreamDrawModuleData) -> Self {
        Self::new_with_module_data(game_engine::common::thing::module::ModuleDataHandle::new(data))
    }

    pub fn new_with_module_data(data: game_engine::common::thing::module::ModuleDataHandle) -> Self {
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
                let data = guard.as_any().downcast_ref::<W3DProjectileStreamDrawModuleData>()
                    .expect("W3DProjectileStreamDraw module data");
                (data.texture_name.clone(), data.width, data.tile_factor, data.scroll_rate)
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

    fn build_lines_from_points(&self, points: &[Coord3D]) -> Vec<Vec<Coord3D>> {
        let mut lines = Vec::new();
        let mut staging: Vec<Coord3D> = Vec::with_capacity(MAX_PROJECTILE_STREAM);
        let zero = Coord3D::origin();

        let mut current = 0usize;
        while current < points.len() {
            while current < points.len() && points[current] != zero {
                staging.push(points[current]);
                current += 1;
            }

            if staging.len() > 1 {
                lines.push(staging.clone());
            }

            current += 1;
            staging.clear();
        }

        lines
    }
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
        time: &crate::helpers::DrawTimeObservation,
    ) {
        let Some(owner_id) = self.owner_id else {
            return;
        };

        let Some(object) = crate::helpers::TheGameLogic::find_object_by_id(owner_id) else {
            return;
        };
        let Ok(obj_guard) = object.read() else {
            return;
        };

        let mut update: Option<Vec<crate::common::Coord3D>> = None;
        if let Some(module) = obj_guard.find_update_module("ProjectileStreamUpdate") {
            module.with_module(|module| {
                if let Some(stream) = module.get_projectile_stream_draw_interface() {
                    update = Some(
                        stream
                            .projectile_stream_points()
                            .into_iter()
                            .map(crate::common::Coord3D::from_array)
                            .collect(),
                    );
                }
            });
        }

        let Some(points) = update else {
            return;
        };

        let mut points = points;
        let max_segments = self.data.read().as_any()
            .downcast_ref::<W3DProjectileStreamDrawModuleData>()
            .expect("W3DProjectileStreamDraw module data").max_segments;
        if max_segments > 0 && points.len() > max_segments as usize {
            points = points[points.len() - max_segments as usize..].to_vec();
        }

        let lines = self.build_lines_from_points(&points);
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


#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: Real, y: Real, z: Real) -> Coord3D {
        Coord3D::new(x, y, z)
    }

    #[test]
    fn module_name_key_is_projectile_stream_draw() {
        let draw = W3DProjectileStreamDraw::new(W3DProjectileStreamDrawModuleData::new());
        assert_eq!(
            draw.get_module_name_key(),
            NameKeyGenerator::name_to_key("W3DProjectileStreamDraw")
        );
    }

    #[test]
    fn bind_owner_id_sets_owner() {
        let mut draw = W3DProjectileStreamDraw::new(W3DProjectileStreamDrawModuleData::new());
        draw.bind_owner_id(42);
        assert_eq!(draw.owner_id(), Some(42));
    }

    #[test]
    fn build_lines_splits_on_zero_and_skips_single_points() {
        let draw = W3DProjectileStreamDraw::new(W3DProjectileStreamDrawModuleData::new());
        let zero = Coord3D::origin();
        let lines = draw.build_lines_from_points(&[
            point(1.0, 0.0, 0.0),
            point(2.0, 0.0, 0.0),
            zero,
            point(3.0, 0.0, 0.0),
            zero,
            point(4.0, 0.0, 0.0),
            point(5.0, 0.0, 0.0),
        ]);

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], vec![point(1.0, 0.0, 0.0), point(2.0, 0.0, 0.0)]);
        assert_eq!(lines[1], vec![point(4.0, 0.0, 0.0), point(5.0, 0.0, 0.0)]);
    }

    #[test]
    fn geometry_change_keeps_cached_lines_like_cpp() {
        let mut draw = W3DProjectileStreamDraw::new(W3DProjectileStreamDrawModuleData::new());
        draw.cached_lines = vec![vec![point(1.0, 2.0, 3.0), point(4.0, 5.0, 6.0)]];
        draw.react_to_geometry_change();
        assert_eq!(draw.cached_lines().len(), 1);
    }
}
