#![allow(non_snake_case)]
// FILE: mod.rs (System module)
// Author: Ported from C++
// Desc: System subsystem module exports

pub mod SaveGame;
pub mod xfer;
pub mod xfer_load;
pub mod xfer_save;

pub use xfer::{
    Coord2D,
    // Geometric types
    Coord3D,
    DrawableID,
    ICoord2D,
    ICoord3D,
    IRegion2D,
    IRegion3D,
    ObjectID,
    RGBAColorInt,
    RGBAColorReal,
    RGBColor,
    RealRange,
    Region2D,
    Region3D,
    Snapshot,
    Xfer,
    XferBlockSize,
    XferFilePos,
    XferMode,
    XferStatus,
    XferVersion,
    bit_clear,
    // Helper functions
    bit_set,
    bit_test,
    xfer_options,
};

pub use xfer_load::XferLoad;
pub use xfer_save::XferSave;

pub use SaveGame::{
    CHALLENGE_MAX_SLOTS, CampaignManagerXferState, ChallengeGameInfoXfer,
    ChallengeSlotXfer, GameState, SaveCode, SaveDate, SaveFileType, SaveGameInfo,
    SaveLoadLayoutType, get_game_state, init_game_state,
};
