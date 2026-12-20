use super::*;
use std::any::Any;
use std::path::PathBuf;
use std::time::Duration;

use crate::common::owned_lock::{ProjectedReadGuard, ProjectedWriteGuard};
use crate::common::system::subsystem_interface::{
    SubsystemDescriptor, SubsystemError, SubsystemInterface, SubsystemResult, SubsystemState,
};

/// Get the global science store
/// Initialize the global science store
/// Get a mutable guard to the global science store.

fn rts_science_cell() -> crate::common::owned_lock::ProjectedRwLock<
    crate::common::ini_stores::GameplayIniDefs,
    ScienceStore,
> {
    crate::common::common_services::common_services().ini.rts_science_handle()
}

pub fn get_science_store()
-> Option<ProjectedReadGuard<crate::common::ini_stores::GameplayIniDefs, ScienceStore>> {
    let cell = rts_science_cell();
    Some(cell.read_arc())
}

pub fn init_science_store() {
    let cell = rts_science_cell();
    *cell.write() = ScienceStore::new();
}

pub fn get_science_store_mut()
-> Option<ProjectedWriteGuard<crate::common::ini_stores::GameplayIniDefs, ScienceStore>> {
    let cell = rts_science_cell();
    Some(cell.write_arc())
}

/// Subsystem responsible for loading and maintaining the global science store.
pub struct ScienceSubsystem {
    state: SubsystemState,
    base_paths: Vec<PathBuf>,
    override_paths: Vec<PathBuf>,
}

impl ScienceSubsystem {
    /// Create a subsystem with the default Generals science INI paths.
    pub fn new() -> Self {
        Self::with_paths(
            vec![PathBuf::from("Data/INI/Default/Science.ini")],
            vec![PathBuf::from("Data/INI/Science.ini")],
        )
    }

    /// Create a subsystem with explicit base and override paths.
    pub fn with_paths(base_paths: Vec<PathBuf>, override_paths: Vec<PathBuf>) -> Self {
        Self {
            state: SubsystemState::Uninitialized,
            base_paths,
            override_paths,
        }
    }

    /// Convenience helper for registering with a subsystem manager.
    pub fn descriptor() -> SubsystemDescriptor {
        SubsystemDescriptor::new(Box::new(Self::new()))
    }
}

impl Default for ScienceSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for ScienceSubsystem {
    fn name(&self) -> &str {
        "ScienceStore"
    }

    fn init(&mut self) -> SubsystemResult<()> {
        self.state = SubsystemState::Initializing;
        init_science_store();

        let mut store = get_science_store_mut().ok_or_else(|| {
            SubsystemError::OperationFailed(
                "ScienceStore global instance was not initialised".to_string(),
            )
        })?;

        store.load_from_paths(&self.base_paths, &self.override_paths)?;
        self.state = SubsystemState::Running;
        Ok(())
    }

    fn update(&mut self, _delta_time: Duration) -> SubsystemResult<()> {
        Ok(())
    }

    fn shutdown(&mut self) -> SubsystemResult<()> {
        if let Some(mut store) = get_science_store_mut() {
            store.reset();
        }
        self.state = SubsystemState::Shutdown;
        Ok(())
    }

    fn state(&self) -> SubsystemState {
        self.state
    }

    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }

    fn as_any_mut(&mut self) -> &mut (dyn Any + Send + Sync) {
        self
    }
}
