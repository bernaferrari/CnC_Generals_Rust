//! Thing/handle adapters, display, score/bounty traits, and [`ObjectArcExt`].


use super::*;

// Implement Thing trait for higher-level gameplay API

impl engine_module::Object for Object {
    fn get_object_id(&self) -> ObjectID {
        self.id
    }

    fn get_behavior_modules(&self) -> Vec<Arc<dyn engine_module::Module>> {
        self.installed
            .entries
            .iter()
            .map(|entry| {
                Arc::new(BehaviorModuleProxy::new(Arc::clone(entry)))
                    as Arc<dyn engine_module::Module>
            })
            .collect()
    }

    fn init_object(&self) {
        // The engine-facing Object trait only provides `&self`; mutating here would
        // require undefined behavior. Real initialization occurs on owned object handles.
    }
}

impl Object {
    /// The world this Object was assembled in, or whose GameLogic admitted
    /// it (C++ the GameEngine that owns it).
    pub(crate) fn owning_world_services(
        &self,
    ) -> Option<Arc<crate::system::engine_stores::WorldServices>> {
        self.owner_world.as_ref().and_then(Weak::upgrade)
    }

    /// Only detached compatibility objects may borrow a published world.
    /// Losing a previously bound owner must never select a same-ID peer.
    pub(crate) fn observation_services(&self) -> Option<Arc<crate::system::engine_stores::WorldServices>> {
        if self.owner_world.is_some() {
            self.owning_world_services()
        } else {
            crate::system::engine_stores::try_active_services()
        }
    }

    /// Timers and containment transitions share the receiving session's frame.
    pub(crate) fn observation_frame(&self) -> UnsignedInt {
        self.observation_services()
            .map_or(0, |world| world.logic_frame())
    }

    pub(crate) fn admit_to_world(
        &mut self,
        world: &Arc<crate::system::engine_stores::WorldServices>,
    ) -> bool {
        if let Some(owner) = &self.owner_world {
            return owner.ptr_eq(&Arc::downgrade(world));
        }
        self.owner_world = Some(Arc::downgrade(world));
        true
    }

    /// Fixture Objects built outside assembly join `world` as if assembled there.
    #[cfg(test)]
    pub(crate) fn bind_owner_world_for_test(
        &mut self,
        world: &Arc<crate::system::engine_stores::WorldServices>,
    ) {
        self.owner_world = Some(Arc::downgrade(world));
    }
}

// Display implementation for debugging
impl fmt::Display for Object {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.name.is_empty() {
            let team_name = {
                let team = self.get_team();
                team.and_then(|t| t.try_read().ok().map(|g| g.get_name().to_string()))
                    .unwrap_or_else(|| "None".to_string())
            };
            write!(
                f,
                "Object {} ({}) [Team: {}]",
                self.id, self.name, team_name
            )
        } else {
            let team_name = {
                let team = self.get_team();
                team.and_then(|t| t.try_read().ok().map(|g| g.get_name().to_string()))
                    .unwrap_or_else(|| "None".to_string())
            };
            write!(f, "Object {} [Team: {}]", self.id, team_name)
        }
    }
}

// =========================================================
// Trait Implementations for ScoreKeeper and Bounty System
// These allow the Object to work with Player and ScoreKeeper
// without creating circular dependencies.
// =========================================================

impl game_engine::common::rts::score_keeper::ScoreableObject for Object {
    fn get_score_template_name(&self) -> &str {
        self.get_template_name()
    }

    fn get_score_kindof_mask(&self) -> game_engine::common::rts::score_keeper::KindOfMaskType {
        // Convert from the game's KindOf to the score_keeper's KindOfMaskType
        use game_engine::common::rts::score_keeper::KindOf as ScoreKindOf;

        let mut mask = game_engine::common::rts::score_keeper::KindOfMaskType::new();

        // Map the game's KindOf to score_keeper's simplified KindOf
        // Note: We use `is_kind_of` which takes crate::common::KindOf
        if self.is_kind_of(KindOf::Structure) {
            mask.set(ScoreKindOf::Structure);
        }
        if self.is_kind_of(KindOf::Infantry) {
            mask.set(ScoreKindOf::Infantry);
        }
        if self.is_kind_of(KindOf::Vehicle) {
            mask.set(ScoreKindOf::Vehicle);
        }
        if self.is_kind_of(KindOf::Score) {
            mask.set(ScoreKindOf::Score);
        }
        if self.is_kind_of(KindOf::ScoreCreate) {
            mask.set(ScoreKindOf::ScoreCreate);
        }
        if self.is_kind_of(KindOf::ScoreDestroy) {
            mask.set(ScoreKindOf::ScoreDestroy);
        }
        mask
    }

    fn get_score_controlling_player_index(&self) -> Option<i32> {
        self.get_controlling_player()
            .and_then(|p| p.read().ok().map(|g| g.get_player_index()))
    }

    fn is_score_under_construction(&self) -> bool {
        self.test_status(ObjectStatusTypes::UnderConstruction)
    }
}

impl game_engine::common::rts::player::BountyObject for Object {
    fn calc_cost_to_build(&self) -> i32 {
        let player = self.get_controlling_player();
        let Ok(guard) = player.as_ref().map(|player| player.read()).transpose() else {
            return self.thing_template.calc_cost_to_build(None);
        };
        match guard.as_ref() {
            Some(guard) => self
                .thing_template
                .calc_cost_to_build(Some(&**guard as &dyn std::any::Any)),
            None => self.thing_template.calc_cost_to_build(None),
        }
    }

    fn is_under_construction(&self) -> bool {
        self.test_status(ObjectStatusTypes::UnderConstruction)
    }

    fn bounty_anchor(&self) -> (f32, f32, f32) {
        let pos = self.get_position();
        (pos.x, pos.y, pos.z)
    }
}

impl game_engine::common::rts::player::SkillPointObject for Object {
    fn get_skill_point_value(
        &self,
        _killer: &dyn game_engine::common::rts::player::SkillPointObject,
    ) -> i32 {
        let level = self.get_veterancy_level() as usize;
        self.thing_template.get_skill_point_value(level)
    }

    fn get_veterancy_level(&self) -> i32 {
        // Get veterancy level from experience tracker if available
        if let Some(tracker) = &self.experience_tracker {
            return tracker.get_veterancy_level() as i32;
        }
        0
    }

    fn is_under_construction(&self) -> bool {
        self.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
    }
}
