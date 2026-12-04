//! LeafletDropBehavior - Rust conversion of C++ LeafletDropBehavior
//!
//! Drops leaflets and disables enemy infantry/vehicles in range.

use crate::common::DisabledType;
use crate::common::xfer::XferExt;
use crate::common::{
    AsciiString, Bool, Coord3D, ModuleData, ObjectID, Real, Relationship, UnsignedInt, XferVersion,
};
use crate::helpers::{TheGameLogic, TheParticleSystemManager, ThePartitionManager};
use crate::modules::{
    BehaviorModuleInterface, DieModuleInterface, UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::Object as GameObject;
use crate::object::behavior::behavior_module::BehaviorModuleData;
use crate::object::registry::OBJECT_REGISTRY;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer};
use std::sync::{Arc, RwLock, Weak};

/// Wave 393: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

#[derive(Clone, Debug)]
pub struct LeafletDropBehaviorModuleData {
    pub base: BehaviorModuleData,
    pub delay_frames: UnsignedInt,
    pub disabled_duration: UnsignedInt,
    pub radius: Real,
    pub leaflet_fx_particle_system: Option<AsciiString>,
}

impl Default for LeafletDropBehaviorModuleData {
    fn default() -> Self {
        Self {
            base: BehaviorModuleData::default(),
            delay_frames: 1,
            disabled_duration: 0,
            radius: 60.0,
            leaflet_fx_particle_system: None,
        }
    }
}

crate::impl_behavior_module_data_via_base!(LeafletDropBehaviorModuleData, base);

impl LeafletDropBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, LEAFLET_DROP_BEHAVIOR_FIELDS)
    }
}

fn parse_duration_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(UnsignedInt),
    tokens: &[&str],
) -> Result<(), INIError> {
    setter(INI::parse_duration_unsigned_int(required_value(tokens)?)?);
    Ok(())
}

fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_real_field(
    _ini: &mut INI,
    setter: &mut dyn FnMut(Real),
    tokens: &[&str],
) -> Result<(), INIError> {
    setter(INI::parse_real(required_value(tokens)?)?);
    Ok(())
}

fn parse_leaflet_fx_particle_system(
    _ini: &mut INI,
    data: &mut LeafletDropBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    if token.eq_ignore_ascii_case("NONE") {
        data.leaflet_fx_particle_system = None;
    } else {
        data.leaflet_fx_particle_system = Some(AsciiString::from(token));
    }
    Ok(())
}

const LEAFLET_DROP_BEHAVIOR_FIELDS: &[FieldParse<LeafletDropBehaviorModuleData>] = &[
    FieldParse {
        token: "Delay",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.delay_frames = v, tokens)
        },
    },
    FieldParse {
        token: "DisabledDuration",
        parse: |ini, data, tokens| {
            parse_duration_field(ini, &mut |v| data.disabled_duration = v, tokens)
        },
    },
    FieldParse {
        token: "AffectRadius",
        parse: |ini, data, tokens| parse_real_field(ini, &mut |v| data.radius = v, tokens),
    },
    FieldParse {
        token: "LeafletFXParticleSystem",
        parse: parse_leaflet_fx_particle_system,
    },
];

/// C++ `distCalcProc_BoundaryAndBoundary_3D` for LeafletDropBehavior's point
/// query: the source Object is passed as a raw position, so only the victim is
/// center-lifted and only the victim bounding-sphere radius is subtracted.
/// Admission is strictly below the squared radius (PartitionManager.cpp:908).
fn point_query_within_bounding_sphere_3d_strictly(
    source_pos: &Coord3D,
    target_pos: &Coord3D,
    target_center_z_delta: Real,
    target_bounding_sphere_radius: Real,
    radius: Real,
) -> bool {
    let dx = target_pos.x - source_pos.x;
    let dy = target_pos.y - source_pos.y;
    let dz = (target_pos.z + target_center_z_delta) - source_pos.z;
    let center_distance = (dx * dx + dy * dy + dz * dz).sqrt();
    let boundary_distance = (center_distance - target_bounding_sphere_radius.max(0.0)).max(0.0);
    boundary_distance * boundary_distance < radius * radius
}

#[derive(Debug)]
pub struct LeafletDropBehavior {
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    start_frame: UnsignedInt,
    fx_fired: Bool,
}

impl LeafletDropBehavior {
    pub fn new_with_module_data(object: Arc<RwLock<GameObject>>, module_data: game_engine::common::thing::module::ModuleDataHandle) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let delay = {
            let guard = module_data.read();
            guard.as_any().downcast_ref::<LeafletDropBehaviorModuleData>().ok_or("Invalid module data")?.delay_frames
        };
        let now = TheGameLogic::get_frame();
        Ok(Self {
            object_id: object.read().ok().map(|g| g.get_id()).unwrap_or(crate::common::INVALID_ID),
            module_data,
            start_frame: now.wrapping_add(delay),
            fx_fired: false,
        })
    }


    fn do_disable_attack(&self, obj: &GameObject) {
        // Wave 393: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let Some(partition) = ThePartitionManager::get() else {
            return;
        };
        let now = TheGameLogic::get_frame();
        let guard = self.module_data.read();
        let data = guard.as_any().downcast_ref::<LeafletDropBehaviorModuleData>().expect("LeafletDropBehavior module data type");
        let radius = data.radius;
        if radius <= 0.0 {
            return;
        }
        let source_pos = *obj.get_position();
        // The shared bridge is an inclusive superset. LeafletDropBehavior must
        // retain PartitionManager's strict `<` admission exactly, so re-check
        // each candidate before applying the behavior effect.
        let candidates = partition.get_objects_in_range_boundary_3d(obj.get_position(), radius);

        for id in candidates {
            if id == obj.get_id() {
                continue;
            }

            let duration = data.disabled_duration;
            let _ = OBJECT_REGISTRY.with_object_mut(id, |target| {
                let target_pos = *target.get_position();
                let geometry = target.get_geometry_info();
                if !point_query_within_bounding_sphere_3d_strictly(
                    &source_pos,
                    &target_pos,
                    geometry.get_z_delta_to_center_position(),
                    geometry.get_bounding_sphere_radius(),
                    radius,
                ) {
                    return;
                }
                if !(target.is_kind_of(crate::common::KindOf::Infantry)
                    || target.is_kind_of(crate::common::KindOf::Vehicle))
                {
                    return;
                }
                if target.relationship_to(obj) != Relationship::Enemies {
                    return;
                }
                target.set_disabled_until(DisabledType::DisabledEmp, now.wrapping_add(duration));
            });
        }
    }
}

impl UpdateModuleInterface for LeafletDropBehavior {
    fn update_simple(&mut self) -> UpdateSleepTime {
        // Wave 393: empty dual-world → Forever.
        if dual_world_registry_unavailable() {
            return UpdateSleepTime::Forever;
        }

        let Some(obj_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return UpdateSleepTime::None;
        };
        let Ok(obj) = obj_arc.read() else {
            return UpdateSleepTime::None;
        };

        if !self.fx_fired {
            if let Some(manager) = TheParticleSystemManager::get() {
                let guard = self.module_data.read();
                let data = guard.as_any().downcast_ref::<LeafletDropBehaviorModuleData>().expect("LeafletDropBehavior module data type");
                if let Some(name) = data.leaflet_fx_particle_system.as_ref() {
                    if let Some(id) = manager.create_particle_system(Some(name.as_ref())) {
                        manager.attach_particle_system_to_object(id, obj.get_id());
                    }
                }
            }
            self.fx_fired = true;
        }

        let now = TheGameLogic::get_frame();
        if now < self.start_frame {
            return UpdateSleepTime::Forever;
        }

        self.do_disable_attack(&obj);
        UpdateSleepTime::None
    }
}

impl DieModuleInterface for LeafletDropBehavior {
    fn on_die(
        &mut self,
        _damage: &crate::damage::DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 393: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        if let Some(obj_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) {
            if let Ok(obj) = obj_arc.read() {
                self.do_disable_attack(&obj);
            }
        }
        Ok(())
    }
}

impl BehaviorModuleInterface for LeafletDropBehavior {
    fn get_module_name(&self) -> &'static str {
        "LeafletDropBehavior"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_die(&mut self) -> Option<&mut dyn DieModuleInterface> {
        Some(self)
    }
}

impl Snapshotable for LeafletDropBehavior {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let _ = xfer;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to xfer version: {:?}", e))?;
        xfer.xfer_unsigned_int(&mut self.start_frame)
            .map_err(|e| format!("Failed to xfer start_frame: {:?}", e))?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

pub struct LeafletDropBehaviorFactory;
impl LeafletDropBehaviorFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(LeafletDropBehavior::new_with_module_data(thing, module_data)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaflet_drop_fields_use_cpp_ini_token_handling() {
        let mut data = LeafletDropBehaviorModuleData::default();
        let mut ini = INI::new();

        parse_duration_field(&mut ini, &mut |v| data.delay_frames = v, &["=", "1s"])
            .expect("delay");
        parse_duration_field(
            &mut ini,
            &mut |v| data.disabled_duration = v,
            &["=", "2500ms"],
        )
        .expect("disabled duration");
        parse_real_field(&mut ini, &mut |v| data.radius = v, &["=", "90.5f"]).expect("radius");
        parse_leaflet_fx_particle_system(&mut ini, &mut data, &["=", "LeafletFX"])
            .expect("particle system");

        assert_eq!(data.delay_frames, 30);
        assert_eq!(data.disabled_duration, 75);
        assert!((data.radius - 90.5).abs() < f32::EPSILON);
        assert_eq!(
            data.leaflet_fx_particle_system.as_ref().map(|s| s.as_str()),
            Some("LeafletFX")
        );
    }

    #[test]
    fn leaflet_drop_rejects_missing_values_and_none_clears_particle_template() {
        let mut data = LeafletDropBehaviorModuleData::default();
        let mut ini = INI::new();

        let err =
            parse_duration_field(&mut ini, &mut |_| {}, &["="]).expect_err("missing duration");
        assert!(matches!(err, INIError::InvalidData));

        data.leaflet_fx_particle_system = Some(AsciiString::from("LeafletFX"));
        parse_leaflet_fx_particle_system(&mut ini, &mut data, &["=", "NONE"]).expect("none");
        assert!(data.leaflet_fx_particle_system.is_none());
    }

    #[test]
    fn leaflet_point_query_uses_bounding_sphere_3d_strictly() {
        let source = Coord3D::new(0.0, 0.0, 0.0);
        assert!(point_query_within_bounding_sphere_3d_strictly(
            &source,
            &Coord3D::new(0.0, 0.0, 109.0),
            0.0,
            0.0,
            110.0,
        ));
        assert!(!point_query_within_bounding_sphere_3d_strictly(
            &source,
            &Coord3D::new(0.0, 0.0, 110.0),
            0.0,
            0.0,
            110.0,
        ));
        assert!(!point_query_within_bounding_sphere_3d_strictly(
            &source,
            &Coord3D::new(0.0, 0.0, 105.0),
            5.0,
            0.0,
            110.0,
        ));
        assert!(point_query_within_bounding_sphere_3d_strictly(
            &source,
            &Coord3D::new(0.0, 0.0, 110.5),
            0.0,
            1.0,
            110.0,
        ));
    }
}
