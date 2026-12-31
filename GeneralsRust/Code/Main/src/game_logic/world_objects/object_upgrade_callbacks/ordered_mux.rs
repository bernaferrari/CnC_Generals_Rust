//! Object::updateUpgradeModules / removeUpgrade and the typed UpgradeMux pass.
use super::*;
use crate::game_logic::thing::ReceivingClientTemplate;
use game_engine::common::system::upgrade::{
    ActiveShroudUpgradeModuleData, ArmorUpgradeModuleData, CommandSetUpgradeModuleData,
    ExperienceScalarUpgradeModuleData, GrantScienceUpgradeModuleData, MaxHealthUpgradeModuleData,
    ModelConditionUpgradeModuleData, ObjectCreationUpgradeDefinition,
    PassengersFireUpgradeModuleData, PowerPlantUpgradeModuleData, RadarUpgradeModuleData,
    ReplaceObjectUpgradeModuleData, StatusBitsUpgradeModuleData, StealthUpgradeModuleData,
    SubObjectsUpgradeModuleData, UpgradeMask, UpgradeMuxDefinition, WeaponBonusUpgradeModuleData,
    WeaponSetUpgradeModuleData,
};
use generals_sim::object::unpause_special_power_upgrade::UnpauseSpecialPowerUpgradeModuleData;
use generals_sim::upgrade::UpgradeConditions;

// A declaration's name, concrete data and saved execution key must agree.
// Slots with their own serialized arrays are handled separately below.
macro_rules! named_upgrades {
    ($($kind:ident => $data:ty),+ $(,)?) => {
        enum NamedUpgrade {
            $($kind(UpgradeData<$data>)),+
        }

        impl NamedUpgrade {
            fn bind(name: &str, data: &ModuleDataHandle) -> Option<(&'static str, Self)> {
                $(
                    let class = concat!(stringify!($kind), "Upgrade");
                    if name.eq_ignore_ascii_case(class) {
                        return Some((class, Self::$kind(UpgradeData::typed(data)?)));
                    }
                )+
                None
            }

            fn with_definition<R>(&self, f: impl FnOnce(&UpgradeMuxDefinition) -> R)
                -> generals_sim::GameLogicResult<R>
            {
                match self {
                    $(Self::$kind(data) => Ok(f(&data.read()?.upgrade_mux_data.definition))),+
                }
            }
        }
    }
}

named_upgrades! {
    ReplaceObject => ReplaceObjectUpgradeModuleData,
    Armor => ArmorUpgradeModuleData,
    Stealth => StealthUpgradeModuleData,
    ModelCondition => ModelConditionUpgradeModuleData,
    SubObjects => SubObjectsUpgradeModuleData,
    CommandSet => CommandSetUpgradeModuleData,
    PowerPlant => PowerPlantUpgradeModuleData,
    PassengersFire => PassengersFireUpgradeModuleData,
    MaxHealth => MaxHealthUpgradeModuleData,
    GrantScience => GrantScienceUpgradeModuleData,
    ExperienceScalar => ExperienceScalarUpgradeModuleData,
    ActiveShroud => ActiveShroudUpgradeModuleData,
    WeaponSet => WeaponSetUpgradeModuleData,
    WeaponBonus => WeaponBonusUpgradeModuleData,
    UnpauseSpecialPower => UnpauseSpecialPowerUpgradeModuleData,
}

enum AuthoredOrderedUpgrade {
    ObjectCreation(usize, UpgradeData<ObjectCreationUpgradeDefinition>),
    StatusBits(usize, UpgradeData<StatusBitsUpgradeModuleData>),
    CostModifier(AuthoredCostModifierUpgrade),
    Radar(usize, UpgradeData<RadarUpgradeModuleData>),
    Named(String, NamedUpgrade),
}

#[derive(Default)]
struct UpgradeLatchCounts {
    object_creation: usize,
    status_bits: usize,
    cost_modifier: usize,
    radar: usize,
    power_plant: usize,
}

impl UpgradeLatchCounts {
    /// Allocate ordinals only after the matching typed data has been admitted.
    fn bind(
        &mut self,
        source_index: usize,
        name: &str,
        tag: &str,
        handle: &ModuleDataHandle,
    ) -> Option<AuthoredOrderedUpgrade> {
        use AuthoredOrderedUpgrade as Module;
        if name.eq_ignore_ascii_case("ObjectCreationUpgrade") {
            let data =
                UpgradeData::project(handle, |data| data.get_object_creation_upgrade_definition())?;
            let slot = self.object_creation;
            self.object_creation += 1;
            return Some(Module::ObjectCreation(slot, data));
        }
        if name.eq_ignore_ascii_case("StatusBitsUpgrade") {
            let data = UpgradeData::typed(handle)?;
            let slot = self.status_bits;
            self.status_bits += 1;
            return Some(Module::StatusBits(slot, data));
        }
        if name.eq_ignore_ascii_case("CostModifierUpgrade") {
            let module = AuthoredCostModifierUpgrade::from_data(self.cost_modifier, handle)?;
            self.cost_modifier += 1;
            return Some(Module::CostModifier(module));
        }
        if name.eq_ignore_ascii_case("RadarUpgrade") {
            let data = UpgradeData::typed(handle)?;
            let slot = self.radar;
            self.radar += 1;
            return Some(Module::Radar(slot, data));
        }
        let (class, effect) = NamedUpgrade::bind(name, handle)?;
        let key = if matches!(effect, NamedUpgrade::PowerPlant(_)) {
            let slot = self.power_plant;
            self.power_plant += 1;
            super::super::authored_upgrade_modules::control_rods_upgrade_key(
                slot,
                (!tag.is_empty()).then_some(tag),
            )
        } else {
            format!("{class}#{source_index}")
        };
        Some(Module::Named(key, effect))
    }

    fn align(&self, object: &mut Object) {
        let applied = &mut object.armament.upgrades.applied_modules;
        applied
            .object_creation_upgrade_executed
            .resize(self.object_creation, false);
        applied
            .status_bits_upgrade_executed
            .resize(self.status_bits, false);
        applied
            .cost_modifier_upgrade_executed
            .resize(self.cost_modifier, false);
        applied.radar_upgrade_executed.resize(self.radar, false);
        applied
            .radar_upgrade_contributors
            .resize(self.radar, Vec::new());
    }
}

/// A single Object's scheduled callbacks, before any sibling can mutate its mask.
pub(super) struct AuthoredUpgradePass<'a> {
    object_id: ObjectId,
    birth: std::sync::Weak<()>,
    pending_upgrade: Option<&'a str>,
    modules: Vec<AuthoredOrderedUpgrade>,
    mask: UpgradeMask,
}

impl AuthoredOrderedUpgrade {
    fn already_executed(&self, object: &Object) -> bool {
        let upgrades = &object.armament.upgrades;
        let slots = &upgrades.applied_modules;
        match self {
            Self::ObjectCreation(i, _) => slots.object_creation_upgrade_executed.get(*i),
            Self::StatusBits(i, _) => slots.status_bits_upgrade_executed.get(*i),
            Self::CostModifier(cost) => slots.cost_modifier_upgrade_executed.get(cost.state_index),
            Self::Radar(i, _) => slots.radar_upgrade_executed.get(*i),
            Self::Named(key, _) => return upgrades.applied_upgrades.contains(key),
        }
        .copied()
        .unwrap_or_default()
    }

    /// Object.cpp resetUpgrade changes only execution state. Effects such as
    /// granted science, extra health, command sets and decals remain published.
    fn set_executed(self, object: &mut Object, executed: bool) {
        let upgrades = &mut object.armament.upgrades;
        let slots = &mut upgrades.applied_modules;
        let slot = match self {
            Self::ObjectCreation(i, _) => slots.object_creation_upgrade_executed.get_mut(i),
            Self::StatusBits(i, _) => slots.status_bits_upgrade_executed.get_mut(i),
            Self::CostModifier(cost) => slots
                .cost_modifier_upgrade_executed
                .get_mut(cost.state_index),
            Self::Radar(i, _) => slots.radar_upgrade_executed.get_mut(i),
            Self::Named(key, _) => {
                if executed {
                    upgrades.applied_upgrades.insert(key);
                } else {
                    upgrades.applied_upgrades.remove(&key);
                }
                return;
            }
        };
        if let Some(slot) = slot {
            *slot = executed;
        }
    }

    fn with_upgrade_definition<R>(
        &self,
        f: impl FnOnce(&UpgradeMuxDefinition) -> R,
    ) -> generals_sim::GameLogicResult<R> {
        match self {
            Self::ObjectCreation(_, data) => Ok(f(&data.read()?.upgrade_mux_data.definition)),
            Self::StatusBits(_, data) => Ok(f(&data.read()?.upgrade_mux_data.definition)),
            Self::CostModifier(cost) => Ok(f(&cost.data.read()?.upgrade_mux_data.definition)),
            Self::Radar(_, data) => Ok(f(&data.read()?.upgrade_mux_data.definition)),
            Self::Named(_, effect) => effect.with_definition(f),
        }
    }
}

impl GameLogic {
    fn authored_ordered_upgrade_modules(
        &mut self,
        object_id: ObjectId,
    ) -> Vec<AuthoredOrderedUpgrade> {
        let Some(object) = self.objects.get_mut(&object_id) else {
            return Vec::new();
        };
        let Some(template) = object
            .get_template()
            .draw
            .receiving_client_template
            .as_ref()
        else {
            return Vec::new();
        };
        let mut counts = UpgradeLatchCounts::default();
        let modules = Self::ordered_upgrades(template, &mut counts).collect();
        counts.align(object);
        modules
    }

    /// Use the factory-pinned roster in declaration order. Overrides apply only to later actors.
    fn ordered_upgrades<'a>(
        template: &'a ReceivingClientTemplate,
        counts: &'a mut UpgradeLatchCounts,
    ) -> impl Iterator<Item = AuthoredOrderedUpgrade> + 'a {
        template
            .behavior_modules()
            .iter()
            .enumerate()
            .filter_map(move |(index, module)| {
                counts.bind(
                    index,
                    module.name.as_str(),
                    module.module_tag.as_str(),
                    module.data,
                )
            })
    }

    fn module_would_upgrade(
        &self,
        object: &Object,
        module: &AuthoredOrderedUpgrade,
        mux: &UpgradeMuxDefinition,
        key_mask: UpgradeMask,
        pending: Option<&str>,
    ) -> bool {
        if !matches!(
            module,
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::UnpauseSpecialPower(_))
        ) {
            return self.upgrade_mux_would_run(mux, key_mask);
        }
        // Some receiving maps carry named research without an UpgradeCenter
        // entry. Preserve that source only for names with no assigned mask.
        let player = object.owner_player_id.and_then(|id| self.roster.players.get(&id));
        let has = |name: &game_engine::common::ascii_string::AsciiString| {
            let name = name.as_str();
            if let Some(template) = self.upgrade_template(name) {
                return key_mask.test_for_any(template.get_mask());
            }
            pending.is_some_and(|grant| grant.eq_ignore_ascii_case(name))
                || player.is_some_and(|player| player.has_unlocked_upgrade(name))
        };
        !mux.conflicting_upgrade_names.iter().any(has)
            && mux.activation_names().next().is_some()
            && if mux.requires_all_triggers {
                mux.activation_names().all(has)
            } else {
                mux.activation_names().any(has)
            }
    }

    /// Object::affectedByUpgrade asks what the combined mask would activate.
    /// Read the same module definitions and latches as the execution pass.
    pub(crate) fn authored_object_would_upgrade(&self, object: &Object, upgrade: &str) -> bool {
        let Some(template) = object
            .get_template()
            .draw
            .receiving_client_template
            .as_ref()
        else {
            return false;
        };
        let key_mask = self.combined_object_and_player_upgrade_mask(object.id, Some(upgrade));
        Self::ordered_upgrades(template, &mut UpgradeLatchCounts::default()).any(|module| {
            !module.already_executed(object)
                && module
                    .with_upgrade_definition(|mux| {
                        self.module_would_upgrade(object, &module, mux, key_mask, Some(upgrade))
                    })
                    .unwrap_or(false)
        })
    }

    pub(super) fn prepare_authored_upgrade_pass<'a>(
        &mut self,
        object_id: ObjectId,
        pending_upgrade: Option<&'a str>,
    ) -> Option<AuthoredUpgradePass<'a>> {
        let object = self.objects.get(&object_id)?;
        if object.under_construction_status()
            || object.status.destroyed
            || self.player_owner_for_host_object(object).is_none()
        {
            return None;
        }
        let birth = std::sync::Arc::downgrade(&object.display.visual_draw_identity_token);
        Some(AuthoredUpgradePass {
            object_id,
            birth,
            pending_upgrade,
            modules: self.authored_ordered_upgrade_modules(object_id),
            mask: self.combined_object_and_player_upgrade_mask(object_id, pending_upgrade),
        })
    }

    /// Run the typed UpgradeMux families in declaration order. Unmigrated
    /// families still run through the residual path.
    pub(super) fn execute_authored_ordered_upgrade_modules(
        &mut self,
        pass: AuthoredUpgradePass<'_>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let AuthoredUpgradePass {
            object_id,
            birth,
            pending_upgrade,
            modules,
            mask: key_mask,
        } = pass;
        for module in modules {
            if !self.object_birth_matches(object_id, &birth) {
                return Ok(());
            }
            let Some(object) = self.objects.get(&object_id) else {
                return Ok(());
            };
            if module.already_executed(object) {
                continue;
            }
            let Some(fx_list) = module.with_upgrade_definition(|mux| {
                self.module_would_upgrade(object, &module, mux, key_mask, pending_upgrade).then(|| {
                    mux.fx_list_name
                        .as_ref()
                        .map(|name| name.as_str().to_owned())
                })
            })?
            else {
                continue;
            };
            if let Some(fx_list) = fx_list {
                let _ = self.dispatch_fx_list_at_host_object_with_effects(
                    &fx_list,
                    object_id,
                    None,
                    presentation_effects,
                );
                // FX nuggets can synchronously execute gameplay callbacks.
                // Never apply this module's removals/OCL to a replacement
                // admitted under the same ObjectId.
                if !self.object_birth_matches(object_id, &birth) {
                    return Ok(());
                }
            }
            let removal_names =
                module.with_upgrade_definition(|mux| mux.removal_upgrade_names.clone())?;
            for removed in &removal_names {
                self.remove_object_upgrade_with_receiving_rules(object_id, removed.as_str());
            }
            let result = self.apply_ordered_upgrade_effect(
                object_id,
                &birth,
                pending_upgrade,
                &module,
                interpreter,
                presentation_effects,
            );
            if self.object_birth_matches(object_id, &birth)
                && let Some(object) = self.objects.get_mut(&object_id)
            {
                module.set_executed(object, true);
            }
            result?;
        }
        Ok(())
    }

    fn apply_ordered_upgrade_effect(
        &mut self,
        object_id: ObjectId,
        birth: &std::sync::Weak<()>,
        pending_upgrade: Option<&str>,
        module: &AuthoredOrderedUpgrade,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        match module {
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::UnpauseSpecialPower(power)) => {
                let data = power.read()?;
                if let Some(template) = data.special_power_template()
                    && let Some(object) = self.objects.get_mut(&object_id)
                {
                    object.unpause_matching_power_modules(template.get_name());
                    if let Some(upgrade) = pending_upgrade {
                        self.behavior
                            .upgrade_effects
                            .upgrade_module_log
                            .record_unpause(upgrade);
                    }
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::ReplaceObject(data)) => {
                let target = data.read()?.replace_object_name().as_str().to_owned();
                self.replace_object_with_effects(
                    object_id,
                    birth,
                    &target,
                    false,
                    interpreter,
                    presentation_effects,
                )
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::ModelCondition(data)) => {
                if let Some(object) = self
                    .objects
                    .get_mut(&object_id)
                    .filter(|object| object.display.visuals.has_drawable)
                {
                    object.model_condition_bits |= data.read()?.condition_flag().bits();
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::SubObjects(data)) => {
                self.apply_sub_object_upgrade_effect(object_id, &*data.read()?);
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::Armor(data)) => {
                use crate::game_logic::host_upgrades::UPGRADE_AMERICA_CHEMICAL_SUITS;
                if let Some(object) = self.objects.get_mut(&object_id) {
                    if !object.is_inactive_body() {
                        object.set_armor_set_player_upgrade(true);
                    }
                    // ArmorUpgrade.cpp:76–80 tests the authored trigger list.
                    if data
                        .read()?
                        .upgrade_mux_data
                        .definition
                        .is_triggered_by(UPGRADE_AMERICA_CHEMICAL_SUITS)
                    {
                        object.apply_chemical_suit_decal();
                    }
                    if let Some(upgrade) = pending_upgrade {
                        self.behavior
                            .upgrade_effects
                            .upgrade_module_log
                            .record_armor_set(upgrade);
                    }
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::Stealth(_)) => {
                self.apply_stealth_upgrade_effect(object_id);
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::CommandSet(data)) => {
                let data = data.read()?;
                // CommandSetUpgrade.cpp:47–78 reads the completed masks at
                // invocation, after preceding callbacks and this module's removals.
                let use_alternative = self
                    .upgrade_template(data.trigger_alt().as_str())
                    .is_some_and(|trigger| {
                        self.combined_object_and_player_upgrade_mask(object_id, None)
                            .test_for_any(trigger.get_mask())
                    });
                let name = if use_alternative {
                    data.command_set_alt()
                } else {
                    data.command_set_name()
                };
                if let Some(object) = self.objects.get_mut(&object_id) {
                    object.set_command_set_override(
                        (!name.is_empty()).then(|| name.as_str().to_owned()),
                    );
                    self.behavior
                        .upgrade_effects
                        .replace_grant_command_upgrades
                        .record_command_set(name.as_str());
                    if let Some(ui) = presentation_effects.ui.as_deref_mut() {
                        ui.mark_control_bar_dirty();
                    }
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::StatusBits(_, data) => {
                // The module already stores masks in ObjectStatus order.
                // Release its read guard before synchronous world callbacks.
                let (set, clear) = {
                    let data = data.read()?;
                    (data.status_to_set().bits(), data.status_to_clear().bits())
                };
                if let Some((set_count, clear_count)) = self
                    .apply_object_status_bits_upgrade_with_effects(
                        object_id,
                        set,
                        clear,
                        presentation_effects,
                    )
                {
                    self.behavior
                        .behavior_modules
                        .status_bits_upgrade_reg
                        .record_apply(set_count, clear_count);
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::CostModifier(module) => {
                let data = &module.data;
                if let Some(owner_id) = self
                    .objects
                    .get(&object_id)
                    .and_then(|object| self.player_owner_for_host_object(object))
                    && let Some(player) = self.roster.players.get_mut(&owner_id)
                {
                    let data = data.read()?;
                    player.add_authored_kind_of_production_cost_change(
                        data.kind_of(),
                        data.percentage(),
                    );
                    if let Some(upgrade) = pending_upgrade {
                        self.behavior
                            .upgrade_effects
                            .upgrade_module_log
                            .record_cost(upgrade);
                    }
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::PowerPlant(_)) => {
                if let Some(object) = self.objects.get(&object_id) {
                    let template = object.get_template();
                    let bonus = template.power_plant.energy_bonus.unwrap_or(0);
                    let animate_rods = template.power_plant.power_plant_update.is_some();
                    self.change_object_power_bonus(object_id, bonus);
                    if animate_rods {
                        self.begin_power_plant_rods_extend(object_id);
                    }
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::Radar(slot, data) => {
                let proof = data.read()?.is_disable_proof();
                self.grant_radar_upgrade_slot(object_id, *slot, proof);
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::PassengersFire(_)) => {
                let owner = self.redirected_containment_owner(object_id);
                if let Some(contain) = self.objects.get_mut(&owner)
                    && contain.thing().template.transport.contain_module.kind
                        != crate::game_logic::ContainModuleKind::None
                {
                    contain.transit.passengers.passengers_allowed_to_fire = true;
                    self.behavior
                        .behavior_modules
                        .passengers_fire_upgrade_reg
                        .record_apply(1);
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::MaxHealth(data)) => {
                if let Some(object) = self.objects.get_mut(&object_id) {
                    object.apply_authored_max_health_upgrade(&*data.read()?);
                    self.feedback
                        .health_events
                        .record_applied_heal(object_id, object.active_body_ledger.health.current);
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::GrantScience(data)) => {
                // GrantScienceUpgrade.cpp:66-80 -> Player::grantScience -> Player::addScience:
                // honor IsGrantable, wake matching special powers, mark UI dirty, and notify scripts.
                let science = data.read()?.grant_science_name().as_str().trim().to_owned();
                if !science.is_empty() && !science.eq_ignore_ascii_case("None") {
                    let owner = self
                        .objects
                        .get(&object_id)
                        .and_then(|object| self.player_owner_for_host_object(object));
                    if let Some(owner) = owner {
                        let ui = &mut presentation_effects.ui;
                        let gained = self.apply_receiving_science_action(
                                owner,
                                &science,
                                true,
                                interpreter.map(crate::game_logic::ScriptExecution::interpreter),
                                &mut |event| {
                                    if event
                                        == game_engine::common::message_stream::ReceivingRankScienceUi::ScienceAdded
                                        && let Some(ui) = ui.as_deref_mut() {
                                            ui.mark_control_bar_dirty();
                                        }
                                },
                            );
                        if gained {
                            self.behavior
                                .upgrade_effects
                                .replace_grant_command_upgrades
                                .record_science(&science);
                        }
                    }
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::ExperienceScalar(data)) => {
                // ExperienceScalarUpgrade.cpp:52-62: add m_addXPScalar to existing scalar.
                let add = data.read()?.add_xp_scalar();
                if let Some(object) = self.objects.get_mut(&object_id) {
                    object.add_experience_scalar(add);
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::ActiveShroud(data)) => {
                // ActiveShroudUpgrade.cpp:58-66: setShroudRange + handlePartitionCellMaintenance.
                let range = data.read()?.new_shroud_range();
                self.apply_active_shroud_upgrade(object_id, range);
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::WeaponSet(_)) => {
                if let Some(object) = self.objects.get_mut(&object_id) {
                    // WeaponSetUpgrade.cpp:27-32: a selection
                    // change rebinds concrete Weapons immediately.
                    object.set_weapon_condition_at_frame(3, true, self.timing.frame);
                }
                if let Some(upgrade) = pending_upgrade {
                    self.behavior
                        .upgrade_effects
                        .upgrade_module_log
                        .record_weapon_set(upgrade);
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::Named(_, NamedUpgrade::WeaponBonus(_)) => {
                self.enable_player_weapon_bonus(object_id);
                if let Some(upgrade) = pending_upgrade {
                    self.behavior
                        .upgrade_effects
                        .upgrade_module_log
                        .record_weapon_bonus(upgrade);
                }
                Ok(())
            }
            AuthoredOrderedUpgrade::ObjectCreation(_, data) => {
                let (ocl_name, module_drone_kind) = {
                    let data = data.read()?;
                    let ocl_name = data
                        .ocl_name()
                        .map(str::trim)
                        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("None"))
                        .map(str::to_owned);
                    let kind = pending_upgrade
                            .and_then(crate::game_logic::host_slave_drones::SlaveDroneKind::from_upgrade_name)
                            .or_else(|| data.upgrade_mux_data.definition.activation_names()
                                .find_map(|name| crate::game_logic::host_slave_drones::SlaveDroneKind::from_upgrade_name(name.as_str())));
                    (ocl_name, kind)
                };
                if let Some(ocl_name) = ocl_name {
                    let slave_kind = module_drone_kind.filter(|kind| {
                        ocl_name.eq_ignore_ascii_case(
                            crate::game_logic::host_slave_drones::drone_ocl_name(*kind),
                        )
                    });
                    self.apply_object_creation_upgrade_ocl_with_interpreter_and_effects(
                        object_id,
                        &ocl_name,
                        slave_kind,
                        birth,
                        interpreter,
                        presentation_effects,
                    )
                } else {
                    Ok(())
                }
            }
        }
    }

    /// WeaponBonusUpgrade.cpp:62-68 and Object.cpp:4650-4672 update a
    /// condition on the existing weapons, notifying only on a bit change.
    pub(in crate::game_logic) fn enable_player_weapon_bonus(&mut self, id: ObjectId) {
        if let Some(object) = self.objects.get_mut(&id)
            && !object.armament.upgrades.weapon_bonus_player_upgrade
        {
            object.set_weapon_bonus_player_upgrade(true);
            self.notify_owned_weapon_bonus_change(id);
        }
    }

    /// Re-evaluate the combined mask after construction completion. C++
    /// `updateUpgradeModules` sees object upgrades already present in the mask,
    /// even when they were granted while `UNDER_CONSTRUCTION` blocked modules.
    pub(crate) fn update_authored_upgrade_modules_with_effects(
        &mut self,
        object_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(pass) = self.prepare_authored_upgrade_pass(object_id, None) else {
            return Ok(());
        };
        self.execute_authored_ordered_upgrade_modules(pass, interpreter, presentation_effects)
    }

    fn combined_object_and_player_upgrade_mask(
        &self,
        object_id: ObjectId,
        pending_upgrade: Option<&str>,
    ) -> UpgradeMask {
        let Some(object) = self.objects.get(&object_id) else {
            return UpgradeMask::none();
        };
        // C++ Object::updateUpgradeModules combines two separate masks:
        // completed upgrades on this Object and completed upgrades on its
        // current controlling Player. Object grant names are explicit
        // provenance: C++ Object::giveUpgrade records any supplied template's
        // mask, even when that template is Type=PLAYER. Keep object upgrades
        // available when there is no controlling Player.
        let mut mask = object
            .armament
            .upgrades
            .completed_object_upgrades
            .iter()
            .filter_map(|name| self.upgrade_template(name))
            .fold(UpgradeMask::none(), |mask, template| {
                mask | template.get_mask()
            });
        if let Some(owner_id) = self.player_owner_for_host_object(object)
            && let Some(player) = self.roster.players.get(&owner_id)
        {
            mask |= player
                .completed_upgrades
                .iter()
                .filter_map(|name| self.upgrade_template(name))
                .fold(UpgradeMask::none(), |mask, template| {
                    mask | template.get_mask()
                });
        }
        if let Some(pending) = pending_upgrade
            && let Some(template) = self.upgrade_template(pending)
        {
            mask |= template.get_mask();
        }
        mask
    }

    /// Main's raw Object tag mutator has no receiving world argument. Route
    /// production removals through this owner boundary so UpgradeMux reset uses
    /// this session's definitions rather than the process UpgradeCenter.
    pub(crate) fn remove_object_upgrade_with_receiving_rules(
        &mut self,
        object_id: ObjectId,
        upgrade: &str,
    ) -> bool {
        let removed_mask = self
            .upgrade_template(upgrade)
            .map(|template| template.get_mask().bits())
            .unwrap_or(0);
        let modules = self.authored_ordered_upgrade_modules(object_id);
        let reset: Vec<_> = modules
            .into_iter()
            .filter(|module| {
                removed_mask != 0
                    && module
                        .with_upgrade_definition(|mux| {
                            self.upgrade_activation_mask(mux) & removed_mask != 0
                        })
                        .unwrap_or(false)
            })
            .collect();
        let Some(object) = self.objects.get_mut(&object_id) else {
            return false;
        };
        let definitions = &self.definitions.map_definitions.upgrade_definitions;
        let shares_mask = |name: &str| {
            removed_mask != 0
                && definitions
                    .find_upgrade(name)
                    .is_some_and(|template| template.get_mask().bits() & removed_mask != 0)
        };
        let upgrades = &mut object.armament.upgrades;
        let before = upgrades.applied_upgrades.len() + upgrades.completed_object_upgrades.len();
        // Execution tags are exact keys. Completed upgrade names also accept INI casing.
        upgrades
            .applied_upgrades
            .retain(|name| name != upgrade && !shares_mask(name));
        upgrades
            .completed_object_upgrades
            .retain(|name| !name.eq_ignore_ascii_case(upgrade) && !shares_mask(name));
        let removed =
            before != upgrades.applied_upgrades.len() + upgrades.completed_object_upgrades.len();
        for module in reset {
            module.set_executed(object, false);
        }
        removed
    }

    fn upgrade_activation_mask(&self, data: &UpgradeMuxDefinition) -> u128 {
        data.activation_names()
            .filter_map(|name| self.upgrade_template(name.as_str()))
            .fold(0u128, |mask, template| mask | template.get_mask().bits())
    }

    /// SubObjectsUpgrade.cpp:63–108 rechecks live conflicts after the mux's
    /// FX and removals. Reveal also calls this effect without running the mux.
    fn apply_sub_object_upgrade_effect(
        &mut self,
        id: ObjectId,
        data: &SubObjectsUpgradeModuleData,
    ) {
        let conflicts = self.upgrade_conflict_mask(&data.upgrade_mux_data.definition);
        if conflicts.any()
            && self
                .combined_object_and_player_upgrade_mask(id, None)
                .test_for_any(conflicts)
        {
            return;
        }
        let Some(object) = self
            .objects
            .get_mut(&id)
            .filter(|object| object.display.visuals.has_drawable)
        else {
            return;
        };
        let shown: Vec<_> = data
            .show_sub_object_names()
            .iter()
            .map(|name| name.as_str())
            .collect();
        for name in &shown {
            object
                .display
                .appearance
                .sub_object_visibility
                .set_shown(name, true);
        }
        for name in data.hide_sub_object_names() {
            object
                .display
                .appearance
                .sub_object_visibility
                .set_shown(name.as_str(), false);
        }
        if !shown.is_empty() {
            self.behavior
                .upgrade_effects
                .sub_objects_upgrades
                .record(&shown);
        }
    }

    /// Object::forceRefreshSubObjectUpgradeStatus on the replacement Drawable.
    pub(in crate::game_logic) fn refresh_sub_objects_after_disguise(&mut self, id: ObjectId) {
        if !self.has_admitted_upgrade_roster(id) {
            return;
        }
        let modules = self.authored_ordered_upgrade_modules(id);
        let Some(object) = self.objects.get_mut(&id) else {
            return;
        };
        object.display.appearance.sub_object_visibility = Default::default();
        for module in modules {
            if let AuthoredOrderedUpgrade::Named(key, NamedUpgrade::SubObjects(data)) = module
                && self
                    .objects
                    .get(&id)
                    .is_some_and(|object| object.armament.upgrades.applied_upgrades.contains(&key))
                && let Ok(data) = data.read()
            {
                self.apply_sub_object_upgrade_effect(id, &data);
            }
        }
    }

    fn upgrade_conflict_mask(&self, data: &UpgradeMuxDefinition) -> UpgradeMask {
        data.conflicting_upgrade_names
            .iter()
            .filter_map(|name| self.upgrade_template(name.as_str()))
            .fold(UpgradeMask::none(), |mask, template| {
                mask | template.get_mask()
            })
    }

    fn upgrade_mux_would_run(&self, data: &UpgradeMuxDefinition, key_mask: UpgradeMask) -> bool {
        UpgradeConditions {
            activation: self.upgrade_activation_mask(data),
            conflicts: self.upgrade_conflict_mask(data).bits(),
            requires_all_triggers: data.requires_all_triggers,
        }
        .can_trigger(key_mask.bits())
    }
}

#[cfg(test)]
#[path = "object_creation_upgrade_birth_tests.rs"]
mod object_creation_upgrade_birth_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_module_data_never_consumes_an_execution_slot() {
        let mut counts = UpgradeLatchCounts::default();
        let weapon = ModuleDataHandle::new(WeaponSetUpgradeModuleData::default());
        let status = ModuleDataHandle::new(StatusBitsUpgradeModuleData::default());
        assert!(counts.bind(0, "StatusBitsUpgrade", "", &weapon).is_none());
        assert!(counts.bind(1, "WeaponBonusUpgrade", "", &weapon).is_none());
        assert!(matches!(
            counts.bind(2, "statusbitsupgrade", "", &status),
            Some(AuthoredOrderedUpgrade::StatusBits(0, _))
        ));
        assert!(matches!(counts.bind(3, "WEAPONSETUPGRADE", "", &weapon),
            Some(AuthoredOrderedUpgrade::Named(key, NamedUpgrade::WeaponSet(_)))
                if key == "WeaponSetUpgrade#3"));
        assert!(matches!(
            counts.bind(4, "StatusBitsUpgrade", "", &status),
            Some(AuthoredOrderedUpgrade::StatusBits(1, _))
        ));
    }
}
