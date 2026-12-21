// Instance-owned second material pass: transient driving-world observations.
#[derive(Debug, Clone, Copy)]
pub struct NativeMaterialObservation {
    pub binding_key: PresentationDirectDrawableBindingKey,
    pub effectively_dead: bool,
    pub frenzy: bool,
    pub look: crate::drawable::drawable::StealthLook,
    pub is_disguised: bool,
    pub is_mine: bool,
    pub friendly_opacity: f32,
    /// Last logic write, including changed-look writes. It is admitted once,
    /// after look metadata, and is never replayed by the Draw operation.
    pub pending_opacity: Option<f32>,
}

impl GameClient {
    fn validate_material_observations(
        &self,
        facts: &[NativeMaterialObservation],
    ) -> GameClientResult<()> {
        self.drawables.validate_material_observations(facts)
    }

    pub fn apply_presentation_material_command(
        &mut self,
        key: PresentationDirectDrawableBindingKey,
        opacity: f32,
    ) -> GameClientResult<()> {
        if self
            .presentation_direct_drawable_state(key.host_epoch, key.object_id)
            .is_none_or(|state| state.binding_key != key)
        {
            return Err(GameClientError::InvalidOperation(
                "stale native material command".into(),
            ));
        }
        let receiver = self
            .drawables
            .drawable_map
            .get_mut(&key.drawable_id)
            .and_then(|drawable| drawable.as_any_mut().downcast_mut::<BasicDrawable>())
            .ok_or_else(|| {
                GameClientError::InvalidOperation("native material receiver absent".into())
            })?;
        receiver.set_second_material_pass_opacity(opacity);
        Ok(())
    }

    /// Prevalidate before writing any receiver. Main acknowledges commands after
    /// this succeeds, independently of later device/particle failures.
    pub fn prepare_presentation_materials(
        &mut self,
        facts: &[NativeMaterialObservation],
    ) -> GameClientResult<()> {
        self.validate_material_observations(facts)?;
        for fact in facts {
            let receiver = self
                .drawables
                .drawable_map
                .get_mut(&fact.binding_key.drawable_id)
                .and_then(|drawable| drawable.as_any_mut().downcast_mut::<BasicDrawable>())
                .expect("prevalidated native material receiver");
            receiver.apply_stealth_look_metadata(
                fact.look,
                fact.is_disguised,
                fact.is_mine,
                fact.friendly_opacity,
            );
            if let Some(opacity) = fact.pending_opacity {
                receiver.set_second_material_pass_opacity(opacity);
            }
        }
        Ok(())
    }

    /// Visibility and material are observations of one admitted Drawable.
    /// Reading them never advances material animation.
    pub fn presentation_direct_draw_sample(
        &self,
        host_epoch: u64,
        object_id: ObjectID,
    ) -> Option<(PresentationDirectDrawableState, Option<f32>)> {
        let (state, drawable) = self.drawables.direct_drawable_sample(host_epoch, object_id)?;
        let opacity = drawable.as_any().downcast_ref::<BasicDrawable>()
            .map(BasicDrawable::material_pass_opacity);
        Some((state, opacity))
    }

    /// Completed presentation output only; it is never fed back into the owner.
    pub fn capture_presentation_material_opacities(
        &self,
    ) -> Vec<(PresentationDirectDrawableBindingKey, f32)> {
        self.drawables
            .native_drawable_order
            .iter()
            .filter_map(|id| {
                let key = self
                    .drawables
                    .presentation_direct_drawable_bindings
                    .get(id)?
                    .binding_key;
                let (state, opacity) =
                    self.presentation_direct_draw_sample(key.host_epoch, key.object_id)?;
                (state.binding_key == key).then_some((key, opacity?))
            })
            .collect()
    }

    fn resolve_material_draw_facts(
        &self,
        facts: &[NativeMaterialObservation],
    ) -> GameClientResult<game_engine::common::fast_hash::FxHashMap<PresentationDirectDrawableBindingKey, NativeMaterialObservation>>
    {
        self.drawables.resolve_material_draw_facts(facts)
    }

    fn advance_material_drawable(
        &mut self,
        id: DrawableId,
        by_key: &game_engine::common::fast_hash::FxHashMap<PresentationDirectDrawableBindingKey, NativeMaterialObservation>,
    ) -> GameClientResult<()> {
        self.drawables.advance_material_drawable(id, by_key)
    }

    fn advance_native_material_draw(
        &mut self,
        facts: &[NativeMaterialObservation],
    ) -> GameClientResult<()> {
        let by_key = self.resolve_material_draw_facts(facts)?;
        for id in self.drawables.native_drawable_order.clone() {
            self.advance_material_drawable(id, &by_key)?;
        }
        Ok(())
    }
}
