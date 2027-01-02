/// Residual: last ScoreScreen action requested by residual peels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ResidualScoreScreenAction {
    None = 0,
    Ok = 1,
    Continue = 2,
    SaveReplay = 3,
    Buddy = 4,
    Emote = 5,
}
