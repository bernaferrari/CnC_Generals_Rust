//! Mutable firing state for one concrete WeaponSet slot.

use super::{ScatterTargets, WeaponDefinition};
use serde::{Deserialize, Serialize};

/// A saved cursor awaiting a host-side, validated W3D barrel topology.
///
/// The cursor is deliberately bound to the exact active host WeaponSet slot
/// source and its authored cadence.  A later conditional set change must not
/// apply a save cursor that belonged to the old C++ `Weapon` instance.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingRestoredWeaponBarrelCursor {
    current_barrel: u8,
    shots_left_on_barrel: u32,
}

/// Mutable firing state for one active C++ WeaponSet slot.
///
/// `shots_per_barrel` and `barrel_count` are re-derived from authored weapon
/// and draw data.  Save/load persists only `current_barrel` and
/// `shots_left_on_barrel`; the private source key lets a conditional set swap
/// reset the cursor exactly as C++ destroys and rebuilds its Weapon instances.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponInstanceState {
    /// C++ `Weapon::m_curBarrel`.
    pub current_barrel: u8,
    /// C++ `WeaponTemplate::m_shotsPerBarrel`, clamped to at least one.
    pub shots_per_barrel: u32,
    /// Number of validated draw barrels for this slot.
    ///
    /// Zero is a real, known C++ `Drawable::getBarrelCount` answer: no active
    /// draw module supplied a barrel for this slot.  The initial one-barrel
    /// value is the separate fail-closed state used before the host cache can
    /// validate a Draw topology.
    pub barrel_count: u8,
    /// C++ `Weapon::m_numShotsForCurBarrel`.
    pub shots_left_on_barrel: u32,
    /// Exact active Weapon.ini identity used to configure this state.  It is
    /// a runtime cache, never an authority for template selection.
    #[serde(skip)]
    source_weapon_name: Option<String>,
    /// A restored cursor whose saved barrel index cannot be validated until
    /// a later authoritative draw-topology configuration supplies the actual
    /// barrel count.  Keeping it out of serde avoids reintroducing renderer
    /// cache state into Object persistence; the snapshot layer stores the two
    /// primitive cursor values directly.
    #[serde(skip)]
    pending_restored_cursor: Option<PendingRestoredWeaponBarrelCursor>,
    #[serde(skip)]
    instance_revision: u64,
    #[serde(skip)]
    scatter_targets: Option<ScatterTargets>,
}

impl Default for WeaponInstanceState {
    fn default() -> Self {
        Self::new(1, 1, None)
    }
}

impl WeaponInstanceState {
    pub fn new(
        shots_per_barrel: u32,
        barrel_count: u8,
        source_weapon_name: Option<String>,
    ) -> Self {
        let shots_per_barrel = shots_per_barrel.max(1);
        Self {
            current_barrel: 0,
            shots_per_barrel,
            barrel_count,
            shots_left_on_barrel: shots_per_barrel,
            source_weapon_name,
            pending_restored_cursor: None,
            instance_revision: 0,
            scatter_targets: None,
        }
    }

    pub fn advance_after_shot(&mut self) {
        self.pending_restored_cursor = None;
        let shots_per_barrel = self.shots_per_barrel.max(1);
        if self.shots_left_on_barrel == 0 {
            self.shots_left_on_barrel = shots_per_barrel;
        }
        self.shots_left_on_barrel = self.shots_left_on_barrel.saturating_sub(1);
        if self.shots_left_on_barrel == 0 {
            // C++ increments `Weapon::m_curBarrel` after the final shot and
            // only resets it when `privateFireWeapon` next compares that raw
            // cursor to the *current* Drawable barrel count. Do not modulo
            // here: a condition-state topology may have changed before the
            // following discharge.
            self.current_barrel = self.current_barrel.saturating_add(1);
            self.shots_left_on_barrel = shots_per_barrel;
        }
    }

    /// Mirror C++ `Weapon::privateFireWeapon`'s pre-fire cursor guard. The
    /// current Draw topology is authoritative at this instant, so an old
    /// cursor beyond the new count resets to barrel zero and a fresh authored
    /// shots-per-barrel cadence rather than wrapping modulo the new count.
    pub fn fired_barrel(&mut self) -> u8 {
        self.pending_restored_cursor = None;
        self.shots_per_barrel = self.shots_per_barrel.max(1);
        // C++ compares `m_curBarrel >= Drawable::getBarrelCount(slot)` before
        // every accepted shot.  A validated count of zero therefore resets
        // both mutable values on *every* pre-fire path, rather than behaving
        // as a synthetic one-barrel mesh whose cadence carries over.
        if self.barrel_count == 0 || self.current_barrel >= self.barrel_count {
            self.current_barrel = 0;
            self.shots_left_on_barrel = self.shots_per_barrel;
        } else if self.shots_left_on_barrel == 0
            || self.shots_left_on_barrel > self.shots_per_barrel
        {
            self.shots_left_on_barrel = self.shots_per_barrel;
        }
        self.current_barrel
    }

    /// Normalize source cadence without applying a Draw-topology overflow
    /// rule. This is used while a cursor is staged/restored and must retain
    /// C++'s transient post-last-shot index until the next actual fire.
    fn normalize_cadence_only(&mut self) {
        self.shots_per_barrel = self.shots_per_barrel.max(1);
        if self.shots_left_on_barrel == 0 || self.shots_left_on_barrel > self.shots_per_barrel {
            self.shots_left_on_barrel = self.shots_per_barrel;
        }
    }

    fn apply_restored_cursor(&mut self, current_barrel: u8, shots_left_on_barrel: u32) {
        self.current_barrel = current_barrel;
        self.shots_left_on_barrel = shots_left_on_barrel;
        self.normalize_cadence_only();
    }

    /// Identifies this slot's concrete weapon across synchronous callbacks.
    pub fn instance_revision(&self) -> u64 {
        self.instance_revision
    }

    pub fn replace_weapon_instance(&mut self) {
        let revision = self.instance_revision.wrapping_add(1);
        *self = Self::default();
        self.instance_revision = revision;
    }

    /// Refresh barrel cadence. A different weapon starts with a fresh scatter table.
    pub fn bind_source(&mut self, source: Option<&str>, shots_per_barrel: u32) {
        let source_changed = self.source_weapon_name.as_deref() != source;
        if source_changed || source.is_some() && self.shots_per_barrel != shots_per_barrel {
            let revision = self.instance_revision;
            let scatter_targets = if source_changed {
                None
            } else {
                self.scatter_targets.take()
            };
            *self = Self::new(shots_per_barrel, 1, source.map(str::to_owned));
            self.instance_revision = revision;
            self.scatter_targets = scatter_targets;
        } else {
            self.normalize_cadence_only();
        }
    }

    pub fn scatter_targets(&self) -> Option<&ScatterTargets> {
        self.scatter_targets.as_ref()
    }

    pub fn restore_scatter_targets(&mut self, targets: Option<ScatterTargets>) {
        self.scatter_targets = targets;
    }

    pub fn rebuild_scatter_targets(&mut self, rule: &WeaponDefinition) {
        self.scatter_targets.get_or_insert_with(Default::default)
            .rebuild(rule.scatter_targets.len());
    }

    pub fn take_scatter_offset(
        &mut self,
        rule: &WeaponDefinition,
        pick: impl FnOnce(i32) -> usize,
    ) -> Option<glam::Vec2> {
        if rule.scatter_targets.is_empty() {
            return None;
        }
        let sequence = self.scatter_targets.get_or_insert_with(|| {
            let mut sequence = ScatterTargets::default();
            sequence.rebuild(rule.scatter_targets.len());
            sequence
        });
        sequence.take(pick, |index| {
            let point = rule.scatter_targets.get(index)?;
            Some(glam::Vec2::new(point.x, point.y) * rule.scatter_target_scalar)
        })
    }

    /// Apply validated draw topology and resume any cursor saved for this slot.
    pub fn set_barrel_count(&mut self, count: u8) {
        self.barrel_count = count;
        if let Some(saved) = self.pending_restored_cursor.take() {
            self.apply_restored_cursor(saved.current_barrel, saved.shots_left_on_barrel);
        } else {
            self.normalize_cadence_only();
        }
    }

    /// A zero cursor count directs restore to initialize from authored cadence.
    pub fn cursor_for_snapshot(&self, source: Option<&str>, shots_per_barrel: u32) -> (u8, u32) {
        if self.source_weapon_name.as_deref() != source
            || source.is_some() && self.shots_per_barrel != shots_per_barrel
        {
            return (0, 0);
        }
        if let Some(saved) = &self.pending_restored_cursor {
            return (saved.current_barrel, saved.shots_left_on_barrel);
        }
        (self.current_barrel, self.shots_left_on_barrel)
    }

    /// Hold a restored multi-barrel index until draw topology is available.
    pub fn restore_cursor(&mut self, current_barrel: u8, shots_left_on_barrel: u32) {
        if self.barrel_count != 1 || current_barrel == 0 {
            self.apply_restored_cursor(current_barrel, shots_left_on_barrel);
            self.pending_restored_cursor = None;
        } else {
            self.pending_restored_cursor = Some(PendingRestoredWeaponBarrelCursor {
                current_barrel,
                shots_left_on_barrel,
            });
        }
    }
}
