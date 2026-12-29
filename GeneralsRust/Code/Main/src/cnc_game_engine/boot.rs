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

use crate::assets::archive::ArchiveImage;
use crate::config::startup_paths::StartupSettings;
use crate::subsystem_manager::ApplicationServices;

/// A standalone window prewarms its own device. Each tile instead receives
/// the host's device and must never start a second graphics worker.
enum StartupHost {
    Application {
        images: Vec<ArchiveImage>,
        workers: StartupPrewarmWorkers,
    },
    SharedDevice(ww3d_engine::HostGpu),
}

pub(super) struct EngineBoot {
    window: Arc<HostWindow>,
    command_line: Arc<CommandLineArgs>,
    host: StartupHost,
}

type GameDataSources = Vec<(&'static str, String)>;

struct StartupProfile {
    sources: GameDataSources,
    settings: StartupSettings,
}

impl EngineBoot {
    fn audio_disabled(args: &CommandLineArgs) -> bool {
        args.no_audio && CnCGameEngine::allow_debug_startup_flags()
    }

    pub(super) fn application(
        window: impl IntoHostWindow,
        command_line: Arc<CommandLineArgs>,
        images: Vec<ArchiveImage>,
    ) -> Self {
        let window = window.into_host_window();
        let offscreen =
            window.uses_offscreen_target() || RuntimeHostBridge::is_headless_mode(&command_line);
        let workers = StartupPrewarmWorkers::start(
            offscreen.then_some(window.as_ref()),
            !Self::audio_disabled(&command_line),
        );
        Self {
            window,
            command_line,
            host: StartupHost::Application { images, workers },
        }
    }

    pub(super) fn shared_device(
        window: impl IntoHostWindow,
        command_line: Arc<CommandLineArgs>,
        gpu: ww3d_engine::HostGpu,
    ) -> Self {
        Self {
            window: window.into_host_window(),
            command_line,
            host: StartupHost::SharedDevice(gpu),
        }
    }

    /// Resolve the profile from base GameData before creating services or mounting a mod.
    fn profile(&self) -> Result<StartupProfile> {
        let images = match &self.host {
            StartupHost::Application { images, .. } => images.as_slice(),
            StartupHost::SharedDevice(_) => &[],
        };
        let timer = BootStageTimer::start("runloop.startup_gamedata_load");
        let sources = CnCGameEngine::load_startup_game_data_with_images(None, images)
            .map_err(anyhow::Error::msg)?;
        timer.finish();
        let timer = BootStageTimer::start("runloop.startup_userdata_admit");
        let settings =
            StartupSettings::admit(sources.iter().map(|(_, text)| text), &self.command_line)?;
        timer.finish();
        Ok(StartupProfile { sources, settings })
    }

    pub(super) async fn start(self) -> Result<(CnCGameEngine, ApplicationServices)> {
        let profile = self.profile()?;
        let timer = BootStageTimer::start("runloop.application_services_new");
        let mut services = ApplicationServices::new();
        timer.finish();
        let timer = BootStageTimer::start("runloop.engine_constructor");
        let engine = CnCGameEngine::new_with_startup(self, profile, &mut services).await?;
        timer.finish();
        Ok((engine, services))
    }
}

impl CnCGameEngine {
    pub async fn new(
        window: impl IntoHostWindow,
        command_line: Arc<CommandLineArgs>,
        application_services: &mut ApplicationServices,
    ) -> Result<Self> {
        let boot = EngineBoot::application(window, command_line, Vec::new());
        let profile = boot.profile()?;
        Self::new_with_startup(boot, profile, application_services).await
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
