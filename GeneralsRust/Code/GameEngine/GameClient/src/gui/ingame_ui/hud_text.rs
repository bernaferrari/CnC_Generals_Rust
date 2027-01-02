//! Color and fade rules for message lines and floating text.

/// One line of the message list.
#[derive(Debug, Clone)]
pub struct MessageText {
    pub text: String,
    /// ARGB with the current alpha.
    pub color: u32,
    /// ARGB as added. The fade starts from it.
    pub original_color: u32,
    pub creation_frame: u32,
}

/// Cash and similar text that rises from a place in the world.
#[derive(Debug, Clone, PartialEq)]
pub struct FloatingText {
    pub text: String,
    pub position: [f32; 3],
    pub color: (u8, u8, u8, u8),
    pub spawn_frame: u32,
    pub timeout_frames: u32,
}

impl FloatingText {
    /// C++ `InGameUI.ini` `FloatingTextMoveUpSpeed` and `FloatingTextVanishRate`.
    const RISE_PER_FRAME: f32 = 1.0;
    const VANISH_RATE: f32 = 0.1;

    /// C++ `updateFloatingText` (InGameUI.cpp:5053-5068): each frame past the
    /// timeout takes more alpha than the one before.
    pub fn alpha_at(&self, frame: u32) -> u8 {
        let timeout = self.spawn_frame.saturating_add(self.timeout_frames.max(1));
        fade(self.color.3, frame.saturating_sub(timeout), |past| past as f32 * Self::VANISH_RATE)
    }

    /// Screen pixels the text has risen.
    pub fn rise_at(&self, frame: u32) -> f32 {
        frame.saturating_sub(self.spawn_frame) as f32 * Self::RISE_PER_FRAME
    }
}

fn fade(alpha: u8, frames: u32, amount: impl Fn(u32) -> f32) -> u8 {
    let mut alpha = i32::from(alpha);
    for past in 1..=frames {
        alpha -= amount(past) as i32;
        if alpha <= 0 {
            return 0;
        }
    }
    alpha as u8
}

/// C++ `InGameUI.cpp:1633`. The division order is the original's: 5000 gives 0.
pub(super) fn message_timeout_frames(delay_ms: i32) -> u32 {
    (delay_ms / 30 / 1000).max(0) as u32
}

/// C++ `InGameUI::update` (InGameUI.cpp:1639-1656).
pub(super) fn message_alpha_at_age(alpha: u8, age: u32, timeout: u32) -> u8 {
    fade(alpha, age.saturating_sub(timeout), |past| (timeout + past) as f32 * 0.01)
}

/// C++ `addMessageText` (InGameUI.cpp:2100-2103) alternates two colors. It
/// compares the newest line's current color, so a fading line counts as the first.
pub(super) fn next_message_color(newest: Option<u32>, first: u32, second: u32) -> u32 {
    match newest {
        Some(newest) if newest != second => second,
        _ => first,
    }
}

/// How often `line` already says `text`, or none when it says something else.
pub(super) fn times_said(line: &str, text: &str) -> Option<u32> {
    let rest = line.strip_prefix(text)?;
    if rest.is_empty() { Some(1) } else { rest.strip_prefix(" x")?.parse().ok() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_alternate_two_colors() {
        let (first, second) = (0xFFFF_FFFF, 0xFFB4_B4B4);
        assert_eq!(next_message_color(None, first, second), first);
        assert_eq!(next_message_color(Some(first), first, second), second);
        assert_eq!(next_message_color(Some(second), first, second), first);
    }

    #[test]
    fn messages_fade_from_the_next_frame_on_like_cpp() {
        let timeout = message_timeout_frames(5000);
        assert_eq!(timeout, 0);
        let alpha = |age| message_alpha_at_age(255, age, timeout);
        assert_eq!([alpha(0), alpha(99), alpha(100), alpha(400)], [255, 255, 254, 0]);
    }

    #[test]
    fn floating_text_rises_and_vanishes_after_its_timeout() {
        let text = FloatingText {
            text: "+$75".into(),
            position: [0.0; 3],
            color: (0, 255, 0, 255),
            spawn_frame: 10,
            timeout_frames: 30,
        };
        assert_eq!((text.alpha_at(40), text.alpha_at(540)), (255, 0));
        assert!(text.alpha_at(60) < 255);
        assert_eq!(text.rise_at(15), 5.0);
    }
}
