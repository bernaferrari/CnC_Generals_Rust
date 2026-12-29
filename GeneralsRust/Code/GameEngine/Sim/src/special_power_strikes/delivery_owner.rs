/// Exactly one path owns the next impact. Artillery owns its outstanding
/// shells even while a carrier is between launches and the list is empty.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum StrikeDelivery {
    #[default]
    Registry,
    Neutron,
    Scud,
    Carpet,
    A10,
    Anthrax,
    Artillery(Vec<ObjectId>),
}

impl StrikeDelivery {
    /// Saved carpet and anthrax transports continue their flights on load.
    /// Unrecorded flight paths return their damage responsibility to the queue.
    pub(super) fn release_unsaved_flights(&mut self) {
        if matches!(self, Self::Neutron | Self::Scud | Self::A10) {
            *self = Self::Registry;
        }
    }

    pub fn projectiles(&self) -> Option<&[ObjectId]> {
        match self {
            Self::Artillery(ids) => Some(ids),
            _ => None,
        }
    }

    pub(super) fn projectiles_mut(&mut self) -> Option<&mut Vec<ObjectId>> {
        match self {
            Self::Artillery(ids) => Some(ids),
            _ => None,
        }
    }

    fn archived_projectiles(&self) -> Option<Vec<ObjectId>> {
        self.projectiles().map(<[_]>::to_vec)
    }
    pub fn is_neutron(&self) -> bool {
        matches!(self, Self::Neutron)
    }
    pub fn is_scud(&self) -> bool {
        matches!(self, Self::Scud)
    }
    pub fn is_carpet(&self) -> bool {
        matches!(self, Self::Carpet)
    }
    pub fn is_a10(&self) -> bool {
        matches!(self, Self::A10)
    }
    pub fn is_anthrax(&self) -> bool {
        matches!(self, Self::Anthrax)
    }
}

impl HostSpecialPowerStrike {
    /// Most queued powers never launch a SCUD. Reading their statistics
    /// needs no allocation and the first launch owns its counters.
    pub fn scud(&self) -> &ScudSalvo {
        self.scud.as_deref().unwrap_or(&ScudSalvo::EMPTY)
    }

    pub(super) fn scud_mut(&mut self) -> &mut ScudSalvo {
        self.scud.get_or_insert_with(|| Box::new(ScudSalvo::EMPTY))
    }
}

impl ScudSalvo {
    const EMPTY: Self = ScudSalvo {
        pre_attack_active: false,
        pre_attack_frames: 0,
        chem_fx_bones: 0,
        fire_fx_applications: 0,
        detonation_fx_applications: 0,
        launch_bone_applications: 0,
        missile_loft_applications: 0,
        ignition_fx_applications: 0,
        launch_sound_applications: 0,
        exhaust_applications: 0,
        height_die_applications: 0,
        special_power_completion_applications: 0,
        spawn_height_applications: 0,
        preferred_height_spring_applications: 0,
        loft_phase_peak: ScudMissileLoftPhase::Loft,
        last_spring_height: 0.0,
        ballistic_flight_applications: 0,
        only_moving_down_applications: 0,
        snap_to_ground_applications: 0,
        model_draw_applications: 0,
        last_flight_distance: 0.0,
        peak_flight_distance: 0.0,
        last_flight_height: 0.0,
        thrust_wobble_applications: 0,
        last_thrust_wobble: 0.0,
        peak_abs_thrust_wobble: 0.0,
        geometry_applications: 0,
        object_params_applications: 0,
        missile_ai_applications: 0,
        fire_weapon_when_dead_applications: 0,
        body_draw_params_applications: 0,
        locomotor_appearance_applications: 0,
        destroy_die_locomotor_name_applications: 0,
        death_fire_ocl_applications: 0,
        locomotor_speed_table_applications: 0,
        death_damage_table_applications: 0,
        weapon_launch_applications: 0,
        weapon_special_applications: 0,
        missile_ai_defaults_applications: 0,
    };
    fn into_optional(self) -> Option<Box<Self>> {
        (self != Self::EMPTY).then(|| Box::new(self))
    }
}
