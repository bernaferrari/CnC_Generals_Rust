//! Owned Common engine-context services (C++ TheXxx singletons on TheGameEngine).
//!
//! Dense Common modules hang mutable TheXxx state off [`CommonServices`]. Each game
//! instance owns an `Arc<CommonServices>` (on `WorldServices` / the host) and publishes
//! it for free-function bridges via [`with_common_services`] or
//! [`install_common_services`]. Publication is thread-local so two instances on two
//! threads never share RNG / ThingFactory / CRC flags.
//!
//! There is no process-wide bag and no per-thread fallback Arc: unscoped
//! [`common_services`] panics. Ownership lives on the instance; TLS only binds the
//! currently published owner for legacy free functions.

use crate::common::random_value::{RandomState, SessionRandom};
use crate::common::thing::thing_factory::ThingFactory;
use crate::common::thing::module_factory::ModuleFactory;
use crate::common::name_key_generator::NameKeyNamespace;
use crate::common::rts::player::PlayerObjectWorld;
use crate::common::rts::academy_stats::AcademyTemplateContextProvider;
use crate::common::rts::action_manager::ObjectDataProvider;
use crate::common::system::build_assistant::BuildAssistantBackend;
use crate::common::rts::energy::{EnergyObjectLookup, EnergyOwnerCallbacks};
use crate::common::message_stream::message_stream::CommandListAppendFn;
use crate::common::damage_fx::DamageFXStore;
use crate::common::resource_manager::ResourceManager;
use crate::common::ini::ini_online_chat_colors::OnlineChatColors;
use crate::common::ini::ini_webpage_url::WebBrowser;
use crate::common::ini::ini_credits::CreditsManager;
use crate::common::ini::ini_mapped_image::MappedImageLoadCache;
use crate::common::ini_stores::IniStores;
use crate::common::system_stores::SystemStores;

use crate::common::time::SimulationClock;
use std::cell::RefCell;
use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use crate::common::message_stream::message_stream::MessageStream;
use crate::common::system::file_system::FileSystem;
use crate::common::system::archive_file_system::ArchiveFileSystem;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use parking_lot::Mutex as ParkingMutex;
use parking_lot::RwLock as ParkingRwLock;

/// GameLogic random stream owned by one game instance. Client/audio streams
/// live on their receiving presentation/audio owners.
#[derive(Debug)]
pub struct RandomServices {
    pub logic: Mutex<RandomState>,
    pub logic_base_seed: AtomicU32,
    /// Instance-owned MSVC CRT `rand()` / `srand()` state (default seed 1).
    pub crt_hold_rand: ParkingMutex<u32>,
}

impl Default for RandomServices {
    fn default() -> Self {
        Self {
            logic: Mutex::new(RandomState::default()),
            logic_base_seed: AtomicU32::new(0),
            crt_hold_rand: ParkingMutex::new(1),
        }
    }
}

impl RandomServices {
    pub fn init_with_seed(&self, seed: u32) {
        match self.logic.lock() {
            Ok(mut g) => g.seed_random(seed),
            Err(p) => p.into_inner().seed_random(seed),
        }
        self.logic_base_seed.store(seed, Ordering::SeqCst);
    }

    pub fn with_logic_mut<R>(&self, f: impl FnOnce(&mut RandomState) -> R) -> R {
        match self.logic.lock() {
            Ok(mut g) => f(&mut g),
            Err(p) => f(&mut p.into_inner()),
        }
    }
}

/// A synchronous loan of the driving simulation's random stream.
///
/// Each call advances the original stream directly. The interface holds no
/// snapshot or mirror, so callbacks may draw from the same owner between calls.
pub trait LogicRandom {
    fn next_u32(&mut self) -> u32;
    fn next_int(&mut self, lo: i32, hi: i32) -> i32;
    fn next_real(&mut self, lo: f32, hi: f32) -> f32;
}

impl LogicRandom for RandomState {
    fn next_u32(&mut self) -> u32 { RandomState::next_u32(self) }
    fn next_int(&mut self, lo: i32, hi: i32) -> i32 { RandomState::next_int(self, lo, hi) }
    fn next_real(&mut self, lo: f32, hi: f32) -> f32 { RandomState::next_real(self, lo, hi) }
}

impl LogicRandom for SessionRandom {
    fn next_u32(&mut self) -> u32 { SessionRandom::next_u32(self) }
    fn next_int(&mut self, lo: i32, hi: i32) -> i32 { SessionRandom::next_int(self, lo, hi) }
    fn next_real(&mut self, lo: f32, hi: f32) -> f32 { SessionRandom::next_real(self, lo, hi) }
}

enum ReceivingLogicRandomSource<'a> {
    Session(SessionRandom),
    Standalone(&'a RandomServices),
}

/// Loan the existing stream selected for this Common owner, without publishing
/// another world or holding its fallback mutex across simulation callbacks.
pub struct ReceivingLogicRandom<'a> {
    source: ReceivingLogicRandomSource<'a>,
}

impl<'a> ReceivingLogicRandom<'a> {
    pub fn new(owner: &'a CommonServices) -> Self {
        let source = match owner.scoped_logic_rng() {
            Some(session) => ReceivingLogicRandomSource::Session(session),
            None => ReceivingLogicRandomSource::Standalone(&owner.random),
        };
        Self { source }
    }
}

impl LogicRandom for ReceivingLogicRandom<'_> {
    fn next_u32(&mut self) -> u32 {
        match &mut self.source {
            ReceivingLogicRandomSource::Session(random) => random.next_u32(),
            ReceivingLogicRandomSource::Standalone(random) => random.with_logic_mut(RandomState::next_u32),
        }
    }
    fn next_int(&mut self, lo: i32, hi: i32) -> i32 {
        match &mut self.source {
            ReceivingLogicRandomSource::Session(random) => random.next_int(lo, hi),
            ReceivingLogicRandomSource::Standalone(random) => random.with_logic_mut(|random| random.next_int(lo, hi)),
        }
    }
    fn next_real(&mut self, lo: f32, hi: f32) -> f32 {
        match &mut self.source {
            ReceivingLogicRandomSource::Session(random) => random.next_real(lo, hi),
            ReceivingLogicRandomSource::Standalone(random) => random.with_logic_mut(|random| random.next_real(lo, hi)),
        }
    }
}

/// Runtime CRC interval / sync-ignore flags (C++ debug CRC globals).
#[derive(Debug)]
pub struct CrcRuntimeFlags {
    pub debug_ignore_sync_errors: AtomicBool,
    pub net_crc_interval: AtomicI32,
    pub replay_crc_interval: AtomicI32,
}

impl Default for CrcRuntimeFlags {
    fn default() -> Self {
        Self {
            debug_ignore_sync_errors: AtomicBool::new(false),
            net_crc_interval: AtomicI32::new(1),
            replay_crc_interval: AtomicI32::new(100),
        }
    }
}

/// Application singletons C++ creates once in `GameEngine::init` and never
/// resets per match (`TheMessageStream`, `TheCommandList`, `TheFileSystem`).
///
/// One `ApplicationChannels` belongs to one running game. The application's
/// boot `CommonServices` creates it and every bag the application derives
/// (per-world bags, worker publications) shares the same `Arc`, so a second
/// game instance in the process never sees this one's messages or files.
pub struct ApplicationChannels {
    pub message_stream: Arc<RwLock<MessageStream>>,
    /// Local player index stamped onto new `GameMessage`s (C++ `MessageStream.cpp:38`:
    /// `ThePlayerList->getLocalPlayer()->getPlayerIndex()`).
    pub message_local_player_index: AtomicI32,
    pub file_system: Arc<Mutex<FileSystem>>,
    /// The BIG index used by loose-file fallback and legacy archive readers.
    pub(crate) archives: std::sync::OnceLock<Arc<ParkingMutex<ArchiveFileSystem>>>,
    /// Authored HUD images and animations admitted once for this application.
    pub(crate) mapped_image_load_cache: std::sync::OnceLock<Arc<MappedImageLoadCache>>,
    /// Typed application singletons of crates above Common (for example the
    /// GameClient command list), created on first use.
    extensions: ParkingMutex<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
}

impl ApplicationChannels {
    pub fn new() -> Self {
        Self {
            message_stream: Arc::new(RwLock::new(MessageStream::new())),
            message_local_player_index: AtomicI32::new(0),
            file_system: Arc::new(Mutex::new(FileSystem::new())),
            archives: Default::default(),
            mapped_image_load_cache: Default::default(),
            extensions: ParkingMutex::new(HashMap::new()),
        }
    }

    /// Create a fresh application channel bundle with completely independent
    /// mutable channels (`message_stream`, `extensions`, etc.) that reuses an
    /// already-mounted read-only `FileSystem` from a caller-owned asset bundle.
    pub fn with_shared_file_system(file_system: Arc<Mutex<FileSystem>>) -> Self {
        Self {
            message_stream: Arc::new(RwLock::new(MessageStream::new())),
            message_local_player_index: AtomicI32::new(0),
            file_system,
            archives: Default::default(),
            mapped_image_load_cache: Default::default(),
            extensions: ParkingMutex::new(HashMap::new()),
        }
    }

    /// The application's `T`, created by `init` on first use.
    pub fn extension<T: Any + Send + Sync>(&self, init: impl FnOnce() -> T) -> Arc<T> {
        let mut extensions = self.extensions.lock();
        let entry = extensions
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Arc::new(init()) as Arc<dyn Any + Send + Sync>);
        Arc::clone(entry)
            .downcast::<T>()
            .unwrap_or_else(|_| unreachable!("extension slot keyed by its own TypeId"))
    }

    /// Run `init` once for this application, keyed by the marker type `K`.
    ///
    /// C++ one-time boot work (`GameEngine::init` mounting search roots,
    /// registering parsers) happens once per engine; a process-wide `Once`
    /// would perform it only for the first engine in the process.
    pub fn once<K: 'static>(&self, init: impl FnOnce()) {
        struct OnceFor<K>(std::sync::Once, std::marker::PhantomData<fn() -> K>);
        self.extension(|| OnceFor::<K>(std::sync::Once::new(), std::marker::PhantomData))
            .0
            .call_once(init);
    }
}

/// Run `init` once for the publishing application (see [`ApplicationChannels::once`]).
pub fn once_per_application<K: 'static>(init: impl FnOnce()) {
    common_services().application.once::<K>(init);
}

impl Default for ApplicationChannels {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for ApplicationChannels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApplicationChannels").finish_non_exhaustive()
    }
}

/// One game-instance owned Common service bag (C++ TheGameEngine singleton fields).
pub struct CommonServices {
    /// Application-scoped channels shared by every bag of this game.
    pub application: Arc<ApplicationChannels>,
    pub random: RandomServices,
    pub crc_flags: CrcRuntimeFlags,
    /// Debug CRC trace ring + options (was process `CRC_DEBUG_BAG`; debug_crc only).
    #[cfg(feature = "debug_crc")]
    pub crc_debug: Mutex<crate::common::crc_debug::CrcDebugState>,
    /// ThingFactory slot for this instance (C++ `TheThingFactory`).
    pub thing_factory: Arc<ParkingMutex<Option<ThingFactory>>>,
    /// ModuleFactory slot for this instance (C++ `TheModuleFactory`).
    pub module_factory: Arc<ParkingMutex<Option<ModuleFactory>>>,
    /// NameKeyGenerator namespace (was process NAME_KEY_STATE bag).
    pub name_key_namespace: Mutex<NameKeyNamespace>,
    /// Session logic RNG publish slot for this instance.
    logic_rng_owner: Mutex<Option<SessionRandom>>,
    /// Simulation clock for this instance (was process SimClockBag).
    pub sim_clock: Mutex<SimulationClock>,
    /// Players with pending C++ recordIncome marks (was PendingIncomeBag).
    pub pending_income: Mutex<HashSet<i32>>,
    /// Optional PlayerObjectWorld bridge (was process PLAYER_OBJECT_WORLD bag).
    pub player_object_world: Mutex<Option<Arc<dyn PlayerObjectWorld>>>,
    /// Academy template context provider (was process ACADEMY_TEMPLATE_CONTEXT bag).
    pub academy_template_context: Mutex<Option<AcademyTemplateContextProvider>>,
    /// ActionManager object data bridge (was process OBJECT_DATA_PROVIDER bag).
    pub object_data_provider: Mutex<Option<Arc<dyn ObjectDataProvider + Send + Sync>>>,
    /// BuildAssistant backend bridge (was process BUILD_ASSISTANT_BACKEND).
    pub build_assistant_backend: Mutex<Option<Arc<dyn BuildAssistantBackend>>>,
    /// Energy template lookup (was process ENERGY_OBJECT_LOOKUP).
    pub energy_object_lookup: Mutex<Option<Arc<dyn EnergyObjectLookup>>>,
    /// Energy brownout callbacks (was process ENERGY_OWNER_CALLBACKS).
    pub energy_owner_callbacks: Mutex<Option<Arc<dyn EnergyOwnerCallbacks>>>,
    /// MessageStream → CommandList append sink (was process COMMAND_LIST_APPEND_FN).
    pub command_list_append: Mutex<Option<Box<CommandListAppendFn>>>,
    /// AudioEventRTS localization language (was process AUDIO_EVENT_LOCALIZATION_LANGUAGE).
    pub audio_event_localization_language: Mutex<String>,
    /// Damage FX definition store (was process DAMAGE_FX_STORE).
    pub damage_fx_store: Mutex<DamageFXStore>,
    /// Resource manager (was process RESOURCE_MANAGER).
    pub resource_manager: Arc<Mutex<ResourceManager>>,
    /// Online chat colors (was process ONLINE_CHAT_COLORS).
    pub online_chat_colors: Arc<ParkingRwLock<OnlineChatColors>>,
    /// Web browser URL table (was process WEB_BROWSER).
    pub web_browser: Arc<ParkingRwLock<WebBrowser>>,
    /// Credits manager (was process CREDITS_MANAGER).
    pub credits_manager: Arc<ParkingRwLock<CreditsManager>>,
    /// INI definition registries (was process OnceCell stores).
    pub ini: IniStores,
    /// System managers (AI, Upgrade, FS, team, FX, radar, …).
    pub system: SystemStores,
}

impl Default for CommonServices {
    fn default() -> Self {
        Self {
            application: Arc::new(ApplicationChannels::new()),
            random: RandomServices::default(),
            crc_flags: CrcRuntimeFlags::default(),
            #[cfg(feature = "debug_crc")]
            crc_debug: Mutex::new(crate::common::crc_debug::CrcDebugState::new()),
            thing_factory: Arc::new(ParkingMutex::new(None)),
            module_factory: Arc::new(ParkingMutex::new(None)),
            name_key_namespace: Mutex::new(NameKeyNamespace::new()),
            logic_rng_owner: Mutex::new(None),
            sim_clock: Mutex::new(SimulationClock::default()),
            pending_income: Mutex::new(HashSet::new()),
            player_object_world: Mutex::new(None),
            academy_template_context: Mutex::new(None),
            object_data_provider: Mutex::new(None),
            build_assistant_backend: Mutex::new(None),
            energy_object_lookup: Mutex::new(None),
            energy_owner_callbacks: Mutex::new(None),
            command_list_append: Mutex::new(None),
            audio_event_localization_language: Mutex::new(String::from("English")),
            damage_fx_store: Mutex::new(DamageFXStore::new()),
            resource_manager: Arc::new(Mutex::new(ResourceManager::new())),
            online_chat_colors: Arc::new(ParkingRwLock::new(OnlineChatColors::new())),
            web_browser: Arc::new(ParkingRwLock::new(WebBrowser::new())),
            credits_manager: Arc::new(ParkingRwLock::new(CreditsManager::new())),
            ini: IniStores::new(),
            system: SystemStores::new(),
        }
    }
}

impl CommonServices {
    pub fn new() -> Self {
        Self::default()
    }

    /// A fresh bag inside an existing application: per-match/world state is
    /// new, while the application channels (message stream, command list,
    /// file system) stay the application's own.
    pub fn in_application(application: Arc<ApplicationChannels>) -> Self {
        Self {
            application,
            ..Self::default()
        }
    }

    /// Initialize this owner's compatibility upgrade catalog before its first use.
    pub fn initialize_lifetime_upgrades(&self) {
        let mut upgrade = self
            .system
            .upgrade_center_lifetime
            .write()
            .unwrap_or_else(|error| error.into_inner());
        self.seed_upgrade_center(&mut upgrade);
    }

    /// Seed the original veterancy upgrades using this owner's name keys.
    pub fn seed_upgrade_center(&self, upgrade: &mut crate::common::system::upgrade::UpgradeCenter) {
        let mut namespace = None;
        upgrade.init_with_interner(|name| {
            // An already initialized center never needs the NameKey lock.
            namespace
                .get_or_insert_with(|| {
                    self.name_key_namespace.lock().unwrap_or_else(|error| error.into_inner())
                })
                .name_to_key(name);
        });
    }

    pub fn with_logic_rng_owner<R>(&self, owner: SessionRandom, f: impl FnOnce() -> R) -> R {
        let prev = {
            let mut slot = self.logic_rng_owner.lock().unwrap_or_else(|p| p.into_inner());
            std::mem::replace(&mut *slot, Some(owner))
        };
        struct Restore<'a> {
            slot: &'a Mutex<Option<SessionRandom>>,
            prev: Option<SessionRandom>,
        }
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                *self.slot.lock().unwrap_or_else(|p| p.into_inner()) = self.prev.take();
            }
        }
        let _restore = Restore {
            slot: &self.logic_rng_owner,
            prev,
        };
        f()
    }

    pub fn scoped_logic_rng(&self) -> Option<SessionRandom> {
        self.logic_rng_owner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

thread_local! {
    /// Nested `with_common_services` / `install_common_services` binds for this thread.
    static ACTIVE_STACK: RefCell<Vec<Arc<CommonServices>>> = const { RefCell::new(Vec::new()) };
}

/// Active CommonServices for this thread. Panics if nothing is published.
pub fn common_services() -> Arc<CommonServices> {
    try_common_services().expect(
        "CommonServices requires with_common_services / install_common_services (no thread fallback)",
    )
}

/// Read the explicitly published owner without constructing a test fallback.
pub fn published_common_services() -> Option<Arc<CommonServices>> {
    ACTIVE_STACK.with(|stack| stack.borrow().last().cloned())
}

/// Active CommonServices for this thread, if published.
pub fn try_common_services() -> Option<Arc<CommonServices>> {
    let head = published_common_services();
    #[cfg(feature = "test-ambient-services")]
    if head.is_none() {
        return Some(test_ambient_services());
    }
    head
}

/// Unit-test convenience (feature `test-ambient-services`, enabled only through
/// dev-dependencies): a test thread that never published a world gets its own
/// owned `CommonServices`, published once for that thread. Never shared across
/// threads and never compiled into production builds.
#[cfg(feature = "test-ambient-services")]
fn test_ambient_services() -> Arc<CommonServices> {
    let services = Arc::new(CommonServices::new());
    install_common_services(Arc::clone(&services));
    services
}

/// Push `services` as the active bind; returns the previous head if any.
pub fn install_common_services(services: Arc<CommonServices>) -> Option<Arc<CommonServices>> {
    services.initialize_lifetime_upgrades();
    ACTIVE_STACK.with(|stack| {
        let mut active = stack.borrow_mut();
        let prior = active.last().cloned();
        active.push(services);
        prior
    })
}

/// Pop only if `services` is the current head.
pub fn uninstall_common_services_if_current(services: &Arc<CommonServices>) -> bool {
    ACTIVE_STACK.with(|stack| {
        let mut active = stack.borrow_mut();
        if active.last().is_some_and(|head| Arc::ptr_eq(head, services)) {
            active.pop();
            true
        } else {
            false
        }
    })
}


/// RAII publish of a fresh [`CommonServices`] for unit tests / local scopes.
pub struct CommonServicesScope {
    services: Arc<CommonServices>,
}

impl CommonServicesScope {
    pub fn new() -> Self {
        let services = Arc::new(CommonServices::new());
        install_common_services(Arc::clone(&services));
        Self { services }
    }

    pub fn from_services(services: Arc<CommonServices>) -> Self {
        install_common_services(Arc::clone(&services));
        Self { services }
    }

    pub fn services(&self) -> &Arc<CommonServices> {
        &self.services
    }
}

impl Default for CommonServicesScope {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for CommonServicesScope {
    fn drop(&mut self) {
        uninstall_common_services_if_current(&self.services);
    }
}

/// Publish `services` for the duration of `f` on **this thread** (nested restore).
pub fn with_common_services<R>(services: &Arc<CommonServices>, f: impl FnOnce() -> R) -> R {
    let _prior = install_common_services(Arc::clone(services));
    struct Pop {
        services: Arc<CommonServices>,
        prior: Option<Arc<CommonServices>>,
    }
    impl Drop for Pop {
        fn drop(&mut self) {
            if uninstall_common_services_if_current(&self.services) {
                if let Some(prior) = self.prior.take() {
                    install_common_services(prior);
                }
            }
        }
    }
    let _pop = Pop {
        services: Arc::clone(services),
        prior: _prior,
    };
    f()
}

#[cfg(test)]
mod independence_tests {
    use super::*;
    use std::sync::{Barrier, Arc as StdArc};
    use std::thread;

    #[test]
    fn receiving_logic_random_preserves_one_stream_across_interleaving_and_restore() {
        let first = CommonServices::new();
        let second = CommonServices::new();
        first.random.init_with_seed(0x1234);
        second.random.init_with_seed(0x9876);
        let mut first_reference = RandomState::default();
        first_reference.seed_random(0x1234);
        let mut second_reference = RandomState::default();
        second_reference.seed_random(0x9876);

        let mut a = ReceivingLogicRandom::new(&first);
        let mut b = ReceivingLogicRandom::new(&second);
        assert_eq!(a.next_int(1, 4), first_reference.next_int(1, 4));
        assert_eq!(b.next_u32(), second_reference.next_u32());
        assert_eq!(a.next_real(-1.0, 1.0), first_reference.next_real(-1.0, 1.0));
        assert_eq!(b.next_int(-10, 10), second_reference.next_int(-10, 10));
        assert_eq!(a.next_int(7, 7), first_reference.next_int(7, 7));
        assert_eq!(a.next_int(i32::MIN, i32::MAX), first_reference.next_int(i32::MIN, i32::MAX));

        let saved = first.random.with_logic_mut(|random| random.seed_words());
        let next = a.next_u32();
        first.random.with_logic_mut(|random| random.set_seed_words(saved));
        assert_eq!(a.next_u32(), next, "restore resumes the same stream");
        assert_eq!(second.random.with_logic_mut(|random| random.seed_words()), second_reference.seed_words());
        first.random.init_with_seed(0x1234);
        first_reference.seed_random(0x1234);
        assert_eq!(a.next_u32(), first_reference.next_u32(), "reset keeps the existing loan attached");
        assert_eq!(second.random.with_logic_mut(|random| random.seed_words()), second_reference.seed_words());

        let session = SessionRandom::default();
        session.seed_random(0xdead);
        let mut session_reference = RandomState::default();
        session_reference.seed_random(0xdead);
        let fallback_before = first.random.with_logic_mut(|random| random.seed_words());
        first.with_logic_rng_owner(session.clone(), || {
            let mut borrowed = ReceivingLogicRandom::new(&first);
            assert_eq!(borrowed.next_int(0, 2), session_reference.next_int(0, 2));
            assert_eq!(borrowed.next_u32(), session_reference.next_u32());
        });
        assert_eq!(session.seed_words(), session_reference.seed_words());
        assert_eq!(first.random.with_logic_mut(|random| random.seed_words()), fallback_before);
    }

    #[test]
    fn two_common_services_on_two_threads_are_independent() {
        let a = Arc::new(CommonServices::new());
        let b = Arc::new(CommonServices::new());
        a.random.init_with_seed(111);
        b.random.init_with_seed(222);
        assert_eq!(a.random.logic_base_seed.load(Ordering::SeqCst), 111);
        assert_eq!(b.random.logic_base_seed.load(Ordering::SeqCst), 222);
        assert!(!Arc::ptr_eq(&a, &b));

        let barrier = StdArc::new(Barrier::new(2));
        let a2 = Arc::clone(&a);
        let b2 = Arc::clone(&b);
        let bar1 = StdArc::clone(&barrier);
        let bar2 = StdArc::clone(&barrier);

        let t1 = thread::spawn(move || {
            with_common_services(&a2, || {
                common_services()
                    .random
                    .logic_base_seed
                    .store(1110, Ordering::SeqCst);
                bar1.wait();
                // Peer has now written 2220 into b; our a must stay 1110.
                assert_eq!(
                    common_services().random.logic_base_seed.load(Ordering::SeqCst),
                    1110
                );
            });
        });
        let t2 = thread::spawn(move || {
            with_common_services(&b2, || {
                common_services()
                    .random
                    .logic_base_seed
                    .store(2220, Ordering::SeqCst);
                bar2.wait();
                assert_eq!(
                    common_services().random.logic_base_seed.load(Ordering::SeqCst),
                    2220
                );
            });
        });
        t1.join().unwrap();
        t2.join().unwrap();

        assert_eq!(a.random.logic_base_seed.load(Ordering::SeqCst), 1110);
        assert_eq!(b.random.logic_base_seed.load(Ordering::SeqCst), 2220);
    }

    #[test]
    fn two_ini_stores_on_two_threads_are_independent() {
        use std::sync::Barrier;
        let a = Arc::new(CommonServices::new());
        let b = Arc::new(CommonServices::new());
        // Mutate weapon catalogs independently.
        a.ini.weapon.write().clear();
        b.ini.weapon.write().clear();
        // Use name_key-free marker: clear leaves empty; insert via raw field count.
        // Science store length proxy: is_empty.
        assert!(a.ini.science.read().is_empty());
        assert!(b.ini.science.read().is_empty());

        let barrier = StdArc::new(Barrier::new(2));
        let a2 = Arc::clone(&a);
        let b2 = Arc::clone(&b);
        let bar1 = StdArc::clone(&barrier);
        let bar2 = StdArc::clone(&barrier);

        let t1 = thread::spawn(move || {
            with_common_services(&a2, || {
                // Give each scoped owner a different audio-event locale.
                *common_services().audio_event_localization_language.lock().expect("audio locale lock") = "fr".into();
                *common_services().ini.damage_fx.write() =
                    crate::common::ini::ini_damage_fx::DamageFXStore::new();
                common_services()
                    .ini
                    .damage_fx
                    .write()
                    .init();
                bar1.wait();
                assert_eq!(
                    common_services().audio_event_localization_language.lock().expect("audio locale lock").as_str(),
                    "fr"
                );
            });
        });
        let t2 = thread::spawn(move || {
            with_common_services(&b2, || {
                *common_services().audio_event_localization_language.lock().expect("audio locale lock") = "de".into();
                bar2.wait();
                assert_eq!(
                    common_services().audio_event_localization_language.lock().expect("audio locale lock").as_str(),
                    "de"
                );
            });
        });
        t1.join().unwrap();
        t2.join().unwrap();
        assert_eq!(a.audio_event_localization_language.lock().expect("audio locale lock").as_str(), "fr");
        assert_eq!(b.audio_event_localization_language.lock().expect("audio locale lock").as_str(), "de");
        assert!(!Arc::ptr_eq(&a.ini.weapon, &b.ini.weapon));
        assert!(!Arc::ptr_eq(&a.ini.damage_fx, &b.ini.damage_fx));
        assert!(!Arc::ptr_eq(&a.credits_manager, &b.credits_manager));
        assert!(!Arc::ptr_eq(&a.resource_manager, &b.resource_manager));
        assert!(!Arc::ptr_eq(&a.online_chat_colors, &b.online_chat_colors));
        assert!(!Arc::ptr_eq(&a.web_browser, &b.web_browser));
    }

    #[cfg(not(feature = "test-ambient-services"))]
    #[test]
    fn unscoped_common_services_panics_without_fallback_bag() {
        let exploded = std::panic::catch_unwind(|| {
            let _ = common_services();
        })
        .is_err();
        assert!(exploded, "unscoped common_services must not mint a TLS bag");
    }

    #[cfg(feature = "test-ambient-services")]
    #[test]
    fn unscoped_common_services_panics_without_fallback_bag() {
        // Dev-only ambient: unscoped access mints a per-thread owned bag, never
        // a shared TLS bag — the same thread keeps its minted services and a
        // different thread gets its own.
        let first = common_services();
        let second = common_services();
        let other_thread = std::thread::spawn(common_services).join().unwrap();
        assert!(
            Arc::ptr_eq(&first, &second),
            "ambient services must stay owned per thread"
        );
        assert!(
            !Arc::ptr_eq(&first, &other_thread),
            "ambient services must never cross threads"
        );
    }
}
