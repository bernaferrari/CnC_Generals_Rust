//! Match-owned host script query snapshots and trigger edge state.
//!
//! C++ `ScriptConditions` evaluation lives in `scripting/evaluator`; this
//! module only keeps the host snapshot/trigger data those evaluators read.

mod helpers;

pub use helpers::HostScriptQuery;
pub(crate) use helpers::HostScriptQueryObject;
pub use helpers::HostScriptQuerySnapshot;
pub use helpers::HostTechBuildingCensus;
pub use helpers::host_object_did_enter;
pub use helpers::host_object_did_exit;
