//! Die-module admission and execution ordering (second C++ `Object::onDie` phase).

use super::*;

// ---------------------------------------------------------------------------
// Die-module admission and execution ordering (second C++ Object::onDie phase)
// ---------------------------------------------------------------------------

/// All veterancy levels enabled (`VETERANCY_LEVEL_FLAGS_ALL`).
pub const OBJECT_DEATH_VETERANCY_LEVEL_FLAGS_ALL: u32 = 0xffff_ffff;

/// C++ `getVeterancyLevelFlag`: one bit per ordinal veterancy level.
pub fn object_death_veterancy_level_flag(flags: u32, level: crate::object::VeterancyLevel) -> bool {
    (flags & (1u32 << (level as u32))) != 0
}

/// C++ `getDeathTypeFlag` over a death ordinal. `DEATH_NORMAL` is ordinal zero;
/// the original `(dt - 1)` underflow is masked to bit 31 by the x86 shift.
pub fn object_death_type_flag(flags: u32, death_ordinal: u8) -> bool {
    let shift = u32::from(death_ordinal).wrapping_sub(1) & 31;
    (flags & (1u32 << shift)) != 0
}

/// Portable `DieMuxData` inputs used by authored Die module admission.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectDeathDieMux {
    pub death_types: crate::damage::DeathTypeFlags,
    pub veterancy_levels: u32,
    pub exempt_status: u64,
    pub required_status: u64,
}

impl ObjectDeathDieMux {
    /// Default authored DieModule filter.
    pub const ALL: Self = Self {
        death_types: crate::damage::DEATH_TYPE_FLAGS_ALL,
        veterancy_levels: OBJECT_DEATH_VETERANCY_LEVEL_FLAGS_ALL,
        exempt_status: 0,
        required_status: 0,
    };

    /// C++ `DieMuxData::isDieApplicable`, with the object-dependent inputs
    /// supplied by the receiving world at the exact module invocation.
    pub fn allows(
        self,
        death_ordinal: u8,
        veterancy_level: crate::object::VeterancyLevel,
        object_status_bits: u64,
    ) -> bool {
        if !object_death_type_flag(self.death_types, death_ordinal) {
            return false;
        }
        if !object_death_veterancy_level_flag(self.veterancy_levels, veterancy_level) {
            return false;
        }
        if self.exempt_status != 0 && (object_status_bits & self.exempt_status) != 0 {
            return false;
        }
        if self.required_status != 0
            && (object_status_bits & self.required_status) != self.required_status
        {
            return false;
        }
        true
    }
}

/// Select from eligible SlowDeath modules in declaration order.
/// SlowDeathBehavior.cpp:475–503 draws once between 1 and the total weight.
pub fn select_weighted_slow_death<T>(
    mut eligible: impl Iterator<Item = (T, i32)> + Clone,
    draw: impl FnOnce(i32, i32) -> i32,
) -> Option<T> {
    let total = eligible
        .clone()
        .map(|(_, weight)| weight)
        .fold(0, i32::wrapping_add);
    if total <= 0 {
        return None;
    }

    let mut roll = draw(1, total);
    eligible.find_map(|(module, weight)| {
        roll -= weight;
        (roll <= 0).then_some(module)
    })
}

/// How one authored module reaches its Die effect gate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ObjectDeathDieModuleInterface {
    /// Ordinary DieModule-derived class: `isDieApplicable` gates the effect.
    #[default]
    DieMux,
    /// TechBuildingBehavior and NeutronBlastBehavior implement Die directly
    /// without consulting DieMux.
    DirectImplementation,
    /// ParachuteContain performs its airborne override before inherited
    /// OpenContain handling. The Main port currently treats that override as
    /// outside the ordinary central DieMux admission.
    ParachuteContainOverride,
    /// JetSlowDeathBehavior uses its grounded FX/OCL/destroy override without
    /// the inherited DieMux; airborne death extends ordinary SlowDeath.
    JetSlowDeath,
}

/// Host-observed facts for one authored module slot, re-read immediately before
/// that slot's synchronous invocation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectDeathDieModuleFacts {
    pub source_index: u32,
    pub interface: ObjectDeathDieModuleInterface,
    pub gate: ObjectDeathDieMux,
    /// A restored CreateObjectDie continuation owns this slot before its
    /// ordinary gate/completion handling.
    pub pending_create: bool,
    /// Rust's persisted native receipt has already completed this exact slot.
    pub completed: bool,
    /// Only meaningful for `JetSlowDeath`: the object is on/below the terrain
    /// or carries `OBJECT_STATUS_DECK_HEIGHT_OFFSET`.
    pub jet_grounded: bool,
    pub veterancy_level: crate::object::VeterancyLevel,
    pub object_status_bits: u64,
}

/// Result of the portable per-slot admission chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectDeathDieModuleAdmission {
    /// Execute the restored CreateObjectDie continuation and no ordinary slot.
    ExecutePendingCreate,
    /// Mark the slot complete and execute its module-specific host effect.
    Execute,
    /// The applicable DieMux rejected death type, veterancy, or object status.
    SkipDieMux,
    /// The slot is applicable but its persisted completion receipt already ran.
    SkipCompleted,
}

/// Portable admission for one re-read module slot. Ordering matters: the
/// pending create continuation wins first, then DieMux/direct-implementation
/// admission, then the once-only completion receipt.
pub fn admit_object_death_die_module(
    facts: ObjectDeathDieModuleFacts,
    death_ordinal: u8,
) -> ObjectDeathDieModuleAdmission {
    if facts.pending_create {
        return ObjectDeathDieModuleAdmission::ExecutePendingCreate;
    }
    let bypasses_die_mux = match facts.interface {
        ObjectDeathDieModuleInterface::DieMux => false,
        ObjectDeathDieModuleInterface::DirectImplementation
        | ObjectDeathDieModuleInterface::ParachuteContainOverride => true,
        ObjectDeathDieModuleInterface::JetSlowDeath => facts.jet_grounded,
    };
    if !bypasses_die_mux
        && !facts.gate.allows(
            death_ordinal,
            facts.veterancy_level,
            facts.object_status_bits,
        )
    {
        return ObjectDeathDieModuleAdmission::SkipDieMux;
    }
    if facts.completed {
        return ObjectDeathDieModuleAdmission::SkipCompleted;
    }
    ObjectDeathDieModuleAdmission::Execute
}

/// Owning-world surface for authored Die module iteration. The host owns all
/// object mutation and module-internal effects; this seam owns the module array
/// walk, fresh per-slot admission, completion ordering, and stop-on-missing
/// object semantics.
pub trait ObjectDeathDieModuleHost {
    /// Number of immutable authored slots in template order.
    fn object_death_die_module_count(&mut self, object_id: ObjectID) -> usize;

    /// Re-read object/runtime facts for one slot. `None` ends the walk: the
    /// exact object is no longer installed or the slot no longer resolves.
    fn object_death_die_module_facts(
        &mut self,
        object_id: ObjectID,
        ordinal: usize,
    ) -> Option<ObjectDeathDieModuleFacts>;

    /// Execute the restored CreateObjectDie continuation for this slot.
    fn execute_object_death_pending_create(
        &mut self,
        object_id: ObjectID,
        ordinal: usize,
    ) -> GameLogicResult<()>;

    /// Stamp the native completion receipt before any module effect. This
    /// ordering makes reentrant death callbacks once-only just like the host's
    /// persisted runtime receipt requires.
    fn mark_object_death_die_module_completed(&mut self, object_id: ObjectID, source_index: u32);

    /// Execute one admitted module's host effect. The facts are the exact
    /// values used for admission; JetSlowDeath uses `jet_grounded` to choose
    /// its ground override without making a second terrain decision.
    fn execute_object_death_die_module_effect(
        &mut self,
        object_id: ObjectID,
        ordinal: usize,
        facts: ObjectDeathDieModuleFacts,
    ) -> GameLogicResult<()>;
}

/// Execute the portable portion of C++ Object::onDie's behavior-array walk.
///
/// C++ invokes every Die interface in the object's behavior array order; each
/// module then performs its own applicability check. Rust's native declaration
/// roster is immutable for this operation, while object state is deliberately
/// re-read before each slot because earlier synchronous effects may mutate it.
/// Filtered modules are semantically no-ops, so the host is invoked only for
/// admitted effects. Module-internal effects remain host-owned.
pub fn execute_object_death_die_modules<H>(
    host: &mut H,
    object_id: ObjectID,
    death_ordinal: u8,
) -> GameLogicResult<u32>
where
    H: ObjectDeathDieModuleHost + ?Sized,
{
    let count = host.object_death_die_module_count(object_id);
    let mut executed = 0u32;
    for ordinal in 0..count {
        let Some(facts) = host.object_death_die_module_facts(object_id, ordinal) else {
            break;
        };
        match admit_object_death_die_module(facts, death_ordinal) {
            ObjectDeathDieModuleAdmission::ExecutePendingCreate => {
                host.execute_object_death_pending_create(object_id, ordinal)?;
            }
            ObjectDeathDieModuleAdmission::Execute => {
                host.mark_object_death_die_module_completed(object_id, facts.source_index);
                host.execute_object_death_die_module_effect(object_id, ordinal, facts)?;
                executed += 1;
            }
            ObjectDeathDieModuleAdmission::SkipDieMux
            | ObjectDeathDieModuleAdmission::SkipCompleted => {}
        }
    }
    Ok(executed)
}

#[cfg(test)]
mod die_module_tests {
    use super::*;
    use crate::object::VeterancyLevel;

    fn mux() -> ObjectDeathDieMux {
        ObjectDeathDieMux {
            death_types: crate::damage::DEATH_TYPE_FLAGS_ALL,
            veterancy_levels: OBJECT_DEATH_VETERANCY_LEVEL_FLAGS_ALL,
            exempt_status: 0,
            required_status: 0,
        }
    }

    fn facts() -> ObjectDeathDieModuleFacts {
        ObjectDeathDieModuleFacts {
            source_index: 3,
            interface: ObjectDeathDieModuleInterface::DieMux,
            gate: mux(),
            pending_create: false,
            completed: false,
            jet_grounded: false,
            veterancy_level: VeterancyLevel::Veteran,
            object_status_bits: 0,
        }
    }

    #[test]
    fn die_mux_matches_cpp_death_veterancy_and_status_filters() {
        let mut gate = mux();
        assert!(gate.allows(0, VeterancyLevel::Veteran, 0));
        gate.death_types = 1u32 << 31;
        assert!(gate.allows(0, VeterancyLevel::Veteran, 0));
        assert!(!gate.allows(2, VeterancyLevel::Veteran, 0));

        let mut gate = mux();
        gate.veterancy_levels = 1u32 << VeterancyLevel::Elite as u32;
        assert!(!gate.allows(0, VeterancyLevel::Veteran, 0));
        assert!(gate.allows(0, VeterancyLevel::Elite, 0));

        let mut gate = mux();
        gate.exempt_status = 1u64 << 41;
        assert!(!gate.allows(0, VeterancyLevel::Veteran, 1u64 << 41));
        assert!(gate.allows(0, VeterancyLevel::Veteran, 1u64 << 40));

        let mut gate = mux();
        gate.required_status = (1u64 << 21) | (1u64 << 22);
        assert!(!gate.allows(0, VeterancyLevel::Veteran, 1u64 << 21));
        assert!(gate.allows(0, VeterancyLevel::Veteran, (1u64 << 21) | (1u64 << 22)));
    }

    #[test]
    fn pending_create_precedes_gate_and_completion_receipts() {
        let mut input = facts();
        input.pending_create = true;
        input.completed = true;
        input.gate.death_types = crate::damage::DEATH_TYPE_FLAGS_NONE;
        assert_eq!(
            admit_object_death_die_module(input, 2),
            ObjectDeathDieModuleAdmission::ExecutePendingCreate
        );
    }

    #[test]
    fn direct_parachute_and_grounded_jet_interfaces_bypass_die_mux() {
        for interface in [
            ObjectDeathDieModuleInterface::DirectImplementation,
            ObjectDeathDieModuleInterface::ParachuteContainOverride,
        ] {
            let mut input = facts();
            input.interface = interface;
            input.gate.death_types = crate::damage::DEATH_TYPE_FLAGS_NONE;
            assert_eq!(
                admit_object_death_die_module(input, 2),
                ObjectDeathDieModuleAdmission::Execute
            );
        }

        let mut input = facts();
        input.interface = ObjectDeathDieModuleInterface::JetSlowDeath;
        input.jet_grounded = true;
        input.gate.death_types = crate::damage::DEATH_TYPE_FLAGS_NONE;
        assert_eq!(
            admit_object_death_die_module(input, 2),
            ObjectDeathDieModuleAdmission::Execute
        );
        input.jet_grounded = false;
        assert_eq!(
            admit_object_death_die_module(input, 2),
            ObjectDeathDieModuleAdmission::SkipDieMux
        );
    }

    #[test]
    fn completion_is_checked_after_die_mux_admission() {
        let mut input = facts();
        input.completed = true;
        input.gate.death_types = crate::damage::DEATH_TYPE_FLAGS_NONE;
        assert_eq!(
            admit_object_death_die_module(input, 2),
            ObjectDeathDieModuleAdmission::SkipDieMux
        );
        input.gate = mux();
        assert_eq!(
            admit_object_death_die_module(input, 2),
            ObjectDeathDieModuleAdmission::SkipCompleted
        );
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Event {
        Count,
        Facts(usize),
        Pending(usize),
        Mark(u32),
        Effect(usize),
    }

    struct Host {
        slots: Vec<Option<ObjectDeathDieModuleFacts>>,
        events: Vec<Event>,
        complete_on_mark: bool,
    }

    impl Host {
        fn new(slots: Vec<Option<ObjectDeathDieModuleFacts>>) -> Self {
            Self {
                slots,
                events: Vec::new(),
                complete_on_mark: false,
            }
        }
    }

    impl ObjectDeathDieModuleHost for Host {
        fn object_death_die_module_count(&mut self, _object_id: ObjectID) -> usize {
            self.events.push(Event::Count);
            self.slots.len()
        }

        fn object_death_die_module_facts(
            &mut self,
            _object_id: ObjectID,
            ordinal: usize,
        ) -> Option<ObjectDeathDieModuleFacts> {
            self.events.push(Event::Facts(ordinal));
            self.slots.get(ordinal).copied().flatten()
        }

        fn execute_object_death_pending_create(
            &mut self,
            _object_id: ObjectID,
            ordinal: usize,
        ) -> GameLogicResult<()> {
            self.events.push(Event::Pending(ordinal));
            Ok(())
        }

        fn mark_object_death_die_module_completed(
            &mut self,
            _object_id: ObjectID,
            source_index: u32,
        ) {
            self.events.push(Event::Mark(source_index));
            if self.complete_on_mark {
                if let Some(slot) = self
                    .slots
                    .iter_mut()
                    .flatten()
                    .find(|slot| slot.source_index == source_index)
                {
                    slot.completed = true;
                }
            }
        }

        fn execute_object_death_die_module_effect(
            &mut self,
            _object_id: ObjectID,
            ordinal: usize,
            _facts: ObjectDeathDieModuleFacts,
        ) -> GameLogicResult<()> {
            self.events.push(Event::Effect(ordinal));
            Ok(())
        }
    }

    #[test]
    fn executor_walks_template_order_marks_before_effect_and_skips_ineligible_slots() {
        let mut filtered = facts();
        filtered.source_index = 10;
        filtered.gate.death_types = crate::damage::DEATH_TYPE_FLAGS_NONE;
        let mut first = facts();
        first.source_index = 11;
        let mut completed = facts();
        completed.source_index = 12;
        completed.completed = true;
        let mut pending = facts();
        pending.source_index = 13;
        pending.pending_create = true;
        let mut last = facts();
        last.source_index = 14;
        let mut host = Host::new(vec![
            Some(filtered),
            Some(first),
            Some(completed),
            Some(pending),
            Some(last),
        ]);

        assert_eq!(
            execute_object_death_die_modules(&mut host, 99, 0).unwrap(),
            2
        );
        assert_eq!(
            host.events,
            [
                Event::Count,
                Event::Facts(0),
                Event::Facts(1),
                Event::Mark(11),
                Event::Effect(1),
                Event::Facts(2),
                Event::Facts(3),
                Event::Pending(3),
                Event::Facts(4),
                Event::Mark(14),
                Event::Effect(4),
            ]
        );
    }

    #[test]
    fn executor_requeries_facts_after_every_effect_and_stops_when_object_is_missing() {
        let mut first = facts();
        first.source_index = 20;
        let mut host = Host::new(vec![Some(first), None, Some(facts())]);
        assert_eq!(
            execute_object_death_die_modules(&mut host, 99, 0).unwrap(),
            1
        );
        assert_eq!(
            host.events,
            [
                Event::Count,
                Event::Facts(0),
                Event::Mark(20),
                Event::Effect(0),
                Event::Facts(1),
            ]
        );
    }
}
