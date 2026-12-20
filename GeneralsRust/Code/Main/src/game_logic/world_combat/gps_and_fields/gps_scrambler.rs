//! GPS Scrambler activation and allied target filtering.
use super::*;

impl GameLogic {
    #[cfg(test)]
    /// Activate GPS Scrambler residual: GrantStealth to ally vehicles/infantry in radius.
    ///
    /// Matches retail SuperweaponGPSScrambler → GPSScrambler_InvisibleMarker:
    /// - FinalRadius residual 100 (RadiusCursorRadius / GrantStealth FinalRadius)
    /// - KindOf VEHICLE | INFANTRY, C++ ALLOW_ALLIES (same player or allied players)
    /// - receiveGrant when the target has StealthUpdate (C++ getStealth()):
    ///   authored innate_stealth **or** default VEHICLE|INFANTRY module
    ///   (ThingTemplate.cpp:384-409), then Drawable::flashAsSelected
    /// - Skips bomb-truck disguise residual by name (C++ canDisguise skip)
    /// Returns true when the residual activation was recorded (even if 0 targets).
    pub fn activate_gps_scrambler(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        self.activate_gps_scrambler_with_effects(
            player_id,
            location,
            caster_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn activate_gps_scrambler_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_gps_scrambler::{
            GPS_SCRAMBLER_ACTIVATE_AUDIO, GPS_SCRAMBLER_START_RADIUS, HostGpsScrambler,
            in_gps_scrambler_radius_2d, is_legal_gps_scrambler_target,
        };

        let frame = self.frame;
        let center = (location.x, location.z);

        let caster_team = caster_id
            .and_then(|cid| self.objects.get(&cid).map(|o| o.team))
            .unwrap_or_else(|| match player_id {
                0 => Team::USA,
                1 => Team::China,
                2 => Team::GLA,
                _ => Team::Neutral,
            });

        let candidates: Vec<(ObjectId, bool, bool, bool, bool, bool, bool)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                // Residual: never grant to the invisible marker/caster building itself
                // when it is a structure (command center). Units at caster pos still ok.
                let pos = obj.get_position();
                // GrantStealthBehavior StartRadius residual (grow expands later).
                if !in_gps_scrambler_radius_2d(center, (pos.x, pos.z), GPS_SCRAMBLER_START_RADIUS) {
                    return None;
                }
                let is_vehicle = obj.is_kind_of(KindOf::Vehicle);
                let is_infantry = obj.is_kind_of(KindOf::Infantry);
                let is_ally = self.gps_grant_is_ally(player_id, caster_id, caster_team, obj);
                let under_construction =
                    obj.status.under_construction || obj.construction_percent + 0.001 < 1.0;
                // C++ receiveGrant skips canDisguise() (StealthUpdate.cpp:184-185).
                let is_disguise = obj.stealth_can_disguise();
                let has_stealth_module = obj.has_gps_stealth_module();
                Some((
                    *id,
                    is_vehicle,
                    is_infantry,
                    is_ally,
                    under_construction,
                    is_disguise,
                    has_stealth_module,
                ))
            })
            .collect();

        let mut grants: u32 = 0;
        for (
            id,
            is_vehicle,
            is_infantry,
            is_ally,
            under_construction,
            is_disguise,
            has_stealth_module,
        ) in candidates
        {
            if !is_legal_gps_scrambler_target(
                is_vehicle,
                is_infantry,
                true,
                is_ally,
                under_construction,
                is_disguise,
                has_stealth_module,
            ) {
                continue;
            }
            let Some(target) = self.objects.get(&id) else {
                continue;
            };
            if !target.is_alive() {
                continue;
            }
            let was_stealthed = target.is_effectively_stealthed();
            self.receive_stealth_grant(id, true, 0);
            let Some(target) = self.objects.get_mut(&id) else {
                continue;
            };
            // C++ grantStealthToObject: receiveGrant() then draw->flashAsSelected().
            target.flash_as_selected();
            // Count new grants and refreshes as residual grant events for honesty.
            if !was_stealthed || target.is_effectively_stealthed() {
                grants = grants.saturating_add(1);
            }
        }

        // C++ OCL SUPERWEAPON_GPSScrambler → GPSScrambler_InvisibleMarker residual.
        // The invoker object threads the exact controlling player into the
        // CreateObject nugget ownership (ObjectCreationList.cpp:1302-1305).
        let marker_id = self.spawn_gps_scrambler_marker_with_effects(
            caster_team,
            location,
            caster_id,
            presentation_effects,
        );

        let entry_id = self.gps_scramblers.alloc_id();
        self.gps_scramblers.record_activation(HostGpsScrambler {
            id: entry_id,
            player_id,
            location,
            radius: GPS_SCRAMBLER_START_RADIUS,
            activate_frame: frame,
            caster_id,
            grants,
            grow_index: 0,
            growing: true,
            marker_id,
        });

        // C++ SuperweaponLaunched GPS Scrambler EVA residual.
        self.try_eva_special_launched_misc_owned(Some(player_id), caster_team, "gps");

        self.queue_audio_event(
            AudioEventRequest::new(GPS_SCRAMBLER_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(180),
        );
        let _ = self.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            location,
            frame,
            caster_id,
            None,
        );

        true
    }

    /// C++ PartitionFilterRelationship(self, ALLOW_ALLIES).
    /// Same player or allied players; leftover fallback is same non-neutral team.
    pub(in crate::game_logic) fn gps_grant_is_ally(
        &self,
        caster_player_id: u32,
        caster_id: Option<ObjectId>,
        caster_team: Team,
        obj: &Object,
    ) -> bool {
        use game_engine::common::game_common::Relationship;
        let caster_owner = caster_id
            .and_then(|id| self.objects.get(&id))
            .and_then(|c| self.player_owner_for_host_object(c))
            .or(Some(caster_player_id));
        let obj_owner = self.player_owner_for_host_object(obj);
        match (caster_owner, obj_owner) {
            (Some(a), Some(b)) => self.player_relationship(a, b) == Relationship::Allies,
            _ => obj.team == caster_team && caster_team != Team::Neutral,
        }
    }
}
