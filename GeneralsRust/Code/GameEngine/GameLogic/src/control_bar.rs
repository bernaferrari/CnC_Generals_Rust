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
