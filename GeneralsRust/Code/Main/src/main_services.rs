//! Per-instance Main runtime bag (HWND, assets, command system, …).
//!
//! Parallel game instances must not share process OnceLock/Atomic HWND slots.
//! Publish via [`with_main_services`] / [`install_main_services`].

use crate::assets::archive::ArchiveFileSystem;
#[cfg(feature = "renderer")]
use crate::assets::archive::BigArchiveFileReader;
use crate::assets::manager::AssetManager;
use crate::debug_system::DebugSystem;
use crate::localization::Localization;
use crate::network::NetworkInterface;
use crate::resource::AssetManager as ResourceAssetManager;
use game_engine::common::ini::ini_game_data::ObjectHealthRules;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32};
use std::sync::{Arc, Mutex, RwLock};

/// One game-instance owned Main runtime bag.
pub struct MainServices {
    pub application_instance: AtomicPtr<c_void>,
    pub application_window: AtomicPtr<c_void>,
    pub win32_mouse: AtomicPtr<c_void>,
    pub application_is_windowed: AtomicBool,
    pub message_time: AtomicU32,
    pub launcher_shutdown_requested: AtomicBool,
    pub asset_manager: Mutex<Option<Arc<Mutex<AssetManager>>>>,
    pub(crate) localization: Localization,
    pub network: parking_lot::Mutex<Option<Arc<RwLock<NetworkInterface>>>>,
    pub(crate) object_health: ObjectHealthRules,
    pub archive_dir_index: Mutex<HashMap<String, HashMap<String, PathBuf>>>,
    pub resolver_dir_index: Mutex<HashMap<String, HashMap<String, PathBuf>>>,
    pub archive_system: Mutex<Option<Arc<Mutex<ArchiveFileSystem>>>>,
    #[cfg(feature = "renderer")]
    pub big_archive_reader: Mutex<Option<Arc<BigArchiveFileReader>>>,
    pub debug_system: Mutex<Option<Arc<DebugSystem>>>,
    #[cfg(test)]
    pub fow_test_lock: Arc<parking_lot::Mutex<()>>,
    pub resource_asset_manager: parking_lot::Mutex<Option<Arc<ResourceAssetManager>>>,
    #[cfg(test)]
    pub host_state_test_env_lock: Arc<parking_lot::Mutex<()>>,
    #[cfg(test)]
    pub hud_feedback_chain_lock: Arc<parking_lot::Mutex<()>>,
}

impl MainServices {
    pub fn new() -> Self {
        Self::with_localization(Localization::default())
    }

    pub(crate) fn in_application(
        application: &game_engine::common::common_services::ApplicationChannels,
    ) -> Self {
        let localization = application.extension(Localization::default);
        Self {
            object_health: *application.extension(ObjectHealthRules::default),
            ..Self::with_localization((*localization).clone())
        }
    }

    fn with_localization(localization: Localization) -> Self {
        Self {
            application_instance: AtomicPtr::new(std::ptr::null_mut()),
            application_window: AtomicPtr::new(std::ptr::null_mut()),
            win32_mouse: AtomicPtr::new(std::ptr::null_mut()),
            application_is_windowed: AtomicBool::new(false),
            message_time: AtomicU32::new(0),
            launcher_shutdown_requested: AtomicBool::new(false),
            asset_manager: Mutex::new(None),
            localization,
            network: parking_lot::Mutex::new(None),
            object_health: ObjectHealthRules::default(),
            archive_dir_index: Mutex::new(HashMap::new()),
            resolver_dir_index: Mutex::new(HashMap::new()),
            archive_system: Mutex::new(None),
            #[cfg(feature = "renderer")]
            big_archive_reader: Mutex::new(None),
            debug_system: Mutex::new(None),
            #[cfg(test)]
            fow_test_lock: Arc::new(parking_lot::Mutex::new(())),
            resource_asset_manager: parking_lot::Mutex::new(None),  // Option<Arc<ResourceAssetManager>>
            #[cfg(test)]
            host_state_test_env_lock: Arc::new(parking_lot::Mutex::new(())),
            #[cfg(test)]
            hud_feedback_chain_lock: Arc::new(parking_lot::Mutex::new(())),
        }
    }
}

impl Default for MainServices {
    fn default() -> Self {
        Self::new()
    }
}

use game_engine::common::service_bindings::{BindingId, ServiceBindings};

thread_local! {
    static ACTIVE_STACK: RefCell<ServiceBindings<Arc<MainServices>>> = const { RefCell::new(ServiceBindings::new()) };
}

pub fn main_services() -> Arc<MainServices> {
    ACTIVE_STACK.with(|stack| {
        let head = stack.borrow().last().cloned();
        #[cfg(test)]
        if head.is_none() {
            // Unit-test convenience: each libtest thread is its own isolated
            // instance and gets an owned MainServices published on first use.
            let services = Arc::new(MainServices::new());
            stack.borrow_mut().push(Arc::clone(&services));
            return services;
        }
        head.expect("MainServices requires with_main_services / install_main_services")
    })
}

pub fn try_main_services() -> Option<Arc<MainServices>> {
    ACTIVE_STACK.with(|stack| stack.borrow().last().cloned())
}

pub fn install_main_services(services: Arc<MainServices>) -> Option<Arc<MainServices>> {
    ACTIVE_STACK.with(|stack| {
        let mut active = stack.borrow_mut();
        let prior = active.last().cloned();
        active.push(services);
        prior
    })
}

pub fn uninstall_main_services_if_current(services: &Arc<MainServices>) -> bool {
    ACTIVE_STACK
        .with(|stack| stack.borrow_mut().pop_if(|head| Arc::ptr_eq(head, services)))
        .is_some()
}

/// Retire even a buried match. A later pop must not bring it back.
pub(crate) fn retire_main_services(services: &Arc<MainServices>) {
    let removed = ACTIVE_STACK.with(|stack| {
        stack.borrow_mut().remove_all(|entry| Arc::ptr_eq(entry, services))
    });
    drop(removed);
}

pub fn with_main_services<R>(services: &Arc<MainServices>, f: impl FnOnce() -> R) -> R {
    let _scope = MainServicesScope::bind(Arc::clone(services));
    f()
}

/// A thread-local binding must be released on its installing thread.
pub struct MainServicesScope {
    services: Arc<MainServices>,
    binding: BindingId,
}

impl MainServicesScope {
    pub fn new() -> Self {
        Self::bind(Arc::new(MainServices::new()))
    }

    fn bind(services: Arc<MainServices>) -> Self {
        let binding = ACTIVE_STACK.with(|stack| stack.borrow_mut().push(Arc::clone(&services)));
        Self { services, binding }
    }

    pub fn services(&self) -> &Arc<MainServices> {
        &self.services
    }
}

impl Default for MainServicesScope {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for MainServicesScope {
    fn drop(&mut self) {
        let removed = ACTIVE_STACK.with(|stack| stack.borrow_mut().release(&self.binding));
        drop(removed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_exit_keeps_a_later_installation_of_the_same_main() {
        let base = MainServicesScope::new();
        let a = Arc::new(MainServices::new());
        let b = Arc::new(MainServices::new());
        with_main_services(&a, || {
            install_main_services(Arc::clone(&b));
            install_main_services(Arc::clone(&a));
        });
        assert!(Arc::ptr_eq(&main_services(), &a));
        assert!(uninstall_main_services_if_current(&a));
        assert!(Arc::ptr_eq(&main_services(), &b));
        assert!(uninstall_main_services_if_current(&b));
        assert!(Arc::ptr_eq(&main_services(), base.services()));
    }

    #[test]
    fn retiring_a_buried_match_does_not_restore_it_after_the_newer_match() {
        let caller = MainServicesScope::new();
        let first = crate::game_logic::GameLogic::new();
        let second = crate::game_logic::GameLogic::new();
        first.install_as_active_stores();
        let retired = Arc::downgrade(&main_services());
        second.install_as_active_stores();
        let active = main_services();
        drop(first);
        assert!(Arc::ptr_eq(&main_services(), &active));
        assert!(retired.upgrade().is_none());
        drop(second);
        assert!(Arc::ptr_eq(&main_services(), caller.services()));
    }
}
