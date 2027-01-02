use std::collections::HashMap;
use std::sync::RwLock;

use crate::command_button::{CommandButton, CommandSet, MAX_COMMANDS_PER_SET};
use crate::upgrade::center::UpgradeCenter;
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
pub(crate) type ControlBarOverrides = Arc<RwLock<generals_sim::command::ControlBarOverrides>>;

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
    pub(crate) fn build_from_common(
        common: &game_engine::common::common_services::CommonServices,
    ) -> Result<Self, String> {
        Self::build_from_common_using(common, CommandButton::from_common)
    }

    pub(crate) fn build_from_common_with_upgrade_definitions(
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
                    if let Some(button_name) = set.get_button_at_position(index)
                        && let Some(button) = buttons_by_name.get(button_name) {
                            command_set.set_command_button(index, Some(button.clone()));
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

/// Notify `world`'s ControlBar UI that its state needs a refresh.
pub(crate) fn mark_ui_dirty_in(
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
pub(crate) use generals_presentation::hooks::ControlBarUiHooks;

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

