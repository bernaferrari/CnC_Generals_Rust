//! Object::onCollide runs one actor's modules. The pair loop owns reverse contact.
use crate::game_logic::{
    AIState, GameLogic, KindOf, Object, ObjectId, Role, ScriptPresentationEffects,
    combat::DamageType, host_usa_pilot::HostDeathType,
};
use generals_sim::GameLogicResult;

impl GameLogic {
    #[cfg(test)]
    pub(crate) fn dispatch_host_collide_modules(
        &mut self,
        self_id: ObjectId,
        other_id: ObjectId,
    ) -> GameLogicResult<()> {
        self.dispatch_host_collide_modules_with_effects(self_id, other_id, &mut Default::default())
    }

    #[cfg(test)]
    pub(crate) fn dispatch_host_collide_modules_with_effects(
        &mut self,
        self_id: ObjectId,
        other_id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        self.dispatch_host_collide_modules_at(self_id, other_id, None, effects)
    }

    pub(crate) fn dispatch_host_collide_modules_at(
        &mut self,
        self_id: ObjectId,
        other_id: ObjectId,
        contact_point: Option<glam::Vec3>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        if self_id == other_id {
            return Ok(());
        }
        let Some((us, other)) = self.objects.get(&self_id).zip(self.objects.get(&other_id)) else {
            return Ok(());
        };
        // Freeze intent before a module can interrupt the order or remove an actor.
        let entering = us.ai_state() == AIState::Entering
            && (us.targeting.target == Some(other_id) || us.container_id() == Some(other_id))
            && other.can_contain();
        let pilot = us.targeting.target == Some(other_id)
            && us
                .get_template()
                .destruction
                .veterancy_crate_collide
                .is_some();
        let collides = us.authored_crate_collides().cloned();
        let reverse_pickup = self.economy.income.host_money_crates.contains(other_id)
            && other.authored_crate_collides().is_none()
            && crate::game_logic::host_types::host_contains_ascii_ci(
                &other.identity.template_name,
                "crate",
            );

        if self.squish_contact(us, other) && !self.apply_squish(self_id, other_id, effects)? {
            return Ok(());
        }
        if let Some(modules) = collides
            && self.dispatch_owned_crate_contact(self_id, other_id, &modules, effects)?
        {
            return Ok(());
        }
        if self.economy.income.host_money_crates.contains(self_id)
            && self.try_crate_contact_with_effects(self_id, other_id, effects)?
        {
            return Ok(());
        }
        if pilot && self.complete_pilot_promotion(self_id, other_id, effects)? {
            return Ok(());
        }
        if entering && !self.board_on_contact(self_id, other_id, effects)? {
            return Ok(());
        }
        if reverse_pickup && self.economy.income.host_money_crates.contains(other_id) {
            self.try_crate_contact_with_effects(other_id, self_id, effects)?;
        }
        if let Some(point) = contact_point {
            self.dispatch_railroad_contact(self_id, other_id, point, effects)?;
        }
        self.fire_host_weapon_collide_with_effects(self_id, other_id, effects)
    }

    /// FireWeaponCollide.cpp:52-67 reloads on every contact. The module
    /// never latches m_everFired after dispatch.
    fn fire_host_weapon_collide_with_effects(
        &mut self,
        source: ObjectId,
        victim: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        use gamelogic::object::collide::fire_weapon_collide::FireWeaponCollideModuleData;
        use generals_sim::object::ObjectStatusMaskType;

        let Some(us) = self.objects.get(&source) else {
            return Ok(());
        };
        let template = us.get_template();
        if !template
            .draw
            .receiving_client_template
            .as_ref()
            .is_some_and(|t| t.has_fire_weapon_collide)
            || !us.is_alive()
        {
            return Ok(());
        }
        let Some(data) =
            template.authored_module_data::<FireWeaponCollideModuleData>("FireWeaponCollide")
        else {
            return Ok(());
        };
        let status = ObjectStatusMaskType::from_bits_retain(us.object_status_mask_for_queries());
        if !data.weapon.gate.can_fire(status, false) {
            return Ok(());
        }
        let Some(rule) = data.weapon.weapon_name.as_deref().and_then(|name| {
            self.rules
                .combat_rules
                .weapon_definitions
                .as_ref()?
                .get_by_name(name)
        }) else {
            return Ok(());
        };
        drop(data);
        let amount = rule.primary_damage.max(0.0);
        if amount > 0. && self.objects.get(&victim).is_some_and(Object::is_alive) {
            self.apply_settled_damage_owned_with_effects(
                victim,
                amount,
                Some(source),
                DamageType::from_store(rule.damage_type),
                HostDeathType::from_store(rule.death_type),
                None,
                effects,
            )?;
        }
        Ok(())
    }

    /// SquishCollide.cpp:51-104 runs on the victim, independently of the
    /// crusher's overlap velocity gate. A hijacker closing on its goal is exempt.
    fn squish_contact(&self, victim: &Object, crusher: &Object) -> bool {
        use crate::game_logic::host_squish_collide::{
            authored_crusher_geometry, should_skip_squish_for_goal_ability,
            squish_geom_collides_with, template_has_hijacker_update, velocity_toward_victim,
        };
        if !victim.motion.collision.has_squish_collide
            || crusher.motion.collision.crusher_level == 0
            || victim.is_kind_of(KindOf::Vehicle)
            || (self.rules.motion_rules.enhanced() && crusher.rams())
            || !super::contact_policy::can_run_over(self, crusher, victim)
        {
            return false;
        }
        let target = victim.targeting.target;
        if target == Some(crusher.id)
            && should_skip_squish_for_goal_ability(
                target,
                crusher.id,
                template_has_hijacker_update(&victim.thing().template),
                victim.plays(Role::TankHunter) && victim.ai_state() == AIState::SpecialAbility,
            )
        {
            return false;
        }
        let from = crusher.get_position();
        let to = victim.get_position();
        let velocity = crusher.movement.velocity;
        if !velocity_toward_victim((from.x, from.z), (to.x, to.z), (velocity.x, velocity.z)) {
            return false;
        }
        let height = |object: &Object| {
            let geometry = &object.thing().geometry;
            (geometry.bounds_max.y - geometry.bounds_min.y)
                .abs()
                .max(geometry.radius)
                .max(1.)
        };
        let shape = &crusher.thing().geometry;
        let half_width = (shape.bounds_max.x - shape.bounds_min.x).abs() * 0.5;
        let major = shape
            .radius
            .max(crusher.display.selection_radius)
            .max(half_width)
            .max(1.);
        let victim_shape = victim.geometry_info();
        let victim_height = if victim_shape.authored {
            victim_shape.height.max(0.01)
        } else {
            height(victim)
        };
        squish_geom_collides_with(
            (from.x, from.y, from.z),
            crusher.get_orientation(),
            authored_crusher_geometry(crusher.geometry_info(), major, height(crusher)),
            (to.x, to.y, to.z),
            victim.get_orientation(),
            victim_height,
        )
    }

    fn apply_squish(
        &mut self,
        victim: ObjectId,
        crusher: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let Some((actor, other)) = self
            .objects
            .handle(victim)
            .zip(self.objects.handle(crusher))
        else {
            return Ok(false);
        };
        let context = crate::game_logic::object::DamageHitContext::new(
            self.objects.get(&crusher),
            None,
            DamageType::Crush,
        );
        self.apply_owned_damage_with_effects(
            victim,
            crate::game_logic::host_squish_collide::SQUISH_HUGE_DAMAGE,
            Some(crusher),
            DamageType::Crush,
            HostDeathType::Crushed,
            None,
            &context,
            effects,
        )?;
        // Even a rejected hit exposes a defector, but never a replacement actor.
        let Some(victim) = self.objects.resolve_mut(&actor) else {
            return Ok(false);
        };
        victim.blow_defector_cover();
        Ok(self.objects.resolve(&other).is_some())
    }
}
