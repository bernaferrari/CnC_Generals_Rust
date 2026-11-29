// World-bound and compatibility host adapters for the sim-owned team catalog.

/// Team catalog port bound to one explicit world. Main passes this adapter at
/// map admission/reset boundaries instead of letting definition parsing select
/// the process-active terrain or player list.
pub struct WorldTeamCatalogHost<'a> {
    world: &'a crate::system::engine_stores::WorldServices,
}

impl<'a> WorldTeamCatalogHost<'a> {
    pub fn new(world: &'a crate::system::engine_stores::WorldServices) -> Self {
        Self { world }
    }
}

/// Compatibility adapter for legacy Core call sites that still execute inside
/// a published world scope. New production callers should use the explicit
/// world-bound adapter above.
struct CompatibilityTeamCatalogHost;

fn waypoint_home_in_terrain(
    terrain: &crate::terrain::TerrainLogic,
    name: &str,
) -> Option<Coord3D> {
    let mut current = terrain.get_first_waypoint();
    let mut found = None;
    while let Some(way) = current {
        if way.get_name().as_str() == name {
            found = Some(*way.get_location());
        }
        current = way.get_next();
    }
    found
}

fn owning_player_in_list(
    players: &crate::player::PlayerList,
    owner_name: &str,
) -> Option<Arc<RwLock<crate::player::Player>>> {
    if owner_name.is_empty() {
        players.get_neutral_player()
    } else {
        players
            .find_player_by_name(owner_name)
            .or_else(|| players.get_neutral_player())
    }
}

fn owning_player_index(
    players: &Arc<RwLock<crate::player::PlayerList>>,
    owner_name: &str,
) -> Option<u32> {
    let player = players.read().ok().and_then(|players| {
        owning_player_in_list(&players, owner_name)
    })?;
    player
        .read()
        .ok()
        .map(|player| player.get_player_index() as u32)
}

fn bind_prototype_in_list(
    players: &Arc<RwLock<crate::player::PlayerList>>,
    prototype: &Arc<TeamPrototype>,
) -> Option<u32> {
    let player = players.read().ok().and_then(|players| {
        owning_player_in_list(&players, prototype.get_owner_name().as_str())
    })?;
    let owner_id = match player.read() {
        Ok(player) => player.get_player_index() as u32,
        Err(error) => error.into_inner().get_player_index() as u32,
    };
    if let Ok(mut player_guard) = player.write() {
        player_guard.add_team_to_list(Arc::clone(prototype));
    }
    Some(owner_id)
}

fn unlink_prototype_in_list(
    players: &Arc<RwLock<crate::player::PlayerList>>,
    prototype: &Arc<TeamPrototype>,
) {
    let Some(player) = players.read().ok().and_then(|players| {
        owning_player_in_list(&players, prototype.get_owner_name().as_str())
    }) else {
        return;
    };
    if let Ok(mut player_guard) = player.write() {
        player_guard.remove_team_from_list(prototype);
    }
}

impl generals_sim::team_catalog::TeamCatalogHost for WorldTeamCatalogHost<'_> {
    fn team_home_waypoint_location(&mut self, waypoint_name: &str) -> Option<Coord3D> {
        self.world
            .terrain()
            .read()
            .ok()
            .and_then(|terrain| waypoint_home_in_terrain(&terrain, waypoint_name))
    }

    fn bind_prototype_to_owning_player(&mut self, prototype: &Arc<TeamPrototype>) -> Option<u32> {
        bind_prototype_in_list(self.world.players(), prototype)
    }

    fn unlink_prototype_from_owning_player(&mut self, prototype: &Arc<TeamPrototype>) {
        unlink_prototype_in_list(self.world.players(), prototype);
    }

    fn controller_for_prototype_owner(&mut self, owner_name: &str) -> Option<u32> {
        owning_player_index(self.world.players(), owner_name)
    }
}

impl generals_sim::team_catalog::TeamCatalogHost for CompatibilityTeamCatalogHost {
    fn team_home_waypoint_location(&mut self, waypoint_name: &str) -> Option<Coord3D> {
        crate::terrain::get_terrain_logic()
            .read()
            .ok()
            .and_then(|terrain| waypoint_home_in_terrain(&terrain, waypoint_name))
    }

    fn bind_prototype_to_owning_player(&mut self, prototype: &Arc<TeamPrototype>) -> Option<u32> {
        crate::player::try_player_list()
            .and_then(|players| bind_prototype_in_list(&players, prototype))
    }

    fn unlink_prototype_from_owning_player(&mut self, prototype: &Arc<TeamPrototype>) {
        if let Some(players) = crate::player::try_player_list() {
            unlink_prototype_in_list(&players, prototype);
        }
    }

    fn controller_for_prototype_owner(&mut self, owner_name: &str) -> Option<u32> {
        crate::player::try_player_list()
            .and_then(|players| owning_player_index(&players, owner_name))
    }
}
