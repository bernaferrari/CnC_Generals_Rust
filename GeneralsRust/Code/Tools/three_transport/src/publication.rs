use crate::wire::{self, ClientCommand, WireFrame, WireStatus, WireWorld};
use parking_lot::{Mutex, RwLock};
use std::sync::Arc;
use tokio::sync::broadcast;

/// Per-host state shared between the publisher and its HTTP connections.
pub struct SharedBridgeState<A> {
    pub assets: Mutex<A>,
    pub(super) view: RwLock<PublishedView>,
    pub(super) command_tx: tokio::sync::mpsc::UnboundedSender<ClientCommand>,
    pub event_tx: broadcast::Sender<wire::ServerMessage>,
}

impl<A> SharedBridgeState<A> {
    /// Open a command channel for one host and publish its initial view.
    pub fn start(
        assets: A,
        world: Arc<WireWorld>,
        frame: Arc<WireFrame>,
        status: WireStatus,
    ) -> (Self, tokio::sync::mpsc::UnboundedReceiver<ClientCommand>) {
        let (command_tx, commands) = tokio::sync::mpsc::unbounded_channel();
        let (event_tx, _) = broadcast::channel(64);
        debug_assert_eq!(world.world_revision, frame.world_revision);
        debug_assert_eq!(status.frame, frame.frame);
        (
            Self {
                assets: Mutex::new(assets),
                view: RwLock::new(PublishedView {
                    world,
                    frame: wire::PublishedFrame::new(frame),
                    status,
                }),
                command_tx,
                event_tx,
            },
            commands,
        )
    }

    /// Release the asset lock before publishing. Status, world and frame
    /// become visible under one write guard, including on map replacement.
    pub fn publish(
        &self,
        world: Option<Arc<WireWorld>>,
        frame: Arc<WireFrame>,
        status: WireStatus,
    ) {
        debug_assert_eq!(status.frame, frame.frame);
        let mut view = self.view.write();
        view.status = status;
        view.publish(world, frame, &self.event_tx);
    }
}

/// Publish the map and its first frame together. A subscriber takes the same
/// lock to join at the next delta, without replaying a stale queue after lag.
pub(super) struct PublishedView {
    pub status: WireStatus,
    pub world: Arc<WireWorld>,
    pub frame: wire::PublishedFrame,
}

impl PublishedView {
    pub fn map_change(&self) -> wire::ServerMessage {
        wire::ServerMessage::WorldChanged {
            world_revision: self.world.world_revision,
            map_path: self.world.map_path.clone(),
        }
    }

    pub fn publish(
        &mut self,
        world: Option<Arc<WireWorld>>,
        frame: Arc<WireFrame>,
        events: &broadcast::Sender<wire::ServerMessage>,
    ) {
        let changed = world.is_some();
        if let Some(world) = world {
            self.world = world;
        }
        debug_assert_eq!(self.world.world_revision, frame.world_revision);
        let data = self.frame.publish(frame);
        if changed {
            let _ = events.send(self.map_change());
        }
        let _ = events.send(wire::ServerMessage::Frame { data });
    }
}
