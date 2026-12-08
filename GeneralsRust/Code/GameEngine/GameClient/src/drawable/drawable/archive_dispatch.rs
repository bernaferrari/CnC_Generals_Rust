//! Concrete drawable-module continuation dispatch owned by GameClient.
//!
//! GameLogic exposes only the narrow continuation trait. This crate owns the
//! concrete client-update classes, so the downcast dispatch lives here too.

use game_engine::common::thing::module::Module;
use gamelogic::object::draw::drawable_archive::DrawableContinuation;
use generals_presentation::drawable_state::DrawableModuleState;

macro_rules! dispatch_continuation {
    ($module:expr, $downcast:ident, $run:expr; $($ty:ty),+ $(,)?) => {
        $(if let Some(module) = $module.$downcast::<$ty>() {
            return $run(module);
        })+
    };
}

macro_rules! with_stateful_module {
    ($module:expr, $downcast:ident, $run:expr) => {{
        use crate::drawable::update::{
            BeaconClientUpdateModule, SwayClientUpdateModule,
        };
        use gamelogic::object::draw::{
            W3DDebrisDraw, W3DDependencyModelDraw, W3DModelDraw, W3DOverlordAircraftDraw,
            W3DOverlordTankDraw, W3DOverlordTruckDraw, W3DPoliceCarDraw, W3DRopeDraw,
            W3DScienceModelDraw, W3DSupplyDraw, W3DTankDraw, W3DTankTruckDraw, W3DTruckDraw,
        };
        use gamelogic::object::update::laser_update::LaserUpdateModule;
        dispatch_continuation!($module, $downcast, $run;
            BeaconClientUpdateModule,
            LaserUpdateModule,
            SwayClientUpdateModule,
            W3DDebrisDraw,
            W3DDependencyModelDraw,
            W3DModelDraw,
            W3DOverlordAircraftDraw,
            W3DOverlordTankDraw,
            W3DOverlordTruckDraw,
            W3DPoliceCarDraw,
            W3DRopeDraw,
            W3DScienceModelDraw,
            W3DSupplyDraw,
            W3DTankDraw,
            W3DTankTruckDraw,
            W3DTruckDraw,
        );
    }};
}

pub fn capture_drawable_module_state(
    module: &dyn Module,
) -> Result<Option<DrawableModuleState>, String> {
    with_stateful_module!(
        module.as_any(),
        downcast_ref,
        |module: &dyn DrawableContinuation| { module.capture().map(Some) }
    );

    use crate::drawable::update::AnimatedParticleSysBoneClientUpdateModule;
    use gamelogic::object::draw::{
        W3DDefaultDraw, W3DLaserDraw, W3DProjectileStreamDraw, W3DPropDraw, W3DTracerDraw,
        W3DTreeDraw,
    };
    let module_type = module.as_any();
    if module_type.is::<W3DDefaultDraw>()
        || module_type.is::<W3DLaserDraw>()
        || module_type.is::<W3DProjectileStreamDraw>()
        || module_type.is::<W3DPropDraw>()
        || module_type.is::<W3DTracerDraw>()
        || module_type.is::<W3DTreeDraw>()
        || module_type.is::<AnimatedParticleSysBoneClientUpdateModule>()
    {
        return Ok(None);
    }

    Err("unregistered drawable module continuation".to_owned())
}

pub fn restore_drawable_module_state(
    module: &mut dyn Module,
    state: &DrawableModuleState,
) -> Result<(), String> {
    with_stateful_module!(
        module.as_any_mut(),
        downcast_mut,
        |module: &mut dyn DrawableContinuation| { module.restore(state) }
    );
    Err("unregistered drawable module continuation".to_owned())
}
