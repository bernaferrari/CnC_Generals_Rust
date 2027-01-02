//! Effect lists that tell a test when a world plays them.
use crate::game_logic::GameLogic;
use game_engine::common::ini::ini_fx_list::{CameraShakeType, FXList, FXListStore, FXNugget};
use game_client::fx_list::FxObservation;
use generals_presentation::fx::HostFxObjectPose;
use glam::Vec3;
use std::sync::{Arc, mpsc};

/// The sound a list plays last. Only worlds with an observer recognize it.
const WITNESS: &str = "Observed:";

/// One visible effect list, as the world played it.
#[derive(Debug, Clone)]
pub(crate) struct PlayedFx {
    pub list: String,
    /// Where the list played, in the Z-up effect space.
    pub position: Option<Vec3>,
    /// The object it played on, unless it played at a position.
    pub object: Option<HostFxObjectPose>,
    pub source: Option<HostFxObjectPose>,
}

impl PlayedFx {
    /// Which of `lists` this is, by its constant name.
    pub fn named(&self, lists: &[&'static str]) -> &'static str {
        let list = lists.iter().find(|name| **name == self.list);
        list.unwrap_or_else(|| panic!("unexpected effect list {}", self.list))
    }

    /// The list and its source, for a list that must play on an object.
    pub fn on_object(&self, lists: &[&'static str]) -> (&'static str, Option<u32>) {
        assert!(self.object.is_some(), "{} must play on an object", self.list);
        (self.named(lists), self.source.map(|pose| pose.id))
    }
}

pub(crate) type FxObserver = Arc<dyn Fn(PlayedFx) + Send + Sync>;

/// Effect lists for any number of worlds that report to one receiver.
#[derive(Clone)]
pub(crate) struct ObservedFx {
    catalog: FXListStore,
    observer: FxObserver,
}

impl ObservedFx {
    pub fn new<T: Send + 'static>(
        event: impl Fn(PlayedFx) -> T + Send + Sync + 'static,
    ) -> (Self, mpsc::Receiver<T>) {
        let (sender, receiver) = mpsc::channel();
        let observer = Arc::new(move |played| sender.send(event(played)).unwrap());
        (Self { catalog: FXListStore::new(), observer }, receiver)
    }

    /// Report `list` after its own nuggets have played.
    pub fn watch(&mut self, mut list: FXList) {
        let name = format!("{WITNESS}{}", list.name.as_str()).into();
        list.add_nugget(FXNugget::Sound { name });
        self.catalog.add_fx_list(list);
    }

    pub fn watch_empty(&mut self, name: &str) {
        self.watch(FXList::new(name.into()));
    }

    pub fn watch_shake(&mut self, name: &str) {
        let mut list = FXList::new(name.into());
        list.add_nugget(FXNugget::ViewShake { shake_type: CameraShakeType::Normal });
        self.watch(list);
    }

    pub fn admit_to(&self, world: &mut GameLogic) {
        world.admit_fx_baseline(self.catalog.clone());
        world.view.session_view.fx.observer = Some(Arc::clone(&self.observer));
    }
}

/// Report a witness sound instead of playing it.
pub(super) fn observe(observer: Option<&FxObserver>, sound: &str, input: &FxObservation) -> bool {
    let (Some(observer), Some(list)) = (observer, sound.strip_prefix(WITNESS)) else {
        return false;
    };
    observer(PlayedFx {
        list: list.to_string(),
        position: input.primary,
        object: input.object,
        source: input.secondary_object,
    });
    true
}
