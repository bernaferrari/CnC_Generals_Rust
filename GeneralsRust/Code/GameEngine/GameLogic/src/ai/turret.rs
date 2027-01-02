//! Stubbed TurretAI module (signatures preserved for callers).


mod states;


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TurretStateType {
    Idle,
    IdleScan,
    Aim,
    Fire,
    Recenter,
    Hold,
}

impl From<TurretStateType> for u32 {
    fn from(state: TurretStateType) -> Self {
        state as u32
    }
}

