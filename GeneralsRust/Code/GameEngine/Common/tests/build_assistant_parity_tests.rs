use game_engine::common::common_services::{with_common_services, CommonServices};
use game_engine::common::system::build_assistant::{BuildAssistant, BuildAssistantBackend, CanMakeType, Coord3D, LegalBuildCode, LocalLegalToBuildOptions, Object, ObjectID, Player, ThingTemplate};
use std::sync::{Arc, Mutex};

fn with_services<R>(f: impl FnOnce() -> R) -> R {
    let s = Arc::new(CommonServices::new());
    with_common_services(&s, f)
}

#[derive(Debug, Default)]
struct CapturingBackend {
    checks: Mutex<Vec<(u32, Option<ObjectID>)>>,
}

impl BuildAssistantBackend for CapturingBackend {
    fn build_object_now(
        &self,
        _builder_id: Option<ObjectID>,
        _template_name: &str,
        _pos: &Coord3D,
        _angle: f32,
        _owning_player: u32,
    ) -> Option<ObjectID> {
        None
    }

    fn is_location_legal_to_build(
        &self,
        _world_pos: &Coord3D,
        _template_name: &str,
        _angle: f32,
        options: LocalLegalToBuildOptions,
        builder_id: Option<ObjectID>,
        _player_id: Option<u32>,
    ) -> LegalBuildCode {
        self.checks
            .lock()
            .expect("checks lock")
            .push((options.bits(), builder_id));
        LegalBuildCode::Ok
    }

    fn get_ground_height(&self, x: f32, y: f32) -> f32 {
        x + y * 0.5
    }
}

fn capture_footprint_sample(point: &Coord3D, user_data: &mut dyn std::any::Any) {
    user_data
        .downcast_mut::<Vec<Coord3D>>()
        .expect("caller-owned footprint samples")
        .push(*point);
}

