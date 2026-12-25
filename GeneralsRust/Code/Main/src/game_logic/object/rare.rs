//! Storage for state that only a few kinds of object ever use.
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// What an object reads while it has none of this state.
pub trait AbsentState: Default + 'static {
    const ABSENT: &'static Self;
}

/// Costs one pointer until something is first written to it. Reading an absent
/// value gives the type's default, so callers use it like the plain struct.
///
/// Any mutable access allocates: check before clearing a field that is
/// usually clear already.
#[derive(Debug, Clone)]
pub struct Rare<T>(Option<Box<T>>);

impl<T> Default for Rare<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> From<T> for Rare<T> {
    fn from(value: T) -> Self {
        Self(Some(Box::new(value)))
    }
}

impl<T> Rare<T> {
    /// The state if this object has any, without creating it.
    #[inline]
    pub fn present_mut(&mut self) -> Option<&mut T> {
        self.0.as_deref_mut()
    }

    #[inline]
    pub fn is_present(&self) -> bool {
        self.0.is_some()
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }
}

impl<T: AbsentState> std::ops::Deref for Rare<T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        match &self.0 {
            Some(value) => value,
            None => T::ABSENT,
        }
    }
}

impl<T: AbsentState> std::ops::DerefMut for Rare<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        self.0.get_or_insert_with(Default::default)
    }
}

impl<T: AbsentState + PartialEq> PartialEq for Rare<T> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

/// Written as the plain value, whether present or not.
impl<T: AbsentState + Serialize> Serialize for Rare<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        T::serialize(self, serializer)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Rare<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        T::deserialize(deserializer).map(Self::from)
    }
}
