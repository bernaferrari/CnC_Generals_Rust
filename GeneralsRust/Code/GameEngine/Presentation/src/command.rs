pub use generals_game_domain::command_options::CommandAvailability;
use generals_game_domain::primitives::ScienceType;

// ControlBar.h purchase slots in authored command-set order.
pub const MAX_PURCHASE_SCIENCE_RANK_1: usize = 4;
pub const MAX_PURCHASE_SCIENCE_RANK_3: usize = 15;
pub const MAX_PURCHASE_SCIENCE_RANK_8: usize = 4;

/// Frozen local-player promotion slot, including hidden placeholders.
#[derive(Debug, Clone, PartialEq)]
pub struct ScienceButtonState {
    pub command_name: String,
    pub science_type: ScienceType,
    pub is_hidden: bool,
    pub is_enabled: bool,
    pub is_purchased: bool,
}

/// Frozen readiness of one exact Object INI SpecialPower behavior module.
///
/// `percent_ready` follows C++ `SpecialPowerModule::getPercentReady`
/// (`1.0 - remaining/reload`), including the near-complete paused case.  It is
/// module-template keyed because multiple behaviors on one object may share a
/// command family but have independent timers and pause refcounts.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpecialPowerModulePresentationState {
    pub template_name: String,
    pub ready: bool,
    pub percent_ready: f32,
    /// C++ `SpecialAbilityUpdate::isPowerCurrentlyInUse(command)` for this
    /// specific power module (packing/packed within start range, respecting
    /// the zero-reload-time exception). Only this module's button restricts,
    /// never unrelated special powers on the same object.
    #[serde(default)]
    pub in_use: bool,
    /// C++ `SpecialAbilityUpdate.cpp:550-558`: true when this module is
    /// `SPECIAL_REMOTE_CHARGES` and the object has zero active remote charges,
    /// restricting only the non-context detonate button.
    #[serde(default)]
    pub detonate_without_charges: bool,
}

/// One slot of the command bar. A slot without a name is an authored hole or a
/// button that the selection hides.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UnitCommandButton {
    pub command_name: String,
    pub enabled: bool,
    pub availability: CommandAvailability,
    /// Recharge clock, while the command is not ready.
    pub clock_percent: Option<u8>,
    /// Passenger that an exit button lets out.
    pub exit_object_id: Option<u32>,
    /// Passenger portrait. Other buttons show their authored image.
    pub button_image: String,
    pub overlay_image: Option<String>,
    /// Promotion button whose image and texts replace the authored ones, for a
    /// power the player has raised to a higher level.
    pub promotion_command: Option<String>,
}

/// What the command bar shows for the selection (C++ `ControlBarContext`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommandContext {
    #[default]
    None,
    Command,
    MultiSelect,
    UnderConstruction,
    StructureInventory,
    Beacon,
    OclTimer { seconds: u32 },
}

/// The evaluated command buttons of the local selection.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandBar {
    pub context: CommandContext,
    /// Selected objects that carry out a pressed button.
    pub casters: Vec<u32>,
    pub slots: Vec<UnitCommandButton>,
}

/// The player's special powers, usable without selecting their building.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShortcutBar {
    pub button_count: usize,
    pub player_active: bool,
    pub has_any_power: bool,
    pub entries: Vec<ShortcutEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShortcutEntry {
    pub command_name: String,
    pub availability: CommandAvailability,
    pub ready_count: i32,
    /// See [`UnitCommandButton::promotion_command`].
    pub promotion_command: Option<String>,
    pub selects_objects: bool,
    pub source_object_id: Option<u32>,
    pub clock_percent: Option<u8>,
}

/// Target shape of an authored command. ControlBarCommandProcessing.cpp:192
/// enters targeting before dispatching a command with a target option.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandAim {
    None,
    Ground,
    Object,
    Either,
}

impl CommandAim {
    pub fn from_options(bits: u32) -> Self {
        use generals_game_domain::command_options::SpecialPowerCommandOption as Options;
        let options = Options::from_bits_retain(bits);
        let object = Options::OBJECT_RELATIONSHIPS | Options::NEED_TARGET_PRISONER;
        match (
            options.intersects(object),
            options.contains(Options::NEED_TARGET_POS),
        ) {
            (true, true) => Self::Either,
            (true, false) => Self::Object,
            (false, true) => Self::Ground,
            _ => Self::None,
        }
    }

    /// Position and object are alternatives even for commands offering both.
    /// The match still checks the location or target and caster at dispatch.
    pub fn accepts(self, location: bool, object: bool) -> bool {
        match self {
            Self::None => !location && !object,
            Self::Ground => location && !object,
            Self::Object => object && !location,
            Self::Either => location != object,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    Order,
    Weapon,
    Power,
    Superweapon,
    Train,
    Build,
    Upgrade,
    Cancel { queue_index: u32 },
}

/// Display reason after applying the caster, player and module observations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandStatus {
    Ready,
    Active,
    Restricted,
    Charging,
    InsufficientFunds,
    Unavailable,
    InUse,
    NoCharges,
    Researched,
    Queued,
    Cancel,
}

impl CommandStatus {
    pub fn label(self) -> &'static str {
        use CommandStatus::*;
        match self {
            Ready => "",
            Active => "Active",
            Restricted => "Restricted",
            Charging => "Charging",
            InsufficientFunds => "Insufficient funds",
            Unavailable => "Unavailable",
            InUse => "In use",
            NoCharges => "No charges",
            Researched => "Researched",
            Queued => "Queued",
            Cancel => "Cancel",
        }
    }
}

/// A client can retain this offer without a match, command catalog or module.
/// The command name identifies the authored button, even for shared powers.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandOffer {
    pub name: String,
    pub label: String,
    pub kind: CommandKind,
    pub target: CommandAim,
    pub enabled: bool,
    pub status: CommandStatus,
    pub progress: Option<f32>,
    pub cost: Option<u32>,
}

impl CommandOffer {
    pub fn from_button(
        button: UnitCommandButton,
        label: String,
        target: CommandAim,
    ) -> Option<Self> {
        use CommandAvailability::*;
        let status = match button.availability {
            Hidden => return None,
            Restricted => CommandStatus::Restricted,
            NotReady => CommandStatus::Charging,
            CantAfford => CommandStatus::InsufficientFunds,
            Active => CommandStatus::Active,
            Available if !button.enabled => CommandStatus::Unavailable,
            Available => CommandStatus::Ready,
        };
        Some(Self {
            name: button.command_name,
            label,
            kind: CommandKind::Order,
            target,
            enabled: button.enabled,
            status,
            progress: None,
            cost: None,
        })
    }

    /// SpecialAbilityUpdate.cpp:546–557 only requires planted charges for
    /// detonation. Both buttons read the same module timer.
    pub fn apply_power_state(
        &mut self,
        state: Option<&SpecialPowerModulePresentationState>,
        contextual: bool,
        ready: bool,
    ) {
        if let Some(state) = state {
            self.progress = Some(state.percent_ready.clamp(0., 1.));
            let empty = state.detonate_without_charges && !contextual;
            if !state.ready || state.in_use || empty {
                self.enabled = false;
                self.status = if state.in_use {
                    CommandStatus::InUse
                } else if empty {
                    CommandStatus::NoCharges
                } else {
                    CommandStatus::Charging
                };
            }
        }
        // A full module timer alone cannot authorize a shared timer or science.
        if self.enabled && !ready {
            self.enabled = false;
            self.status = CommandStatus::Restricted;
        }
    }

    pub fn aim(&self) -> CommandAim {
        self.target
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CasterCommands {
    pub id: crate::ObjectId,
    pub offers: Vec<CommandOffer>,
}

/// The panel state and purchase eligibility differ for zero-cost sciences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromotionOffer {
    pub command_name: String,
    pub science: String,
    pub purchased: bool,
    pub enabled: bool,
}

/// Ordered rows of commands for a local viewer. A selected launcher appears
/// only in the selection row, never again among its global shortcuts.
#[derive(Debug, Clone, Copy, Default)]
pub struct CommandPanel<'a> {
    pub selection: Option<&'a CasterCommands>,
    pub promotions: &'a [PromotionOffer],
    pub shortcuts: &'a [CasterCommands],
}

impl<'a> CommandPanel<'a> {
    pub fn command(&self, id: crate::ObjectId, name: &str) -> Option<&'a CommandOffer> {
        self.selection
            .into_iter()
            .chain(self.shortcuts)
            .filter(|row| row.id == id)
            .flat_map(|row| &row.offers)
            .find(|offer| offer.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_game_domain::command_options::SpecialPowerCommandOption as Options;

    #[test]
    fn a_shared_module_can_offer_planting_while_blocking_detonation() {
        let module = SpecialPowerModulePresentationState {
            template_name: "charges".into(),
            ready: true,
            percent_ready: 1.,
            in_use: false,
            detonate_without_charges: true,
        };
        for (contextual, ready, expected) in [
            (true, true, CommandStatus::Ready),
            (true, false, CommandStatus::Restricted),
            (false, true, CommandStatus::NoCharges),
        ] {
            let button = UnitCommandButton {
                enabled: true,
                ..Default::default()
            };
            let mut offer =
                CommandOffer::from_button(button, "charges".into(), CommandAim::Object).unwrap();
            offer.apply_power_state(Some(&module), contextual, ready);
            assert_eq!(offer.enabled, expected == CommandStatus::Ready);
            assert_eq!(offer.status, expected);
            assert_eq!(offer.progress, Some(1.));
        }
    }

    #[test]
    fn authored_target_options_and_admitted_input_shapes_agree() {
        let pos = Options::NEED_TARGET_POS;
        for object in [
            Options::NEED_TARGET_ALLY_OBJECT,
            Options::NEED_TARGET_NEUTRAL_OBJECT,
            Options::NEED_TARGET_ENEMY_OBJECT,
            Options::NEED_TARGET_PRISONER,
        ] {
            for (bits, expected, accepted) in [
                (
                    Options::CONTEXTMODE_COMMAND,
                    CommandAim::None,
                    [true, false, false],
                ),
                (pos, CommandAim::Ground, [false, true, false]),
                (object, CommandAim::Object, [false, false, true]),
                (pos | object, CommandAim::Either, [false, true, true]),
            ] {
                let aim = CommandAim::from_options(bits.bits());
                assert_eq!(aim, expected);
                assert_eq!(
                    [
                        aim.accepts(false, false),
                        aim.accepts(true, false),
                        aim.accepts(false, true)
                    ],
                    accepted
                );
                assert!(!aim.accepts(true, true));
            }
        }
    }
}
