//! The script popup.

#[derive(Debug, Clone)]
pub struct PopupMessageData {
    pub message: String,
    pub pause: bool,
    pub pause_music: bool,
    /// Identity the host uses to reject a stale acknowledgement.
    pub generation: usize,
}
