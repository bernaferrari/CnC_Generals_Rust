use game_engine::common::thing::module::Module;
use generals_presentation::drawable_state::DrawableModuleState;

pub(crate) trait DrawableContinuation {
    fn capture(&self) -> Result<DrawableModuleState, String>;
    fn restore(&mut self, state: &DrawableModuleState) -> Result<(), String>;
}

macro_rules! delegate_model_continuation {
    ($ty:ty) => {
        impl super::drawable_archive::DrawableContinuation for $ty {
            fn capture(
                &self,
            ) -> Result<generals_presentation::drawable_state::DrawableModuleState, String> {
                self.base.capture()
            }

            fn restore(
                &mut self,
                state: &generals_presentation::drawable_state::DrawableModuleState,
            ) -> Result<(), String> {
                self.base.restore(state)
            }
        }
    };
}

pub(crate) use delegate_model_continuation;

macro_rules! dispatch_continuation {
    ($module:expr, $downcast:ident, $run:expr; $($ty:ty),+ $(,)?) => {
        $(if let Some(module) = $module.$downcast::<$ty>() {
            return $run(module);
        })+
    };
}

// Only module classes admitted by GameClient's template factory appear here.
macro_rules! with_stateful_module {
    ($module:expr, $downcast:ident, $run:expr) => {{
        use super::{
            w3d_debris_draw::W3DDebrisDraw,
            w3d_dependency_model_draw::W3DDependencyModelDraw,
            w3d_model_draw::W3DModelDraw,
            w3d_overlord_aircraft_draw::W3DOverlordAircraftDraw,
            w3d_overlord_tank_draw::W3DOverlordTankDraw,
            w3d_overlord_truck_draw::W3DOverlordTruckDraw,
            w3d_police_car_draw::W3DPoliceCarDraw,
            w3d_rope_draw::W3DRopeDraw,
            w3d_science_model_draw::W3DScienceModelDraw,
            w3d_supply_draw::W3DSupplyDraw,
            w3d_tank_draw::W3DTankDraw,
            w3d_tank_truck_draw::W3DTankTruckDraw,
            w3d_truck_draw::W3DTruckDraw,
        };
        use crate::object::update::{
            beacon_client_update::BeaconClientUpdateModule, laser_update::LaserUpdateModule,
            sway_client_update::SwayClientUpdateModule,
        };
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

    use super::{
        w3d_default_draw::W3DDefaultDraw, w3d_laser_draw::W3DLaserDraw,
        w3d_projectile_stream_draw::W3DProjectileStreamDraw, w3d_prop_draw::W3DPropDraw,
        w3d_tracer_draw::W3DTracerDraw, w3d_tree_draw::W3DTreeDraw,
    };
    use crate::object::update::animated_particle_sys_bone_client_update::AnimatedParticleSysBoneClientUpdateModule;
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
