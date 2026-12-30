//! Installation identity for the legacy per-thread service bridges.
//! The same owner may be installed again while a callback is running.
//! Owner identity is for retirement, installation identity is for scope exit.

/// Identifies one push on its originating thread and stack.
pub struct BindingId(u64, std::marker::PhantomData<std::rc::Rc<()>>);

/// Ordered installations. Scope tokens remain valid across removals below them.
pub struct ServiceBindings<T> {
    next: u64,
    entries: Vec<(u64, T)>,
}

impl<T> ServiceBindings<T> {
    pub const fn new() -> Self {
        Self {
            next: 0,
            entries: Vec::new(),
        }
    }

    pub fn push(&mut self, value: T) -> BindingId {
        self.next = self
            .next
            .checked_add(1)
            .expect("service binding ID exhausted");
        self.entries.push((self.next, value));
        BindingId(self.next, std::marker::PhantomData)
    }

    pub fn last(&self) -> Option<&T> {
        self.entries.last().map(|(_, value)| value)
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> + ExactSizeIterator {
        self.entries.iter().map(|(_, value)| value)
    }

    /// Return the removed value so it can be dropped after releasing the TLS borrow.
    pub fn release(&mut self, id: &BindingId) -> Option<T> {
        let index = self.entries.iter().rposition(|(key, _)| *key == id.0)?;
        Some(self.entries.remove(index).1)
    }

    pub fn pop_if(&mut self, matches: impl FnOnce(&T) -> bool) -> Option<T> {
        self.entries
            .pop_if(|(_, value)| matches(value))
            .map(|(_, value)| value)
    }

    pub fn remove_last(&mut self, matches: impl Fn(&T) -> bool) -> Option<T> {
        let index = self.iter().rposition(matches)?;
        Some(self.entries.remove(index).1)
    }

    pub fn remove_all(&mut self, matches: impl Fn(&T) -> bool) -> Vec<T> {
        self.entries
            .extract_if(.., |(_, value)| matches(value))
            .map(|(_, value)| value)
            .collect()
    }
}

impl<T> Default for ServiceBindings<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_scope_cannot_remove_a_reused_slot() {
        let mut stack = ServiceBindings::new();
        let outer = stack.push('a');
        let inner = stack.push('b');
        assert_eq!(stack.remove_all(|x| *x == 'a'), vec!['a']);
        stack.push('a');
        assert_eq!(stack.release(&outer), None);
        assert_eq!(stack.release(&inner), Some('b'));
        assert_eq!(stack.last(), Some(&'a'));
    }
}
