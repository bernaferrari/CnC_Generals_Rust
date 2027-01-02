//! Command-button options shared by scripts, targeting, and controls.

use bitflags::bitflags;

/// C++ `CommandAvailability` (ControlBar.h): how a command button is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommandAvailability {
    Hidden,
    Restricted,
    NotReady,
    CantAfford,
    /// Available, and drawn pressed because its effect is switched on.
    Active,
    #[default]
    Available,
}

impl CommandAvailability {
    /// Whether pressing the button does anything.
    pub fn can_act(self) -> bool {
        matches!(self, Self::Active | Self::Available)
    }
}

bitflags! {
    /// Retail command-button flags from C++ ControlBar.h.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct SpecialPowerCommandOption: u32 {
        const NONE = 0x00000000;
        const NEED_TARGET_ENEMY_OBJECT = 0x00000001;
        const NEED_TARGET_NEUTRAL_OBJECT = 0x00000002;
        const NEED_TARGET_ALLY_OBJECT = 0x00000004;
        const NEED_TARGET_PRISONER = 0x00000008;
        const ALLOW_SHRUBBERY_TARGET = 0x00000010;
        const NEED_TARGET_POS = 0x00000020;
        const NEED_UPGRADE = 0x00000040;
        const NEED_SPECIAL_POWER_SCIENCE = 0x00000080;
        const OK_FOR_MULTI_SELECT = 0x00000100;
        const CONTEXTMODE_COMMAND = 0x00000200;
        const CHECK_LIKE = 0x00000400;
        const ALLOW_MINE_TARGET = 0x00000800;
        const ATTACK_OBJECTS_POSITION = 0x00001000;
        const OPTION_ONE = 0x00002000;
        const OPTION_TWO = 0x00004000;
        const OPTION_THREE = 0x00008000;
        const NOT_QUEUEABLE = 0x00010000;
        const SINGLE_USE_COMMAND = 0x00020000;
        const COMMAND_FIRED_BY_SCRIPT = 0x00040000;
        const SCRIPT_ONLY = 0x00080000;
        const IGNORES_UNDERPOWERED = 0x00100000;
        const USES_MINE_CLEARING_WEAPONSET = 0x00200000;
        const CAN_USE_WAYPOINTS = 0x00400000;
        const MUST_BE_STOPPED = 0x00800000;
    }
}

impl SpecialPowerCommandOption {
    /// ControlBar.h:129–132. A prisoner requires an object selection but
    /// carries no enemy, ally or neutral relationship restriction by itself.
    pub const OBJECT_RELATIONSHIPS: Self = Self::NEED_TARGET_ENEMY_OBJECT
        .union(Self::NEED_TARGET_NEUTRAL_OBJECT)
        .union(Self::NEED_TARGET_ALLY_OBJECT);

    /// Whether the command waits for a click on the map (ControlBar.h
    /// `COMMAND_OPTION_NEED_TARGET`, and context-sensitive commands).
    pub const fn needs_target(self) -> bool {
        self.intersects(
            Self::OBJECT_RELATIONSHIPS
                .union(Self::NEED_TARGET_PRISONER)
                .union(Self::NEED_TARGET_POS)
                .union(Self::CONTEXTMODE_COMMAND),
        )
    }
}

#[test]
fn object_relationships_are_only_the_three_retail_allegiance_bits() {
    use SpecialPowerCommandOption as Options;
    assert_eq!(Options::OBJECT_RELATIONSHIPS.bits(), 0x07);
    assert!(
        !Options::OBJECT_RELATIONSHIPS
            .intersects(Options::NEED_TARGET_PRISONER | Options::NEED_TARGET_POS)
    );
}
