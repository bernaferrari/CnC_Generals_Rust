//! NeutronBlastBehavior - Rust conversion of C++ NeutronBlastBehavior
//!
//! Creates a neutron blast when the object dies:
//! - Kills infantry instantly
//! - Kills contained passengers
//! - Makes vehicles unmanned (or destroys combat bikes)
//! - Optionally affects airborne targets and allies

use crate::ai::CommandSourceType;
use crate::common::{
    Bool, KindOf, ModuleData, ObjectID, PLAYERMASK_ALL, Real, Relationship, UnsignedInt,
    XferVersion,
};
use crate::damage::DamageInfo;
use crate::helpers::{TheGameLogic, ThePartitionManager};
use crate::modules::{
    AIUpdateInterfaceExt, BehaviorModuleInterface, DieModuleInterface, UpdateModuleInterface,
    UpdateSleepTime,
};
use crate::object::DrawableArcExt;
use crate::object::Object as GameObject;
use crate::object::behavior::behavior_module::{BehaviorModuleData, xfer_update_module_base_state};
use crate::object::draw::TerrainDecalType;
use crate::object::registry::OBJECT_REGISTRY;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer};
use std::sync::{Arc, RwLock, Weak};

/// Wave 327: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

#[derive(Clone, Debug)]
pub struct NeutronBlastBehaviorModuleData {
    pub base: BehaviorModuleData,
    pub blast_radius: Real,
    pub is_affect_airborne: Bool,
    pub affect_allies: Bool,
}

impl Default for NeutronBlastBehaviorModuleData {
    fn default() -> Self {
        Self {
            base: BehaviorModuleData::default(),
            blast_radius: 10.0,
            is_affect_airborne: true,
            affect_allies: true,
        }
    }
}

crate::impl_behavior_module_data_via_base!(NeutronBlastBehaviorModuleData, base);

impl NeutronBlastBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, NEUTRON_BLAST_BEHAVIOR_FIELDS)
    }
}

fn first_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

const NEUTRON_BLAST_BEHAVIOR_FIELDS: &[FieldParse<NeutronBlastBehaviorModuleData>] = &[
    FieldParse {
        token: "BlastRadius",
        parse: |_, data, tokens| {
            data.blast_radius = INI::parse_real(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "AffectAirborne",
        parse: |_, data, tokens| {
            data.is_affect_airborne = INI::parse_bool(first_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "AffectAllies",
        parse: |_, data, tokens| {
            data.affect_allies = INI::parse_bool(first_value(tokens)?)?;
            Ok(())
        },
    },
];

pub struct NeutronBlastBehavior {
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataView<NeutronBlastBehaviorModuleData>,
    next_call_frame_and_phase: UnsignedInt,
}

impl NeutronBlastBehavior {
    pub fn new_with_module_data(object: Arc<RwLock<GameObject>>, data: game_engine::common::thing::module::ModuleDataHandle) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !data.is::<NeutronBlastBehaviorModuleData>() { return Err("Invalid module data".into()); }
        Ok(Self {
            object_id: object.read().ok().map(|g| g.get_id()).unwrap_or(crate::common::INVALID_ID),
            module_data: game_engine::common::thing::module::ModuleDataView::new(data, |data| data.as_any().downcast_ref::<NeutronBlastBehaviorModuleData>().expect("NeutronBlastBehavior module data type")),
            next_call_frame_and_phase: 0,
        })
    }


    fn neutron_blast_to_object(&self, source_id: ObjectID, target_id: ObjectID) {
        // Wave 327: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        if !self.module_data.read().affect_allies {
            let is_ally = OBJECT_REGISTRY
                .with_object(source_id, |source| {
                    OBJECT_REGISTRY.with_object(target_id, |target| {
                        matches!(source.relationship_to(target), Relationship::Allies)
                    })
                })
                .flatten()
                .unwrap_or(false);
            if is_ally {
                return;
            }
        }

        // C++ NeutonBlastBehavior.cpp:95-120: check dead/infantry, then invoke
        // the virtual contain->killAllContained() (without holding target's
        // write lock so removal callbacks cannot deadlock; for OverlordContain
        // this only kills the redirected bunker's occupants, never the rider).
        let contain_to_kill = OBJECT_REGISTRY
            .with_object_mut(target_id, |target| {
                if target.is_effectively_dead() {
                    return None;
                }

                if target.is_kind_of(KindOf::Infantry) {
                    target.kill(None, None);
                }

                target.get_contain()
            })
            .flatten();

        if let Some(contain) = contain_to_kill {
            if let Ok(mut contain_guard) = contain.lock() {
                let _ = contain_guard.kill_all_contained();
            }
        }

        let _ = OBJECT_REGISTRY.with_object_mut(target_id, |target| {
            if target.is_effectively_dead() {
                return;
            }

            if target.is_kind_of(KindOf::Vehicle) && !target.is_kind_of(KindOf::Drone) {
                if target.is_kind_of(KindOf::CliffJumper) {
                    target.kill(None, None);
                    return;
                }

                target.set_disabled_unmanned();

                if let Some(ai) = target.get_ai() {
                    ai.ai_idle(CommandSourceType::FromAi);
                }

                let _ = TheGameLogic::deselect_object(target, PLAYERMASK_ALL, true);

                if let Some(drawable) = target.get_drawable() {
                    drawable.set_terrain_decal(TerrainDecalType::None);
                }

                target.set_team_to_neutral();
            }
        });
    }
}

impl UpdateModuleInterface for NeutronBlastBehavior {
    fn update_simple(&mut self) -> UpdateSleepTime {
        UpdateSleepTime::Forever
    }
}

impl DieModuleInterface for NeutronBlastBehavior {
    fn on_die(
        &mut self,
        _damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 327: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }
        let Some((source_id, source_pos, source_off_map)) =
            (if self.object_id == crate::common::INVALID_ID {
                None
            } else {
                crate::object::registry::OBJECT_REGISTRY.with_object(self.object_id, |source| {
                    (source.get_id(), *source.get_position(), source.is_off_map())
                })
            })
        else {
            return Ok(());
        };
        let hit_air = self.module_data.read().is_affect_airborne;

        let Some(partition) = ThePartitionManager::get() else {
            return Ok(());
        };

        let candidates = partition.get_objects_in_range(&source_pos, self.module_data.read().blast_radius);
        for id in candidates {
            if id == source_id {
                continue;
            }
            let passes = OBJECT_REGISTRY
                .with_object(id, |target| {
                    if target.is_effectively_dead() {
                        return false;
                    }
                    if target.is_off_map() != source_off_map {
                        return false;
                    }
                    if !hit_air
                        && (target.is_kind_of(KindOf::Aircraft) || target.is_airborne_target())
                    {
                        return false;
                    }
                    true
                })
                .unwrap_or(false);
            if !passes {
                continue;
            }

            self.neutron_blast_to_object(source_id, id);
        }

        Ok(())
    }
}

impl BehaviorModuleInterface for NeutronBlastBehavior {
    fn get_module_name(&self) -> &'static str {
        "NeutronBlastBehavior"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_die(&mut self) -> Option<&mut dyn DieModuleInterface> {
        Some(self)
    }
}

impl Snapshotable for NeutronBlastBehavior {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|err| err.to_string())?;

        let mut next_call_frame_and_phase = self.next_call_frame_and_phase;
        xfer_update_module_base_state(xfer, &mut next_call_frame_and_phase)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|err| err.to_string())?;

        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

pub struct NeutronBlastBehaviorFactory;
impl NeutronBlastBehaviorFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(NeutronBlastBehavior::new_with_module_data(thing, module_data)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contain_module_overrides::ContainModuleDataAdapter;
    use crate::object::contain::open_contain::{OpenContain, OpenContainModuleData};
    use crate::object::contain::overlord_contain::{OverlordContain, OverlordContainModuleData};
    use game_engine::common::thing::module::ModuleDataHandle;
    use std::sync::Mutex;

    #[test]
    fn neutron_blast_calls_virtual_kill_all_contained_preserving_overlord_rider() {
        let _serial = crate::test_sync::lock();
        let common = Arc::new(game_engine::common::common_services::CommonServices::new());
        let stores = crate::system::engine_stores::new_for_world();
        let services = Arc::clone(stores.services());
        game_engine::common::common_services::with_common_services(&common, || {
            crate::system::engine_stores::with_active_stores(&stores, || {
                let source = Arc::new(RwLock::new(GameObject::new_test(9101, 100.0)));
                let overlord = Arc::new(RwLock::new(GameObject::new_test(9102, 500.0)));
                let bunker = Arc::new(RwLock::new(GameObject::new_test(9103, 300.0)));
                let occupant = Arc::new(RwLock::new(GameObject::new_test(9104, 100.0)));
                for (id, obj) in [
                    (9101, &source),
                    (9102, &overlord),
                    (9103, &bunker),
                    (9104, &occupant),
                ] {
                    services.object_registry().register_object(id, obj);
                }

                // Bunker contains occupant.
                let mut bunker_contain = OpenContain::new(
                    Arc::downgrade(&bunker),
                    ModuleDataHandle::new(ContainModuleDataAdapter::new(
                        OpenContainModuleData::default(),
                    )),
                )
                .unwrap();
                bunker_contain.bind_owning_world(&Arc::downgrade(&services));
                bunker_contain
                    .add_to_contain_list(9104)
                    .expect("occupant added to bunker");
                bunker
                    .write()
                    .unwrap()
                    .set_contain(Some(Arc::new(Mutex::new(bunker_contain))));

                // Overlord carries bunker and redirects contain to it.
                let overlord_data = OverlordContainModuleData::default();
                let mut overlord_contain = OverlordContain::new(
                    Arc::downgrade(&overlord),
                    ModuleDataHandle::new(ContainModuleDataAdapter::new(overlord_data)),
                )
                .unwrap();
                overlord_contain
                    .base
                    .base
                    .bind_owning_world(&Arc::downgrade(&services));
                overlord_contain
                    .base
                    .base
                    .add_to_contain_list(9103)
                    .expect("bunker added to overlord");
                overlord_contain
                    .activate_redirected_contain()
                    .expect("redirection activates");
                overlord
                    .write()
                    .unwrap()
                    .set_contain(Some(Arc::new(Mutex::new(overlord_contain))));

                let blast_data = ModuleDataHandle::new(NeutronBlastBehaviorModuleData::default());
                let blast =
                    NeutronBlastBehavior::new_with_module_data(source.clone(), blast_data).unwrap();
                blast.neutron_blast_to_object(9101, 9102);

                assert!(
                    occupant.read().unwrap().is_effectively_dead(),
                    "redirected bunker passenger must be killed by neutron blast"
                );
                assert!(
                    !bunker.read().unwrap().is_effectively_dead(),
                    "Overlord rider (bunker) must survive killAllContained like C++ OverlordContain.cpp:386-392"
                );

                for id in [9101, 9102, 9103, 9104] {
                    services.object_registry().unregister_object(id);
                }
            });
        });
    }
}
