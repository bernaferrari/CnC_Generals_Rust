//! Fallback science transactions on the receiving game world.

use super::{GameLogic, Player};
use game_engine::common::rts::ScienceType;
use generals_sim::science::{FallbackScienceCatalog, normalize_science_name};
use std::sync::{Arc, RwLock};

impl GameLogic {
    fn with_fallback_science_catalog<R>(
        &self,
        read: impl FnOnce(FallbackScienceCatalog<'_>) -> R,
    ) -> R {
        let common = self.world_services.common();
        let ini = common.ini.science.read();
        let rts = common.ini.rts_science.read();
        let names = common
            .name_key_namespace
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        read(FallbackScienceCatalog::new(&ini, &rts, &names))
    }

    pub(super) fn fallback_science_grantable(&self, name: &str) -> bool {
        self.with_fallback_science_catalog(|catalog| catalog.is_grantable(name))
    }

    pub(super) fn fallback_science_id(&self, name: &str) -> Option<ScienceType> {
        self.with_fallback_science_catalog(|catalog| catalog.science_id(name))
            .or_else(|| {
                self.world_services
                    .common()
                    .name_key_namespace
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .key_for_name(name)
                    .map(|key| key as ScienceType)
            })
    }

    pub(crate) fn fallback_player_science_purchase_cost(
        &self,
        player: &Player,
        name: &str,
    ) -> Option<i32> {
        let canonical = normalize_science_name(name);
        self.fallback_science_purchase(player, &canonical)
            .map(|(cost, _)| cost)
    }

    fn fallback_science_purchase(
        &self,
        player: &Player,
        name: &str,
    ) -> Option<(i32, Option<ScienceType>)> {
        if player.is_science_disabled(name) || player.is_science_hidden(name) {
            return None;
        }
        let (cost, science) = self.with_fallback_science_catalog(|catalog| {
            let cost = catalog.purchase_cost(
                &player.unlocked_sciences,
                player.science_purchase_points,
                name,
            )?;
            Some((cost, catalog.science_id(name)))
        })?;
        let id = science.or_else(|| {
            self.world_services
                .common()
                .name_key_namespace
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .key_for_name(name)
                .map(|key| key as ScienceType)
        });
        if let Some(id) = id
            && let Some(legacy) = self.fallback_control_bar_player(player.id)
            && let Ok(legacy) = legacy.read()
            && (legacy.is_science_disabled(id) || legacy.is_science_hidden(id))
        {
            return None;
        }
        Some((cost, id))
    }

    pub(super) fn purchase_fallback_player_science(&mut self, id: u32, name: &str) -> bool {
        let Some((cost, science)) = self
            .players
            .get(&id)
            .and_then(|player| self.fallback_science_purchase(player, name))
        else {
            return false;
        };
        let Some(player) = self.players.get_mut(&id) else {
            return false;
        };
        player.science_purchase_points -= cost;
        let learned = player.unlock_science(name);
        player.academy_stats.record_generals_points_spent(cost);
        let points = player.science_purchase_points;
        if learned {
            self.project_fallback_purchase_to_control_bar(id, name, science, points);
        }
        learned
    }

    // The fallback ControlBar still reads the Core roster. Project inside the
    // receiving world, and never substitute a different local Player for id.
    fn fallback_control_bar_player(
        &self,
        id: u32,
    ) -> Option<Arc<RwLock<gamelogic::player::Player>>> {
        let roster = self.world_services.players().read().ok()?;
        roster
            .get_player(id as gamelogic::player::PlayerIndex)
            .cloned()
    }

    fn project_fallback_purchase_to_control_bar(
        &self,
        id: u32,
        name: &str,
        science: Option<ScienceType>,
        points: i32,
    ) {
        let science = science.unwrap_or_else(|| {
            self.world_services
                .common()
                .name_key_namespace
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .name_to_key(name) as ScienceType
        });
        let (legacy, local) = {
            let Ok(roster) = self.world_services.players().read() else {
                return;
            };
            let index = id as gamelogic::player::PlayerIndex;
            (
                roster.get_player(index).cloned(),
                roster.get_local_player_index() == index,
            )
        };
        let Some(legacy) = legacy else {
            return;
        };
        let Ok(mut legacy) = legacy.write() else {
            return;
        };
        legacy.add_science_impl_for_world(science, Some(&self.world_services), self.frame);
        legacy.project_native_science_purchase_points(
            points,
            local.then_some(self.world_services.as_ref()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_science_uses_receiving_catalog_under_peer_scope() {
        const NAME: &str = "SCIENCE_OwnerProbe";
        fn with_catalog(cost: i32, grantable: &str) -> super::super::GameLogic {
            let mut world = super::super::GameLogic::new();
            world.with_own_services(|| world.world_services.common().ini.rts_science.write()
                .apply_override_text(&format!(
                    "Science {NAME}\n SciencePurchasePointCost = {cost}\n IsGrantable = {grantable}\nEnd\n",
                ))
                .unwrap());
            let mut player = super::Player::new(1, super::super::Team::USA, "SameId", true);
            player.science_purchase_points = 3;
            world.players.insert(1, player);
            world
        }

        let mut owner = with_catalog(2, "Yes");
        let peer = with_catalog(4, "No");
        for world in [&owner, &peer] {
            let legacy = Arc::new(RwLock::new(gamelogic::player::Player::new(1)));
            let mut roster = world.world_services.players().write().unwrap();
            roster.add_player(legacy);
            roster.set_local_player_index(1);
        }
        peer.with_own_services(|| {
            assert!(owner.player_can_purchase_science(1, NAME));
            assert!(!peer.player_can_purchase_science(1, NAME));
            assert!(owner.attempt_player_science_purchase(1, NAME));
        });
        assert_eq!(owner.player_science_purchase_points(1), 1);
        assert_eq!(peer.player_science_purchase_points(1), 3);
        assert!(peer.player_unlocked_sciences(1).is_empty());

        let owner_core = owner
            .core_player_roster()
            .read()
            .unwrap()
            .get_player(1)
            .unwrap()
            .clone();
        let peer_core = peer
            .core_player_roster()
            .read()
            .unwrap()
            .get_player(1)
            .unwrap()
            .clone();
        let science = owner
            .with_fallback_science_catalog(|catalog| catalog.science_id(NAME))
            .unwrap();
        assert_eq!(owner_core.read().unwrap().get_science_purchase_points(), 1);
        assert!(owner_core.read().unwrap().has_science(science));
        assert!(!peer_core.read().unwrap().has_science(science));

        let mut owner = with_catalog(2, "Yes");
        let mut peer = with_catalog(4, "No");
        owner.with_own_services(|| assert!(!peer.grant_player_science(1, NAME)));
        peer.with_own_services(|| assert!(owner.grant_player_science(1, NAME)));
        assert_eq!(owner.player_unlocked_sciences(1), [NAME]);
        assert!(peer.player_unlocked_sciences(1).is_empty());
    }
}
