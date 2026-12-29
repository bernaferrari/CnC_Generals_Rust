//! Object continuations for SpecialAbilityUpdate and HijackerUpdate.

use super::object_lifecycle::ObjectLifecycleSnapshot;
use crate::game_logic::host_hero_abilities::{SpecialAbilityChannel, SpecialAbilityKind, SpecialAbilityPhase};
use crate::game_logic::{GameLogic, Object, ObjectId, PendingSpecialAbility};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::hijacker::HijackerState;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ObjectAbilitySnapshot {
    pub(crate) capture_flash_phase: f32,
    pub(crate) charge_plant_unpack: Option<f32>,
    pub(crate) plant_channel: Option<SpecialAbilityChannel>,
    pub(crate) pending_plant: Option<PendingPlant>,
    pub(crate) using_ability: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum PendingPlant {
    Timed(ObjectId),
    Remote(ObjectId),
}

impl PendingPlant {
    fn target(self) -> ObjectId {
        match self {
            Self::Timed(target) | Self::Remote(target) => target,
        }
    }

    fn ability(self) -> PendingSpecialAbility {
        match self {
            Self::Timed(target_id) => PendingSpecialAbility::PlantTimedDemoCharge { target_id },
            Self::Remote(target_id) => PendingSpecialAbility::PlantRemoteDemoCharge { target_id },
        }
    }
}

fn is_plant(kind: SpecialAbilityKind) -> bool {
    matches!(
        kind,
        SpecialAbilityKind::PlantTimed | SpecialAbilityKind::PlantRemote
    )
}

impl ObjectAbilitySnapshot {
    pub(super) fn capture(world: &GameLogic, object: &Object) -> Option<Self> {
        let plant_channel = world
            .hero_abilities()
            .ability_channel(object.id)
            .copied()
            .filter(|channel| is_plant(channel.kind));
        let pending_plant = match world.pending_special_ability(object.id) {
            Some(PendingSpecialAbility::PlantTimedDemoCharge { target_id }) => {
                Some(PendingPlant::Timed(target_id))
            }
            Some(PendingSpecialAbility::PlantRemoteDemoCharge { target_id }) => {
                Some(PendingPlant::Remote(target_id))
            }
            _ => None,
        };
        let charge_plant_unpack = object.abilities.interactions.charge_plant_unpack_remaining_seconds.or_else(|| {
            plant_channel
                .filter(|channel| channel.phase == SpecialAbilityPhase::Unpacking)
                .map(|channel| channel.remaining_seconds)
        });
        (object.abilities.interactions.capture_channel.is_some()
            || object.abilities.interactions.capture_flash_phase.to_bits() != 0
            || charge_plant_unpack.is_some()
            || plant_channel.is_some()
            || pending_plant.is_some())
        .then_some(Self {
            capture_flash_phase: object.abilities.interactions.capture_flash_phase,
            charge_plant_unpack,
            plant_channel,
            pending_plant,
            using_ability: object.status.using_ability,
        })
    }

    pub(super) fn apply(self, id: ObjectId, world: &mut GameLogic) {
        if let Some(plant) = self.pending_plant {
            world.restore_pending_special_ability(id, plant.ability());
        }
        if let Some(channel) = self.plant_channel {
            world.hero_abilities_mut().set_ability_channel(id, channel);
        }
        if let Some(object) = world.host_object_mut(id) {
            object.abilities.interactions.capture_flash_phase = self.capture_flash_phase;
            object.abilities.interactions.charge_plant_unpack_remaining_seconds = self.charge_plant_unpack.or_else(|| {
                self.plant_channel
                    .filter(|channel| channel.phase == SpecialAbilityPhase::Unpacking)
                    .map(|channel| channel.remaining_seconds)
            });
            object.set_status_using_ability(self.using_ability);
        }
    }
}

impl ObjectLifecycleSnapshot {
    pub(super) fn validate_ability_state(&self) -> SaveLoadResult<()> {
        let valid_duration = |remaining: f32| remaining.is_finite() && remaining >= 0.0;
        if self
            .behaviors
            .capture_channel
            .is_some_and(|channel| !valid_duration(channel.remaining_seconds))
        {
            return Err(corrupted("invalid capture duration"));
        }
        if let Some(ability) = self.special_ability {
            if !ability.capture_flash_phase.is_finite() {
                return Err(corrupted("non-finite capture flash phase"));
            }
            if ability
                .charge_plant_unpack
                .is_some_and(|remaining| !valid_duration(remaining))
            {
                return Err(corrupted("invalid charge planting duration"));
            }
            if ability.plant_channel.is_some_and(|channel| {
                !is_plant(channel.kind)
                    || channel.target_id.0 == 0
                    || !valid_duration(channel.remaining_seconds)
            }) || ability
                .pending_plant
                .is_some_and(|plant| plant.target().0 == 0)
            {
                return Err(corrupted("invalid charge planting state"));
            }
        }
        if let Some(hijacker) = self.hijacker {
            if hijacker.vehicle_id.is_some_and(|vehicle| vehicle.0 == 0)
                || hijacker
                    .eject_pos
                    .is_some_and(|pos| !pos.into_iter().all(f32::is_finite))
            {
                return Err(corrupted("invalid hijacker vehicle or eject position"));
            }
        }
        Ok(())
    }
}

pub(super) fn restore_hijacker(id: ObjectId, saved: HijackerState, world: &mut GameLogic) {
    let frame = world.timing.frame;
    let vehicle_alive = saved.vehicle_id.is_some_and(|vehicle| {
        world
            .host_object(vehicle)
            .is_some_and(|vehicle| vehicle.is_alive())
    });
    let Some((object, _, audio, partition)) = world.host_object_attack_audio_partition_mut(id)
    else {
        return;
    };
    if saved.in_vehicle {
        let Some(vehicle) = saved.vehicle_id.filter(|_| vehicle_alive) else {
            return;
        };
        object.begin_hijacker_in_vehicle_with_partition_owner(
            vehicle,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(audio),
            partition,
        );
    }
    object.abilities.interactions.hijacker = saved.into();
}

fn corrupted(message: &str) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("object ability continuation: {message}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_hero_abilities::{
        SpecialAbilityChannel, SpecialAbilityKind, SpecialAbilityPhase,
    };
    use crate::game_logic::{
        AIState, CaptureChannelPhase, CaptureChannelState, Player, Team, ThingTemplate,
    };
    use glam::Vec3;

    /// Ranger, Burton and the barracks come from authored INI in every world;
    /// the infantry own AIUpdateInterface so their AI state is saved and restored.
    fn admit_ability_owners(world: &mut GameLogic) {
        use crate::fixture_content::{FixtureObject, admit_fixture_objects};
        admit_fixture_objects(
            world,
            &[
                FixtureObject::new("USARanger")
                    .kind_of("INFANTRY SELECTABLE")
                    .health(100.0)
                    .walker(),
                FixtureObject::new("AmericaColonelBurton")
                    .kind_of("INFANTRY SELECTABLE")
                    .health(100.0)
                    .walker(),
                FixtureObject::new("AmericaBarracks")
                    .kind_of("STRUCTURE")
                    .health(1000.0),
            ],
        );
    }

    #[test]
    fn snapshot_round_trips_capture_channel_and_c4_unpack() {
        let mut source = GameLogic::new();
        admit_ability_owners(&mut source);
        source.add_player(Player::new(0, Team::USA, "USA", true));

        let ranger_id = source
            .create_object("USARanger", Team::USA, Vec3::new(10.0, 0.0, 8.0))
            .expect("ranger");
        let burton_id = source
            .create_object("AmericaColonelBurton", Team::USA, Vec3::new(14.0, 0.0, 8.0))
            .expect("burton");
        let barracks_id = source
            .create_object("AmericaBarracks", Team::USA, Vec3::new(40.0, 0.0, 8.0))
            .expect("barracks");
        let idle_ranger_id = source
            .create_object("USARanger", Team::USA, Vec3::new(8.0, 0.0, 16.0))
            .expect("idle ranger");
        source
            .host_object_mut(idle_ranger_id)
            .unwrap()
            .abilities.interactions.capture_flash_phase = 0.75;

        let frame = source.timing.frame;
        {
            let (ranger, audio) = source
                .host_object_and_audio_events_mut(ranger_id)
                .expect("ranger");
            ranger.abilities.interactions.capture_channel = Some(CaptureChannelState {
                phase: CaptureChannelPhase::Preparing,
                remaining_seconds: 1.25,
            });
            ranger.abilities.interactions.capture_flash_phase = 1.75;
            ranger.set_ai_state(
                AIState::Capturing,
                frame,
                &mut crate::game_logic::ObjectAudio::queue(audio),
            );
            ranger.set_status_using_ability(true);
            ranger.targeting.target = Some(barracks_id);
        }
        {
            let (burton, audio) = source
                .host_object_and_audio_events_mut(burton_id)
                .expect("burton");
            burton.abilities.interactions.charge_plant_unpack_remaining_seconds = Some(2.2);
            burton.set_ai_state(
                AIState::SpecialAbility,
                frame,
                &mut crate::game_logic::ObjectAudio::queue(audio),
            );
            burton.set_status_using_ability(true);
            burton.targeting.target = Some(barracks_id);
        }
        source.queue_pending_special_ability(
            burton_id,
            PendingSpecialAbility::PlantTimedDemoCharge {
                target_id: barracks_id,
            },
        );
        source.hero_abilities_mut().set_ability_channel(
            burton_id,
            SpecialAbilityChannel::new(
                SpecialAbilityKind::PlantTimed,
                barracks_id,
                SpecialAbilityPhase::Unpacking,
                2_200,
            ),
        );

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let snapshot =
            super::super::WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();

        let mut restored = GameLogic::new();
        admit_ability_owners(&mut restored);
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded_ranger = restored.host_object(ranger_id).expect("restored ranger");
        assert_eq!(
            loaded_ranger.abilities.interactions.capture_channel,
            Some(CaptureChannelState {
                phase: CaptureChannelPhase::Preparing,
                remaining_seconds: 1.25,
            }),
            "capture_channel must survive load"
        );
        assert!(
            loaded_ranger.status.using_ability,
            "IS_USING_ABILITY must survive with the capture channel"
        );
        assert_eq!(loaded_ranger.ai_state(), AIState::Capturing);
        assert_eq!(loaded_ranger.abilities.interactions.capture_flash_phase, 1.75);
        let idle_ranger = restored.host_object(idle_ranger_id).unwrap();
        assert!(idle_ranger.abilities.interactions.capture_channel.is_none());
        assert_eq!(idle_ranger.abilities.interactions.capture_flash_phase, 0.75);

        let loaded_burton = restored.host_object(burton_id).expect("restored burton");
        assert_eq!(
            loaded_burton.abilities.interactions.charge_plant_unpack_remaining_seconds,
            Some(2.2),
            "m_animFrames charge-plant unpack must survive load"
        );
        let leftover = restored
            .hero_abilities()
            .ability_channel(burton_id)
            .copied()
            .expect("leftover plant channel");
        assert_eq!(leftover.kind, SpecialAbilityKind::PlantTimed);
        assert_eq!(leftover.phase, SpecialAbilityPhase::Unpacking);
        assert!((leftover.remaining_seconds - 2.2).abs() < 1e-3);
        assert_eq!(leftover.target_id, barracks_id);
        assert_eq!(
            restored.pending_special_ability(burton_id),
            Some(PendingSpecialAbility::PlantTimedDemoCharge {
                target_id: barracks_id,
            }),
            "pending plant must remain so SpecialAbility tick continues"
        );
    }

    #[test]
    fn snapshot_round_trips_hijacker_in_vehicle_linkage() {
        let mut source = GameLogic::new();
        let mut hijacker = ThingTemplate::new("GLAHijacker");
        hijacker
            .add_kind_of(crate::game_logic::KindOf::Infantry)
            .add_kind_of(crate::game_logic::KindOf::Selectable);
        source.definitions.templates.insert("GLAHijacker".to_string(), hijacker);
        let mut tank = ThingTemplate::new("AmericaTankCrusader");
        tank.add_kind_of(crate::game_logic::KindOf::Vehicle)
            .add_kind_of(crate::game_logic::KindOf::Selectable);
        source
            .definitions.templates
            .insert("AmericaTankCrusader".to_string(), tank);
        source.add_player(Player::new(0, Team::GLA, "GLA", true));

        let hid = source
            .create_object("GLAHijacker", Team::GLA, Vec3::new(4.0, 0.0, 6.0))
            .expect("hijacker");
        let vid = source
            .create_object("AmericaTankCrusader", Team::GLA, Vec3::new(8.0, 0.0, 6.0))
            .expect("tank");
        let frame = source.timing.frame;
        {
            let (tank, _, audio, partition) = source
                .host_object_attack_audio_partition_mut(vid)
                .expect("tank");
            tank.apply_hijacked_from_with_partition_owner(
                None,
                frame,
                &mut crate::game_logic::ObjectAudio::queue(audio),
                partition,
            );
        }
        {
            let (hijacker, _, audio, partition) = source
                .host_object_attack_audio_partition_mut(hid)
                .expect("hijacker");
            hijacker.begin_hijacker_in_vehicle_with_partition_owner(
                vid,
                frame,
                &mut crate::game_logic::ObjectAudio::queue(audio),
                partition,
            );
        }
        {
            let rider = source.host_object_mut(hid).expect("hijacker");
            rider.abilities.interactions.hijacker.was_airborne = true;
            rider.abilities.interactions.hijacker.eject_pos = Some([8.0, 4.0, 6.0]);
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let snapshot =
            super::super::WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        restored.definitions.templates = source.definitions.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(hid).expect("restored hijacker");
        assert_eq!(loaded.abilities.interactions.hijacker.vehicle_id, Some(vid));
        assert!(loaded.abilities.interactions.hijacker.in_vehicle);
        assert!(loaded.abilities.interactions.hijacker.update_active);
        assert!(loaded.abilities.interactions.hijacker.was_airborne);
        assert_eq!(loaded.abilities.interactions.hijacker.eject_pos, Some([8.0, 4.0, 6.0]));
        assert!(
            loaded.status.masked && loaded.display.appearance.drawable_hidden,
            "hidden rider residual must be reapplied after load"
        );
        let tank = restored.host_object(vid).expect("restored tank");
        assert!(tank.status.hijacked);
    }
}
