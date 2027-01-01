/// Narrow local/observer player status input exposed to GameClient UI for one
/// admitted logic world.
///
/// The port returns plain frozen values rather than lending `Player` or the
/// roster across the client boundary. Lookup still follows the legacy order:
/// resolve the player handle in the world's roster, release that roster lock,
/// then read the player. No active-world roster is consulted when a player or
/// value is absent.
#[derive(Clone)]
pub struct ClientPlayerStatusPort {
    players: Arc<RwLock<crate::player::PlayerList>>,
}

impl ClientPlayerStatusPort {
    pub(crate) fn new(players: Arc<RwLock<crate::player::PlayerList>>) -> Self {
        Self { players }
    }

    fn player(
        &self,
        index: crate::player::PlayerIndex,
    ) -> Option<Arc<RwLock<crate::player::Player>>> {
        self.players
            .read()
            .ok()
            .and_then(|list| list.get_player(index).cloned())
    }

    fn local_player(&self) -> Option<Arc<RwLock<crate::player::Player>>> {
        self.players
            .read()
            .ok()
            .and_then(|list| list.get_local_player().cloned())
    }

    fn money_and_power(
        player: Option<Arc<RwLock<crate::player::Player>>>,
    ) -> Option<(i32, i32, i32)> {
        let player = player?;
        let player = player.read().ok()?;
        let energy = player.get_energy();
        Some((
            player.get_money().count_money() as i32,
            energy.production(),
            energy.consumption(),
        ))
    }

    /// Money plus produced/consumed power for an explicit observer target.
    pub fn player_money_and_power(
        &self,
        index: crate::player::PlayerIndex,
    ) -> Option<(i32, i32, i32)> {
        Self::money_and_power(self.player(index))
    }

    /// Money plus produced/consumed power for this world's local player.
    pub fn local_money_and_power(&self) -> Option<(i32, i32, i32)> {
        Self::money_and_power(self.local_player())
    }

    /// C++ local `Player::getSciencePurchasePoints` for UI flashing.
    pub fn local_science_purchase_points(&self) -> Option<i32> {
        self.local_player()?
            .read()
            .ok()
            .map(|player| player.get_science_purchase_points())
    }

    /// C++ local `Player::isPlayerObserver` for control-bar scheme selection.
    pub fn local_player_is_observer(&self) -> Option<bool> {
        self.local_player()?
            .read()
            .ok()
            .map(|player| player.is_player_observer())
    }

    /// C++ `ThePlayerList->getLocalPlayer()->getPlayerIndex()` input for UI
    /// visibility checks. The raw roster index is returned, including the
    /// legacy invalid sentinel, so callers preserve the original comparison.
    pub fn local_player_index(&self) -> Option<crate::player::PlayerIndex> {
        self.players
            .read()
            .ok()
            .map(|list| list.get_local_player_index())
    }

    /// Player indicator color for an explicit roster index in this world.
    pub fn player_color(&self, index: crate::player::PlayerIndex) -> Option<Color> {
        self.player(index)?
            .read()
            .ok()
            .map(|player| player.get_player_color())
    }

    /// Local player indicator color, selecting the night color exactly where
    /// the legacy caller did.
    pub fn local_indicator_color(&self, night: bool) -> Option<Color> {
        self.local_player()?.read().ok().map(|player| {
            if night {
                player.get_player_night_color()
            } else {
                player.get_player_color()
            }
        })
    }
}

/// Narrow observer-target state pinned to one admitted logic world.
///
/// The port carries only the frozen player index (`None` for no target); it
/// never lends the ControlBar, UI, roster, or backing `WorldServices` across
/// the client boundary.
#[derive(Clone)]
pub struct ClientObserverTargetPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientObserverTargetPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    pub fn observer_look_at(&self) -> Option<i32> {
        self.stores.client_visuals().observer_look_at()
    }

    pub fn set_observer_look_at(&self, target: Option<i32>) {
        self.stores.client_visuals().set_observer_look_at(target);
    }
}

/// Narrow observer audio view state pinned to one admitted logic world.
///
/// The port carries only frozen camera/listener inputs. It never lends the
/// receiving `View`, `GameClient`, or backing `WorldServices` across the
/// client boundary.
#[derive(Clone)]
pub struct ClientObserverAudioViewPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientObserverAudioViewPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    pub fn observer_audio_view(&self) -> Option<ObserverAudioViewState> {
        *self.stores.client_visuals().observer_audio_view.lock()
    }

    pub fn set_observer_audio_view(&self, state: ObserverAudioViewState) {
        *self.stores.client_visuals().observer_audio_view.lock() = Some(state);
    }
}

impl generals_presentation::client_ports::ClientPlayerStatusQueryPort for ClientPlayerStatusPort {
    fn player_money_and_power(
        &self,
        index: crate::player::PlayerIndex,
    ) -> Option<(i32, i32, i32)> {
        Self::player_money_and_power(self, index)
    }

    fn local_money_and_power(&self) -> Option<(i32, i32, i32)> {
        Self::local_money_and_power(self)
    }

    fn local_science_purchase_points(&self) -> Option<i32> {
        Self::local_science_purchase_points(self)
    }

    fn local_player_is_observer(&self) -> Option<bool> {
        Self::local_player_is_observer(self)
    }

    fn local_player_index(&self) -> Option<crate::player::PlayerIndex> {
        Self::local_player_index(self)
    }

    fn player_color(&self, index: crate::player::PlayerIndex) -> Option<Color> {
        Self::player_color(self, index)
    }

    fn local_indicator_color(&self, night: bool) -> Option<Color> {
        Self::local_indicator_color(self, night)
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
