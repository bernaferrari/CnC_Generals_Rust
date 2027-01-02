//! Owning priority list corresponding to the ordering and navigation in List.cpp.
//!
//! Nodes are owned by the list; a removed node is returned to its caller. Items
//! are owned as well (use a reference as `T` for externally owned items). A
//! cursor exclusively borrows its list, so its position cannot outlive the list,
//! become stale through another mutation, or be used with a different list.

