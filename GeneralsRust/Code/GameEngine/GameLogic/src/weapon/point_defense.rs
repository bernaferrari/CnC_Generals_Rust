//! PointDefenseLaserUpdate.cpp:93-350. Each authored laser has its own
//! acquisition and reload state. Temporary weapons never replace a real slot.

use crate::common::{INVALID_ID, ObjectID};
use crate::object::Object;
use crate::system::engine_stores::WorldServices;
use game_engine::common::thing::module::CapturedModuleData;
use generals_game_domain::ObjectId;
use generals_sim::combat::point_defense::PointDefenseState;
use generals_sim::object::point_defense_laser_update::PointDefenseLaserUpdateModuleData as Config;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock, Weak};

type Actor = Arc<RwLock<Object>>;
type Key = (ObjectID, usize);
pub(super) type Defenses = BTreeMap<Key, Defense>;

#[derive(Debug)]
pub(super) struct Defense {
    owner: Weak<RwLock<Object>>,
    tracked: Weak<RwLock<Object>>,
    frame: u32,
    state: PointDefenseState,
}

impl Object {
    pub(crate) fn point_defense_modules(
        &self,
    ) -> impl Iterator<Item = &crate::common::TemplateModuleInfo> {
        self.get_template()
            .get_behavior_module_info()
            .iter()
            .filter(|m| {
                m.name
                    .as_str()
                    .eq_ignore_ascii_case("PointDefenseLaserUpdate")
            })
    }
}

fn modules(actor: &Object) -> impl Iterator<Item = Config> {
    actor.point_defense_modules().filter_map(|m| {
        let data = m.data.read();
        if let Some(config) = data.downcast_ref::<Config>() {
            return Some(config.clone());
        }
        let fields = data.downcast_ref::<CapturedModuleData>()?;
        let kinds = |key| {
            generals_sim::kind_of::classic::parse_kind_of_mask(
                &fields
                    .field(key)
                    .unwrap_or("")
                    .split_whitespace()
                    .collect::<Vec<_>>(),
            )
        };
        Some(Config {
            weapon_template: fields.field("WeaponTemplate")?.to_owned(),
            primary_target_kind_of: kinds("PrimaryTargetTypes"),
            secondary_target_kind_of: kinds("SecondaryTargetTypes"),
            scan_range: fields.field("ScanRange")?.parse().ok()?,
            scan_rate: game_engine::common::ini::INI::parse_duration_unsigned_int(
                fields.field("ScanRate").unwrap_or("0"),
            )
            .ok()?,
            ..Config::default()
        })
    })
}

fn identity(world: &WorldServices, id: Option<ObjectId>) -> Weak<RwLock<Object>> {
    id.and_then(|id| world.object_registry().get_object(id.0))
        .as_ref()
        .map(Arc::downgrade)
        .unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct SavedDefense {
    key: Key,
    frame: u32,
    state: PointDefenseState,
}

pub(super) fn capture(world: &WorldServices, slots: &Defenses) -> Vec<SavedDefense> {
    slots
        .iter()
        .filter_map(|(&key, slot)| {
            if !slot.owner.ptr_eq(&identity(world, Some(ObjectId(key.0)))) {
                return None;
            }
            let mut state = slot.state;
            if !slot.tracked.ptr_eq(&identity(world, state.target)) {
                state.target = None;
            }
            Some(SavedDefense {
                key,
                frame: slot.frame,
                state,
            })
        })
        .collect()
}

pub(super) fn validate(saved: &[SavedDefense]) -> Result<(), String> {
    if saved.windows(2).any(|pair| pair[0].key >= pair[1].key)
        || saved
            .iter()
            .any(|s| s.key.0 == INVALID_ID || s.state.target == Some(ObjectId(INVALID_ID)))
    {
        return Err("invalid saved point-defense identity".into());
    }
    Ok(())
}

pub(super) fn restore(
    world: &WorldServices,
    saved: &[SavedDefense],
    bodies: &HashMap<ObjectID, Actor>,
) -> Result<Defenses, String> {
    saved
        .iter()
        .map(|s| {
            let owner = world
                .object_registry()
                .get_object(s.key.0)
                .ok_or("missing point-defense carrier")?;
            let config = modules(&*owner.try_read().map_err(|_| "point-defense carrier busy")?)
                .nth(s.key.1)
                .ok_or("missing point-defense module")?;
            if !world.weapon_store().read().as_ref().is_some_and(|store| {
                store
                    .find_weapon_template_ci(&config.weapon_template)
                    .is_some()
            }) {
                return Err("missing point-defense weapon".into());
            }
            let tracked = s
                .state
                .target
                .and_then(|id| bodies.get(&id.0).map(Arc::downgrade))
                .unwrap_or_else(|| identity(world, s.state.target));
            Ok((
                s.key,
                Defense {
                    owner: Arc::downgrade(&owner),
                    tracked,
                    frame: s.frame,
                    state: s.state,
                },
            ))
        })
        .collect()
}
