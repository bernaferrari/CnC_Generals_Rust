//! Headless retail checks. These exercise UI consumers, decoded audio samples,
//! and the particle mesh, without claiming a visible window or speaker output.

use super::{ShellSmokeResult, run_shell_session};
use crate::assets::sound_effects::SoundEffectsTable;
use crate::game_logic::GameLogic;
use game_engine::common::system::file::FileAccess;
use game_engine::common::system::file_system::FileSystem;
use std::io::Cursor;
use std::sync::Mutex;

/// Run the shell scenario with the shipping assets required by the release gates.
/// All resource lookups share the receiving world's mounted filesystem.
pub fn run_retail_presentation_smoke(
    frames: u32,
) -> generals_sim::GameLogicResult<ShellSmokeResult> {
    let mut logic = GameLogic::new();
    logic.with_own_services_mut(|logic| {
        let mut result = run_shell_session(logic, frames)?;
        let audio = decode_menu_sounds(logic);
        let particles = particle_vertices();
        let retail = result.map_loaded
            && result.control_bar_window_loaded
            && result.control_bar_window_count > 0
            && audio.is_ok()
            && particles.is_ok();
        result.presentation_ok &= retail;
        result.session_ok &= retail;
        if !result.session_ok {
            result.status = "partial";
        }
        result.detail.push_str(&format!(
            " retail_presentation={} control_bar_windows={} decoded_samples={audio:?} particle_vertices={particles:?}",
            result.presentation_ok, result.control_bar_window_count,
        ));
        Ok(result)
    })
}

pub(super) fn read_asset(files: &Mutex<FileSystem>, path: &str) -> Result<Option<Vec<u8>>, String> {
    let file = files
        .lock()
        .map_err(|error| error.to_string())?
        .open_file(path, FileAccess::READ.combine(FileAccess::BINARY));
    file.map(|mut file| {
        file.read_entire_and_close()
            .map_err(|error| format!("{path}: {error}"))
    })
    .transpose()
}

// HotKey.cpp:157,166 selects a different authored sound for a disabled button.
fn decode_menu_sounds(logic: &GameLogic) -> Result<usize, String> {
    let files = &logic.services.world_services.common().application.file_system;
    let sounds = SoundEffectsTable::from_file_system(files).ok_or("missing SoundEffects.ini")?;
    let mut random = Default::default();
    let mut total = 0;
    for event in ["GUIClick", "GUIClickDisabled"] {
        let path = sounds
            .resolve_sound_path(event, &mut random)
            .ok_or_else(|| format!("no sound for {event}"))?;
        let bytes = read_asset(files, &path)?
        .ok_or_else(|| format!("missing {event} asset {path}"))?;
        let decoded =
            rodio::Decoder::new(Cursor::new(bytes)).map_err(|error| format!("{path}: {error}"))?;
        total += audible_samples(decoded).map_err(|error| format!("{path}: {error}"))?;
    }
    Ok(total)
}

fn audible_samples(samples: impl Iterator<Item = f32>) -> Result<usize, &'static str> {
    let mut count = 0;
    let mut audible = false;
    for sample in samples {
        if !sample.is_finite() {
            return Err("non-finite sample");
        }
        audible |= sample != 0.0;
        count += 1;
    }
    audible.then_some(count).ok_or("empty or silent audio")
}

#[cfg(feature = "game_client")]
fn particle_vertices() -> Result<usize, String> {
    use game_client::effects::particle_manager::ParticleSystemManager;
    use game_client::effects::particle_renderer::bake_particle_system_gpu_mesh;

    // ParticleSys.cpp:2847 loads ParticleSystem.ini before creating systems.
    // The exact-name factory never fabricates a preset for a missing definition.
    let mut manager = ParticleSystemManager::new();
    manager.admit_map_definition_overlays(&[])?;
    let id = manager
        .create_particle_system_at("TankMuzzleFlashFlame", glam::Vec3::ZERO)
        .map_err(|error| error.to_string())?;
    manager
        .find_particle_system_mut(id)
        .ok_or("lost particle system")?
        .start();
    manager.update(0, 1);
    let system = manager.find_particle_system(id).ok_or("no live effect")?;
    let vertices = bake_particle_system_gpu_mesh(system);
    if vertices.is_empty()
        || vertices.iter().any(|vertex| {
            !vertex.position.iter().all(|v| v.is_finite())
                || !vertex.size.iter().all(|v| v.is_finite() && *v > 0.0)
                || !vertex.color.iter().all(|v| v.is_finite())
        })
    {
        return Err("empty or invalid retail particle mesh".into());
    }
    Ok(vertices.len())
}

#[cfg(not(feature = "game_client"))]
fn particle_vertices() -> Result<usize, String> {
    Err("game_client required for particle rendering".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_silent_and_invalid_sound_data_fail_the_presentation_check() {
        assert!(audible_samples(std::iter::empty()).is_err());
        assert!(audible_samples([0.0; 8].into_iter()).is_err());
        assert!(audible_samples([0.5, f32::NAN].into_iter()).is_err());
        assert_eq!(audible_samples([0.0, -0.5, 0.0].into_iter()), Ok(3));
    }
}
