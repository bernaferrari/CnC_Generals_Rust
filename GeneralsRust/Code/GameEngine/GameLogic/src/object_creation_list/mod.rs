// FILE: mod.rs - Object Creation List System
// Author: Steven Johnson, December 2001 (C++)
// Rust Port: 2025
// Desc: ObjectCreationList system for spawning objects, debris, projectiles, and effects
//
// Ported from GeneralsMD/Code/GameEngine/Source/GameLogic/Object/ObjectCreationList.cpp
//
// This system handles:
// - Death debris spawning
// - Unit spawning at rally points
// - Building construction placement
// - Projectile creation
// - Crate drops
// - Reinforcement delivery (airstrikes, paradrops)
// - Special power object creation

pub mod advanced_nuggets {
    use super::nuggets::ObjectCreationNugget;
        
    
    
    

    pub(crate) use generals_sim::object_creation_list::ApplyRandomForceNugget;
pub(crate) use generals_sim::object_creation_list::AttackNugget;
pub(crate) use generals_sim::object_creation_list::FireWeaponNugget;

    pub(crate) type DeliverPayloadNugget =
        generals_sim::object_creation_list::DeliveryNugget<crate::object::update::ai_update::deliver_payload_data::DeliverPayloadData>;

    macro_rules! noop_nugget {
        ($ty:ty) => {
            impl ObjectCreationNugget for $ty {





            }
        };
    }

    noop_nugget!(DeliverPayloadNugget);
    noop_nugget!(FireWeaponNugget);
    noop_nugget!(AttackNugget);
    noop_nugget!(ApplyRandomForceNugget);
}
pub mod nuggets;
pub mod store;

pub use store::ObjectCreationList;


