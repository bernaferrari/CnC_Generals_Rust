//! ProjectileStreamUpdate::xfer v2 stores ordered shot IDs, not a baked mesh.
//! Resolve the draw definition and attach the saved ring to the receiving slot.
use super::*;
use generals_sim::combat::projectile_stream::MAX_PROJECTILE_STREAM;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(in crate::weapon) struct StreamRecord {
    id: ObjectID,
    shooter: ObjectID,
    attached: bool,
    slot: u8,
    equipped_weapon: Option<String>,
    state: ProjectileStreamState,
}

impl StreamRecord {
    pub(in crate::weapon) fn validate(
        &self,
        ids: &mut HashSet<ObjectID>,
        flights: &HashSet<ObjectID>,
        slots: &mut HashSet<(ObjectID, u8)>,
    ) -> Result<(), String> {
        let state = &self.state;
        if self.id == INVALID_ID
            || self.shooter == INVALID_ID
            || !ids.insert(self.id)
            || WeaponSlotType::from_u32(self.slot.into()).is_none()
            || (self.equipped_weapon.is_some()
                && (!self.attached || !slots.insert((self.shooter, self.slot))))
            || state.stream_name.trim().is_empty()
            || state.points.len() > MAX_PROJECTILE_STREAM
            || state.points.len() != state.point_projectile_ids.len()
            || state
                .points
                .iter()
                .chain(&state.target_pos)
                .any(|p| !p.is_finite())
            || state
                .point_projectile_ids
                .iter()
                .flatten()
                .any(|id| !flights.contains(&id.0))
            || (state.target_id.is_some() && state.target_pos.is_some())
        {
            return Err("invalid saved projectile stream".into());
        }
        Ok(())
    }
}

impl Streams {
    pub(in crate::weapon) fn capture(
        &self,
        world: &WorldServices,
    ) -> Result<Vec<StreamRecord>, String> {
        self.active
            .iter()
            .map(|(&id, stream)| {
                let source = &stream.source;
                let owner = source.registered(world);
                let equipped_weapon = if let Some(actor) = &owner {
                    actor
                        .try_read()
                        .map_err(|_| "stream owner unavailable during save")?
                        .get_weapon_in_slot(source.slot)
                        .filter(|weapon| weapon.projectile_stream_id == id)
                        .map(|weapon| weapon.get_name().to_owned())
                } else {
                    None
                };
                Ok(StreamRecord {
                    id,
                    shooter: source.shooter,
                    attached: owner.is_some(),
                    slot: source.slot as u8,
                    equipped_weapon,
                    state: stream.state.clone(),
                })
            })
            .collect()
    }

    // Obtain every owner and check every binding before changing any slot.
    // Retired shooters can leave shots alive, but cannot acquire a replacement.
    pub(in crate::weapon) fn restore(
        world: &WorldServices,
        rows: &[StreamRecord],
    ) -> Result<Self, String> {
        let mut streams = Self::default();
        let mut owners = BTreeMap::new();
        for row in rows {
            let style = stream_style(world, &row.state.stream_name)
                .ok_or_else(|| format!("unknown projectile stream {}", row.state.stream_name))?;
            let slot = WeaponSlotType::from_u32(row.slot.into()).ok_or("invalid stream slot")?;
            let mut actor = Weak::new();
            if row.attached {
                let owner = world
                    .object_registry()
                    .get_object(row.shooter)
                    .ok_or("missing saved projectile stream owner")?;
                actor = Arc::downgrade(&owner);
                if row.equipped_weapon.is_some() {
                    owners.insert(row.shooter, owner);
                }
            }
            streams.active.insert(
                row.id,
                Stream {
                    source: Arc::new(Source {
                        shooter: row.shooter,
                        actor,
                        slot,
                        style,
                    }),
                    state: row.state.clone(),
                    visible: None,
                },
            );
        }
        let mut guards = owners
            .iter()
            .map(|(&id, owner)| {
                owner
                    .try_write()
                    .map(|guard| (id, guard))
                    .map_err(|_| "stream owner unavailable during load")
            })
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        for row in rows {
            if let Some(name) = &row.equipped_weapon {
                let slot = streams.active[&row.id].source.slot;
                let gun = guards[&row.shooter]
                    .get_weapon_in_slot(slot)
                    .ok_or("missing saved stream weapon")?;
                if gun.get_name() != name
                    || gun.get_template().projectile_stream_name.trim() != row.state.stream_name
                {
                    return Err("mismatched saved stream weapon".into());
                }
            }
        }
        for row in rows {
            if row.equipped_weapon.is_some()
                && let Some(gun) = guards.get_mut(&row.shooter).and_then(|owner| {
                    owner.get_weapon_in_slot_mut(streams.active[&row.id].source.slot)
                })
            {
                gun.projectile_stream_id = row.id;
            }
        }
        Ok(streams)
    }
}
