//! Select a single builder and site before admitting a resume order.
//! A group order reserves every actor in the planning UI, even though
//! construction accepts only one builder.

use super::{can_edit_actor, idle_worker_query, modern_local_focus_target, pending_orders};
use crate::cnc_game_engine::modern_orders::PlannedOrders;
use crate::command_system::CommandType;
use crate::game_logic::{GameLogic, KindOf, ObjectId};
use crate::presentation_frame::{PresentationFrame, RenderableObject};
use game_engine::common::fast_hash::FxHashSet;
use glam::Vec3;

pub(super) fn classic(
    frame: &PresentationFrame,
    selected: &[ObjectId],
) -> Option<(ObjectId, Vec<ObjectId>)> {
    let local = |o: &RenderableObject| frame.is_owned_by_local(o) && !o.destroyed;
    let target = selected
        .iter()
        .copied()
        .find(|&id| {
            frame
                .objects
                .matching(id, |o| local(o) && o.construction.under_construction && !o.construction.sold)
                .is_some()
        })
        .or_else(|| {
            frame
                .own_selectable_ids(|o| o.construction.under_construction)
                .into_iter()
                .next()
        })?;
    let mut builders: Vec<_> = selected
        .iter()
        .copied()
        .filter(|&id| {
            frame
                .objects
                .matching(id, |o| {
                    local(o) && o.is_builder()
                })
                .is_some()
        })
        .collect();
    if builders.is_empty() {
        builders = frame.own_selectable_ids(|o| {
            o.is_builder()
                && !o.selection.idle_worker_removed
                && o.orders.move_destination.is_none()
                && o.orders.attack_target.is_none()
                && !o.construction.under_construction
                && o.orders.ai_state_ordinal == 0
        });
    }
    (!builders.is_empty()).then_some((target, builders))
}

fn nearest<'a>(
    rows: impl Iterator<Item = &'a RenderableObject>,
    point: Vec3,
) -> Option<&'a RenderableObject> {
    let distance = |row: &RenderableObject| (row.position - point).with_y(0.0).length_squared();
    rows.min_by(|a, b| distance(a).total_cmp(&distance(b)).then(a.id.cmp(&b.id)))
}

/// With a site selected, find an idle builder near the site. With a builder
/// selected, look for a resumable site near that builder. Explicit choices
/// never silently redirect to another site or another player's actor.
pub(super) fn modern(
    frame: &PresentationFrame,
    selected: &[ObjectId],
    world: &GameLogic,
    plans: &PlannedOrders,
    camera_target: Vec3,
) -> Option<(ObjectId, ObjectId)> {
    let player = frame.local.player_id;
    let is_site = |o: &RenderableObject| o.is_structure && o.construction.under_construction;
    let is_builder =
        |o: &RenderableObject| o.is_mobile && o.has_kind(KindOf::Dozer);
    let usable = |o: &RenderableObject| {
        modern_local_focus_target(frame, o) && can_edit_actor(world, Some(frame), player, o.id)
    };
    let picked = || selected.iter().filter_map(|&id| frame.objects.by_id(id));
    let site = picked().find(|o| is_site(o));
    let explicit = picked().any(&is_builder);
    if !selected.is_empty() && site.is_none() && !explicit {
        return None;
    }

    let reserved: FxHashSet<_> = pending_orders(Some(world), plans, player)
        .filter_map(|command| match command.command_type {
            CommandType::ResumeConstruction { target_id } => Some(target_id),
            _ => None,
        })
        .collect();
    let eligible = |o: &RenderableObject| is_site(o) && !reserved.contains(&o.id) && usable(o);
    if site.is_some_and(|o| !eligible(o)) {
        return None;
    }
    let accepts = |builder: &RenderableObject, site: &RenderableObject| {
        world.can_resume_construction_of(builder.id, site.id)
    };
    let anchor = site.map_or(camera_target, |o| o.position);
    let builder = if explicit {
        // A deliberate selection can retask a moving dozer, unlike automatic pickup.
        nearest(
            picked().filter(|o| {
                is_builder(o) && !o.disables.disabled && usable(o) && site.is_none_or(|s| accepts(o, s))
            }),
            anchor,
        )
    } else {
        let idle = idle_worker_query(frame, true, Some(world), plans);
        nearest(
            frame.objects.iter().filter(|o| {
                is_builder(o) && idle(o).is_some() && site.is_none_or(|s| accepts(o, s))
            }),
            anchor,
        )
    }?;
    let site = site.or_else(|| {
        nearest(
            frame
                .objects
                .iter()
                .filter(|s| eligible(s) && accepts(builder, s)),
            builder.position,
        )
    })?;
    Some((site.id, builder.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_system::GameCommand;
    use crate::game_logic::{Player, Team, ThingTemplate};

    #[test]
    fn resume_chooses_one_nearby_builder_and_honors_prior_orders() {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        world.add_player(Player::new(1, Team::USA, "Rival", false));
        for (name, kind) in [("Builder", KindOf::Dozer), ("Site", KindOf::Structure)] {
            let mut t = ThingTemplate::new(name);
            t.add_kind_of(kind)
                .add_kind_of(KindOf::Selectable)
                .set_health(100.);
            if name == "Builder" {
                t.add_kind_of(KindOf::Vehicle);
            }
            world.definitions.templates.insert(name.into(), t);
        }
        let [far, near, rival] = [(0, 200.), (0, 60.), (1, 51.)].map(|(owner, x)| {
            world
                .create_object_for_player("Builder", owner, Vec3::X * x)
                .unwrap()
        });
        let [other, site] = [300., 50.].map(|x| {
            let id = world
                .create_object_for_player("Site", 0, Vec3::X * x)
                .unwrap();
            world
                .host_object_mut(id)
                .unwrap()
                .set_status_under_construction(true);
            id
        });
        let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let plans = PlannedOrders::default();
        let choose =
            |ids: &[ObjectId], live: &GameLogic| modern(&frame, ids, live, &plans, Vec3::ZERO);
        assert_eq!(choose(&[site], &world), Some((site, near)));
        assert_eq!(choose(&[other], &world), Some((other, far)));
        assert_eq!(choose(&[site, far], &world), Some((site, far)));
        assert_eq!(choose(&[near], &world), Some((site, near)));
        assert_eq!(choose(&[rival], &world), None);
        assert_eq!(choose(&[], &world), Some((site, near)));

        let queued = |id, command_type| GameCommand {
            command_type,
            player_id: 0,
            command_id: 0,
            timestamp: std::time::UNIX_EPOCH,
            selected_units: vec![id],
            modifier_keys: Default::default(),
        };
        world.command_queue.push_back(queued(
            near,
            CommandType::Move {
                destination: Vec3::Z,
            },
        ));
        assert_eq!(choose(&[site], &world), Some((site, far)));
        world.command_queue.push_back(queued(
            far,
            CommandType::ResumeConstruction { target_id: site },
        ));
        assert_eq!(choose(&[site], &world), None);
        assert_eq!(choose(&[near], &world), Some((other, near)));
        world.command_queue.clear();
        world.host_object_mut(site).unwrap().owner_player_id = Some(1);
        assert_eq!(
            choose(&[site], &world),
            None,
            "stale selection after capture"
        );
        assert_eq!(choose(&[near], &world), Some((other, near)));
    }
}
