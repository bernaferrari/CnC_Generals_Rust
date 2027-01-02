//! Delivers each message of a match once (`InGameUI::message`).
//!
//! The same frame is drawn many times, a query can show messages before they
//! are published, and a worker can join the messages of several ticks. Every
//! live frame therefore says where its messages end in the match's stream.

use super::{PresentationEvent, PresentationFrame};
use generals_presentation::events::TextArg;

/// Plain text, or a label of the game's text catalog with its arguments.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FeedMessage<'a> {
    pub(crate) text: &'a str,
    pub(crate) args: &'a [TextArg],
}

/// Labels look like `GUI:TooManyBeacons`. Written text can have a colon too,
/// but never without a space.
pub(crate) fn is_label(text: &str) -> bool {
    text.contains(':') && !text.contains(char::is_whitespace)
}

/// Fills in the `%s` of a catalog text, in order (`UnicodeString::format`).
pub(crate) fn format_args(template: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut args = args.iter();
    let mut rest = template;
    while let Some(index) = rest.find('%') {
        out.push_str(&rest[..index]);
        rest = &rest[index..];
        let spec = ["%ls", "%s", "%d", "%i"].into_iter().find(|spec| rest.starts_with(spec));
        let (shown, length) = match spec.and_then(|spec| Some((args.next()?.as_str(), spec.len()))) {
            Some(filled) => filled,
            None => ("%", 1),
        };
        out.push_str(shown);
        rest = &rest[length..];
    }
    out + rest
}

/// What one client has shown of a match so far.
#[derive(Debug, Default)]
pub(crate) struct MessageFeed {
    world_epoch: u64,
    next_script: u64,
    next_alert: u64,
    /// Archived frames have no position in the stream.
    last_archived: Option<u32>,
}

impl MessageFeed {
    /// The messages of this frame that have not been shown yet. Another world
    /// starts its stream from the beginning.
    pub(crate) fn unread<'a>(
        &mut self,
        world_epoch: u64,
        frame: &'a PresentationFrame,
    ) -> Vec<FeedMessage<'a>> {
        if self.world_epoch != world_epoch {
            *self = Self { world_epoch, ..Self::default() };
        }
        let messages = &frame.messages;
        let alerts: Vec<_> = frame.events.iter().filter_map(|event| match event {
            PresentationEvent::RadarMessage { text, args, .. } => Some(FeedMessage { text, args }),
            _ => None,
        }).collect();
        let scripts = &messages.new_script_messages;
        let archived = messages.radar_message_end.is_none() || messages.script_message_end.is_none();
        let first_visit = archived && self.last_archived.replace(frame.frame.0) != Some(frame.frame.0);
        let unread = |next: &mut u64, end: Option<u64>, count: usize| match end {
            Some(end) => {
                let unread = end.saturating_sub(*next);
                *next = end.max(*next);
                usize::try_from(unread).map_or(count, |unread| unread.min(count))
            }
            None if first_visit => count,
            None => 0,
        };
        let new_alerts =
            unread(&mut self.next_alert, messages.radar_message_end.map(|end| end.get()), alerts.len());
        let new_scripts = unread(&mut self.next_script, messages.script_message_end, scripts.len());
        // Alerts without a label are notes of the simulation, not game texts.
        alerts[alerts.len() - new_alerts..]
            .iter()
            .copied()
            .filter(|alert| is_label(alert.text))
            .chain(scripts[scripts.len() - new_scripts..].iter().map(|text| FeedMessage { text, args: &[] }))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::GameLogic;

    const ALERT: &str = "RADAR:UnitUnderAttack";

    fn publish(world: &mut GameLogic) -> PresentationFrame {
        PresentationFrame::try_publish(world, 0, None, false).unwrap()
    }

    fn query(world: &mut GameLogic) -> PresentationFrame {
        PresentationFrame::try_build_from_logic(world, 0).unwrap()
    }

    fn archived(frame: &PresentationFrame) -> PresentationFrame {
        generals_save::codec::decode_exact(&generals_save::codec::encode(frame).unwrap()).unwrap()
    }

    /// Script texts and alerts follow the same rules.
    fn each_kind(check: impl Fn(&dyn Fn(&mut GameLogic))) {
        check(&|world| world.push_script_ui_message("Hold"));
        check(&|world| world.queue_radar_message(ALERT));
    }

    #[test]
    fn repeated_queries_and_publications_show_each_message_once() {
        each_kind(|send| {
            let mut world = GameLogic::new();
            let mut feed = MessageFeed::default();
            let empty = publish(&mut world);
            assert!(feed.unread(1, &empty).is_empty());

            send(&mut world);
            let query = query(&mut world);
            assert_eq!(feed.unread(1, &query).len(), 1);
            // An identical text is a message of its own (ScriptActions.cpp:2523).
            send(&mut world);
            let first = publish(&mut world);
            assert_eq!(feed.unread(1, &first).len(), 1);
            send(&mut world);
            let second = publish(&mut world);
            assert_eq!(second.frame, empty.frame);
            assert_eq!(feed.unread(1, &second).len(), 1);
            for frame in [&second, &first, &query] {
                assert!(feed.unread(1, frame).is_empty());
            }
            // A client that joins late sees only the batch in front of it.
            assert_eq!(MessageFeed::default().unread(1, &second).len(), 1);
        });
    }

    #[test]
    fn another_world_starts_over_and_an_archive_is_read_once() {
        each_kind(|send| {
            let mut world = GameLogic::new();
            send(&mut world);
            send(&mut world);
            let frame = publish(&mut world);
            let mut feed = MessageFeed::default();
            assert_eq!(feed.unread(1, &frame).len(), 2);
            assert_eq!(feed.unread(2, &frame).len(), 2);
            let archived = archived(&frame);
            assert_eq!(feed.unread(3, &archived).len(), 2);
            assert!(feed.unread(3, &archived).is_empty());
        });
    }

    #[test]
    fn only_game_texts_are_shown() {
        let mut world = GameLogic::new();
        world.queue_radar_message("Vehicle hijacked");
        world.queue_radar_message(ALERT);
        world.push_script_ui_message("Objective: hold the bridge");
        let frame = publish(&mut world);
        let shown: Vec<_> =
            MessageFeed::default().unread(1, &frame).iter().map(|message| message.text).collect();
        assert_eq!(shown, [ALERT, "Objective: hold the bridge"]);
        assert!(!is_label(shown[1]));
    }

    #[test]
    fn arguments_fill_the_text_in_order() {
        let args = ["A".to_owned(), "B".to_owned()];
        assert_eq!(format_args("%ls: %s at 100% %d", &args), "A: B at 100% %d");
    }
}
