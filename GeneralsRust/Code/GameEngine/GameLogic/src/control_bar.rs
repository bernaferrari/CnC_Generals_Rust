use std::collections::HashMap;
use std::sync::RwLock;

use crate::command_button::{CommandButton, CommandSet, MAX_COMMANDS_PER_SET};
use crate::upgrade::center::UpgradeCenter;
use crate::commands::command::CommandType;
use crate::common::KindOf;
use crate::common::types::ControlBarInterface;
use crate::object_manager::get_object_manager;
use crate::player::player_list;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::rts::{CommandSetHandle, PlayerHandle, ThingTemplateHandle};
use game_engine::rts::academy_stats::{
    AcademyTemplateContext, set_academy_template_context_provider,
};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct ControlBarBridge {
    /// Catalog of parsed CommandButtons keyed by their own exact name (C++
    /// `ControlBar::m_commandButtons` searched by `getName() == name`; C++
    /// has no numeric command-button id). The catalog is shared with the
    /// session's CommandSets so a script slot override can resolve to the
    /// name-keyed equivalent of C++'s cached `CommandButton*`.
    buttons_by_name: Arc<HashMap<String, CommandButton>>,
    command_sets: HashMap<String, CommandSet>,
    /// The owning world's `GameLogic::m_controlBarOverrides` (bound when the
    /// bridge is installed in that world's slot); unbound bridges have none.
    overrides: Option<ControlBarOverrides>,
}

/// C++ `GameLogic::m_controlBarOverrides`, shared by a world's GameLogic and
/// the CommandSets of that world's ControlBar (key: `'0'+slot` + set name).
pub type ControlBarOverrides = Arc<RwLock<generals_sim::command::ControlBarOverrides>>;

/// Result of resolving a `UNIT_BUILD` authorization through the live parsed
/// CommandButton/CommandSet/Object catalog.
///
/// `Unavailable` deliberately means that the shared catalog has not supplied
/// an identity for this producer yet.  Callers may use their legacy fallback
/// in that one case.  Once a producer resolves to a parsed CommandSet,
/// `Rejected` is fail-closed: no inferred factory family or button-name
/// convention is consulted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParsedUnitBuildAuthorization {
    Unavailable,
    Rejected,
    Authorized,
}

/// Match the typed GameLogic operation and exact Object template identity of
/// one parsed CommandButton.
///
/// The C++ GUI uses `UNIT_BUILD` as the operation and `Object = <template>`
/// as the target.  Keeping that pair separate prevents a similarly named
/// button, or a prefix/suffix of a template name, from granting production.
fn is_exact_unit_build_identity(
    command_type: CommandType,
    object_template: Option<&str>,
    requested_template: &str,
) -> bool {
    command_type == CommandType::QueueUnitCreate && object_template == Some(requested_template)
}

impl ControlBarBridge {
    /// Share this bridge's name-keyed catalog with every CommandSet. C++
    /// CommandSets store pointers into the ControlBar's catalog; Rust stores
    /// authored values in the slots and uses this shared catalog only for
    /// script replacement names.
    fn attach_catalog_to_command_sets(&mut self) {
        let catalog = Arc::clone(&self.buttons_by_name);
        for set in self.command_sets.values_mut() {
            set.set_catalog(Arc::clone(&catalog));
        }
    }

    /// Bind this catalog to its world's GameLogic override table (C++
    /// `CommandSet::getCommandButton` consults that world's TheGameLogic).
    pub(crate) fn bind_overrides(&mut self, overrides: ControlBarOverrides) {
        for set in self.command_sets.values_mut() {
            set.overrides = Some(Arc::clone(&overrides));
        }
        self.overrides = Some(overrides);
    }

    /// Build from the CommandButton/CommandSet catalog owned by `common`
    /// (C++ ControlBar.cpp:1060-1120: the engine's own ControlBar parses them).
    pub fn build_from_common(
        common: &game_engine::common::common_services::CommonServices,
    ) -> Result<Self, String> {
        Self::build_from_common_using(common, CommandButton::from_common)
    }

    pub fn build_from_common_with_upgrade_definitions(
        common: &game_engine::common::common_services::CommonServices,
        upgrade_definitions: &UpgradeCenter,
    ) -> Result<Self, String> {
        Self::build_from_common_using(common, |button| {
            CommandButton::from_common_with_upgrade_definitions(button, upgrade_definitions)
        })
    }

    fn build_from_common_using(
        common: &game_engine::common::common_services::CommonServices,
        mut make_button: impl FnMut(
            &game_engine::common::ini::ini_command_button::CommandButton,
        ) -> CommandButton,
    ) -> Result<Self, String> {
        let ui_defs = common.ini.ui_defs.read();
        let control_bar = &ui_defs.control_bar;
        let button_names: Vec<String> = control_bar
            .get_button_names()
            .into_iter()
            .cloned()
            .collect();

        // C++ ControlBar::findCommandButton compares the button's own name;
        // the parsed catalog stores one button per exact name, so the button
        // name is the catalog key (there is no numeric id in C++).
        let mut buttons_by_name = HashMap::new();

        for name in button_names {
            let Some(common_button) = control_bar.find_command_button_resolved(&name) else {
                continue;
            };
            let command_button = make_button(common_button);
            buttons_by_name.insert(command_button.name.clone(), command_button);
        }

        let mut command_sets = HashMap::new();
        {
            let manager = &ui_defs.command_set;
            for (name, set) in manager.iter_resolved_sets() {
                let mut command_set = CommandSet::new(name.clone());

                for index in 0..MAX_COMMANDS_PER_SET {
                    if let Some(button_name) = set.get_button_at_position(index) {
                        if let Some(button) = buttons_by_name.get(button_name) {
                            command_set.set_command_button(index, Some(button.clone()));
                        }
                    }
                }

                command_sets.insert(name.clone(), command_set);
            }
        }

        let mut bridge = Self {
            buttons_by_name: Arc::new(buttons_by_name),
            command_sets,
            overrides: None,
        };
        bridge.attach_catalog_to_command_sets();
        Ok(bridge)
    }

    /// Resolve a CommandButton by its unique name using the catalog's legacy
    /// compatibility rule: try the exact spelling first, then retry the
    /// uppercase spelling. This is intentionally narrower than a full ASCII
    /// case fold; mixed-case spellings are not aliased.
    pub fn find_command_button_by_name(&self, name: &str) -> Option<&CommandButton> {
        self.buttons_by_name.get(name).or_else(|| {
            let uppercase = name.to_ascii_uppercase();
            self.buttons_by_name.get(uppercase.as_str())
        })
    }

    /// Whether this ControlBar parsed any CommandButton.
    pub fn has_command_buttons(&self) -> bool {
        !self.buttons_by_name.is_empty()
    }

    pub fn find_command_set_by_name(&self, name: &str) -> Option<&CommandSet> {
        self.command_sets.get(name)
    }

    /// Whether this bridge was constructed from a non-empty parsed retail
    /// CommandButton + CommandSet catalog.
    fn has_resolved_command_set_catalog(&self) -> bool {
        !self.buttons_by_name.is_empty() && !self.command_sets.is_empty()
    }

    /// Check one producer CommandSet against an exact requested Object
    /// template.  `None` means the exact CommandSet identity is absent; it
    /// does not perform a case fold or an alias lookup.
    fn exact_unit_build_authorization(
        &self,
        command_set_name: &str,
        requested_template: &str,
    ) -> Option<bool> {
        let command_set = self.command_sets.get(command_set_name)?;
        Some(command_set.buttons.iter().flatten().any(|button| {
            is_exact_unit_build_identity(
                button.get_command_type(),
                button.get_object_template_name(),
                requested_template,
            )
        }))
    }

    /// Validate a script slot override the way the C++ action layer does.
    ///
    /// C++ `GameLogic::setControlBarOverride` writes only
    /// `m_controlBarOverrides`; it never mutates `CommandSet::m_command`
    /// (`GameLogic.cpp:4389-4395`, `ControlBar.cpp:800-818`). In particular
    /// the authored slot array must remain intact behind a removal/replacement.
    /// Missing replacement buttons are rejected here because C++ first resolves
    /// the script name through `ControlBar::findCommandButton` and silently
    /// does nothing when that lookup fails (`ScriptActions.cpp:6281-6301`).
    pub(crate) fn validate_command_set_slot_override(
        &self,
        slot: usize,
        button_name: Option<&str>,
    ) -> Result<Option<String>, String> {
        if slot >= MAX_COMMANDS_PER_SET {
            return Err(format!(
                "Command slot {} out of range [0, {})",
                slot, MAX_COMMANDS_PER_SET
            ));
        }

        button_name
            .map(|name| {
                self.find_command_button_by_name(name)
                    .map(|button| button.name.clone())
                    .ok_or_else(|| format!("Command button '{}' not found", name))
            })
            .transpose()
    }
}

#[cfg(any(test, feature = "internal"))]
fn with_bridge_slot<R>(
    f: impl FnOnce(
        &game_engine::common::owned_lock::ProjectedRwLock<
            crate::system::engine_stores::PresentationBridgeStores,
            Option<Arc<ControlBarBridge>>,
        >,
    ) -> R,
) -> R {
    let services = crate::system::engine_stores::active_services();
    let slot = services.control_bar_bridge();
    f(&slot)
}

/// Rebuild `world`'s bridge from the CommandButton/CommandSet catalog owned by
/// `world.common()`. Neither the catalog nor the slot is read from a peer.
pub fn refresh_control_bar_bridge_for_world(
    world: &crate::system::engine_stores::WorldServices,
    upgrade_definitions: Option<&UpgradeCenter>,
) -> Result<(), String> {
    let bridge = match upgrade_definitions {
        Some(upgrades) => {
            ControlBarBridge::build_from_common_with_upgrade_definitions(world.common(), upgrades)?
        }
        None => ControlBarBridge::build_from_common(world.common())?,
    };
    let mut bridge = bridge;
    bridge.bind_overrides(Arc::clone(world.control_bar_overrides()));
    let slot = world.control_bar_bridge();
    let mut guard = slot.write();
    *guard = Some(Arc::new(bridge));
    Ok(())
}

/// `world`'s own resolved ControlBar catalog, read from that world's slot.
pub fn control_bar_bridge_for_world(
    world: &crate::system::engine_stores::WorldServices,
) -> Option<Arc<ControlBarBridge>> {
    world.control_bar_bridge().read().clone()
}

/// C++ `TheControlBar` of the GameEngine that owns `object`: the ControlBar of
/// the world it was assembled in. An Object of no world has no ControlBar.
pub(crate) fn control_bar_bridge_for(
    object: &crate::object::Object,
) -> Option<Arc<ControlBarBridge>> {
    let world = object.owning_world_services()?;
    control_bar_bridge_in(&world)
}

/// `world`'s ControlBar (C++ `TheControlBar` of that GameEngine).
pub fn control_bar_bridge_in(
    world: &crate::system::engine_stores::WorldServices,
) -> Option<Arc<ControlBarBridge>> {
    world.control_bar_bridge().read().clone()
}

/// Authorize a producer/template pair from the parsed retail CommandSet
/// catalog used by GameClient's ControlBar.
///
/// The lookup boundary is intentionally narrow and exact:
/// `ThingTemplate::<producer>.CommandSet` -> resolved CommandSet -> typed
/// `QueueUnitCreate` button -> `Object = <producible>`.  Missing catalog data
/// is reported separately so Main can retain its compatibility fallback only
/// while startup data is unavailable.
pub fn parsed_unit_build_authorization(
    world: &crate::system::engine_stores::WorldServices,
    producer_template: &str,
    producible_template: &str,
) -> ParsedUnitBuildAuthorization {
    if producer_template.is_empty() || producible_template.is_empty() {
        return ParsedUnitBuildAuthorization::Rejected;
    }

    // Do not use `TheThingFactory::find_template` here: that convenience API
    // may initialize a fallback factory on a miss.  Production authorization
    // must only read the currently loaded, exact retail template identity.
    let command_set_name = {
        let Ok(factory_guard) = game_engine::common::thing::get_thing_factory() else {
            return ParsedUnitBuildAuthorization::Unavailable;
        };
        let Some(factory) = factory_guard.as_ref() else {
            return ParsedUnitBuildAuthorization::Unavailable;
        };
        if factory.first_template().is_none() {
            return ParsedUnitBuildAuthorization::Unavailable;
        }
        let Some(producer) = factory.find_effective_template(producer_template) else {
            // The shared source has no exact identity for this producer (for
            // example a test-only template), so it cannot supersede Main's
            // compatibility path.
            return ParsedUnitBuildAuthorization::Unavailable;
        };
        let name = producer.get_command_set_string().as_str();
        if name.is_empty() {
            return ParsedUnitBuildAuthorization::Rejected;
        }
        name.to_string()
    };

    // The ControlBar of the world authorizing the build.
    let Some(bridge) = world.control_bar_bridge().read().clone() else {
        return ParsedUnitBuildAuthorization::Unavailable;
    };
    if !bridge.has_resolved_command_set_catalog() {
        return ParsedUnitBuildAuthorization::Unavailable;
    }

    match bridge.exact_unit_build_authorization(&command_set_name, producible_template) {
        Some(true) => ParsedUnitBuildAuthorization::Authorized,
        // Once the producer supplied an exact CommandSet identity, a missing
        // set or target is an explicit denial, never a guessed factory match.
        Some(false) | None => ParsedUnitBuildAuthorization::Rejected,
    }
}

/// Insert a synthetic command button + command-set slot for tests / internal harnesses.
/// C++ scripts look these up via `TheControlBar->findCommandButton` / `findCommandSet`.
#[cfg(any(test, feature = "internal"))]
pub fn install_test_command_button(
    button: CommandButton,
    command_set_name: &str,
    slot: usize,
) -> Result<(), String> {
    if slot >= MAX_COMMANDS_PER_SET {
        return Err(format!(
            "Command slot {} out of range [0, {})",
            slot, MAX_COMMANDS_PER_SET
        ));
    }

    with_bridge_slot(|bridge_slot| {
        let mut guard = bridge_slot.write();
        let bridge = guard.get_or_insert_with(|| {
            Arc::new(ControlBarBridge {
                buttons_by_name: Arc::new(HashMap::new()),
                command_sets: HashMap::new(),
                overrides: None,
            })
        });
        let bridge = Arc::make_mut(bridge);
        Arc::make_mut(&mut bridge.buttons_by_name).insert(button.name.clone(), button.clone());
        let overrides = bridge.overrides.clone();
        let set = bridge
            .command_sets
            .entry(command_set_name.to_string())
            .or_insert_with(|| CommandSet::new(command_set_name.to_string()).with_overrides(overrides));
        if !set.set_command_button(slot, Some(button)) {
            return Err(format!("Failed to set command button at slot {}", slot));
        }
        bridge.attach_catalog_to_command_sets();
        Ok(())
    })
}

pub fn register_academy_template_context_provider() {
    set_academy_template_context_provider(|player| find_academy_template_context(player));
}

fn find_academy_template_context(player: PlayerHandle) -> Option<AcademyTemplateContext> {
    if !player.is_valid() || player.value() > i32::MAX as u32 {
        return None;
    }

    let player_index = player.value() as i32;
    let __player_list_arc = player_list();
        let player_arc = __player_list_arc.read()
        .ok()
        .and_then(|players| players.get_player(player_index).cloned())?;
    let object_ids = get_object_manager()
        .read()
        .ok()?
        .get_objects_owned_by_player(player.value());
    let object_manager = get_object_manager();
    let object_manager = object_manager.read().ok()?;

    for object_id in object_ids {
        let Some(object_arc) = object_manager.get_object(object_id) else {
            continue;
        };
        // C++ TheControlBar of the GameEngine that owns the object.
        let Some((command_set_name, Some(control_bar))) = object_arc
            .read()
            .ok()
            .and_then(|object| {
                object.base().read().ok().map(|base| {
                    (base.get_command_set_string().to_string(), control_bar_bridge_for(&base))
                })
            })
        else {
            continue;
        };
        if command_set_name.is_empty() {
            continue;
        }

        let Some(command_set) = control_bar.find_command_set_by_name(&command_set_name) else {
            continue;
        };
        let mut context = AcademyTemplateContext {
            dozer_command_set: CommandSetHandle::new(NameKeyGenerator::name_to_key(
                command_set.name.as_str(),
            )),
            ..AcademyTemplateContext::default()
        };

        for index in 0..MAX_COMMANDS_PER_SET {
            let Some(button) = command_set.get_command_button(index) else {
                continue;
            };
            let Some(template) = button.get_thing_template() else {
                continue;
            };

            if template.is_kind_of(KindOf::CommandCenter) {
                context.command_center_template = ThingTemplateHandle::new(template.get_id());
            } else if template.is_kind_of(KindOf::FSSupplyCenter) {
                context.supply_center_template = ThingTemplateHandle::new(template.get_id());
                context.supply_center_cost = player_arc
                    .read()
                    .ok()
                    .map(|player| template.calc_cost_to_build(Some(&*player)).max(0) as u32)
                    .unwrap_or_else(|| template.get_build_cost().max(0) as u32);
            }
        }

        if context.command_center_template.is_valid() || context.supply_center_template.is_valid() {
            return Some(context);
        }
    }

    None
}

/// C++ `doRemove/AddCommandBarButton`: write only the dispatching world's
/// `GameLogic::setControlBarOverride` table (shared with that ControlBar),
/// never the world published on the thread and never the authored CommandSet
/// slot array.
pub fn set_command_set_slot_override_in(
    bridge_slot: &game_engine::common::owned_lock::ProjectedRwLock<
        crate::system::engine_stores::PresentationBridgeStores,
        Option<Arc<ControlBarBridge>>,
    >,
    command_set_name: &str,
    slot: usize,
    button_name: Option<&str>,
) -> Result<(), String> {
    let guard = bridge_slot.read();
    let Some(bridge) = guard.as_ref() else {
        return Err("ControlBarBridge not initialized".to_string());
    };
    let canonical_button = bridge.validate_command_set_slot_override(slot, button_name)?;
    if let Some(overrides) = bridge.overrides.as_ref() {
        crate::write_or_recover(overrides)
            .set_button(command_set_name, slot as i32, canonical_button.as_deref());
    }
    Ok(())
}

/// Notify `world`'s ControlBar UI that its state needs a refresh.
pub fn mark_ui_dirty_in(
    hooks: &std::sync::Mutex<Option<Arc<dyn ControlBarUiHooks>>>,
) {
    let hooks = crate::lock_or_recover(hooks).clone();
    if let Some(hooks) = hooks {
        hooks.mark_ui_dirty();
    }
}

/// Hooks for notifying the live UI to refresh control bar state (moved to
/// generals_presentation::hooks under hq-z1ahpj.1; re-exported so
/// `gamelogic::control_bar::ControlBarUiHooks` keeps resolving).
pub use generals_presentation::hooks::ControlBarUiHooks;

/// Install `world`'s live ControlBar UI hooks (C++ the GameEngine's own
/// `TheControlBar`); no other world is touched.
pub fn register_control_bar_ui_hooks_in(
    world: &crate::system::engine_stores::WorldServices,
    hooks: Arc<dyn ControlBarUiHooks>,
) {
    let mut slot = crate::lock_or_recover(world.control_bar_ui_hooks());
    *slot = Some(hooks);
}

#[cfg(any(test, feature = "internal"))]
pub fn register_control_bar_ui_hooks(hooks: Arc<dyn ControlBarUiHooks>) -> bool {
    register_control_bar_ui_hooks_in(&crate::system::engine_stores::active_services(), hooks);
    true
}

/// C++ `TheControlBar->markUIDirty()` from code running for `object`: the
/// ControlBar of the world it was assembled in.
pub(crate) fn mark_ui_dirty_for(object: &crate::object::Object) {
    mark_ui_dirty_from(object.owning_world_services().as_ref());
}

/// `world`'s ControlBar; without an owning world there is nothing to mark.
pub(crate) fn mark_ui_dirty_from(
    world: Option<&Arc<crate::system::engine_stores::WorldServices>>,
) {
    if let Some(world) = world {
        mark_ui_dirty_in(world.control_bar_ui_hooks());
    }
}

/// C++ `TheControlBar->markUIDirty()` on `world`'s ControlBar.
pub fn mark_world_ui_dirty(world: &crate::system::engine_stores::WorldServices) {
    mark_ui_dirty_in(world.control_bar_ui_hooks());
}

impl ControlBarInterface for ControlBarBridge {
    fn find_command_set(&self, name: &str) -> Option<&dyn std::any::Any> {
        self.command_sets
            .get(name)
            .map(|set| set as &dyn std::any::Any)
    }
}
