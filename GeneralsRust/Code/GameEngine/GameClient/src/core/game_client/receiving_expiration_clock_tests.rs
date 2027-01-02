//! Original Drawable deadlines use Logic time; flashing uses Client time.
use super::*;
use crate::drawable::drawable::{BasicDrawableArchive, DrawableIconTemplates};
use crate::effects::particle_manager::{ParticleSystemManager, get_particle_system_manager_mut};
use game_engine::common::thing::module::{BaseModuleData, ModuleInterfaceType};
use crate::drawable::update::AnimatedParticleSysBoneClientUpdateModule;

fn expiration_template() -> ThingTemplate {
    let mut template = ThingTemplate::new();
    template.set_template_name("ReceivingLogicExpiration".into());
    for tag in ["ExpirationFirst", "ExpirationSecond"] {
        template.add_client_update_module_info(
            "AnimatedParticleSysBoneClientUpdate".into(),
            tag.into(),
            game_engine::common::thing::module::ModuleDataHandle::new(BaseModuleData::new()),
            ModuleInterfaceType::CLIENT_UPDATE,
        );
    }
    template
}

#[derive(Debug)]
struct DrawableObservation {
    lives: Vec<u32>,
    tint: Vector3,
    expiration: u32,
}

fn observe(client: &mut GameClient, id: DrawableId) -> Option<DrawableObservation> {
    let drawable = client
        .find_drawable_by_id_mut(id)?
        .as_any_mut()
        .downcast_mut::<BasicDrawable>()?;
    let tint = drawable.get_tint_color();
    let expiration = drawable.capture_xfer_visuals().expiration_date;
    let lives = drawable
        .get_draw_modules_mut()
        .iter_mut()
        .filter_map(|slot| {
            slot.logic_module_mut()
                .and_then(|module| {
                    module
                        .as_any_mut()
                        .downcast_mut::<AnimatedParticleSysBoneClientUpdateModule>()
                })
                .map(|module| module.life())
        })
        .collect();
    Some(DrawableObservation {
        lives,
        tint,
        expiration,
    })
}

fn set_deadline_and_flash(
    client: &mut GameClient,
    id: DrawableId,
    deadline: u32,
) -> Result<(), String> {
    let drawable = client
        .find_drawable_by_id_mut(id)
        .and_then(|drawable| drawable.as_any_mut().downcast_mut::<BasicDrawable>())
        .ok_or_else(|| "factory-created receiving Drawable is absent".to_string())?;
    drawable.set_expiration_frame(deadline);
    drawable.color_flash(Vector3::new(1., 0., 0.), 4);
    Ok(())
}

fn capture_drawable_archive(
    client: &mut GameClient,
    id: DrawableId,
) -> Result<BasicDrawableArchive, String> {
    let drawable = client
        .find_drawable_by_id_mut(id)
        .and_then(|drawable| drawable.as_any_mut().downcast_mut::<BasicDrawable>())
        .ok_or_else(|| "native Drawable archive source is absent".to_string())?;
    drawable.capture_archive()
}

struct ExpirationObservations {
    stages: Vec<Option<DrawableObservation>>,
    peer: Option<DrawableObservation>,
    archive_round_trip: Option<(BasicDrawableArchive, BasicDrawableArchive)>,
}

fn assert_logic_expiration(observed: &ExpirationObservations) {
    // Drawable.cpp1148/1209 uses Logic time. Client30 alone cannot expire4.
    assert!(
        observed.stages[0].is_some(),
        "deadline4 must survive Logic3 even when the actual Client clock is30"
    );
    let before = observed.stages[0].as_ref().unwrap();
    assert_eq!(before.expiration, 4);
    assert_eq!(before.lives, [1, 1], "actual installed CU modules ran");
    assert!(
        before.tint.x > 0.,
        "Client30 is a flash boundary even though Logic3 is not"
    );
    assert!(
        observed.stages[1].is_some(),
        "a second Client offer at the same Logic3 cannot expire deadline4"
    );
    assert_eq!(observed.stages[1].as_ref().unwrap().lives, [2, 2]);
    assert!(
        observed.stages[2].is_none(),
        "Logic4 retires deadline4 on the actual public shell path"
    );
    let peer = observed.peer.as_ref().expect("same-ID peer remains live");
    assert_eq!(peer.lives, [0, 0]);
    assert_eq!(peer.tint, Vector3::zero());
    assert_eq!(peer.expiration, 0);
}

fn deadline_offers() -> [NativeParticleFrames; 3] {
    [
        NativeParticleFrames {
            logic_frame: 3,
            client_frame: 30,
        },
        NativeParticleFrames {
            logic_frame: 3,
            client_frame: 31,
        },
        NativeParticleFrames {
            logic_frame: 4,
            client_frame: 45,
        },
    ]
}

