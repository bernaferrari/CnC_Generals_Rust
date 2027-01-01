#[derive(Debug, Clone)]
pub struct ActorLifecycle {
    /// Saved through the SpawnBehavior roster continuation.
    pub(crate) spawn_behavior: Rare<generals_sim::object::spawn_behavior::SpawnBehaviorState>,
    /// Things an object does once, when it dies.
    pub death_effects: Rare<DeathEffects>,
    /// C++ RebuildHoleBehavior per-object runtime (module presence,
    /// `m_rebuildTemplate`, worker-wait clock deadline, `m_spawnerObjectID`,
    /// `m_workerID`, `m_reconstructingID`).
    pub rebuild_hole: Rare<generals_sim::rebuild_hole::RebuildHoleState>,
    /// Receiving authored module continuation, serialized in the versioned roster.
    pub(crate) native_die_runtime: crate::game_logic::native_die_definition::NativeDieRuntime,
    pub(crate) native_lifecycle:
        Option<crate::game_logic::native_lifecycle::NativeLifecycleRuntime>,
    /// C++ SlowDeathBehavior residual; the serde state itself is sim-owned.
    pub slow_death: Option<Box<generals_sim::object::slow_death::HostSlowDeathData>>,
    pub demise: DeathSequence,
}

#[derive(Debug, Clone)]
pub struct ActorIdentity {
    /// C++ Team instance name (`Team::getName`) for script team overrides.
    pub team_instance_name: String,
    /// Session-owned runtime identity; restored from the validated team roster.
    /// Names select authored definitions but do not identify sibling instances.
    pub(crate) team_instance_id: Option<u32>,
    /// Object name
    pub name: String,
    // Command system compatibility fields
    /// Object type identifier
    pub object_type: ObjectType,
    /// Template name for identification
    pub template_name: String,
}

#[derive(Debug, Clone)]
pub struct ActorWork {
    /// C++ Object::m_producerID (hole is producer of reconstructing building).
    pub producer_id: Option<ObjectId>,
    pub construction: Construction,
    /// Canonical requested/entered Dozer task owner, initialized with Object.
    pub dozer_tasks: Rare<dozer_tasks::DozerTasks>,
    pub supply: Supply,
    pub docking: Docking,
    /// Building-specific data (present for structures)
    pub building_data: Option<Box<BuildingData>>,
    /// Resource storage for buildings
    pub stored_resources: Resources,
    /// Between a supply pile and home, see [`Object::works_beside`]. Never saved.
    pub(crate) on_supply_run: bool,
    pub production: ProductionState,
}

#[derive(Debug, Clone)]
pub struct ActorTransport {
    /// C++ `RailedTransportAIUpdate` runtime (`m_inTransit`,
    /// `m_waypointDataLoaded`, `m_currentPath`, `m_path[0..m_numPaths]`).
    pub railed_transit: Rare<generals_sim::railed_transport::RailedTransitState>,
    /// Mutable RailedTransportDockUpdate state belongs to this object.
    pub(crate) railed_dock: Rare<generals_sim::railed_transport::RailedDockState>,
    /// Tracked occupants for transports/garrisons
    pub occupants: Vec<ObjectId>,
    /// C++ parity (Object::m_containedBy): when this unit is inside a
    /// transport/garrison, stores the container's ID.  None when free.
    pub contained_by: Option<ObjectId>,
    pub passengers: PassengerHandling,
}

#[derive(Debug, Clone)]
pub struct ActorMotion {
    /// C++ PhysicsBehavior shock rotation, stun, contact, and authored shock
    /// tuning continuation.
    pub shock: generals_sim::shock::ShockPhysicsState,
    /// Present once the shared rigid physics owns this body: a wreck, a hull
    /// in its last seconds, or a piece of either.
    pub loose: Option<Box<generals_sim::body::loose::Loose>>,
    /// C++ movement yield-negotiation (m_moveOutOfWay1/2 and friends).
    pub movement_yield: generals_sim::movement_yield::MovementYieldState,
    /// C++ PhysicsBehavior runtime friction modifiers and airborne/contact flags.
    /// Authored friction and mass live in [`BodyPhysics`].
    pub physics_motion: generals_sim::physics_motion::PhysicsMotionState,
    /// C++ `Object::m_layer` — bridge/deck vs ground. Copied onto riders at exit.
    pub pathfind_layer: u8,
    pub surface: SurfaceContact,
    pub collision: CollisionResponse,
    pub blocking: BlockedMovement,
    pub physics: BodyPhysics,
    pub locomotor: LocomotorState,
    pub navigation: RouteIntent,
}

#[derive(Debug, Clone)]
pub struct ActorVeterancy {
    /// Experience system
    pub experience: Experience,
    /// C++ ExperienceTracker::m_experienceSink — forward kill XP to this object.
    pub experience_sink: Option<ObjectId>,
    /// C++ ExperienceTracker::m_experienceScalar (ctor 1.0).
    pub experience_scalar: f32,
}

#[derive(Debug, Clone)]
pub struct ActorArmament {
    /// Primary weapon
    pub weapon: Option<Weapon>,
    /// Secondary weapon slot (C++ WeaponSet SECONDARY).
    pub secondary_weapon: Option<Box<Weapon>>,
    /// Tertiary weapon slot (C++ WeaponSet TERTIARY).
    ///
    /// A missing value is intentionally distinct from PRIMARY: callers must
    /// never turn an unavailable/manual tertiary command into a primary shot.
    pub tertiary_weapon: Option<Box<Weapon>>,
    /// Object-owned C++ weapon conditions and their per-frame state.
    pub bonuses: bonuses::WeaponBonusState,
    pub upgrades: AppliedUpgrades,
    pub firing: WeaponControl,
    pub discharge: DischargeHistory,
}

#[derive(Debug, Clone, Default)]
pub struct TargetOrders {
    /// Current target
    pub target: Option<ObjectId>,
    /// Target location for ground attacks
    pub target_location: Option<Vec3>,
    /// Force attack mode
    pub force_attack: bool,
}

#[derive(Debug, Clone)]
pub struct ActorDisplay {
    pub selection_radius: f32,
    pub visual_object_generation: u64,
    /// Per-admission weak lease target for renderer-local state. Presentation
    /// snapshots retain a strong clone while frozen; when the object and its
    /// snapshots retire, RenderPipeline can reclaim generation state without
    /// dropping culled-but-live objects.
    pub visual_draw_identity_token: std::sync::Arc<()>,
    pub collapse: StructuralMotion,
    pub sounds: SoundPlayback,
    pub appearance: DrawableAppearance,
    pub visuals: DrawPublication,
}

#[derive(Debug, Clone)]
pub struct ActorAbilities {
    /// Recharge clocks and scripted targets of the special powers an object owns.
    pub special_powers: Rare<SpecialPowerTimers>,
    pub powers: PowerActivation,
    pub interactions: CaptureActions,
}

#[derive(Debug, Clone, Default)]
pub struct ActorAircraft {
    /// C++ ChinookAIUpdate (flight status / auto-land / evac / combat drop).
    pub chinook_ai: Option<Box<generals_sim::chinook::ChinookAi>>,
    /// C++ JetAIUpdate targeting, takeoff and return to base.
    pub jet_ai: Rare<HostJetAi>,
    pub flights: FlightMission,
}

#[derive(Debug, Clone, Default)]
pub struct ActorEffects {
    /// Bombs, shells, flares and charges, and the planes that carry them.
    pub payload: Rare<PayloadState>,
    /// Short-lived objects that stand for a fire, a toxic cloud, a beam or a map marker.
    pub area_effect: Rare<AreaEffectState>,
    /// Mine, demo trap or timed demo charge.
    pub mine_data: Option<Box<crate::game_logic::host_mines::HostMineData>>,
}

#[derive(Debug, Clone)]
pub struct ActorSensors {
    /// StealthDetectorUpdate configuration and current scan deadline.
    pub detector: Rare<generals_sim::stealth_detector::DetectorState>,
    pub stealth_update: generals_sim::object::stealth_update::StealthUpdateRuntime,
    /// What a disguised unit looks like now, and what it is turning into.
    pub disguise: Rare<DisguiseState>,
    pub concealment: StealthAccess,
    pub vision: SightProjection,
}

#[derive(Debug, Clone)]
pub struct ActorTurrets {
    /// C++ TurretAI pose / state-machine (primary turret, index 0).
    pub turret_ai: turret_ai_state::TurretAiState,
    pub(crate) turret_runtime: turret_runtime::HostTurretExtra,
    /// C++ `AIUpdateInterface::m_turretAI[TURRET_ALT]` (AIUpdate.cpp:112-113):
    /// second TurretAI seeded from the `AltTurret` block. Index 0 stays
    /// `turret_runtime`; `None` for primary-only templates.
    pub(crate) alt_turret_runtime: Option<Box<turret_runtime::HostTurretExtra>>,
    /// C++ `m_turretAI[TURRET_ALT]` pose / state-machine memory.
    /// Paired with `alt_turret_runtime`; `None` for
    /// primary-only templates. In-memory only
    /// so primary save shape is unchanged.
    pub(crate) alt_turret_ai: Option<Box<turret_ai_state::TurretAiState>>,
}

#[derive(Debug, Clone)]
pub struct ActorCondition {
    pub damage: DamageResponse,
    pub healing: HealingSources,
}

impl ActorLifecycle {
    /// True when any lifetime, slow-death, pending FX, or native lifecycle
    /// state requires the object to keep ticking.
    pub fn prevents_sleep(&self) -> bool {
        self.demise.lifetime_update.is_some()
            || self.slow_death.is_some()
            || self.death_effects.pending_death_fx.is_some()
            || !self.death_effects.pending_transition_damage_fx.is_empty()
            || self
                .native_lifecycle
                .as_ref()
                .is_some_and(|l| !l.states.is_empty())
    }
}

impl ActorTransport {
    /// True when containment, battle-bus/assault transport behavior, door
    /// motion, or an entry pulse prevents settling. Callers must also check
    /// `Object::contained_unit_ids()` so garrisoned structures stay awake.
    pub fn prevents_sleep(&self) -> bool {
        self.contained_by.is_some()
            || self.passengers.is_battle_bus_transport
            || self.passengers.assault_transport.is_some()
            || self.passengers.containment_door.remaining() != 0
            || self.passengers.player_who_entered.is_some()
    }
}

impl ActorMotion {
    /// True when physics, terrain height, pathfinding, blocking, shock, yield,
    /// or locomotor state prevents settling. Checks both
    /// `(position_y - ground_height).abs() > 0.01` and `position_y > ground_height`
    /// so `(0.0, 0.01]` above terrain keeps the unit awake.
    pub fn prevents_sleep(&self, position_y: f32, velocity_sq: f32) -> bool {
        velocity_sq > 1e-6
            || self.physics.pending_velocity_change != glam::Vec3::ZERO
            || (position_y - self.surface.ground_height).abs() > 0.01
            || position_y > self.surface.ground_height
            || self.loose.is_some()
            || self.physics.crash_skid.is_some()
            || self.navigation.is_attack_path
            || self.navigation.waiting_for_path
            || self.navigation.pending_quick_path_goal
            || self.navigation.queue_for_path_frame != 0
            || self.navigation.movement_goal_object.is_some()
            || self.shock.stun_frames != 0
            || self.collision.landing_bounce.audio_pending != 0
            || self.physics_motion.allow_to_fall
            || self.physics_motion.pending_ground_collide
            || self.movement_yield.move_away_frames != 0
            || self.blocking.is_blocked_and_stuck
            || self.locomotor.min_speed > 0.
            || self.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
    }
}

impl ActorArmament {
    /// True when missing primary weapon, pending radar-upgrade edges, active
    /// reloads, delayed fire, frenzy, discharge timers, or recent shots prevent
    /// settling.
    pub fn prevents_sleep(&self, frame: u32) -> bool {
        self.weapon.is_none()
            || !self
                .upgrades
                .applied_modules
                .pending_radar_disabled_edges
                .is_empty()
            || self.firing.pending_weapon_fire_commit.is_some()
            || (0..3).any(|slot| {
                self.slot(slot).is_some_and(|weapon| {
                    weapon.reloading_clip || weapon.next_fire_frame > frame
                })
            })
            || self.bonuses.frenzy
            || self.discharge.frame_to_force_reload != 0
            || self.discharge.continuous_fire_coast_until_frame != 0
            || (self.firing.last_fire_frame != 0
                && frame.wrapping_sub(self.firing.last_fire_frame) < 120)
    }

    /// First concrete WeaponSet slot currently bound on this object.
    pub fn first_available_slot(&self) -> Option<u8> {
        [0u8, 1u8, 2u8]
            .into_iter()
            .find(|slot| self.slot(*slot).is_some())
    }
    /// The concrete slot currently selected for an attack.
    ///
    /// A weapon lock is authoritative over the displayed active slot.  This
    /// returns `None` instead of falling back when a restored or otherwise
    /// invalid slot is requested, so an explicit TERTIARY command can never
    /// silently discharge PRIMARY.
    pub fn selected_slot(&self) -> Option<u8> {
        let slot = if self.firing.weapon_lock_type != WeaponLockType::NotLocked {
            self.firing.weapon_lock_slot
        } else {
            self.firing.active_weapon_slot
        };
        self.slot(slot).map(|_| slot)
    }
    pub fn slot(&self, slot: u8) -> Option<&Weapon> {
        match slot {
            0 => self.weapon.as_ref(),
            1 => self.secondary_weapon.as_deref(),
            2 => self.tertiary_weapon.as_deref(),
            _ => None,
        }
    }
    pub fn slot_mut(&mut self, slot: u8) -> Option<&mut Weapon> {
        match slot {
            0 => self.weapon.as_mut(),
            1 => self.secondary_weapon.as_deref_mut(),
            2 => self.tertiary_weapon.as_deref_mut(),
            _ => None,
        }
    }
}

impl TargetOrders {
    /// True when an active object or ground target prevents settling.
    pub fn prevents_sleep(&self) -> bool {
        self.target.is_some() || self.target_location.is_some()
    }
}

impl ActorDisplay {
    /// True when visual timers, looping weapon audio, camo look, debris, or
    /// collapse/topple updates prevent settling.
    pub fn prevents_sleep(&self, frame: u32) -> bool {
        self.appearance.camo_stealth_look != 0
            || self.collapse.structure_collapse_data.is_some()
            || self.appearance.debris_draw.is_some()
            || self.collapse.topple_data.is_some()
            || self.collapse.structure_topple_data.is_some()
            || self.sounds.fire_sound_loop_until_frame > frame
            || self.appearance.prone_timer > 0.
            || self.appearance.cheer_timer > 0.
            || self.appearance.emoticon.frames_left > 0
            || self.appearance.selection_flash.is_flashing()
    }
}

impl ActorAbilities {
    /// True when active interactions, fire-weapon power requests, or unpaused
    /// special-power cooldowns prevent settling.
    pub fn prevents_sleep(&self) -> bool {
        self.interactions.defection_helper.is_some()
            || self.interactions.hacker_disable_channel.is_some()
            || self.powers.fire_weapon_power.is_some()
            || (self.powers.special_power_cooldown_remaining > 0.
                && self.special_powers.authored_special_power_timers.is_empty())
            || self
                .special_powers
                .authored_special_power_timers
                .values()
                .any(|&(time, pauses)| time > 0. && pauses == 0)
            || !self.special_powers.cooldowns.is_empty()
    }
}

impl ActorEffects {
    /// True when mine behavior or active countermeasure flares prevent settling.
    pub fn prevents_sleep(&self) -> bool {
        self.mine_data.is_some()
            || self.payload.countermeasure_flare
            || self.payload.countermeasure_flare_expires_frame.is_some()
    }
}

impl ActorSensors {
    /// True when disguise templates, stealth detection, or an awake stealth
    /// update prevents settling.
    pub fn prevents_sleep(&self) -> bool {
        self.disguise.shown_template.is_some()
            || self.disguise.pending_template.is_some()
            || self.detector.enabled
            || (self.stealth_update.enabled && self.concealment.stealth_update_awake)
    }
}

impl ActorCondition {
    /// True when damage tracking, poison, bone FX, or healing benefactors
    /// prevent settling.
    pub fn prevents_sleep(&self) -> bool {
        self.damage.last_damage_source.is_some()
            || self.damage.poisoned_behavior.is_some()
            || self.damage.bone_fx_damage.is_some()
            || !self.damage.status_damage_tracked.is_empty()
            || self.healing.sole_healing_benefactor.is_some()
    }
}

impl ActorTurrets {
    /// No turret, or one that only waits for its next look at the field.
    pub fn at_rest(&self) -> bool {
        let (ai, runtime) = (&self.turret_ai, &self.turret_runtime);
        if !ai.turret_enabled {
            return ai.turret_substate != TurretSubState::Recenter;
        }
        ai.turret_substate == TurretSubState::Idle
            && ai.turret_target_id.is_none()
            && runtime.target_pos.is_none()
            && !ai.turret_rotating
            && !ai.turret_mood_target
            && !runtime.did_fire
            && !runtime.move_loop_playing
            // A turret authored to look about never stands still.
            && runtime.min_idle_scan_angle == 0.
            && runtime.max_idle_scan_angle == 0.
            && ai.turret_idle_scan_next_frame == 0
    }

    /// True when the primary turret is active or an alt turret is installed.
    pub fn prevents_sleep(&self) -> bool {
        !self.at_rest() || self.alt_turret_runtime.is_some()
    }

    pub(super) fn from_template(template: &ThingTemplate) -> Self {
        use super::turret_ai_state::TurretAiState;
        use super::turret_runtime::HostTurretExtra;
        use super::turret_spawn::{
            turret_spawn_alt_for_thing_template, turret_spawn_for_thing_template,
        };

        let primary = turret_spawn_for_thing_template(template);
        let alternate = turret_spawn_alt_for_thing_template(template);
        Self {
            turret_ai: TurretAiState::from_spawn(&primary),
            turret_runtime: HostTurretExtra::from_spawn(&primary),
            alt_turret_runtime: alternate
                .as_ref()
                .map(HostTurretExtra::from_spawn)
                .map(Box::new),
            alt_turret_ai: alternate
                .as_ref()
                .map(TurretAiState::from_spawn)
                .map(Box::new),
        }
    }
}
