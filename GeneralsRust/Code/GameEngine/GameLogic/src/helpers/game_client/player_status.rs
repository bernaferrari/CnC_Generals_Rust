

/// Narrow observer-target state pinned to one admitted logic world.
///
/// The port carries only the frozen player index (`None` for no target); it
/// never lends the ControlBar, UI, roster, or backing `WorldServices` across
/// the client boundary.
#[derive(Clone)]
pub(crate) struct ClientObserverTargetPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientObserverTargetPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    pub(crate) fn observer_look_at(&self) -> Option<i32> {
        self.stores.client_visuals().observer_look_at()
    }

    pub(crate) fn set_observer_look_at(&self, target: Option<i32>) {
        self.stores.client_visuals().set_observer_look_at(target);
    }
}

/// Narrow observer audio view state pinned to one admitted logic world.
///
/// The port carries only frozen camera/listener inputs. It never lends the
/// receiving `View`, `GameClient`, or backing `WorldServices` across the
/// client boundary.
#[derive(Clone)]
pub(crate) struct ClientObserverAudioViewPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientObserverAudioViewPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    pub(crate) fn observer_audio_view(&self) -> Option<ObserverAudioViewState> {
        *self.stores.client_visuals().observer_audio_view.lock()
    }

    pub(crate) fn set_observer_audio_view(&self, state: ObserverAudioViewState) {
        *self.stores.client_visuals().observer_audio_view.lock() = Some(state);
    }
}

impl generals_presentation::client_ports::ClientObserverTargetStatePort
    for ClientObserverTargetPort
{
    fn observer_look_at(&self) -> Option<i32> {
        Self::observer_look_at(self)
    }

    fn set_observer_look_at(&self, target: Option<i32>) {
        Self::set_observer_look_at(self, target);
    }
}

impl generals_presentation::client_ports::ClientObserverAudioViewStatePort
    for ClientObserverAudioViewPort
{
    fn observer_audio_view(&self) -> Option<ObserverAudioViewState> {
        Self::observer_audio_view(self)
    }

    fn set_observer_audio_view(&self, state: ObserverAudioViewState) {
        Self::set_observer_audio_view(self, state);
    }
}
