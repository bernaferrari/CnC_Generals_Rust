use super::*;

#[derive(Debug, Clone)]
struct DamageFxObjectSnapshot {
    id: u32,
    name: String,
    veterancy_level: usize,
}

impl DamageFxObjectSnapshot {
    fn from_object(object: &Object) -> Self {
        Self {
            id: object.get_id(),
            name: object.get_name().as_str().to_string(),
            veterancy_level: object.get_veterancy_level() as usize,
        }
    }
}

impl DamageFxObjectTrait for DamageFxObjectSnapshot {
    fn get_name(&self) -> &str {
        &self.name
    }

    fn get_id(&self) -> u32 {
        self.id
    }

    fn get_veterancy_level(&self) -> usize {
        self.veterancy_level
    }
}

fn to_ini_damage_type(damage_type: DamageType) -> IniDamageType {
    match damage_type {
        DamageType::Explosion => IniDamageType::Explosion,
        DamageType::Crush => IniDamageType::Crush,
        DamageType::ArmorPiercing => IniDamageType::ArmorPiercing,
        DamageType::SmallArms => IniDamageType::SmallArms,
        DamageType::Gattling => IniDamageType::Gattling,
        DamageType::Radiation => IniDamageType::Radiation,
        DamageType::Flame => IniDamageType::Flame,
        DamageType::Laser => IniDamageType::Laser,
        DamageType::Sniper => IniDamageType::Sniper,
        DamageType::Poison => IniDamageType::Poison,
        DamageType::Healing => IniDamageType::Healing,
        DamageType::Unresistable => IniDamageType::Unresistable,
        DamageType::Water => IniDamageType::Water,
        DamageType::Deploy => IniDamageType::Deploy,
        DamageType::Surrender => IniDamageType::Surrender,
        DamageType::Hack => IniDamageType::Hack,
        DamageType::KillPilot => IniDamageType::KillPilot,
        DamageType::Penalty => IniDamageType::Penalty,
        DamageType::Falling => IniDamageType::Falling,
        DamageType::Melee => IniDamageType::Melee,
        DamageType::Disarm => IniDamageType::Disarm,
        DamageType::HazardCleanup => IniDamageType::HazardCleanup,
        DamageType::ParticleBeam => IniDamageType::ParticleBeam,
        DamageType::Toppling => IniDamageType::Toppling,
        DamageType::InfantryMissile => IniDamageType::InfantryMissile,
        DamageType::AuroraBomb => IniDamageType::AuroraBomb,
        DamageType::LandMine => IniDamageType::LandMine,
        DamageType::JetMissiles => IniDamageType::JetMissiles,
        DamageType::StealthJetMissiles => IniDamageType::StealthJetMissiles,
        DamageType::MolotovCocktail => IniDamageType::MolotovCocktail,
        DamageType::ComancheVulcan => IniDamageType::ComancheVulcan,
        DamageType::SubdualMissile => IniDamageType::SubdualMissile,
        DamageType::SubdualVehicle => IniDamageType::SubdualVehicle,
        DamageType::SubdualBuilding => IniDamageType::SubdualBuilding,
        DamageType::SubdualUnresistable => IniDamageType::SubdualUnresistable,
        DamageType::Microwave => IniDamageType::Microwave,
        DamageType::KillGarrisoned => IniDamageType::KillGarrisoned,
        DamageType::Status => IniDamageType::Status,
        DamageType::DamageNumTypes => IniDamageType::Explosion,
    }
}

fn snapshot_object_for_damage_fx(object_id: ObjectId) -> Option<DamageFxObjectSnapshot> {
    // Wave 291: empty dual-world → None.
    if dual_world_registry_unavailable() {
        return None;
    }

    if object_id == INVALID_ID {
        return None;
    }

    OBJECT_REGISTRY.with_object(object_id, |guard| {
        DamageFxObjectSnapshot::from_object(guard)
    })
}

impl ActiveBody {
    /// Perform damage FX using the resolved template, respecting throttling.
    pub(crate) fn do_damage_fx(&mut self, damage_info: &DamageInfo) -> BodyResult<()> {
        let dealt = damage_info.output.actual_damage_dealt;
        // C++ ActiveBody.cpp:297-316 doDamageFX records last type + throttle
        // even when actualDamageDealt is 0. Do not drop bookkeeping first.

        // C++ ActiveBody::doDamageFX applies visual override when requested.
        let mut damage_type_to_use = damage_info.input.damage_type;
        if damage_info.input.damage_fx_override != DamageType::Unresistable {
            damage_type_to_use = damage_info.input.damage_fx_override;
        }

        let current_time = current_frame();

        let (fx_name, next_allowed, last_damage_fx_done) = {
            let state = &self.state;
            (
                state.current_damage_fx_name.clone(),
                state.next_damage_fx_time,
                state.last_damage_fx_done,
            )
        };

        let fx_name = match fx_name {
            Some(name) => name,
            None => return Ok(()),
        };

        // C++ throttle only suppresses repeated effects of the same damage type.
        if damage_type_to_use == last_damage_fx_done && current_time < next_allowed {
            return Ok(());
        }

        let source_snapshot = snapshot_object_for_damage_fx(damage_info.input.source_id);
        let victim_snapshot = self.get_owner().and_then(|owner| {
            owner
                .read()
                .ok()
                .map(|guard| DamageFxObjectSnapshot::from_object(&guard))
        });
        let source_obj = source_snapshot
            .as_ref()
            .map(|obj| obj as &dyn DamageFxObjectTrait);
        let victim_obj = victim_snapshot
            .as_ref()
            .map(|obj| obj as &dyn DamageFxObjectTrait);
        let damage_type = to_ini_damage_type(damage_type_to_use);

        let throttle = {
            if let Some(store) = get_damage_fx_store() {
                if let Some(fx) = store.find_damage_fx(fx_name.as_str()) {
                    fx.get_damage_fx_throttle_time(damage_type, source_obj)
                } else {
                    log::trace!(
                        "Missing damage FX '{}' referenced by armor template",
                        fx_name.as_str()
                    );
                    0
                }
            } else {
                log::trace!(
                    "Damage FX store is not initialized while looking up '{}'",
                    fx_name.as_str()
                );
                0
            }
        };

        {
            let state = &mut self.state;
            state.last_damage_fx_done = damage_type_to_use;
            state.next_damage_fx_time = current_time.saturating_add(throttle);
        }

        if let Some(definitions) = &self.definitions {
            if let Some(fx) = definitions.damage_fx(fx_name.as_str()) {
                fx.do_damage_fx(damage_type, dealt, source_obj, victim_obj);
            }
        } else if let Some(store) = get_damage_fx_store() {
            if let Some(fx) = store.find_damage_fx(fx_name.as_str()) {
                fx.do_damage_fx(damage_type, dealt, source_obj, victim_obj);
            }
        }

        Ok(())
    }
}
