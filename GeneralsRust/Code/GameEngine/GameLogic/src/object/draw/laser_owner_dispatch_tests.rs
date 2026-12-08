//! Actual Drawable::draw regressions for W3DLaserDraw.cpp:228-438.
//! Fixtures install the canonical modules through Drawable::add_module. They do
//! not invoke a parallel renderer or publish an active test world.

use super::*;
use crate::drawable::Drawable as DrawableTrait;
use crate::object::drawable::{Drawable, DrawableModuleHandle, DrawableType};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::xfer_load::XferLoad;
use game_engine::common::system::xfer_save::XferSave;
use game_engine::common::thing::module::{
    BaseModuleData, ClientUpdateInterface, LaserUpdateInterface, Module, ModuleDataHandle,
    ModuleDataRead, ModuleInterfaceType, NameKeyType,
};
use std::io::Cursor;
use std::sync::{Arc, RwLock};

/// Interface-level laser probe. GameLogic drawing consumes LaserUpdate through
/// the type-erased interface; the concrete client update is owned by GameClient.
struct LaserUpdateProbe {
    start_pos: Coord3D,
    end_pos: Coord3D,
    width_scale: Real,
    dirty: bool,
}

impl LaserUpdateProbe {
    fn set_loaded_segment(&mut self, start: Coord3D, end: Coord3D, dirty: bool) {
        self.start_pos = start;
        self.end_pos = end;
        self.dirty = dirty;
    }

    fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn init_laser(
        &mut self,
        _parent: Option<&crate::object::Object>,
        _target: Option<&crate::object::Object>,
        start_pos: Option<&Coord3D>,
        end_pos: Option<&Coord3D>,
        _parent_bone_name: String,
        size_delta_frames: i32,
    ) {
        if let Some(start) = start_pos {
            self.start_pos = *start;
        }
        if let Some(end) = end_pos {
            self.end_pos = *end;
        }
        self.width_scale = if size_delta_frames > 0 { 0.0 } else { 1.0 };
        self.dirty = true;
    }
}

struct LaserUpdateProbeModule {
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
    update: LaserUpdateProbe,
}

impl LaserUpdateProbeModule {
    fn new_with_module_data(
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
        _owner: Option<crate::common::ObjectID>,
    ) -> Self {
        Self {
            module_name_key,
            module_data,
            update: LaserUpdateProbe {
                start_pos: Coord3D::ZERO,
                end_pos: Coord3D::ZERO,
                width_scale: 1.0,
                dirty: false,
            },
        }
    }

    fn update_mut(&mut self) -> &mut LaserUpdateProbe {
        &mut self.update
    }
}

impl Module for LaserUpdateProbeModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("LaserUpdate")
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }

    fn get_client_update_interface(&mut self) -> Option<&mut dyn ClientUpdateInterface> {
        Some(self)
    }

    fn get_laser_update_interface(&mut self) -> Option<&mut dyn LaserUpdateInterface> {
        Some(self)
    }
}

impl ClientUpdateInterface for LaserUpdateProbeModule {
    fn client_update(&mut self) -> bool {
        true
    }
}

impl LaserUpdateInterface for LaserUpdateProbeModule {
    fn is_dirty(&self) -> bool {
        self.update.dirty
    }

    fn set_dirty(&mut self, dirty: bool) {
        self.update.dirty = dirty;
    }

    fn get_start_pos(&self) -> [f32; 3] {
        self.update.start_pos.to_array()
    }

    fn get_end_pos(&self) -> [f32; 3] {
        self.update.end_pos.to_array()
    }

    fn get_width_scale(&self) -> f32 {
        self.update.width_scale
    }

    fn init_laser(
        &mut self,
        _parent_id: Option<crate::common::ObjectID>,
        _target_id: Option<crate::common::ObjectID>,
        start_pos: Option<[f32; 3]>,
        end_pos: Option<[f32; 3]>,
        parent_bone_name: String,
        size_delta_frames: i32,
    ) {
        let start = start_pos.map(Coord3D::from_array);
        let end = end_pos.map(Coord3D::from_array);
        self.update.init_laser(
            None,
            None,
            start.as_ref(),
            end.as_ref(),
            parent_bone_name,
            size_delta_frames,
        );
    }

    fn set_decay_frames(&mut self, _decay_frames: u32) {}
}

impl game_engine::common::system::Snapshotable for LaserUpdateProbeModule {
    fn crc(&self, _xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        Ok(())
    }

    fn xfer(&mut self, _xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

fn add_update(
    drawable: &mut Drawable,
    mask: ModuleInterfaceType,
    name: &str,
    start: Coord3D,
    end: Coord3D,
    dirty: bool,
) -> DrawableModuleHandle {
    let data = ModuleDataHandle::new(BaseModuleData::new());
    let mut update = LaserUpdateProbeModule::new_with_module_data(
        NameKeyGenerator::name_to_key(name),
        data.clone(),
        None,
    );
    update.update_mut().set_loaded_segment(start, end, dirty);
    drawable.add_module(mask, name.into(), name.into(), data, Box::new(update))
}

fn add_draw(drawable: &mut Drawable, tag: &str) -> DrawableModuleHandle {
    add_draw_configured(drawable, tag, |_| {})
}

fn add_draw_configured(
    drawable: &mut Drawable,
    tag: &str,
    configure: impl FnOnce(&mut W3DLaserDrawModuleData),
) -> DrawableModuleHandle {
    let mut data = W3DLaserDrawModuleData::new();
    data.module_tag_name_key = NameKeyGenerator::name_to_key(tag);
    data.inner_beam_width = 4.0;
    configure(&mut data);
    let data = ModuleDataHandle::new(data);
    let module = W3DLaserDraw::new_with_module_data(data.clone());
    drawable.add_module(
        ModuleInterfaceType::DRAW,
        "W3DLaserDraw".into(),
        tag.into(),
        data,
        Box::new(module),
    )
}

fn segments(draw: &DrawableModuleHandle) -> Vec<(Coord3D, Coord3D, Real)> {
    draw.with_module_downcast::<W3DLaserDraw, _, _>(|draw| {
        draw.lines
            .iter()
            .map(|line| (line.start, line.end, line.width))
            .collect()
    })
    .expect("canonical W3DLaserDraw")
}

fn is_dirty(update: &DrawableModuleHandle) -> bool {
    update
        .with_module_downcast::<LaserUpdateProbeModule, _, _>(|module| module.update_mut().is_dirty())
        .expect("canonical LaserUpdate")
}

fn set_segment(update: &DrawableModuleHandle, start: Coord3D, end: Coord3D, dirty: bool) {
    update
        .with_module_downcast::<LaserUpdateProbeModule, _, _>(|module| {
            module.update_mut().set_loaded_segment(start, end, dirty);
        })
        .expect("canonical LaserUpdate");
}

#[test]
fn driving_drawable_uses_own_laser_update_with_same_ids_and_held_owner() {
    let _serial = crate::test_sync::lock();
    let start_a = Coord3D::new(10.0, 20.0, 30.0);
    let end_a = Coord3D::new(40.0, 50.0, 60.0);
    let start_b = Coord3D::new(-10.0, -20.0, -30.0);
    let end_b = Coord3D::new(-40.0, -50.0, -60.0);
    let mut a = Drawable::new(93_701, INVALID_ID, "LaserA".into(), DrawableType::Static);
    let mut b = Drawable::new(93_701, INVALID_ID, "LaserB".into(), DrawableType::Static);
    let update_a = add_update(
        &mut a,
        ModuleInterfaceType::CLIENT_UPDATE,
        "LaserUpdate",
        start_a,
        end_a,
        true,
    );
    let update_b = add_update(
        &mut b,
        ModuleInterfaceType::CLIENT_UPDATE,
        "LaserUpdate",
        start_b,
        end_b,
        true,
    );
    let draw_a = add_draw(&mut a, "LaserA");
    let draw_b = add_draw(&mut b, "LaserB");
    let a = Arc::new(RwLock::new(a));
    let b = Arc::new(RwLock::new(b));
    assert!(is_dirty(&update_a));
    assert!(is_dirty(&update_b));
    assert!(segments(&draw_a).is_empty());
    assert!(segments(&draw_b).is_empty());

    // The production caller already holds this Drawable's write borrow. No
    // owner lookup or relock may occur inside the canonical laser draw module.
    a.write().unwrap().draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&draw_a), vec![(start_a, end_a, 4.0)]);
    assert!(!is_dirty(&update_a));
    assert!(is_dirty(&update_b));
    b.write().unwrap().draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&draw_b), vec![(start_b, end_b, 4.0)]);
    assert!(!is_dirty(&update_b));

    set_segment(&update_a, end_a, start_a, true);
    a.write().unwrap().draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&draw_a), vec![(end_a, start_a, 4.0)]);
    assert_eq!(segments(&draw_b), vec![(start_b, end_b, 4.0)]);
    a.write().unwrap().clear_modules();
    b.write().unwrap().draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&draw_b), vec![(start_b, end_b, 4.0)]);
    b.write().unwrap().clear_modules();
}

#[test]
fn laser_dirty_consumption_follows_draw_ordinal_and_self_dirty() {
    let _serial = crate::test_sync::lock();
    let start = Coord3D::new(1.0, 2.0, 3.0);
    let end = Coord3D::new(4.0, 5.0, 6.0);
    let changed = Coord3D::new(40.0, 50.0, 60.0);
    let mut owner = Drawable::new(93_702, INVALID_ID, "Laser".into(), DrawableType::Static);
    let update = add_update(
        &mut owner,
        ModuleInterfaceType::CLIENT_UPDATE,
        "LaserUpdate",
        start,
        end,
        true,
    );
    let first = add_draw(&mut owner, "FirstLaser");
    let second = add_draw(&mut owner, "SecondLaser");
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&first), vec![(start, end, 4.0)]);
    assert_eq!(segments(&second), vec![(start, end, 4.0)]);

    // CPP clears update dirty at the first DRAW. The second has no selfDirty,
    // so it retains its existing line rather than consuming a frame snapshot.
    set_segment(&update, start, changed, true);
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert!(!is_dirty(&update));
    assert_eq!(segments(&first), vec![(start, changed, 4.0)]);
    assert_eq!(segments(&second), vec![(start, end, 4.0)]);
    second
        .with_module_downcast::<W3DLaserDraw, _, _>(|draw| {
            Snapshotable::load_post_process(draw).unwrap();
        })
        .unwrap();
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&second), vec![(start, changed, 4.0)]);

    // A clean sibling does not reset points on repeated draws.
    set_segment(&update, end, start, false);
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&first), vec![(start, changed, 4.0)]);
    assert_eq!(segments(&second), vec![(start, changed, 4.0)]);
    owner.clear_modules();
}

#[test]
fn laser_lookup_uses_named_client_update_bucket() {
    let _serial = crate::test_sync::lock();
    let start = Coord3D::new(1.0, 2.0, 3.0);
    let end = Coord3D::new(4.0, 5.0, 6.0);
    let decoy = Coord3D::new(1000.0, 2000.0, 3000.0);
    let mut owner = Drawable::new(93_703, INVALID_ID, "Laser".into(), DrawableType::Static);
    let wrong_bucket = add_update(
        &mut owner,
        ModuleInterfaceType::DRAW,
        "LaserUpdate",
        decoy,
        decoy,
        true,
    );
    let wrong_name = add_update(
        &mut owner,
        ModuleInterfaceType::CLIENT_UPDATE,
        "OtherUpdate",
        decoy,
        decoy,
        true,
    );
    // Descriptor names are diagnostic metadata. CPP lookup compares the
    // canonical module's getModuleNameKey rather than the descriptor label.
    let data = ModuleDataHandle::new(BaseModuleData::new());
    let mut module = LaserUpdateProbeModule::new_with_module_data(
        NameKeyGenerator::name_to_key("LaserUpdate"),
        data.clone(),
        None,
    );
    module.update_mut().set_loaded_segment(start, end, true);
    let expected = owner.add_module(
        ModuleInterfaceType::CLIENT_UPDATE,
        "DifferentDescriptorName".into(),
        "ActualLaserUpdate".into(),
        data,
        Box::new(module),
    );
    let draw = add_draw(&mut owner, "Laser");
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&draw), vec![(start, end, 4.0)]);
    assert!(!is_dirty(&expected));
    assert!(is_dirty(&wrong_name));
    assert!(is_dirty(&wrong_bucket));
    owner.clear_modules();
}

#[test]
fn first_named_laser_update_stops_lookup_even_when_clean() {
    let _serial = crate::test_sync::lock();
    let start = Coord3D::new(1.0, 2.0, 3.0);
    let end = Coord3D::new(4.0, 5.0, 6.0);
    let later_end = Coord3D::new(400.0, 500.0, 600.0);
    let mut owner = Drawable::new(93_707, INVALID_ID, "Laser".into(), DrawableType::Static);
    let first = add_update(
        &mut owner,
        ModuleInterfaceType::CLIENT_UPDATE,
        "LaserUpdate",
        start,
        end,
        false,
    );
    let later = add_update(
        &mut owner,
        ModuleInterfaceType::CLIENT_UPDATE,
        "LaserUpdate",
        start,
        later_end,
        true,
    );
    let draw = add_draw(&mut owner, "Laser");
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&draw), vec![(start, end, 4.0)]);
    assert!(!is_dirty(&first));
    assert!(is_dirty(&later));
    // With selfDirty cleared, the first match declines a reset. It still wins
    // discovery; a later dirty module with the same key must not be consumed.
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&draw), vec![(start, end, 4.0)]);
    assert!(is_dirty(&later));
    owner.clear_modules();
}

#[test]
fn missing_named_laser_update_returns_without_consuming_other_interfaces() {
    let _serial = crate::test_sync::lock();
    let start = Coord3D::new(1.0, 2.0, 3.0);
    let mut owner = Drawable::new(93_704, INVALID_ID, "Laser".into(), DrawableType::Static);
    let unrelated = add_update(
        &mut owner,
        ModuleInterfaceType::CLIENT_UPDATE,
        "OtherUpdate",
        start,
        start,
        true,
    );
    let draw = add_draw(&mut owner, "Laser");
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert!(segments(&draw).is_empty());
    assert!(is_dirty(&unrelated));
    owner.clear_modules();
}

#[test]
fn laser_width_reset_consumes_current_canonical_update_width() {
    let _serial = crate::test_sync::lock();
    let start = Coord3D::new(1.0, 2.0, 3.0);
    let end = Coord3D::new(4.0, 5.0, 6.0);
    let mut owner = Drawable::new(93_705, INVALID_ID, "Laser".into(), DrawableType::Static);
    let update = add_update(
        &mut owner,
        ModuleInterfaceType::CLIENT_UPDATE,
        "LaserUpdate",
        start,
        end,
        true,
    );
    let draw = add_draw(&mut owner, "Laser");
    update
        .with_module_downcast::<LaserUpdateProbeModule, _, _>(|module| {
            module
                .update_mut()
                .init_laser(None, None, Some(&start), Some(&end), String::new(), 10);
        })
        .unwrap();
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&draw), vec![(start, end, 0.0)]);
    assert!(!is_dirty(&update));
    // Negative duration starts decay at full width and marks the real update
    // dirty; the next draw must read that width, even with unchanged endpoints.
    update
        .with_module_downcast::<LaserUpdateProbeModule, _, _>(|module| {
            module.update_mut().init_laser(
                None,
                None,
                Some(&start),
                Some(&end),
                String::new(),
                -10,
            );
        })
        .unwrap();
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&draw), vec![(start, end, 4.0)]);
    assert!(!is_dirty(&update));
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&draw), vec![(start, end, 4.0)]);
    owner.clear_modules();
}

#[test]
fn laser_xfer_keeps_runtime_input_out_of_draw_payload_and_resets_after_load() {
    let _serial = crate::test_sync::lock();
    let start = Coord3D::new(1.0, 2.0, 3.0);
    let end = Coord3D::new(4.0, 5.0, 6.0);
    let mut owner = Drawable::new(93_706, INVALID_ID, "Laser".into(), DrawableType::Static);
    let update = add_update(
        &mut owner,
        ModuleInterfaceType::CLIENT_UPDATE,
        "LaserUpdate",
        start,
        end,
        true,
    );
    let draw = add_draw(&mut owner, "Laser");
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    let mut bytes = Vec::new();
    draw.with_module(|module| {
        let mut save = XferSave::new(Cursor::new(&mut bytes), 1);
        save.open("laser_draw").unwrap();
        module.xfer(&mut save).unwrap();
        save.close().unwrap();
    });
    assert_eq!(
        bytes,
        vec![1, 1, 1, 1],
        "CPP draw and three base version bytes only"
    );
    draw.with_module(|module| {
        let mut load = XferLoad::new(Cursor::new(bytes), 1);
        load.open("laser_draw").unwrap();
        module.xfer(&mut load).unwrap();
        load.close().unwrap();
        module.load_post_process().unwrap();
    });
    let changed = Coord3D::new(40.0, 50.0, 60.0);
    set_segment(&update, start, changed, false);
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );
    assert_eq!(segments(&draw), vec![(start, changed, 4.0)]);
    assert!(!is_dirty(&update));
    owner.clear_modules();
}

struct CaptureSceneLines {
    submissions: std::sync::Mutex<Vec<game_engine::common::system::SceneLineDesc>>,
}

impl game_engine::common::system::SceneSubmission for CaptureSceneLines {
    fn submit_line(
        &self,
        _drawable_id: u32,
        desc: &game_engine::common::system::SceneLineDesc,
    ) -> Option<game_engine::common::system::SceneLineId> {
        self.submissions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(desc.clone());
        Some(1)
    }
    fn update_line(
        &self,
        _id: game_engine::common::system::SceneLineId,
        _desc: &game_engine::common::system::SceneLineDesc,
    ) {
    }
    fn remove_line(&self, _id: game_engine::common::system::SceneLineId) {}
    fn submit_model(&self, _desc: game_engine::common::system::scene_submission::SceneModelDesc) {}
    fn submit_projectile_stream(
        &self,
        _desc: game_engine::common::system::scene_submission::SceneProjectileStreamDesc,
    ) {
    }
    fn begin_logic_frame(&self) {}
    fn end_logic_frame(&self) {}
}

#[test]
fn owner_aware_laser_draw_submits_line_to_bound_visual_world_not_active_world() {
    let _serial = crate::test_sync::lock();
    let foreign_engine = crate::system::engine_stores::new_for_world();
    let foreign_scene = Arc::new(CaptureSceneLines {
        submissions: std::sync::Mutex::new(Vec::new()),
    });
    *foreign_engine
        .services()
        .scene_submission()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(foreign_scene.clone());
    crate::system::engine_stores::install_active(foreign_engine);

    let owner_world = crate::system::engine_stores::new_world_services();
    let owner_scene = Arc::new(CaptureSceneLines {
        submissions: std::sync::Mutex::new(Vec::new()),
    });
    *owner_world
        .scene_submission()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(owner_scene.clone());

    let start = Coord3D::new(1.0, 2.0, 3.0);
    let end = Coord3D::new(4.0, 5.0, 6.0);
    let mut owner = Drawable::new(93_799, INVALID_ID, "Laser".into(), DrawableType::Static);
    owner.bind_visual_owner(
        crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&owner_world)).downgrade(),
    );
    add_update(
        &mut owner,
        ModuleInterfaceType::CLIENT_UPDATE,
        "LaserUpdate",
        start,
        end,
        true,
    );
    add_draw(&mut owner, "Laser");
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );

    assert_eq!(
        owner_scene
            .submissions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len(),
        1
    );
    assert!(foreign_scene
        .submissions
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .is_empty());
    owner.clear_modules();
}

fn owner_texture_aspect(_: &str) -> Option<Real> {
    Some(2.0)
}

fn foreign_texture_aspect(_: &str) -> Option<Real> {
    Some(4.0)
}

fn install_flat_terrain(
    world: &Arc<crate::system::engine_stores::WorldServices>,
    sample: u8,
) {
    let mut map = crate::system::map_loader::MapData::new();
    map.width = 4;
    map.height = 4;
    map.heightmap = vec![sample; 16];
    world
        .terrain()
        .write()
        .unwrap()
        .try_load_map_geometry(map)
        .unwrap();
}

#[test]
fn owner_aware_laser_draw_uses_bound_world_texture_aspect_and_terrain_height() {
    let _serial = crate::test_sync::lock();
    let foreign_engine = crate::system::engine_stores::new_for_world();
    let foreign_scene = Arc::new(CaptureSceneLines {
        submissions: std::sync::Mutex::new(Vec::new()),
    });
    *foreign_engine
        .services()
        .scene_submission()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(foreign_scene.clone());
    *foreign_engine
        .services()
        .client_visuals()
        .texture_aspect_hook
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(foreign_texture_aspect);
    install_flat_terrain(foreign_engine.services(), 16);
    crate::system::engine_stores::install_active(foreign_engine);

    let owner_world = crate::system::engine_stores::new_world_services();
    let owner_scene = Arc::new(CaptureSceneLines {
        submissions: std::sync::Mutex::new(Vec::new()),
    });
    *owner_world
        .scene_submission()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(owner_scene.clone());
    *owner_world
        .client_visuals()
        .texture_aspect_hook
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(owner_texture_aspect);
    install_flat_terrain(&owner_world, 8);

    let start = Coord3D::new(5.0, 5.0, 0.0);
    let end = Coord3D::new(15.0, 5.0, 0.0);
    let mut owner = Drawable::new(93_800, INVALID_ID, "Laser".into(), DrawableType::Static);
    owner.bind_visual_owner(
        crate::helpers::ClientVisualHandle::new(std::sync::Arc::clone(&owner_world)).downgrade(),
    );
    add_update(
        &mut owner,
        ModuleInterfaceType::CLIENT_UPDATE,
        "LaserUpdate",
        start,
        end,
        true,
    );
    add_draw_configured(&mut owner, "Laser", |data| {
        data.texture_name = "LaserTex".into();
        data.tile = true;
        data.segments = 2;
        data.arc_height = 0.1;
    });
    owner.draw(
        None,
        &crate::helpers::DrawTimeObservation::new(None, false, false, true),
    );

    let submissions = owner_scene
        .submissions
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert_eq!(submissions.len(), 2);
    for desc in submissions.iter() {
        assert_eq!(
            desc.start.z.to_bits(),
            7.0f32.to_bits(),
            "owner terrain byte 8 is height 5; the laser clamps two units above it"
        );
        assert_eq!(desc.end.z.to_bits(), 7.0f32.to_bits());
        let length = ((desc.end.x - desc.start.x).powi(2)
            + (desc.end.y - desc.start.y).powi(2)
            + (desc.end.z - desc.start.z).powi(2))
        .sqrt();
        let owner_expected = length / desc.width * 2.0;
        let foreign_expected = length / desc.width * 4.0;
        assert!(
            (desc.tile_factor - owner_expected).abs() < 0.0001,
            "tile factor {} must use the owner aspect {}, not foreign aspect {}; desc={desc:?}",
            desc.tile_factor,
            owner_expected,
            foreign_expected
        );
    }
    drop(submissions);
    assert!(foreign_scene
        .submissions
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .is_empty());
    owner.clear_modules();
}
