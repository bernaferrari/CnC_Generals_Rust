// FILE: nuggets.rs - Object Creation Nugget Implementations
// Author: Steven Johnson, December 2001 (C++)
// Rust Port: 2025
// Desc: Individual nugget types that create objects in specific ways
//
// Ported from: GeneralsMD/Code/GameEngine/Source/GameLogic/Object/ObjectCreationList.cpp
//
// ObjectCreationNuggets encapsulate the creation of objects. They are:
// - Shared between multiple units (stored in ObjectCreationList)
// - Stateless (all data initialized from INI)
// - Const-correct (don't modify nugget state during creation)
//
// Nugget Types (with C++ line references):
// - GenericObjectCreationNugget: Creates objects/debris with various physics (C++ lines 711-1475)
//   Implemented in `nuggets/generic.rs` with side-effect helpers in `nuggets/effects.rs`.
// Advanced types live in `advanced_nuggets.rs`:
// - DeliverPayloadNugget (C++ lines 225-572)
// - FireWeaponNugget (C++ lines 105-148)
// - AttackNugget (C++ lines 151-221)
// - ApplyRandomForceNugget (C++ lines 595-670)

pub use generals_sim::debris::DebrisDisposition;
pub use generals_sim::object_creation_list::{GenericObjectCreationNugget, INVALID_ANGLE};

use super::{CreationContext, CreationResult};
use crate::common::*;
use crate::object::Object;
use std::any::Any;
use std::sync::{Arc, RwLock};

/// Base trait for all object creation nuggets
/// Matches C++ ObjectCreationNugget abstract base class
pub trait ObjectCreationNugget: Send + Sync {
    /// Create with position-based parameters and angle
    /// Matches C++ virtual Object* create(primaryObj, primary, secondary, angle, lifetimeFrames)
    fn create_with_angle(
        &self,
        ctx: &CreationContext<'_>,
        primary_obj: Option<&Object>,
        primary: &Coord3D,
        secondary: &Coord3D,
        angle: Real,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult;
    /// C++ `ObjectCreationList::create` with a null secondary position.
    /// Nuggets that require that point override this and do nothing.
    fn create_without_secondary(
        &self,
        ctx: &CreationContext<'_>,
        primary_obj: Option<&Object>,
        primary: &Coord3D,
        angle: Real,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        self.create_with_angle(ctx, primary_obj, primary, primary, angle, lifetime_frames)
    }

    /// Create with object-based parameters
    /// Matches C++ virtual Object* create(primary, secondary, lifetimeFrames)
    fn create_with_objects(
        &self,
        ctx: &CreationContext<'_>,
        primary: &Object,
        secondary: Option<&Object>,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        // C++ ObjectCreationList.cpp:85-88 passes `secondary ? secondary->getPosition() : NULL`
        // without substituting `primary_pos`, so nuggets requiring a secondary bail out when None.
        let primary_pos = primary.get_position();
        match secondary {
            Some(sec) => {
                let secondary_pos = sec.get_position();
                self.create_with_angle(
                    ctx,
                    Some(primary),
                    &primary_pos,
                    &secondary_pos,
                    INVALID_ANGLE,
                    lifetime_frames,
                )
            }
            None => self.create_without_secondary(
                ctx,
                Some(primary),
                &primary_pos,
                INVALID_ANGLE,
                lifetime_frames,
            ),
        }
    }

    /// Death callbacks already hold the original primary. The default
    /// object observations are unchanged for nuggets that do not lend it.
    fn create_with_borrowed_primary(
        &self,
        ctx: &CreationContext<'_>,
        primary: &mut Object,
        secondary_id: ObjectID,
    ) -> CreationResult {
        if secondary_id == primary.get_id() {
            self.create_with_objects(ctx, primary, Some(primary), 0)
        } else {
            let secondary = ctx.thing_factory.find_object(secondary_id);
            let secondary = secondary.as_ref().and_then(|object| object.read().ok());
            self.create_with_objects(ctx, primary, secondary.as_deref(), 0)
        }
    }

    /// Create with bool flag for owner creation (used by DeliverPayload)
    /// Matches C++ virtual Object* create(primaryObj, primary, secondary, createOwner, lifetimeFrames)
    fn create_with_owner_flag(
        &self,
        ctx: &CreationContext<'_>,
        primary_obj: Option<&Object>,
        primary: &Coord3D,
        secondary: &Coord3D,
        _create_owner: Bool,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        // Default implementation - call angle-based version
        // Matches C++ ObjectCreationNugget::create with createOwner parameter
        self.create_with_angle(
            ctx,
            primary_obj,
            primary,
            secondary,
            INVALID_ANGLE,
            lifetime_frames,
        )
    }

    /// Create with both angle and createOwner flag.
    /// This matches the C++ call site that supplies both parameters.
    fn create_with_angle_and_owner_flag(
        &self,
        ctx: &CreationContext<'_>,
        primary_obj: Option<&Object>,
        primary: &Coord3D,
        secondary: &Coord3D,
        angle: Real,
        _create_owner: Bool,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        self.create_with_angle(ctx, primary_obj, primary, secondary, angle, lifetime_frames)
    }

    /// Invoke this nugget using the canonical owner handle. Implementations
    /// that mutate the owner release their read lease before doing so.
    fn create_with_owner_handle(
        &self,
        ctx: &CreationContext<'_>,
        owner: &Arc<RwLock<Object>>,
        primary: &Coord3D,
        secondary: &Coord3D,
        angle: Option<Real>,
        create_owner: Bool,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        let owner = owner.read().ok()?;
        match angle {
            Some(angle) => self.create_with_angle_and_owner_flag(
                ctx, Some(&owner), primary, secondary, angle, create_owner, lifetime_frames,
            ),
            None => self.create_with_owner_flag(
                ctx, Some(&owner), primary, secondary, create_owner, lifetime_frames,
            ),
        }
    }

    /// Downcast helper for parse/create inspection (INI tests, typed field checks).
    fn as_any(&self) -> &dyn Any;
}

impl ObjectCreationNugget for GenericObjectCreationNugget {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn create_with_angle(
        &self,
        _ctx: &CreationContext<'_>,
        _primary_obj: Option<&Object>,
        _primary: &Coord3D,
        _secondary: &Coord3D,
        _angle: Real,
        _lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        None
    }

    fn create_without_secondary(
        &self,
        _ctx: &CreationContext<'_>,
        _primary_obj: Option<&Object>,
        _primary: &Coord3D,
        _angle: Real,
        _lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        None
    }

    fn create_with_objects(
        &self,
        _ctx: &CreationContext<'_>,
        _primary: &Object,
        _secondary: Option<&Object>,
        _lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        None
    }

    fn create_with_borrowed_primary(
        &self,
        _ctx: &CreationContext<'_>,
        _primary: &mut Object,
        _secondary_id: ObjectID,
    ) -> CreationResult {
        None
    }

    fn create_with_owner_handle(
        &self,
        _ctx: &CreationContext<'_>,
        _owner: &Arc<RwLock<Object>>,
        _primary: &Coord3D,
        _secondary: &Coord3D,
        _angle: Option<Real>,
        _create_owner: Bool,
        _lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        None
    }
}
