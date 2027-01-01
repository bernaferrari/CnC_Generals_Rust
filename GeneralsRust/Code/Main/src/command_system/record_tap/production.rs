//! PRD1 is a file-only record. A producer ID is explicit because the
//! production browser can act on a different building from the selection.
use super::*;

const PROMOTE: i32 = 1;
const CANCEL: i32 = 2;
const PAUSE: i32 = 3;

pub(super) fn encode(
    command: &GameCommand,
    template_id: impl Fn(&str) -> u32,
) -> Option<GameMessage> {
    let [producer] = command.selected_units.as_slice() else {
        return None;
    };
    let mut message = GameMessage::with_player(
        GameMessageType::ReplayProductionV1,
        command.player_id as i32,
    );
    message.append_object_id_argument(object_id_to_message(*producer));
    match &command.command_type {
        CommandType::PromoteQueuedUnit {
            index,
            depth,
            earlier,
            later,
        } => {
            message.append_integer_argument(PROMOTE);
            message.append_integer_argument(i32::try_from(*index).ok()?);
            message.append_integer_argument(i32::try_from(*depth).ok()?);
            message.append_integer_argument(template_id(earlier) as i32);
            message.append_integer_argument(template_id(later) as i32);
        }
        CommandType::CancelProductionAtIndex { queue_index } => {
            message.append_integer_argument(CANCEL);
            message.append_integer_argument(i32::try_from(*queue_index).ok()?);
        }
        CommandType::SetProductionPaused { paused } => {
            message.append_integer_argument(PAUSE);
            message.append_boolean_argument(*paused);
        }
        _ => return None,
    }
    Some(message)
}

pub(super) fn decode(
    message: &GameMessage,
    template_name: impl Fn(u32) -> Option<String>,
) -> Option<GameCommand> {
    use GameMessageArgumentType as Arg;
    let Arg::ObjectID(id) = *message.get_argument(0)? else {
        return None;
    };
    let int = |i| match message.get_argument(i)? {
        Arg::Integer(value) => Some(*value),
        _ => None,
    };
    let command_type = match (int(1)?, message.get_argument_count()) {
        (PROMOTE, 6) => {
            let index = u32::try_from(int(2)?).ok()?;
            let depth = u32::try_from(int(3)?).ok()?;
            let earlier = template_name(int(4)? as u32)?;
            let later = template_name(int(5)? as u32)?;
            if index < 2
                || index >= depth
                || earlier.is_empty()
                || later.is_empty()
                || earlier == later
            {
                return None;
            }
            CommandType::PromoteQueuedUnit {
                index,
                depth,
                earlier,
                later,
            }
        }
        (CANCEL, 3) => CommandType::CancelProductionAtIndex {
            queue_index: u32::try_from(int(2)?).ok()?,
        },
        (PAUSE, 3) => {
            let Arg::Boolean(paused) = *message.get_argument(2)? else {
                return None;
            };
            CommandType::SetProductionPaused { paused }
        }
        _ => return None,
    };
    Some(GameCommand {
        command_type,
        player_id: u32::try_from(message.get_player_index()).ok()?,
        command_id: 0,
        timestamp: game_engine::common::clock::wall_time(),
        selected_units: vec![object_id_from_message(id)],
        modifier_keys: ModifierKeys::default(),
    })
}
