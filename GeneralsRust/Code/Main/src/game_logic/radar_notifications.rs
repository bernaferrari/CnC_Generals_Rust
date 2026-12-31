use glam::Vec3;

#[derive(Debug, Clone)]
pub struct RadarEntry {
    /// GameText label or final text (see `PresentationEvent::RadarMessage`).
    pub text: String,
    /// Format arguments for a label's `%s`/`%d`.
    pub args: Vec<generals_presentation::events::TextArg>,
    pub position: Vec3,
    pub timestamp: f32,
    /// Optional tag for audio throttling (e.g., Attack/Ally/Generic)
    pub kind: RadarKind,
}

/// Numeric values are part of the frozen radar event format.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum RadarKind {
    #[default]
    Generic = 0,
    Attack = 1,
    Ally = 2,
}

impl RadarKind {
    pub(crate) fn from_event(code: u8) -> Self {
        match code {
            1 => Self::Attack,
            2 => Self::Ally,
            _ => Self::Generic,
        }
    }
}

/// Pending UI notifications and their sequence in one match.
#[derive(Default)]
pub struct RadarNotifications {
    queue: Vec<RadarEntry>,
    end: u64,
}

impl RadarNotifications {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, entry: RadarEntry) {
        self.queue.push(entry);
        self.end += 1;
    }

    pub(crate) fn end(&self) -> u64 {
        self.end
    }

    pub fn drain(&mut self) -> Vec<RadarEntry> {
        std::mem::take(&mut self.queue)
    }

    pub fn clear(&mut self) {
        self.queue.clear();
        self.end = 0;
    }

    /// Non-destructive copy for queries before publication.
    pub fn snapshot(&self) -> Vec<RadarEntry> {
        self.queue.clone()
    }
}
