#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use game_engine::common::ini::ini_game_data::LightingContentRules;
use game_engine::common::ini::ini_game_lod::{GameLODManager, StaticGameLODLevel};

type StartupAssets = Mutex<crate::assets::manager::AssetManager>;

use crate::lock_or_recover;

mod command_line;
mod engine_init;
mod ini_baselines;
mod startup_setup;
mod workers;

use ini_baselines::StartupTerrainLod;
pub(super) use workers::{BootStageTimer, StartupHeadlessWw3dWorker, StartupPrewarmWorkers};

impl CnCGameEngine {
    pub async fn new(
        window: impl IntoHostWindow,
        command_line: Arc<CommandLineArgs>,
        application_services: &mut crate::subsystem_manager::ApplicationServices,
    ) -> Result<Self> {
        let window = window.into_host_window();
        let prewarmed =
            Self::start_prewarmed_startup_workers(&window, command_line.as_ref());
        let startup_sources = Self::load_startup_game_data_texts(None)
            .map_err(anyhow::Error::msg)?;
        let application_paths = crate::config::startup_paths::StartupUserData::admit(
            &startup_sources
                .iter()
                .map(|(_, text)| text.clone())
                .collect::<Vec<_>>(),
            &command_line,
        )?;
        Self::new_with_startup(
            window,
            command_line,
            startup_sources,
            application_paths,
            application_services,
            &[],
            None,
            Some(prewarmed),
        )
        .await
    }

    /// Boot one engine of a multi-instance host: headless, rendering on the
    /// host's shared device into this engine's own off-screen target.
    pub(super) async fn new_for_instance(
        window: impl IntoHostWindow,
        command_line: Arc<CommandLineArgs>,
        startup_sources: Vec<(&'static str, String)>,
        application_paths: crate::config::startup_paths::StartupUserData,
        application_services: &mut crate::subsystem_manager::ApplicationServices,
        host_gpu: ww3d_engine::HostGpu,
    ) -> Result<Self> {
        let window = window.into_host_window();
        Self::new_with_startup(
            window,
            command_line,
            startup_sources,
            application_paths,
            application_services,
            &[],
            Some(host_gpu),
            None,
        )
        .await
    }

    pub(super) async fn new_for_application(
        window: impl IntoHostWindow,
        command_line: Arc<CommandLineArgs>,
        startup_sources: Vec<(&'static str, String)>,
        application_paths: crate::config::startup_paths::StartupUserData,
        application_services: &mut crate::subsystem_manager::ApplicationServices,
        archive_images: &[crate::assets::archive::ArchiveImage],
        prewarmed_workers: Option<StartupPrewarmWorkers>,
    ) -> Result<Self> {
        let window = window.into_host_window();
        Self::new_with_startup(
            window,
            command_line,
            startup_sources,
            application_paths,
            application_services,
            archive_images,
            None,
            prewarmed_workers,
        )
        .await
    }
}

#[path = "boot/ocl_content.rs"]
mod ocl_content;

#[cfg(test)]
#[path = "camera_movement_boot_tests.rs"]
mod camera_movement_rules_tests;

#[cfg(test)]
#[path = "boot/terrain_lod_tests.rs"]
mod terrain_lod_tests;

#[cfg(test)]
mod loose_ini_authority_tests {
    use super::*;
    #[test]
    fn startup_keeps_direct_paths_settings_but_rejects_generated_extraction() {
        let root = tempfile::tempdir().unwrap();
        let explicit = root.path().join("GameData.ini");
        let settings = "[Paths]\nUserDataPath = UserData\n";
        std::fs::write(&explicit, settings).unwrap();
        assert_eq!(
            CnCGameEngine::read_startup_ini_candidate(&explicit, false).as_deref(),
            Some(settings)
        );
        let generated = root.path().join("Generated.ini");
        std::fs::write(&generated, b".ini\0\0Table\xff").unwrap();
        assert!(CnCGameEngine::read_startup_ini_candidate(&generated, true).is_none());
        // Existing direct read_to_string failure still falls through; no lossy decode.
        assert!(CnCGameEngine::read_startup_ini_candidate(&generated, false).is_none());
        let genuine = root.path().join("Genuine.ini");
        let text = "GameData\n MapName = RealMap.map\nEnd\n";
        std::fs::write(&genuine, text).unwrap();
        assert_eq!(
            CnCGameEngine::read_startup_ini_candidate(&genuine, true).as_deref(),
            Some(text)
        );
    }
}

#[path = "boot/armor_content.rs"]
mod armor_content;
pub(crate) use armor_content::armor_definitions_from_texts;

#[cfg(feature = "game_client")]
fn movie_install_root(archive: &str) -> Option<std::path::PathBuf> {
    let path = std::path::Path::new(archive);
    if !path.file_name()?.eq_ignore_ascii_case("INIZH.big") {
        return None;
    }
    path.parent().filter(|p| !p.as_os_str().is_empty()).map(std::path::Path::to_owned)
}

#[cfg(all(test, feature = "game_client"))]
#[test]
fn movie_install_root_uses_the_receiving_zero_hour_archive() {
    assert_eq!(
        movie_install_root("Game Install/iniZH.BIG"),
        Some(std::path::PathBuf::from("Game Install"))
    );
    assert_eq!(movie_install_root("Mods/Video.big"), None);
    assert_eq!(movie_install_root("INIZH.big"), None);
}

/// The best chip in this machine, which is also the one the renderer asks for.
/// `None` where nobody may look, as in a browser.
fn graphics_chip() -> Option<game_engine::common::game_lod::GraphicsChip> {
    #[cfg(target_arch = "wasm32")]
    return None;
    #[cfg(not(target_arch = "wasm32"))]
    ww3d_engine::enumerate_adapters(wgpu::Backends::PRIMARY).iter().map(chip_class).max()
}

#[cfg(not(target_arch = "wasm32"))]
fn chip_class(adapter: &wgpu::AdapterInfo) -> game_engine::common::game_lod::GraphicsChip {
    use game_engine::common::game_lod::GraphicsChip;
    match adapter.device_type {
        wgpu::DeviceType::DiscreteGpu => GraphicsChip::Fast,
        wgpu::DeviceType::Cpu => GraphicsChip::Software,
        // Apple's chips share their memory, but not the weakness that
        // usually comes with it.
        _ if adapter.name.starts_with("Apple") => GraphicsChip::Fast,
        _ => GraphicsChip::Shared,
    }
}
