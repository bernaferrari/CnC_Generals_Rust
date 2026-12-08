//! Source order of an admitted logic frame, including across host reset.

use super::GameCommand;
use std::collections::VecDeque;

/// Internal source entries retain their original relative order. No entry or
/// batch is Clone: a borrowed driver returns its unconsumed owner exactly once.
#[derive(Debug)]
pub enum AdmittedCommand<M> {
    Queued(GameCommand),
    Message(M),
}

/// One admitted logic frame as a single ordered FIFO sequence across both
/// entry kinds.
///
/// C++ keeps ONE FIFO `CommandList` (MessageStream.h:766-796): the message
/// stream tail is transferred to its end wholesale in append order
/// (`appendMessageList`, MessageStream.cpp:1086,1175), and
/// `GameLogic::processCommandList` (GameLogic.cpp:2516-2529) iterates
/// `getFirstMessage()` in strict FIFO order with no per-kind reordering.
/// Splitting the batch into separate per-kind queues cannot represent that
/// interleaving — it forced every queued command ahead of every message no
/// matter when each was admitted. This sequence preserves the exact order
/// the admission kernel drained its sources, including the surviving tail
/// across a host reset (the C++ survivors transfer wholesale, keeping order).
#[derive(Debug)]
pub struct AdmittedCommandBatch<M> {
    entries: VecDeque<AdmittedCommand<M>>,
}

impl<M> AdmittedCommandBatch<M> {
    /// Build the frame sequence in admission order. Live queued commands lead
    /// because they were admitted into the input stream during the inter-frame
    /// window, before the frame admission injects the recorder/network
    /// messages — matching the C++ frame preamble, where input is already in
    /// the message stream when `TheRecorder->UPDATE()` runs just ahead of
    /// `processCommandList` (GameLogic.cpp:3665-3669), while relative order
    /// within each kind is the source FIFO order.
    pub fn new(queued: VecDeque<GameCommand>, messages: Vec<M>) -> Self {
        let mut entries = VecDeque::with_capacity(queued.len() + messages.len());
        entries.extend(queued.into_iter().map(AdmittedCommand::Queued));
        entries.extend(messages.into_iter().map(AdmittedCommand::Message));
        Self { entries }
    }

    /// Strict FIFO pop across both kinds, like the C++ `getFirstMessage()`
    /// iteration over the single command list.
    pub fn pop_front(&mut self) -> Option<AdmittedCommand<M>> {
        self.entries.pop_front()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
