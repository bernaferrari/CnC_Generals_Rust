//! Overlord Contain Module - Rust port of C++ OverlordContain
//!
//! Specialized container for Overlord tank functionality. Acts as transport normally,
//! but when full it redirects queries to the first passenger (bunker).
//! Author: Graham Smallwood, September 2002 (C++ version)
//! Rust conversion: 2025
//!
//! Matches C++ OverlordContain.cpp from GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Contain/

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock, Weak};

use super::{ContainerIniParse, ContainerInterface, TransportContain, TransportContainModuleData};
use crate::common::types::BodyDamageType;
use crate::common::{Coord3D, GameResult, KindOf, Matrix3D, ObjectID, PlayerMaskType};
use crate::damage::DamageInfo;
use crate::helpers::{TheGameLogic, TheThingFactory};
use crate::modules::{
    BodyModuleGuardExt, BodyModuleInterfaceExt, ContainModuleInterface, ContainModuleInterfaceExt,
    UpdateSleepTime,
};
use crate::object::{Object, ObjectId};
use crate::player::Player;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer, XferVersion};
use game_engine::common::thing::module::{ModuleDataHandle, ModuleDataView};
use crate::contain_module_overrides::ContainModuleDataAdapter;


/// Configuration data for OverlordContain module
/// Matches C++ OverlordContainModuleData (OverlordContain.h:20-33)
#[derive(Debug, Clone)]
pub struct OverlordContainModuleData {
    /// Configuration from parent TransportContain
    pub base: TransportContainModuleData,
    /// List of payload template names that can be loaded
    pub payload_template_names: Vec<String>,
    /// Whether the rider sinks experience from the Overlord
    pub experience_sink_for_rider: bool,
}

impl Default for OverlordContainModuleData {
    fn default() -> Self {
        Self {
            base: Default::default(),
            payload_template_names: Vec::new(),
            experience_sink_for_rider: true, // Matches C++ default
        }
    }
}

impl OverlordContainModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_ancestor_fields(
            self,
            |data| &mut data.base,
            |data| &mut data.base,
            super::open_contain::OPEN_CONTAIN_FIELDS,
            super::transport_contain::TRANSPORT_CONTAIN_FIELDS,
            OVERLORD_CONTAIN_FIELDS,
        )
    }

    pub fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        self.base.parse_from_config(config)?;
        super::parse_with_fields_allow_unknown(config, self, OVERLORD_CONTAIN_FIELDS)
    }
}

impl ContainerIniParse for OverlordContainModuleData {
    fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        OverlordContainModuleData::parse_from_config(self, config)
    }
}

fn parse_payload_template_name(
    _ini: &mut INI,
    data: &mut OverlordContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    data.payload_template_names
        .extend(tokens.iter().map(|token| (*token).to_string()));
    Ok(())
}

fn parse_experience_sink_for_rider(
    _ini: &mut INI,
    data: &mut OverlordContainModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.experience_sink_for_rider = INI::parse_bool(token)?;
    Ok(())
}

const OVERLORD_CONTAIN_FIELDS: &[FieldParse<OverlordContainModuleData>] = &[
    FieldParse {
        token: "PayloadTemplateName",
        parse: parse_payload_template_name,
    },
    FieldParse {
        token: "ExperienceSinkForRider",
        parse: parse_experience_sink_for_rider,
    },
];

/// Overlord contain module - tank with external bunker rider
/// Matches C++ OverlordContain (OverlordContain.h:35-106)
#[derive(Debug)]
pub struct OverlordContain {
    /// Base functionality from TransportContain
    pub base: TransportContain,
    /// Reference to the owning object (the Overlord tank)
    object_id: ObjectID,
    /// Module configuration
    module_data: ModuleDataView<OverlordContainModuleData>,
    /// Whether redirection to bunker is currently active
    redirection_activated: bool,
}

impl OverlordContain {
    /// Create a new OverlordContain module.
    /// Matches C++ OverlordContain::OverlordContain (OverlordContain.cpp:71-78)
    pub fn new(
        object: Weak<RwLock<Object>>,
        module_data: ModuleDataHandle,
    ) -> GameResult<Self> {
        let data = ModuleDataView::new(module_data.clone(), |data| {
            data.downcast_ref::<ContainModuleDataAdapter<OverlordContainModuleData>>()
                .expect("overlord contain module data has an incompatible type").contain_data()
        });
        drop(data.read());
        let base = TransportContain::new(object.clone(), module_data)?;

        Ok(Self {
            base,
            object_id: object
                .upgrade()
                .and_then(|arc| arc.read().ok().map(|g| g.get_id()))
                .unwrap_or(crate::common::INVALID_ID),
            module_data: data,
            redirection_activated: false,
        })
    }

    /// Get the object this module belongs to
    pub fn get_object_id(&self) -> ObjectID {
        self.object_id
    }

    fn with_owner_object<R>(&self, f: impl FnOnce(&Object) -> R) -> Option<R> {
        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        self.base.objects().with_object(id, f)
    }

    /// Short-lived Arc resolve; prefer `with_owner_object` / `get_object_id`.
    pub fn get_object(&self) -> Option<Arc<RwLock<Object>>> {

        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        self.base.objects().get_object(id)
    }

    /// Check if this is a garrisonable container (depends on redirection).
    /// Matches C++ OverlordContain::isGarrisonable (OverlordContain.cpp:238-244)
    pub fn is_garrisonable(&self) -> bool {
        if let Some(redirected) = self.get_redirected_contain() {
            redirected
                .try_lock()
                .map(|guard| guard.is_garrisonable())
                .unwrap_or(false)
        } else {
            false
        }
    }

    /// Check if this is bustable (bunker-buster vulnerable).
    /// Matches C++ OverlordContain::isBustable (OverlordContain.h:51)
    pub fn is_bustable(&self) -> bool {
        false
    }

    /// Check if this is a heal container.
    /// Matches C++ OverlordContain (OverlordContain.h:52)
    pub fn is_heal_contain(&self) -> bool {
        false
    }

    /// Check if this is a tunnel container.
    /// Matches C++ OverlordContain (OverlordContain.h:53)
    pub fn is_tunnel_contain(&self) -> bool {
        false
    }

    /// Check if immune to clear building attacks.
    /// Matches C++ OverlordContain (OverlordContain.h:54)
    pub fn is_immune_to_clear_building_attacks(&self) -> bool {
        true
    }

    /// Check if this is a special overlord style container.
    /// Matches C++ OverlordContain (OverlordContain.h:55)
    pub fn is_special_overlord_style_container(&self) -> bool {
        true
    }

    /// Check if passenger is allowed to fire.
    /// Matches C++ OverlordContain::isPassengerAllowedToFire (OverlordContain.h:56)
    pub fn is_passenger_allowed_to_fire(&self, id: Option<ObjectId>) -> bool {
        if let Some(obj_id) = id {
            if let Some(passenger) = self.base.objects().get_object(obj_id) {
                let Ok(passenger_guard) = passenger.try_read() else {
                    return false;
                };
                if !passenger_guard.is_kind_of(KindOf::Infantry)
                    && !passenger_guard.is_kind_of(KindOf::PortableStructure)
                {
                    return false;
                }
            }
        }

        if self
            .with_owner_object(|owner_guard| owner_guard.get_contained_by().is_some())
            .unwrap_or(false)
        {
            return false;
        }

        // C++ calls TransportContain::isPassengerAllowedToFire() with no id,
        // so the base sees INVALID_ID and does not reject the bunker again.
        self.base.is_passenger_allowed_to_fire(None)
    }

    /// Handle death of the Overlord.
    /// Matches C++ OverlordContain::onDie (OverlordContain.cpp:185-205)
    pub fn on_die(&mut self, damage_info: Option<&DamageInfo>) -> GameResult<()> {
        self.on_die_for_owner(None, damage_info)
    }

    pub fn on_die_for_owner(
        &mut self,
        owner: Option<&Object>,
        damage_info: Option<&DamageInfo>,
    ) -> GameResult<()> {

        // Do you mean me the Overlord, or my behavior of passing stuff on to my passengers?
        if !(self.redirection_activated && self.base.base.get_contain_count() >= 1) {
            return self.base.on_die_for_owner(owner, damage_info);
        }

        // Everything is fine if I am empty or carrying a regular guy. If I have a redirected
        // contain set up, then I need to handle the order of death explicitly, or things will
        // become confused when I stop redirecting in the middle of the process.
        // So this is an extend that lets me control the order of death.

        let rider_id = self.base.base.get_contained_object_ids().first().copied();
        self.deactivate_redirected_contain()?;
        if let Some(rider_id) = rider_id {
            if let Some(rider) = self.base.objects().get_object(rider_id) {
                if let Ok(mut rider_guard) = rider.try_write() {
                    rider_guard.kill(None, None);
                }
            }
        }

        self.base.on_die_for_owner(owner, damage_info)
    }

    /// Handle deletion of the Overlord.
    /// Matches C++ OverlordContain::onDelete (OverlordContain.cpp:208-224)
    pub fn on_delete(&mut self) -> GameResult<()> {
        // Do you mean me the Overlord, or my behavior of passing stuff on to my passengers?
        if !(self.redirection_activated && self.base.base.get_contain_count() >= 1) {
            return self.base.on_delete();
        }

        // Without my throwing the redirect switch, teardown deletion will get confused
        // and fire off a bunch of asserts
        let Some(redirected) = self.get_redirected_contain() else {
            return self.base.on_delete();
        };
        if let Ok(mut guard) = redirected.try_lock() {
            guard.remove_all_contained(false)?;
        }

        self.deactivate_redirected_contain()?;
        self.base.base.remove_all_contained(false)?;

        self.base.on_delete()
    }

    /// Handle capture event.
    /// Matches C++ OverlordContain::onCapture (OverlordContain.cpp:227-235)
    pub fn on_capture(
        &mut self,
        _owner: &Object,
        _old_owner: Option<&Arc<RwLock<Player>>>,
        new_owner: Option<&Arc<RwLock<Player>>>,
    ) -> GameResult<()> {

        if self.base.base.get_contain_count() < 1 {
            return Ok(());
        }

        // Need to capture our specific rider. He will then kick passengers out if he is a Transport
        if let Some(new_owner_arc) = new_owner {
            if let Some(&rider_id) = self.base.base.get_contained_object_ids().first() {
                if let Some(rider) = self.base.objects().get_object(rider_id) {
                    let Ok(mut rider_guard) = rider.try_write() else {
                        return Ok(());
                    };
                    let Ok(new_owner_guard) = new_owner_arc.try_read() else {
                        return Ok(());
                    };
                    let default_team = new_owner_guard.get_default_team();
                    drop(new_owner_guard);
                    rider_guard.set_team(default_team)?;
                }
            }
        }

        Ok(())
    }

    /// Handle object creation event
    /// Matches C++ OverlordContain::onObjectCreated
    pub fn on_object_created(&mut self) -> GameResult<()> {
        self.create_payload()
    }

    /// Called when this object starts containing another object.
    /// Matches C++ OverlordContain::onContaining (OverlordContain.h:65)
    pub fn on_containing(&mut self, obj_id: ObjectID, was_selected: bool) -> GameResult<()> {

        let Some(obj) = self.base.objects().get_object(obj_id) else {
            return Ok(());
        };

        if let Some(redirected) = self.redirected_contain_for_mutation()? {
            let Ok(mut guard) = redirected.try_lock() else {
                return Err("Overlord redirected contain lock busy".into());
            };
            self.base.base.on_containing(obj_id, was_selected)?;
            guard.on_containing(obj_id, was_selected)?;
            return Ok(());
        }

        self.base.on_containing(obj_id, was_selected)?;

        let is_portable = obj
            .read()
            .map(|guard| guard.is_kind_of(KindOf::PortableStructure))
            .unwrap_or(false);

        if is_portable {
            self.activate_redirected_contain()?;

            if self.module_data.read().experience_sink_for_rider {
                let owner_id = self.get_object_id();
                if owner_id != crate::common::INVALID_ID {
                    if let Ok(mut obj_guard) = obj.write() {
                        let _ = obj_guard
                            .with_experience_tracker_mut(|t| t.set_experience_sink(owner_id));
                    }
                }
            }

            if self
                .with_owner_object(|owner_guard| owner_guard.is_stealthed())
                .unwrap_or(false)
            {
                if let Ok(obj_guard) = obj.read() {
                    if let Some(stealth) = obj_guard.get_stealth() {
                        if let Ok(mut stealth_guard) = stealth.lock() {
                            let _ = stealth_guard.receive_grant(true, 0, 0);
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Kill all contained passengers (not the portable turret).
    /// Matches C++ OverlordContain::killAllContained
    pub fn kill_all_contained(&mut self) -> GameResult<()> {
        let redirected = match self.redirected_contain_for_mutation() {
            Ok(value) => value,
            Err(_) => return Ok(()),
        };
        if let Some(redirected) = redirected {
            if let Ok(mut guard) = redirected.try_lock() {
                let _ = guard.kill_all_contained();
            }
        }
        Ok(())
    }

    /// Iterate contained list and invoke callback.
    /// Matches C++ OverlordContain::iterateContained
    pub fn iterate_contained<F>(&self, mut func: F, reverse: bool) -> GameResult<()>
    where
        F: FnMut(Arc<RwLock<Object>>) -> GameResult<()>,
    {
        if let Some(redirected) = self.redirected_contain_for_mutation()? {
            let Ok(guard) = redirected.try_lock() else {
                return Ok(());
            };
            let mut objs: Vec<Arc<RwLock<Object>>> = guard
                .get_contained_objects()
                .iter()
                .filter_map(|id| self.base.objects().get_object(*id))
                .collect();
            drop(guard);

            if reverse {
                objs.reverse();
            }

            for obj in objs {
                func(obj)?;
            }

            return Ok(());
        }

        self.base.base.iterate_contained(func, reverse)
    }

    /// Called when removing an object from containment.
    /// Matches C++ OverlordContain::onRemoving (OverlordContain.h:66)
    pub fn on_removing(&mut self, obj_id: ObjectID) -> GameResult<()> {

        if let Some(redirected) = self.redirected_contain_for_mutation()? {
            self.base.base.on_removing(obj_id)?;
            if let Ok(mut guard) = redirected.try_lock() {
                guard.on_removing(obj_id)?;
            }
        } else {
            self.base.on_removing(obj_id)?;
        }

        // Deactivate redirection when becoming empty
        if self.base.base.get_contain_count() == 0 {
            self.deactivate_redirected_contain()?;
        }

        Ok(())
    }

    /// Get contained items list.
    /// Matches C++ OverlordContain::getContainedItemsList
    pub fn get_contained_items_list(&self) -> GameResult<Vec<ObjectID>> {
        if let Some(redirected) = self.redirected_contain_for_mutation()? {
            let Ok(guard) = redirected.try_lock() else {
                return Ok(Vec::new());
            };
            return Ok(guard.get_contained_objects().into_owned());
        }

        self.base.base.get_contained_items_list()
    }

    /// Add object to contain list.
    pub fn add_to_contain_list(&mut self, obj_id: ObjectID) -> GameResult<()> {
        if let Some(redirected) = self.redirected_contain_for_mutation()? {
            let Ok(mut guard) = redirected.try_lock() else {
                return Err("Overlord redirected contain lock busy".into());
            };
            let Some(obj) = self.base.objects().get_object(obj_id) else {
                return Err("Overlord contain object not found".into());
            };
            let Ok(obj_guard) = obj.try_read() else {
                return Err("Overlord passenger lock busy".into());
            };
            return guard.add_to_contain_list(&*obj_guard).map_err(|e| e.into());
        }

        self.base.add_to_contain_list(obj_id)
    }

    /// Add object to containment.
    pub fn add_to_contain(&mut self, obj_id: ObjectID) -> GameResult<()> {
        if let Some(redirected) = self.redirected_contain_for_mutation()? {
            let Ok(mut guard) = redirected.try_lock() else {
                return Err("Overlord redirected contain lock busy".into());
            };
            let Some(obj) = self.base.objects().get_object(obj_id) else {
                return Err("Overlord contain object not found".into());
            };
            let Ok(obj_guard) = obj.try_read() else {
                return Err("Overlord passenger lock busy".into());
            };
            return guard.add_to_contain(&*obj_guard).map_err(|e| e.into());
        }

        self.base.add_to_contain(obj_id)
    }

    /// Remove object from containment.
    pub fn remove_from_contain(
        &mut self,
        obj_id: ObjectID,
        expose_stealth_units: bool,
    ) -> GameResult<()> {
        if let Some(redirected) = self.redirected_contain_for_mutation()? {
            let Ok(mut guard) = redirected.try_lock() else {
                return Err("Overlord redirected contain lock busy".into());
            };
            return guard
                .remove_from_contain(obj_id, expose_stealth_units)
                .map_err(|e| e.into());
        }

        self.base.remove_from_contain(obj_id, expose_stealth_units)
    }

    /// Remove all contained objects.
    pub fn remove_all_contained(&mut self, expose_stealth_units: bool) -> GameResult<()> {
        if let Some(redirected) = self.redirected_contain_for_mutation()? {
            if let Ok(mut guard) = redirected.try_lock() {
                guard.remove_all_contained(expose_stealth_units)?;
            }
            return Ok(());
        }

        self.base.base.remove_all_contained(expose_stealth_units)
    }

    /// Check if this container is valid for the given object.
    /// Matches C++ OverlordContain::isValidContainerFor (OverlordContain.h:68)
    pub fn is_valid_container_for(&self, obj: &Object, check_capacity: bool) -> bool {
        if let Some(redirected) = self.get_redirected_contain() {
            redirected
                .try_lock()
                .map(|guard| guard.is_valid_container_for(obj, check_capacity))
                .unwrap_or(false)
        } else {
            self.base.is_valid_container_for(obj, check_capacity)
        }
    }

    /// Get current containment count.
    /// Matches C++ OverlordContain::getContainCount (OverlordContain.h:80)
    pub fn get_contain_count(&self) -> u32 {
        if let Some(redirected) = self.get_redirected_contain() {
            redirected
                .try_lock()
                .map(|guard| guard.get_contain_count())
                .unwrap_or(0)
        } else {
            self.base.base.get_contain_count()
        }
    }

    /// Get maximum containment capacity.
    /// Matches C++ OverlordContain::getContainMax (OverlordContain.h:81)
    pub fn get_contain_max(&self) -> i32 {
        if let Some(redirected) = self.get_redirected_contain() {
            redirected
                .try_lock()
                .map(|guard| guard.get_contain_max())
                .unwrap_or(super::CONTAIN_MAX_UNKNOWN)
        } else {
            self.base.get_contain_max()
        }
    }

    /// Check if this is an enclosing container for the given object.
    /// Matches C++ OverlordContain::isEnclosingContainerFor
    pub fn is_enclosing_container_for(&self, obj: &Object) -> bool {
        if let Some(&rider_id) = self.base.base.get_contained_object_ids().first() {
            if rider_id == obj.get_id() {
                return false;
            }
        }
        true
    }

    /// Get container pips to show in UI.
    /// Matches C++ OverlordContain::getContainerPipsToShow
    pub fn get_container_pips_to_show(&self) -> (i32, i32, bool) {
        if let Some(redirected) = self.get_redirected_contain() {
            if let Ok(guard) = redirected.try_lock() {
                let max = guard.get_contain_max();
                let total = if max < 0 { 0 } else { max };
                let full = guard.get_contain_count() as i32;
                return (total, full, true);
            }
        }

        (0, 0, false)
    }

    /// Check if displayed on control bar.
    /// Matches C++ OverlordContain::isDisplayedOnControlBar (OverlordContain.h:74)
    pub fn is_displayed_on_control_bar(&self) -> bool {
        if let Some(redirected) = self.get_redirected_contain() {
            redirected
                .try_lock()
                .map(|guard| guard.is_displayed_on_control_bar())
                .unwrap_or(false)
        } else {
            false
        }
    }

    /// Check if kick out on capture.
    /// Matches C++ OverlordContain::isKickOutOnCapture (OverlordContain.cpp:247-253)
    pub fn is_kick_out_on_capture(&self) -> bool {
        if let Some(redirected) = self.get_redirected_contain() {
            redirected
                .try_lock()
                .map(|guard| guard.is_kick_out_on_capture())
                .unwrap_or(false)
        } else {
            false // Me the Overlord doesn't want to
        }
    }

    /// Get the first rider object.
    /// Matches C++ OverlordContain::friend_getRider (OverlordContain.h:85)
    pub fn friend_get_rider(&self) -> Option<ObjectID> {
        self.base
            .base
            .get_contained_object_ids()
            .first()
            .copied()
            .filter(|id| *id != crate::common::INVALID_ID)
    }

    /// Flash selected for visible contained units.
    /// Matches C++ OverlordContain::clientVisibleContainedFlashAsSelected (OverlordContain.h:89)
    pub fn client_visible_contained_flash_as_selected(&self) -> GameResult<()> {

        for &item_id in self.base.base.get_contained_object_ids() {
            if let Some(item) = self.base.objects().get_object(item_id) {
                let drawable = {
                    let Ok(item_guard) = item.try_read() else {
                        continue;
                    };
                    if !item_guard.is_kind_of(KindOf::PortableStructure) {
                        continue;
                    }
                    item_guard.get_drawable()
                };
                if let Some(drawable) = drawable {
                    if let Ok(mut drawable_guard) = drawable.try_write() {
                        drawable_guard.flash_as_selected();
                    }
                }
            }
        }
        Ok(())
    }

    /// Create initial payload.
    /// Matches C++ OverlordContain::createPayload (OverlordContain.cpp:95-136).
    ///
    /// Must not re-enter `owner.get_contain()` — this method is already invoked
    /// while the contain mutex is held (`on_object_created` / `update`).
    pub fn create_payload(&mut self) -> GameResult<()> {
        if self.base.is_payload_created() {
            return Ok(());
        }

        let (owner_name, owner_team) = self
            .with_owner_object(|owner_guard| {
                (owner_guard.get_name().to_string(), owner_guard.get_team())
            })
            .ok_or("Overlord object no longer exists")?;

        let factory = match TheThingFactory::get() {
            Ok(factory) => factory,
            Err(err) => {
                return Err(format!(
                    "OverlordContain::createPayload: thing factory unavailable: {}",
                    err
                )
                .into());
            }
        };
        let payload_templates = self.module_data.read().payload_template_names.clone();

        self.base.base.enable_load_sounds(false);
        let mut added_any = false;

        for template_name in payload_templates {
            let Some(template) = TheThingFactory::find_template(&template_name) else {
                continue;
            };

            let payload = if let Some(team) = owner_team.clone() {
                factory.new_object_with_team_handle(template, team)
            } else {
                factory.new_object_optional_team(template, None)
            };

            let Ok(payload) = payload else {
                log::warn!(
                    "OverlordContain::createPayload: failed to create payload {}",
                    template_name
                );
                continue;
            };

            let Ok(payload_guard) = payload.try_read() else {
                self.base.base.enable_load_sounds(true);
                if added_any {
                    self.base.set_payload_created(true);
                }
                return Err("Overlord payload lock busy".into());
            };
            let payload_id = payload_guard.get_id();
            let can_add = self.is_valid_container_for(&*payload_guard, true);
            drop(payload_guard);
            if can_add {
                if let Err(err) = self.add_to_contain(payload_id) {
                    log::warn!(
                        "OverlordContain::createPayload: failed to add payload {} to {}: {}",
                        template_name,
                        owner_name,
                        err
                    );
                } else {
                    added_any = true;
                }
            } else {
                // C++ DEBUG_CRASH then continue; always mark payload created.
                log::warn!(
                    "OverlordContain::createPayload: {} is full or not valid for payload {}",
                    owner_name,
                    template_name
                );
            }
        }

        self.base.base.enable_load_sounds(true);
        self.base.set_payload_created(true);
        Ok(())
    }

    /// Handle body damage state changes.
    /// Matches C++ OverlordContain::onBodyDamageStateChange (OverlordContain.cpp:140-153)
    pub fn on_body_damage_state_change(
        &mut self,
        _damage_info: &DamageInfo,
        _old_state: BodyDamageType,
        new_state: BodyDamageType,
    ) -> GameResult<()> {

        // I can't use any convenience functions, as they will all get routed to the bunker I may carry.
        // I want just me.
        // Oh, and I don't want this function trying to do death. That is more complicated and will
        // be handled on my death.
        if new_state != BodyDamageType::Rubble && self.base.base.get_contain_count() == 1 {
            if let Some(&rider_id) = self.base.base.get_contained_object_ids().first() {
                if let Some(rider) = self.base.objects().get_object(rider_id) {
                    let Ok(rider_guard) = rider.try_read() else {
                        return Err("Overlord rider lock busy".into());
                    };
                    let body = rider_guard.get_body_module();
                    drop(rider_guard);
                    if let Some(body) = body {
                        let Ok(mut body_guard) = body.try_lock() else {
                            return Err("Overlord rider body lock busy".into());
                        };
                        body_guard.set_damage_state(new_state)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Get redirected contain interface (bunker inside).
    /// Matches C++ OverlordContain::getRedirectedContain (OverlordContain.cpp:157-175)
    fn get_redirected_contain(&self) -> Option<Arc<Mutex<dyn ContainModuleInterface>>> {

        // Naturally, I cannot use a redirectible convenience function
        // to answer if I am redirecting yet.

        // If I am empty, say no.
        if self.base.base.get_contain_count() < 1 {
            return None;
        }

        // Shut off early to allow death to happen without my bunker having
        // trouble finding me to say goodbye as messages get sucked up the pipe to him.
        if !self.redirection_activated {
            return None;
        }

        // Get the first rider
        if let Some(&rider_id) = self.base.base.get_contained_object_ids().first() {
            if let Some(rider) = self.base.objects().get_object(rider_id) {
                if let Ok(rider_guard) = rider.try_read() {
                    return rider_guard.get_contain();
                }
            }
        }

        None // Or say no if they have no contain
    }
    fn redirected_contain_for_mutation(
        &self,
    ) -> GameResult<Option<Arc<Mutex<dyn ContainModuleInterface>>>> {
        if !(self.redirection_activated && self.base.base.get_contain_count() >= 1) {
            return Ok(None);
        }
        let Some(&rider_id) = self.base.base.get_contained_object_ids().first() else {
            return Ok(None);
        };
        let Some(rider) = self.base.objects().get_object(rider_id) else {
            return Ok(None);
        };
        let Ok(rider_guard) = rider.try_read() else {
            return Ok(None);
        };
        Ok(rider_guard.get_contain())
    }

    /// Activate redirection to contained bunker.
    /// Matches C++ OverlordContain::activateRedirectedContain (OverlordContain.h:99)
    pub(crate) fn activate_redirected_contain(&mut self) -> GameResult<()> {
        if self.base.base.get_contain_count() == 1 {
            self.redirection_activated = true;
        }
        Ok(())
    }

    /// Deactivate redirection to contained bunker.
    /// Matches C++ OverlordContain::deactivateRedirectedContain (OverlordContain.h:100)
    fn deactivate_redirected_contain(&mut self) -> GameResult<()> {
        self.redirection_activated = false;
        Ok(())
    }

    /// Update method called once per frame.
    pub fn update(&mut self) -> GameResult<UpdateSleepTime> {
        // Create payload if not already created
        if !self.base.is_payload_created() {
            if let Err(err) = self.create_payload() {
                log::warn!("OverlordContain::update: createPayload failed: {}", err);
            }
        }

        self.base.update()
    }

    /// Serialize state for save/load
    pub fn save_state(&self) -> GameResult<HashMap<String, Vec<u8>>> {
        let mut state = self.base.save_state()?;

        state.insert(
            "redirection_activated".to_string(),
            vec![if self.redirection_activated { 1 } else { 0 }],
        );
        Ok(state)
    }

    /// Deserialize state for save/load
    pub fn load_state(&mut self, state: &HashMap<String, Vec<u8>>) -> GameResult<()> {
        self.base.load_state(state)?;

        if let Some(data) = state.get("redirection_activated") {
            self.redirection_activated = data.get(0).copied().unwrap_or(0) != 0;
        }

        Ok(())
    }
    /// Post-process after loading
    pub fn load_post_process(&mut self) -> GameResult<()> {
        self.base.load_post_process()
    }
}

impl Snapshotable for OverlordContain {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::crc(&self.base, xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;

        Snapshotable::xfer(&mut self.base, xfer)?;
        xfer.xfer_bool(&mut self.redirection_activated)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Snapshotable::load_post_process(&mut self.base)
    }
}

impl ContainModuleInterface for OverlordContain {
    fn bind_owning_world(&mut self, world: &std::sync::Weak<crate::system::engine_stores::WorldServices>) {
        self.base.bind_owning_world(world);
    }

    fn supports_owned_enter(&self) -> bool {
        self.base.supports_owned_enter()
    }
    fn requires_owned_weapon_refresh(&self) -> bool {
        self.base.requires_owned_weapon_refresh()
    }
    fn add_to_contain_with_world(
        &mut self,
        id: ObjectID,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        // The driving operation resolves redirection before borrowing this
        // physical module. A bare Overlord uses its own TransportContain.
        let Some(passenger) = self.base.base.begin_enter_with_world(id, world)? else {
            return Ok(());
        };
        self.base.base.attach_enter_with_world(&passenger, world);
        self.base.on_containing_with_world(&passenger, world);
        let portable = passenger
            .passenger
            .read()
            .expect("admitted Overlord passenger poisoned")
            .is_kind_of(KindOf::PortableStructure);
        if portable {
            self.activate_redirected_contain()
                .expect("redirection activation is infallible");
            if self.module_data.read().experience_sink_for_rider {
                passenger
                    .passenger
                    .write()
                    .expect("admitted Overlord payload poisoned")
                    .with_experience_tracker_mut(|tracker| {
                        tracker.set_experience_sink(self.object_id)
                    });
            }
            let owner = &passenger.owner;
            let stealthed = owner
                .read()
                .expect("admitted Overlord owner poisoned")
                .is_stealthed();
            if stealthed {
                let mut passenger = passenger
                    .passenger
                    .write()
                    .expect("admitted Overlord payload poisoned");
                world.grant_payload_stealth(&mut passenger);
            }
        }
        self.base.base.finish_enter_with_world(&passenger, world);
        Ok(())
    }

    fn can_contain(&self, object_id: ObjectID) -> bool {
        self.base.objects()
            .with_object(object_id, |obj_guard| {
            return self.is_valid_container_for(&*obj_guard, true);
            })
            .unwrap_or(false)
    }

    fn contain_object(&mut self, object_id: ObjectID) -> Result<(), String> {
        self.add_object(object_id).map_err(|e| e.to_string())
    }

    fn release_object(&mut self, object_id: ObjectID) -> Result<(), String> {
        self.remove_object(object_id).map_err(|e| e.to_string())
    }

    fn remove_from_contain(
        &mut self,
        object_id: ObjectID,
        expose_stealth: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OverlordContain::remove_from_contain(self, object_id, expose_stealth).map_err(|e| e.into())
    }

    fn get_contained_objects(&self) -> std::borrow::Cow<'_, [ObjectID]> {
        // C++ OverlordContain.cpp:460-466: redirect to the rider's contain
        // when active instead of exposing the Overlord's own rider list.
        if let Ok(Some(redirected)) = self.redirected_contain_for_mutation() {
            if let Ok(guard) = redirected.try_lock() {
                return std::borrow::Cow::Owned(guard.get_contained_objects().into_owned());
            }
            return std::borrow::Cow::Owned(Vec::new());
        }
        ContainModuleInterface::get_contained_objects(&self.base)
    }

    fn get_contained_count(&self) -> usize {
        self.get_contain_count() as usize
    }

    fn get_player_who_entered(&self) -> PlayerMaskType {
        self.base.get_player_who_entered()
    }

    fn get_max_capacity(&self) -> usize {
        let max = self.get_contain_max();
        if max < 0 { usize::MAX } else { max as usize }
    }

    fn get_container_pips_to_show(&self) -> (i32, i32, bool) {
        OverlordContain::get_container_pips_to_show(self)
    }

    fn snapshot_crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::crc(self, xfer)
    }

    fn snapshot_xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        Snapshotable::xfer(self, xfer)
    }

    fn snapshot_load_post_process(&mut self) -> Result<(), String> {
        Snapshotable::load_post_process(self)
    }

    fn on_owner_created(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OverlordContain::on_object_created(self).map_err(|e| e.into())
    }

    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        OverlordContain::update(self).map_err(|e| e.into())
    }

    fn on_damage(
        &mut self,
        damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.base.on_damage(damage_info).map_err(|e| e.into())
    }

    fn on_body_damage_state_change(
        &mut self,
        damage_info: &DamageInfo,
        old_state: BodyDamageType,
        new_state: BodyDamageType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OverlordContain::on_body_damage_state_change(self, damage_info, old_state, new_state)
            .map_err(|e| e.into())
    }

    fn on_die(
        &mut self,
        damage_info: Option<&DamageInfo>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OverlordContain::on_die(self, damage_info).map_err(|e| e.into())
    }

    fn on_die_with_owner(
        &mut self,
        owner: &Object,
        damage_info: Option<&DamageInfo>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OverlordContain::on_die_for_owner(self, Some(owner), damage_info).map_err(|e| e.into())
    }

    fn on_collide_enter(
        &mut self,
        other_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if !self.base.base.collide_enter_eject_foreign(other_id)? {
            return Ok(());
        }
        let Some(other) = self.base.objects().get_object(other_id) else {
            return Ok(());
        };
        let valid = other
            .try_read()
            .map(|guard| ContainModuleInterface::is_valid_container_for(self, &*guard, true))
            .unwrap_or(false);
        if valid {
            self.add_to_contain(other_id)?;
        }
        Ok(())
    }

    fn is_valid_container_for(&self, obj: &Object, check_capacity: bool) -> bool {
        OverlordContain::is_valid_container_for(self, obj, check_capacity)
    }

    fn admission_target(&self) -> crate::modules::ContainAdmissionTarget {
        if self.redirection_activated {
            if let Some(&id) = self.base.base.get_contained_object_ids().first() {
                return crate::modules::ContainAdmissionTarget::ActiveFirstChild(id);
            }
        }
        crate::modules::ContainAdmissionTarget::LiteralOwner
    }

    fn is_valid_container_for_with_world(
        &self,
        obj: &Object,
        owner: &Object,
        capacity: bool,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> bool {
        ContainModuleInterface::is_valid_container_for_with_world(
            &self.base, obj, owner, capacity, world,
        )
    }

    fn is_valid_container_for_with_owner(
        &self,
        obj: &Object,
        owner: &Object,
        check_capacity: bool,
    ) -> bool {
        self.base
            .is_valid_container_for_with_owner(obj, owner, check_capacity)
    }

    fn add_to_contain(
        &mut self,
        obj: &Object,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.contain_object(obj.get_id()).map_err(|e| e.into())
    }

    fn add_to_contain_list(
        &mut self,
        obj: &Object,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let object_id = obj.get_id();
        OverlordContain::add_to_contain_list(self, object_id).map_err(|e| e.into())
    }

    fn enable_load_sounds(
        &mut self,
        enabled: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.base.enable_load_sounds(enabled);
        Ok(())
    }

    fn on_containing(
        &mut self,
        obj_id: ObjectID,
        was_selected: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {

        let Some(obj) = self.base.objects().get_object(obj_id) else {
            return Ok(());
        };

        OverlordContain::on_containing(self, obj_id, was_selected).map_err(|e| e.into())
    }

    fn on_capture(
        &mut self,
        owner: &Object,
        old_owner: Option<&Arc<RwLock<Player>>>,
        new_owner: Option<&Arc<RwLock<Player>>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OverlordContain::on_capture(self, owner, old_owner, new_owner).map_err(|e| e.into())
    }

    fn on_removing(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {

        let Some(obj) = self.base.objects().get_object(obj_id) else {
            return Ok(());
        };

        OverlordContain::on_removing(self, obj_id).map_err(|e| e.into())
    }

    fn is_special_overlord_style_container(&self) -> bool {
        OverlordContain::is_special_overlord_style_container(self)
    }

    fn remove_all_contained(
        &mut self,
        expose_stealth: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OverlordContain::remove_all_contained(self, expose_stealth).map_err(|e| e.into())
    }

    fn harm_and_force_exit_all_contained(
        &mut self,
        damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base
            .base
            .harm_and_force_exit_all_contained(damage_info)
            .map_err(|e| e.into())
    }

    fn kill_all_contained(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OverlordContain::kill_all_contained(self).map_err(|e| e.into())
    }

    fn reserve_door_for_exit(
        &mut self,
        spawner: Option<&Object>,
        spawn: Option<&Object>,
    ) -> crate::modules::ExitDoorType {
        ContainModuleInterface::reserve_door_for_exit(&mut self.base, spawner, spawn)
    }

    fn process_damage_to_contained(&mut self, percent_damage: f32) {
        let _ = self.base.process_damage_to_contained(percent_damage);
    }

    fn on_selling(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_selling().map_err(|e| e.into())
    }

    fn redeploy_riders_at(&mut self, owner_pos: &Coord3D, fire_points: &[Matrix3D]) {
        self.base.redeploy_riders_at(owner_pos, fire_points);
    }

    fn passengers_in_turret(&self) -> bool {
        self.base.passengers_in_turret()
    }

    fn is_displayed_on_control_bar(&self) -> bool {
        OverlordContain::is_displayed_on_control_bar(self)
    }

    fn is_garrisonable(&self) -> bool {
        OverlordContain::is_garrisonable(self)
    }

    fn is_heal_contain(&self) -> bool {
        OverlordContain::is_heal_contain(self)
    }

    fn is_immune_to_clear_building_attacks(&self) -> bool {
        OverlordContain::is_immune_to_clear_building_attacks(self)
    }

    fn is_kick_out_on_capture(&self) -> bool {
        OverlordContain::is_kick_out_on_capture(self)
    }

    fn is_passenger_allowed_to_fire(&self, id: Option<ObjectID>) -> bool {
        OverlordContain::is_passenger_allowed_to_fire(self, id)
    }

    fn passes_weapon_bonus_to_passengers(&self) -> bool {
        self.base.passes_weapon_bonus_to_passengers()
    }

    fn set_passenger_allowed_to_fire(&mut self, allowed: bool) {
        self.base.set_passenger_allowed_to_fire(allowed);
    }

    fn is_enclosing_container_for(&self, obj: &Object) -> bool {
        OverlordContain::is_enclosing_container_for(self, obj)
    }

    fn client_visible_contained_flash_as_selected(
        &mut self,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OverlordContain::client_visible_contained_flash_as_selected(self).map_err(|e| e.into())
    }

    fn friend_get_rider(&self) -> Option<ObjectID> {
        OverlordContain::friend_get_rider(self)
    }
}

impl ContainerInterface for OverlordContain {
    fn can_contain(&self, obj: &Object) -> bool {
        self.is_valid_container_for(obj, true)
    }

    fn add_object(&mut self, obj_id: ObjectID) -> GameResult<()> {
        self.add_to_contain(obj_id)
    }

    fn remove_object(&mut self, obj_id: ObjectID) -> GameResult<()> {
        self.remove_from_contain(obj_id, false)
    }

    fn get_usage(&self) -> (u32, u32) {
        let current = self.get_contain_count();
        let max = match self.get_contain_max() {
            super::CONTAIN_MAX_UNKNOWN => u32::MAX,
            value if value < 0 => u32::MAX,
            value => value as u32,
        };
        (current, max)
    }
}

#[cfg(test)]
#[path = "derived_contain_admission_tests.rs"]
mod derived_contain_admission_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn authored_overlord_block_reads_inherited_and_derived_fields_once() {
        let mut first = OverlordContainModuleData::default();
        let mut next = OverlordContainModuleData::default();
        INI::new().with_inline_source(
            "AllowInsideKindOf = INFANTRY\nSlots = 3\nPayloadTemplateName = AuthoredBunker\nExperienceSinkForRider = No\nEnd\nSlots = 7\nEnd",
            |ini| { first.parse_from_ini(ini)?; next.parse_from_ini(ini) },
        ).unwrap();
        assert_eq!(
            first.base.base.allow_inside_kind_of,
            KindOf::Infantry.cpp_mask()
        );
        assert_eq!(first.base.slot_capacity, 3);
        assert_eq!(first.payload_template_names, ["AuthoredBunker"]);
        assert!(!first.experience_sink_for_rider);
        assert_eq!(next.base.slot_capacity, 7);
        assert!(next.payload_template_names.is_empty());
        assert!(next.experience_sink_for_rider);
    }

    use super::*;
    use game_engine::common::system::{XferBlockSize, XferMode, XferStatus};
    use std::io;

    struct RecordingXfer {
        bytes: Vec<u8>,
    }

    impl RecordingXfer {
        fn new() -> Self {
            Self { bytes: Vec::new() }
        }
    }

    impl Xfer for RecordingXfer {
        fn get_xfer_mode(&self) -> XferMode {
            XferMode::Save
        }

        fn get_identifier(&self) -> &str {
            "overlord-contain-test"
        }

        fn set_options(&mut self, _options: u32) {}

        fn clear_options(&mut self, _options: u32) {}

        fn get_options(&self) -> u32 {
            0
        }

        fn open(&mut self, _identifier: &str) -> Result<(), XferStatus> {
            Ok(())
        }

        fn close(&mut self) -> Result<(), XferStatus> {
            Ok(())
        }

        fn begin_block(&mut self) -> Result<XferBlockSize, XferStatus> {
            Ok(0)
        }

        fn end_block(&mut self) -> Result<(), XferStatus> {
            Ok(())
        }

        fn skip(&mut self, _data_size: i32) -> Result<(), XferStatus> {
            Ok(())
        }

        fn xfer_snapshot(&mut self, _snapshot: &mut dyn Snapshotable) -> Result<(), XferStatus> {
            Ok(())
        }

        fn xfer_ascii_string(&mut self, _ascii_string_data: &mut String) -> io::Result<()> {
            Ok(())
        }

        fn xfer_unicode_string(&mut self, _unicode_string_data: &mut String) -> io::Result<()> {
            Ok(())
        }

        fn xfer_implementation(&mut self, data: &mut [u8]) -> io::Result<()> {
            self.bytes.extend_from_slice(data);
            Ok(())
        }

        fn xfer_readonly(&mut self, data: &[u8]) -> io::Result<()> {
            self.bytes.extend_from_slice(data);
            Ok(())
        }
    }

    #[test]
    fn test_overlord_module_data_defaults() {
        let module_data = OverlordContainModuleData::default();
        assert_eq!(module_data.experience_sink_for_rider, true);
        assert!(module_data.payload_template_names.is_empty());
    }

    #[test]
    fn test_overlord_is_special_container() {
        // Would require mock object setup
        // let overlord = OverlordContain::new(...).unwrap();
        // assert!(overlord.is_special_overlord_style_container());
    }

    #[test]
    fn overlord_payload_created_uses_inherited_transport_state_like_cpp() {
        let mut contain = OverlordContain::new(Weak::new(), ModuleDataHandle::new(ContainModuleDataAdapter::new(OverlordContainModuleData::default())))
            .expect("overlord contain constructs");
        contain.base.set_payload_created(true);

        let state = contain.save_state().expect("overlord saves state");

        assert_eq!(state.get("payload_created"), Some(&vec![1]));
        assert_eq!(state.get("redirection_activated"), Some(&vec![0]));
    }

    #[test]
    fn xfer_writes_transport_state_before_overlord_redirection_like_cpp() {
        let mut contain = OverlordContain::new(Weak::new(), ModuleDataHandle::new(ContainModuleDataAdapter::new(OverlordContainModuleData::default())))
            .expect("overlord contain constructs");
        contain.base.set_payload_created(true);
        contain.redirection_activated = true;

        let mut xfer = RecordingXfer::new();
        Snapshotable::xfer(&mut contain, &mut xfer).expect("overlord xfer succeeds");

        assert_eq!(xfer.bytes[0], 1, "OverlordContain xfer version");
        assert_eq!(xfer.bytes[1], 1, "delegated TransportContain xfer version");
        assert_eq!(
            xfer.bytes.last(),
            Some(&1),
            "C++ xfers m_redirectionActivated after TransportContain state"
        );
    }

    #[test]
    fn get_contained_objects_redirects_to_bunker_when_active() {
        let _serial = crate::test_sync::lock();
        let common = Arc::new(game_engine::common::common_services::CommonServices::new());
        let services = crate::system::engine_stores::new_world_services();
        game_engine::common::common_services::with_common_services(&common, || {
            crate::system::engine_stores::with_world_services(&services, || {
                let overlord = Arc::new(RwLock::new(Object::new_test(9201, 500.0)));
                let bunker = Arc::new(RwLock::new(Object::new_test(9202, 300.0)));
                let occupant = Arc::new(RwLock::new(Object::new_test(9203, 100.0)));
                for (id, obj) in [(9201, &overlord), (9202, &bunker), (9203, &occupant)] {
                    services.object_registry().register_object(id, obj);
                }

                let mut bunker_data = TransportContainModuleData::default();
                bunker_data.slot_capacity = 5;
                let mut bunker_contain = TransportContain::new(
                    Arc::downgrade(&bunker),
                    ModuleDataHandle::new(ContainModuleDataAdapter::new(bunker_data)),
                )
                .unwrap();
                bunker_contain
                    .base
                    .bind_owning_world(&Arc::downgrade(&services));
                bunker_contain
                    .base
                    .add_to_contain_list(9203)
                    .expect("occupant added to bunker");
                bunker
                    .write()
                    .unwrap()
                    .set_contain(Some(Arc::new(Mutex::new(bunker_contain))));

                let mut overlord_contain = OverlordContain::new(
                    Arc::downgrade(&overlord),
                    ModuleDataHandle::new(ContainModuleDataAdapter::new(
                        OverlordContainModuleData::default(),
                    )),
                )
                .unwrap();
                overlord_contain
                    .base
                    .base
                    .bind_owning_world(&Arc::downgrade(&services));
                overlord_contain
                    .base
                    .base
                    .add_to_contain_list(9202)
                    .expect("bunker added to overlord");

                // Before redirection is activated: returns Overlord's own rider list.
                assert_eq!(
                    ContainModuleInterface::get_contained_objects(&overlord_contain).as_ref(),
                    &[9202]
                );

                // Once redirected: C++ OverlordContain::getContainedItemsList delegates to bunker.
                overlord_contain.redirection_activated = true;
                assert_eq!(
                    ContainModuleInterface::get_contained_objects(&overlord_contain).as_ref(),
                    &[9203]
                );

                for id in [9201, 9202, 9203] {
                    services.object_registry().unregister_object(id);
                }
            });
        });
    }
}
