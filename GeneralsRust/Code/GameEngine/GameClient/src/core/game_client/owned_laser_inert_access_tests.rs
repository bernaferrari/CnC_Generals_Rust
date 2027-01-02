// Original CU access is inert; only the actual Draw phase flushes conditions.
use game_engine::common::thing::draw_module_data::W3DLaserDrawModuleData;
use super::*;
use crate::drawable::drawable::DrawModule as ClientDrawModule;
use crate::effects::particle_manager::ParticleSystemManager;
use game_engine::common::bit_flags::{
    ModelConditionBitFlags, ModelConditionFlags, create_model_condition_flags,
};
use crate::drawable::{
    capture_drawable_module_state, restore_drawable_module_state,
};
use generals_presentation::drawable_state::DrawableModuleState;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Debug)]
struct ConditionProbe(Arc<AtomicU32>);
impl ClientDrawModule for ConditionProbe {
    fn replace_model_condition_state(&mut self, _: &ModelConditionBitFlags) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
struct World {
    client: GameClient,
    particles: ParticleSystemManager,
    random: RandomState,
    id: DrawableId,
}
impl World {
    fn new() -> Self {
        let mut template = ThingTemplate::new();
        template.add_draw_module_info(
            "W3DLaserDraw".into(),
            "Beam".into(),
            game_engine::common::thing::module::ModuleDataHandle::new(W3DLaserDrawModuleData {
                inner_beam_width: 4.,
                outer_beam_width: 8.,
                texture_name: "OwnedBeam".into(),
                ..W3DLaserDrawModuleData::default()
            }),
            ModuleInterfaceType::DRAW,
        );
        template.add_client_update_module_info(
            "LaserUpdate".into(),
            "Laser".into(),
            game_engine::common::thing::module::ModuleDataHandle::new(LaserUpdateModuleData {
                particle_system_name: "Lens".into(),
                target_particle_system_name: "Target".into(),
                ..LaserUpdateModuleData::default()
            }),
            ModuleInterfaceType::CLIENT_UPDATE,
        );
        let mut client = GameClient::new().unwrap();
        let id = client
            .create_owned_ray(
                &template,
                Coord3D::new(4., 5., 6.),
                Coord3D::new(20., 5., 6.),
            )
            .unwrap();
        let mut particles = ParticleSystemManager::new();
        particles.new_template("Lens".into());
        particles.new_template("Target".into());
        Self {
            client,
            particles,
            random: RandomState::default(),
            id,
        }
    }
    fn basic(&mut self) -> &mut BasicDrawable {
        self.client
            .find_drawable_by_id_mut(self.id)
            .unwrap()
            .as_any_mut()
            .downcast_mut()
            .unwrap()
    }
    fn probe(&mut self) -> Arc<AtomicU32> {
        let count = Arc::new(AtomicU32::new(0));
        self.basic()
            .add_draw_module(Box::new(ConditionProbe(count.clone())));
        count
    }
    fn initialize(&mut self) {
        self.client
            .initialize_owned_laser(
                self.id,
                None,
                None,
                Some(Coord3D::new(4., 5., 6.)),
                Some(Coord3D::new(20., 5., 6.)),
                "",
                -4,
                &mut ClientLaserServices {
                    frame: 17,
                    particles: &mut self.particles,
                    random: &mut self.random,
                    effectively_dead: &|_| Ok(false),
                },
            )
            .unwrap();
    }
    fn continuation(&mut self) -> DrawableModuleState {
        self.client
            .with_owned_laser(self.id, |module| capture_drawable_module_state(module))
            .unwrap()
            .expect("installed laser owns a typed continuation")
    }
    fn geometry(&mut self) -> Vec<game_engine::common::system::SceneLineDesc> {
        self.client
            .owned_laser_geometry(self.id, &|_| Ok(1.), &mut |_, _| None)
            .unwrap()
    }
}

