//! Port of `GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Behavior/InstantDeathBehavior.cpp`.

use std::sync::{Arc, RwLock};

use crate::common::{GameLogicRandomValue, TheFXListStore, TheObjectCreationListStore};
use crate::damage::DamageInfo;
use crate::effects::ObjectCreationList;
use crate::helpers::{TheGameLogic, TheWeaponStore};
use crate::object::Object;
use crate::object::die::{DieModule, DieModuleInterface};
use crate::weapon::with_weapon_store;
pub use generals_sim::object::instant_death_behavior::InstantDeathBehaviorModuleData;

#[derive(Debug)]
pub struct InstantDeathBehavior {
    base: DieModule<InstantDeathBehaviorModuleData>,
}

impl InstantDeathBehavior {
    pub fn new(
        object: Arc<RwLock<Object>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        Self {
            base: DieModule::new(object, module_data),
        }
    }
}

impl DieModuleInterface for InstantDeathBehavior {
    fn on_die(&mut self, object: &mut Object, damage_info: &DamageInfo) {
        let data_handle = self.base.module_data.clone();
        let data = data_handle.read();
        if !self.is_die_applicable(
            object,
            damage_info,
            &data.base.die_mux_data,
        ) {
            return;
        }

        if let Some(ai) = object.get_ai_update_interface() {
            let Ok(mut ai_guard) = ai.lock() else {
                return;
            };
            if ai_guard.is_ai_in_dead_state() {
                return;
            }
            ai_guard.mark_as_dead();
        }

        let object_arc = self.base.get_object();

        if let Some(ref object_arc) = object_arc {
            if !data.fx.is_empty() {
                let idx = GameLogicRandomValue(0, data.fx.len() as i32 - 1) as usize;
                if let Some(fx_name) = data.fx.get(idx) {
                    if let Some(fx) = TheFXListStore::find_fx_list(fx_name) {
                        let _ = fx.do_fx_obj(object_arc, None);
                    }
                }
            }

            if !data.ocls.is_empty() {
                let idx = GameLogicRandomValue(0, data.ocls.len() as i32 - 1) as usize;
                if let Some(Some(ocl_name)) = data.ocls.get(idx) {
                    if let Some(ocl) =
                        TheObjectCreationListStore::find_object_creation_list(ocl_name)
                    {
                        let _ = ObjectCreationList::create(&ocl, object_arc, None);
                    }
                }
            }
        }

        if !data.weapons.is_empty() {
            let idx = GameLogicRandomValue(0, data.weapons.len() as i32 - 1) as usize;
            if let Some(weapon_name) = data.weapons.get(idx) {
                let weapon =
                    with_weapon_store(|store| store.find_weapon_template(weapon_name).cloned())
                        .ok()
                        .flatten();
                if let Some(weapon) = weapon.as_ref() {
                    let position = *object.get_position();
                    if let Some(weapon_store) = TheWeaponStore::get() {
                        let _ = weapon_store.create_and_fire_temp_weapon_at_pos(
                            weapon,
                            object.get_id(),
                            &position,
                        );
                    }
                }
            }
        }

        let _ = TheGameLogic::destroy_object(object);
    }
}

#[path = "instant_death_owned.rs"]
mod owned;

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::INI;
    use game_engine::common::random_value::RandomState;

    #[test]
    fn authored_ocl_slots_preserve_cpp_selection_indices() {
        let first = TheObjectCreationListStore::register_object_creation_list(
            "OCL_InstantDeathSlotFirst",
            ObjectCreationList::new(),
        );
        let last = TheObjectCreationListStore::register_object_creation_list(
            "OCL_InstantDeathSlotLast",
            ObjectCreationList::new(),
        );
        let mut ini = INI::new();
        let mut data = InstantDeathBehaviorModuleData::default();
        ini.with_inline_source(
            "OCL = OCL_InstantDeathSlotFirst OCL_InstantDeathSlotMissing OCL_InstantDeathSlotLast\nEnd\n",
            |ini| data.parse_from_ini(ini),
        )
        .unwrap();

        let resolved: Vec<_> = data
            .ocls
            .iter()
            .map(|slot| {
                slot.as_deref()
                    .and_then(TheObjectCreationListStore::find_object_creation_list)
            })
            .collect();

        assert_eq!(data.ocls.len(), 3);
        assert_eq!(resolved.len(), 3);
        assert!(Arc::ptr_eq(resolved[0].as_ref().unwrap(), &first));
        assert!(resolved[1].is_none());
        assert!(Arc::ptr_eq(resolved[2].as_ref().unwrap(), &last));

        // C++ draws over the full vector, including its null pointer slot.
        let mut random = RandomState::default();
        random.seed_random(12345);
        let mut seen = [false; 3];
        for _ in 0..100 {
            let index = random.next_int(0, 2) as usize;
            seen[index] = true;
            let resolved_slot = data.ocls[index]
                .as_deref()
                .and_then(TheObjectCreationListStore::find_object_creation_list);
            match index {
                0 => assert!(Arc::ptr_eq(resolved_slot.as_ref().unwrap(), &first)),
                1 => assert!(resolved_slot.is_none()),
                2 => assert!(Arc::ptr_eq(resolved_slot.as_ref().unwrap(), &last)),
                _ => unreachable!(),
            }
        }
        assert_eq!(seen, [true; 3]);
    }
}
