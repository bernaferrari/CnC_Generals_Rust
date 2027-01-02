//! In-game chat recipients (InGameChat.cpp).

#[derive(Debug, Clone, PartialEq)]
pub enum InGameChatType {
    Allies,
    Everyone,
    Players,
}

/// Original named player0..player7 slot observations, frozen for this operation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatSlotFacts {
    pub is_local: bool,
    pub mutually_allied: bool,
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChatWorldFacts {
    pub multiplayer: bool,
    pub local_player_active: bool,
    pub local_slot: Option<u8>,
    pub slots: [Option<ChatSlotFacts>; 8],
}

impl ChatWorldFacts {
    pub fn player_mask(&self, chat_type: &InGameChatType) -> i32 {
        self.slots
            .iter()
            .enumerate()
            .fold(0, |mask, (slot, player)| {
                let Some(player) = player else { return mask };
                let include = match chat_type {
                    InGameChatType::Everyone => !player.muted,
                    InGameChatType::Players => player.is_local,
                    InGameChatType::Allies => player.is_local || player.mutually_allied,
                };
                if include { mask | (1 << slot) } else { mask }
            })
    }
}
