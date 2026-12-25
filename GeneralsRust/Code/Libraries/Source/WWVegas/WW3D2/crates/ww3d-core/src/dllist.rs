//! Doubly-linked list compatible with WW3D `DLListClass` / `dllist.h`.
//!
//! C++ stored intrusive `NonNull` links inside caller-owned nodes. That is
//! unjustified `unsafe` in Rust: the list does not need pointer identity for
//! save/ABI. Nodes live in a [`slotmap::SlotMap`]; links are generational keys.

use slotmap::{DefaultKey, SlotMap};

/// Generational key for a list node (replaces C++ `T*`).
pub type NodeKey = DefaultKey;

/// Compatibility stub. C++ nodes embedded a `DLListLink`; the SlotMap owns nodes.
pub trait DLListNode {}

impl<T> DLListNode for T {}

/// Historic embedded link. Unused by the SlotMap list; kept so older embeds compile.
#[derive(Clone, Copy, Debug, Default)]
pub struct DLListLink {
    _private: (),
}

impl DLListLink {
    pub const fn new() -> Self {
        Self { _private: () }
    }

}

#[derive(Debug)]
struct Node<T> {
    value: T,
    prev: Option<NodeKey>,
    next: Option<NodeKey>,
}

