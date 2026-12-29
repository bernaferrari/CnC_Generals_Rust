//! Ordered, exclusive hotkey squads on the receiving world’s player roster.
use super::super::*;
use game_engine::common::fast_hash::FxHashSet;

impl GameLogic {
    pub fn player_hotkey_squad_ids(&self, player_id: u32, slot: u8) -> Vec<ObjectId> {
        self.get_player(player_id)
            .and_then(|player| player.hotkey_squad(slot))
            .unwrap_or_default()
            .to_vec()
    }

    fn owns_squad_member(&self, player: u32, id: ObjectId) -> bool {
        self.host_object(id).is_some_and(|unit| self.object_owned_by_player(unit, player))
    }

    /// A group can lose a member after the key press. An explicit empty
    /// assignment clears the group. Losing the entire assignment must not.
    fn squad_assignment(&self, player: u32, ids: &[ObjectId]) -> Option<Vec<ObjectId>> {
        let members: Vec<_> = ids.iter().copied()
            .filter(|&id| self.owns_squad_member(player, id))
            .collect();
        (ids.is_empty() || !members.is_empty()).then_some(members)
    }

    /// Include assignments already admitted this frame, so a quick recall,
    /// Shift-add or reinforcement sees the same squad as the command queue.
    pub(crate) fn pending_hotkey_squad(&self, player_id: u32, slot: u8) -> Option<Vec<ObjectId>> {
        use crate::command_system::CommandType;
        let mut members = self.get_player(player_id)?.hotkey_squad(slot)?.to_vec();
        for command in &self.command_queue {
            let CommandType::CreateTeamSlot { slot: assigned, units } = &command.command_type else {
                continue;
            };
            if command.player_id != player_id || *assigned as usize >= Player::HOTKEY_SQUAD_COUNT
                || crate::command_executor::pending_command_player(self, command).is_none()
            {
                continue;
            }
            if *assigned == slot {
                if let Some(new) = self.squad_assignment(player_id, units) {
                    members = new;
                }
            } else if !members.is_empty() {
                // An assignment to another slot takes these members away.
                let moved: FxHashSet<_> = units.iter().copied().collect();
                members.retain(|id| !moved.contains(id));
            }
        }
        let mut seen = FxHashSet::default();
        members.retain(|&id| self.owns_squad_member(player_id, id) && seen.insert(id));
        Some(members)
    }

    /// Preview a Modern reinforcement without changing the player's squads
    /// or selection. The caller queues an ordinary CREATE_TEAM, so recording,
    /// exclusive membership and playback use the original command path.
    pub(crate) fn reinforced_hotkey_squad(
        &self,
        player_id: u32,
        slot: u8,
        additions: &[ObjectId],
    ) -> Option<Vec<ObjectId>> {
        if additions.is_empty() {
            return None;
        }
        let mut members = self.pending_hotkey_squad(player_id, slot)?;
        let mut seen: FxHashSet<_> = members.iter().copied().collect();
        let before = members.len();
        members.extend(additions.iter().copied()
            .filter(|&id| self.owns_squad_member(player_id, id) && seen.insert(id)));
        (members.len() != before).then_some(members)
    }

    pub(crate) fn replace_player_hotkey_squads(
        &mut self,
        player_id: u32,
        squads: [Vec<ObjectId>; 10],
    ) {
        if let Some(player) = self.get_player_mut(player_id) {
            player.replace_hotkey_squads(squads);
        }
    }

    /// Apply C++ `Player::processCreateTeamGameMessage` to this world's
    /// receiving player and object roster.
    pub fn process_player_create_team(&mut self, player_id: u32, slot: u8, ids: &[ObjectId]) {
        if let Some(members) = self.squad_assignment(player_id, ids)
            && let Some(player) = self.get_player_mut(player_id)
        {
            player.create_hotkey_squad(slot, members);
        }
    }

    /// Remove lost or captured members. A temporarily masked member stays
    /// in the group, but cannot be selected until it becomes visible.
    pub(crate) fn live_player_hotkey_squad_ids(
        &mut self,
        player_id: u32,
        slot: u8,
    ) -> Option<Vec<ObjectId>> {
        let mut members = self.get_player(player_id)?.hotkey_squad(slot)?.to_vec();
        let mut live = Vec::with_capacity(members.len());
        let mut seen = FxHashSet::default();
        members.retain(|&id| {
            let Some(unit) = self.host_object(id) else { return false };
            if !self.object_owned_by_player(unit, player_id) || !seen.insert(id) {
                return false;
            }
            if unit.is_selectable() {
                live.push(id);
            }
            true
        });
        self.get_player_mut(player_id)?.hotkey_squads[slot as usize] = members;
        Some(live)
    }

    /// Team commands change the Player list directly. Keep the local drawable
    /// bits in step too, or clearing the next selection resurrects highlights
    /// and orders from before the recall. Remote squads never own this UI.
    fn reflect_local_squad_drawables(&mut self, player_id: u32, live: &[ObjectId], replace: bool) {
        if !self.is_local_selection_player(player_id) {
            return;
        }
        if replace {
            let retained: std::collections::HashSet<_> = live.iter().copied().collect();
            for previous in self.selection.selected_objects.clone() {
                if !retained.contains(&previous) {
                    if let Some(object) = self.objects.get_mut(&previous) {
                        object.deselect();
                    }
                    self.admit_local_drawable_deselected(previous);
                }
            }
        }
        for &id in live {
            if let Some(object) = self.objects.get_mut(&id) {
                object.select();
                self.admit_local_drawable_selected(id);
            }
        }
    }

    /// Apply C++ `Player::processSelectTeamGameMessage` to this receiver.
    pub fn process_player_select_team(&mut self, player_id: u32, slot: u8) -> bool {
        let Some(live) = self.live_player_hotkey_squad_ids(player_id, slot) else {
            return false;
        };
        self.reflect_local_squad_drawables(player_id, &live, true);
        let live: std::collections::HashSet<_> = live.into_iter().collect();
        self.get_player_mut(player_id)
            .is_some_and(|player| player.select_hotkey_squad(slot, |id| live.contains(&id)))
    }

    /// Apply C++ `Player::processAddTeamGameMessage` to this receiver.
    pub fn process_player_add_team(&mut self, player_id: u32, slot: u8) -> bool {
        let Some(live) = self.live_player_hotkey_squad_ids(player_id, slot) else {
            return false;
        };
        self.reflect_local_squad_drawables(player_id, &live, false);
        let live: std::collections::HashSet<_> = live.into_iter().collect();
        self.get_player_mut(player_id).is_some_and(|player| {
            player.add_hotkey_squad_to_selection(slot, |id| live.contains(&id))
        })
    }
}

#[cfg(test)]
#[test]
fn same_id_sessions_keep_replay_squads_and_empty_selection_through_snapshot_restore() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "same_id_sessions_keep_replay_squads_and_empty_selection_through_snapshot_restore",
        || {
            use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

            fn roster(name: &str, count: usize) -> (GameLogic, Vec<ObjectId>) {
                let mut logic = GameLogic::new();
                let mut template = ThingTemplate::new("HotkeySquadProbe");
                template
                    .set_health(100.0)
                    .add_kind_of(KindOf::Infantry)
                    .add_kind_of(KindOf::Selectable);
                logic.definitions.templates.insert(template.name.clone(), template);
                logic.add_player(Player::new(0, Team::USA, name, true));
                let ids = (0..count)
                    .map(|n| {
                        logic
                            .create_object_for_player(
                                "HotkeySquadProbe",
                                0,
                                glam::Vec3::new(n as f32 * 10.0, 0.0, 0.0),
                            )
                            .expect("owned roster object")
                    })
                    .collect();
                (logic, ids)
            }

            let (mut owner, owner_ids) = roster("Owner", 1);
            let (mut peer, peer_ids) = roster("Peer", 2);
            assert_eq!(owner_ids[0], peer_ids[0], "world-local IDs may collide");

            owner.process_player_create_team(0, 3, &owner_ids);
            peer.process_player_create_team(0, 3, &peer_ids);
            assert!(owner.process_player_select_team(0, 3));
            assert!(peer.process_player_select_team(0, 3));
            assert_eq!(owner.player_selected_objects(0), owner_ids);
            assert_eq!(peer.player_selected_objects(0), peer_ids);
            assert_eq!(owner.player_hotkey_squad_ids(0, 3), owner_ids);
            assert_eq!(peer.player_hotkey_squad_ids(0, 3), peer_ids);

            // An always-present empty slot clears only its receiving Player.
            assert!(owner.process_player_select_team(0, 9));
            assert_eq!(owner.player_selected_objects(0), Vec::<ObjectId>::new());
            assert_eq!(peer.player_selected_objects(0), peer_ids);

            let builder = crate::save_load::snapshot::SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&owner).unwrap();
            let mut restored = GameLogic::new();
            let mut template = ThingTemplate::new("HotkeySquadProbe");
            template
                .set_health(100.0)
                .add_kind_of(KindOf::Infantry)
                .add_kind_of(KindOf::Selectable);
            restored.definitions.templates.insert(template.name.clone(), template);
            restored.add_player(Player::new(0, Team::USA, "Owner", true));
            builder
                .restore_from_snapshot(&snapshot, &mut restored)
                .unwrap();

            assert_eq!(restored.player_selected_objects(0), Vec::<ObjectId>::new());
            assert_eq!(restored.player_hotkey_squad_ids(0, 3), owner_ids);
            assert_eq!(peer.player_hotkey_squad_ids(0, 3), peer_ids);
            assert_eq!(peer.player_selected_objects(0), peer_ids);
        },
    );
}

#[cfg(test)]
mod reinforcement_tests {
    use super::*;
    use crate::command_system::{CommandType, GameCommand, ModifierKeys};

    #[test]
    fn squad_recall_replaces_local_highlights_and_never_resurrects_the_previous_selection() {
        use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;

        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        world.add_player(Player::new(1, Team::USA, "Peer", false));
        let mut template = ThingTemplate::new("GroupSelectionProbe");
        template.set_health(100.0).add_kind_of(KindOf::Selectable);
        world.definitions.templates.insert(template.name.clone(), template);
        let [first, second, other] = [0, 0, 1].map(|owner| {
            world.create_object_for_player("GroupSelectionProbe", owner, glam::Vec3::ZERO).unwrap()
        });
        world.process_player_create_team(0, 1, &[first]);
        world.process_player_create_team(0, 2, &[second]);
        world.process_player_create_team(1, 1, &[other]);
        world.select_objects_no_sound(0, vec![second]);
        assert!(world.process_player_select_team(0, 1));
        assert!(world.process_player_select_team(1, 1));
        assert!(world.host_object(first).unwrap().status.selected);
        assert!(!world.host_object(second).unwrap().status.selected);
        assert!(!world.host_object(other).unwrap().status.selected);
        assert!(world.process_player_add_team(0, 2));
        assert!(world.host_object(second).unwrap().status.selected);
        assert!(world.process_player_select_team(0, 1));
        world.select_objects_no_sound(0, vec![]);
        let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        assert!(crate::game_logic::host_ui_selected_ids_from_state(Some(&frame), &[], None).is_empty());
        assert_eq!(world.player_selected_objects(1), vec![other]);
    }

    #[test]
    fn queued_squads_and_recall_ignore_capture_and_repeated_members_without_losing_the_lead() {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        world.add_player(Player::new(1, Team::USA, "Other", false));
        let mut template = ThingTemplate::new("TeamMember");
        template.set_health(100.).add_kind_of(KindOf::Selectable);
        world.definitions.templates.insert(template.name.clone(), template);
        let [a, b, c, taken] = [0; 4].map(|owner| {
            world.create_object_for_player("TeamMember", owner, glam::Vec3::ZERO).unwrap()
        });
        world.process_player_create_team(0, 2, &[taken, a, b]);
        let assign = |slot, units| GameCommand {
            command_type: CommandType::CreateTeamSlot { slot, units },
            player_id: 0,
            command_id: 0,
            timestamp: std::time::UNIX_EPOCH,
            selected_units: Vec::new(),
            modifier_keys: ModifierKeys::default(),
        };
        world.queue_command(assign(1, vec![b, c, b, taken]));
        world.queue_command(assign(2, vec![taken]));
        world.host_object_mut(taken).unwrap().owner_player_id = Some(1);
        assert_eq!(world.pending_hotkey_squad(0, 1), Some(vec![b, c]));
        assert_eq!(world.pending_hotkey_squad(0, 2), Some(vec![a]));
        world.process_commands();
        assert_eq!(world.player_hotkey_squad_ids(0, 1), vec![b, c]);
        assert!(world.process_player_select_team(0, 2));
        for _ in 0..2 {
            assert!(world.process_player_add_team(0, 1));
        }
        assert_eq!(world.player_selected_objects(0), vec![a, b, c]);
        assert_eq!(world.player_hotkey_squad_ids(0, 2), vec![a]);
        world.process_player_create_team(0, 2, &[]);
        assert!(world.player_hotkey_squad_ids(0, 2).is_empty());
    }

    #[test]
    fn modern_reinforcement_preserves_order_and_pending_exclusive_assignments() {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        let mut template = ThingTemplate::new("Reinforcement");
        template.set_health(100.);
        world.definitions.templates.insert(template.name.clone(), template);
        let [a, b, c, d] = [0; 4].map(|owner| {
            world.create_object_for_player("Reinforcement", owner, glam::Vec3::ZERO).unwrap()
        });
        world.process_player_create_team(0, 0, &[a, b]);
        assert_eq!(world.reinforced_hotkey_squad(0, 0, &[]), None);
        assert_eq!(world.reinforced_hotkey_squad(0, 0, &[b]), None);
        assert_eq!(
            world.reinforced_hotkey_squad(0, 0, &[b, c, c]),
            Some(vec![a, b, c])
        );

        let assign = |player_id, slot, units| GameCommand {
            command_type: CommandType::CreateTeamSlot { slot, units },
            player_id,
            command_id: 0,
            timestamp: std::time::UNIX_EPOCH,
            selected_units: Vec::new(),
            modifier_keys: ModifierKeys::default(),
        };
        world.command_queue.push_back(assign(0, 0, vec![c, b]));
        world.command_queue.push_back(assign(0, 9, vec![b]));
        world.command_queue.push_back(assign(1, 0, vec![a]));
        assert_eq!(world.pending_hotkey_squad(0, 0), Some(vec![c]));
        assert_eq!(world.pending_hotkey_squad(0, 9), Some(vec![b]));
        assert_eq!(world.reinforced_hotkey_squad(0, 0, &[d]), Some(vec![c, d]));
        assert_eq!(world.reinforced_hotkey_squad(0, 9, &[c, b]), Some(vec![b, c]));
        assert_eq!(world.player_hotkey_squad_ids(0, 0), vec![a, b]);
        assert_eq!(world.command_queue.len(), 3);
    }
}
