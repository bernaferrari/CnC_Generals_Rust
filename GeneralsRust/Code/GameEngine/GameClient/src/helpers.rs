//! The camera values that world audio reads, and the script popup.

use gamelogic::helpers::ClientVisualHandle;
use std::sync::{Arc, Weak};

struct GameClientObserverAudioViewHooks {
    world: Weak<gamelogic::system::engine_stores::WorldServices>,
}

/// Freeze exactly the values C++ `AudioManager::update` reads from
/// `TheTacticalView`: look-at position, angle, and the computed 3D camera eye.
pub(crate) fn observer_audio_view_state(
    view: &crate::display::view::View,
) -> generals_presentation::client_dto::ObserverAudioViewState {
    let position = view.position();
    let camera = view.get_3d_camera_position();
    generals_presentation::client_dto::ObserverAudioViewState {
        tactical_view_position: [position.x, position.y, position.z],
        tactical_view_angle: view.angle(),
        camera_position: [camera.x, camera.y, camera.z],
    }
}

impl GameClientObserverAudioViewHooks {
    fn state(&self) -> Option<generals_presentation::client_dto::ObserverAudioViewState> {
        let world = self.world.upgrade()?;
        let port = ClientVisualHandle::new(world).observer_audio_view_port();
        generals_presentation::client_ports::ClientObserverAudioViewStatePort::observer_audio_view(
            &port,
        )
    }
}

impl generals_presentation::hooks::ObserverAudioViewHooks for GameClientObserverAudioViewHooks {
    fn get_tactical_view_position(&self) -> Option<(f32, f32, f32)> {
        self.state()
            .map(|state| state.tactical_view_position)
            .map(|[x, y, z]| (x, y, z))
    }

    fn get_tactical_view_angle(&self) -> Option<f32> {
        self.state()
            .map(|state| state.tactical_view_angle)
    }

    fn get_3d_camera_position(&self) -> Option<(f32, f32, f32)> {
        self.state()
            .map(|state| state.camera_position)
            .map(|[x, y, z]| (x, y, z))
    }
}

/// Install observer tactical-view audio hooks in exactly the world admitted
/// to this client. The hook weakly rejoins only that world's frozen plain
/// values; an expired owner fails closed rather than reading foreign state.
pub fn register_observer_audio_view_hooks_in(
    world: &Arc<gamelogic::system::engine_stores::WorldServices>,
) -> bool {
    gamelogic::helpers::register_observer_audio_view_hooks_in(
        world,
        Arc::new(GameClientObserverAudioViewHooks {
            world: Arc::downgrade(world),
        }),
    )
}

#[derive(Debug, Clone)]
pub struct PopupMessageData {
    pub message: String,
    pub pause: bool,
    pub pause_music: bool,
    /// Identity the host uses to reject a stale acknowledgement.
    pub generation: usize,
}
