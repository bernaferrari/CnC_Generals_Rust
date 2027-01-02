//! Match-owned EVA delivery into native speech and HUD feedback.
use super::*;
use crate::game_logic::host_eva_log::{
    EvaDelivery, EvaOperation, EvaReceipt, eva_event_table_token,
};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum EvaAdmission {
    Repeated,
    Continued,
    NewSession,
}

/// Receipt ownership is independent of render frequency and logic frame resets.
/// The Arc in EvaReceipt is immutable identity; all mutable speech state is here.
#[derive(Debug)]
pub(super) struct EvaRecipient {
    last_receipt: Option<EvaReceipt>,
    pub(super) speaker: game_client::eva::Eva,
}
impl EvaRecipient {
    pub(super) fn new(speaker: game_client::eva::Eva) -> Self {
        Self {
            last_receipt: None,
            speaker,
        }
    }
    pub(super) fn is_enabled(&self) -> bool {
        self.speaker.is_enabled()
    }
    pub(super) fn admit(&mut self, delivery: &EvaDelivery) -> EvaAdmission {
        let same_session = self
            .last_receipt
            .as_ref()
            .is_some_and(|last| last.same_session(&delivery.receipt));
        if same_session
            && self
                .last_receipt
                .as_ref()
                .is_some_and(|last| delivery.receipt.cursor <= last.cursor)
        {
            return EvaAdmission::Repeated;
        }
        if !same_session {
            self.speaker.reset();
            self.speaker.set_enabled(delivery.enabled);
        }
        for operation in &delivery.operations {
            match operation {
                EvaOperation::Request(event) => {
                    if let Some(message) =
                        game_client::eva::EvaMessage::from_name(eva_event_table_token(*event))
                    {
                        self.speaker.set_should_play(message);
                    }
                }
                EvaOperation::RequestNamed(name) => {
                    if let Some(message) = game_client::eva::EvaMessage::from_name(name) {
                        self.speaker.set_should_play(message);
                    }
                }
                EvaOperation::SetEnabled(enabled) => {
                    self.speaker.set_enabled(*enabled);
                }
            }
        }
        self.last_receipt = Some(delivery.receipt.clone());
        if same_session {
            EvaAdmission::Continued
        } else {
            EvaAdmission::NewSession
        }
    }
}

#[cfg(test)]
#[path = "eva_recipient_tests.rs"]
mod eva_recipient_tests;
