use generals_sim::weapon::{WeaponChoicePolicy, WeaponSlotType};
use super::*;
use crate::assets::{LiveDrawPlayback, LiveDrawPlaybackIdentity, LiveDrawPlaybackKey};
pub(crate) struct CompiledParticleDraw {
    module_index: usize,
    relevant_conditions: u128,
    default_state: Option<usize>,
    module_tag: Option<Box<str>>,
    candidates: Box<[(u128, usize)]>,
    has_transition: bool,
}

/// Soldiers with the same Draw definition frequently query the same few
/// states. Cache only the immutable INI decision for this pass. A hit still
/// asks the individual drawable who owns its emitters.
#[derive(Default)]
pub(crate) struct ParticleSelections<'a> {
    entries: [Option<(&'a CompiledParticleDraw, u128, Option<usize>)>; 32],
}

impl<'a> ParticleSelections<'a> {
    fn select(&mut self, draw: &'a CompiledParticleDraw, bits: u128) -> Option<usize> {
        let query = bits & draw.relevant_conditions;
        if query == 0 {
            return draw.default_state;
        }
        // Mix high and low flags. Hash collisions only evict a previous
        // answer. Both the borrowed definition and all flags must match.
        let flags = query as u64 ^ (query >> 64) as u64;
        let hash = flags.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 59;
        let slot = &mut self.entries[(hash as usize ^ draw.module_index) & 31];
        if let Some((previous, key, state)) = *slot
            && std::ptr::eq(previous, draw) && key == query
        {
            return state;
        }
        let state = draw.select(query);
        *slot = Some((draw, query, state));
        state
    }
}

/// Higher is better. Never replace an equal score, preserving authored ties.
#[inline]
fn condition_score(query: u128, mask: u128) -> (u32, std::cmp::Reverse<u32>) {
    ((query & mask).count_ones(), std::cmp::Reverse((!query & mask).count_ones()))
}

impl CompiledParticleDraw {
    fn select(&self, query: u128) -> Option<usize> {
        // Compilation has already validated every token, so an exact
        // match can finish immediately, even in a module with aliases.
        let mut best = None;
        for &(mask, index) in &self.candidates {
            if mask == query {
                return Some(index);
            }
            let score = condition_score(query, mask);
            if best.is_none_or(|(previous, _)| score > previous) {
                best = Some((score, index));
            }
        }
        best.map(|(_, index)| index)
    }
}

/// Represents a drawable object definition from INI files
/// Matches C++ ObjectDefinition structure
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectDefinition {
    /// Object name (e.g., "USA_Ranger", "ChinaInfantry")
    pub name: String,

    /// Optional parent object for ChildObject/ObjectReskin inheritance.
    pub parent_name: Option<String>,

    /// Full ordered grammar lineage for strict receiving module admission.
    /// None is an uncaptured programmatic row, never proof of validation.
    /// Stored behind `Arc` so ChildObject/ObjectReskin/DefaultThingTemplate
    /// inheritance shares parent raw property tables without deep-cloning.
    pub(crate) source_declarations: Option<Vec<std::sync::Arc<CapturedObjectSource>>>,

    /// Object type (e.g., "Infantry", "Vehicle", "Building", "Aircraft")
    pub object_type: String,

    /// Display name for the UI
    pub display_name: String,

    /// Model filename (e.g., "USA_INFANTRY_RANGER.w3d")
    pub model_name: Option<String>,

    /// Texture names referenced by this object
    /// Maps material slot to texture filename
    pub textures: HashMap<String, String>,

    /// Draw module (rendering behavior)
    pub draw_module: Option<String>,

    /// Source-authored Draw modules in declaration order.  This preserves the
    /// ConditionState table which C++ W3DModelDraw selects at runtime.
    pub draw_modules: Vec<DrawModuleDefinition>,

    /// Full ordered native Draw/ClientUpdate module-data declarations.
    pub client_modules: Vec<ClientModuleDeclaration>,
    /// Ordered edits retained so ChildObject/default inheritance can replay
    /// removals and wrapper policies against its actual receiving parent.
    pub client_module_operations: Vec<ClientModuleOperation>,
    pub client_module_parse_context: ClientModuleParseContext,

    /// Source-authored behavior modules in declaration order.  Unlike the
    /// legacy raw attribute map, repeated fields stay associated with their
    /// owning module.
    pub behavior_modules: Vec<BehaviorModuleDefinition>,
    /// Ordered module/scalar declarations used to replay C++
    /// clearCopiedFromDefaultEntries when this definition is inherited.
    pub behavior_module_operations: Vec<BehaviorModuleOperation>,
    /// DefaultThingTemplate-origin behavior rows still present in this effective
    /// definition. The key is the module tag, which INI requires to be unique.
    pub copied_default_behavior_modules: Vec<CopiedDefaultBehaviorModule>,

    /// Armor type
    pub armor_type: Option<String>,

    /// Health points.  Object INI `MaxHealth` is a C++ `Real`, so retain
    /// authored fractional values such as the retail ChinaPowerPlant's
    /// `1500.0` rather than silently discarding them as non-integer text.
    pub hit_points: Option<f32>,

    /// Scale factor for the model
    pub scale: f32,

    /// Whether this Object/ChildObject explicitly authored `Scale`.
    ///
    /// `Scale = 1.0` is meaningful: it can reset an inherited non-default
    /// scale, so numeric defaulting alone cannot preserve C++ inheritance.
    pub scale_was_specified: bool,

    /// Owner player (faction)
    pub owner: Option<String>,

    /// Primary weapon template name from Object INI (`Weapon = PRIMARY Name`).
    pub primary_weapon: Option<String>,

    /// Secondary weapon template name from Object INI (`Weapon = SECONDARY Name`).
    /// Fail-closed residual: not full WeaponSet upgrade matrices.
    pub secondary_weapon: Option<String>,

    /// Tertiary weapon template name from Object INI (`Weapon = TERTIARY Name`).
    ///
    /// This is deliberately a distinct slot rather than an alias of SECONDARY:
    /// retail objects such as the Comanche keep their anti-tank weapon in
    /// SECONDARY while their player-triggered rocket pods live in TERTIARY.
    /// WeaponSet condition selection remains the responsibility of the gameplay
    /// layer; this parser only preserves the source declaration.
    pub tertiary_weapon: Option<String>,

    /// Source-authored outer `WeaponSet` blocks in declaration order.
    ///
    /// `Weapon = ...` belongs to this nested block, not to the Object-level
    /// compatibility slots above.  Keeping the rows separate prevents a
    /// conditional row (for example `MINE_CLEARING_DETAIL`) from overwriting
    /// the normal primary while the parser walks the source file.
    pub weapon_sets: Vec<WeaponSetDefinition>,

    /// Source-authored outer `ArmorSet` blocks in declaration order.
    pub armor_sets: Vec<ArmorSetDefinition>,
    /// C++ ActiveBody `SubdualDamageCap`. None = unauthored (immune default 0).
    pub subdual_damage_cap: Option<f32>,
    /// C++ ActiveBody `SubdualDamageHealRate` in logic frames.
    pub subdual_heal_rate_frames: Option<u32>,
    /// C++ ActiveBody `SubdualDamageHealAmount`.
    pub subdual_heal_amount: Option<f32>,

    /// Source-authored outer `Locomotor = SET_* ...` rows, in declaration
    /// order.  `attributes` intentionally remains a lossy compatibility map,
    /// but repeating Locomotor is meaningful: RiderChangeContain chooses one
    /// named set at runtime and must not inherit whatever row happened to be
    /// parsed last.
    pub locomotor_sets: Vec<LocomotorSetDefinition>,

    /// Source-authored `Prerequisites` rows in declaration order.
    /// Each Object/Science line is one leftover ProductionPrerequisite (AND).
    pub prerequisite_lines: Vec<(String, String)>,

    /// Other attributes from INI
    pub attributes: HashMap<String, String>,
}

/// One outer Object INI `Locomotor` declaration.  C++ can bind several
/// surface locomotors to the same set; Main currently consumes at most the
/// first representable primary, but preserving every token allows callers to
/// reject a set they cannot execute rather than fabricate one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocomotorSetDefinition {
    pub set_name: String,
    pub locomotor_names: Vec<String>,
}

/// One C++ Object INI `WeaponSet` declaration.
///
/// The active host slice intentionally evaluates only the exact
/// `MINE_CLEARING_DETAIL` single-condition row.  The full source row is still
/// retained in declaration order so ChildObject/ObjectReskin replacement does
/// not collapse a conditional declaration into a generic Object attribute.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WeaponSetDefinition {
    /// `Conditions = ...` tokens as authored. `None` is represented by the
    /// literal token rather than discarded, preserving source diagnostics.
    pub conditions: Vec<String>,
    pub primary_weapon: Option<String>,
    pub secondary_weapon: Option<String>,
    pub tertiary_weapon: Option<String>,
    /// Non-slot rows such as `AutoChooseSources`, retained per nested block.
    pub attributes: HashMap<String, String>,
    pub(crate) choice: WeaponChoicePolicy,
}

impl WeaponSetDefinition {
    pub(super) fn record_attribute(&mut self, key: &str, value: &str) {
        let value = value.trim();
        self.attributes.insert(key.to_owned(), value.to_owned());
        let auto_choose = key.eq_ignore_ascii_case("AutoChooseSources");
        if !auto_choose && !key.eq_ignore_ascii_case("PreferredAgainst") {
            return;
        }
        let Some((slot_name, flags)) = value.split_once(char::is_whitespace) else {
            return;
        };
        let slot_name = slot_name.to_ascii_uppercase();
        let slot = match slot_name.as_str() {
            "PRIMARY" => WeaponSlotType::Primary,
            "SECONDARY" => WeaponSlotType::Secondary,
            "TERTIARY" => WeaponSlotType::Tertiary,
            _ => return,
        };
        let field = if auto_choose { "AutoChooseSources" } else { "PreferredAgainst" };
        self.attributes.insert(format!("{field} {slot_name}"), value.to_owned());

        self.choice.apply_ini_flags(slot, flags, auto_choose);
    }

    fn active_conditions(&self) -> impl Iterator<Item = &str> {
        self.conditions
            .iter()
            .map(String::as_str)
            .filter_map(|condition| {
                let condition = condition.trim().trim_matches(',');
                (!condition.is_empty() && !condition.eq_ignore_ascii_case("none"))
                    .then_some(condition)
            })
    }

    /// C++'s normal no-flag WeaponSet row.
    pub fn is_unconditional(&self) -> bool {
        self.active_conditions().next().is_none()
    }

    /// The bounded retail mine-clear path may only activate this one concrete
    /// condition.  Combined/unknown conditional rows remain unavailable until
    /// their full C++ WeaponSet flag matcher is ported.
    pub fn is_exact_mine_clearing_detail(&self) -> bool {
        let mut conditions = self.active_conditions();
        conditions
            .next()
            .is_some_and(|condition| condition.eq_ignore_ascii_case("MINE_CLEARING_DETAIL"))
            && conditions.next().is_none()
    }

    /// C++ `AutoChooseSources = PRIMARY NONE` on this WeaponSet row.
    ///
    /// Object construction must not invent a kind-based primary after a
    /// WeaponStore miss when the authored set disables autonomous PRIMARY.
    pub fn auto_choose_primary_none(&self) -> bool {
        self.attributes.iter().any(|(key, value)| {
            if !key.eq_ignore_ascii_case("AutoChooseSources") {
                return false;
            }
            let mut tokens = value.split_whitespace();
            tokens
                .next()
                .is_some_and(|slot| slot.eq_ignore_ascii_case("PRIMARY"))
                && tokens.any(|source| source.eq_ignore_ascii_case("NONE"))
        })
    }

    pub fn weapon_name(&self, slot: u8) -> Option<&str> {
        match slot {
            0 => self.primary_weapon.as_deref(),
            1 => self.secondary_weapon.as_deref(),
            2 => self.tertiary_weapon.as_deref(),
            _ => None,
        }
    }

    pub(super) fn record_weapon(&mut self, value: &str) {
        let mut fields = value.split_whitespace();
        let Some(slot) = fields.next() else {
            return;
        };
        let Some(name) = fields.next() else {
            return;
        };
        let name = (!name.eq_ignore_ascii_case("none")).then_some(name.to_string());
        if slot.eq_ignore_ascii_case("primary") {
            self.primary_weapon = name;
        } else if slot.eq_ignore_ascii_case("secondary") {
            self.secondary_weapon = name;
        } else if slot.eq_ignore_ascii_case("tertiary") {
            self.tertiary_weapon = name;
        }
    }
}

/// One C++ Object INI `ArmorSet` declaration.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArmorSetDefinition {
    pub conditions: Vec<String>,
    pub armor: Option<String>,
    pub damage_fx: Option<String>,
}

impl ArmorSetDefinition {
    pub(super) fn record_conditions(&mut self, value: &str) {
        self.conditions = IniParser::condition_tokens(value);
    }

    pub(super) fn record_armor(&mut self, value: &str) {
        let name = value.split_whitespace().next().unwrap_or("").trim();
        self.armor =
            (!name.is_empty() && !name.eq_ignore_ascii_case("none")).then(|| name.to_string());
    }

    pub(super) fn record_damage_fx(&mut self, value: &str) {
        let name = value.split_whitespace().next().unwrap_or("").trim();
        self.damage_fx =
            (!name.is_empty() && !name.eq_ignore_ascii_case("none")).then(|| name.to_string());
    }
}

impl ObjectDefinition {
    /// Create a new object definition
    pub fn new(name: String) -> Self {
        Self {
            name,
            parent_name: None,
            source_declarations: None,
            object_type: String::new(),
            display_name: String::new(),
            model_name: None,
            textures: HashMap::new(),
            draw_module: None,
            draw_modules: Vec::new(),
            client_modules: Vec::new(),
            client_module_operations: Vec::new(),
            client_module_parse_context: ClientModuleParseContext::default(),
            behavior_modules: Vec::new(),
            behavior_module_operations: Vec::new(),
            copied_default_behavior_modules: Vec::new(),
            armor_type: None,
            hit_points: None,
            scale: 1.0,
            scale_was_specified: false,
            owner: None,
            primary_weapon: None,
            secondary_weapon: None,
            tertiary_weapon: None,
            weapon_sets: Vec::new(),
            armor_sets: Vec::new(),
            subdual_damage_cap: None,
            subdual_heal_rate_frames: None,
            subdual_heal_amount: None,
            locomotor_sets: Vec::new(),
            prerequisite_lines: Vec::new(),

            attributes: HashMap::new(),
        }
    }

    /// Borrow the first matching field without normalizing the stored value.
    pub fn attribute(&self, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find_map(|(name, value)| name.eq_ignore_ascii_case(key).then_some(value.as_str()))
    }

    /// Get the primary texture for this object
    pub fn get_primary_texture(&self) -> Option<&str> {
        self.textures
            .get("0")
            .map(|s| s.as_str())
            .or_else(|| self.textures.values().next().map(|s| s.as_str()))
    }

    /// Resolve the ordinary no-flag WeaponSet slot without letting a nested
    /// conditional declaration leak into the Object-level compatibility view.
    /// If an authored base WeaponSet explicitly says `PRIMARY None`, that
    /// remains an empty primary rather than falling back to a lossy raw row.
    pub fn base_weapon_name(&self, slot: u8) -> Option<&str> {
        if let Some(set) = self.weapon_sets.iter().find(|set| set.is_unconditional()) {
            return set.weapon_name(slot);
        }
        match slot {
            0 => self.primary_weapon.as_deref(),
            1 => self.secondary_weapon.as_deref(),
            2 => self.tertiary_weapon.as_deref(),
            _ => None,
        }
    }

    /// Exact bounded source lookup for the retail mine-clearing detail set.
    /// Do not treat a multi-condition WeaponSet as this path: the host only
    /// arms `MINE_CLEARING_DETAIL`, not an approximation of all C++ flags.
    pub fn mine_clearing_primary_weapon_name(&self) -> Option<&str> {
        self.weapon_sets
            .iter()
            .find(|set| set.is_exact_mine_clearing_detail())
            .and_then(|set| set.primary_weapon.as_deref())
    }

    /// Match the first source-authored model-bearing Draw module using the
    /// C++ `SparseMatchFinder` ordering used by `W3DModelDraw`.
    ///
    /// The matcher maximizes common condition bits, then minimizes condition
    /// bits requested by the state but absent from the object.  It deliberately
    /// keeps source/module order as the final tie-breaker.  Alias sets are
    /// inspected in reverse order just like C++.
    pub fn select_primary_model_for_conditions(
        &self,
        condition_bits: u128,
    ) -> AuthoredConditionModelSelection {
        let Some(module) = self
            .draw_modules
            .iter()
            .find(|module| module.has_selectable_condition_states())
        else {
            return AuthoredConditionModelSelection::NoAuthoredState;
        };

        module.select_model_for_conditions(condition_bits)
    }

    /// Resolve every source-authored, model-bearing `Draw` module for the
    /// frozen C++ ModelCondition bit bank.
    ///
    /// `None` means this Object has no retained selectable Draw state, so a
    /// caller may use its separately authored template model.  `Some(vec![])`
    /// is intentionally different: source Draw state exists but every module
    /// was `Model = None` or could not be safely matched, so there is no valid
    /// model to substitute.  Each exact model is emitted in source module
    /// order; duplicate basenames are preserved because they represent
    /// separate C++ Draw modules.
    pub fn select_draw_models_for_conditions(
        &self,
        condition_bits: u128,
    ) -> Option<Vec<AuthoredDrawModel>> {
        Self::select_draw_models_from_modules(&self.draw_modules, condition_bits)
    }

    /// Select from immutable module data admitted by the receiving template.
    pub(crate) fn select_draw_models_from_modules(
        modules: &[DrawModuleDefinition],
        condition_bits: u128,
    ) -> Option<Vec<AuthoredDrawModel>> {
        // At most one selected state per Draw module.
        let mut selected = Vec::with_capacity(modules.len());
        let found = Self::visit_selected_named_draw_states(
            modules,
            condition_bits,
            |module_index, condition_state_index, module, state| {
                selected.push(module.authored_draw_model(module_index, condition_state_index, state));
            },
        )?;
        Some(if found { selected } else { Vec::new() })
    }

    /// First model key of `select_draw_models_from_modules` without cloning
    /// the selected draw states. `None` = no selectable module; `Some("")` =
    /// an authored empty (or fail-closed) selection.
    pub(crate) fn first_selected_model_key_from_modules(
        modules: &[DrawModuleDefinition],
        condition_bits: u128,
    ) -> Option<String> {
        let mut first: Option<&str> = None;
        let found = Self::visit_selected_named_draw_states(
            modules,
            condition_bits,
            |_, _, _, state| {
                if first.is_none() {
                    if let AuthoredConditionModel::Named(name) = &state.model {
                        first = Some(name.as_str());
                    }
                }
            },
        )?;
        Some(if found { first.unwrap_or_default().to_owned() } else { String::new() })
    }

    /// Visit named states in source order. The caller discards any partial
    /// output when the returned status rejects the full selection.
    fn visit_selected_named_draw_states<'m>(
        modules: &'m [DrawModuleDefinition],
        condition_bits: u128,
        mut visit: impl FnMut(u32, u32, &'m DrawModuleDefinition, &'m DrawConditionStateDefinition),
    ) -> Option<bool> {
        let mut found_selectable_module = false;
        for (module_index, module) in modules.iter().enumerate() {
            if !module.has_selectable_condition_states() {
                continue;
            }
            found_selectable_module = true;
            let module_index = match u32::try_from(module_index) {
                Ok(index) => index,
                // An Object with more than u32::MAX Draw modules cannot be
                // represented in a snapshot without truncation. It is not
                // valid retail data; fail closed instead of wrapping/aliasing.
                Err(_) => return Some(false),
            };
            let (condition_state_index, state) =
                match module.selected_condition_state_for_conditions(condition_bits) {
                    Ok(Some(selected)) => selected,
                    // A source module exists but Main cannot faithfully select it.
                    // Do not partially render its siblings as a substitute state.
                    Ok(None) | Err(()) => return Some(false),
                };
            let condition_state_index = match u32::try_from(condition_state_index) {
                Ok(index) => index,
                // State identity crosses the presentation/save boundary; do
                // not wrap a malformed count into a different state.
                Err(_) => return Some(false),
            };
            let AuthoredConditionModel::Named(_) = &state.model else {
                continue;
            };
            visit(module_index, condition_state_index, module, state);
        }

        found_selectable_module.then_some(true)
    }

    /// Constructor/condition ownership for the same selectable render modules
    /// as `select_draw_models_from_modules`, retaining Model=None owners.
    /// This is deliberately independent of ObjectDrawInterface camera queries.
    pub(crate) fn select_native_render_draws_from_modules(
        modules: &[DrawModuleDefinition],
        condition_bits: u128,
        base_model: Option<&str>,
    ) -> std::result::Result<Vec<AuthoredDrawModel>, ()> {
        let mut found_selectable = false;
        let mut selected = Vec::new();
        for (index, module) in modules.iter().enumerate() {
            if !module.has_selectable_condition_states() {
                continue;
            }
            found_selectable = true;
            let (state_index, state) = module
                .selected_condition_state_for_conditions(condition_bits)?
                .ok_or(())?;
            selected.push(module.authored_draw_model(
                u32::try_from(index).map_err(|_| ())?,
                u32::try_from(state_index).map_err(|_| ())?,
                state,
            ));
        }
        if !found_selectable {
            if let Some(model) = base_model.filter(|model| !model.trim().is_empty()) {
                // The separately admitted template model is the existing
                // render path's explicit module-zero fallback, not a camera.
                selected.push(AuthoredDrawModel {
                    module_index: 0,
                    model_key: model.to_owned(),
                    ..Default::default()
                });
            }
        }
        Ok(selected)
    }

    /// C++ `setModelState` + `findTransitionForSig`: given each module's
    /// previous selected index and whether its Once clip finished, play a
    /// `TransitionState` before the destination `ConditionState`.
    pub fn select_draw_models_for_conditions_from(
        &self,
        condition_bits: u128,
        prior_by_module: &[(u32, u32, bool)],
    ) -> Option<Vec<AuthoredDrawModel>> {
        let dest = self.select_draw_models_for_conditions(condition_bits)?;
        Some(Self::apply_transition_playback(&self.draw_modules, dest, prior_by_module))
    }

    /// Apply live TransitionState playback using state owned by the caller's
    /// RenderPipeline. The immutable world/object identity prevents equal ids
    /// in concurrent worlds or reused generations from sharing a timeline.
    pub(crate) fn apply_live_draw_transition_playback(
        &self,
        playback_by_module: &mut HashMap<LiveDrawPlaybackKey, LiveDrawPlayback>,
        identity: &LiveDrawPlaybackIdentity,
        dest_models: Vec<AuthoredDrawModel>,
    ) -> Vec<AuthoredDrawModel> {
        Self::apply_live_draw_transition_playback_from_modules(
            &self.draw_modules, playback_by_module, identity, dest_models,
        )
    }

    pub(crate) fn apply_live_draw_transition_playback_from_modules(
        modules: &[DrawModuleDefinition],
        playback_by_module: &mut HashMap<LiveDrawPlaybackKey, LiveDrawPlayback>,
        identity: &LiveDrawPlaybackIdentity,
        dest_models: Vec<AuthoredDrawModel>,
    ) -> Vec<AuthoredDrawModel> {
        let dest_indices: Vec<(u32, u32)> = dest_models
            .iter()
            .map(|model| (model.module_index, model.selected_condition_state_index))
            .collect();
        let prior: Vec<(u32, u32, bool)> = dest_models
            .iter()
            .filter_map(|model| {
                playback_by_module
                    .get(&identity.playback_key(model.module_index))
                    .map(|playback| {
                        (
                            model.module_index,
                            playback.current_index,
                            playback.animation_complete,
                        )
                    })
            })
            .collect();
        let selected = Self::apply_transition_playback(modules, dest_models, &prior);
        for model in &selected {
            let dest_index = dest_indices
                .iter()
                .find(|(module_index, _)| *module_index == model.module_index)
                .map(|(_, dest)| *dest);
            playback_by_module.insert(
                identity.playback_key(model.module_index),
                LiveDrawPlayback {
                    current_index: model.selected_condition_state_index,
                    #[cfg(test)]
                    next_index: dest_index
                        .filter(|&dest| dest != model.selected_condition_state_index),
                    // isAnimationComplete(nullptr) is true at the next Draw.
                    animation_complete: model.is_transition && model.model_key.is_empty(),
                },
            );
        }
        selected
    }

    /// The receiving Draw roster contains exactly one destination per module.
    /// A steady-state selection can keep sharing its cached model record.
    pub(crate) fn advance_live_draw_module(
        modules: &[DrawModuleDefinition],
        playback_by_module: &mut HashMap<LiveDrawPlaybackKey, LiveDrawPlayback>,
        identity: &LiveDrawPlaybackIdentity,
        dest: &AuthoredDrawModel,
    ) -> Option<AuthoredDrawModel> {
        let module_index = dest.module_index;
        let dest_index = dest.selected_condition_state_index;
        let playback = playback_by_module
            .entry(identity.playback_key(module_index))
            .or_insert(LiveDrawPlayback {
                current_index: dest_index,
                #[cfg(test)]
                next_index: None,
                animation_complete: false,
            });
        let replacement = modules.get(module_index as usize).and_then(|module| {
            module.replacement_draw_after_transition(
                dest,
                Some((module_index, playback.current_index, playback.animation_complete)),
            )
        });
        let current = replacement.as_ref().unwrap_or(dest);
        *playback = LiveDrawPlayback {
            current_index: current.selected_condition_state_index,
            #[cfg(test)]
            next_index: (dest_index != current.selected_condition_state_index)
                .then_some(dest_index),
            // isAnimationComplete(nullptr) is true at the next Draw.
            animation_complete: current.is_transition && current.model_key.is_empty(),
        };
        replacement
    }

    fn apply_transition_playback(
        modules: &[DrawModuleDefinition],
        dest_models: Vec<AuthoredDrawModel>,
        prior_by_module: &[(u32, u32, bool)],
    ) -> Vec<AuthoredDrawModel> {
        dest_models
            .into_iter()
            .map(|dest| {
                let Some(module) = modules.get(dest.module_index as usize) else {
                    return dest;
                };
                let prior = prior_by_module
                    .iter()
                    .copied()
                    .find(|(module_index, _, _)| *module_index == dest.module_index);
                module
                    .replacement_draw_after_transition(&dest, prior)
                    .unwrap_or(dest)
            })
            .collect()
    }

    /// C++ current-state `ParticleSysBone` list across Draw modules.
    pub fn particle_sys_bones_for_conditions(&self, condition_bits: u128) -> Vec<(String, String)> {
        self.particle_sys_bones_for_unowned_draws(condition_bits, |_, _| false)
    }

    pub(crate) fn particle_sys_bones_for_unowned_draws(
        &self,
        condition_bits: u128,
        mut skip_module: impl FnMut(&str, bool) -> bool,
    ) -> Vec<(String, String)> {
        let mut bones = Vec::new();
        for module in self.draw_modules.iter().filter(|module| module.has_selectable_particles()) {
            let state = module.selected_condition_state_for_conditions(condition_bits)
                .ok()
                .flatten()
                .map(|(_, state)| state);
            DrawModuleDefinition::append_unowned_particles(
                module.declaration.split_whitespace().nth(1),
                state,
                module.condition_states.iter().any(|state| state.is_transition),
                &mut skip_module,
                &mut bones,
            );
        }
        bones
    }

    /// Build the host's Draw projection when the effective INI record is frozen.
    pub(crate) fn compile_particle_draws(&self) -> Vec<CompiledParticleDraw> {
        self.draw_modules
            .iter()
            .enumerate()
            .filter_map(|(module_index, module)| {
                if !module.has_selectable_particles() {
                    return None;
                }
                // An unknown condition makes even a zero-bit query fail. Its
                // result is independent of the live ModelCondition flags.
                let default_state = module.selected_condition_state_for_conditions(0)
                    .ok()?
                    .map(|(index, _)| index);
                let mut relevant_conditions = 0;
                let mut candidates = Vec::new();
                for (index, state) in module.condition_states.iter().enumerate() {
                    if state.is_transition {
                        continue;
                    }
                    for &conditions in state.condition_set_masks().iter().rev().flatten() {
                        relevant_conditions |= conditions;
                        candidates.push((conditions, index));
                    }
                }
                Some(CompiledParticleDraw {
                    module_index,
                    relevant_conditions: relevant_conditions & !module.ignored_conditions()?,
                    default_state,
                    module_tag: module.declaration.split_whitespace().nth(1).map(Into::into),
                    candidates: candidates.into_boxed_slice(),
                    has_transition: module.condition_states.iter().any(|state| state.is_transition),
                })
            })
            .collect()
    }

    pub(crate) fn particle_sys_bones_for_compiled_draws<'a>(
        &self,
        draws: &'a [CompiledParticleDraw],
        selections: &mut ParticleSelections<'a>,
        condition_bits: u128,
        mut skip_module: impl FnMut(&str, bool) -> bool,
    ) -> std::borrow::Cow<'_, [(String, String)]> {
        use std::borrow::Cow;
        // The common single emitting module can lend its authored rows
        // directly. Preserve module order and multiplicity for composites.
        let mut bones: Cow<'_, [(String, String)]> = Cow::Borrowed(&[]);
        for draw in draws {
            let Some(index) = selections.select(draw, condition_bits) else { continue };
            let state = &self.draw_modules[draw.module_index].condition_states[index];
            let rows = &state.particle_sys_bones;
            if rows.is_empty() || draw.module_tag.as_deref()
                .is_some_and(|tag| skip_module(tag, draw.has_transition))
            {
                continue;
            }
            if bones.is_empty() {
                bones = Cow::Borrowed(rows);
            } else {
                bones.to_mut().extend_from_slice(rows);
            }
        }
        bones
    }

    /// Apply the actual Common capture lane in C++ authored order.
    pub fn apply_create_override_properties(&mut self, properties: &HashMap<String, String>) {
        self.capture_object_override(properties);
        let fields = game_engine::common::thing::thing_template::ObjectIniFields::new(properties);
        if !fields.has_captured_declarations() {
            // Preserve the public legacy flattened-map adapter. Actual Common
            // loads have ordinals and never pass metadata to the value decoder.
            let flat = fields.flattened_properties();
            if flat
                .iter()
                .any(|(key, _)| prereq_field(key).is_some())
            {
                self.prerequisite_lines.clear();
            }
            for (key, value) in flat {
                self.apply_one_create_override_property(key, value);
            }
            return;
        }
        let parent = self.client_modules.clone();
        let previous_operations = self.client_module_operations.len();
        self.capture_client_module_operations(properties, None, true);
        let all_operations = std::mem::take(&mut self.client_module_operations);
        self.client_module_operations = all_operations[previous_operations..].to_vec();
        self.resolve_client_modules(&parent, self.client_module_parse_context);
        self.client_module_operations = all_operations;
        self.capture_behavior_module_operations_in(properties, None, true);
        let mut replace_weapon_sets = true;
        let mut replace_armor_sets = true;
        self.apply_captured_create_override_fields(
            properties,
            &mut replace_weapon_sets,
            &mut replace_armor_sets,
        );
    }

    fn apply_captured_create_override_fields(
        &mut self,
        properties: &HashMap<String, String>,
        replace_weapon_sets: &mut bool,
        replace_armor_sets: &mut bool,
    ) {
        use game_engine::common::thing::thing_template::ObjectIniFields;
        let fields = ObjectIniFields::new(properties);
        for field in fields.declarations() {
            let name = field.name();
            let value = field.value();
            match name {
                "AddModule" | "InheritableModule" | "OverrideableByLikeKind" | "ReplaceModule" => {
                    if name == "ReplaceModule" {
                        self.apply_one_create_override_property("RemoveModule", value);
                    }
                    let nested = fields.nested_properties(field.key());
                    self.apply_captured_create_override_fields(
                        &nested,
                        replace_weapon_sets,
                        replace_armor_sets,
                    );
                }
                "Prerequisites" => {
                    // ThingTemplate.cpp:635-652 clears at each override header,
                    // including an empty block, before parsing its actual rows.
                    self.prerequisite_lines.clear();
                    for (key, value) in field.subblock_fields() {
                        if key.eq_ignore_ascii_case("Object") || key.eq_ignore_ascii_case("Science")
                        {
                            self.prerequisite_lines
                                .push((key.to_owned(), value.trim().to_owned()));
                        }
                    }
                }
                "UnitSpecificSounds" | "UnitSpecificFX" => {
                    // These arbitrary map names cannot become Object scalars.
                    // Their qualified keys remain in the existing definition
                    // attributes owner; no second mutable catalog is created.
                    let prefix = format!("{name}.");
                    self.attributes.retain(|key, _| !key.starts_with(&prefix));
                    for (key, value) in field.subblock_fields() {
                        self.attributes
                            .entry(format!("{prefix}{key}"))
                            .or_insert_with(|| value.trim().to_owned());
                    }
                }
                "WeaponSet" => {
                    if *replace_weapon_sets {
                        self.weapon_sets.clear();
                        *replace_weapon_sets = false;
                    }
                    let mut set = WeaponSetDefinition::default();
                    for (key, value) in field.subblock_fields() {
                        if key.eq_ignore_ascii_case("Conditions") {
                            set.conditions = IniParser::condition_tokens(value);
                        } else if key.eq_ignore_ascii_case("Weapon") {
                            set.record_weapon(value);
                        } else {
                            set.record_attribute(key, value);
                        }
                    }
                    self.weapon_sets.push(set);
                }
                "ArmorSet" => {
                    if *replace_armor_sets {
                        self.armor_sets.clear();
                        *replace_armor_sets = false;
                    }
                    let mut set = ArmorSetDefinition::default();
                    for (key, value) in field.subblock_fields() {
                        if key.eq_ignore_ascii_case("Conditions") {
                            set.record_conditions(value);
                        } else if key.eq_ignore_ascii_case("Armor") {
                            set.record_armor(value);
                        } else if key.eq_ignore_ascii_case("DamageFX") {
                            set.record_damage_fx(value);
                        }
                    }
                    self.armor_sets.push(set);
                }
                "Locomotor" => {
                    let row = LocomotorSetDefinition::from_leftover_row(value.trim());
                    self.locomotor_sets
                        .retain(|existing| !existing.set_name.eq_ignore_ascii_case(&row.set_name));
                    self.locomotor_sets.push(row);
                    self.attributes
                        .insert("Locomotor".to_owned(), value.trim().to_owned());
                }
                "KindOf" => {
                    use game_engine::common::system::kind_of::KindOfMask;
                    let previous = self
                        .attributes
                        .iter()
                        .find_map(|(key, value)| {
                            key.eq_ignore_ascii_case("KindOf").then_some(value.as_str())
                        })
                        .unwrap_or("NONE");
                    // Reuse the canonical bit-string decoder. The Common load
                    // already validated each actual override declaration.
                    if let Ok(mask) = KindOfMask::parse_ini(KindOfMask::empty(), previous)
                        .and_then(|mask| KindOfMask::parse_ini(mask, value.trim()))
                    {
                        self.attributes
                            .retain(|key, _| !key.eq_ignore_ascii_case("KindOf"));
                        let names = mask.to_string_list();
                        self.attributes.insert(
                            "KindOf".to_owned(),
                            if names.is_empty() {
                                "NONE".to_owned()
                            } else {
                                names.join(" ")
                            },
                        );
                    } else {
                        self.apply_one_create_override_property(name, value);
                    }
                }
                "Behavior" | "Body" | "Draw" | "ClientUpdate" => {
                    self.apply_one_create_override_property(name, value);
                    for (key, value) in field.subblock_fields() {
                        self.apply_one_create_override_property(&format!("{name}.{key}"), value);
                    }
                }
                _ => self.apply_one_create_override_property(name, value),
            }
        }
    }

    fn apply_one_create_override_property(&mut self, key: &str, value: &str) {
        let trimmed = value.trim();
        let base = key.split('#').next().unwrap_or(key);
        if base.ends_with(".__body") || base.ends_with(".<raw>") {
            return;
        }
        if let Some(field) = prereq_field(base) {
            if field.eq_ignore_ascii_case("Object") || field.eq_ignore_ascii_case("Science") {
                self.prerequisite_lines
                    .push((field.to_string(), trimmed.to_string()));
            }
            return;
        }

        if let Some((index, field)) = weapon_set_key(base) {
            while self.weapon_sets.len() <= index {
                self.weapon_sets.push(WeaponSetDefinition::default());
            }
            let set = &mut self.weapon_sets[index];
            if field.eq_ignore_ascii_case("Conditions") {
                set.conditions = IniParser::condition_tokens(trimmed);
            } else if field.eq_ignore_ascii_case("Weapon") {
                set.record_weapon(trimmed);
            } else if field.eq_ignore_ascii_case("PrimaryWeapon") {
                set.primary_weapon = leftover_optional_name(trimmed);
            } else if field.eq_ignore_ascii_case("SecondaryWeapon") {
                set.secondary_weapon = leftover_optional_name(trimmed);
            } else if field.eq_ignore_ascii_case("TertiaryWeapon") {
                set.tertiary_weapon = leftover_optional_name(trimmed);
            } else {
                set.attributes
                    .insert(field.to_string(), trimmed.to_string());
            }
            return;
        }

        if module_field_is(base, "DisplayName") {
            self.display_name = object_display_label(trimmed);
            self.attributes
                .insert("DisplayName".to_string(), trimmed.to_string());
            return;
        }
        if module_field_is(base, "Scale") {
            if let Ok(scale) = trimmed.parse::<f32>() {
                if scale.is_finite() {
                    self.scale = scale;
                    self.scale_was_specified = true;
                }
            }
            self.attributes
                .insert("Scale".to_string(), trimmed.to_string());
            return;
        }
        if module_field_ends_with(base, "MaxHealth") && !is_behavior_field(base) {
            if let Ok(hit_points) = game_engine::common::ini::INI::parse_real(trimmed) {
                if hit_points.is_finite() {
                    self.hit_points = Some(hit_points);
                }
            }
            self.attributes
                .insert("MaxHealth".to_string(), trimmed.to_string());
            return;
        }
        if module_field_is(base, "Locomotor") {
            self.locomotor_sets
                .push(LocomotorSetDefinition::from_leftover_row(trimmed));
            self.attributes
                .insert("Locomotor".to_string(), trimmed.to_string());
            return;
        }

        if is_behavior_header(base) {
            if let Some(module) = BehaviorModuleDefinition::parse(trimmed) {
                if module_field_starts_with(base, "ReplaceModule") {
                    if let Some(tag) = module.module_tag.clone() {
                        self.behavior_modules.retain(|existing| {
                            existing.module_tag.as_deref() != Some(tag.as_str())
                        });
                    }
                }
                if let Some(tag) = module.module_tag.as_deref() {
                    self.copied_default_behavior_modules
                        .retain(|copied| !copied.module_tag.eq_ignore_ascii_case(tag));
                }
                self.behavior_modules.push(module);
            }
            return;
        }
        if is_behavior_field(base) {
            if let Some(module) = self.behavior_modules.last_mut() {
                if let Some(field) = module_field_name(base) {
                    module.insert_attribute(field.to_string(), trimmed.to_string());
                }
            }
            if module_field_ends_with(base, "MaxHealth") {
                if let Ok(hit_points) = game_engine::common::ini::INI::parse_real(trimmed) {
                    if hit_points.is_finite() {
                        self.hit_points = Some(hit_points);
                    }
                }
            }
            return;
        }
        if module_field_is(base, "ReplaceModule") || module_field_is(base, "RemoveModule") {
            let tag = trimmed;
            if !tag.is_empty() {
                self.behavior_modules
                    .retain(|existing| existing.module_tag.as_deref() != Some(tag));
                self.copied_default_behavior_modules
                    .retain(|copied| !copied.module_tag.eq_ignore_ascii_case(tag));
            }
            return;
        }

        if module_field_is(base, "Model") || module_field_ends_with(base, "Model") {
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("none") {
                self.model_name = Some(trimmed.to_string());
            }
        }

        self.attributes
            .insert(attribute_key(base), trimmed.to_string());
    }
}

fn leftover_optional_name(value: &str) -> Option<String> {
    let name = value.split_whitespace().next().unwrap_or("").trim();
    (!name.is_empty() && !name.eq_ignore_ascii_case("none")).then(|| name.to_string())
}

fn weapon_set_key(key: &str) -> Option<(usize, &str)> {
    let rest = key.strip_prefix("WeaponSet")?;
    let (index, field) = rest.split_once('.')?;
    Some((index.parse().ok()?, field))
}

fn module_field_is(key: &str, name: &str) -> bool {
    key.eq_ignore_ascii_case(name)
}

fn module_field_starts_with(key: &str, prefix: &str) -> bool {
    key.len() >= prefix.len() && key[..prefix.len()].eq_ignore_ascii_case(prefix)
}

fn module_field_ends_with(key: &str, suffix: &str) -> bool {
    let last = key.rsplit(['.', '#']).next().unwrap_or(key);
    last.eq_ignore_ascii_case(suffix)
}

fn is_behavior_header(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "behavior" | "body" | "addmodule" | "replacemodule.behavior" | "addmodule.behavior"
    ) || (module_field_ends_with(key, "Behavior")
        && module_field_starts_with(key, "ReplaceModule"))
        || (module_field_ends_with(key, "Behavior")
            && module_field_starts_with(key, "AddModule"))
        || (module_field_ends_with(key, "Body")
            && module_field_starts_with(key, "ReplaceModule"))
}

fn is_behavior_field(key: &str) -> bool {
    key.contains('.')
        && (module_field_starts_with(key, "Behavior")
            || module_field_starts_with(key, "Body")
            || module_field_starts_with(key, "ReplaceModule")
            || module_field_starts_with(key, "AddModule"))
}

fn module_field_name(key: &str) -> Option<&str> {
    key.rsplit(['.', '#']).next()
}

fn attribute_key(key: &str) -> String {
    key.rsplit(['.', '#']).next().unwrap_or(key).to_string()
}

fn prereq_field(key: &str) -> Option<&str> {
    let base = key.split('#').next().unwrap_or(key);
    let (prefix, field) = base.split_once('.')?;
    prefix
        .eq_ignore_ascii_case("Prerequisites")
        .then_some(field)
}

impl LocomotorSetDefinition {
    fn from_leftover_row(value: &str) -> Self {
        let mut tokens = value.split_whitespace();
        let set_name = tokens.next().unwrap_or("SET_NORMAL").to_string();
        let locomotor_names = tokens
            .filter(|token| !token.eq_ignore_ascii_case("none"))
            .map(str::to_string)
            .collect();
        Self {
            set_name,
            locomotor_names,
        }
    }
}

impl DrawModuleDefinition {
    fn has_selectable_particles(&self) -> bool {
        self.condition_states.iter().any(|state| {
            !state.is_transition && !state.particle_sys_bones.is_empty()
        })
    }

    fn append_unowned_particles(
        module_tag: Option<&str>,
        state: Option<&DrawConditionStateDefinition>,
        has_transition: bool,
        skip_module: &mut impl FnMut(&str, bool) -> bool,
        output: &mut Vec<(String, String)>,
    ) {
        let Some(state) = state.filter(|state| !state.particle_sys_bones.is_empty()) else {
            return;
        };
        if module_tag.is_some_and(|tag| skip_module(tag, has_transition)) {
            return;
        }
        output.extend(state.particle_sys_bones.iter().cloned());
    }

    /// Match this one source-authored Draw module using the C++
    /// `SparseMatchFinder` ordering used by `W3DModelDraw`.
    fn select_model_for_conditions(&self, condition_bits: u128) -> AuthoredConditionModelSelection {
        let Some((_, state)) = self
            .selected_condition_state_for_conditions(condition_bits)
            .ok()
            .flatten()
        else {
            return AuthoredConditionModelSelection::Unresolved;
        };

        match &state.model {
            AuthoredConditionModel::Named(model) => {
                AuthoredConditionModelSelection::Model(model.clone())
            }
            AuthoredConditionModel::None | AuthoredConditionModel::Unspecified => {
                AuthoredConditionModelSelection::Suppressed
            }
        }
    }

    /// Select the entire source state so rendering can retain its exact
    /// `Animation` / `IdleAnimation` records instead of later choosing an
    /// arbitrary W3D clip from combat-condition heuristics.
    pub(crate) fn selected_condition_state_for_conditions(
        &self,
        condition_bits: u128,
    ) -> std::result::Result<Option<(usize, &DrawConditionStateDefinition)>, ()> {
        let ignored_bits = self.ignored_conditions().ok_or(())?;
        let query_bits = condition_bits & !ignored_bits;

        let mut best_state: Option<(usize, &DrawConditionStateDefinition)> = None;
        let mut best_score = None;

        for (state_index, state) in self.condition_states.iter().enumerate() {
            if state.is_transition {
                continue;
            }
            for yes_bits in state.condition_set_masks().iter().rev() {
                let Some(yes_bits) = *yes_bits else {
                    // C++ parses every condition token into the shared enum
                    // before it can reach SparseMatchFinder.  A token our
                    // port does not understand must not silently discard a
                    // source-authored state and pick a different model.
                    return Err(());
                };
                let score = condition_score(query_bits, yes_bits);
                if best_score.is_none_or(|previous| score > previous) {
                    best_state = Some((state_index, state));
                    best_score = Some(score);
                }
            }
        }

        Ok(best_state)
    }

    fn ignored_conditions(&self) -> Option<u128> {
        match self.ignored_condition_mask {
            _ if self.ignored_condition_tokens.is_empty() => Some(0),
            Some(mask) if mask != 0 => Some(mask),
            _ => ObjectDefinition::condition_tokens_mask(&self.ignored_condition_tokens),
        }
    }

    pub(super) fn authored_draw_model(
        &self,
        module_index: u32,
        state_index: u32,
        state: &DrawConditionStateDefinition,
    ) -> AuthoredDrawModel {
        AuthoredDrawModel {
            module_index,
            selected_condition_state_index: state_index,
            model_key: match &state.model {
                AuthoredConditionModel::Named(name) => name.clone(),
                _ => String::new(),
            },
            animations: state.animations.clone(),
            animation_mode: state.animation_mode.clone(),
            animation_speed_range_bits: state.animation_speed_range_bits,
            subobject_visibility: state.subobject_visibility.clone(),
            primary_turret: state.primary_turret.clone(),
            attach_to_drawable_bone: self.attach_to_drawable_bone.clone(),
            weapon_bone_bindings: state.weapon_bone_bindings.clone(),
            projectile_bone_feedback: self.projectile_bone_feedback.clone(),
            recoil_kinematics: self.recoil_kinematics.clone(),
            transition_key: state.transition_key.clone(),
            allow_to_finish_key: state.allow_to_finish_key.clone(),
            flags: state.flags,
            is_transition: state.is_transition,
            animations_require_power: self.animations_require_power,
        }
    }

    fn find_transition_for_keys(
        &self,
        from_key: &str,
        to_key: &str,
    ) -> Option<(usize, &DrawConditionStateDefinition)> {
        if from_key.is_empty() || to_key.is_empty() {
            return None;
        }
        self.condition_states.iter().enumerate().find(|(_, state)| {
            state.is_transition
                && state.condition_sets.first().is_some_and(|tokens| {
                    tokens.len() >= 2
                        && tokens[0].eq_ignore_ascii_case(from_key)
                        && tokens[1].eq_ignore_ascii_case(to_key)
                })
        })
    }

    fn replacement_draw_after_transition(
        &self,
        dest: &AuthoredDrawModel,
        prior: Option<(u32, u32, bool)>,
    ) -> Option<AuthoredDrawModel> {
        let (_, prior_index, complete) = prior?;
        if prior_index == dest.selected_condition_state_index {
            return None;
        }
        let prior_state = self.condition_states.get(prior_index as usize)?;
        let dest_state = self
            .condition_states
            .get(dest.selected_condition_state_index as usize)?;

        // C++ keeps m_curState when it is a still-playing transition toward
        // the requested dest. A dest change mid-transition calls setModelState
        // again; a TransitionState has no TransitionKey so it cuts over.
        if prior_state.is_transition && !complete {
            let to_key = prior_state
                .condition_sets
                .first()
                .and_then(|tokens| tokens.get(1))
                .map(String::as_str)
                .unwrap_or("");
            if !to_key.is_empty() && dest_state.transition_key.eq_ignore_ascii_case(to_key) {
                return Some(self.authored_draw_model(dest.module_index, prior_index, prior_state));
            }
        }

        // C++ allow-to-finish implicit transition.
        if !complete
            && !dest_state.allow_to_finish_key.is_empty()
            && dest_state
                .allow_to_finish_key
                .eq_ignore_ascii_case(&prior_state.transition_key)
        {
            return Some(self.authored_draw_model(dest.module_index, prior_index, prior_state));
        }

        if !prior_state.transition_key.is_empty() && !dest_state.transition_key.is_empty() {
            if let Some((transition_index, transition)) = self
                .find_transition_for_keys(&prior_state.transition_key, &dest_state.transition_key)
            {
                if let Ok(transition_index) = u32::try_from(transition_index) {
                    return Some(self.authored_draw_model(
                        dest.module_index,
                        transition_index,
                        transition,
                    ));
                }
            }
        }
        None
    }
}

impl ObjectDefinition {
    fn condition_tokens_mask(tokens: &[String]) -> Option<u128> {
        super::types::model_condition_tokens_mask(tokens)
    }
}

#[test]
fn object_attribute_borrows_the_first_case_insensitive_match() {
    let mut definition = ObjectDefinition::new("Test".into());
    definition
        .attributes
        .insert("KindOf".into(), " Infantry ".into());
    definition
        .attributes
        .insert("KINDOF".into(), "Vehicle".into());
    let first = definition.attributes.values().next().unwrap().as_str();
    for key in ["KindOf", "KINDOF", "kindof"] {
        assert!(std::ptr::eq(definition.attribute(key).unwrap(), first));
    }
    assert_eq!(definition.attribute("Missing"), None);
}

#[cfg(test)]
mod native_render_roster_tests {
    use super::*;
    fn module(class: &str, model: &str) -> DrawModuleDefinition {
        let mut module = DrawModuleDefinition::new(format!("{class} Tag"));
        let mut state = DrawConditionStateDefinition::default_state();
        state.set_model(model);
        module.condition_states.push(state);
        module
    }

    #[test]
    fn particle_bones_follow_selected_module_order_and_receiving_owner() {
        let empty = module("W3DModelDraw", "Empty");
        let mut transition_only = module("W3DModelDraw", "Transition");
        transition_only.condition_states[0].is_transition = true;
        transition_only.condition_states[0]
            .particle_sys_bones
            .push(("hidden".into(), "TransitionFx".into()));
        let mut first = module("W3DModelDraw", "First");
        first.declaration = "W3DModelDraw FirstOwner".into();
        first.condition_states[0]
            .particle_sys_bones
            .push(("first".into(), "FirstFx".into()));
        first
            .condition_states
            .extend(transition_only.condition_states.iter().cloned());
        let mut last = module("W3DModelDraw", "Last");
        last.condition_states[0]
            .particle_sys_bones
            .push(("last".into(), "LastFx".into()));
        let mut object = ObjectDefinition::new("ParticleOwner".into());
        object.draw_modules = vec![empty, first, transition_only, last];

        let mut owner_checks = Vec::new();
        let installed = object.particle_sys_bones_for_unowned_draws(0, |tag, has_transition| {
            owner_checks.push((tag.to_owned(), has_transition));
            has_transition
        });
        assert_eq!(
            owner_checks,
            [("FirstOwner".to_owned(), true), ("Tag".to_owned(), false)]
        );
        assert_eq!(installed, [("last".to_owned(), "LastFx".to_owned())]);
        let draws = object.compile_particle_draws();
        assert_eq!(
            object.particle_sys_bones_for_compiled_draws(&draws, &mut Default::default(), 0, |tag, _| tag == "Tag").as_ref(),
            [("first".to_owned(), "FirstFx".to_owned())],
            "an omitted Draw can have particles without a transition"
        );
        assert_eq!(
            object.particle_sys_bones_for_conditions(0),
            [
                ("first".to_owned(), "FirstFx".to_owned()),
                ("last".to_owned(), "LastFx".to_owned()),
            ]
        );

        object.draw_modules[0].condition_states[0]
            .particle_sys_bones
            .push(("new".into(), "NewFx".into()));
        assert_eq!(
            object.particle_sys_bones_for_conditions(0)[0],
            ("new".to_owned(), "NewFx".to_owned())
        );
    }

    #[test]
    fn native_render_roster_preserves_non_camera_modules_empty_models_and_authored_indices() {
        let modules = [
            DrawModuleDefinition::new("W3DLaserDraw LaserTag".into()),
            module("W3DTreeDraw", "Tree"),
            module("W3DPropDraw", "NONE"),
            module("W3DModelDraw", "Tank"),
        ];
        let owned = ObjectDefinition::select_native_render_draws_from_modules(
            &modules,
            0,
            Some("WrongFallback"),
        )
        .unwrap();
        assert_eq!(
            owned
                .iter()
                .map(|model| model.module_index)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(owned[0].model_key, "Tree");
        assert!(owned[1].model_key.is_empty());
        assert_eq!(owned[2].model_key, "Tank");
        let camera = ObjectDefinition::select_object_draws_from_modules(&modules, 0).unwrap();
        assert_eq!(camera.len(), 1);
        assert_eq!(camera[0].module_index, 3);
        let visible = ObjectDefinition::select_draw_models_from_modules(&modules, 0).unwrap();
        assert_eq!(
            visible
                .iter()
                .map(|model| model.module_index)
                .collect::<Vec<_>>(),
            vec![1, 3]
        );
        let identity = LiveDrawPlaybackIdentity::new(().into(), ().into(), 1, 7, 1);
        let mut playback = HashMap::new();
        let selected = ObjectDefinition::apply_live_draw_transition_playback_from_modules(
            &modules,
            &mut playback,
            &identity,
            owned.clone(),
        );
        assert_eq!(selected, owned);
        assert_eq!(playback.len(), 3);
        for model in &selected {
            let state = playback[&identity.playback_key(model.module_index)];
            assert_eq!(state.current_index, model.selected_condition_state_index);
            assert_eq!(state.next_index, None);
        }
    }

    #[test]
    fn repeated_caller_rows_keep_the_first_destination_for_the_module() {
        let rows = vec![
            AuthoredDrawModel {
                module_index: 2,
                selected_condition_state_index: 4,
                model_key: "FirstCallerModel".into(),
                ..Default::default()
            },
            AuthoredDrawModel {
                module_index: 2,
                selected_condition_state_index: 6,
                model_key: "LastCallerModel".into(),
                ..Default::default()
            },
        ];
        let identity = LiveDrawPlaybackIdentity::new(().into(), ().into(), 1, 7, 1);
        let mut playback = HashMap::new();
        let selected = ObjectDefinition::apply_live_draw_transition_playback_from_modules(
            &[], &mut playback, &identity, rows.clone(),
        );
        assert_eq!(selected, rows);
        let state = playback[&identity.playback_key(2)];
        assert_eq!(state.current_index, 6);
        assert_eq!(state.next_index, Some(4));
    }
    #[test]
    fn native_render_roster_uses_only_explicit_no_selectable_state_template_fallback() {
        let modules = [DrawModuleDefinition::new("W3DLaserDraw LaserTag".into())];
        assert!(
            ObjectDefinition::select_native_render_draws_from_modules(&modules, 0, None)
                .unwrap()
                .is_empty()
        );
        let owned = ObjectDefinition::select_native_render_draws_from_modules(
            &modules,
            0,
            Some("AuthoredBase"),
        )
        .unwrap();
        assert_eq!(owned.len(), 1);
        assert_eq!(owned[0].module_index, 0);
        assert_eq!(owned[0].model_key, "AuthoredBase");
        let none = [module("W3DPropDraw", "NONE")];
        let owned = ObjectDefinition::select_native_render_draws_from_modules(
            &none,
            0,
            Some("MustNotReplaceNone"),
        )
        .unwrap();
        assert_eq!(owned.len(), 1);
        assert!(owned[0].model_key.is_empty());
        assert!(
            ObjectDefinition::select_object_draws_from_modules(&modules, 0)
                .unwrap()
                .is_empty()
        );
    }
}
