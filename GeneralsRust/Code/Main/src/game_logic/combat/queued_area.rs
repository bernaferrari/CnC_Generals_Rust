// Immutable admission data for the queued Area owner. The legacy standalone
// resolver stays unchanged. Keep these calculations aligned with its Area arm.
// C++ Weapon.cpp:1283; PartitionManager.cpp:3585–3602; SimpleObjectIterator.cpp:51–80.
pub(in crate::game_logic) struct AreaDamage<'a> {
    event: &'a DamageEvent,
    shooter_pos: Option<Vec3>,
    shooter_producer: Option<ObjectId>,
    shooter_dir_xz: Option<(f32, f32)>,
    source_is_defector: bool,
    position: Vec3,
    primary_victim: Option<ObjectId>,
}
#[derive(Default)]
pub(in crate::game_logic) struct AreaContacts {
    pub(in crate::game_logic) hits: Vec<(ObjectId, f32, Vec3, f32)>,
    pub(in crate::game_logic) near_misses: Vec<(ObjectId, Vec3)>,
}

impl<'a> AreaDamage<'a> {
    pub(in crate::game_logic) fn new(
        event: &'a DamageEvent,
        objects: HostObjectRead<'_>,
    ) -> Option<Self> {
        let DamageEvent::Area {
            shooter_id,
            position,
            primary_victim,
            radius_source_present,
            radius_source_id,
            radius_source_producer,
            radius_source_pose,
            damage_at_self,
            ..
        } = event
        else {
            return None;
        };
        let source = objects.lookup(shooter_id);
        Some(Self {
            event,
            shooter_pos: radius_source_pose
                .map(|(position, _)| position)
                .or_else(|| source.map(|o| o.get_position())),
            shooter_producer: *radius_source_producer,
            shooter_dir_xz: radius_source_pose
                .map(|(_, direction)| direction)
                .or_else(|| source.map(|o| o.unit_direction_xz())),
            // Moving projectiles are distinct from their launcher. Only a
            // projectileless source uses the launcher's current Object state.
            source_is_defector: *radius_source_present
                && radius_source_id == shooter_id
                && source.is_some_and(Object::is_undetected_defector),
            // A projectile detonation is itself the source. Projectileless
            // shots already carry the fire-time damage position and ID.
            position: if *damage_at_self {
                radius_source_pose.map_or(*position, |(position, _)| position)
            } else {
                *position
            },
            primary_victim: if *damage_at_self && radius_source_pose.is_some() {
                None
            } else {
                *primary_victim
            },
        })
    }
    pub(in crate::game_logic) fn origin(&self) -> Vec3 {
        self.position
    }

    fn cone_allows(&self, point: Vec3, angle: f32) -> bool {
        let cpp = |p: Vec3| Vec3::new(p.x, p.z, p.y);
        generals_sim::combat::damage_admission::radius_damage_cone_allows(
            angle, self.shooter_pos.map(cpp),
            self.shooter_dir_xz.map(|(x, z)| Vec3::new(x, z, 0.)), cpp(point),
        )
    }

    /// Both terrain-buffer trees and gameplay props use the same damage
    /// bands, pressure falloff, shelter, and material breaking threshold.
    pub(in crate::game_logic) fn tree_load(
        &self, world: &GameLogic, root: Vec3, id: Option<ObjectId>,
        body: &generals_sim::material::PhysicalProfile, distance: f32, reach: f32,
    ) -> Option<f32> {
        let DamageEvent::Area {
            damage, secondary_damage, radius, radius_damage_angle, shooter_id,
            shock_wave_amount, shock_wave_radius, shock_wave_taper_off, ..
        } = self.event else { return None };
        if distance >= reach || !self.cone_allows(root, *radius_damage_angle) {
            return None;
        }
        let band = if distance < *radius { *damage } else { *secondary_damage };
        let away = root - self.position;
        let shock = generals_sim::combat::damage_admission::evaluate_shockwave_force(
            Vec3::new(away.x, away.z, away.y), *shock_wave_amount,
            *shock_wave_radius, *shock_wave_taper_off,
        ).map_or(0., |f| f.length());
        // Shock already includes its authored taper. Don't count the same
        // explosion twice when it supplies both damage and impulse.
        let energy = (band * (1. - distance / reach)).max(shock);
        world.tree_pressure_load(self.position, *radius, *shooter_id, root, id, body, energy)
    }

    /// Freeze hits and the non-damaging fringe together, before excavation or
    /// casualty callbacks change cover. Keep registered encounter order for hits.
    pub(in crate::game_logic) fn contacts(
        &self,
        world: &mut GameLogic,
        contact: Option<(&crate::game_logic::game_logic::FrameTravel, f32)>,
    ) -> AreaContacts {
        let DamageEvent::Area {
            shooter_id,
            radius,
            secondary_radius,
            shock_wave_radius,
            shock_wave_amount,
            ..
        } = *self.event else { unreachable!() };
        let outer = radius.max(secondary_radius).max(0.);
        let outer_squared = outer * outer;
        let inner = outer.max(shock_wave_radius);
        let ring = inner * 1.75;
        let fringe = world.rules.motion_rules.enhanced() && shock_wave_amount > 0. && shock_wave_radius > 0.;
        let mut contacts = AreaContacts::default();
        let reach = if fringe { ring } else { outer };
        // The frame's maximum lateral displacement bounds every interpolated
        // pose. Bodies changed after that measurement stay on the exact path.
        let sweep = contact.and_then(|(travel, _)| travel.splash_reach());
        let ids = world.objects.splash_candidates(self.position, reach, sweep);
        let mut lo = self.position;
        let mut hi = self.position;
        let mut candidates = Vec::new();
        for id in ids {
            let Some(obj) = world.objects.get_registered(&id) else { continue };
            let pose = match contact {
                Some((travel, fraction)) => travel.position_at(obj, fraction),
                None => obj.get_position(),
            };
            // Translate the query into the current hull's coordinate frame.
            let origin = self.position + (obj.get_position() - pose);
            let distance_squared = splash_distance_squared(origin, obj);
            let strength = if distance_squared < outer_squared {
                None
            } else if fringe
                && obj.is_kind_of(crate::game_logic::KindOf::Infantry)
                && obj.is_alive()
                && obj.transit.contained_by.is_none()
                && !obj.status.airborne_target
            {
                let d = (pose - self.position).with_y(0.).length();
                if !(d >= inner && d < ring && d > 0.) { continue; }
                Some(shock_wave_amount * 0.35 * (1. - (d - inner) / (ring - inner)))
            } else {
                continue;
            };
            if !world.rules.motion_rules.enhanced() {
                contacts.hits.push((id, distance_squared, pose, 1.));
                continue;
            }
            lo = lo.min(pose);
            hi = hi.max(pose);
            candidates.push((id, obj, distance_squared, pose, strength));
        }
        if !candidates.is_empty() {
            let air = world.blast_air_cache(lo, hi);
            for (id, obj, distance_squared, pose, strength) in candidates {
                let reach = if strength.is_some() { ring } else { radius };
                let exposure = world.blast_exposure_with_cache(
                    self.position, reach, obj, pose, shooter_id, Some(&air),
                );
                if let Some(strength) = strength {
                    // Object.cpp:1811-1822 outward impulse plus equal lift.
                    let away = (pose - self.position).with_y(0.);
                    let push = away / away.length() * (strength * exposure);
                    contacts.near_misses.push((id, push.with_y(push.length())));
                } else {
                    contacts.hits.push((id, distance_squared, pose, exposure));
                }
            }
        }
        contacts.near_misses.sort_unstable_by_key(|&(id, _)| id);
        contacts
    }
    /// Remaining admission is live per victim; source pose/producer and event
    /// ownership/template metadata retain the existing event-entry semantics.
    /// This deliberately does not redesign the residual C++ live-source mismatch.
    pub(in crate::game_logic) fn impact(
        &self,
        vid: ObjectId,
        obj: &Object,
        distance_squared: f32,
        op: Vec3,
        players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
        team_factory: &gamelogic::team::TeamFactoryHandle,
        templates: &HashMap<String, crate::game_logic::ThingTemplate>,
    ) -> Option<(f32, Option<Vec3>)> {
        let DamageEvent::Area {
            position: _,
            damage,
            damage_type: _,
            death_type: _,
            damage_status_type: _,
            radius,
            secondary_damage,
            secondary_radius: _,
            shock_wave_amount,
            shock_wave_radius,
            shock_wave_taper_off,
            shooter_id,
            radius_damage_affects,
            radius_source_present,
            radius_source_id,
            radius_source_producer: _,
            radius_source_team_id,
            radius_source_pose: _,
            shooter_owner_player_id,
            shooter_team_instance_name,
            shooter_template,
            primary_victim: _,
            radius_damage_angle,
            damage_at_self: _,
            shooter_team: _,
        } = self.event
        else {
            unreachable!()
        };
        let shooter_pos = self.shooter_pos;
        let shooter_producer = self.shooter_producer;
        let shooter_dir_xz = self.shooter_dir_xz;
        let is_primary = self.primary_victim == Some(vid);
        use game_engine::common::game_common::Relationship;
        // Weapon.cpp:1313-1376. Sim owns the exact short-circuit order. The
        // closures retain this host's residual player/team identity lookup but
        // are evaluated only at the same point as the C++ gate.
        let victim_to_source = || {
            if obj.is_undetected_defector() {
                Relationship::Neutral
            } else if self.source_is_defector {
                Relationship::Allies
            } else {
                crate::game_logic::GameLogic::object_relationship_from_identities(
                    team_factory,
                    players,
                    obj.owner_player_id,
                    obj.identity.team_instance_id,
                    &obj.identity.team_instance_name,
                    *shooter_owner_player_id,
                    *radius_source_team_id,
                    shooter_team_instance_name,
                )
            }
        };
        let source_to_victim = || {
            // Weapon.cpp checks source->getRelationship(victim) here; the
            // ALLIES/ENEMIES mask below uses the reverse direction.
            if self.source_is_defector {
                Relationship::Neutral
            } else if obj.is_undetected_defector() {
                Relationship::Allies
            } else {
                crate::game_logic::GameLogic::object_relationship_from_identities(
                    team_factory,
                    players,
                    *shooter_owner_player_id,
                    *radius_source_team_id,
                    shooter_team_instance_name,
                    obj.owner_player_id,
                    obj.identity.team_instance_id,
                    &obj.identity.team_instance_name,
                )
            }
        };
        let admission = generals_sim::combat::damage_admission::evaluate_radius_victim_admission(
            *radius_damage_affects,
            *radius_source_present,
            *radius_source_id,
            vid,
            is_primary,
            shooter_producer,
            || {
                crate::game_logic::weapon_bootstrap::receiving_splash_templates_equivalent(
                    templates,
                    shooter_template,
                    &obj.identity.template_name,
                )
            },
            source_to_victim,
            || obj.is_significantly_above_terrain(),
            victim_to_source,
        );
        let kills_self = match admission {
            generals_sim::combat::damage_admission::RadiusVictimAdmission::Admit => false,
            generals_sim::combat::damage_admission::RadiusVictimAdmission::KillSelf => true,
            generals_sim::combat::damage_admission::RadiusVictimAdmission::Skip => return None,
        };
        let host_to_cpp = |v: Vec3| Vec3::new(v.x, v.z, v.y);
        let cpp_to_host = |v: Vec3| Vec3::new(v.x, v.z, v.y);
        let source_position = shooter_pos.map(host_to_cpp);
        let source_x_axis = shooter_dir_xz.map(|(x, z)| host_to_cpp(Vec3::new(x, 0.0, z)));
        // Weapon.cpp:1393-1408. Missing source facts reject directional damage
        // instead of silently falling back to a full circle.
        if !self.cone_allows(op, *radius_damage_angle) {
            return None;
        }
        // Weapon.cpp:1378-1468. Sim owns amount-band selection, KILLS_SELF,
        // shock-vector input construction, launcher attribution, and mask
        // population. Main already carries launcher attribution in shooter_id;
        // player-mask object effects remain a host residual.
        let hit = generals_sim::combat::damage_admission::build_damage_victim_hit(
            vid,
            host_to_cpp(op),
            distance_squared,
            kills_self,
            if *radius_source_present {
                source_position.map(|position| {
                    generals_sim::combat::damage_admission::DamageSourceFacts {
                        position,
                        x_axis: source_x_axis.unwrap_or(Vec3::ZERO),
                        producer_id: shooter_producer,
                        controlling_player_mask: 0,
                        projectile_launcher_id: (*shooter_id != *radius_source_id)
                            .then_some(*shooter_id),
                    }
                })
            } else {
                None
            },
            generals_sim::combat::damage_admission::DamageHitWeaponFacts {
                source_id: *radius_source_id,
                primary_damage: *damage,
                secondary_damage: *secondary_damage,
                primary_radius: *radius,
                shock_wave_amount: *shock_wave_amount,
                shock_wave_radius: *shock_wave_radius,
                shock_wave_taper_off: *shock_wave_taper_off,
            },
        );
        // Capture the force before body callbacks; apply after owned completion.
        // Object.cpp:1811-1822 arithmetic is sim-owned and intentionally uses
        // the authored taper without host clamping.
        let shock = generals_sim::combat::damage_admission::evaluate_shockwave_force(
            hit.shock_wave_vector,
            *shock_wave_amount,
            *shock_wave_radius,
            *shock_wave_taper_off,
        )
        .map(cpp_to_host);
        let area_damage = hit.amount;
        Some((area_damage, shock))
    }
}
