//! HelicopterSlowDeathBehavior - Rust conversion of C++ HelicopterSlowDeathBehavior
//!
//! Specialized slow death for helicopters with spiral crash.
//! Author: Colin Day, March 2002 (C++ version)
//! Rust conversion: 2025

use crate::common::{
    AsciiString, Bool, Coord3D, Int, LOGICFRAMES_PER_SECOND, MODELCONDITION_SPECIAL_DAMAGED,
    ObjectID, Real, UnsignedInt,
};
use crate::damage::DamageInfo;
use crate::helpers::{TheGameLogic, TheParticleSystemManager, TheTerrainLogic};
use crate::modules::{
    BehaviorModuleInterface, DieModuleInterface, SlowDeathBehaviorInterface, UpdateModuleInterface,
    UpdateSleepTime,
};
use crate::object::Object as GameObject;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module as EngineModule, ModuleData as EngineModuleData, ModuleDataHandle, ModuleDataView,
    NameKeyType,
};
use std::sync::{Arc, RwLock};

pub use generals_sim::object::slow_death_data::HelicopterSlowDeathBehaviorModuleData;

impl crate::common::types::ModuleData for HelicopterSlowDeathBehaviorModuleData {}

pub struct HelicopterSlowDeathBehavior {
    object_id: ObjectID,
    module_data: ModuleDataView<HelicopterSlowDeathBehaviorModuleData>,
    orbit_direction: Int,
    forward_angle: Real,
    forward_speed: Real,
    self_spin: Real,
    self_spin_towards_max: Bool,
    last_self_spin_update_frame: UnsignedInt,
    blade_fly_off_frame: UnsignedInt,
    hit_ground_frame: UnsignedInt,
    active: Bool,
    pending_particle_attach: Bool,
}

impl HelicopterSlowDeathBehavior {
    /// Create new helicopter slow death behavior
    /// Matches C++ HelicopterSlowDeathBehavior constructor at line 136
    pub fn new(
        object: Arc<RwLock<GameObject>>,
        module_data: ModuleDataHandle,
    ) -> Self {
        let module_data = ModuleDataView::new(module_data, |data| {
            data.as_any().downcast_ref::<HelicopterSlowDeathBehaviorModuleData>()
                .expect("HelicopterSlowDeathBehavior module data")
        });
        // Get current frame from game logic (matches C++ line 145-146)
        let current_frame = TheGameLogic::get_frame();

        // Calculate random blade fly off delay (matches C++ lines 185-186)
        let blade_delay = {
            let data = module_data.read();
            crate::helpers::get_game_logic_random_value_real(
                data.min_blade_fly_off_delay,
                data.max_blade_fly_off_delay,
            )
        };

        Self {
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data,
            orbit_direction: 1,             // C++ line 140: ORBIT_DIRECTION_LEFT
            forward_angle: 0.0,             // C++ line 141
            forward_speed: 0.0,             // C++ line 142, set in beginSlowDeath
            self_spin: 0.0,                 // C++ line 143, set in beginSlowDeath
            self_spin_towards_max: false,   // C++ line 144
            last_self_spin_update_frame: 0, // C++ line 145
            blade_fly_off_frame: current_frame + blade_delay as UnsignedInt, // C++ line 146
            hit_ground_frame: 0,            // C++ line 147
            active: false,
            pending_particle_attach: false,
        }
    }

    /// Begin the slow death sequence
    /// Matches C++ HelicopterSlowDeathBehavior::beginSlowDeath at line 160
    pub fn begin_slow_death(&mut self) {
        self.active = true;

        // In C++ lines 163-164: SlowDeathBehavior::beginSlowDeath(damageInfo);
        // Call base class functionality (not shown here)

        // In C++ lines 167-170: Stop ambient sound
        // if (getObject()->getDrawable()) {
        //     getObject()->getDrawable()->stopAmbientSound();
        // }
        log::debug!("HelicopterSlowDeathBehavior: Would stop ambient sound");

        // In C++ lines 175-181: Set death sound
        // m_deathSound = modData->m_deathSound;
        // if (!m_deathSound.getEventName().isEmpty()) {
        //     m_deathSound.setObjectID(getObject()->getID());
        //     m_deathSound.setPlayingHandle(TheAudio->addAudioEvent(&m_deathSound));
        // }
        log::debug!("HelicopterSlowDeathBehavior: Would start death sound");

        // Pick orbit direction (C++ line 189: always left for now)
        self.orbit_direction = 1; // ORBIT_DIRECTION_LEFT

        // Record current forward angle (C++ line 195)
        // m_forwardAngle = getObject()->getOrientation();
        // Note: This would need object access
        log::trace!("HelicopterSlowDeathBehavior: Would set forward angle from object orientation");

        // Set forward speed (C++ line 198)
        self.forward_speed = self.module_data.read().spiral_orbit_forward_speed;

        // Start self spin at minimum (C++ line 201)
        self.self_spin = self.module_data.read().min_self_spin;

        // We will start changing spin towards max (C++ line 204)
        self.self_spin_towards_max = true;

        // In C++ lines 207-213: Set locomotor lift and braking
        // Locomotor *locomotor = getObject()->getAIUpdateInterface()->getCurLocomotor();
        // locomotor->setMaxLift(-TheGlobalData->m_gravity * (1.0f - modData->m_fallHowFast));
        // locomotor->setMaxBraking(modData->m_maxBraking);
        log::debug!("HelicopterSlowDeathBehavior: Would configure locomotor for fall");

        // C++ lines 216-250: attach the crash particle system during
        // beginSlowDeath. The die dispatch holds this object's write lock, so
        // the attach runs on the next lock-free update tick instead.
        if self.module_data.read().attach_particle_system.is_some() {
            self.pending_particle_attach = true;
        }
    }

    /// C++ HelicopterSlowDeathUpdate.cpp:215-250: create the AttachParticle
    /// system, offset it at the pristine AttachParticleBone (model space) or
    /// the AttachParticleLoc offset, then attach it to the dying object.
    fn attach_death_particle_system(&self) {
        let (template_name, bone, location) = {
            let data = self.module_data.read();
            (data.attach_particle_system.clone(), data.attach_particle_bone.clone(), data.attach_particle_loc)
        };
        let Some(template_name) = template_name.as_deref() else {
            return;
        };
        let Some(manager) = TheParticleSystemManager::get() else {
            return;
        };
        // C++ line 218: TheParticleSystemManager->createParticleSystem(template)
        let Some(system_id) = manager.create_particle_system(Some(template_name)) else {
            return;
        };

        // C++ lines 222-243: where do the offsets attach to
        if !bone.is_empty() {
            // C++ lines 225-234: pristine bone offset from the object center;
            // a missing bone/drawable leaves the system at the object center.
            if let Some(pos) = self.pristine_bone_position(&bone) {
                manager.set_particle_system_position(system_id, &pos);
            }
        } else {
            // C++ line 241: given location coord (zero = center of obj anyway)
            manager.set_particle_system_position(system_id, &location);
        }

        // C++ line 246: attach the particle system to the object
        manager.attach_particle_system_to_object(system_id, self.object_id);
    }

    /// C++ Drawable::getPristineBonePositions (Drawable.cpp:747): model-space
    /// offset of the first bone matching `bone`.
    fn pristine_bone_position(&self, bone: &str) -> Option<Coord3D> {
        let object = self.owner()?;
        let object = object.read().ok()?;
        let drawable = object.get_drawable()?;
        let drawable = drawable.read().ok()?;
        drawable
            .get_pristine_bone_positions(bone, 0, 1)
            .first()
            .copied()
    }

    /// Resolve the owning object handle (same fallback chain as update).
    fn owner(&self) -> Option<Arc<RwLock<GameObject>>> {
        if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }
    }
}

impl UpdateModuleInterface for HelicopterSlowDeathBehavior {
    /// Update the helicopter slow death behavior each frame
    /// Matches C++ HelicopterSlowDeathBehavior::update at line 261
    fn update_simple(&mut self) -> UpdateSleepTime {
        // Return early if not activated (C++ lines 268-269)
        if !self.active {
            return UpdateSleepTime::Forever;
        }

        // Deferred C++ beginSlowDeath AttachParticle dispatch
        // (HelicopterSlowDeathUpdate.cpp:215-250); the die path holds this
        // object's write lock, so bone lookup waits for the lock-free update.
        if self.pending_particle_attach {
            self.pending_particle_attach = false;
            self.attach_death_particle_system();
        }

        // Get current frame (C++ uses TheGameLogic->getFrame())
        let current_frame = crate::helpers::TheGameLogic::get_frame();

        // Update self spin and orbit if we haven't hit ground yet (C++ lines 278-396)
        if self.hit_ground_frame == 0 {
            let data = self.module_data.read();
            // In C++ lines 285-290: Rotate object based on self spin
            // Matrix3D xfrm = *copter->getTransformMatrix();
            // xfrm.In_Place_Pre_Rotate_Z(m_selfSpin * m_orbitDirection);
            // copter->setTransformMatrix(&xfrm);
            log::trace!("Would rotate helicopter by self spin");

            // Update self spin rate over time (C++ lines 296-333)
            if data.self_spin_update_delay > 0.0
                && current_frame
                    >= self.last_self_spin_update_frame
                        + data.self_spin_update_delay as UnsignedInt
            {
                if self.self_spin_towards_max {
                    // Going towards max (C++ lines 301-312)
                    self.self_spin +=
                        data.self_spin_update_amount / LOGICFRAMES_PER_SECOND as Real;
                    if self.self_spin >= data.max_self_spin {
                        self.self_spin = data.max_self_spin;
                        self.self_spin_towards_max = false;
                    }
                } else {
                    // Going towards min (C++ lines 315-326)
                    self.self_spin -=
                        data.self_spin_update_amount / LOGICFRAMES_PER_SECOND as Real;
                    if self.self_spin <= data.min_self_spin {
                        self.self_spin = data.min_self_spin;
                        self.self_spin_towards_max = true;
                    }
                }
                self.last_self_spin_update_frame = current_frame;
            }

            // In C++ lines 336-349: Apply physics force for spiral motion
            // PhysicsBehavior *physics = copter->getPhysics();
            // Coord3D force;
            // force.x = Cos(m_forwardAngle) * m_forwardSpeed;
            // force.y = Sin(m_forwardAngle) * m_forwardSpeed;
            // force.z = 0.0f;
            // physics->applyMotiveForce(&force);
            log::trace!("Would apply spiral motion force");

            // Update forward angle (C++ line 352)
            self.forward_angle +=
                data.spiral_orbit_turn_rate * self.orbit_direction as Real;

            // Apply damping to forward speed (C++ line 355)
            self.forward_speed *= data.spiral_orbit_forward_speed_damping;

            // Check if it's time for blade to fly off (C++ lines 358-393)
            if self.blade_fly_off_frame > 0 {
                self.blade_fly_off_frame = self.blade_fly_off_frame.saturating_sub(1);
                if self.blade_fly_off_frame == 0 {
                    // In C++ lines 364-382: Get blade position from bone and create blade
                    // Drawable *draw = copter->getDrawable();
                    // draw->getPristineBonePositions(modData->m_bladeBone.str(), ...);
                    // FXList::doFXPos(modData->m_fxBlade, &bladePos);
                    // ObjectCreationList::create(modData->m_oclBlade, copter, &bladePos, ...);
                    log::debug!("Would spawn blade object and play FX");

                    // In C++ lines 389-390: Eject pilot if veteran or better
                    // if (modData->m_oclEjectPilot && copter->getVeterancyLevel() > LEVEL_REGULAR)
                    //     EjectPilotDie::ejectPilot(modData->m_oclEjectPilot, copter, NULL);
                    log::debug!("Would eject pilot if veteran");
                }
            }
        }

        // In C++ lines 400-412: Check collision with trees
        // PhysicsBehavior *phys = copter->getPhysics();
        // ObjectID treeID = phys->getLastCollidee();
        // Object *tree = TheGameLogic->findObjectByID(treeID);
        // if (tree && tree->isKindOf(KINDOF_SHRUBBERY))
        //     hitATree = TRUE;
        log::trace!("Would check tree collision");

        // In C++ lines 417-450: Check if hit ground
        if self.hit_ground_frame == 0 {
            if let Some(object) = (if self.object_id == crate::common::INVALID_ID {
                None
            } else {
                crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                    .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
            }) {
                if let Ok(mut guard) = object.write() {
                    let pos = *guard.get_position();
                    let ground = TheTerrainLogic::get()
                        .map(|terrain| terrain.get_ground_height(pos.x, pos.y, None))
                        .unwrap_or(pos.z);

                    if pos.z <= ground + 1.0 {
                        self.hit_ground_frame = current_frame;
                        let _ = guard.set_disabled_held(true);
                        guard.set_model_condition_state(MODELCONDITION_SPECIAL_DAMAGED);
                    }
                }
            }
        }

        // Check if time for final explosion (C++ lines 453-474)
        if self.hit_ground_frame > 0
            && current_frame - self.hit_ground_frame
                > self.module_data.read().delay_from_ground_to_final_death as UnsignedInt
        {
            // In C++:
            // FXList::doFXObj(modData->m_fxFinalBlowUp, copter);
            // ObjectCreationList::create(modData->m_oclFinalBlowUp, copter, NULL);
            // const ThingTemplate* ttn = TheThingFactory->findTemplate(modData->m_finalRubbleObject);
            // Object *rubble = TheThingFactory->newObject(ttn, copter->getTeam());
            // rubble->setTransformMatrix(copter->getTransformMatrix());
            // TheGameLogic->destroyObject(copter);
            log::debug!("Would create final explosion, spawn rubble, and destroy helicopter");
        }

        // Always update every frame (C++ line 476: return UPDATE_SLEEP_NONE)
        UpdateSleepTime::None
    }
}

impl BehaviorModuleInterface for HelicopterSlowDeathBehavior {
    fn get_module_name(&self) -> &'static str {
        "HelicopterSlowDeathBehavior"
    }
    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }
}

impl SlowDeathBehaviorInterface for HelicopterSlowDeathBehavior {
    fn is_slow_death_active(&self) -> bool {
        self.active
    }

    fn begin_slow_death(
        &mut self,
        _damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.begin_slow_death();
        Ok(())
    }

    fn get_probability_modifier(&self, _damage_info: &DamageInfo) -> Int {
        1
    }

    fn is_die_applicable(&self, _damage_info: &DamageInfo) -> bool {
        true
    }

    fn get_slow_death_phase(&self) -> u32 {
        if self.hit_ground_frame == 0 { 0 } else { 2 }
    }
}

impl DieModuleInterface for HelicopterSlowDeathBehavior {
    fn on_die(
        &mut self,
        damage: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        SlowDeathBehaviorInterface::begin_slow_death(self, damage)
    }
}


pub struct HelicopterSlowDeathBehaviorModule {
    behavior: HelicopterSlowDeathBehavior,
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
}

impl HelicopterSlowDeathBehaviorModule {
    pub fn new(
        behavior: HelicopterSlowDeathBehavior,
        module_name: &AsciiString,
        module_data: ModuleDataHandle,
    ) -> Self {
        Self {
            behavior,
            module_name_key: NameKeyGenerator::name_to_key(module_name.as_str()),
            module_data,
        }
    }
}


impl EngineModule for HelicopterSlowDeathBehaviorModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
    }
}

impl BehaviorModuleInterface for HelicopterSlowDeathBehaviorModule {
    fn get_module_name(&self) -> &'static str {
        "HelicopterSlowDeathBehavior"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        self.behavior.get_update()
    }

    fn get_die(&mut self) -> Option<&mut dyn DieModuleInterface> {
        Some(&mut self.behavior)
    }

    fn get_slow_death_behavior_interface(&mut self) -> Option<&mut dyn SlowDeathBehaviorInterface> {
        Some(&mut self.behavior)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::{INI, INIError};

    #[test]
    fn slow_death_reads_live_admitted_data() {
        let handle = ModuleDataHandle::new(HelicopterSlowDeathBehaviorModuleData::default());
        let object = Arc::new(RwLock::new(GameObject::new_test(501, 100.0)));
        let mut behavior = HelicopterSlowDeathBehavior::new(object, handle.clone());
        {
            let mut data = handle.write();
            let any: &mut dyn std::any::Any = &mut *data;
            let data = any.downcast_mut::<HelicopterSlowDeathBehaviorModuleData>().unwrap();
            data.spiral_orbit_forward_speed = 4.0;
            data.min_self_spin = 2.0;
        }
        behavior.begin_slow_death();
        assert_eq!(behavior.forward_speed, 4.0);
        assert_eq!(behavior.self_spin, 2.0);
    }

    #[test]
    fn helicopter_slow_death_defaults_match_cpp_constructor() {
        let data = HelicopterSlowDeathBehaviorModuleData::default();

        assert_eq!(data.spiral_orbit_turn_rate, 0.0);
        assert_eq!(data.spiral_orbit_forward_speed, 0.0);
        assert_eq!(data.spiral_orbit_forward_speed_damping, 1.0);
        assert_eq!(data.min_self_spin, 0.0);
        assert_eq!(data.max_self_spin, 0.0);
        assert_eq!(data.self_spin_update_delay, 0.0);
        assert_eq!(data.self_spin_update_amount, 0.0);
        assert_eq!(data.fall_how_fast, 0.0);
        assert_eq!(data.min_blade_fly_off_delay, 0.0);
        assert_eq!(data.max_blade_fly_off_delay, 0.0);
        assert_eq!(data.attach_particle_system, None);
        assert_eq!(data.attach_particle_bone, "");
        assert_eq!(data.blade_bone, "");
        assert_eq!(data.blade_object_name, "");
        assert_eq!(data.final_rubble_object, "");
        assert_eq!(data.delay_from_ground_to_final_death, 0.0);
        assert_eq!(data.max_braking, 99999.0);
        assert_eq!(data.death_sound, "");
    }

    #[test]
    fn helicopter_slow_death_parse_from_ini_preserves_cpp_fields() {
        let mut data = HelicopterSlowDeathBehaviorModuleData::default();
        let mut ini = INI::new();

        ini.with_inline_source(
            "SinkRate = 0.33\n\
             ProbabilityModifier = 7\n\
             SpiralOrbitTurnRate = 0.11\n\
             SpiralOrbitForwardSpeed = 9.5\n\
             SpiralOrbitForwardSpeedDamping = 0.8\n\
             MinSelfSpin = 0.02\n\
             MaxSelfSpin = 0.4\n\
             SelfSpinUpdateDelay = 1s\n\
             SelfSpinUpdateAmount = 0.15\n\
             FallHowFast = 80%\n\
             MinBladeFlyOffDelay = 500ms\n\
             MaxBladeFlyOffDelay = 2s\n\
             AttachParticle = SmokeTrail\n\
             AttachParticleBone = Rotor\n\
             AttachParticleLoc = X:1 Y:2 Z:3\n\
             BladeObjectName = TestBlade\n\
             BladeBoneName = MainRotor\n\
             FXBlade = TestBladeFX\n\
             FXHitGround = TestHitFX\n\
             FXFinalBlowUp = TestFinalFX\n\
             DelayFromGroundToFinalDeath = 1500ms\n\
             FinalRubbleObject = TestRubble\n\
             SoundDeathLoop = TestLoopSound\n\
             MaxBraking = 123.5\n\
             End\n",
            |ini| data.parse_from_ini(ini),
        )
        .expect("helicopter slow death ini parses");

        assert!((data.base.sink_rate - (0.33 / 30.0)).abs() < f32::EPSILON);
        assert_eq!(data.base.probability_modifier, 7);
        assert!(
            (data.spiral_orbit_turn_rate - (0.11_f32.to_radians() / 30.0)).abs() < f32::EPSILON
        );
        assert!((data.spiral_orbit_forward_speed - (9.5 / 30.0)).abs() < f32::EPSILON);
        assert!((data.spiral_orbit_forward_speed_damping - 0.8).abs() < f32::EPSILON);
        assert!((data.min_self_spin - (0.02_f32.to_radians() / 30.0)).abs() < f32::EPSILON);
        assert!((data.max_self_spin - (0.4_f32.to_radians() / 30.0)).abs() < f32::EPSILON);
        // C++ INI::parseDurationReal uses scanReal ("%f"): "1s"/"2s" scan 1/2 ms, not seconds.
        assert!((data.self_spin_update_delay - 0.03).abs() < 0.001);
        assert!((data.self_spin_update_amount - 0.15_f32.to_radians()).abs() < f32::EPSILON);
        assert!((data.fall_how_fast - 0.8).abs() < f32::EPSILON);
        assert!((data.min_blade_fly_off_delay - 15.0).abs() < 0.001);
        assert!((data.max_blade_fly_off_delay - 0.06).abs() < 0.001);
        assert_eq!(data.attach_particle_system.as_deref(), Some("SmokeTrail"));
        assert_eq!(data.attach_particle_bone, "Rotor");
        assert_eq!(data.attach_particle_loc, Coord3D::new(1.0, 2.0, 3.0));
        assert_eq!(data.blade_object_name, "TestBlade");
        assert_eq!(data.blade_bone, "MainRotor");
        assert!(data.fx_blade.is_some());
        assert!(data.fx_hit_ground.is_some());
        assert!(data.fx_final_blow_up.is_some());
        assert!((data.delay_from_ground_to_final_death - 45.0).abs() < 0.001);
        assert_eq!(data.final_rubble_object, "TestRubble");
        assert_eq!(data.death_sound, "TestLoopSound");
        assert!((data.max_braking - 123.5).abs() < f32::EPSILON);
    }

    #[test]
    fn helicopter_slow_death_rejects_missing_cpp_field_value() {
        let mut data = HelicopterSlowDeathBehaviorModuleData::default();
        let mut ini = INI::new();

        let err = ini
            .with_inline_source("SpiralOrbitTurnRate =\nEnd\n", |ini| {
                data.parse_from_ini(ini)
            })
            .expect_err("missing value should fail");

        assert!(matches!(err, INIError::InvalidData));
        assert_eq!(data.spiral_orbit_turn_rate, 0.0);
    }
}

pub struct HelicopterSlowDeathBehaviorFactory;
impl HelicopterSlowDeathBehaviorFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(HelicopterSlowDeathBehavior::new(thing, module_data)))
    }
}
