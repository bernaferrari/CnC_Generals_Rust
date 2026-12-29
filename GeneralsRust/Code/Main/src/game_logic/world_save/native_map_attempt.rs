//! Candidate effects belong to one complete map attempt, including early failure.
use super::*;

use super::world_load::{MapProgress, MapRequest, map_effects};
use crate::game_logic::NativeMapAdmission;
use generals_sim::terrain::WaterGridState;

impl GameLogic {
    pub(super) fn load_map_attempt(
        &mut self,
        request: MapRequest<'_>,
        water_delivery: Option<&mut dyn FnMut(&WaterGridState)>,
        native: Option<&mut dyn NativeMapAdmission>,
        progress: &mut MapProgress<'_>,
    ) -> Result<bool, String> {
        self.with_own_services_mut(|world| {
            world.admit_map_attempt(request, water_delivery, native, progress)
        })
    }

    fn admit_map_attempt(
        &mut self,
        request: MapRequest<'_>,
        water_delivery: Option<&mut dyn FnMut(&WaterGridState)>,
        mut native: Option<&mut dyn NativeMapAdmission>,
        progress: &mut MapProgress<'_>,
    ) -> Result<bool, String> {
        // A loaned interpreter or missing accepted baseline cannot authorize
        // destructive replacement of any outgoing attempt.
        self.validate_map_replacement_preflight()?;
        let kind = self.begin_map_admission_attempt()?;
        let result = (|| {
            self.discard_map_attempt(&mut native)?;
            let receiver = native
                .as_mut()
                .map(|host| &mut **host as &mut dyn NativeMapAdmission);
            let accepted = self.load_map_contents(request, water_delivery, receiver, progress)?;
            if accepted {
                if kind.is_new()
                    && let Some(native) = native.as_mut()
                {
                    native.on_level_start(self)?;
                }
                // Cancellation at the final milestone must still retire this attempt.
                self.map_progress(progress, 1.0, "Map load complete")?;
            }
            Ok(accepted)
        })();
        // Cleanup and the owned phase restoration both run on rejection/error.
        // In particular cleanup failure cannot strand this world in NewMap.
        let cleanup = if matches!(&result, Ok(true)) {
            Ok(())
        } else {
            // Failed content may already own Objects. Their onDelete/native
            // phases precede candidate resource discard, just as on retry.
            // Terminal failure returns before discard and never retries it.
            self.discard_map_attempt(&mut native)
        };
        let finish = self.finish_map_admission_attempt(kind);
        let outcome = match (result, cleanup, finish) {
            (result, Ok(()), Ok(())) => result,
            (result, cleanup, finish) => Err(format!(
                "map admission failed: result={result:?}; cleanup={cleanup:?}; phase={finish:?}"
            )),
        };
        // Progress can fail before reset or after activation. Once replacement
        // began, neither the outgoing nor the rejected map is playable.
        if !matches!(outcome, Ok(true)) {
            self.scenario.map_load.map_loaded = false;
        }
        outcome
    }

    pub(crate) fn validate_map_replacement_preflight(&self) -> Result<(), String> {
        if self.has_unregistered_host_objects() {
            return Err("map admission cannot replace an unfinished Object constructor".into());
        }
        if self
            .definitions
            .object_content
            .receiving_module_content
            .is_some()
            && self
                .definitions
                .object_content
                .receiving_template_baseline
                .is_none()
        {
            return Err("Receiving map admission has no accepted host template baseline".into());
        }
        if self.scenario.scripting.session_scripts.is_none() {
            return Err("Map admission requires the receiving ScriptEngine to be returned".into());
        }
        if let Some(error) = self.object_retirement_error() {
            return Err(error.to_string());
        }
        if self.work.object_lifecycle_callback_depth != 0 {
            return Err("map admission cannot replace an active Object lifecycle callback".into());
        }
        Ok(())
    }

    /// Destroy logical objects before discarding the native resources their
    /// onDelete callbacks may still need. Empty worlds never borrow effects.
    fn discard_map_attempt(
        &mut self,
        native: &mut Option<&mut dyn NativeMapAdmission>,
    ) -> Result<(), String> {
        if !self.objects.registered_is_empty() || self.has_pending_object_removals() {
            self.destroy_all_objects_immediate_with_effects_checked(&mut map_effects(native))
                .map_err(|error| error.to_string())?;
        }
        if let Some(native) = native {
            native.discard_attempt()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod loading_gate_failure_tests {
    use super::*;
    struct FailedCleanup {
        calls: usize,
        effects_calls: usize,
        effects_seen_at_discard: Vec<usize>,
    }
    impl crate::game_logic::NativeMapAdmission for FailedCleanup {
        fn discard_attempt(&mut self) -> Result<(), String> {
            self.calls += 1;
            self.effects_seen_at_discard.push(self.effects_calls);
            Err("receiving retirement rejected".into())
        }
        fn on_level_start(&mut self, _: &GameLogic) -> Result<(), String> {
            panic!("failed admission cannot start level")
        }
        fn prepare(
            &mut self,
            _: &GameLogic,
            _: Option<&crate::game_logic::script_loader::MapMetadata>,
            _: Option<&crate::game_logic::script_loader::BlendTileData>,
        ) -> Result<(), String> {
            panic!("cleanup rejection precedes preparation")
        }
        fn admit_restored_object_drawables(
            &mut self,
            _: &mut GameLogic,
            _: Option<&crate::save_load::snapshot::GameClientArchive>,
        ) -> Result<(), String> {
            panic!("cleanup rejection cannot reconstruct saved Drawables")
        }
        fn admit_restored_heights(&mut self, _: &GameLogic) -> Result<(), String> {
            panic!("not a restore")
        }
        fn effects(&mut self) -> crate::game_logic::ScriptPresentationEffects<'_> {
            self.effects_calls += 1;
            Default::default()
        }
    }

    #[test]
    fn cancelled_replacement_clears_loaded_map_before_reset_and_after_activation() {
        for cancel_at in [0.26, 1.0] {
            let mut world = GameLogic::new();
            assert!(world.load_map("TestMap"));
            assert!(world.scenario.map_load.map_loaded);

            let result = world.load_map_with_progress_and_native_checked(
                "TestMap",
                |_, _, progress, _| {
                    if progress == cancel_at {
                        return Err("cancelled".into());
                    }
                    Ok(())
                },
                None,
            );
            assert_eq!(result, Err("cancelled".into()));
            assert!(
                !world.scenario.map_load.map_loaded,
                "cancelled at {cancel_at}"
            );
            assert!(world.objects.registered_is_empty());
            assert!(!world.is_loading_map());
        }
    }

    #[test]
    fn failed_native_cleanup_restores_driving_gate_and_preserves_save_outer_gate() {
        for saved in [false, true] {
            let mut world = GameLogic::new();
            if saved {
                world.begin_saved_snapshot_admission().unwrap();
            }
            let mut native = FailedCleanup {
                calls: 0,
                effects_calls: 0,
                effects_seen_at_discard: Vec::new(),
            };
            let result = world.load_map_with_progress_and_native_checked(
                "unused-after-retirement-rejection",
                |_, _, _, _| Ok(()),
                Some(&mut native),
            );
            assert!(
                result
                    .unwrap_err()
                    .contains("receiving retirement rejected")
            );
            assert_eq!(native.calls, 2);
            assert_eq!(
                native.effects_calls, 0,
                "empty attempt need not borrow native owners"
            );
            assert!(!world.is_loading_map());
            assert_eq!(world.is_loading_saved_snapshot(), saved);
            if saved {
                world.finish_saved_snapshot_admission().unwrap();
            }
        }
    }

    #[test]
    fn outgoing_attempt_retires_before_native_discard_and_keeps_peer() {
        use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
        let mut owner = GameLogic::new();
        let mut peer = GameLogic::new();
        for world in [&mut owner, &mut peer] {
            world.add_object(Object::new(
                ThingTemplate::new("AttemptOwner"),
                ObjectId(7),
                Team::USA,
            ));
        }
        owner.timing.frame = 91;
        let next_id = owner.next_object_id_for_snapshot();
        let mut native = FailedCleanup {
            calls: 0,
            effects_calls: 0,
            effects_seen_at_discard: Vec::new(),
        };
        let error = owner
            .load_map_with_progress_and_native_checked(
                "unused-after-discard-rejection",
                |_, _, _, _| Ok(()),
                Some(&mut native),
            )
            .unwrap_err();
        assert!(error.contains("receiving retirement rejected"));
        assert_eq!(
            native.effects_calls, 1,
            "logical retirement borrows its receiving effect owner before discard"
        );
        assert_eq!(native.calls, 2);
        assert_eq!(
            native.effects_seen_at_discard,
            vec![1, 1],
            "both discard observations follow logical retirement"
        );
        assert!(owner.objects.registered_is_empty());
        assert!(!owner.has_pending_object_removals());
        assert_eq!(owner.timing.frame, 91);
        assert_eq!(
            owner.next_object_id_for_snapshot(),
            next_id,
            "rejected discard does not reset allocation"
        );
        assert!(!peer.objects[&ObjectId(7)].status.destroyed);
        assert!(!owner.is_loading_map());
    }

    #[test]
    fn map_replacement_preflight_never_destroys_when_interpreter_is_loaned() {
        use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
        let mut owner = GameLogic::new();
        owner.add_object(Object::new(
            ThingTemplate::new("AttemptOwner"),
            ObjectId(7),
            Team::USA,
        ));
        owner.scenario.map_load.map_loaded = true;
        let engine = owner.scenario.scripting.session_scripts.take();
        let mut native = FailedCleanup {
            calls: 0,
            effects_calls: 0,
            effects_seen_at_discard: Vec::new(),
        };
        let error = owner
            .load_map_with_progress_and_native_checked(
                "unused-loaned-script",
                |_, _, _, _| Ok(()),
                Some(&mut native),
            )
            .unwrap_err();
        assert!(error.contains("ScriptEngine"));
        assert!(owner.scenario.map_load.map_loaded);
        assert!(!owner.objects[&ObjectId(7)].status.destroyed);
        assert_eq!((native.effects_calls, native.calls), (0, 0));
        assert!(!owner.has_pending_object_removals());
        assert!(!owner.is_loading_map());
        owner.scenario.scripting.session_scripts = engine;
    }
}
