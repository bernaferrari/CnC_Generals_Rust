//! Owning priority list corresponding to the ordering and navigation in List.cpp.
//!
//! Nodes are owned by the list; a removed node is returned to its caller. Items
//! are owned as well (use a reference as `T` for externally owned items). A
//! cursor exclusively borrows its list, so its position cannot outlive the list,
//! become stale through another mutation, or be used with a different list.

#[derive(Debug)]
pub struct LListNode<T> {
    item: Option<T>,
    priority: i32,
}

impl<T> LListNode<T> {
    pub fn new() -> Self { Self { item: None, priority: 0 } }
    pub fn priority(&self) -> i32 { self.priority }
    pub fn set_priority(&mut self, priority: i32) { self.priority = priority; }
    pub fn item(&self) -> Option<&T> { self.item.as_ref() }
    pub fn item_mut(&mut self) -> Option<&mut T> { self.item.as_mut() }
    pub fn set_item(&mut self, item: T) { self.item = Some(item); }
}
impl<T> Default for LListNode<T> {
    fn default() -> Self { Self::new() }
}

struct Entry<T> {
    node: Box<LListNode<T>>,
    prev: Option<usize>,
    next: Option<usize>,
}

