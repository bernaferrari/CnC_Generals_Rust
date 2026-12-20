// FILE: store.rs - Object Creation List Store
// Author: Steven Johnson, December 2001 (C++)
// Rust Port: 2025
// Desc: ObjectCreationListStore - manages all OCL definitions
//
// Ported from GeneralsMD/Code/GameEngine/Include/GameLogic/ObjectCreationList.h
//
// The store holds all ObjectCreationList definitions loaded from INI files.
// ObjectCreationLists are immutable and shared between multiple users.

use super::nuggets::ObjectCreationNugget;
use super::{CreationContext, CreationResult};
use crate::common::NameKeyGenerator;
use crate::common::*;
use crate::object::Object;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

/// Object Creation List ID type (index into store)
pub type ObjectCreationListId = usize;

/// ObjectCreationList - a collection of nuggets that create objects together
/// Matches C++ class ObjectCreationList (ObjectCreationList.h:102-157)
///
/// ObjectCreationLists are:
/// - Specified solely by name
/// - Shared between multiple units (immutable after creation)
/// - No inheritance or overriding
/// - Can't be modified by subsequent INI loads
#[derive(Clone)]
pub struct ObjectCreationList {
    /// Nuggets to execute (in order)
    /// Note: nuggets are owned by the store, this just holds references
    nuggets: Vec<Arc<dyn ObjectCreationNugget>>,
}

impl std::fmt::Debug for ObjectCreationList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObjectCreationList")
            .field("nugget_count", &self.nuggets.len())
            .finish()
    }
}

impl ObjectCreationList {
    /// Create empty OCL
    pub fn new() -> Self {
        Self {
            nuggets: Vec::new(),
        }
    }

    /// Add a nugget to this OCL
    /// Matches C++ ObjectCreationList::addObjectCreationNugget (ObjectCreationList.cpp:1502-1506)
    pub fn add_nugget(&mut self, nugget: Arc<dyn ObjectCreationNugget>) {
        self.nuggets.push(nugget);
    }

    /// Clear all nuggets
    /// Matches C++ ObjectCreationList::clear (ObjectCreationList.cpp:1495-1499)
    pub fn clear(&mut self) {
        self.nuggets.clear();
    }

    /// Create objects with position and angle
    /// Matches C++ static ObjectCreationList::create with angle parameter (ObjectCreationList.h:126-131)
    ///
    /// Returns the first object created (or None if no objects created)
    pub fn create_with_angle(
        &self,
        ctx: &CreationContext<'_>,
        primary_obj: Option<&Object>,
        primary: &Coord3D,
        secondary: &Coord3D,
        angle: Real,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        self.create_internal_with_angle(
            ctx,
            primary_obj,
            primary,
            secondary,
            angle,
            lifetime_frames,
        )
    }
    /// C++ create with a null secondary position.
    pub fn create_without_secondary(
        &self,
        ctx: &CreationContext<'_>,
        primary_obj: Option<&Object>,
        primary: &Coord3D,
        angle: Real,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        let mut first_object: Option<Arc<RwLock<Object>>> = None;
        for nugget in &self.nuggets {
            if let Some(obj) =
                nugget.create_without_secondary(ctx, primary_obj, primary, angle, lifetime_frames)
            {
                if first_object.is_none() {
                    first_object = Some(obj);
                }
            }
        }
        first_object
    }

    /// Create objects with object parameters
    /// Matches C++ static ObjectCreationList::create with objects (ObjectCreationList.h:136-141)
    ///
    /// Returns the first object created (or None if no objects created)
    pub fn create_with_objects(
        &self,
        ctx: &CreationContext<'_>,
        primary: &Object,
        secondary: Option<&Object>,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        self.create_internal_with_objects(ctx, primary, secondary, lifetime_frames)
    }

    /// CPP ObjectCreationList.cpp:1539–1551 still runs every nugget in authored
    /// order. Generic births can update the newest dying parent's backlink
    /// before the child enters its original onCreate callbacks.
    pub(crate) fn create_with_borrowed_primary(
        &self,
        ctx: &CreationContext<'_>,
        primary: &mut Object,
        secondary_id: ObjectID,
    ) -> CreationResult {
        let mut first = None;
        for nugget in &self.nuggets {
            let created = nugget.create_with_borrowed_primary(ctx, primary, secondary_id);
            if first.is_none() {
                first = created;
            }
        }
        first
    }

    /// Create objects with owner flag (for DeliverPayload)
    /// Matches C++ static ObjectCreationList::create with createOwner (ObjectCreationList.h:116-121)
    ///
    /// Returns the first object created (or None if no objects created)
    pub fn create_with_owner_flag(
        &self,
        ctx: &CreationContext<'_>,
        primary_obj: Option<&Object>,
        primary: &Coord3D,
        secondary: &Coord3D,
        create_owner: Bool,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        self.create_internal_with_owner_flag(
            ctx,
            primary_obj,
            primary,
            secondary,
            create_owner,
            lifetime_frames,
        )
    }

    /// Execute in list order with the exact source handle, without holding its
    /// object lock across nuggets that mutate that same source.
    pub fn create_with_owner_handle(
        &self,
        ctx: &CreationContext<'_>,
        owner: &Arc<RwLock<Object>>,
        primary: &Coord3D,
        secondary: &Coord3D,
        angle: Option<Real>,
        create_owner: Bool,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        let mut first = None;
        for nugget in &self.nuggets {
            let created = nugget.create_with_owner_handle(
                ctx, owner, primary, secondary, angle, create_owner, lifetime_frames,
            );
            if first.is_none() {
                first = created;
            }
        }
        first
    }

    /// Create objects with angle and create-owner flag.
    /// Matches C++ call sites that pass both angle and createOwner.
    pub fn create_with_angle_and_owner_flag(
        &self,
        ctx: &CreationContext<'_>,
        primary_obj: Option<&Object>,
        primary: &Coord3D,
        secondary: &Coord3D,
        angle: Real,
        create_owner: Bool,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        self.create_internal_with_angle_and_owner_flag(
            ctx,
            primary_obj,
            primary,
            secondary,
            angle,
            create_owner,
            lifetime_frames,
        )
    }

    /// Internal implementation - create with angle
    /// Matches C++ ObjectCreationList::createInternal (ObjectCreationList.cpp:1524-1536)
    fn create_internal_with_angle(
        &self,
        ctx: &CreationContext<'_>,
        primary_obj: Option<&Object>,
        primary: &Coord3D,
        secondary: &Coord3D,
        angle: Real,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        debug_assert!(
            primary_obj.is_some(),
            "ObjectCreationList expects a non-null primary object for ownership context"
        );
        let mut first_object: Option<Arc<RwLock<Object>>> = None;

        for nugget in &self.nuggets {
            if let Some(obj) = nugget.create_with_angle(
                ctx,
                primary_obj,
                primary,
                secondary,
                angle,
                lifetime_frames,
            ) {
                if first_object.is_none() {
                    first_object = Some(obj);
                }
            }
        }

        first_object
    }

    /// Internal implementation - create with objects
    /// Matches C++ ObjectCreationList::createInternal (ObjectCreationList.cpp:1539-1551)
    fn create_internal_with_objects(
        &self,
        ctx: &CreationContext<'_>,
        primary: &Object,
        secondary: Option<&Object>,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        let mut first_object: Option<Arc<RwLock<Object>>> = None;

        for nugget in &self.nuggets {
            if let Some(obj) = nugget.create_with_objects(ctx, primary, secondary, lifetime_frames)
            {
                if first_object.is_none() {
                    first_object = Some(obj);
                }
            }
        }

        first_object
    }

    /// Internal implementation - create with owner flag
    /// Matches C++ ObjectCreationList::createInternal (ObjectCreationList.cpp:1509-1521)
    fn create_internal_with_owner_flag(
        &self,
        ctx: &CreationContext<'_>,
        primary_obj: Option<&Object>,
        primary: &Coord3D,
        secondary: &Coord3D,
        create_owner: Bool,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        debug_assert!(
            primary_obj.is_some(),
            "ObjectCreationList expects a non-null primary object for ownership context"
        );
        let mut first_object: Option<Arc<RwLock<Object>>> = None;

        for nugget in &self.nuggets {
            if let Some(obj) = nugget.create_with_owner_flag(
                ctx,
                primary_obj,
                primary,
                secondary,
                create_owner,
                lifetime_frames,
            ) {
                if first_object.is_none() {
                    first_object = Some(obj);
                }
            }
        }

        first_object
    }

    fn create_internal_with_angle_and_owner_flag(
        &self,
        ctx: &CreationContext<'_>,
        primary_obj: Option<&Object>,
        primary: &Coord3D,
        secondary: &Coord3D,
        angle: Real,
        create_owner: Bool,
        lifetime_frames: UnsignedInt,
    ) -> CreationResult {
        debug_assert!(
            primary_obj.is_some(),
            "ObjectCreationList expects a non-null primary object for ownership context"
        );
        let mut first_object: Option<Arc<RwLock<Object>>> = None;

        for nugget in &self.nuggets {
            if let Some(obj) = nugget.create_with_angle_and_owner_flag(
                ctx,
                primary_obj,
                primary,
                secondary,
                angle,
                create_owner,
                lifetime_frames,
            ) {
                if first_object.is_none() {
                    first_object = Some(obj);
                }
            }
        }

        first_object
    }
}

impl Default for ObjectCreationList {
    fn default() -> Self {
        Self::new()
    }
}

/// ObjectCreationListStore - manages all OCL definitions
/// Matches C++ class ObjectCreationListStore (ObjectCreationList.h:163-194)
///
/// The store:
/// - Holds all OCL definitions loaded from INI
/// - Owns all nuggets (OCLs just reference them)
/// - Provides lookup by name
/// - Is a singleton (TheObjectCreationListStore)
pub struct ObjectCreationListStore {
    /// Exact authored names own catalog identity. Numeric name keys are allocated
    /// per thread in this port and cannot identify entries in a moved catalog.
    ocls: HashMap<String, Arc<ObjectCreationList>>,

    /// All nuggets owned by the store
    /// OCLs hold Arc references to these
    nuggets: Vec<Arc<dyn ObjectCreationNugget>>,
}

impl ObjectCreationListStore {
    /// Create new empty store
    /// Matches C++ ObjectCreationListStore::ObjectCreationListStore (ObjectCreationList.cpp:1558-1560)
    pub fn new() -> Self {
        Self {
            ocls: HashMap::new(),
            nuggets: Vec::new(),
        }
    }

    /// Find OCL by name
    /// Matches C++ ObjectCreationListStore::findObjectCreationList (ObjectCreationList.cpp:1574-1588)
    ///
    /// Returns None if "None" or not found
    pub fn find_object_creation_list(&self, name: &str) -> Option<Arc<ObjectCreationList>> {
        if name.eq_ignore_ascii_case("None") {
            return None;
        }

        // Preserve C++ NAMEKEY allocation order, including unsuccessful lookups.
        let _ = NameKeyGenerator::name_to_key(name);
        self.ocls.get(name).cloned()
    }

    /// Register an OCL by name
    /// Used during INI parsing
    pub fn register_ocl(
        &mut self,
        name: String,
        ocl: ObjectCreationList,
    ) -> Arc<ObjectCreationList> {
        let _ = NameKeyGenerator::name_to_key(name.as_str());
        let handle = Arc::new(ocl);
        self.ocls.insert(name, handle.clone());
        handle
    }

    /// Get or create OCL by name
    pub fn get_or_create_ocl(&mut self, name: String) -> &mut ObjectCreationList {
        let _ = NameKeyGenerator::name_to_key(name.as_str());
        let entry = self
            .ocls
            .entry(name)
            .or_insert_with(|| Arc::new(ObjectCreationList::new()));
        Arc::make_mut(entry)
    }

    /// Get number of registered OCLs
    pub fn get_ocl_count(&self) -> usize {
        self.ocls.len()
    }
}

impl Default for ObjectCreationListStore {
    fn default() -> Self {
        Self::new()
    }
}

fn ocl_store_cell() -> game_engine::common::owned_lock::ProjectedRwLock<
    crate::system::engine_stores::WorldDefStores,
    Option<ObjectCreationListStore>,
> {
    crate::system::engine_stores::active_services().ocl_store()
}

/// Initialize the per-world store
pub fn init_object_creation_list_store() {
    let cell = ocl_store_cell();
    let mut store = cell.write();
    *store = Some(ObjectCreationListStore::new());
}

/// Compatibility: callers that expected a 'static guard should switch to the projected handle API.
pub fn get_object_creation_list_store() -> game_engine::common::owned_lock::ProjectedRwLock<
    crate::system::engine_stores::WorldDefStores,
    Option<ObjectCreationListStore>,
> {
    ocl_store_cell()
}

pub fn get_object_creation_list_store_mut() -> game_engine::common::owned_lock::ProjectedRwLock<
    crate::system::engine_stores::WorldDefStores,
    Option<ObjectCreationListStore>,
> {
    ocl_store_cell()
}

/// Adapt the authored data once for standalone object callbacks. The native
/// simulation reads the definitions directly from generals-sim.
fn bind_legacy_nuggets(
    authored: generals_sim::object_creation_list::ObjectCreationList,
) -> ObjectCreationList {
    use generals_sim::object_creation_list::ObjectCreationNugget as Authored;
    let mut list = ObjectCreationList::new();
    for nugget in authored.nuggets().iter().cloned() {
        let bound: Arc<dyn ObjectCreationNugget> = match nugget {
            Authored::Generic(data) => Arc::new(data),
            Authored::Attack(data) => Arc::new(data),
            Authored::FireWeapon(data) => Arc::new(data),
            Authored::ApplyRandomForce(data) => Arc::new(data),
            Authored::DeliverPayload(data) => Arc::new(data.map_data(|data| {
                data.bind_assets(
                    |name| crate::helpers::TheFXListStore::find_fx_list(&name),
                    |name| {
                        crate::weapon::with_weapon_store(|store| {
                            store.find_weapon_template(&name).cloned()
                        })
                        .ok()
                        .flatten()
                    },
                )
            })),
        };
        list.add_nugget(bound);
    }
    list
}

pub fn parse_object_creation_lists_from_str(
    content: &str,
) -> Result<Vec<(String, ObjectCreationList)>, String> {
    bind_legacy_lists(generals_sim::object_creation_list::parse_object_creation_lists_from_str(content))
}

fn bind_legacy_lists(
    parsed: Result<Vec<(String, generals_sim::object_creation_list::ObjectCreationList)>, String>,
) -> Result<Vec<(String, ObjectCreationList)>, String> {
    parsed.map(|lists| {
        lists
            .into_iter()
            .map(|(name, list)| (name, bind_legacy_nuggets(list)))
            .collect()
    })
}

/// Legacy publisher keeps its original global store adapter; private receivers
/// consume the exact same typed parser without publishing any active catalog.
pub fn load_object_creation_lists_from_str(content: &str) -> Result<usize, String> {
    let parsed = parse_object_creation_lists_from_str(content)?;
    if parsed.is_empty() {
        return Ok(0);
    }
    let services = crate::system::engine_stores::active_services();
    Ok(admit_object_creation_lists(&services, parsed, false))
}

fn load_object_creation_lists_into(
    services: &crate::system::engine_stores::WorldServices,
    content: &str,
    only_if_empty: bool,
) -> Result<usize, String> {
    let parsed = parse_object_creation_lists_from_str(content)?;
    if parsed.is_empty() {
        return Ok(0);
    }
    Ok(admit_object_creation_lists(services, parsed, only_if_empty))
}

fn admit_object_creation_lists(
    services: &crate::system::engine_stores::WorldServices,
    parsed: Vec<(String, ObjectCreationList)>,
    only_if_empty: bool,
) -> usize {

    let count_loaded = parsed.len();

    let ocl_lock = services.ocl_store();
    let mut store_guard = ocl_lock.write();
    if only_if_empty && store_guard.as_ref().is_some_and(|store| store.get_ocl_count() > 0) {
        return count_loaded;
    }
    let store = store_guard.get_or_insert_with(ObjectCreationListStore::new);

    for (name, ocl) in parsed {
        let nugget_clones: Vec<Arc<dyn ObjectCreationNugget>> = ocl.nuggets.to_vec();
        {
            let target_ocl = store.get_or_create_ocl(name);
            target_ocl.clear();
            for nugget in &nugget_clones {
                target_ocl.add_nugget(Arc::clone(nugget));
            }
        }
        for nugget in nugget_clones {
            store.nuggets.push(nugget);
        }
    }

    count_loaded
}

fn default_ocl_paths() -> Vec<PathBuf> {
    let workspace_retail = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        // GameLogic lives at GeneralsRust/Code/GameEngine/GameLogic.
        // Keep the retail source-data lookup independent of the executable's
        // current working directory so a Cargo launch from GeneralsRust does
        // not silently leave the global OCL store empty.
        .join("../../../..")
        .join("windows_game/extracted_big_files/INIZH/Data/INI/ObjectCreationList.ini");
    vec![
        PathBuf::from("Data/INI/ObjectCreationList.ini"),
        PathBuf::from("windows_game/extracted_big_files_v2/INI/ObjectCreationList.ini"),
        PathBuf::from("windows_game/extracted_big_files/INIZH/Data/INI/ObjectCreationList.ini"),
        workspace_retail,
    ]
}

fn ensure_default_object_creation_lists_loaded_in(
    services: &crate::system::engine_stores::WorldServices,
    paths: &[PathBuf],
) {
    services.ocl_defaults_initialized().get_or_init(|| {
        if services
            .ocl_store()
            .read()
            .as_ref()
            .is_some_and(|store| store.get_ocl_count() > 0)
        {
            return;
        }

        for path in paths {
            if !path.exists() {
                continue;
            }

            let loaded = fs::read_to_string(path)
                .map_err(|err| format!("Failed to read OCL file: {err}"))
                .and_then(|content| load_object_creation_lists_into(services, &content, true));
            match loaded {
                Ok(count) if count > 0 => {
                    log::info!(
                        "Loaded {} ObjectCreationList definitions from {}",
                        count,
                        path.display()
                    );
                    return;
                }
                Ok(_) => {}
                Err(err) => {
                    log::warn!(
                        "Failed to load OCL definitions from {}: {}",
                        path.display(),
                        err
                    );
                }
            }
        }

        // Also consult the engine FileSystem (which mounts INIZH.big and
        // GENERALS_ASSETS_DIR) so retail archive installs load all OCLs at boot.
        if let Some(common) = game_engine::common::common_services::try_common_services() {
            if let Ok(mut fs_guard) = common.application.file_system.lock() {
                for candidate in [
                    "Data\\INI\\ObjectCreationList.ini",
                    "Data/INI/ObjectCreationList.ini",
                    "Data\\INI\\Default\\ObjectCreationList.ini",
                    "Data/INI/Default/ObjectCreationList.ini",
                ] {
                    if let Some(mut file) = fs_guard.open_file(
                        candidate,
                        game_engine::common::system::file::FileAccess::READ,
                    ) {
                        let mut bytes = Vec::new();
                        let mut buf = [0u8; 8192];
                        loop {
                            match file.read(&mut buf) {
                                Ok(0) => break,
                                Ok(n) => bytes.extend_from_slice(&buf[..n]),
                                Err(_) => {
                                    bytes.clear();
                                    break;
                                }
                            }
                        }
                        if !bytes.is_empty() {
                            let content = String::from_utf8_lossy(&bytes);
                            if let Ok(count) = load_object_creation_lists_into(services, &content, true)
                                && count > 0
                            {
                                log::info!(
                                    "Loaded {} ObjectCreationList definitions from engine FileSystem ({})",
                                    count,
                                    candidate
                                );
                                return;
                            }
                        }
                    }
                }
            }
        }

        log::warn!("ObjectCreationList definitions could not be loaded from default paths");
    });
}

pub fn ensure_default_object_creation_lists_loaded() {
    let services = crate::system::engine_stores::active_services();
    if services.ocl_defaults_initialized().get().is_some() {
        return;
    }
    ensure_default_object_creation_lists_loaded_in(&services, &default_ocl_paths());
}

pub fn parse_object_creation_lists_from_ini(
    content: &str,
) -> Result<Vec<(String, ObjectCreationList)>, String> {
    bind_legacy_lists(generals_sim::object_creation_list::parse_object_creation_lists_from_ini(content))
}
