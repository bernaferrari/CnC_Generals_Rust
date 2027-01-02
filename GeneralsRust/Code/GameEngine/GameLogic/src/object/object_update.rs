//! Split-out inherent `update loop, model conditions, capture, events` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.


use super::*;

impl Object {

    //=========================================================================
    // HELPER METHODS FOR CRITICAL SYSTEMS
    //=========================================================================

    /// Check if object is moving
    pub(crate) fn is_moving(&self) -> bool {
        if let Some(ai) = &self.installed.ai
            && let Ok(ai_guard) = ai.lock() {
                return ai_guard.is_moving();
            }
        false
    }

    /// Check if object is idle
    pub(crate) fn is_idle(&self) -> bool {
        if let Some(ai) = &self.installed.ai
            && let Ok(ai_guard) = ai.lock() {
                return ai_guard.is_idle();
            }
        !self.is_moving()
    }

    pub(super) fn on_capture_with_radar_services(
        &mut self,
        old_owner: Option<Arc<RwLock<Player>>>,
        new_owner: Option<Arc<RwLock<Player>>>,
        mut radar: Option<&mut dyn crate::player::RadarEdgeServices>,
    ) {
        // Everybody idles when captured so they don't keep doing something
        // the new player might not want them to be doing
        let owners_differ = match (&old_owner, &new_owner) {
            (Some(old), Some(new)) => !Arc::ptr_eq(old, new),
            (None, None) => false,
            _ => true,
        };

        if owners_differ
            && let Some(ai) = &self.installed.ai {
                log::debug!("Object {} AI going idle due to capture", self.id);
                ai.ai_idle(CommandSourceType::FromAi);
            }

        self.on_capture_award_score(&new_owner);

        // Rip through the behavior modules and call the onCapture for any modules that care
        log::debug!("Object {} notifying behavior modules of capture", self.id);
        for entry in &self.installed.entries {
            entry.with_module(|_module| {
            });
        }

        let mut contain_notified = false;
        if let Some(contain) = &self.installed.contain
            && let Ok(mut contain_guard) = contain.lock() {
                if let Err(err) =
                    contain_guard.on_capture(self, old_owner.as_ref(), new_owner.as_ref())
                {
                    log::warn!("Object {} contain on_capture failed: {}", self.id, err);
                }
                contain_notified = true;
            }

        for behavior in &self.installed.behaviors {
            let mut behavior = behavior.clone();
            if let Ok(mut behavior_guard) = behavior.access() {
                behavior_guard.on_capture(old_owner.as_ref(), new_owner.as_ref());
                if !contain_notified
                    && let Some(contain) = behavior_guard.get_contain() {
                        if let Err(err) =
                            contain.on_capture(self, old_owner.as_ref(), new_owner.as_ref())
                        {
                            log::warn!(
                                "Object {} behavior-backed contain on_capture failed: {}",
                                self.id,
                                err
                            );
                        }
                        contain_notified = true;
                    }
            }
        }

        if owners_differ {
            let upgrade_modules = self.installed.entries.clone();
            for entry in &upgrade_modules {
                if let Some(radar) = radar.as_mut() {
                    let prepared = entry.with_module(|module| {
                        radar_upgrade_mut(module).map(|upgrade| {
                            upgrade.enabled_applied_radar_proof(self.is_disabled())
                        })
                    });
                    if let Some(proof) = prepared {
                        if let Some(proof) = proof {
                            if let Some(old) = &old_owner {
                                crate::write_or_recover(old)
                                    .remove_radar_owned(proof, &mut **radar);
                                entry.with_module(|module| {
                                    if let Some(upgrade) = radar_upgrade_mut(module) {
                                        upgrade.set_applied_owned(false);
                                    }
                                });
                            }
                            if let Some(new) = &new_owner {
                                crate::write_or_recover(new)
                                    .add_radar_owned(proof, &mut **radar);
                                entry.with_module(|module| {
                                    if let Some(upgrade) = radar_upgrade_mut(module) {
                                        upgrade.set_applied_owned(true);
                                    }
                                });
                            }
                        }
                        continue;
                    }
                }
                entry.with_module(|module| {
                    if let Some(upgrade) = radar_upgrade_mut(module) {
                        upgrade.on_capture(self, old_owner.as_ref(), new_owner.as_ref());
                    } else if let Some(upgrade) = power_plant_upgrade_mut(module) {
                        crate::modules::UpgradeModuleInterface::on_capture(
                            upgrade,
                            self,
                            old_owner.as_ref(),
                            new_owner.as_ref(),
                        );
                    } else if let Some(upgrade) = cost_modifier_upgrade_mut(module) {
                        crate::modules::UpgradeModuleInterface::on_capture(
                            upgrade,
                            self,
                            old_owner.as_ref(),
                            new_owner.as_ref(),
                        );
                    }
                });
            }
        }

        // We have to undo our look for the old team and redo it for the new.
        // onCapture is used now, so it better be called after ownership changes and not before.
        log::debug!(
            "Object {} handling partition cell maintenance after capture",
            self.id
        );
        self.handle_partition_cell_maintenance();

        // Design needs the player to be able to sell buildings he steals from the AI's build list,
        // and this is the easiest fix. The only snafu would be a key building build listed by the AI
        // that the player can capture and the AI tries to capture back but needs to not sell.
        // In that case, a Cinematic Unsellable version of the building needs to be made.
        // This fix has been okayed as the most non-lethal in November.
        self.clear_script_status(ObjectScriptStatusBit::Unsellable);

        // Mark the command bar to redraw
        log::debug!("Object {} marking UI dirty after capture", self.id);
        crate::control_bar::mark_ui_dirty_for(self);

        self.on_capture_sell_ai_faction_building(owners_differ, &new_owner);

        log::debug!("Object {} on_capture processing complete", self.id);
    }
}
