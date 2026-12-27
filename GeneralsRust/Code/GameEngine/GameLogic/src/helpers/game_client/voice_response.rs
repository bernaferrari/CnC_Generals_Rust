impl ClientSelectionPort {
    /// Pick the voice event name for the existing Rust branches of C++
    /// `pickAndPlayUnitVoiceResponse` (`CommandXlat.cpp:271-731`) using only
    /// objects admitted to this world. `selection` preserves the caller's
    /// iteration order. Missing objects are skipped, and an empty exact roster
    /// is authoritative rather than a reason to consult the active world.
    ///
    /// The return value is the event-name string plus the object ID that owns
    /// it. Templates, objects, players, upgrades, and audio events remain
    /// inside the logic world/client owner boundary.
    pub fn voice_response_event(
        &self,
        selection: &[ObjectID],
        command: ClientVoiceCommand,
        target_id: Option<ObjectID>,
        waypoint_mode: bool,
        force_move_mode: bool,
        air: bool,
    ) -> Option<(String, ObjectID)> {
        let registry = self.stores.object_registry();
        let mut chosen: Option<(String, ObjectID)> = None;

        for object_id in selection {
            let Some((voice_name, break_after)) = registry.with_object(*object_id, |object| {
                if object.is_kind_of(KindOf::IgnoredInGui) {
                    return None;
                }

                let voice_name = match command {
                    ClientVoiceCommand::Supply => Some("VoiceSupply"),
                    ClientVoiceCommand::Select => Some("VoiceSelect"),
                    ClientVoiceCommand::Unload => Some("VoiceUnload"),
                    ClientVoiceCommand::Repair => Some("VoiceRepair"),
                    ClientVoiceCommand::CombatDrop => Some("VoiceCombatDrop"),
                    ClientVoiceCommand::Enter => Some(if let Some(target_id) = target_id {
                        registry.with_object(target_id, |target| {
                            if target.is_kind_of(KindOf::HealPad) {
                                "VoiceGetHealed"
                            } else if target.is_kind_of(KindOf::Structure) {
                                if object.relationship_to(target) == Relationship::Enemies {
                                    "VoiceEnterHostile"
                                } else {
                                    "VoiceGarrison"
                                }
                            } else if object.relationship_to(target) != Relationship::Allies {
                                "VoiceEnterHostile"
                            } else {
                                "VoiceEnter"
                            }
                        }).unwrap_or("VoiceEnter")
                    } else {
                        "VoiceEnter"
                    }),
                    ClientVoiceCommand::Move | ClientVoiceCommand::Salvage => {
                        if waypoint_mode && object.is_moving() {
                            return None;
                        }
                        if force_move_mode {
                            if let Some(target_id) = target_id {
                                let can_crush = registry
                                    .with_object(target_id, |target| {
                                        object.can_crush_or_squish(
                                            target,
                                            generals_game_domain::primitives::CrushSquishTestType::TestCrushOrSquish,
                                        )
                                    })
                                    .unwrap_or(false);
                                if can_crush {
                                    Some("VoiceCrush")
                                } else if command == ClientVoiceCommand::Salvage {
                                    Some("VoiceSalvage")
                                } else {
                                    Some("VoiceMove")
                                }
                            } else if command == ClientVoiceCommand::Salvage {
                                Some("VoiceSalvage")
                            } else {
                                Some("VoiceMove")
                            }
                        } else if object.is_kind_of(KindOf::Infantry)
                            && object.is_kind_of(KindOf::Dozer)
                            && object.is_kind_of(KindOf::Harvester)
                            && self.object_or_controller_has_worker_shoes(object)
                        {
                            Some("VoiceMoveUpgraded")
                        } else if command == ClientVoiceCommand::Salvage {
                            Some("VoiceSalvage")
                        } else {
                            Some("VoiceMove")
                        }
                    }
                    ClientVoiceCommand::Build => Some("VoiceBuildResponse"),
                    ClientVoiceCommand::ForceAttackGround => {
                        let bombard = object
                            .get_template()
                            .get_per_unit_sound("VoiceBombard")
                            .filter(|event| !event.get_event_name().is_empty());
                        if bombard.is_some() {
                            Some("VoiceBombard")
                        } else if air {
                            Some("VoiceAttackAir")
                        } else {
                            Some("VoiceAttack")
                        }
                    }
                    ClientVoiceCommand::Attack => Some(if air { "VoiceAttackAir" } else { "VoiceAttack" }),
                    ClientVoiceCommand::Guard => Some("VoiceGuard"),
                    ClientVoiceCommand::HackInternet => Some("VoiceHackInternet"),
                    ClientVoiceCommand::SwitchWeapons(0) => Some("VoicePrimaryWeaponMode"),
                    ClientVoiceCommand::SwitchWeapons(1) => Some("VoiceSecondaryWeaponMode"),
                    ClientVoiceCommand::SwitchWeapons(2) => Some("VoiceTertiaryWeaponMode"),
                    ClientVoiceCommand::SpecialPower => Some("VoiceSpecialPower"),
                    ClientVoiceCommand::SwitchWeapons(_) | ClientVoiceCommand::Unsupported => None,
                }?;

                let template = object.get_template();
                let event_name = template
                    .get_per_unit_sound(voice_name)
                    .filter(|event| !event.get_event_name().is_empty())
                    .or_else(|| match voice_name {
                        "VoiceSelect" => Some(template.get_voice_select()),
                        "VoiceMove" => Some(template.get_voice_move()),
                        "VoiceAttack" => Some(template.get_voice_attack()),
                        "VoiceAttackAir" => Some(template.get_voice_attack_air()),
                        "VoiceGuard" => Some(template.get_voice_guard()),
                        "VoiceEnter" | "VoiceEnterHostile" => Some(template.get_voice_enter()),
                        "VoiceGarrison" => Some(template.get_voice_garrison()),
                        _ => None,
                    })
                    .filter(|event| !event.get_event_name().is_empty())
                    .map(|event| event.get_event_name().to_string())
                    .unwrap_or_else(|| voice_name.to_string());

                let break_after = !matches!(
                    command,
                    ClientVoiceCommand::Move | ClientVoiceCommand::Attack
                );
                Some((event_name, break_after))
            }).flatten() else {
                continue;
            };

            chosen = Some((voice_name, *object_id));
            if break_after {
                break;
            }
        }

        chosen.filter(|(event_name, _)| !event_name.is_empty())
    }

    fn object_or_controller_has_worker_shoes(&self, object: &crate::object::Object) -> bool {
        let Some(upgrade) = crate::upgrade::center::with_upgrade_center(|center| {
            center.find_upgrade("Upgrade_GLAWorkerShoes")
        }) else {
            return false;
        };
        if object.has_upgrade(upgrade.as_ref()) {
            return true;
        }
        object.get_controlling_player().is_some_and(|player_arc| {
            player_arc
                .read()
                .ok()
                .is_some_and(|player| player.has_upgrade_complete(upgrade.as_ref()))
        })
    }
}
