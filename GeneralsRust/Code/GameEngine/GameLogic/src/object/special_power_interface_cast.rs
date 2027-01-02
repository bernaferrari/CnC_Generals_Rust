//! Borrow only the concrete module that implements each special-power interface.
//! Both the type test and downcast inspect the same allocation. An adapter's
//! delegated as_any must never be mistaken for the adapter itself.
use game_engine::common::thing::module::Module;
use std::any::Any;

macro_rules! borrow_special_power {
    ($module:ident, $($ty:ty),+ $(,)?) => {
        $(if $module.is::<$ty>() {
            return Some($module.downcast_mut::<$ty>()?);
        })+
    };
}

