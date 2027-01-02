//! Lightweight subsystem helpers used by the GameClient.  These implementations
//! provide enough behaviour for non-platform builds while keeping dependencies
//! minimal.

#[cfg(test)]
mod audio_tests;

#[cfg(test)]
mod font_library_tests;

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use crate::ClientInstant as Instant;

use game_engine::common::system::critical_section::{lock_or_recover, write_or_recover};

use crate::{
    drawable::Drawable,
    game_text::GameText,
    system::SubsystemInterface,
    terrain::{
        TREE_RADIUS_APPROX, TerrainError, TerrainVisual, TreeSaveRecord,
        TreeSphere, W3DToppleState, W3DTreeBuffer,
    },
    video_player::{VideoPlayerHandle, VideoPlayerInterface as GlobalVideoPlayerInterface},
};
#[cfg(test)]
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::audio::{AudioInstance, AudioManager};
use game_engine::common::name_key_generator::NameKeyGenerator;
use gamelogic::helpers::{TerrainTreeRegistration, TheFXList};
use gamelogic::object::draw::W3DTreeDrawModuleDataExt;
#[cfg(test)]
use game_engine::common::thing::draw_module_data::W3DTreeDrawModuleData;
use glam::{Mat4, Vec3};

use crate::core::game_client::VideoPlayerInterface;

fn default_tree_bounds() -> TreeSphere {
    TreeSphere {
        center: Vec3::ZERO,
        radius: TREE_RADIUS_APPROX,
    }
}

/// C++ `TheTerrainRenderObject->m_treeBuffer` — the W3DTreeBuffer the GPU draw reads.
fn with_live_tree_buffer(mut f: impl FnMut(&mut W3DTreeBuffer)) {
    if let Ok(mut visual) = crate::terrain::terrain_visual::get_terrain_visual() {
        if let Some(visual) = visual.as_mut() {
            f(visual.tree_buffer_mut());
        }
    }
}

fn add_tree_to_buffer(buffer: &mut W3DTreeBuffer, tree: &TerrainTreeRegistration) {
    let data = tree.module_data.terrain_parameters();
    if !buffer.update_tree_position(tree.drawable_id, tree.location, tree.angle) {
        buffer.add_tree(
            tree.drawable_id,
            tree.location,
            tree.scale,
            tree.angle,
            tree.random_scale_amount,
            data,
            default_tree_bounds(),
        );
    }
}

/// Thin wrapper around the existing font library module.
#[derive(Default)]
pub struct FontLibrarySubsystem {
    inner: crate::gui::font::FontLibrary,
}

impl FontLibrarySubsystem {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SubsystemInterface for FontLibrarySubsystem {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.inner.init_mut()?;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.inner.reset_mut()?;
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.inner.update_mut()?;
        Ok(())
    }
}

/// Display string manager wrapper for legacy UI text.
#[derive(Default)]
pub struct DisplayStringManagerSubsystem;

impl DisplayStringManagerSubsystem {
    pub fn new() -> Self {
        Self
    }

    pub fn post_process_load(
        &mut self,
        info: &crate::draw_group_info::DrawGroupInfo,
        manager: &mut crate::gui::display_string::DisplayStringManager,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // Prime shared display strings after the receiving core systems are up.
        for numeral in 0..=9 {
            let _ = manager.get_group_numeral_string(numeral, info);
        }
        let _ = manager.get_formation_letter_string(info);
        Ok(())
    }
}

impl SubsystemInterface for DisplayStringManagerSubsystem {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let mut manager = crate::gui::display_string::get_display_string_manager();
        manager.init()?;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let mut manager = crate::gui::display_string::get_display_string_manager();
        manager.reset()?;
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let mut manager = crate::gui::display_string::get_display_string_manager();
        manager.update()?;
        Ok(())
    }
}

/// Plays the client's effect and button cues on the host's audio device.
pub struct AudioSubsystem {
    /// Application service belonging to this receiving GameClient.
    common_audio_device: Option<Arc<Mutex<AudioManager>>>,
    instance: AudioInstance,
    // A client-only reset retires these submissions without stopping other
    // producers that share the same admission scope.
    direct_handles: Vec<u32>,
}

impl AudioSubsystem {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self {
            common_audio_device: None,
            instance: AudioInstance::default(),
            direct_handles: Vec::new(),
        })
    }

    pub fn bind_common_audio_device(&mut self, device: Arc<Mutex<AudioManager>>) {
        self.bind_common_audio_instance(device, AudioInstance::default());
    }

    pub(crate) fn bind_common_audio_instance(
        &mut self,
        device: Arc<Mutex<AudioManager>>,
        instance: AudioInstance,
    ) {
        self.retire_direct_audio();
        self.common_audio_device = Some(device);
        self.instance = instance;
    }

    pub(crate) fn retire_direct_audio(&mut self) {
        if self.direct_handles.is_empty() {
            return;
        }
        if let Some(device) = &self.common_audio_device {
            let mut device = lock_or_recover(device);
            self.direct_handles
                .retain(|handle| device.contains_audio_handle(*handle));
            device.retire_audio_handles(&self.direct_handles);
        }
        self.direct_handles.clear();
    }
}

impl SubsystemInterface for AudioSubsystem {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // Nothing to do – the manager is ready after construction.
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.retire_direct_audio();
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(device) = self.common_audio_device.as_ref() {
            let mut audio = device.lock().map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "receiving Common AudioManager lock poisoned",
                )
            })?;
            audio.update();
        }
        Ok(())
    }
}

impl Drop for AudioSubsystem {
    fn drop(&mut self) {
        self.retire_direct_audio();
    }
}

impl AudioSubsystem {
    pub(crate) fn play_event(
        &mut self,
        event: &str,
        position: Option<crate::system::Coord3D>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let translated = translate_audio_event(event);
        let Some(device) = self.common_audio_device.as_ref() else {
            log::debug!("AudioSubsystem::play_event: {translated} [no receiving audio manager]");
            return Ok(());
        };
        let mut audio_event =
            game_engine::common::audio::AudioEventRts::with_event_name(translated);
        audio_event.admit_instance(&self.instance);
        if let Some(pos) = position.as_ref() {
            audio_event.set_position(&game_engine::common::audio::Coord3D {
                x: pos.x,
                y: pos.y,
                z: pos.z,
            });
        }
        let mut audio = device.lock().map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::Other,
                "receiving Common AudioManager lock poisoned",
            )
        })?;
        self.direct_handles
            .retain(|handle| audio.contains_audio_handle(*handle));
        let handle = if position.is_none() {
            audio.add_audio_event_for_instance(
                &audio_event,
                &game_engine::common::audio::AudioSubmissionLocality::without_player(),
                &self.instance,
            )
        } else {
            audio.add_audio_event(&audio_event)
        };
        if (1000..0xFFFF_FFF0).contains(&handle) {
            self.direct_handles.push(handle);
        }

        Ok(())
    }
}

/// Map high-level cues into concrete EVA/UI audio event ids used by the client.
fn translate_audio_event(event: &str) -> &str {
    match event {
        "EVA_BeaconPlaced" => "UI_BeaconPlaced",
        "EVA_BeaconRemoved" => "UI_BeaconRemoved",
        "Radar_Event" => "UI_RadarEvent",
        "Radar_Attack" => "UI_RadarAttack",
        "Radar_Ally" => "UI_RadarAllyRequest",
        "Radar_BaseAttacked" => "UI_RadarAttack",
        "Radar_EnemyDetected" => "UI_RadarEvent",
        "Radar_UnitCreated" => "UI_RadarEvent",
        "Radar_UnitDestroyed" => "UI_RadarEvent",
        other => other,
    }
}

/// Terrain visual bridge that implements the legacy trait.
#[derive(Default)]
pub struct TerrainVisualStub {
    registered_trees: HashMap<u32, TerrainTreeRegistration>,
    tree_buffer: W3DTreeBuffer,
    /// Empty chunk manager for the stub TerrainVisual trait surface when no
    /// live terrain system is published. Owned per stub, not process-wide.
    empty_chunks: crate::terrain::chunk::ChunkManager,
}

impl TerrainVisualStub {
    pub fn add_tree_registration(&mut self, tree: TerrainTreeRegistration) {
        add_tree_to_buffer(&mut self.tree_buffer, &tree);
        // C++ TheTerrainRenderObject is one object; GPU reads TerrainVisualImpl.
        with_live_tree_buffer(|live| add_tree_to_buffer(live, &tree));
        self.registered_trees.insert(tree.drawable_id, tree);
    }

    pub fn remove_tree_registration(&mut self, drawable_id: u32) {
        self.registered_trees.remove(&drawable_id);
        self.tree_buffer.remove_tree(drawable_id);
        with_live_tree_buffer(|live| live.remove_tree(drawable_id));
    }

    pub fn tree_buffer_mut(&mut self) -> &mut W3DTreeBuffer {
        &mut self.tree_buffer
    }

    fn clear_tree_state(&mut self) {
        self.registered_trees.clear();
        self.tree_buffer.clear_all_trees();
        with_live_tree_buffer(|live| live.clear_all_trees());
    }

    fn drain_tree_fx_events_with(&mut self, mut dispatch: impl FnMut(&str, &Vec3)) -> usize {
        let events = self.tree_buffer.take_pending_fx_events();
        let count = events.len();
        for event in events {
            dispatch(&event.fx_name, &event.position);
        }
        count
    }

    fn drain_tree_fx_events(&mut self) {
        let Some(fx) = TheFXList::get() else {
            self.tree_buffer.take_pending_fx_events();
            return;
        };
        self.drain_tree_fx_events_with(|fx_name, position| {
            fx.do_fx_at_position(fx_name, position);
        });
    }
}

impl SubsystemInterface for TerrainVisualStub {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Ok(mut terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if terrain_guard.is_none() {
                *terrain_guard = Some(crate::terrain::terrain_visual::TerrainVisualSystem::new());
            }
            if let Some(terrain) = terrain_guard.as_mut() {
                terrain.init()?;
            }
        }
        crate::terrain::terrain_visual::init_terrain_visual_hooks();
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.clear_tree_state();
        if let Ok(mut terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_mut() {
                terrain.reset()?;
            }
        }
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Ok(mut terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_mut() {
                terrain.update()?;
            }
        }
        self.drain_tree_fx_events();
        Ok(())
    }
}

impl TerrainVisual for TerrainVisualStub {
    fn render(&mut self, view_matrix: &Mat4, projection_matrix: &Mat4) -> Result<(), TerrainError> {
        if let Ok(mut terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_mut() {
                return terrain.render(view_matrix, projection_matrix);
            }
        }
        Ok(())
    }

    fn get_height_at(&self, x: f32, y: f32) -> Result<f32, TerrainError> {
        if let Ok(terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_ref() {
                return terrain.get_height_at(x, y);
            }
        }
        Ok(0.0)
    }

    fn get_normal_at(&self, x: f32, y: f32) -> Result<Vec3, TerrainError> {
        if let Ok(terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_ref() {
                return terrain.get_normal_at(x, y);
            }
        }
        Ok(Vec3::Z)
    }

    fn is_valid_position(&self, x: f32, y: f32) -> bool {
        if let Ok(terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_ref() {
                return terrain.is_valid_position(x, y);
            }
        }
        x.is_finite() && y.is_finite()
    }

    fn chunk_manager(&self) -> &crate::terrain::chunk::ChunkManager {
        &self.empty_chunks
    }

    fn chunk_draw_count(&self) -> usize {
        if let Ok(terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_ref() {
                return terrain.chunk_draw_count();
            }
        }
        0
    }

    fn oversize_terrain(&mut self, amount: i32) {
        if let Ok(mut terrain_guard) = crate::terrain::terrain_visual::get_terrain_visual() {
            if let Some(terrain) = terrain_guard.as_mut() {
                terrain.oversize_terrain(amount);
            }
        }
    }
}

/// Video player subsystem state.
pub struct VideoPlayerSubsystem {
    slot: VideoPlayerHandle,
    search_paths: crate::video_player::VideoSearchPaths,
}

impl VideoPlayerSubsystem {
    pub fn new(slot: VideoPlayerHandle, search_paths: crate::video_player::VideoSearchPaths) -> Self {
        Self { slot, search_paths }
    }
}

impl SubsystemInterface for VideoPlayerSubsystem {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let initialized = self.slot.lock().map(|guard| guard.is_some()).unwrap_or(false);
        if initialized {
            if let Ok(mut guard) = self.slot.lock() {
                if let Some(player) = guard.as_mut() {
                    player.set_search_paths(self.search_paths.clone());
                }
            }
        } else {
            let catalogs = crate::video_player::VideoIniCatalogSources::from_game_file_system();
            crate::video_player::init_video_player_slot(&self.slot, &self.search_paths, &catalogs);
        }
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Ok(mut guard) = self.slot.lock() {
            if let Some(player) = guard.as_mut() { player.reset(); }
        }
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Ok(mut guard) = self.slot.lock() {
            if let Some(player) = guard.as_mut() { player.update(); }
        }
        Ok(())
    }
}

impl VideoPlayerInterface for VideoPlayerSubsystem {}

pub fn create_keyboard() -> crate::input::Keyboard {
    crate::input::Keyboard::new()
}

pub fn create_mouse() -> crate::input::Mouse {
    // OS delivery and client updates borrow this receiving client's virtual device.
    crate::input::Mouse::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::message_stream::CommandType;
    use gamelogic::helpers::TheGameLogic;

    #[test]
    fn terrain_visual_bridge_fallback_normal_is_z_up_like_cpp_world() {
        crate::test_support::ensure_ambient_host();
        let terrain = TerrainVisualStub::default();

        assert_eq!(terrain.get_normal_at(10.0, 20.0).unwrap(), Vec3::Z);
    }

    #[test]
    fn terrain_visual_update_drain_dispatches_pending_tree_fx_once() {
        crate::test_support::ensure_ambient_host();
        let mut module_data = W3DTreeDrawModuleData::new();
        module_data.model_name = AsciiString::from("Oak");
        module_data.texture_name = AsciiString::from("OakLeaves");
        module_data.do_topple = true;
        module_data.topple_fx = Some(AsciiString::from("FX_TreeTopple"));

        let mut terrain = TerrainVisualStub::default();
        terrain.add_tree_registration(TerrainTreeRegistration {
            drawable_id: 88,
            location: Vec3::new(4.0, 5.0, 6.0),
            scale: 1.0,
            angle: 0.0,
            random_scale_amount: 0.0,
            module_data,
        });
        assert!(
            terrain
                .tree_buffer_mut()
                .stand.apply_toppling_force(88, Vec3::X, 1.0, 0)
        );

        let mut dispatched = Vec::new();
        let count = terrain.drain_tree_fx_events_with(|fx_name, position| {
            dispatched.push((fx_name.to_string(), *position));
        });

        assert_eq!(count, 1);
        assert_eq!(
            dispatched,
            vec![("FX_TreeTopple".to_string(), Vec3::new(4.0, 5.0, 6.0))]
        );
        assert_eq!(terrain.drain_tree_fx_events_with(|_, _| {}), 0);
    }

    #[test]
    fn stub_add_tree_registration_appears_in_impl_buffer() {
        crate::test_support::ensure_ambient_host();
        // C++ TheTerrainRenderObject is one object (BaseHeightMap.h:308).
        // TerrainVisualStub must forward add/remove into TerrainVisualImpl
        // W3DTreeBuffer that impl_gpu.rs record_tree_draws already reads.
        const DRAWABLE_ID: u32 = 0x00C0_FFEE;
        // get_terrain_visual requires a published Arc (live GameClient or
        // init_terrain_visual). Headless unit tests must publish first or
        // with_live_tree_buffer silently no-ops.
        crate::terrain::terrain_visual::init_terrain_visual()
            .expect("publish TerrainVisualImpl for stub forward");

        let mut module_data = W3DTreeDrawModuleData::new();
        module_data.model_name = AsciiString::from("AlpineTree");
        module_data.texture_name = AsciiString::from("AlpineTree.tga");

        let mut stub = TerrainVisualStub::default();
        stub.add_tree_registration(TerrainTreeRegistration {
            drawable_id: DRAWABLE_ID,
            location: Vec3::new(11.0, 22.0, 3.0),
            scale: 1.25,
            angle: 0.4,
            random_scale_amount: 0.0,
            module_data,
        });

        assert!(
            stub.tree_buffer_mut()
                .trees()
                .iter()
                .any(|tree| tree.drawable_id == DRAWABLE_ID),
            "stub buffer must keep the registration"
        );

        let in_impl = if let Ok(mut visual) = crate::terrain::terrain_visual::get_terrain_visual() {
            visual.as_mut().is_some_and(|live| {
                live.tree_buffer_mut()
                    .trees()
                    .iter()
                    .any(|tree| tree.drawable_id == DRAWABLE_ID)
            })
        } else {
            false
        };
        assert!(
            in_impl,
            "stub add_tree_registration must appear in TerrainVisualImpl W3DTreeBuffer"
        );

        stub.remove_tree_registration(DRAWABLE_ID);
        let removed_from_impl =
            if let Ok(mut visual) = crate::terrain::terrain_visual::get_terrain_visual() {
                visual.as_mut().is_some_and(|live| {
                    live.tree_buffer_mut()
                        .trees()
                        .iter()
                        .all(|tree| tree.drawable_id != DRAWABLE_ID || tree.location == Vec3::ZERO)
                })
            } else {
                false
            };
        assert!(
            removed_from_impl,
            "stub remove_tree_registration must clear the Impl buffer entry"
        );
    }
}
