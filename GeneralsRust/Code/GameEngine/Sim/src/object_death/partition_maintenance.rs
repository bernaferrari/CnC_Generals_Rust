//! Partition, shroud, value, and threat maintenance (sixth C++ `Object::onDie` phase).

use super::*;

// ---------------------------------------------------------------------------
// Partition/shroud/value/threat maintenance (sixth C++ Object::onDie phase)
// ---------------------------------------------------------------------------

/// One player-list row captured by the host for partition mask construction.
/// Rows are supplied in the host's ascending player-list order; the sim walks
/// them in the same direction as the original C++ pass that needs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectDeathPartitionPlayer {
    pub player_index: u32,
    pub player_mask: u32,
    /// C++ `getControllingPlayer()->getRelationship(player->getDefaultTeam())`.
    pub relationship_to_controller: game_engine::common::game_common::Relationship,
}

/// Host-observed object, relationship, and stamp facts for partition maintenance.
///
/// Stamp presence is semantic rather than representation-specific. Main may
/// store look/cover receipts centrally and may combine value+threat cell
/// mutation into one scalar receipt; it still reports the two C++ receipt
/// slots independently here.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectDeathPartitionFacts {
    /// The object birth whose earlier death phases ran is still installed.
    pub exact_instance_live: bool,
    /// The admitted Object::onDie callback has started for this birth.
    pub on_die_started: bool,
    /// C++ `getPosition()` at this synchronous boundary, in object/world axes.
    pub position: glam::Vec3,
    /// C++ controlling player's mask. `None` suppresses controller-owned add phases.
    pub controlling_player_mask: Option<u32>,
    /// C++ controlling player's PlayerList index. `getPlayersWithRelationship`
    /// skips the source player even if its stored self-relation is hostile.
    pub controlling_player_index: Option<u32>,
    /// Every player visible to the partition pass, in ascending player-list order.
    pub players: Vec<ObjectDeathPartitionPlayer>,
    /// C++ `m_visionSpiedMask`; ORed into the ordinary look mask.
    pub vision_spied_mask: u32,
    /// C++ `isDestroyed()`.
    pub destroyed: bool,
    /// C++ `isEffectivelyDead()`.
    pub effectively_dead: bool,
    /// C++ `OBJECT_STATUS_UNDER_CONSTRUCTION`.
    pub under_construction: bool,
    /// C++ `OBJECT_STATUS_STEALTHED`.
    pub stealthed: bool,
    /// C++ `OBJECT_STATUS_DETECTED`.
    pub detected: bool,
    /// C++ `OBJECT_STATUS_DISGUISED`.
    pub disguised: bool,
    /// Whether C++ `getContainedBy()` is non-null.
    pub contained: bool,
    /// Whether that container's contain module is garrisonable or absent.
    pub container_garrisonable: bool,
    /// C++ `getShroudClearingRange()` after under-construction adjustment.
    pub shroud_clearing_range: f32,
    /// C++ `getVisionRange()`.
    pub vision_range: f32,
    /// C++ `getShroudRange()`.
    pub shroud_range: f32,
    /// C++ `getTemplate()->getShroudRevealToAllRange()`.
    pub shroud_reveal_to_all_range: f32,
    /// C++ `isKindOf(KINDOF_REVEAL_TO_ALL)`.
    pub reveal_to_all: bool,
    /// C++ `friend_getBuildCost()` / value-affect payload.
    pub build_cost: u32,
    /// C++ `getThreatValue()` payload.
    pub threat_value: u32,
    /// Whether C++ `m_partitionLastLook` is valid.
    pub look_stamp_present: bool,
    /// Whether C++ `m_partitionRevealAllLastLook` is valid.
    pub reveal_all_stamp_present: bool,
    /// Whether C++ `m_partitionLastShroud` is valid.
    pub shroud_stamp_present: bool,
    /// Whether C++ `m_partitionLastValue` is valid.
    pub value_stamp_present: bool,
    /// Whether C++ `m_partitionLastThreat` is valid.
    pub threat_stamp_present: bool,
}

/// One ordered partition-maintenance effect. Hosts own all service mutation;
/// sim owns emission order and every admission/gating decision leading to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ObjectDeathPartitionEffect {
    /// Rust adaptation: publish the exact position before refreshing receipts.
    PublishPosition { position: glam::Vec3 },
    /// C++ `unlook()` for `m_partitionLastLook`.
    UndoLook,
    /// C++ `unlook()` for `m_partitionRevealAllLastLook`. This is nested under
    /// the normal-look validity gate in the original and is emitted only there.
    UndoRevealAllLook,
    /// C++ `unshroud()`.
    UndoShroudCover,
    /// C++ `shroud()` / `doShroudCover`.
    ApplyShroudCover {
        position: glam::Vec3,
        range: f32,
        mask: u32,
    },
    /// C++ ordinary `look()` / `doShroudReveal`.
    ApplyLook {
        position: glam::Vec3,
        range: f32,
        mask: u32,
    },
    /// C++ template `ShroudRevealToAllRange` reveal inside `look()`.
    ApplyRevealAllLook {
        position: glam::Vec3,
        range: f32,
        mask: u32,
    },
    /// C++ `removeValue()`.
    UndoValueAffect,
    /// C++ `addValue()` / `doValueAffect`.
    ApplyValueAffect {
        position: glam::Vec3,
        range: f32,
        mask: u32,
        value: u32,
    },
    /// C++ `removeThreat()`.
    UndoThreatAffect,
    /// C++ `addThreat()` / `doThreatAffect`.
    ApplyThreatAffect {
        position: glam::Vec3,
        range: f32,
        mask: u32,
        threat: u32,
    },
}

/// Result of the portable partition-maintenance decision chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectDeathPartitionMaintenanceOutcome {
    /// The dying object is missing, replaced, or never entered onDie.
    NotAdmitted,
    /// The exact maintenance chain ran. `effects` includes position publication
    /// and excludes no-op undo phases whose stamps were invalid.
    Maintained { effects: usize },
}

/// Owning-world surface for partition maintenance facts and effects.
pub trait ObjectDeathPartitionMaintenanceHost {
    /// Read all object, relationship, and receipt facts after spawn notification.
    fn object_death_partition_facts(
        &mut self,
        object_id: ObjectID,
    ) -> Option<ObjectDeathPartitionFacts>;

    /// Execute one effect in the order supplied by the sim executor.
    fn apply_object_death_partition_effect(
        &mut self,
        object_id: ObjectID,
        effect: ObjectDeathPartitionEffect,
    ) -> GameLogicResult<()>;
}

fn mask_in_reverse_player_order(
    players: &[ObjectDeathPartitionPlayer],
    accept: impl Fn(game_engine::common::game_common::Relationship) -> bool,
) -> u32 {
    let mut mask = 0;
    // Object::look and Object::shroud iterate ThePlayerList from last to first.
    for player in players.iter().rev() {
        if accept(player.relationship_to_controller) {
            mask |= player.player_mask;
        }
    }
    mask
}

fn mask_in_player_order(
    players: &[ObjectDeathPartitionPlayer],
    controlling_player_index: Option<u32>,
    accept: impl Fn(game_engine::common::game_common::Relationship) -> bool,
) -> u32 {
    let mut mask = 0;
    // PlayerList::getPlayersWithRelationship iterates first to last for the
    // reveal-to-enemies/neutral mask and skips the source player before the
    // relationship filter. OR is commutative, but preserving the original
    // traversal and source-player exclusion keeps the ownership decision exact.
    for player in players {
        if Some(player.player_index) == controlling_player_index {
            continue;
        }
        if accept(player.relationship_to_controller) {
            mask |= player.player_mask;
        }
    }
    mask
}

fn plan_object_death_partition_effects(
    facts: &ObjectDeathPartitionFacts,
) -> Vec<ObjectDeathPartitionEffect> {
    use game_engine::common::game_common::Relationship;
    let mut effects = Vec::with_capacity(11);
    let position = facts.position;
    effects.push(ObjectDeathPartitionEffect::PublishPosition { position });

    // handleShroud: unlook, unshroud, shroud, look. C++ unlook returns before
    // examining the reveal-all receipt whenever the ordinary look receipt is
    // invalid; preserve that exact coupled gate.
    if facts.look_stamp_present {
        effects.push(ObjectDeathPartitionEffect::UndoLook);
        if facts.reveal_all_stamp_present {
            effects.push(ObjectDeathPartitionEffect::UndoRevealAllLook);
        }
    }
    if facts.shroud_stamp_present {
        effects.push(ObjectDeathPartitionEffect::UndoShroudCover);
    }

    let allies_reverse = mask_in_reverse_player_order(&facts.players, |relationship| {
        relationship == Relationship::Allies
    });
    let non_allies_reverse = mask_in_reverse_player_order(&facts.players, |relationship| {
        relationship != Relationship::Allies
    });
    let enemies_neutral_forward = mask_in_player_order(
        &facts.players,
        facts.controlling_player_index,
        |relationship| matches!(relationship, Relationship::Enemies | Relationship::Neutral),
    );

    // Object::shroud checks controller, UNDER_CONSTRUCTION, effectively-dead,
    // and positive ShroudRange. Unlike look, DESTROYED alone is not a gate.
    if facts.controlling_player_mask.is_some()
        && !facts.under_construction
        && !facts.effectively_dead
        && facts.shroud_range > 0.0
    {
        effects.push(ObjectDeathPartitionEffect::ApplyShroudCover {
            position,
            range: facts.shroud_range,
            mask: non_allies_reverse,
        });
    }

    // Object::look checks controller, DESTROYED, effectively-dead, and the
    // non-garrisonable container gate before either reveal branch.
    let look_outer_admitted = facts.controlling_player_mask.is_some()
        && !facts.destroyed
        && !facts.effectively_dead
        && !(facts.contained && !facts.container_garrisonable);
    if look_outer_admitted {
        if facts.shroud_clearing_range > 0.0 {
            let mask = if facts.reveal_to_all {
                u32::from(game_engine::common::game_common::PLAYERMASK_ALL)
            } else {
                allies_reverse | facts.vision_spied_mask
            };
            effects.push(ObjectDeathPartitionEffect::ApplyLook {
                position,
                range: facts.shroud_clearing_range,
                mask,
            });
        }
        let stealthed_and_not_detected = facts.stealthed && !facts.detected && !facts.disguised;
        if facts.shroud_reveal_to_all_range > 0.0
            && !facts.under_construction
            && !stealthed_and_not_detected
        {
            effects.push(ObjectDeathPartitionEffect::ApplyRevealAllLook {
                position,
                range: facts.shroud_reveal_to_all_range,
                mask: enemies_neutral_forward,
            });
        }
    }

    // handleValueMap then handleThreatMap. Their add gates are identical in
    // C++; they remain distinct semantic operations even when a host stores a
    // unified scalar receipt.
    if facts.value_stamp_present {
        effects.push(ObjectDeathPartitionEffect::UndoValueAffect);
    }
    let scalar_add_admitted = facts.controlling_player_mask.is_some()
        && !facts.under_construction
        && !facts.effectively_dead
        && facts.shroud_clearing_range > 0.0;
    if scalar_add_admitted {
        effects.push(ObjectDeathPartitionEffect::ApplyValueAffect {
            position,
            range: facts.vision_range,
            mask: facts.controlling_player_mask.unwrap_or(0),
            value: facts.build_cost,
        });
    }
    if facts.threat_stamp_present {
        effects.push(ObjectDeathPartitionEffect::UndoThreatAffect);
    }
    if scalar_add_admitted {
        effects.push(ObjectDeathPartitionEffect::ApplyThreatAffect {
            position,
            range: facts.vision_range,
            mask: facts.controlling_player_mask.unwrap_or(0),
            threat: facts.threat_value,
        });
    }
    effects
}

/// Execute C++ Object::onDie's partition cell maintenance phase.
///
/// The sim owns stamp validity ordering, controller/ally/enemy mask selection,
/// container/stealth/under-construction/death gates, and value-before-threat
/// sequencing. The host owns every partition/shroud/scalar mutation and may
/// represent value+threat as one receipt when their observable gates coincide.
pub fn execute_object_death_partition_maintenance<H>(
    host: &mut H,
    object_id: ObjectID,
) -> GameLogicResult<ObjectDeathPartitionMaintenanceOutcome>
where
    H: ObjectDeathPartitionMaintenanceHost + ?Sized,
{
    let Some(facts) = host.object_death_partition_facts(object_id) else {
        return Ok(ObjectDeathPartitionMaintenanceOutcome::NotAdmitted);
    };
    if !facts.exact_instance_live || !facts.on_die_started {
        return Ok(ObjectDeathPartitionMaintenanceOutcome::NotAdmitted);
    }
    let effects = plan_object_death_partition_effects(&facts);
    let count = effects.len();
    for effect in effects {
        host.apply_object_death_partition_effect(object_id, effect)?;
    }
    Ok(ObjectDeathPartitionMaintenanceOutcome::Maintained { effects: count })
}

#[cfg(test)]
mod partition_maintenance_tests {
    use super::*;
    use game_engine::common::game_common::Relationship;

    #[derive(Debug, Clone, PartialEq)]
    enum Event {
        Facts(ObjectID),
        Effect(ObjectID, ObjectDeathPartitionEffect),
    }

    struct Host {
        facts: Option<ObjectDeathPartitionFacts>,
        events: Vec<Event>,
    }

    impl Host {
        fn facts() -> ObjectDeathPartitionFacts {
            ObjectDeathPartitionFacts {
                exact_instance_live: true,
                on_die_started: true,
                position: glam::Vec3::new(10.0, 20.0, 30.0),
                controlling_player_mask: Some(1 << 0),
                controlling_player_index: Some(0),
                players: vec![
                    ObjectDeathPartitionPlayer {
                        player_index: 0,
                        player_mask: 1 << 0,
                        relationship_to_controller: Relationship::Allies,
                    },
                    ObjectDeathPartitionPlayer {
                        player_index: 1,
                        player_mask: 1 << 1,
                        relationship_to_controller: Relationship::Enemies,
                    },
                    ObjectDeathPartitionPlayer {
                        player_index: 2,
                        player_mask: 1 << 2,
                        relationship_to_controller: Relationship::Neutral,
                    },
                    ObjectDeathPartitionPlayer {
                        player_index: 3,
                        player_mask: 1 << 3,
                        relationship_to_controller: Relationship::Allies,
                    },
                ],
                vision_spied_mask: 1 << 4,
                destroyed: false,
                effectively_dead: false,
                under_construction: false,
                stealthed: false,
                detected: false,
                disguised: false,
                contained: false,
                container_garrisonable: true,
                shroud_clearing_range: 80.0,
                vision_range: 120.0,
                shroud_range: 30.0,
                shroud_reveal_to_all_range: 40.0,
                reveal_to_all: false,
                build_cost: 700,
                threat_value: 90,
                look_stamp_present: true,
                reveal_all_stamp_present: true,
                shroud_stamp_present: true,
                value_stamp_present: true,
                threat_stamp_present: true,
            }
        }

        fn new() -> Self {
            Self {
                facts: Some(Self::facts()),
                events: Vec::new(),
            }
        }

        fn effects(&self) -> Vec<ObjectDeathPartitionEffect> {
            self.events
                .iter()
                .filter_map(|event| match event {
                    Event::Effect(_, effect) => Some(*effect),
                    _ => None,
                })
                .collect()
        }
    }

    impl ObjectDeathPartitionMaintenanceHost for Host {
        fn object_death_partition_facts(
            &mut self,
            object_id: ObjectID,
        ) -> Option<ObjectDeathPartitionFacts> {
            self.events.push(Event::Facts(object_id));
            self.facts.clone()
        }

        fn apply_object_death_partition_effect(
            &mut self,
            object_id: ObjectID,
            effect: ObjectDeathPartitionEffect,
        ) -> GameLogicResult<()> {
            self.events.push(Event::Effect(object_id, effect));
            Ok(())
        }
    }

    #[test]
    fn maintenance_effects_follow_cpp_unlook_unshroud_reapply_and_scalar_order() {
        let mut host = Host::new();
        let position = glam::Vec3::new(10.0, 20.0, 30.0);
        assert_eq!(
            execute_object_death_partition_maintenance(&mut host, 11).unwrap(),
            ObjectDeathPartitionMaintenanceOutcome::Maintained { effects: 11 }
        );
        assert_eq!(
            host.effects(),
            [
                ObjectDeathPartitionEffect::PublishPosition { position },
                ObjectDeathPartitionEffect::UndoLook,
                ObjectDeathPartitionEffect::UndoRevealAllLook,
                ObjectDeathPartitionEffect::UndoShroudCover,
                ObjectDeathPartitionEffect::ApplyShroudCover {
                    position,
                    range: 30.0,
                    mask: (1 << 1) | (1 << 2),
                },
                ObjectDeathPartitionEffect::ApplyLook {
                    position,
                    range: 80.0,
                    mask: (1 << 0) | (1 << 3) | (1 << 4),
                },
                ObjectDeathPartitionEffect::ApplyRevealAllLook {
                    position,
                    range: 40.0,
                    mask: (1 << 1) | (1 << 2),
                },
                ObjectDeathPartitionEffect::UndoValueAffect,
                ObjectDeathPartitionEffect::ApplyValueAffect {
                    position,
                    range: 120.0,
                    mask: 1,
                    value: 700,
                },
                ObjectDeathPartitionEffect::UndoThreatAffect,
                ObjectDeathPartitionEffect::ApplyThreatAffect {
                    position,
                    range: 120.0,
                    mask: 1,
                    threat: 90,
                },
            ]
        );
        assert_eq!(host.events.first(), Some(&Event::Facts(11)));
    }

    #[test]
    fn death_suppresses_reapplication_but_retires_existing_receipts() {
        let mut host = Host::new();
        host.facts.as_mut().unwrap().effectively_dead = true;
        host.facts.as_mut().unwrap().destroyed = true;
        assert_eq!(
            execute_object_death_partition_maintenance(&mut host, 11).unwrap(),
            ObjectDeathPartitionMaintenanceOutcome::Maintained { effects: 6 }
        );
        assert_eq!(
            host.effects(),
            [
                ObjectDeathPartitionEffect::PublishPosition {
                    position: glam::Vec3::new(10.0, 20.0, 30.0),
                },
                ObjectDeathPartitionEffect::UndoLook,
                ObjectDeathPartitionEffect::UndoRevealAllLook,
                ObjectDeathPartitionEffect::UndoShroudCover,
                ObjectDeathPartitionEffect::UndoValueAffect,
                ObjectDeathPartitionEffect::UndoThreatAffect,
            ]
        );
    }

    #[test]
    fn invalid_normal_look_receipt_gates_reveal_all_undo_exactly_like_cpp() {
        let mut host = Host::new();
        host.facts.as_mut().unwrap().look_stamp_present = false;
        host.facts.as_mut().unwrap().effectively_dead = true;
        execute_object_death_partition_maintenance(&mut host, 11).unwrap();
        assert!(
            !host.effects().iter().any(|effect| matches!(
                effect,
                ObjectDeathPartitionEffect::UndoLook
                    | ObjectDeathPartitionEffect::UndoRevealAllLook
            )),
            "reveal-all undo is nested inside the ordinary unlook validity gate"
        );
    }

    #[test]
    fn look_gates_are_distinct_for_container_construction_stealth_and_reveal_all() {
        let mut host = Host::new();
        let facts = host.facts.as_mut().unwrap();
        facts.contained = true;
        facts.container_garrisonable = false;
        facts.shroud_range = 0.0;
        facts.value_stamp_present = false;
        facts.threat_stamp_present = false;
        execute_object_death_partition_maintenance(&mut host, 11).unwrap();
        assert!(
            !host.effects().iter().any(|effect| matches!(
                effect,
                ObjectDeathPartitionEffect::ApplyLook { .. }
                    | ObjectDeathPartitionEffect::ApplyRevealAllLook { .. }
            )),
            "non-garrisonable containment suppresses the entire look outer branch"
        );

        let mut host = Host::new();
        let facts = host.facts.as_mut().unwrap();
        facts.stealthed = true;
        facts.detected = false;
        facts.disguised = false;
        facts.value_stamp_present = false;
        facts.threat_stamp_present = false;
        execute_object_death_partition_maintenance(&mut host, 11).unwrap();
        assert!(
            host.effects()
                .iter()
                .any(|effect| matches!(effect, ObjectDeathPartitionEffect::ApplyLook { .. }))
        );
        assert!(!host.effects().iter().any(|effect| matches!(
            effect,
            ObjectDeathPartitionEffect::ApplyRevealAllLook { .. }
        )));

        let mut host = Host::new();
        host.facts.as_mut().unwrap().reveal_to_all = true;
        execute_object_death_partition_maintenance(&mut host, 11).unwrap();
        assert!(host.effects().iter().any(|effect| matches!(
            effect,
            ObjectDeathPartitionEffect::ApplyLook { mask, .. }
                if *mask == u32::from(game_engine::common::game_common::PLAYERMASK_ALL)
        )));
    }

    #[test]
    fn reveal_to_enemy_mask_skips_controller_even_with_hostile_self_relation() {
        let mut host = Host::new();
        host.facts.as_mut().unwrap().players[0].relationship_to_controller = Relationship::Enemies;
        execute_object_death_partition_maintenance(&mut host, 11).unwrap();
        let reveal_mask = host
            .effects()
            .into_iter()
            .find_map(|effect| match effect {
                ObjectDeathPartitionEffect::ApplyRevealAllLook { mask, .. } => Some(mask),
                _ => None,
            })
            .unwrap();
        assert_eq!(reveal_mask & 1, 0);
        assert_ne!(reveal_mask & (1 << 1), 0);
    }

    #[test]
    fn missing_replaced_or_unstarted_death_never_publishes_or_mutates() {
        for facts in [
            None,
            Some(ObjectDeathPartitionFacts {
                exact_instance_live: false,
                ..Host::facts()
            }),
            Some(ObjectDeathPartitionFacts {
                on_die_started: false,
                ..Host::facts()
            }),
        ] {
            let mut host = Host::new();
            host.facts = facts;
            assert_eq!(
                execute_object_death_partition_maintenance(&mut host, 11).unwrap(),
                ObjectDeathPartitionMaintenanceOutcome::NotAdmitted
            );
            assert_eq!(host.events, [Event::Facts(11)]);
        }
    }
}
