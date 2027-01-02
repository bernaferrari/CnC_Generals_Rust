//! C++ updateDrawable applies Draw conditions for decals; draw applies them later.
use game_engine::common::thing::draw_module_data::W3DModelDrawModuleData;
use super::*;
use crate::drawable::drawable::{
    BasicDrawableArchive, DrawableIconTemplates, DrawModule as ClientDrawModule, TerrainDecalType,
};
use crate::effects::particle_manager::{ParticleSystemManager, get_particle_system_manager_mut};
use game_engine::common::bit_flags::{ModelConditionBitFlags, ModelConditionFlags};
use game_engine::common::thing::module::{BaseModuleData, Module, ModuleInterfaceType};
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Debug)]
struct ConditionProbe(Arc<AtomicU32>);
impl ClientDrawModule for ConditionProbe {
    fn replace_model_condition_state(&mut self, _: &ModelConditionBitFlags) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
#[derive(Debug)]
struct NextCu {
    actual: Box<dyn ClientDrawModule>,
    conditions: Arc<AtomicU32>,
    at_first_cu: Arc<AtomicU32>,
}
impl ClientDrawModule for NextCu {
    fn drawable_module_type_index(&self) -> usize {
        self.actual.drawable_module_type_index()
    }
    fn logic_module_mut(&mut self) -> Option<&mut dyn Module> {
        let _ = self.at_first_cu.compare_exchange(
            u32::MAX,
            self.conditions.load(Ordering::SeqCst),
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
        self.actual.logic_module_mut()
    }
}
fn template() -> ThingTemplate {
    let mut template = ThingTemplate::new();
    template.set_template_name("ReceivingConditionPhase".into());
    template.add_client_update_module_info(
        "AnimatedParticleSysBoneClientUpdate".into(),
        "ActualCU".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(BaseModuleData::new()),
        ModuleInterfaceType::CLIENT_UPDATE,
    );
    template
}
fn basic(client: &mut GameClient, id: DrawableId) -> &mut BasicDrawable {
    client
        .find_drawable_by_id_mut(id)
        .unwrap()
        .as_any_mut()
        .downcast_mut()
        .unwrap()
}
struct Observation {
    at_next_cu: u32,
    after_draw: u32,
    after_skipped_draw: u32,
    after_next_draw: u32,
    peer: u32,
    present: bool,
    fade_elapsed: Option<u32>,
    cu_life: Option<u32>,
    saved_archive: Option<(BasicDrawableArchive, BasicDrawableArchive)>,
}
fn assert_live(observed: &Observation, decal: bool) {
    assert_eq!(
        observed.at_next_cu,
        u32::from(decal),
        "only the decal branch may apply Draw conditions before the next actual CU"
    );
    assert!(observed.present);
    assert_eq!(observed.fade_elapsed, Some(1));
    assert_eq!(observed.cu_life, Some(1));
    assert_eq!(
        observed.after_draw, 1,
        "visible native Draw applies pending conditions once"
    );
    assert_eq!(
        observed.after_skipped_draw, 1,
        "repeated/frozen Draw cannot apply new conditions"
    );
    assert_eq!(
        observed.after_next_draw, 2,
        "next admitted Draw applies the new condition"
    );
    assert_eq!(observed.peer, 0);
}
#[test]
fn receiving_native_draw_applies_conditions_without_an_earlier_cu() {
    crate::test_support::ensure_ambient_host();
    use game_engine::common::thing::draw_module_data::ModelConditionInfo;
    let mut template = template();
    let mut data = W3DModelDrawModuleData::new();
    let mut state = ModelConditionInfo::new();
    state.model_name = "NONE".into();
    data.condition_states.push(state);
    data.default_state = 0;
    template.add_draw_module_info(
        "W3DModelDraw".into(),
        "ActualDraw".into(),
        game_engine::common::thing::module::ModuleDataHandle::new(data),
        ModuleInterfaceType::DRAW,
    );
    let mut client = GameClient::new().unwrap();
    let mut peer = GameClient::new().unwrap();
    let id = client.create_drawable_from_template(&template).unwrap();
    let peer_id = peer.create_drawable_from_template(&template).unwrap();
    assert_eq!(id, peer_id);
    let conditions = Arc::new(AtomicU32::new(0));
    let peer_conditions = Arc::new(AtomicU32::new(0));
    basic(&mut client, id).add_draw_module(Box::new(ConditionProbe(conditions.clone())));
    basic(&mut peer, peer_id).add_draw_module(Box::new(ConditionProbe(peer_conditions.clone())));
    let mut particles = ParticleSystemManager::new();
    client.set_frame(30);
    client
        .run_native_draw_particle_phase_with_services(
            &mut particles,
            None,
            &[],
            NativeParticleFrames {
                logic_frame: 4,
                client_frame: 30,
            },
            true,
            false,
        )
        .unwrap();
    assert_eq!(
        conditions.load(Ordering::SeqCst),
        1,
        "native Draw itself must apply conditions without relying on an earlier CU"
    );
    basic(&mut client, id).set_model_condition_state(ModelConditionFlags::MOVING);
    basic(&mut client, id).set_visible(false);
    client
        .run_native_draw_particle_phase_with_services(
            &mut particles,
            None,
            &[],
            NativeParticleFrames {
                logic_frame: 4,
                client_frame: 30,
            },
            true,
            false,
        )
        .unwrap();
    assert_eq!(
        conditions.load(Ordering::SeqCst),
        1,
        "invisible Draw retains dirty state"
    );
    basic(&mut client, id).set_visible(true);
    client
        .run_native_draw_particle_phase_with_services(
            &mut particles,
            None,
            &[],
            NativeParticleFrames {
                logic_frame: 4,
                client_frame: 30,
            },
            true,
            false,
        )
        .unwrap();
    assert_eq!(conditions.load(Ordering::SeqCst), 2);
    assert_eq!(peer_conditions.load(Ordering::SeqCst), 0);
    assert_eq!(particles.system_count(), 0);
    client.try_invalidate_presentation_drawable_world().unwrap();
    peer.try_invalidate_presentation_drawable_world().unwrap();
}
