//! Persist JetAI mid-flight RTB / takeoff / lock-on (C++ JetAIUpdate).
//!
//! C++ `JetAIUpdate::xfer` v2 (`JetAIUpdate.cpp:2528-2585`) writes producer
//! location, most-recent command, attack/sneaky expire frames, RTB frame,
//! targeted-by, untargetable expire, lock-on drawable, flags (takeoff /
//! landing / air-loco / interrupt-for-reload), and engines-on. A Raptor
//! mid-RTB or Stealth Fighter mid-lock-on resumes after load. Live
//! `Object.jet_ai` was constructed as `HostJetAi::default()` on restore —
//! mid-takeoff jets snapped, RTB was forgotten, stealth lock-on vanished.
//!
//! JTAI v4 carries the engine ambient latch. World snapshot version 52
//! requires this layout for serialized JetAI state.

use crate::game_logic::object::{HostJetAi, HostJetPendingResume};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};


pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<JetAiRecordSnapshot>> {
    let typed = capture(game_logic);
    if typed.objects.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&typed)?;
    Ok(Some(typed))
}

pub(super) fn apply(
    saved: Option<&JetAiRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(typed) = saved else {
        let object_ids: Vec<_> = game_logic
            .host_objects()
            .registered_keys()
            .copied()
            .collect();
        for id in object_ids {
            if let Some(object) = game_logic.host_object_mut(id) {
                object.jet_ai = HostJetAi::default();
            }
        }
        return Ok(());
    };
    validate_typed_payload(typed)?;
    apply_payload(game_logic, typed);
    Ok(())
}

/// Schema-95 typed JetAI continuation. Positional bincode framing and f32
/// representation are not wire state; finite floats retain exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct JetAiRecordSnapshot {
    pub objects: Vec<JetAiObjectSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JetAiObjectSnapshot {
    pub object_id: u32,
    pub jet_ai: JetAiStateSnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct JetAiStateSnapshot {
    pub return_to_base_frame: u32,
    pub attackers_miss_expire_frame: u32,
    pub attack_loco_expire_frame: u32,
    pub cur_locomotor_set: Option<String>,
    pub allow_air_loco: bool,
    pub untargetable_expire_frame: u32,
    pub targeted_by: Vec<ObjectId>,
    pub allow_interrupt_for_reload: bool,
    pub has_pending_command: bool,
    pub pending_resume: HostJetPendingResume,
    #[serde(default)]
    pub pending_enter_airfield: Option<ObjectId>,
    pub takeoff_in_progress: bool,
    pub landing_in_progress: bool,
    pub afterburners_on: bool,
    pub takeoff_pause_until: u32,
    pub takeoff_pause_transfer: u32,
    pub takeoff_pause_armed: bool,
    pub takeoff_max_lift_bits: u32,
    pub takeoff_runway_end_bits: Option<[u32; 3]>,
    pub takeoff_runway_dist_bits: u32,
    pub taxi_to_takeoff: bool,
    pub takeoff_runway_start_bits: Option<[u32; 3]>,
    pub takeoff_waited_for_taxi: bool,
    pub rtb_landing_phase: u8,
    pub afterburner_sound_playing: bool,
    pub lockon_pos_bits: Option<[u32; 3]>,
    pub lockon_hidden: bool,
    pub lockon_tick_pending: bool,
    pub lockon_drawable_template: Option<String>,
    pub landing_sound_played: bool,
    pub engines_stopped: bool,
    pub airfield_rearm: Option<generals_sim::airfield_rearm::AirfieldRearm>,
    pub producer_location_bits: Option<[u32; 3]>,
}

pub(crate) fn validate_typed_payload(row: &JetAiRecordSnapshot) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::new();
    for object in &row.objects {
        if object.object_id == 0 || !seen.insert(object.object_id) {
            return Err(corrupted("invalid or duplicate JetAI object row"));
        }
        let jet = &object.jet_ai;
        let mut targeted = std::collections::HashSet::new();
        for id in &jet.targeted_by {
            if id.0 == 0 || !targeted.insert(*id) {
                return Err(corrupted("invalid or duplicate targeted-by row"));
            }
        }
        if jet.rtb_landing_phase > 3 {
            return Err(corrupted("invalid RTB landing phase"));
        }
        let finite_scalar = [jet.takeoff_max_lift_bits, jet.takeoff_runway_dist_bits]
            .iter()
            .all(|bits| f32::from_bits(*bits).is_finite());
        let finite_options = [
            jet.takeoff_runway_end_bits,
            jet.takeoff_runway_start_bits,
            jet.lockon_pos_bits,
            jet.producer_location_bits,
        ]
        .iter()
        .all(|row| {
            row.is_none_or(|bits| bits.iter().all(|bits| f32::from_bits(*bits).is_finite()))
        });
        if !finite_scalar || !finite_options {
            return Err(corrupted("non-finite JetAI floating-point state"));
        }
    }
    Ok(())
}

fn jet_to_snapshot(jet: &HostJetAi) -> JetAiStateSnapshot {
    JetAiStateSnapshot {
        return_to_base_frame: jet.return_to_base_frame,
        attackers_miss_expire_frame: jet.attackers_miss_expire_frame,
        attack_loco_expire_frame: jet.attack_loco_expire_frame,
        cur_locomotor_set: jet.cur_locomotor_set.clone(),
        allow_air_loco: jet.allow_air_loco,
        untargetable_expire_frame: jet.untargetable_expire_frame,
        targeted_by: jet.targeted_by.clone(),
        allow_interrupt_for_reload: jet.allow_interrupt_for_reload,
        has_pending_command: jet.has_pending_command,
        pending_resume: jet.pending_resume,
        pending_enter_airfield: jet.pending_enter_airfield,
        takeoff_in_progress: jet.takeoff_in_progress,
        landing_in_progress: jet.landing_in_progress,
        afterburners_on: jet.afterburners_on,
        takeoff_pause_until: jet.takeoff_pause_until,
        takeoff_pause_transfer: jet.takeoff_pause_transfer,
        takeoff_pause_armed: jet.takeoff_pause_armed,
        takeoff_max_lift_bits: jet.takeoff_max_lift.to_bits(),
        takeoff_runway_end_bits: jet.takeoff_runway_end.map(bits3),
        takeoff_runway_dist_bits: jet.takeoff_runway_dist.to_bits(),
        taxi_to_takeoff: jet.taxi_to_takeoff,
        takeoff_runway_start_bits: jet.takeoff_runway_start.map(bits3),
        takeoff_waited_for_taxi: jet.takeoff_waited_for_taxi,
        rtb_landing_phase: jet.rtb_landing_phase,
        afterburner_sound_playing: jet.afterburner_sound_playing,
        lockon_pos_bits: jet.lockon_pos.map(bits3),
        lockon_hidden: jet.lockon_hidden,
        lockon_tick_pending: jet.lockon_tick_pending,
        lockon_drawable_template: jet.lockon_drawable_template.clone(),
        landing_sound_played: jet.landing_sound_played,
        engines_stopped: jet.engines_stopped,
        airfield_rearm: jet.airfield_rearm,
        producer_location_bits: jet.producer_location.position().map(bits3),
    }
}

fn jet_from_snapshot(jet: &JetAiStateSnapshot) -> HostJetAi {
    HostJetAi {
        return_to_base_frame: jet.return_to_base_frame,
        attackers_miss_expire_frame: jet.attackers_miss_expire_frame,
        attack_loco_expire_frame: jet.attack_loco_expire_frame,
        cur_locomotor_set: jet.cur_locomotor_set.clone(),
        allow_air_loco: jet.allow_air_loco,
        untargetable_expire_frame: jet.untargetable_expire_frame,
        targeted_by: jet.targeted_by.clone(),
        allow_interrupt_for_reload: jet.allow_interrupt_for_reload,
        has_pending_command: jet.has_pending_command,
        pending_resume: jet.pending_resume,
        pending_enter_airfield: jet.pending_enter_airfield,
        takeoff_in_progress: jet.takeoff_in_progress,
        landing_in_progress: jet.landing_in_progress,
        afterburners_on: jet.afterburners_on,
        takeoff_pause_until: jet.takeoff_pause_until,
        takeoff_pause_transfer: jet.takeoff_pause_transfer,
        takeoff_pause_armed: jet.takeoff_pause_armed,
        takeoff_max_lift: f32::from_bits(jet.takeoff_max_lift_bits),
        takeoff_runway_end: jet.takeoff_runway_end_bits.map(floats3),
        takeoff_runway_dist: f32::from_bits(jet.takeoff_runway_dist_bits),
        taxi_to_takeoff: jet.taxi_to_takeoff,
        takeoff_runway_start: jet.takeoff_runway_start_bits.map(floats3),
        takeoff_waited_for_taxi: jet.takeoff_waited_for_taxi,
        rtb_landing_phase: jet.rtb_landing_phase,
        afterburner_sound_playing: jet.afterburner_sound_playing,
        lockon_pos: jet.lockon_pos_bits.map(floats3),
        lockon_hidden: jet.lockon_hidden,
        lockon_tick_pending: jet.lockon_tick_pending,
        lockon_drawable_template: jet.lockon_drawable_template.clone(),
        landing_sound_played: jet.landing_sound_played,
        #[cfg(feature = "game_client")]
        lockon_runtime: None,
        engines_stopped: jet.engines_stopped,
        airfield_rearm: jet.airfield_rearm,
        circling_airfield_search: Default::default(),
        producer_location: jet.producer_location_bits.map(floats3).into(),
    }
}

fn bits3(value: [f32; 3]) -> [u32; 3] {
    [value[0].to_bits(), value[1].to_bits(), value[2].to_bits()]
}

fn floats3(bits: [u32; 3]) -> [f32; 3] {
    [
        f32::from_bits(bits[0]),
        f32::from_bits(bits[1]),
        f32::from_bits(bits[2]),
    ]
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("jet-AI lifecycle record: {error}"))
}

fn capture(game_logic: &GameLogic) -> JetAiRecordSnapshot {
    let mut object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    object_ids.sort();
    let mut objects = Vec::new();
    for id in object_ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        if object.jet_ai == HostJetAi::default() {
            continue;
        }
        let jet_ai = jet_to_snapshot(&object.jet_ai);
        if jet_ai != JetAiStateSnapshot::default() {
            objects.push(JetAiObjectSnapshot {
                object_id: id.0,
                jet_ai,
            });
        }
    }
    JetAiRecordSnapshot { objects }
}

fn apply_payload(game_logic: &mut GameLogic, payload: &JetAiRecordSnapshot) {
    for entry in &payload.objects {
        let Some(object) = game_logic.host_object_mut(ObjectId(entry.object_id)) else {
            continue;
        };
        object.jet_ai = jet_from_snapshot(&entry.jet_ai);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::object::HostJetPendingResume;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_jet_rtb_takeoff_lockon_and_engine_ambient() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "AmericaJetRaptor".to_string(),
            ThingTemplate::new("AmericaJetRaptor"),
        );
        source.templates.insert(
            "AmericaJetStealthFighter".to_string(),
            ThingTemplate::new("AmericaJetStealthFighter"),
        );
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let raptor = source
            .create_object("AmericaJetRaptor", Team::USA, Vec3::new(40.0, 80.0, 24.0))
            .expect("raptor");
        let parked = source
            .create_object("AmericaJetRaptor", Team::USA, Vec3::new(60.0, 0.0, 24.0))
            .expect("parked raptor");
        source
            .host_object_mut(parked)
            .unwrap()
            .jet_ai
            .engines_stopped = true;
        let stealth = source
            .create_object(
                "AmericaJetStealthFighter",
                Team::USA,
                Vec3::new(80.0, 80.0, 24.0),
            )
            .expect("stealth");
        {
            let jet = source.host_object_mut(raptor).expect("raptor");
            jet.jet_ai.return_to_base_frame = 240;
            jet.jet_ai.takeoff_in_progress = true;
            jet.jet_ai.allow_air_loco = true;
            jet.jet_ai.allow_interrupt_for_reload = true;
            jet.jet_ai.has_pending_command = true;
            jet.jet_ai.pending_resume = HostJetPendingResume::GuardArea;
            jet.jet_ai.rtb_landing_phase = 1;
            jet.jet_ai.afterburners_on = true;
        }
        {
            let jet = source.host_object_mut(stealth).expect("stealth");
            jet.jet_ai.lockon_pos = Some([12.0, 4.0, 8.0]);
            jet.jet_ai.lockon_drawable_template = Some("LockonCursor_JTAI".into());
            jet.jet_ai.lockon_tick_pending = true;
            jet.jet_ai.untargetable_expire_frame = 310;
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.jet_ai.is_some(),
            "jet_ai continuation must be captured"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(raptor).expect("restored raptor");
        assert_eq!(loaded.jet_ai.return_to_base_frame, 240);
        assert!(loaded.jet_ai.takeoff_in_progress);
        assert!(loaded.jet_ai.allow_air_loco);
        assert!(loaded.jet_ai.allow_interrupt_for_reload);
        assert!(loaded.jet_ai.has_pending_command);
        assert_eq!(
            loaded.jet_ai.pending_resume,
            HostJetPendingResume::GuardArea
        );
        assert_eq!(loaded.jet_ai.rtb_landing_phase, 1);
        assert!(loaded.jet_ai.afterburners_on);
        assert!(
            !loaded.jet_ai.engines_stopped,
            "a new JetAI starts with engines on"
        );
        assert!(restored.host_object(parked).unwrap().jet_ai.engines_stopped);

        let loaded_sf = restored.host_object(stealth).expect("restored stealth");
        assert_eq!(loaded_sf.jet_ai.lockon_pos, Some([12.0, 4.0, 8.0]));
        assert_eq!(
            loaded_sf.jet_ai.lockon_drawable_template.as_deref(),
            Some("LockonCursor_JTAI")
        );
        assert!(loaded_sf.jet_ai.lockon_runtime.is_none());
        assert!(loaded_sf.jet_ai.lockon_tick_pending);
        assert_eq!(loaded_sf.jet_ai.untargetable_expire_frame, 310);
    }

    #[test]
    fn parked_jet_save_continues_partial_rearm_at_the_original_deadline() {
        use crate::game_logic::{KindOf, Weapon};
        use crate::save_load::{SnapshotBuilder, snapshot::WorldSnapshot};

        fn world() -> (GameLogic, ObjectId) {
            let mut world = GameLogic::new();
            world.add_player(Player::new(1, Team::USA, "Owner", true));
            let mut template = ThingTemplate::new("AmericaJetRaptor");
            template.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
            template.add_kind_of(KindOf::Aircraft);
            world.templates.insert(template.name.clone(), template);
            let jet = world
                .create_object_for_player("AmericaJetRaptor", 1, Vec3::ZERO)
                .unwrap();
            crate::fixture_content::arm_slot_with_stats(
                world.host_object_mut(jet).unwrap(),
                0,
                Weapon {
                    ammo: Some(0),
                    clip_size: 4,
                    clip_reload_time: 8.0,
                    ..Default::default()
                },
            );
            (world, jet)
        }

        let (mut source, jet) = world();
        let aircraft = source.host_object_mut(jet).unwrap();
        aircraft.begin_parked_airfield_rearm(10);
        assert!(!aircraft.tick_parked_airfield_rearm(70));
        assert_eq!(aircraft.weapon.as_ref().unwrap().ammo, Some(1));
        source.set_current_frame(70);

        let builder = SnapshotBuilder::new();
        let bytes = builder.create_world_snapshot(&source).unwrap().to_bytes().unwrap();
        let saved = WorldSnapshot::from_bytes(&bytes).unwrap();
        let (mut restored, restored_jet) = world();
        assert_eq!(restored_jet, jet);
        restored.host_object_mut(jet).unwrap().begin_parked_airfield_rearm(500);
        builder.restore_from_snapshot(&saved, &mut restored).unwrap();

        for (frame, ammo, complete) in [(130, 2, false), (249, 3, false), (250, 4, true)] {
            for owner in [&mut source, &mut restored] {
                let aircraft = owner.host_object_mut(jet).unwrap();
                assert_eq!(aircraft.tick_parked_airfield_rearm(frame), complete);
                assert_eq!(aircraft.weapon.as_ref().unwrap().ammo, Some(ammo), "rearm at {frame}");
            }
        }
    }

    #[test]
    fn absent_suffix_is_ignored() {
        apply(None, &mut GameLogic::new()).expect("apply");
    }
}

#[cfg(test)]
mod derived_ai_idle_native_tests {
    use super::*;
    #[test]
    fn typed_ai_idle_round_trips() {
        use crate::game_logic::{Player, Team, ThingTemplate};
        let mut source = GameLogic::new();
        source.add_player(Player::new(1, Team::USA, "Owner", true));
        source
            .templates
            .insert("IdleNative".into(), ThingTemplate::new("IdleNative"));
        let id = source
            .create_object_for_player("IdleNative", 1, glam::Vec3::ZERO)
            .expect("object");
        let object = source.host_object_mut(id).unwrap();
        object.jet_ai.has_pending_command = true;
        object.jet_ai.pending_resume = crate::game_logic::object::HostJetPendingResume::AiIdle;
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.jet_ai = capture_record(&source).unwrap();
        let mut restored = GameLogic::new();
        restored.add_player(Player::new(1, Team::USA, "Owner", true));
        restored
            .templates
            .insert("IdleNative".into(), ThingTemplate::new("IdleNative"));
        let restored_id = restored
            .create_object_for_player("IdleNative", 1, glam::Vec3::ZERO)
            .expect("object");
        assert_eq!(id, restored_id);
        restored.host_object_mut(id).unwrap().jet_ai = HostJetAi::default();
        apply(snapshot.lifecycle_records.jet_ai.as_ref(), &mut restored).unwrap();
        assert_eq!(
            restored.host_object(id).unwrap().jet_ai.pending_resume,
            crate::game_logic::object::HostJetPendingResume::AiIdle
        );
    }
}

#[cfg(test)]
mod typed_wire_tests {
    use super::*;

    fn sample() -> JetAiRecordSnapshot {
        JetAiRecordSnapshot {
            objects: vec![JetAiObjectSnapshot {
                object_id: 7,
                jet_ai: JetAiStateSnapshot {
                    return_to_base_frame: 77,
                    producer_location_bits: Some([(-0.0f32).to_bits(), 0, 0]),
                    targeted_by: vec![ObjectId(7)],
                    takeoff_max_lift_bits: (-0.0f32).to_bits(),
                    takeoff_runway_end_bits: Some([
                        f32::MIN_POSITIVE.to_bits(),
                        1.5f32.to_bits(),
                        (-2.25f32).to_bits(),
                    ]),
                    lockon_pos_bits: Some([0.0f32.to_bits(), 3.0f32.to_bits(), 4.0f32.to_bits()]),
                    engines_stopped: true,
                    ..Default::default()
                },
            }],
        }
    }

    #[test]
    fn typed_state_restoration_preserves_exact_float_bits() {
        let typed = sample();
        let state = &typed.objects[0].jet_ai;
        let runtime = jet_from_snapshot(state);
        assert_eq!(jet_to_snapshot(&runtime), *state);
    }

    #[test]
    fn malformed_rows_reject_duplicates_zero_ids_nonfinite_floats_and_bad_phase() {
        let mut duplicate = sample();
        duplicate.objects.push(duplicate.objects[0].clone());
        assert!(validate_typed_payload(&duplicate).is_err());
        let mut zero = sample();
        zero.objects[0].object_id = 0;
        assert!(validate_typed_payload(&zero).is_err());
        let mut nonfinite = sample();
        nonfinite.objects[0].jet_ai.takeoff_max_lift_bits = f32::NAN.to_bits();
        assert!(validate_typed_payload(&nonfinite).is_err());
        let mut nonfinite_producer = sample();
        nonfinite_producer.objects[0].jet_ai.producer_location_bits =
            Some([0, f32::INFINITY.to_bits(), 0]);
        assert!(validate_typed_payload(&nonfinite_producer).is_err());
        let mut phase = sample();
        phase.objects[0].jet_ai.rtb_landing_phase = 4;
        assert!(validate_typed_payload(&phase).is_err());
    }
}
