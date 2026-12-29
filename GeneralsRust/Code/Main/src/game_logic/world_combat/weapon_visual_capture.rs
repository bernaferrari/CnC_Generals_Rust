//! Pre-mutation owner seam for C++ `WeaponTemplate::fireWeaponTemplate` visuals.
//!
//! Capture must run before `consume_ammo_on_fire_named`, projectile queue, or
//! stealth break. Barrel read is non-advancing; advance stays in
//! `record_accepted_weapon_discharge`.

use generals_game_domain::math::PortableMath as _;
use super::super::*;
use crate::presentation_frame::FrozenWeaponVisualSourceGate;
use generals_sim::weapon::WeaponSlotType;
use generals_sim::weapon::WeaponDefinition as WeaponTemplate;

/// Object-local facts sampled before ammo / stealth mutation.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingWeaponVisualDispatchCapture {
    pub weapon_slot: WeaponSlotType,
    pub fired_barrel: u8,
    pub source_has_drawable: bool,
    pub source_is_stealthed: bool,
    pub source_is_detected: bool,
    pub source_is_disguised: bool,
    pub source_is_mine: bool,
    pub weapon_plays_fx_when_stealthed: bool,
    pub selected_fx_is_present: bool,
    pub logic_frame: u32,
    pub suspend_fx_frame: u32,
    pub recoil_amount: f32,
    pub source_orientation: f32,
    pub source_pos: [f32; 3],
    pub target_id: Option<ObjectId>,
    pub target_pos: Option<[f32; 3]>,
    pub is_contact_weapon: bool,
    /// FireFX inputs captured from the accepted weapon before callbacks.
    pub weapon_speed: f32,
    pub damage_radius: f32,
    pub ammo_at_capture: Option<u32>,
    pub stealthed_at_capture: bool,
    pub template_name: String,
    pub draw_state_revision: u64,
    pub model_condition_bits: u128,
    /// C++ `Weapon.cpp:904` selected FXList name after veterancy lookup.
    pub selected_fx_name: String,
    /// C++ `isProjectileDetonation` argument to `fireWeaponTemplate`.
    pub is_projectile_detonation: bool,
    /// Temporary behavior weapons have no Object WeaponSet instance.
    pub weapon_revision: Option<u64>,
}

impl PendingWeaponVisualDispatchCapture {
    pub fn source_gate(&self, source_is_locally_controlled: bool) -> FrozenWeaponVisualSourceGate {
        FrozenWeaponVisualSourceGate {
            source_has_drawable: self.source_has_drawable,
            source_is_locally_controlled,
            source_is_stealthed: self.source_is_stealthed,
            source_is_detected: self.source_is_detected,
            source_is_disguised: self.source_is_disguised,
            source_is_mine: self.source_is_mine,
            weapon_plays_fx_when_stealthed: self.weapon_plays_fx_when_stealthed,
            selected_fx_is_present: self.selected_fx_is_present,
            logic_frame: self.logic_frame,
            suspend_fx_frame: self.suspend_fx_frame,
        }
    }
}

pub fn source_is_locally_controlled(
    owner_player_id: Option<u32>,
    local_player_id: Option<u32>,
) -> bool {
    match (owner_player_id, local_player_id) {
        (Some(owner), Some(local)) => owner == local,
        _ => false,
    }
}

pub fn recoil_dir_from_positions(source: Vec3, victim: Vec3, recoil_amount: f32) -> f32 {
    if recoil_amount == 0.0 {
        0.0
    } else {
        (victim.z - source.z).p_atan2(victim.x - source.x)
    }
}

pub fn geometry_center(position: Vec3, geometry: &GeometryInfo) -> Vec3 {
    let height = (geometry.bounds_max.y - geometry.bounds_min.y).max(0.0);
    Vec3::new(position.x, position.y + height * 0.5, position.z)
}

/// C++ `Weapon.cpp:904` selects one FX list using the firing object's veterancy.
pub(super) fn select_weapon_template_fx(
    rule: &WeaponTemplate,
    veterancy: VeterancyLevel,
    is_projectile_detonation: bool,
) -> &str {
    let fx = if is_projectile_detonation {
        rule.get_projectile_detonate_fx(veterancy)
    } else {
        rule.get_fire_fx(veterancy)
    };
    fx.map_or("", |list| list.name())
}

fn fire_fx_speed(speed: f32) -> f32 {
    if speed > 0.0 && speed < 999_000.0 { speed } else { 0.0 }
}

impl Object {
    /// Snapshot visual-dispatch facts before ammo, projectile, or stealth mutation.
    pub fn capture_pending_weapon_visual_dispatch(
        &mut self,
        slot: u8,
        logic_frame: u32,
        target_id: Option<ObjectId>,
        target_pos: Option<Vec3>,
    ) -> bool {
        self.capture_pending_weapon_visual_dispatch_ex(
            slot,
            logic_frame,
            target_id,
            target_pos,
            false,
        )
    }

    pub fn capture_pending_weapon_visual_dispatch_ex(
        &mut self,
        slot: u8,
        logic_frame: u32,
        target_id: Option<ObjectId>,
        target_pos: Option<Vec3>,
        is_projectile_detonation: bool,
    ) -> bool {
        let Some(weapon_slot) = WeaponSlotType::from_u32(u32::from(slot)) else {
            self.display.visuals.pending_weapon_visual_capture = None;
            return false;
        };
        let Some(fired_barrel) = self.fired_barrel_for_slot(slot) else {
            self.display.visuals.pending_weapon_visual_capture = None;
            return false;
        };
        let rule = self.borrow_selected_native_weapon_rule(slot);
        let selected_fx = rule.map_or("", |rule| {
            select_weapon_template_fx(rule, self.veterancy.experience.level, is_projectile_detonation)
        }).to_owned();
        let Some(weapon) = self.armament.slot(slot) else {
            self.display.visuals.pending_weapon_visual_capture = None;
            return false;
        };
        let weapon_speed = fire_fx_speed(rule.map_or(weapon.projectile_speed, |rule| rule.weapon_speed));
        let damage_radius = rule.map_or(weapon.splash_radius, |rule| rule.primary_damage_radius);
        let is_contact_weapon = rule.map_or_else(
            || generals_sim::weapon::is_contact_weapon(weapon.range),
            WeaponTemplate::is_contact_weapon,
        );
        let source_pos = self.get_position();
        let capture = PendingWeaponVisualDispatchCapture {
            weapon_slot,
            fired_barrel,
            source_has_drawable: self.display.visuals.has_drawable,
            source_is_stealthed: self.status.stealthed,
            source_is_detected: self.status.detected,
            source_is_disguised: self.status.disguised,
            source_is_mine: self.is_kind_of(KindOf::Mine),
            weapon_plays_fx_when_stealthed: rule
                .as_ref()
                .is_some_and(|rule| rule.play_fx_when_stealthed),
            selected_fx_is_present: !selected_fx.is_empty(),
            logic_frame,
            suspend_fx_frame: weapon.suspend_fx_frame,
            recoil_amount: rule.map_or(0.0, |rule| rule.weapon_recoil),
            source_orientation: self.get_orientation(),
            source_pos: [source_pos.x, source_pos.y, source_pos.z],
            target_id,
            target_pos: target_pos.map(|pos| [pos.x, pos.y, pos.z]),
            is_contact_weapon,
            weapon_speed,
            damage_radius,
            ammo_at_capture: weapon.ammo,
            stealthed_at_capture: self.status.stealthed,
            template_name: self.identity.template_name.clone(),
            draw_state_revision: self.display.visuals.visual_draw_state_revision.max(1),
            model_condition_bits: self.model_condition_bits,
            selected_fx_name: selected_fx,
            is_projectile_detonation,
            weapon_revision: self.weapon_instance_revision(slot),
        };
        self.display.visuals.pending_weapon_visual_capture = Some(Box::new(capture));
        true
    }

    pub fn capture_pending_temporary_weapon_visual_dispatch(
        &mut self,
        rule: &WeaponTemplate,
        damage_radius: f32,
        current_barrel: i32,
        suspend_fx_frame: u32,
        ammo_in_clip: Option<u32>,
        logic_frame: u32,
        target_pos: Vec3,
    ) -> bool {
        let fired_barrel = u8::try_from(current_barrel.max(0)).unwrap_or(0);
        let selected_fx = select_weapon_template_fx(rule, self.veterancy.experience.level, false).to_owned();
        let source_pos = self.get_position();
        self.display.visuals.pending_weapon_visual_capture = Some(Box::new(PendingWeaponVisualDispatchCapture {
            weapon_slot: WeaponSlotType::Primary,
            fired_barrel,
            source_has_drawable: self.display.visuals.has_drawable,
            source_is_stealthed: self.status.stealthed,
            source_is_detected: self.status.detected,
            source_is_disguised: self.status.disguised,
            source_is_mine: self.is_kind_of(KindOf::Mine),
            weapon_plays_fx_when_stealthed: rule.play_fx_when_stealthed,
            selected_fx_is_present: !selected_fx.is_empty(),
            logic_frame,
            suspend_fx_frame,
            recoil_amount: rule.weapon_recoil,
            source_orientation: self.get_orientation(),
            source_pos: [source_pos.x, source_pos.y, source_pos.z],
            target_id: None,
            target_pos: Some([target_pos.x, target_pos.y, target_pos.z]),
            is_contact_weapon: rule.is_contact_weapon(),
            weapon_speed: fire_fx_speed(rule.weapon_speed),
            damage_radius,
            ammo_at_capture: ammo_in_clip,
            stealthed_at_capture: self.status.stealthed,
            template_name: self.identity.template_name.clone(),
            draw_state_revision: self.display.visuals.visual_draw_state_revision.max(1),
            model_condition_bits: self.model_condition_bits,
            selected_fx_name: selected_fx,
            is_projectile_detonation: false,
            weapon_revision: None,
        }));
        true
    }

    pub fn take_pending_weapon_visual_capture(
        &mut self,
    ) -> Option<PendingWeaponVisualDispatchCapture> {
        self.display.visuals.pending_weapon_visual_capture.take().map(|state| *state)
    }
}
