use super::*;

impl TurretAI {
    pub(crate) fn apply_config(&mut self, data: &game_engine::common::thing::ai_update_data::TurretAIData) {
        self.set_turn_rate(data.turn_rate);
        self.set_pitch_rate(data.pitch_rate);
        self.set_natural_angle(data.natural_turret_angle);
        self.set_natural_pitch(data.natural_turret_pitch);
        self.set_fire_pitch(data.fire_pitch);
        self.set_min_pitch(data.min_pitch);
        self.set_ground_unit_pitch(data.ground_unit_pitch);
        self.set_turret_weapon_slots_mask(data.turret_weapon_slots);
        self.set_idle_scan_angle_range(data.min_idle_scan_angle, data.max_idle_scan_angle);
        self
            .set_idle_scan_interval_range(data.min_idle_scan_interval, data.max_idle_scan_interval);
        self.set_recenter_time(data.recenter_time);
        self.set_initially_disabled(data.initially_disabled);
        self.set_turret_enabled(!data.initially_disabled);
        self.set_fires_while_turning(data.fires_while_turning);
        self.set_allows_pitch(data.allows_pitch);
        self.set_inter_turret_delay(data.inter_turret_delay);

        for (index, sweep) in data.turret_fire_angle_sweep.iter().enumerate() {
            let slot = match index {
                0 => WeaponSlotType::Primary,
                1 => WeaponSlotType::Secondary,
                _ => WeaponSlotType::Tertiary,
            };
            self.set_turret_fire_angle_sweep_for_weapon_slot(slot, *sweep);
        }
        for (index, modifier) in data.turret_sweep_speed_modifier.iter().enumerate() {
            let slot = match index {
                0 => WeaponSlotType::Primary,
                1 => WeaponSlotType::Secondary,
                _ => WeaponSlotType::Tertiary,
            };
            self.set_turret_sweep_speed_modifier_for_weapon_slot(slot, *modifier);
        }
    }

    /// C++ `TurretAI::TurretAI(Object* owner, const TurretAIData*, WhichTurretType)`
    /// (TurretAI.cpp:248-298), split in two here: this constructor keeps only
    /// the id of the owner, `TurretAI::apply_config` applies the INI half, and
    /// [`TurretStateMachine::new`] then builds the machine and enters the
    /// default state — the same order as C++, whose `TurretStateMachine` ctor
    /// and `initDefaultState()` run inside this constructor (TurretAI.cpp:294-
    /// 295). The rotation sound is the template's `TurretMoveLoop`
    /// (TurretAI.cpp:297); it is re-resolved lazily at first use.
    pub fn new(owner_id: ObjectID) -> Self {
        let turret_rot_or_pitch_sound = OBJECT_REGISTRY
            .with_object(owner_id, |guard| {
                guard.get_template().get_per_unit_sound("TurretMoveLoop")
            })
            .flatten()
            .unwrap_or_else(|| AudioEventRts::with_event_name(""));
        Self {
            owner_id,
            current_target: None,
            target_kind: TurretTargetKind::None,
            target_was_set_by_idle_mood: false,
            is_force_attacking: false,
            victim_initial_team: None,
            target_position: None,
            state_machine: StateMachine::empty(),
            natural_angle: 0.0,
            natural_pitch: 0.0,
            current_angle: 0.0,
            current_pitch: 0.0,
            turn_rate: DEFAULT_TURN_RATE,
            pitch_rate: DEFAULT_PITCH_RATE,
            weapon_slot: WeaponSlotType::Primary,
            turret_weapon_slots_mask: 1 << 0,
            can_scan: true,
            scan_range: std::f32::consts::PI, // 180 degrees
            min_idle_scan_angle: 0.0,
            max_idle_scan_angle: 0.0,
            turret_fire_angle_sweep: [0.0; 3],
            turret_sweep_speed_modifier: [1.0; 3],
            min_pitch: 0.0,
            ground_unit_pitch: 0.0,
            enabled: true,
            initially_disabled: false,
            fires_while_turning: false,
            inter_turret_delay: 0,
            positive_sweep: true,
            enable_sweep_until: 0,
            allows_pitch: false,
            fire_pitch: 0.0,
            hold_time: LOGICFRAMES_PER_SECOND * 2,
            recenter_time: LOGICFRAMES_PER_SECOND * 2,
            min_idle_scan_interval: 9_999_999,
            max_idle_scan_interval: 9_999_999,
            continuous_fire_expiration_frame: u32::MAX,
            play_rot_sound: false,
            play_pitch_sound: false,
            did_fire: false,
            turrets_linked_cached: false,
            attack_ok_cached: true,
            goal_object_id_cached: crate::common::INVALID_ID,
            last_command_source_cached: crate::common::CommandSourceType::FromAi,
            next_mood_check_cached: 0,
            reset_mood_check_pending: false,
            clear_turret_sync: None,
            idle_mood_check_pending: false,
            goal_sync_pending: false,
            sleep_until: 0,
            turret_rot_or_pitch_sound,
        }
    }

    /// Get current angle
    pub fn get_current_angle(&self) -> f32 {
        self.current_angle
    }

    /// Set current angle
    pub fn set_current_angle(&mut self, angle: f32) {
        self.current_angle = angle;
    }

    /// Get current pitch
    pub fn get_current_pitch(&self) -> f32 {
        self.current_pitch
    }

    /// Set current pitch
    pub fn set_current_pitch(&mut self, pitch: f32) {
        self.current_pitch = pitch;
    }

    /// Get natural angle
    pub fn get_natural_angle(&self) -> f32 {
        self.natural_angle
    }

    /// Set natural angle
    pub fn set_natural_angle(&mut self, angle: f32) {
        self.natural_angle = angle;
    }

    /// Get natural pitch
    pub fn get_natural_pitch(&self) -> f32 {
        self.natural_pitch
    }

    /// Set natural pitch
    pub fn set_natural_pitch(&mut self, pitch: f32) {
        self.natural_pitch = pitch;
    }

    /// Get turn rate
    pub fn get_turn_rate(&self) -> f32 {
        self.turn_rate
    }

    /// Set turn rate
    pub fn set_turn_rate(&mut self, rate: f32) {
        self.turn_rate = rate;
    }

    /// Set pitch rate
    pub fn set_pitch_rate(&mut self, rate: f32) {
        self.pitch_rate = rate;
    }

    pub fn get_recenter_time(&self) -> u32 {
        self.recenter_time
    }

    pub fn set_recenter_time(&mut self, time: u32) {
        self.recenter_time = time;
    }

    pub fn get_min_idle_scan_interval(&self) -> u32 {
        self.min_idle_scan_interval
    }

    pub fn get_max_idle_scan_interval(&self) -> u32 {
        self.max_idle_scan_interval
    }

    pub fn set_idle_scan_interval_range(&mut self, min: u32, max: u32) {
        self.min_idle_scan_interval = min;
        self.max_idle_scan_interval = max;
    }

    pub fn get_min_idle_scan_angle(&self) -> f32 {
        self.min_idle_scan_angle
    }

    pub fn get_max_idle_scan_angle(&self) -> f32 {
        self.max_idle_scan_angle
    }

    pub fn set_idle_scan_angle_range(&mut self, min: f32, max: f32) {
        self.min_idle_scan_angle = min;
        self.max_idle_scan_angle = max;
    }

    pub fn get_continuous_fire_expiration_frame(&self) -> u32 {
        self.continuous_fire_expiration_frame
    }

    pub fn get_sleep_until(&self) -> u32 {
        self.sleep_until
    }

    pub fn set_sleep_until(&mut self, frame: u32) {
        self.sleep_until = frame;
    }

    pub fn get_did_fire(&self) -> bool {
        self.did_fire
    }

    pub fn set_did_fire(&mut self, value: bool) {
        self.did_fire = value;
    }

    pub fn set_turrets_linked_cached(&mut self, value: bool) {
        self.turrets_linked_cached = value;
    }

    pub fn set_attack_ok_cached(&mut self, value: bool) {
        self.attack_ok_cached = value;
    }

    pub fn attack_ok_cached(&self) -> bool {
        self.attack_ok_cached
    }

    pub fn set_goal_object_id_cached(&mut self, id: crate::common::ObjectID) {
        self.goal_object_id_cached = id;
    }

    pub fn set_last_command_source_cached(&mut self, source: crate::common::CommandSourceType) {
        self.last_command_source_cached = source;
    }

    pub fn turrets_linked_cached(&self) -> bool {
        self.turrets_linked_cached
    }

    pub fn set_next_mood_check_cached(&mut self, frame: u32) {
        self.next_mood_check_cached = frame;
    }

    pub fn take_reset_mood_check(&mut self) -> bool {
        let pending = self.reset_mood_check_pending;
        self.reset_mood_check_pending = false;
        pending
    }

    pub fn take_clear_turret_sync(&mut self) -> Option<TurretType> {
        self.clear_turret_sync.take()
    }

    pub fn take_idle_mood_check(&mut self) -> bool {
        let pending = self.idle_mood_check_pending;
        self.idle_mood_check_pending = false;
        pending
    }

    pub fn get_play_rot_sound(&self) -> bool {
        self.play_rot_sound
    }

    pub fn get_play_pitch_sound(&self) -> bool {
        self.play_pitch_sound
    }

    fn slot_index(slot: WeaponSlotType) -> usize {
        match slot {
            WeaponSlotType::Primary => 0,
            WeaponSlotType::Secondary => 1,
            WeaponSlotType::Tertiary => 2,
        }
    }

    pub fn set_turret_weapon_slots_mask(&mut self, mask: u32) {
        self.turret_weapon_slots_mask = mask;
    }

    pub fn is_weapon_slot_on_turret(&self, slot: WeaponSlotType) -> bool {
        let bit = 1u32 << Self::slot_index(slot);
        (self.turret_weapon_slots_mask & bit) != 0
    }

    pub fn is_owners_cur_weapon_on_turret(&self) -> bool {
        // Wave 276: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        if self.owner_id == crate::common::INVALID_ID {
            return false;
        }
        crate::object::registry::OBJECT_REGISTRY
            .with_object(self.owner_id, |owner_guard| {
                owner_guard
                    .get_current_weapon()
                    .map(|(_, slot)| self.is_weapon_slot_on_turret(slot))
                    .unwrap_or(false)
            })
            .unwrap_or(false)
    }

    pub fn get_turret_angle(&self) -> f32 {
        self.get_current_angle()
    }

    pub fn get_turret_pitch(&self) -> f32 {
        self.get_current_pitch()
    }

    pub fn is_trying_to_aim_at_target(&self, target: ObjectID) -> bool {
        let has_target = self.current_target == Some(target);
        if !has_target {
            return false;
        }

        matches!(
            self.state_machine.get_current_state_id(),
            Some(state) if state == TurretStateType::Aim as u32
        )
    }

    pub fn get_turret_fire_angle_sweep_for_weapon_slot(&self, slot: WeaponSlotType) -> f32 {
        self.turret_fire_angle_sweep[Self::slot_index(slot)]
    }

    pub fn set_turret_fire_angle_sweep_for_weapon_slot(
        &mut self,
        slot: WeaponSlotType,
        sweep: f32,
    ) {
        self.turret_fire_angle_sweep[Self::slot_index(slot)] = sweep;
    }

    pub fn get_turret_sweep_speed_modifier_for_weapon_slot(&self, slot: WeaponSlotType) -> f32 {
        self.turret_sweep_speed_modifier[Self::slot_index(slot)]
    }

    pub fn set_turret_sweep_speed_modifier_for_weapon_slot(
        &mut self,
        slot: WeaponSlotType,
        modifier: f32,
    ) {
        self.turret_sweep_speed_modifier[Self::slot_index(slot)] = modifier;
    }

    pub fn set_min_pitch(&mut self, pitch: f32) {
        self.min_pitch = pitch;
    }

    pub fn set_ground_unit_pitch(&mut self, pitch: f32) {
        self.ground_unit_pitch = pitch;
    }

    pub fn set_turret_enabled(&mut self, enabled: bool) {
        if enabled && !self.enabled {
            self.sleep_until = TheGameLogic::get_frame();
        }
        self.enabled = enabled;
    }

    pub fn is_turret_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_initially_disabled(&mut self, disabled: bool) {
        self.initially_disabled = disabled;
    }

    pub fn set_fires_while_turning(&mut self, fires: bool) {
        self.fires_while_turning = fires;
    }

    pub fn set_inter_turret_delay(&mut self, delay: u32) {
        self.inter_turret_delay = delay;
    }

    pub fn get_inter_turret_delay(&self) -> u32 {
        self.inter_turret_delay
    }

    pub fn recenter_turret(&mut self) {
        // C++ `TurretAI::recenterTurret` → `setState(TURRETAI_RECENTER)`. The
        // machine is owned, so it is taken out for the enter (which loans the
        // owner to the state) and returned.
        let mut machine = std::mem::replace(&mut self.state_machine, StateMachine::empty());
        let _ = machine.set_current_state_with_owner(TurretStateType::Recenter.into(), self);
        self.state_machine = machine;
    }

    pub fn is_turret_in_natural_position(&self) -> bool {
        // C++ TurretAI::isTurretInNaturalPosition: UNDER_CONSTRUCTION is natural.
        if crate::object::registry::OBJECT_REGISTRY
            .with_object(self.owner_id, |owner| {
                owner
                    .get_status_bits()
                    .test(crate::object::ObjectStatusTypes::UnderConstruction)
            })
            .unwrap_or(false)
        {
            return true;
        }
        self.natural_angle == self.current_angle && self.natural_pitch == self.current_pitch
    }

    pub fn friend_is_sweep_enabled(&self) -> bool {
        self.enable_sweep_until != 0 && self.enable_sweep_until > TheGameLogic::get_frame()
    }

    pub fn set_allows_pitch(&mut self, value: bool) {
        self.allows_pitch = value;
    }

    pub fn set_fire_pitch(&mut self, pitch: f32) {
        self.fire_pitch = pitch;
    }

    /// Next frame to check idle mood target (matches C++ friend_getNextIdleMoodTargetFrame)
    pub fn friend_get_next_idle_mood_target_frame(&self) -> u32 {
        if self.next_mood_check_cached != 0 {
            self.next_mood_check_cached
        } else {
            TheGameLogic::get_frame()
        }
    }
}
