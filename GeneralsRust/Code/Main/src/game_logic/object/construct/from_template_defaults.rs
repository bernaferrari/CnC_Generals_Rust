// Component defaults used when constructing the owning type.

impl Default for crate::game_logic::object::entity::ActorVeterancy {
    fn default() -> Self {
        Self {
            experience: Experience::default(),
            experience_sink: None,
            experience_scalar: 1.0,
        }
    }
}
