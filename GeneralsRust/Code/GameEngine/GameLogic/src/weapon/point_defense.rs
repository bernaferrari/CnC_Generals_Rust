//! PointDefenseLaserUpdate.cpp:93-350. Each authored laser has its own
//! acquisition and reload state. Temporary weapons never replace a real slot.

use super::weapon_instance_combat::{Mount, ShotAim, WeaponDelayedDamageInfo};
use super::{Weapon, WeaponBonusField, WeaponSlotType, WeaponTemplate};
use crate::common::{INVALID_ID, ObjectID, ObjectStatusTypes as Status, Relationship};
use crate::object::{Object, ObjectError};
use crate::system::engine_stores::WorldServices;
use crate::{GameLogicError, GameLogicResult};
use game_engine::common::common_services::{LogicRandom, ReceivingLogicRandom};
use game_engine::common::thing::module::CapturedModuleData;
use generals_game_domain::ObjectId;
use generals_sim::combat::point_defense::{
    PointDefenseScan, PointDefenseState, admits_point_defense_shot,
};
use generals_sim::object::point_defense_laser_update::PointDefenseLaserUpdateModuleData as Config;
use serde::{Deserialize, Serialize};
use std::cell::OnceCell;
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

struct Scanner<'a> {
    world: &'a Arc<WorldServices>,
    ids: &'a OnceCell<Vec<ObjectID>>,
    config: &'a Config,
    weapon: Arc<WeaponTemplate>,
}

impl Scanner<'_> {
    fn scan(&self, carrier: &Object) -> (Option<ObjectId>, bool) {
        let mut scan = PointDefenseScan::new(
            self.config.primary_target_kind_of,
            self.config.secondary_target_kind_of,
            self.config.scan_range,
            &self.weapon,
        );
        let origin = carrier.get_position().truncate();
        // No target enumeration during tracking or reload-only ticks.
        let ids = self.ids.get_or_init(|| {
            let mut ids = self.world.object_registry().get_all_object_ids();
            ids.sort_unstable();
            ids
        });
        for &id in ids {
            if id == carrier.get_id() {
                continue;
            }
            let Some(actor) = self.world.object_registry().get_object(id) else {
                continue;
            };
            let Ok(target) = actor.try_read() else {
                continue;
            };
            if target.is_effectively_dead() || target.is_destroyed() {
                continue;
            }
            let distance = origin.distance_squared(target.get_position().truncate());
            if distance > self.config.scan_range * self.config.scan_range {
                continue;
            }
            scan.consider(
                ObjectId(id),
                target.get_kind_of(),
                target.is_airborne_target(),
                distance,
                || {
                    (!target.test_status(Status::Stealthed)
                        || target.test_status(Status::Detected)
                        || target.test_status(Status::Disguised))
                        && self.world.players().try_read().is_ok_and(|players| {
                            carrier.relationship_to_with_players(&target, &players)
                                == Relationship::Enemies
                        })
                },
            );
        }
        scan.selected()
    }

    fn update(
        &self,
        carrier: &mut Object,
        state: &mut PointDefenseState,
        frame: u32,
    ) -> Result<(), ObjectError> {
        let mut random = ReceivingLogicRandom::new(self.world.common());
        let ready = state.prepare(
            &mut random,
            self.config.scan_rate,
            &self.weapon,
            |_| self.scan(carrier),
            |_, id| {
                let actor = self.world.object_registry().get_object(id.0)?;
                let target = actor.try_read().ok()?;
                let distance = carrier
                    .get_position()
                    .truncate()
                    .distance_squared(target.get_position().truncate());
                let aim = ShotAim::object(&actor, &target);
                let alive = !target.is_destroyed() && !target.is_effectively_dead();
                let radius = target.get_geometry_info().get_bounding_circle_radius();
                drop(target);
                Some((distance, (actor, alive, radius, distance.sqrt(), aim)))
            },
            |rng| rng.next_int(0, 3) as u32,
        );
        let Some((_, (actor, alive, radius, distance, aim))) = ready else {
            return Ok(());
        };
        if alive {
            let temporary = Weapon::new(Arc::clone(&self.weapon), WeaponSlotType::Tertiary);
            let bonus = carrier.weapon_bonus_for(&temporary);
            if admits_point_defense_shot(
                &self.weapon,
                bonus.get_field(WeaponBonusField::Range),
                distance,
                carrier.get_geometry_info().get_bounding_circle_radius(),
                radius,
            ) {
                WeaponDelayedDamageInfo::fire(
                    self.world,
                    carrier,
                    Mount::Temporary(&temporary),
                    bonus,
                    aim,
                    frame,
                )?;
            }
            state.next_shot = generals_sim::weapon::draw_shot_delay(
                self.weapon.min_delay_between_shots,
                self.weapon.max_delay_between_shots,
                |min, max| random.next_int(min, max),
            )
            .max(0) as u32;
        }
        if actor
            .try_read()
            .is_ok_and(|victim| victim.is_destroyed() || victim.is_effectively_dead())
        {
            state.release_target(self.config.scan_rate, random.next_int(0, 3) as u32, || {
                self.scan(carrier)
            });
        }
        Ok(())
    }
}

fn identity(world: &WorldServices, id: Option<ObjectId>) -> Weak<RwLock<Object>> {
    id.and_then(|id| world.object_registry().get_object(id.0))
        .as_ref()
        .map(Arc::downgrade)
        .unwrap_or_default()
}

pub(super) fn update(world: &Arc<WorldServices>, frame: u32) -> GameLogicResult<()> {
    let registry = world.object_registry();
    let carriers = registry.point_defense_carriers();
    let cell = world.weapon_store();
    let mut defenses = {
        let mut guard = cell.write();
        let Some(store) = guard.as_mut() else {
            return Ok(());
        };
        std::mem::take(&mut store.defenses)
    };
    if carriers.is_empty() {
        return Ok(());
    }
    let ids = OnceCell::new();
    defenses.retain(|(id, _), slot| slot.owner.ptr_eq(&identity(world, Some(ObjectId(*id)))));
    let mut result = Ok(());
    for (id, owner) in carriers {
        let Ok(carrier) = owner.try_read() else {
            continue;
        };
        if carrier.is_destroyed() || carrier.is_effectively_dead() {
            continue;
        }
        let configs: Vec<_> = modules(&carrier).collect();
        drop(carrier);
        if configs.is_empty() {
            registry.forget_empty_defense(id, &owner);
            continue;
        }
        let Ok(mut carrier) = owner.try_write() else {
            continue;
        };
        for (index, config) in configs.iter().enumerate() {
            let Some(weapon) = cell
                .read()
                .as_ref()
                .and_then(|store| store.find_weapon_template_ci(&config.weapon_template))
                .cloned()
            else {
                continue;
            };
            let key = (id, index);
            if defenses.get(&key).is_some_and(|entry| entry.frame == frame) {
                continue;
            }
            let mut state = defenses
                .get(&key)
                .map_or_else(PointDefenseState::default, |slot| {
                    let mut state = slot.state;
                    if !slot.tracked.ptr_eq(&identity(world, state.target)) {
                        state.target = None;
                    }
                    state
                });
            let scanner = Scanner {
                world,
                ids: &ids,
                config,
                weapon,
            };
            match scanner.update(&mut carrier, &mut state, frame) {
                Ok(()) => {
                    defenses.insert(
                        key,
                        Defense {
                            owner: Arc::downgrade(&owner),
                            tracked: identity(world, state.target),
                            frame,
                            state,
                        },
                    );
                }
                Err(ObjectError::WeaponImpactBusy) => (),
                Err(err) => result = Err(GameLogicError::ModuleError(err.to_string())),
            }
        }
    }
    if let Some(store) = cell.write().as_mut() {
        store.defenses = defenses;
    }
    result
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
