use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostProneUpdateRegistry {
    pub installed: u32,
    pub go_prone: u32,
    pub recoveries: u32,
    pub total_prone_frames_added: u32,
}

impl HostProneUpdateRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn record_install(&mut self) {
        self.installed = self.installed.saturating_add(1);
    }
    pub fn record_go_prone(&mut self, frames_added: u32) {
        self.go_prone = self.go_prone.saturating_add(1);
        self.total_prone_frames_added = self.total_prone_frames_added.saturating_add(frames_added);
    }
    pub fn record_recovery(&mut self) {
        self.recoveries = self.recoveries.saturating_add(1);
    }
}
