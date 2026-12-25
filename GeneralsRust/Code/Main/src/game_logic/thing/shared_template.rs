//! The unit definition an object was built from, kept outside the object.
use super::ThingTemplate;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

/// Copies of an object share one definition. The first write from an object that
/// wants its own variation gives that object a private copy.
#[derive(Debug, Clone)]
pub struct SharedTemplate(Arc<ThingTemplate>);

impl From<ThingTemplate> for SharedTemplate {
    fn from(template: ThingTemplate) -> Self {
        Self(Arc::new(template))
    }
}

impl std::ops::Deref for SharedTemplate {
    type Target = ThingTemplate;
    #[inline]
    fn deref(&self) -> &ThingTemplate {
        &self.0
    }
}

impl std::ops::DerefMut for SharedTemplate {
    #[inline]
    fn deref_mut(&mut self) -> &mut ThingTemplate {
        Arc::make_mut(&mut self.0)
    }
}

impl Serialize for SharedTemplate {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_ref().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SharedTemplate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        ThingTemplate::deserialize(deserializer).map(Self::from)
    }
}
