//! Projection of the world roster into renderable rows. All borrows of
//! simulation objects end here, before event delivery can mutate the world.
#[cfg(feature = "game_client")]
use super::super::surface_contact::SurfaceContact;
use super::super::{kind_facts, live_draw_source, shadow};
use super::*;
use crate::game_logic::game_logic::world_objects::fog_ghosts::HostGhostScaleSource;
use crate::game_logic::buildings::ProductionItem;
use std::borrow::Cow;

pub(super) struct Viewer {
    pub local_player_id: u32,
    pub local_team: Team,
    pub fow_shell_bypass: bool,
    pub is_night: bool,
}

pub(super) struct Scene {
    pub objects: Vec<RenderableObject>,
    pub direct_host_drawables: Vec<PresentationDirectHostDrawable>,
    pub native_ghost_scale_sources: std::collections::HashMap<ObjectId, HostGhostScaleSource>,
    pub object_poses: std::collections::HashMap<ObjectId, FrozenObjectPose>,
    pub fow_grid: PresentationFowGrid,
    pub disabled_only_underpowered: std::collections::HashSet<u32>,
    pub all_ownerless: bool,
    pub superweapon_candidates: Vec<(u64, ObjectId)>,
    pub emoticon_candidates: Vec<(u64, ObjectId)>,
}

/// A sampled object stays paired with its visibility and support height.
/// The two world locks are taken once each, in separate scopes.
struct ObjectInput<'a> {
    obj: &'a Object,
    fow_visibility: ObjectVisibility,
    drawable_shroud: PresentationDrawableShroudFacts,
    remembers_ghost: bool,
    hidden_dead: bool,
    ground_height: f32,
    ground_height_from_terrain: bool,
}

struct FrameInputs<'a> {
    rows: Vec<ObjectInput<'a>>,
    fow_grid: PresentationFowGrid,
    ghost_capacity: usize,
    disabled_only_underpowered: std::collections::HashSet<u32>,
    all_ownerless: bool,
    superweapon_candidates: Vec<(u64, ObjectId)>,
    emoticon_candidates: Vec<(u64, ObjectId)>,
}

fn freeze_object_inputs(
    logic: &GameLogic,
    local_player_id: u32,
    local_team: Team,
    fow_shell_bypass: bool,
) -> FrameInputs<'_> {
    // A missile uses its own drawable. Other shells can have a callback
    // actor but publish their mesh through the projectile pass instead.
    // Allocate the exclusion set only for those exact, live identities.
    let projectile_draw_ids: game_engine::common::fast_hash::FxHashSet<_> = logic
        .combat_system()
        .get_projectiles()
        .values()
        .filter(|p| {
            p.missile_motion.is_none()
                && p.projectile_actor_birth.is_some_and(|(generation, epoch)| {
                    logic.spawn_identity_matches(p.id, generation, epoch)
                })
        })
        .map(|p| p.id)
        .collect();
    let enhanced = logic.rules.motion_rules.enhanced();
    let superweapon_display_enabled = logic.peek_script_superweapon_display_enabled();
    let hidden_superweapon_objects = logic.peek_script_superweapon_hidden_objects();
    let legacy_team = legacy_local_team(logic, local_player_id, local_team);
    let registered_len = logic.host_objects().registered_len();
    let mut ghost_capacity = 0usize;
    let mut disabled_only_underpowered = std::collections::HashSet::new();
    let mut all_ownerless = true;
    let mut superweapon_candidates = Vec::new();
    let mut emoticon_candidates = Vec::new();
    let (fow_grid, mut rows) = {
        let mut manager = logic.services.world_services.shroud().lock().ok();
        let grid = FOWRenderingBridge::snapshot_cached_terrain_grid(
            manager.as_deref_mut(),
            local_player_id,
            fow_shell_bypass,
        );
        let facts =
            ObjectShroudFrame::new(manager.as_deref(), local_player_id).keeping_fallen(enhanced);
        let mut objects = Vec::with_capacity(registered_len);
        for (serial, obj) in logic.host_objects().presentation_order() {
            all_ownerless &= obj.owner_player_id.is_none();
            let status = &obj.status;
            if status.disabled.underpowered
                && !(status.under_construction
                    || status.disabled.unmanned
                    || status.disabled.hacked
                    || status.disabled.emp
                    || status.disabled.paralyzed
                    || status.disabled.subdued
                    || status.disabled.freefall
                    || status.disabled.default
                    || status.disabled.script_disabled
                    || status.disabled.script_underpowered
                    || status.disabled.held
                    || status.disabled.awestruck
                    || status.disabled.brainwashed)
            {
                disabled_only_underpowered.insert(obj.id.0);
            }
            if superweapon_display_enabled
                && !obj
                    .abilities.special_powers
                    .authored_public_timer_registered
                    .is_empty()
                && obj.is_alive()
                && !status.under_construction
                && !hidden_superweapon_objects.contains(&obj.id)
                && (obj.is_kind_of(KindOf::Structure) || obj.is_kind_of(KindOf::FSSuperweapon))
            {
                superweapon_candidates.push((serial, obj.id));
            }
            if obj.display.appearance.emoticon.frames_left > 0
                && !obj.display.appearance.emoticon.name.is_empty()
                && !status.destroyed
                && obj.is_alive()
            {
                emoticon_candidates.push((serial, obj.id));
            }
            if obj.retired_blast_shell() || projectile_draw_ids.contains(&obj.id) {
                continue;
            }
            let (visibility, drawable_status) =
                visibility_for_owner(obj, &facts, local_player_id, legacy_team, fow_shell_bypass);
            let drawable = freeze_direct_object_shroud_facts_from_status(obj, drawable_status);
            let remembers_ghost = obj.is_kind_of(KindOf::Immobile)
                && !obj.get_template().draw.default_draw_without_fog_memory;
            if remembers_ghost {
                ghost_capacity += 1;
            }
            objects.push(ObjectInput {
                obj,
                fow_visibility: visibility,
                drawable_shroud: drawable,
                remembers_ghost,
                hidden_dead: obj.display.appearance.drawable_hidden
                    && status.destroyed
                    && obj.active_body_ledger.health.current <= 0.,
                ground_height: PRESENTATION_DEFAULT_GROUND_HEIGHT,
                ground_height_from_terrain: false,
            });
        }
        (grid, objects)
    };
    // Objects are already in presentation order. Only these sparse HUD
    // queues require the original newest-first linked-list order.
    superweapon_candidates.sort_unstable_by_key(|row| std::cmp::Reverse(row.0));
    emoticon_candidates.sort_unstable_by_key(|row| std::cmp::Reverse(row.0));
    if !rows.is_empty() {
        let terrain = crate::read_or_recover(logic.services.world_services.terrain());
        let geometry = terrain.geometry();
        for row in &mut rows {
            if !row.hidden_dead
                && let Some(h) =
                    logic.terrain_height_with_geometry(row.obj.get_position(), geometry)
                && h.is_finite()
            {
                row.ground_height = h;
                row.ground_height_from_terrain = true;
            }
        }
    }
    FrameInputs {
        rows,
        fow_grid,
        ghost_capacity,
        disabled_only_underpowered,
        all_ownerless,
        superweapon_candidates,
        emoticon_candidates,
    }
}

// Compare borrowed strings and lists before allocating the owned component.
// Expensive observations belong in locals. The expressions below are either
// values or conversions that only run when a row needs to be materialized.
macro_rules! observe_component {
    (@same $existing:expr, $value:expr => $check:expr) => { $check };
    (@same $existing:expr, $value:expr) => { $existing == $value };
    ($prior:expr, |$old:ident| { $($(#[$attr:meta])* $field:ident: $value:expr $(=> $check:expr)?,)* }) => {{
        if let Some(row) = $prior.filter(|&$old| {
            $(
                $(#[$attr])*
                if !observe_component!(@same $old.$field, $value $(=> $check)?) {
                    return false;
                }
            )*
            true
        }) {
            Cow::Borrowed(row)
        } else {
            Cow::Owned(Self { $($(#[$attr])* $field: $value,)* })
        }
    }};
}

// Compare cheap fields first. Stop comparing components on the first change.
// A later difference only requires cloning the earlier, unchanged components.
macro_rules! publish_object {
    ($prior:expr, $lists:ident, $slot:expr, |$old:ident| {
        $($field:ident: $value:expr $(=> $check:expr)?,)*
        @components
        $($group:ident: $ty:ident($($arg:expr),* $(,)?),)*
        @lists
        $($list:ident: $collect:expr => $reusable:expr,)*
    }) => {{
        let mut previous = $prior.filter(|&$old| {
            $(if !observe_component!(@same $old.$field, $value $(=> $check)?) {
                return false;
            })*
            true
        });
        $(
            let $group = $ty::observe(previous.map(|row| &row.$group), $($arg),*);
            if matches!($group, Cow::Owned(_)) {
                previous = None;
            }
        )*
        if let Some(row) = previous.filter(|&$old| true $(&& ($reusable))*) {
            $lists.retain_path_row($slot, &row.path_waypoints);
            RenderableObject::reuse_unchanged(row)
        } else {
            RenderableObject::from(RenderableObjectData {
                $($field: $value,)*
                $($group: $group.into_owned(),)*
                $($list: $collect,)*
            })
        }
    }};
}

/// Both publications walk objects in ascending ID order. A retirement or a
/// hidden mesh shifts the rest of a vector, so advance each slice independently.
/// This only finds a candidate. The caller still checks its birth and pose.
fn previous_row<'a, T>(
    rows: &mut &'a [T],
    id: ObjectId,
    key: impl Fn(&T) -> ObjectId,
) -> Option<&'a T> {
    while let Some((row, rest)) = (*rows).split_first() {
        let prior_id = key(row);
        if prior_id > id {
            break;
        }
        *rows = rest;
        if prior_id == id {
            return Some(row);
        }
    }
    None
}

/// The material and indicator have different defaults when the controlling
/// player is missing. Resolve both with a single player lookup per object.
type PlayerColors = game_engine::common::fast_hash::FxHashMap<u32, (Option<[f32; 4]>, [u8; 3])>;

fn freeze_player_colors(logic: &GameLogic, is_night: bool) -> PlayerColors {
    let time_of_day = logic.lighting_rules().time_of_day;
    let mut player_color_cache =
        game_engine::common::fast_hash::FxHashMap::with_capacity_and_hasher(
            logic.get_players().len(),
            Default::default(),
        );
    for (&pid, player) in logic.get_players() {
        let (r, g, b) = player.house_color_rgb_at(time_of_day);
        let house_rgba = if r == 0 && g == 0 && b == 0 {
            None
        } else {
            Some([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0])
        };
        let (ir, ig, ib) = if is_night {
            player.color_night_rgb
        } else {
            player.color_rgb
        };
        player_color_cache.insert(pid, (house_rgba, [ir, ig, ib]));
    }

    player_color_cache
}

struct DrawColors {
    house: [f32; 4],
    indicator: [u8; 3],
}

impl DrawColors {
    fn for_object(obj: &Object, players: &PlayerColors) -> Self {
        let owner = obj.owner_player_id.and_then(|id| players.get(&id));
        let house = owner
            .and_then(|&(rgba, _)| rgba)
            .unwrap_or(obj.display.appearance.team_color);
        let indicator = if let Some(raw) = obj.display.appearance.custom_indicator_color {
            [(raw >> 16) as u8, (raw >> 8) as u8, raw as u8]
        } else {
            owner.map_or([0; 3], |&(_, rgb)| rgb)
        };
        Self { house, indicator }
    }

    fn visible_house(
        &self,
        obj: &Object,
        passengers: &Passengers<'_>,
        local_team: Team,
    ) -> [f32; 4] {
        if passengers.hidden {
            passengers.apparent_team.get_color()
        } else if obj.status.disguised
            && obj.team != local_team
            && let Some(team) = obj.sensors.disguise.shown_team
        {
            team.get_color()
        } else {
            self.house
        }
    }
}

impl ObjectInput<'_> {
    /// Resting simulation state alone cannot authorize reuse. View-dependent
    /// visibility, support, player colors and the installed draw plan can change.
    fn resting_drawable<'a>(
        &self,
        logic: &GameLogic,
        colors: &DrawColors,
        prior: &mut &'a [PresentationDirectHostDrawable],
    ) -> Option<&'a PresentationDirectHostDrawable> {
        let obj = self.obj;
        if self.remembers_ghost || obj.display.appearance.drawable_hidden {
            return None;
        }
        let direct = previous_row(prior, obj.id, |row| row.object.id)?;
        let old = &direct.object;
        if !logic.can_reuse_resting_draw(&obj.id)
            || obj.get_transform_matrix().y_axis.truncate() != Vec3::Y
            || old.motion.collapse.local_lean != [0.; 2]
            || old.motion.stride_from_speed != logic.rules.motion_rules.enhanced()
            || old.visual.team_color != colors.house
            || obj.display.appearance.custom_indicator_color.is_some()
            || direct.draw_indicator_color != colors.indicator
            || old.vision.fow_visibility != self.fow_visibility
            || old.vision.drawable_shroud != self.drawable_shroud
            || old.position != obj.get_position()
            || old.terrain.ground_height != self.ground_height
            || old.terrain.ground_height_from_terrain != self.ground_height_from_terrain
        {
            return None;
        }
        let id = old.visual.draw_playback_identity.as_ref()?;
        let current = logic.live_draw_playback_identity(obj);
        (*id == current && id.native_pose() == current.native_pose()).then_some(direct)
    }
}

/// Resolve authored data once per distinct name per publication. The first
/// visual use chooses the installed plan. Disguising a unit can select a
/// different visual plan without changing its commands.
struct FrameTemplate<'a> {
    visual: Option<&'a crate::game_logic::ThingTemplate>,
    admitted: Option<
        std::sync::Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
    >,
    client: std::cell::OnceCell<std::sync::Arc<crate::game_logic::thing::ReceivingClientTemplate>>,
    legacy_shadow: std::cell::OnceCell<u32>,
    legacy_command_set: Option<&'a str>,
    supply_drop_zone: bool,
}

impl<'a> FrameTemplate<'a> {
    fn resolve(logic: &'a GameLogic, name: &str) -> Self {
        let visual = logic.definitions.templates.get(name);
        let content = logic.definitions.object_content.receiving_module_content.as_ref();
        Self {
            visual,
            admitted: content.and_then(|content| content.admitted_template(name)),
            client: Default::default(),
            legacy_shadow: Default::default(),
            legacy_command_set: visual
                .filter(|_| content.is_none())
                .map(|template| template.construction.command_set_name.as_str()),
            supply_drop_zone:
                crate::game_logic::host_supply_drop_zone::is_supply_drop_zone_template(name),
        }
    }

    fn command_set_name(&self) -> &str {
        self.admitted
            .as_deref()
            .map(|plan| plan.command_set_name())
            .or(self.legacy_command_set)
            .unwrap_or_default()
    }

    fn direct_drawable(
        &self,
        logic: &GameLogic,
        obj: &Object,
        renderable: &RenderableObject,
        visual_template_str: &str,
        health_box_position: Vec3,
        indicator: [u8; 3],
    ) -> PresentationDirectHostDrawable {
        let template = obj.get_template();
        let visual_mesh_scale = direct_host_visual_mesh_scale(logic, obj, visual_template_str);
        let velocity = renderable.motion.velocity;
        let speed_squared = draw_speed_squared(velocity);
        let visual_template = self.visual;
        let object_visual = (visual_template_str == template.name.as_str()).then_some(template);
        let object_plan =
            object_visual.and_then(|template| template.draw.receiving_client_template.as_ref());
        let receiving_client_template = match &self.admitted {
            Some(plan) => Some(std::sync::Arc::clone(self.client.get_or_init(|| {
                let installed = visual_template
                    .and_then(|template| template.draw.receiving_client_template.as_ref())
                    .or(object_plan);
                std::sync::Arc::new(
                    crate::game_logic::thing::ReceivingClientTemplate::for_presentation(
                        std::sync::Arc::clone(plan),
                        installed,
                    ),
                )
            }))),
            // Unadmitted compatibility objects can carry independent plans.
            None => object_plan.cloned().map(std::sync::Arc::new),
        };
        let visual_template_name = visual_template_str.to_owned();
        PresentationDirectHostDrawable {
            object: renderable.clone(),
            construction_center_height: obj.geometry_info().center_height(),
            health_box_position: health_box_position.to_array(),
            receiving_client_template,
            authored_client_template_required: template.modules.receiving_object_definition.is_some(),
            #[cfg(feature = "game_client")]
            draw_physics: draw_physics(logic, obj, velocity, speed_squared),
            draw_velocity_magnitude_squared: speed_squared,
            draw_indicator_color: indicator,
            receiving_visual_draw_models: visual_template
                .and_then(|template| template.receiving_draw_models())
                .or_else(|| object_visual.and_then(|template| template.receiving_draw_models())),
            debris_model_override: obj
                .display.appearance
                .debris_draw
                .as_ref()
                .map(|debris| debris.model_name.clone()),
            visual_template_name,
            visual_mesh_scale,
            #[cfg(feature = "game_client")]
            resting: logic.host_objects().is_resting(&obj.id),
            // Direct Object lifetime is host roster presence.  Do not
            // derive it from health or gameplay destruction flags.
            resident: true,
        }
    }
}

type FallbackDrawModels<'a> = game_engine::common::fast_hash::FxHashMap<
    (&'a str, Option<&'a str>, u128),
    std::sync::Arc<[crate::assets::AuthoredDrawModel]>,
>;

fn resolve_draw_models<'a>(
    obj: &'a Object,
    condition_bits: u128,
    assets: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
    cache: &mut FallbackDrawModels<'a>,
) -> std::sync::Arc<[crate::assets::AuthoredDrawModel]> {
    let template = obj.get_template();
    if let Some(models) = template.authored_draw_models_for_conditions(condition_bits) {
        return models;
    }
    let key = (
        obj.identity.template_name.as_str(),
        template.model_name.as_deref(),
        condition_bits,
    );
    std::sync::Arc::clone(cache.entry(key).or_insert_with(|| {
        let model_key =
            crate::assets::mesh_asset_resolve::model_key_from_template(assets, template);
        let fallback = (!model_key.trim().is_empty()).then(|| crate::assets::AuthoredDrawModel {
            module_index: 0,
            model_key,
            ..Default::default()
        });
        crate::assets::resolve_presentation_draw_models_for_conditions(
            assets,
            &obj.identity.template_name,
            fallback.as_slice(),
            condition_bits,
        )
        .into()
    }))
}

/// Occupancy affects admission even when a disguised garrison has no
/// visible inventory. Keep the two counts distinct. Ordinary transports
/// borrow the live list until a changed row actually needs to own it.
struct Passengers<'a> {
    container: &'a Object,
    visible: Cow<'a, [ObjectId]>,
    total: usize,
    displayed: u16,
    rappellers: u16,
    stealth: u16,
    max_garrison: usize,
    hidden: bool,
    apparent_team: Team,
}

impl<'a> Passengers<'a> {
    fn observe(
        logic: &'a GameLogic,
        obj: &'a Object,
        canonical: Option<&'a Object>,
        viewer: u32,
    ) -> Self {
        let container = canonical
            .map(|outer| logic.redirected_containment_object(outer))
            .unwrap_or(obj);
        let shared =
            container.is_tunnel_network_style_container() || container.is_cave_style_container();
        let roster: Cow<'_, [ObjectId]> = match canonical {
            None => Cow::Borrowed(&[]),
            Some(_) if shared => Cow::Owned(logic.contained_units_at(container)),
            Some(_) => Cow::Borrowed(container.contained_unit_ids()),
        };
        let hidden = live_draw_source::hide_garrison_from_viewer(logic, obj, &roster, viewer);
        let building = obj.work.building_data.as_ref();
        let apparent_team = if hidden {
            building.and_then(|b| b.original_team).unwrap_or(obj.team)
        } else {
            obj.team
        };
        let max_garrison = if shared {
            logic.effective_tunnel_capacity()
        } else {
            building.map_or(0, |b| b.max_garrison)
        };
        let total = roster.len();
        let displayed = if hidden {
            0
        } else {
            canonical
                .map_or(obj.transit.occupants.len(), |_| total)
                .min(u16::MAX as usize) as u16
        };
        let (mut rappellers, mut stealth) = (0u16, 0u16);
        if !shared || !hidden {
            for id in container.contained_unit_ids() {
                let Some(passenger) = logic.host_object(*id) else {
                    continue;
                };
                if !hidden && passenger.is_alive() && passenger.is_kind_of(KindOf::CanRappel) {
                    rappellers = rappellers.saturating_add(1);
                }
                if !shared && passenger.is_kind_of(KindOf::StealthGarrison) {
                    stealth = stealth.saturating_add(1);
                }
            }
        }
        Self {
            container,
            visible: if hidden { Cow::Borrowed(&[]) } else { roster },
            total,
            displayed,
            rappellers,
            stealth,
            max_garrison,
            hidden,
            apparent_team,
        }
    }
}

/// Freeze the exact authored module identity so a button cannot launch
/// another power from a similarly named building.
fn ready_superweapon<'a>(
    logic: &GameLogic,
    obj: &'a Object,
) -> Option<&'a crate::game_logic::thing::SpecialPowerModuleMetadata> {
    let template = obj.get_template();
    template.powers.special_power_modules.iter().find(|module| {
        module.command_power.as_ref().is_some_and(|power| {
            matches!(
                power,
                &crate::command_system::SpecialPowerType::ParticleCannon
                    | &crate::command_system::SpecialPowerType::SuperweaponParticleCannon
                    | &crate::command_system::SpecialPowerType::LaserCannon
                    | &crate::command_system::SpecialPowerType::ScudStorm
                    | &crate::command_system::SpecialPowerType::NuclearMissile
                    | &crate::command_system::SpecialPowerType::NukeNeutronMissile
                    | &crate::command_system::SpecialPowerType::SuperweaponNeutronMissile
            ) && logic.is_special_power_ready_for(obj.id, power)
        })
    })
}

fn projectile_clips(canonical: Option<&Object>) -> [Option<PresentationProjectileClipStatus>; 3] {
    canonical
        .map_or([None; 3], |object| {
            object.drawable_projectile_clip_statuses()
        })
        .map(|clip| {
            clip.map(
                |(shots_remaining, max_shots)| PresentationProjectileClipStatus {
                    shots_remaining,
                    max_shots,
                },
            )
        })
}

/// Terrain samples are only needed for units in motion, fire effects,
/// structures and aircraft. Use the supported position before visual offsets.
#[cfg(feature = "game_client")]
fn surface_contact(
    logic: &GameLogic,
    obj: &Object,
    is_aircraft: bool,
    is_structure: bool,
    model_condition_bits: u128,
    velocity: glam::Vec3,
) -> Option<SurfaceContact> {
    if is_aircraft
        || is_structure
        || {
            use crate::game_logic::host_enum_table_residual::{
                aflame_model_bit, smoldering_model_bit,
            };
            model_condition_bits
                & ((1u128 << aflame_model_bit()) | (1u128 << smoldering_model_bit()))
                != 0
        }
        || velocity.x != 0.
        || velocity.z != 0.
    {
        SurfaceContact::at(logic, obj.get_position(), SurfaceContact::ride_height(obj))
    } else {
        None
    }
}

fn carries_flame_weapon(logic: &GameLogic, obj: &Object) -> bool {
    (0..3).any(|slot| {
        obj.armament.slot(slot).is_some()
            && obj
                .borrow_selected_native_weapon_rule(slot)
                .or_else(|| {
                    let name = obj.weapon_name_for_slot(slot)?;
                    logic
                        .rules.combat_rules
                        .weapon_definitions
                        .as_ref()?
                        .get_by_name(name)
                })
                .is_some_and(|rule| rule.damage_type == generals_sim::damage::DamageType::Flame)
    })
}

fn visual_position(
    obj: &Object,
    mut p: Vec3,
    dock_joints: &mut Vec<(Vec3, u8)>,
    sinking_infantry: bool,
) -> Vec3 {
    let template = obj.get_template();
    if template.name.eq_ignore_ascii_case("DockPieceStraightShort") {
        p.y += dock_joint_offset(dock_joints, p);
    }
    p.y += obj.presentation_collapse_height_offset();
    if !sinking_infantry {
        p.y += obj.presentation_slow_death_sink_offset();
    }
    let (sx, sz) = obj.presentation_collapse_shudder();
    p.x += sx;
    p.z += sz;
    p
}

#[derive(Default)]
struct ShadowSources {
    named_decals: game_engine::common::fast_hash::FxHashMap<
        *const crate::game_logic::ThingTemplate,
        Option<std::sync::Arc<shadow::ShadowDecal>>,
    >,
}

impl ShadowSources {
    fn sample(
        &mut self,
        logic: &GameLogic,
        obj: &Object,
        facts: &FrameTemplate<'_>,
        position: Vec3,
        sinking_infantry: bool,
    ) -> RenderShadow {
        let template = obj.get_template();
        let name = obj.identity.template_name.as_str();
        let shadow_type_bits = match &obj.display.appearance.debris_draw {
            Some(debris) => debris.shadow_type,
            None if template.draw.shadow_type != 0 => template.draw.shadow_type,
            None => *facts.legacy_shadow.get_or_init(|| {
                crate::game_logic::host_battlemaster::template_shadow_type(name, 0)
            }),
        };
        let enabled = if sinking_infantry {
            obj.shadow_receiver_visible(shadow_type_bits)
        } else {
            obj.presentation_shadows_enabled_for(shadow_type_bits)
        };
        let receiver = if !obj.display.appearance.drawable_hidden && shadow_type_bits != 0 {
            use generals_sim::pathfinding::PathfindLayerEnum;
            let layer = PathfindLayerEnum::from_u32(obj.motion.pathfind_layer.into());
            let layer_height = (layer != PathfindLayerEnum::Ground).then(|| {
                let terrain = crate::read_or_recover(logic.services.world_services.terrain());
                logic
                    .pathfinding_system
                    .grid
                    .receiving_surface_height(&terrain, position, layer)
            });
            let named = if shadow_type_bits
                == crate::game_logic::host_enum_table_residual::SHADOW_DECAL
                && template.draw.shadow_texture.is_some()
            {
                self.named_decals
                    .entry(std::ptr::from_ref(template))
                    .or_insert_with(|| shadow::ShadowDecal::from_template(template))
                    .clone()
            } else {
                None
            };
            shadow::ShadowReceiver {
                layer_height,
                slow_death: obj.life.slow_death.is_some(),
                contact_only: !enabled && obj.sinking_infantry_contact(shadow_type_bits),
                named,
            }
        } else {
            Default::default()
        };
        RenderShadow {
            enabled,
            type_bits: shadow_type_bits,
            size_x: template.draw.shadow_size_x,
            receiver,
        }
    }
}

impl Scene {
    /// The retained drawable still carries its transient tint. Publish the
    /// same cleared tint as a fresh row and retain its path at the new slot.
    fn retain_resting(
        &mut self,
        direct: &PresentationDirectHostDrawable,
        lists: &mut kind_facts::SnapshotLists,
    ) {
        let reused = RenderableObject::reuse_unchanged(&direct.object);
        lists.retain_path_row(self.objects.len(), &reused.path_waypoints);
        let mut display = direct.clone();
        display.object.status_tint = [0.; 3];
        // This row passed can_reuse_resting_draw even if its previous
        // publication was the actor's final moving tick.
        #[cfg(feature = "game_client")]
        {
            display.resting = true;
        }
        self.direct_host_drawables.push(display);
        self.objects.push(reused);
    }

    /// A hidden wreck can still supply a pose or a fog ghost. Record those
    /// before deciding whether there is an object row to publish.
    fn prepare_row<'a>(
        &mut self,
        logic: &GameLogic,
        input: ObjectInput<'a>,
        colors: DrawColors,
        enhanced: bool,
    ) -> Option<SceneRow<'a>> {
        let obj = input.obj;
        let is_infantry = obj.is_kind_of(KindOf::Infantry);
        if let Some(pose) = object_pose(obj, enhanced, is_infantry) {
            self.object_poses.insert(obj.id, pose);
        }
        if input.hidden_dead && !input.remembers_ghost {
            return None;
        }
        let draw_identity = logic.live_draw_playback_identity(obj);
        if input.remembers_ghost {
            let scale = obj.display.appearance.drawable_instance_scale;
            let chart_only =
                input.fow_visibility.fully_obscures_drawable() && logic.needs_landmark_capture(obj);
            let ghost = |identity| HostGhostScaleSource {
                identity,
                asset_scale: scale,
                chart_only,
                instance_scale: scale,
            };
            if input.hidden_dead {
                self.native_ghost_scale_sources
                    .insert(obj.id, ghost(draw_identity));
                return None;
            }
            self.native_ghost_scale_sources
                .insert(obj.id, ghost(draw_identity.clone()));
        }
        Some(SceneRow {
            input,
            colors,
            is_infantry,
            draw_identity,
        })
    }
}

struct SceneRow<'a> {
    input: ObjectInput<'a>,
    colors: DrawColors,
    is_infantry: bool,
    draw_identity: crate::assets::LiveDrawPlaybackIdentity,
}

/// Only a full projection needs these lookups. Each cache lives for one
/// viewer and one roster walk, including the borrowed template names.
struct Projection<'a> {
    logic: &'a GameLogic,
    viewer: Viewer,
    application_assets: Option<&'a std::sync::Mutex<crate::assets::AssetManager>>,
    enhanced: bool,
    weapon_ready_time_seconds: f32,
    beacon_templates: game_engine::common::fast_hash::FxHashMap<
        u32,
        Option<&'a crate::game_logic::ThingTemplate>,
    >,
    templates: game_engine::common::fast_hash::FxHashMap<&'a str, FrameTemplate<'a>>,
    fallback_draw_models: FallbackDrawModels<'a>,
    dock_joints: Vec<(Vec3, u8)>,
    rider_change_rosters: RiderChangeRosters,
    shadows: ShadowSources,
}

pub(super) fn freeze(
    logic: &mut GameLogic,
    viewer: Viewer,
    application_assets: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
    storage: super::super::render_worker::SnapshotStorage,
    previous: Option<&PresentationFrame>,
) -> Scene {
    let mut lists = std::mem::take(&mut logic.work.snapshot_cache.snapshot_lists);
    let FrameInputs {
        rows,
        fow_grid,
        ghost_capacity,
        disabled_only_underpowered,
        all_ownerless,
        superweapon_candidates,
        emoticon_candidates,
    } = freeze_object_inputs(
        logic,
        viewer.local_player_id,
        viewer.local_team,
        viewer.fow_shell_bypass,
    );
    let mut scene = Scene {
        objects: storage.objects,
        direct_host_drawables: storage.drawables,
        native_ghost_scale_sources: std::collections::HashMap::with_capacity(ghost_capacity),
        // Ordinary yaw does not need a matrix.
        object_poses: std::collections::HashMap::new(),
        fow_grid,
        disabled_only_underpowered,
        all_ownerless,
        superweapon_candidates,
        emoticon_candidates,
    };
    debug_assert!(scene.objects.is_empty() && scene.direct_host_drawables.is_empty());
    scene.objects.reserve(rows.len());
    scene.direct_host_drawables.reserve(rows.len());
    let player_colors = freeze_player_colors(logic, viewer.is_night);
    let mut projection = Projection {
        logic,
        viewer,
        application_assets,
        enhanced: logic.rules.motion_rules.enhanced(),
        weapon_ready_time_seconds: logic.timing.frame as f32 / 30.0,
        beacon_templates: Default::default(),
        templates: Default::default(),
        fallback_draw_models: Default::default(),
        dock_joints: Vec::new(),
        rider_change_rosters: RiderChangeRosters::default(),
        shadows: ShadowSources::default(),
    };
    let mut read_power = logic.presentation_power_reader();
    let mut prior_objects = previous.map_or(&[][..], |frame| frame.objects.as_slice());
    let mut prior_drawables =
        previous.map_or(&[][..], |frame| frame.poses.direct_host_drawables.as_slice());
    for input in rows {
        let colors = DrawColors::for_object(input.obj, &player_colors);
        if let Some(direct) = input.resting_drawable(logic, &colors, &mut prior_drawables) {
            scene.retain_resting(direct, &mut lists);
            continue;
        }
        let Some(row) = scene.prepare_row(logic, input, colors, projection.enhanced) else {
            continue;
        };
        let obj = row.input.obj;
        let prior = previous_row(&mut prior_objects, obj.id, |row| row.id);
        let powers = read_power(
            obj,
            &obj.get_template().powers.special_power_modules,
            prior.map(|row| &row.special_power.module_states),
        );
        projection.publish_row(&mut scene, row, prior, powers, &mut lists);
    }
    lists.finish(scene.objects.len());
    drop(read_power);
    drop(projection);
    logic.work.snapshot_cache.snapshot_lists = lists;
    scene
}

impl RenderOrders {
    fn observe(logic: &GameLogic, obj: &Object, canonical: Option<&Object>) -> Self {
        Self {
            is_surrendered: obj.orders.is_surrendered,
            is_deployed: obj.status.deployed,
            hacking_packing_or_unpacking: logic.economy.income.hacker_income.is_hacking(obj.id),
            repulsor: obj.status.repulsor,
            is_panicking: obj.orders.is_panicking,
            move_destination: canonical.and_then(|object| object.movement.target_position),
            target_location: obj.targeting.target_location,
            guard_target: obj.active_guard_target(),
            using_ability: obj.status.using_ability,
            airborne_target: obj.status.airborne_target,
            ai_state_ordinal: obj.ai_state().to_ordinal(),
            attack_target: canonical.and_then(|object| object.targeting.target),
            guard_position: obj.active_guard_position(),
            force_attack: obj.targeting.force_attack,
            ai_attitude: obj.orders.ai_attitude,
            guard_radius: obj.orders.guard_radius,
        }
    }
}

impl RenderExplosives {
    fn observe(obj: &Object, logic_frame: u32) -> Self {
        let (bomb_type, bomb_timer_seconds) = freeze_sticky_bomb_overlay(obj, logic_frame);
        Self {
            remote_charge_planter: obj.remote_charge_planter(),
            is_carbomb: obj.status.is_carbomb,
            bomb_type,
            bomb_timer_seconds,
            demo_suicided_detonating: obj.life.demise.demo_suicided_detonating,
            has_mine: obj.effects.mine_data.is_some(),
        }
    }
}

impl RenderCapture {
    fn observe(logic: &GameLogic, obj: &Object) -> Self {
        let template = obj.get_template();
        let captured = obj.has_captured_model_condition() || obj.is_private_captured();
        let capture_power_ready = template
            .capture
            .power
            .special_power_type()
            .is_some_and(|power| logic.is_special_power_ready_for(obj.id, &power));
        let hacker_disable_capable = template
            .powers
            .hacker_disable_building
            .as_ref()
            .is_some_and(|metadata| metadata.is_hacker_command());
        let hacker_disable_ready = template.powers.hacker_disable_building.is_some()
            && logic.is_hacker_disable_building_ready(obj.id);
        let authors_hijacked =
            template.authors_behavior_module("ConvertToHijackedVehicleCrateCollide");
        Self {
            captured,
            capturable: template.capture.capturable,
            immune_to_capture: template.capture.immune_to_capture,
            capture_garrisonable: template.transport.garrison_contain_max.is_some(),
            authors_hijacked_vehicle_crate_collide: authors_hijacked,
            capture_power: template.capture.power,
            capture_power_ready,
            hacker_disable_building_capable: hacker_disable_capable,
            hacker_disable_building_ready: hacker_disable_ready,
            reject_unmanned: obj.is_kind_of(KindOf::RejectUnmanned),
            hijacked: obj.status.hijacked,
        }
    }
}

impl RenderPowerPlant {
    fn observe(logic: &GameLogic, obj: &Object) -> Self {
        let power_plant_rods = logic
            .host_objects()
            .power_plant_rods(obj.id)
            .unwrap_or_default();
        Self {
            provided: obj.work.production.power_provided,
            consumed: obj.work.production.power_consumed,
            overcharge_enabled: obj.work.production.overcharge_enabled,
            can_toggle_overcharge: obj.get_template().supports_overcharge(),
            rods_extended: power_plant_rods.extended,
            rods_done_frame: power_plant_rods.done_frame,
        }
    }
}

impl RenderSupply {
    fn observe(obj: &Object) -> Self {
        let template = obj.get_template();
        let authored_carried_boxes = template
            .docking
            .supply_truck_metadata
            .map(|_| obj.carried_supply_boxes());
        Self {
            stored_supplies: obj.work.stored_resources.supplies,
            authored_warehouse_boxes: obj.warehouse_boxes(),
            authored_carried_boxes,
            drawable_supply_boxes: obj.work.supply.drawable_boxes,
            drawable_supply_max_boxes: obj.work.supply.drawable_max_boxes,
            dock_kind: template.docking.dock_kind,
        }
    }
}

impl RenderSelection {
    fn observe(logic: &GameLogic, obj: &Object) -> Self {
        let (is_crate, is_salvage_crate) = logic.presentation_crate_flags(obj);
        Self {
            unattackable: obj.is_kind_of(KindOf::Unattackable),
            is_force_attackable: obj.is_kind_of(KindOf::ForceAttackable),
            is_crate,
            is_salvage_crate,
            is_faction_structure: obj.is_faction_structure(),
            flash_remaining: obj.display.appearance.selection_flash.remaining,
            flash_color: obj.display.appearance.selection_flash.color,
            idle_worker_removed: obj.status.death.idle_worker_removed,
            unselectable: obj.status.unselectable,
            selectable: obj.core.selectable,
            always_selectable: obj.is_kind_of(KindOf::AlwaysSelectable),
        }
    }
}

impl RenderExperience {
    fn observe(logic: &GameLogic, obj: &Object, ground_height: f32) -> Self {
        Self {
            veterancy: PresentationVeterancy::from_host(obj.veterancy.experience.level),
            pilot_promotion_source_owner: logic.pilot_promotion_source_owner(obj),
            pilot_promotion_target_owner: logic.pilot_promotion_target_owner(obj, ground_height),
            points: obj.veterancy.experience.current.max(0.0),
        }
    }
}

impl RenderBounds {
    fn observe(obj: &Object, is_structure: bool) -> (Self, Vec3) {
        let geom = obj.geometry_info();
        let (health_box_position, health_box_z_offset) = obj.health_box_anchor();
        let pick_box_half_extents = (is_structure
            && geom.authored
            && matches!(geom.geom_type, crate::game_logic::HostGeometryType::Box)
            && geom.major_radius > 0.
            && geom.minor_radius > 0.)
            .then_some([geom.major_radius, geom.minor_radius]);
        let max_height_above_position = if geom.authored {
            geom.max_height_above_position()
        } else {
            0.0
        };
        let health_box_width = obj.get_health_box_dimensions().1;
        (
            Self {
                selection_radius: obj.display.selection_radius.max(5.0),
                pick_box_half_extents,
                health_box_width,
                health_box_z_offset,
                max_height_above_position,
            },
            health_box_position,
        )
    }
}

impl RenderVision {
    fn observe(input: &ObjectInput<'_>) -> Self {
        let obj = input.obj;
        Self {
            safe_occlusion_frame: obj.display.appearance.safe_occlusion_frame,
            fow_visibility: input.fow_visibility,
            drawable_shroud: input.drawable_shroud,
            radar_active: obj.sensors.vision.radar_extension.is_active(),
            radar_extend_complete: obj.sensors.vision.radar_extension.is_complete(),
            battle_plan_sight_scalar_applied: obj
                .armament
                .upgrades
                .battle_plan_sight_scalar_applied,
            vision_spied_mask: obj.sensors.concealment.vision_spies.mask(),
            vision_range: obj.sensors.vision.vision_range,
            shroud_clearing_range: obj.sensors.vision.shroud_clearing_range,
        }
    }
}

impl RenderDisables {
    fn observe(obj: &Object) -> Self {
        let flags = &obj.status.disabled;
        Self {
            emp: flags.emp,
            paralyzed: flags.paralyzed,
            underpowered: flags.underpowered,
            hacked: flags.hacked,
            unmanned: flags.unmanned,
            held: flags.held,
            freefall: flags.freefall,
            default: flags.default,
            script_underpowered: flags.script_underpowered,
            script_disabled: flags.script_disabled,
            disabled: obj.is_disabled(),
            subdued: flags.subdued,
        }
    }
}

impl RenderMotion {
    fn observe(
        obj: &Object,
        velocity: Vec3,
        local_lean: [f32; 2],
        moving: bool,
        enhanced: bool,
    ) -> Self {
        let float_update = obj.display.collapse.float_update.as_ref();
        let (topple_dir_x, topple_dir_y) = obj.presentation_topple_dir();
        Self {
            crusher_level: obj.motion.collision.crusher_level,
            crushable_level: obj.motion.collision.crushable_level,
            buoyancy: RenderBuoyancy {
                yaw: float_update.map_or(0.0, |f| f.yaw),
                pitch: float_update.map_or(0.0, |f| f.pitch),
                enabled: float_update.is_some_and(|f| f.enabled),
                sink_since: obj.presentation_slow_death_began(),
                sink_until: obj.presentation_removal_frame(),
            },
            collapse: RenderCollapse {
                local_lean,
                lean_radians: obj.presentation_topple_lean_radians(),
                ash: obj.presentation_ash(),
                dir_x: topple_dir_x,
                dir_y: topple_dir_y,
                jet_slow_death_active: obj.life.demise.jet_slow_death.is_some(),
            },
            shock: RenderShock {
                was_airborne: obj.motion.shock.was_airborne,
                allow_bounce: obj.motion.shock.allow_bounce,
                grounded_once: obj.motion.shock.grounded_once,
                stun_frames: obj.motion.shock.stun_frames,
            },
            velocity,
            moving,
            parachuting: obj.is_parachuting(),
            parachute_open: obj.is_parachute_open(),
            prone: obj.display.appearance.prone_timer > 0.0,
            formation_id: obj.motion.navigation.formation_id,
            formation_offset: obj.motion.navigation.formation_offset,
            move_max_speed: obj.movement.max_speed,
            stride_from_speed: enhanced,
            stride_speed: enhanced.then(|| obj.observed_stride_speed()).flatten(),
            path_len: obj.movement.path.len().min(u16::MAX as usize) as u16,
            path_index: obj
                .movement
                .path
                .cursor_ordinal(&obj.movement.path_cursor)
                .min(u16::MAX as usize) as u16,
            moving_backwards: obj.motion.locomotor.moving_backwards,
            anim_steer_turn: obj
                .display
                .collapse
                .animation_steering
                .as_ref()
                .map_or(0, |s| s.current_turn_anim as u8),
        }
    }
}

impl RenderWeaponSet {
    fn observe(obj: &Object) -> Self {
        let secondary = obj.armament.secondary_weapon.as_deref();
        Self {
            armed_riders_upgrade_weapon_set: obj.transit.passengers.armed_riders_upgrade_weapon_set,
            player_upgrade: obj.test_weapon_condition(3),
            weapon_crate_upgrade: obj.weapon_crate_upgrade(),
            armor_crate_upgrade: obj.armament.upgrades.armor_crate_upgrade,
            carbomb: obj.test_weapon_condition(7),
            authors_carbomb_weapon_set: obj.authors_carbomb_weapon_set(),
            has_secondary_weapon: secondary.is_some(),
            secondary_weapon_range: secondary.map_or(0.0, |w| w.range),
            secondary_weapon_damage: secondary.map_or(0.0, |w| w.damage),
        }
    }
}

impl RenderTurret {
    fn observe(obj: &Object) -> Self {
        let primary = &obj.turrets.turret_ai;
        let alt = obj.turrets.alt_turret_ai.as_ref();
        Self {
            angle_deg: primary.turret_angle_deg,
            pitch_deg: primary.turret_pitch_deg,
            alt_turret_angle_deg: alt.map_or(0.0, |t| t.turret_angle_deg),
            alt_turret_pitch_deg: alt.map_or(0.0, |t| t.turret_pitch_deg),
            idle_scanning: primary.turret_idle_scanning,
            holding: primary.turret_holding,
        }
    }
}

impl RenderCombatBonuses {
    fn observe(obj: &Object) -> Self {
        let bonuses = &obj.armament.bonuses;
        let discharge = &obj.armament.discharge;
        Self {
            frenzy_until_frame: bonuses.frenzy_until_frame,
            continuous_fire_consecutive: obj
                .armament
                .firing
                .consecutive_shots_at_target
                .min(u16::MAX as u32) as u16,
            continuous_fire_coast_until_frame: discharge.continuous_fire_coast_until_frame,
            enthusiastic: bonuses.enthusiastic,
            subliminal: bonuses.subliminal,
            horde: bonuses.horde,
            nationalism: bonuses.nationalism,
            frenzy: bonuses.frenzy,
            frenzy_level: bonuses.frenzy_level,
            battle_plan_bombardment: bonuses.battle_plan_bombardment,
            battle_plan_hold_the_line: bonuses.battle_plan_hold_the_line,
            battle_plan_search_and_destroy: bonuses.battle_plan_search_and_destroy,
            continuous_fire_level: discharge.continuous_fire_level,
            faerie_fire_until_frame: obj.condition.damage.faerie_fire_until_frame,
        }
    }
}

impl RenderWeapon {
    fn observe(
        obj: &Object,
        canonical: Option<&Object>,
        logic: &GameLogic,
        ready_time_seconds: f32,
        pose: &live_draw_source::DrawPose,
    ) -> Self {
        let weapon = obj.armament.weapon.as_ref();
        let ammo = canonical
            .and_then(|actor| actor.armament.weapon.as_ref())
            .and_then(|w| w.ammo)
            .or_else(|| weapon.and_then(|w| w.ammo))
            .unwrap_or(u32::MAX);
        let (ammo_pip_total, ammo_pip_full) = obj.get_ammo_pip_showing_info().unwrap_or_default();
        Self {
            set: RenderWeaponSet::observe(obj),
            turret: RenderTurret::observe(obj),
            bonuses: RenderCombatBonuses::observe(obj),
            attacking: pose.attacking,
            is_firing_weapon: obj.status.weapon.firing,
            ready_percent: obj.get_most_percent_ready_to_fire_any_weapon(
                ready_time_seconds,
                &logic.rules.combat_rules.solo_weapon_bonus_set,
            ),
            has_flame_weapon: carries_flame_weapon(logic, obj),
            is_aiming_weapon: pose.aiming,
            weapons_jammed: obj.status.weapon.jammed,
            present: weapon.is_some(),
            range: weapon.map_or(0.0, |w| w.range),
            damage: weapon.map_or(0.0, |w| w.damage),
            min_range: weapon.map_or(0.0, |w| w.min_range),
            reload_time: weapon.map_or(0.0, |w| w.reload_time),
            ammo,
            projectile_clip_statuses: projectile_clips(canonical),
            ammo_pip_total,
            ammo_pip_full,
            can_target_air: weapon.is_some_and(|w| w.can_target_air),
            can_target_ground: weapon.is_none_or(|w| w.can_target_ground),
            projectile_speed: weapon.map_or(0.0, |w| w.projectile_speed),
            armed: obj.transit.passengers.armed_riders_upgrade_weapon_set
                || (!obj.transit.occupants.is_empty()
                    && obj.transit.passengers.passengers_allowed_to_fire),
            active_weapon_slot: obj.armament.firing.active_weapon_slot,
            fire_status: obj.armament.firing.weapon_fire_status as u8,
        }
    }
}

impl PresentationProductionItem {
    pub fn from_host_item(item: &ProductionItem) -> Self {
        Self::observe(None, item).into_owned()
    }

    fn observe<'p>(prior: Option<&'p Self>, item: &ProductionItem) -> Cow<'p, Self> {
        let ratio = if item.total_time <= 0.0 {
            1.0
        } else {
            (item.progress / item.total_time).clamp(0.0, 1.0)
        };
        observe_component!(prior, |old| {
            runtime_entry_identity: item.runtime_entry_identity,
            template_name: item.template_name.clone() => old.template_name == item.template_name,
            progress: item.progress,
            total_time: item.total_time,
            cost_supplies: item.cost.supplies,
            is_upgrade: item.is_upgrade(),
            progress_ratio: ratio,
        })
    }

    /// Unchanged queues borrow their frame storage. On the first new order
    /// materialize the matching prefix once and append the remainder directly.
    fn observe_queue<'p>(prior: Option<&'p [Self]>, queue: &[ProductionItem]) -> Cow<'p, [Self]> {
        let Some(previous) = prior.filter(|old| old.len() == queue.len()) else {
            return Cow::Owned(queue.iter().map(Self::from_host_item).collect());
        };
        for (index, (old, item)) in previous.iter().zip(queue).enumerate() {
            if let Cow::Owned(entry) = Self::observe(Some(old), item) {
                let mut entries = Vec::with_capacity(queue.len());
                entries.extend_from_slice(&previous[..index]);
                entries.push(entry);
                entries.extend(queue[index + 1..].iter().map(Self::from_host_item));
                return Cow::Owned(entries);
            }
        }
        Cow::Borrowed(previous)
    }
}

impl RenderProduction {
    fn observe<'p>(
        prior: Option<&'p Self>,
        obj: &Object,
        body: &Object,
        operational: bool,
        _logic: &GameLogic,
    ) -> Cow<'p, Self> {
        let building_data = obj.work.building_data.as_ref();
        let queue = PresentationProductionItem::observe_queue(
            prior.map(|row| row.queue.as_slice()),
            building_data.map_or(&[][..], |b| b.production_queue.as_slice()),
        );
        #[cfg(gpui_menu_native)]
        let has_orders = !queue.is_empty();
        let can_produce = building_data.is_some()
            && !body.status.under_construction
            && body.work.construction.percent >= 1.0
            && operational;
        observe_component!(prior, |old| {
            building_type: building_data.map(|b| PresentationBuildingType::from_host(b.building_type)),
            queue: queue.into_owned() => matches!(queue, Cow::Borrowed(_)),
            producer_id: obj.work.producer_id,
            #[cfg(gpui_menu_native)]
            can_repeat_production: has_orders
                && _logic.production_max_queue_entries_for_object(obj) > 1,
            #[cfg(gpui_menu_native)]
            can_reorder_production: has_orders
                && _logic.airfield_parking_capacity(obj.id).is_none(),
            paused: building_data.is_some_and(|b| b.production_paused),
            rally_point: obj.rally_point_for_exit(),
            door_phase: obj.work.production.production_doors.phases[0],
            produced_at_helipad: obj.is_kind_of(KindOf::ProducedAtHelipad),
            can_produce: can_produce,
        })
    }
}

impl RenderTransport {
    fn observe<'p>(
        prior: Option<&'p Self>,
        obj: &Object,
        containment: &Object,
        riders: &[String],
    ) -> Cow<'p, Self> {
        let transport = &obj.transit.passengers;
        let overlord_bunker_capacity = if containment.id == obj.id {
            usize::MAX
        } else {
            containment.transport_capacity()
        };
        let contain_module = &containment.thing().template.transport.contain_module;
        let contain_kind = contain_module.kind;
        let contain_module_present = contain_kind != crate::game_logic::ContainModuleKind::None;
        let contain_admission = containment.normal_enter_admission();
        observe_component!(prior, |old| {
            rider_change_allowed_templates: riders.to_owned()
                => old.rider_change_allowed_templates == riders,
            is_humvee_transport: transport.is_humvee_transport,
            is_listening_outpost_transport: transport.is_listening_outpost_transport,
            is_troop_crawler_transport: transport.is_troop_crawler_transport,
            is_helix_transport: transport.is_helix_transport,
            is_battle_bus_transport: transport.is_battle_bus_transport,
            is_technical_transport: transport.is_technical_transport,
            is_combat_cycle_transport: transport.is_combat_cycle_transport,
            is_tunnel_network: transport.is_tunnel_network,
            is_combat_chinook_transport: transport.is_combat_chinook_transport,
            max_transport: transport.max_transport,
            overlord_bunker_capacity: overlord_bunker_capacity,
            contain_module_present: contain_module_present,
            contain_module_kind: contain_kind,
            contain_admission: contain_admission,
            contain_allow_allies_inside: contain_module.allow_allies_inside,
            contain_allow_enemies_inside: contain_module.allow_enemies_inside,
            contain_allow_neutral_inside: contain_module.allow_neutral_inside,
            transport_slot_count: obj.transport_slot_count(),
            passengers_allowed_to_fire: containment.transit.passengers.passengers_allowed_to_fire,
        })
    }
}

impl RenderIndicators {
    fn observe<'p>(
        prior: Option<&'p Self>,
        logic: &GameLogic,
        obj: &Object,
        is_beacon: bool,
        supply_drop_zone: bool,
        is_structure: bool,
        is_vehicle: bool,
    ) -> Cow<'p, Self> {
        let logic_frame = logic.timing.frame;
        let beacon_caption = logic.mission.beacons.beacon_client.caption(obj.id);
        let ocl_timer_seconds = if supply_drop_zone {
            logic
                .supply_drop_zones()
                .remaining_ocl_timer_seconds(obj.id, logic_frame)
        } else {
            0
        };
        let show_healing = obj.should_show_healing_icon(logic_frame);
        let healing_icon_type = if is_structure {
            1
        } else if is_vehicle {
            2
        } else {
            0
        };
        let defector_flash = obj
            .abilities
            .interactions
            .defection_helper
            .as_ref()
            .is_some_and(|d| d.flash_this_frame || d.final_white_flash);
        observe_component!(prior, |old| {
            beacon_caption: beacon_caption.map(str::to_owned)
                => old.beacon_caption.as_deref() == beacon_caption,
            is_beacon: is_beacon,
            display_name: obj.identity.name.clone()
                => old.display_name == obj.identity.name,
            defector_flash: defector_flash,
            show_healing: show_healing,
            healing_icon_type: healing_icon_type,
            emoticon_name: obj.display.appearance.emoticon.name.clone()
                => old.emoticon_name == obj.display.appearance.emoticon.name,
            emoticon_frames_left: obj.display.appearance.emoticon.frames_left,
            ocl_timer_seconds: ocl_timer_seconds,
            cheer_timer: obj.display.appearance.cheer_timer,
            show_health_bar: obj.display.appearance.show_health_bar,
        })
    }
}

impl RenderOccupants {
    fn observe<'p>(
        prior: Option<&'p Self>,
        logic: &GameLogic,
        obj: &Object,
        canonical: Option<&Object>,
        passengers: Passengers<'_>,
    ) -> Cow<'p, Self> {
        let spawn_children = canonical.and_then(|owner| spawn_children(logic, owner));
        observe_component!(prior, |old| {
            occupant_count: passengers.displayed,
            rappeller_count: passengers.rappellers,
            garrisoned_units: passengers.visible.into_owned()
                => old.garrisoned_units.as_slice() == passengers.visible.as_ref(),
            spawn_children: spawn_children.map(Iterator::collect)
                => match (&spawn_children, &old.spawn_children) {
                    (None, None) => true,
                    (Some(ids), Some(previous)) => ids.clone().eq(previous.iter().copied()),
                    _ => false,
                },
            normal_enter_authoritative_occupant_count: Some(passengers.total),
            stealth_garrison_occupant_count: passengers.stealth,
            max_garrison: passengers.max_garrison,
            contained_by: obj.transit.contained_by,
            combat_cycle_rider: obj.transit.passengers.combat_cycle_rider,
        })
    }
}

impl RenderSpecialPower {
    fn observe<'p>(
        prior: Option<&'p Self>,
        logic: &GameLogic,
        obj: &Object,
        special_power_module_states: std::sync::Arc<
            [generals_presentation::SpecialPowerModulePresentationState],
        >,
    ) -> Cow<'p, Self> {
        let ready_power = ready_superweapon(logic, obj);
        let ready_sp_name = ready_power.map(|module| module.special_power_template.as_str());
        let ready_sp_id = ready_power.map(|module| module.special_power_template_id);
        observe_component!(prior, |old| {
            ready_template_name: ready_sp_name.map(str::to_owned)
                => old.ready_template_name.as_deref() == ready_sp_name,
            ready_template_id: ready_sp_id,
            override_destination: obj.abilities.special_powers.override_destination,
            ready: obj.abilities.powers.special_power_ready,
            module_states: special_power_module_states
                => std::sync::Arc::ptr_eq(&old.module_states, &special_power_module_states)
                    || old.module_states == special_power_module_states,
            cooldown: obj.abilities.powers.special_power_cooldown.max(0.0),
            cooldown_remaining: obj.abilities.powers.special_power_cooldown_remaining.max(0.0),
        })
    }
}

impl RenderDamage {
    fn observe<'p>(
        prior: Option<&'p Self>,
        obj: &Object,
        destroyed_for_mesh: bool,
    ) -> Cow<'p, Self> {
        let body_ord = {
            use generals_sim::object::BodyDamageType;
            let state = if destroyed_for_mesh {
                BodyDamageType::Rubble
            } else {
                obj.active_body_ledger.body_damage_state
            };
            state as u8
        };
        let death_type_name = if destroyed_for_mesh {
            obj.status.death.kind.as_name()
        } else {
            ""
        };
        let damage_fx = obj
            .life
            .death_effects
            .pending_transition_damage_fx
            .last()
            .and_then(|e| e.fx_name.as_deref());
        let bone_fx = obj
            .condition
            .damage
            .bone_fx_damage
            .as_ref()
            .and_then(|b| b.last_fx.as_deref());
        let death_fx = obj.life.death_effects.pending_death_fx.as_deref();
        let last_damage_source_host = obj
            .condition
            .damage
            .last_damage_source
            .map(|id| id.0)
            .unwrap_or(0);
        observe_component!(prior, |old| {
            body_damage_state: body_ord,
            damage_fx_name: damage_fx.map(str::to_owned)
                => old.damage_fx_name.as_deref() == damage_fx,
            bone_fx_name: bone_fx.map(str::to_owned)
                => old.bone_fx_name.as_deref() == bone_fx,
            poison_tinted: obj.is_poison_tinted(),
            death_fx_name: death_fx.map(str::to_owned)
                => old.death_fx_name.as_deref() == death_fx,
            death_type_name: death_type_name.to_owned()
                => old.death_type_name.as_str() == death_type_name,
            second_life: obj.armament.upgrades.armor_set_second_life,
            front_crushed: obj.active_body_ledger.front_crushed,
            back_crushed: obj.active_body_ledger.back_crushed,
            last_damage_source_host: last_damage_source_host,
            gaining_subdual: obj.active_body_ledger.subdual_damage > 0.0,
        })
    }
}

impl RenderConstruction {
    fn observe<'p>(prior: Option<&'p Self>, obj: &Object, body: &Object) -> Cow<'p, Self> {
        let rebuild = &obj.life.rebuild_hole;
        let target = obj.work.dozer_tasks.requests[0].target;
        observe_component!(prior, |old| {
            under_construction: body.status.under_construction,
            is_dozer_task_pending: target.is_some(),
            dozer_build_target: target,
            construction_percent: body.work.construction.percent.clamp(0.0, 1.0),
            sold: obj.status.sold,
            script_unsellable: obj.core.script_unsellable,
            is_rebuild_hole: rebuild.present,
            rebuild_template_name: rebuild.template_name.clone().unwrap_or_default()
                => old.rebuild_template_name == rebuild.template_name.as_deref().unwrap_or(""),
            rebuild_ready_frame: rebuild.ready_frame,
            rebuild_spawner_id: rebuild.spawner_id,
            rebuild_worker_id: rebuild.worker_id,
            rebuild_reconstructing_id: rebuild.reconstructing_id,
            reconstructing: obj.status.reconstructing,
        })
    }
}

impl RenderCommands {
    fn observe<'p>(
        prior: Option<&'p Self>,
        obj: &Object,
        facts: &FrameTemplate<'_>,
    ) -> Cow<'p, Self> {
        let template = obj.get_template();
        let command_set_override_ref = obj.orders.command_set_override.as_deref().unwrap_or("");
        let command_set_name_ref = if command_set_override_ref.is_empty() {
            facts.command_set_name()
        } else {
            command_set_override_ref
        };
        observe_component!(prior, |old| {
            object_type: PresentationObjectType::from_host(obj.identity.object_type),
            upgrade_cameo_names: template.construction.upgrade_cameo_names.clone()
                => old.upgrade_cameo_names == template.construction.upgrade_cameo_names,
            single_use_command_used: obj.core.single_use_command_used,
            command_set_override: command_set_override_ref.to_owned()
                => old.command_set_override.as_str() == command_set_override_ref,
            command_set_name: command_set_name_ref.to_owned()
                => old.command_set_name.as_str() == command_set_name_ref,
        })
    }
}

impl RenderStealth {
    fn observe<'p>(prior: Option<&'p Self>, obj: &Object) -> Cow<'p, Self> {
        let effectively_stealthed = obj.is_effectively_stealthed();
        let can_disguise_as_team = freeze_direct_can_disguise_as_team(obj);
        let friendly_stealth_opacity = freeze_friendly_stealth_opacity(obj);
        let friendly_stealth_opacity_max = obj.stealth_friendly_opacity_max();
        let disguise_transition_opacity = if obj.status.disguise.frames > 0 {
            obj.status.disguise.opacity
        } else {
            1.0
        };
        observe_component!(prior, |old| {
            undetected_defector: obj.is_undetected_defector(),
            masked: obj.status.masked,
            ignoring_stealth: obj.status.weapon.ignoring_stealth,
            stealthed: obj.status.stealthed,
            detected: obj.status.detected,
            effectively_stealthed: effectively_stealthed,
            can_disguise_as_team: can_disguise_as_team,
            friendly_stealth_opacity: friendly_stealth_opacity,
            friendly_stealth_opacity_max: friendly_stealth_opacity_max,
            camo_stealth_look: obj.display.appearance.camo_stealth_look,
            disguise_as_template: obj.sensors.disguise.shown_template.clone()
                => old.disguise_as_template == obj.sensors.disguise.shown_template,
            disguise_as_team: obj.sensors.disguise.shown_team,
            disguised: obj.status.disguised,
            disguise_transition_opacity: disguise_transition_opacity,
            detection_range: obj.sensors.detector.range.max(0.0),
            detection_rate_frames: obj.sensors.detector.rate_frames,
            innate_stealth: obj.sensors.concealment.innate_stealth,
            camo_friendly_opacity: obj.display.appearance.camo_friendly_opacity,
            is_detector: obj.sensors.detector.enabled,
        })
    }
}

impl RenderVisual {
    fn observe<'p>(
        prior: Option<&'p Self>,
        row: SceneRow<'_>,
        draw_models: std::sync::Arc<[crate::assets::AuthoredDrawModel]>,
        model_condition_bits: u128,
        shadow: RenderShadow,
        team_color: [f32; 4],
        explicit_opacity: f32,
    ) -> Cow<'p, Self> {
        let obj = row.input.obj;
        let draw_identity = row.draw_identity;
        let template = obj.get_template();
        let appearance = &obj.display.appearance;
        let model_key_ref = draw_models.first().map(|model| model.model_key.as_str());
        let user_1 = (obj.model_condition_bits
            & (1u128 << crate::game_logic::host_enum_table_residual::user_1_model_bit()))
            != 0;
        let user_2 = (obj.model_condition_bits
            & (1u128 << crate::game_logic::host_enum_table_residual::user_2_model_bit()))
            != 0;
        let enemy_near = obj.shows_enemy_near();
        observe_component!(prior, |old| {
            receiving_draw_models: template.receiving_draw_models()
                => old.receiving_draw_models.as_deref() == template.receiving_draw_models_ref(),
            draw_playback_identity: Some(draw_identity)
                => old.draw_playback_identity.as_ref().is_some_and(|id| {
                    id == &draw_identity && id.native_pose() == draw_identity.native_pose()
                }),
            #[cfg(feature = "game_client")]
            native_emp_update: obj.has_native_emp_update(),
            object_weather: appearance.object_weather,
            object_time: appearance.object_time,
            team_color: team_color,
            model_condition_bits: model_condition_bits,
            user_1: user_1,
            user_2: user_2,
            enemy_near: enemy_near,
            sub_object_visibility: appearance.sub_object_visibility.clone()
                => old.sub_object_visibility == appearance.sub_object_visibility,
            model_key: model_key_ref.map(str::to_owned)
                => old.model_key.as_deref() == model_key_ref,
            draw_models: draw_models,
            mesh_scale: appearance.drawable_instance_scale,
            engine_bridged: false,
            shadow: shadow,
            decal: RenderTerrainDecal {
                kind: appearance.terrain_decal.decal_type,
                size: appearance.terrain_decal.size,
                opacity: obj.presentation_terrain_decal_opacity(),
            },
            opacity: RenderOpacity {
                fade_mode: appearance.drawable_fade_mode,
                fade_start_frame: appearance.drawable_fade_start_frame,
                fade_frames: appearance.drawable_fade_frames,
                explicit_opacity,
                camo_heat_vision_opacity: obj.pending_second_material_pass().unwrap_or(0.0),
            },
        })
    }
}

impl<'a> Projection<'a> {
    fn is_beacon(&mut self, actor: &Object) -> bool {
        let logic = self.logic;
        let Some(owner) = actor.owner_player_id else {
            return false;
        };
        let template = *self
            .beacon_templates
            .entry(owner)
            .or_insert_with(|| crate::command_executor::host_beacon_template(logic, owner));
        template.is_some_and(|template| actor.get_template().is_equivalent_to(template))
    }

    fn publish_row(
        &mut self,
        scene: &mut Scene,
        row: SceneRow<'a>,
        prior: Option<&RenderableObject>,
        special_power_module_states: std::sync::Arc<
            [generals_presentation::SpecialPowerModulePresentationState],
        >,
        lists: &mut kind_facts::SnapshotLists,
    ) {
        let logic = self.logic;
        let logic_frame = logic.timing.frame;
        let enhanced = self.enhanced;
        let local_player_id = self.viewer.local_player_id;
        let local_team = self.viewer.local_team;
        let input = &row.input;
        let indicator = row.colors.indicator;
        let is_infantry = row.is_infantry;
        let obj = input.obj;
        let is_structure = obj.is_kind_of(KindOf::Structure);
        let is_vehicle = obj.is_kind_of(KindOf::Vehicle);
        let is_aircraft = obj.is_kind_of(KindOf::Aircraft);
        let is_unit = is_infantry || is_vehicle || is_aircraft;
        // One ordinary lookup serves the snapshot. Keep its reset mask and
        // the existing per-field fallbacks for linked teardown objects.
        let canonical = logic.host_object(obj.id);
        let body = canonical.unwrap_or(obj);
        let is_beacon = canonical.is_some_and(|actor| self.is_beacon(actor));
        let auth_health = body.active_body_ledger.health.current;
        let passengers = Passengers::observe(logic, obj, canonical, local_player_id);
        let destroyed_for_mesh = obj.status.destroyed || auth_health <= 0.01;
        let pose = live_draw_source::observe_pose(obj, logic_frame);
        let model_condition_bits = pose.mesh_bits(enhanced);
        let draw_models = resolve_draw_models(
            obj,
            model_condition_bits,
            self.application_assets,
            &mut self.fallback_draw_models,
        );
        let name = obj.identity.template_name.as_str();
        let facts = self
            .templates
            .entry(name)
            .or_insert_with(|| FrameTemplate::resolve(logic, name));
        let is_alive = obj.is_alive();
        let computed_position = visual_position(
            obj,
            body.get_position(),
            &mut self.dock_joints,
            enhanced && is_infantry,
        );
        let (computed_orientation, computed_local_lean) =
            actor_attitude(logic, obj, enhanced, pose.actor);
        let computed_team_color = row.colors.visible_house(obj, &passengers, local_team);
        let shadow = self.shadows.sample(
            logic,
            obj,
            facts,
            computed_position,
            enhanced && is_infantry,
        );
        let world_velocity = obj.physical_velocity();
        #[cfg(feature = "game_client")]
        let computed_surface_contact = surface_contact(
            logic,
            obj,
            is_aircraft,
            is_structure,
            model_condition_bits,
            world_velocity,
        );
        let explicit_opacity = if enhanced && obj.life.slow_death.is_some() && is_infantry {
            obj.display.appearance.drawable_explicit_opacity * obj.sinking_body_opacity(logic_frame)
        } else {
            obj.display.appearance.drawable_explicit_opacity
        };
        let apparent_team = passengers.apparent_team;
        let riders = self
            .rider_change_rosters
            .allowed_templates(logic, passengers.container);
        let is_mobile = obj.is_mobile();
        let motion =
            RenderMotion::observe(obj, world_velocity, computed_local_lean, pose.moving, enhanced);
        let weapon = RenderWeapon::observe(
            obj,
            canonical,
            logic,
            self.weapon_ready_time_seconds,
            &pose,
        );
        let disables = RenderDisables::observe(obj);

        let orders = RenderOrders::observe(logic, obj, canonical);
        let explosives = RenderExplosives::observe(obj, logic_frame);
        let capture = RenderCapture::observe(logic, obj);
        let power = RenderPowerPlant::observe(logic, obj);
        let supply = RenderSupply::observe(obj);
        let selection = RenderSelection::observe(logic, obj);
        let experience = RenderExperience::observe(logic, obj, input.ground_height);
        let (bounds, health_box_position) = RenderBounds::observe(obj, is_structure);
        let vision = RenderVision::observe(input);
        let terrain = RenderTerrainContact {
            over_water: obj.motion.surface.over_water,
            cell_is_cliff: obj.motion.surface.cell_is_cliff,
            cell_is_underwater: obj.motion.surface.cell_is_underwater,
            ground_height: input.ground_height,
            ground_height_from_terrain: input.ground_height_from_terrain,
            #[cfg(feature = "game_client")]
            surface_contact: computed_surface_contact,
        };

        // Test the most frequently changing data first. Keep list comparisons
        // last so a moving unit never scans its previous path for reuse.
        let renderable = publish_object!(prior, lists, scene.objects.len(), |old| {
            id: obj.id,
            position: computed_position
                => old.position == computed_position && old.position.is_negative_bitmask() == computed_position.is_negative_bitmask(),
            orientation: computed_orientation
                => old.orientation.to_bits() == computed_orientation.to_bits(),
            health_current: auth_health,
            selected: obj.status.selected && !obj.drawable_is_effectively_hidden(),
            template_name: obj.identity.template_name.clone()
                => old.template_name == obj.identity.template_name,
            team: apparent_team,
            owner_player_id: obj.owner_player_id,
            health_max: obj.active_body_ledger.health.maximum,
            destroyed: destroyed_for_mesh,
            is_structure: is_structure,
            is_unit: is_unit,
            is_mobile: is_mobile,
            drawable_hidden: obj.display.appearance.drawable_hidden,
            motion: motion,
            weapon: weapon,
            disables: disables,
            orders: orders,
            explosives: explosives,
            capture: capture,
            power: power,
            supply: supply,
            selection: selection,
            experience: experience,
            bounds: bounds,
            vision: vision,
            terrain: terrain,
            @components
            production: RenderProduction(obj, body, is_alive && !destroyed_for_mesh, logic),
            transport: RenderTransport(obj, passengers.container, riders),
            indicators: RenderIndicators(logic, obj, is_beacon, facts.supply_drop_zone, is_structure, is_vehicle),
            occupants: RenderOccupants(logic, obj, canonical, passengers),
            special_power: RenderSpecialPower(logic, obj, special_power_module_states),
            damage: RenderDamage(obj, destroyed_for_mesh),
            construction: RenderConstruction(obj, body),
            commands: RenderCommands(obj, facts),
            stealth: RenderStealth(obj),
            visual: RenderVisual(row, draw_models, model_condition_bits, shadow, computed_team_color, explicit_opacity),
            @lists
            kind_of: lists.kinds(obj)
                => obj.thing().template.kind_of.presentation_order().eq(old.kind_of.iter().copied()),
            applied_upgrades: lists.upgrades(
                &obj.armament.upgrades.applied_upgrades,
                prior.map(|row| &row.applied_upgrades),
            )
                => kind_facts::SnapshotLists::upgrades_match(&obj.armament.upgrades.applied_upgrades, &old.applied_upgrades),
            path_waypoints: lists.path(scene.objects.len(), obj.movement.path.iter().copied())
                => kind_facts::SnapshotLists::path_matches(&old.path_waypoints, obj.movement.path.iter().copied()),
        });
        if !renderable.drawable_hidden {
            let visual_name = direct_host_visual_template_str(obj);
            let visual = if name == visual_name {
                facts
            } else {
                self.templates
                    .entry(visual_name)
                    .or_insert_with(|| FrameTemplate::resolve(logic, visual_name))
            };
            scene.direct_host_drawables.push(visual.direct_drawable(
                logic,
                obj,
                &renderable,
                visual_name,
                health_box_position,
                indicator,
            ));
        }
        scene.objects.push(renderable);
    }
}
