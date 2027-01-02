#![allow(hidden_glob_reexports)]

//! Legacy AI states and adapters for the parent state machine.



/// AI state types (exact C++ ordering preserved).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum AIStateType {
    Idle,
    MoveTo,
    FollowWaypointPathAsTeam,
    FollowWaypointPathAsIndividuals,
    FollowWaypointPathAsTeamExact,
    FollowWaypointPathAsIndividualsExact,
    FollowPath,
    FollowExitProductionPath,
    Wait,
    AttackPosition,
    AttackObject,
    ForceAttackObject,
    AttackAndFollowObject,
    Dead,
    Dock,
    Enter,
    Guard,
    Hunt,
    Wander,
    Panic,
    AttackSquad,
    GuardTunnelNetwork,
    GetRepaired,
    MoveOutOfTheWay,
    MoveAndTighten,
    MoveAndEvacuate,
    MoveAndEvacuateAndExit,
    MoveAndDelete,
    AttackArea,
    HackInternet,
    AttackMoveTo,
    AttackFollowWaypointPathAsIndividuals,
    AttackFollowWaypointPathAsTeam,
    FaceObject,
    FacePosition,
    RappelInto,
    CombatDrop,
    Exit,
    PickUpCrate,
    MoveAwayFromRepulsors,
    WanderInPlace,
    Busy,
    ExitInstantly,
    GuardRetaliate,
}

impl From<AIStateType> for u32 {
    fn from(state: AIStateType) -> Self {
        state as u32
    }
}

macro_rules! impl_noop_state {
    ($ty:ty, $($field:ident).+) => {
    };
}

impl_noop_state!(AIMoveToState, base);


impl_noop_state!(AIPickUpCrateState, base.base);

impl_noop_state!(AIEnterState, base.base);

impl_noop_state!(AIIdleState, base);

pub mod helpers {}


pub mod follow_path {
    

    impl_noop_state!(AIFollowPathState, base.base);
}

