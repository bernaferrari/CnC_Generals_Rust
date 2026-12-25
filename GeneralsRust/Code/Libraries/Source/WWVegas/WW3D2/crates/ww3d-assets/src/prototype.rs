// Copyright 2025 - Rust port of C&C Generals Zero Hour W3D Asset Management System
//
// This module implements the Prototype system from proto.h/proto.cpp
// Original C++ files:
// - proto.h (lines 85-126): PrototypeClass interface
// - proto.cpp (lines 60-86): PrimitivePrototypeClass implementation
//
// The prototype system is a factory pattern for efficient render object instancing.
// It allows thousands of game objects to share underlying geometry/data while having
// independent transforms and state.

use std::any::Any;
use std::sync::Arc;
use ww3d_core::RenderObjClassId;

use crate::assets::RenderObj;

/// Core Prototype trait - mirrors C++ PrototypeClass (proto.h:85-109)
///
/// This trait defines the interface for render object prototypes. Prototypes are
/// abstract factories that create render object instances. The asset manager stores
/// these and uses them whenever the user wants to create an instance of a named
/// render object.
///
/// # C++ Reference
/// From proto.h lines 74-83:
/// ```cpp
/// /*
/// ** PrototypeClass
/// ** This class is a generic interface to a render object prototype.
/// ** The asset manager will store a these and use them whenever the
/// ** user wants to create an instance of a named render object.
/// ** Some simple render objects will be created through cloning. In
/// ** that case, their associated prototype simply stores an object and
/// ** clones it whenever the Create method is called.
/// */
/// ```
///
/// # Design Philosophy
/// - Simple objects (meshes): Clone from template
/// - Complex objects (HModels): Construct from blueprint
/// - Associates a name with a render object creation function
pub trait Prototype: Send + Sync + std::fmt::Debug {
    /// Get the name of this prototype
    /// C++ equivalent: `Get_Name()` (proto.h:92)
    fn get_name(&self) -> &str;

    /// Get the render object class ID
    /// C++ equivalent: `Get_Class_ID()` (proto.h:93)
    fn get_class_id(&self) -> RenderObjClassId;

    /// Create a new instance of the render object
    /// C++ equivalent: `Create()` (proto.h:94)
    ///
    /// For simple objects, this clones a template. For complex objects,
    /// this constructs from a blueprint.
    fn create(&self) -> Box<dyn RenderObj>;

    /// Get the source asset file path if available
    fn get_asset_file(&self) -> Option<&str> {
        None
    }

    /// Downcast to Any for type introspection
    fn as_any(&self) -> &dyn Any;
}

/// Extension trait for RenderObj to support cloning
///
/// This trait must be implemented by all RenderObj types to enable
/// prototype-based instancing.
pub trait CloneRenderObj {
    /// Clone this render object into a new boxed instance
    fn clone_box(&self) -> Box<dyn RenderObj>;
}

// Blanket implementation for all RenderObj that are Clone
impl<T> CloneRenderObj for T
where
    T: RenderObj + Clone + 'static,
{
    fn clone_box(&self) -> Box<dyn RenderObj> {
        Box::new(self.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Mat4;
    use std::sync::Arc;

    // Mock RenderObj for testing
    #[derive(Debug, Clone)]
    struct MockRenderObj {
        name: String,
        transform: Mat4,
    }

    impl MockRenderObj {
        fn new(name: String) -> Self {
            Self {
                name,
                transform: Mat4::IDENTITY,
            }
        }
    }

    impl RenderObj for MockRenderObj {
        fn render(&self) {
            // Mock implementation
        }

        fn get_name(&self) -> &str {
            &self.name
        }

        fn set_transform(&mut self, transform: Mat4) {
            self.transform = transform;
        }

        fn get_transform(&self) -> &Mat4 {
            &self.transform
        }

        fn as_any(&self) -> &dyn Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }

        fn clone_box(&self) -> Box<dyn RenderObj> {
            Box::new(MockRenderObj {
                name: self.name.clone(),
                transform: self.transform,
            })
        }
    }

}
