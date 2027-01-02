//! Body-module factory helpers (Active/Structure/Highlander/etc).
//! Split from `contain_module_overrides.rs`. Factory names stay identical.



#[cfg(test)]
mod armor_binding_probe;
#[cfg(test)]
pub(crate) use armor_binding_probe::with_active;
#[cfg(test)]
pub(crate) use armor_binding_probe::with_active_mut;

