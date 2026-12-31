use super::*;
use crate::fow_rendering::ProjectedShroudSnapshot;
/// Explicit application service retained for the legacy late model-key lookup.
#[derive(Clone, Default)]
pub(crate) struct PresentationAssetOwner(pub(crate) Option<std::sync::Arc<std::sync::Mutex<crate::assets::AssetManager>>>);

impl std::fmt::Debug for PresentationAssetOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PresentationAssetOwner").finish_non_exhaustive()
    }
}

impl PartialEq for PresentationAssetOwner {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

/// The receiving world's bridge handle; frames compare it by owner identity
/// (like `CommandDefinitions`), never by content.
#[derive(Debug, Clone, Default)]
pub(crate) struct FrameControlBarBridge(
    pub(crate) Option<std::sync::Arc<gamelogic::control_bar::ControlBarBridge>>,
);

impl PartialEq for FrameControlBarBridge {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

/// The index belongs to precisely one version of the published rows. Keep
/// both ends for imported frames with repeated IDs: find() observes the first,
/// while audio and selection historically collected into maps (last wins).
type IdIndex = game_engine::common::fast_hash::FxHashMap<ObjectId, (usize, usize)>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
struct PublishedRows {
    rows: Vec<RenderableObject>,
    #[serde(skip)]
    index: std::sync::OnceLock<std::sync::Arc<IdIndex>>,
    #[serde(skip)]
    representatives: std::sync::OnceLock<std::sync::Arc<[usize]>>,
    /// Valid only for these exact rows. Ownership can change without
    /// changing any of the IDs or templates checked by inherit_index.
    #[serde(skip)]
    ownerless: std::sync::OnceLock<bool>,
}

/// Copies share both rows and lookups until a replay or editor mutates the list.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FrameObjects(std::sync::Arc<PublishedRows>);

impl PartialEq for FrameObjects {
    fn eq(&self, other: &Self) -> bool {
        self.0.rows == other.0.rows
    }
}

impl FrameObjects {
    pub(super) fn all_ownerless(&self) -> bool {
        *self.0.ownerless.get_or_init(|| {
            self.iter().all(|object| object.owner_player_id.is_none())
        })
    }

    pub(super) fn into_unique_rows(self) -> Option<Vec<RenderableObject>> {
        std::sync::Arc::into_inner(self.0).map(|published| published.rows)
    }

    pub(super) fn inherit_index(&self, previous: &Self) {
        let index = previous.0.index.get();
        let mut representatives = previous.0.representatives.get();
        if self.len() != previous.len() || (index.is_none() && representatives.is_none()) {
            return;
        }
        for (row, old) in self.iter().zip(previous) {
            // Incremental publication shares the payload of each unchanged row.
            // The per-frame tint outside it participates in neither lookup.
            if row.shares_payload_with(old) {
                continue;
            }
            if row.id != old.id {
                return;
            }
            representatives = representatives.filter(|_| {
                row.is_unit == old.is_unit
                    && row.is_structure == old.is_structure
                    && row.template_name == old.template_name
            });
        }
        if let Some(index) = index {
            let _ = self.0.index.set(index.clone());
        }
        if let Some(rows) = representatives {
            let _ = self.0.representatives.set(rows.clone());
        }
    }

    /// The renderer only needs one actor of each type to discover materials.
    /// Keep first occurrence order so capped admission stays deterministic.
    pub(crate) fn model_representatives(&self) -> &[usize] {
        self.0.representatives.get_or_init(|| {
            let mut seen = game_engine::common::fast_hash::FxHashMap::default();
            self.iter().enumerate().filter_map(|(i, row)| {
                ((row.is_unit || row.is_structure)
                    && seen.insert(row.template_name.as_str(), ()).is_none()).then_some(i)
            }).collect()
        })
    }

    fn index_by_id(&self) -> &IdIndex {
        self.0.index.get_or_init(|| {
            let mut index = IdIndex::with_capacity_and_hasher(self.len(), Default::default());
            for (i, row) in self.iter().enumerate() {
                index.entry(row.id).or_insert((i, i)).1 = i;
            }
            std::sync::Arc::new(index)
        })
    }

    /// A missile retained in the drawable roster already has a mesh owner.
    /// Reuse the roster index when available. On cold frames, index only the
    /// few flying IDs instead of building a lookup for the whole battle.
    pub(super) fn filter_standalone_projectiles(
        &self,
        mut inputs: Vec<ProjectileRenderInput>,
    ) -> Vec<ProjectileRenderInput> {
        if let Some(index) = self.0.index.get() {
            inputs.retain(|input| input.driver == ProjectileDriver::Legacy || !index.contains_key(&input.id));
        } else if !inputs.is_empty() {
            let mut standalone: game_engine::common::fast_hash::FxHashSet<_> =
                inputs.iter().filter(|input| input.driver == ProjectileDriver::Host).map(|input| input.id).collect();
            for object in self {
                standalone.remove(&object.id);
                if standalone.is_empty() { break; }
            }
            inputs.retain(|input| input.driver == ProjectileDriver::Legacy || standalone.contains(&input.id));
        }
        inputs
    }

    pub fn by_id(&self, id: ObjectId) -> Option<&RenderableObject> {
        self.index_by_id().get(&id).map(|&(first, _)| &self[first])
    }

    pub(super) fn last_by_id(&self, id: ObjectId) -> Option<&RenderableObject> {
        self.index_by_id().get(&id).map(|&(_, last)| &self[last])
    }

    /// Selection lists retain player order and repetitions. Imported duplicate
    /// IDs resolve to the last row *before* eligibility is checked. Only when
    /// no listed row qualifies do the individual selection flags take over.
    pub(super) fn selected_for_ui<'a>(
        &'a self,
        ids: &'a [ObjectId],
    ) -> impl Iterator<Item = &'a RenderableObject> {
        // Restriction snapshots often see just one unit on a cold frame.
        // Avoid building a full roster index for that single lookup.
        let scan_once = ids.len() == 1 && self.0.index.get().is_none();
        let mut listed = ids
            .iter()
            .filter_map(move |&id| {
                let row = if scan_once {
                    self.iter().rfind(|row| row.id == id)
                } else {
                    self.last_by_id(id)
                }?;
                row.eligible_for_selection_ui().then_some(row)
            })
            .peekable();
        let fallback = if listed.peek().is_none() {
            self.as_slice()
        } else {
            &[]
        };
        listed.chain(
            fallback
                .iter()
                .filter(|o| o.selected && o.eligible_for_selection_ui()),
        )
    }

    pub(crate) fn matching(&self, id: ObjectId, mut accept: impl FnMut(&RenderableObject) -> bool) -> Option<&RenderableObject> {
        let &(first, last) = self.index_by_id().get(&id)?;
        self[first..=last].iter().find(|o| o.id == id && accept(o))
    }
}

impl std::ops::Deref for FrameObjects {
    type Target = Vec<RenderableObject>;

    fn deref(&self) -> &Self::Target {
        &self.0.rows
    }
}

impl std::ops::DerefMut for FrameObjects {
    fn deref_mut(&mut self) -> &mut Self::Target {
        let published = std::sync::Arc::make_mut(&mut self.0);
        published.index.take();
        published.representatives.take();
        published.ownerless.take();
        &mut published.rows
    }
}

impl From<Vec<RenderableObject>> for FrameObjects {
    fn from(rows: Vec<RenderableObject>) -> Self {
        Self(std::sync::Arc::new(PublishedRows { rows, ..Default::default() }))
    }
}

impl FromIterator<RenderableObject> for FrameObjects {
    fn from_iter<I: IntoIterator<Item = RenderableObject>>(iter: I) -> Self {
        Vec::from_iter(iter).into()
    }
}

impl IntoIterator for FrameObjects {
    type Item = RenderableObject;
    type IntoIter = std::vec::IntoIter<RenderableObject>;

    fn into_iter(self) -> Self::IntoIter {
        std::sync::Arc::unwrap_or_clone(self.0).rows.into_iter()
    }
}

impl<'a> IntoIterator for &'a FrameObjects {
    type Item = &'a RenderableObject;
    type IntoIter = std::slice::Iter<'a, RenderableObject>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut FrameObjects {
    type Item = &'a mut RenderableObject;
    type IntoIter = std::slice::IterMut<'a, RenderableObject>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

// UpgradeCenter shares its immutable catalog and detaches on an INI override.
#[cfg(gpui_menu_native)]
#[derive(Clone, Default, Debug)]
pub(crate) struct HudDefinitions {
    pub upgrades: game_engine::common::system::upgrade::UpgradeCenter,
    pub sciences: Option<std::sync::Arc<game_engine::common::rts::science::ScienceNameFacts>>,
}

#[cfg(gpui_menu_native)]
impl PartialEq for HudDefinitions {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.upgrades.get_all_upgrades(), other.upgrades.get_all_upgrades())
            && self.sciences.as_ref().map(std::sync::Arc::as_ptr)
                == other.sciences.as_ref().map(std::sync::Arc::as_ptr)
    }
}

#[derive(Clone)]
pub(crate) struct PresentationTemplates {
    pub count: usize,
    pub names: std::sync::Arc<Vec<String>>,
    #[cfg(gpui_menu_native)]
    pub hud: std::sync::Arc<std::collections::HashMap<String, HudTemplate>>,
}

#[cfg(gpui_menu_native)]
#[derive(Debug, PartialEq)]
pub(crate) struct HudTemplate {
    pub label: String,
    pub image: Option<String>,
    pub energy: Option<i32>,
    pub seconds: f32,
    /// Buildings to own first: one of every group.
    pub needs: Vec<Vec<String>>,
}

include!("frame_parts.rs");

#[derive(Debug, Clone, PartialEq)]
pub struct PresentationFrame {
    pub hud: HudAssets,
    pub(crate) scene: SceneSettings,
    /// Immutable receiving display scene; GPU submission never selects a live scene.
    #[cfg(feature = "game_client")]
    pub(crate) dynamic_lights: Vec<game_client::fx_list::DisplayDynamicLight>,
    pub frame: LogicFrame,
    pub(crate) audio: FrameAudio,
    pub match_info: PublishedSession,
    pub objects: FrameObjects,
    pub poses: FramePoses,
    pub local: LocalPlayerView,
    /// Full player roster frozen at snapshot time (defeat/alliance UI residual).
    pub players: Vec<PresentationPlayerInfo>,
    pub commands: SelectionCommands,
    pub indicators: HudIndicators,
    pub messages: MissionMessages,
    pub selected: Vec<ObjectId>,
    pub events: Vec<PresentationEvent>,
    pub captions: FrameCaptions,
    pub timing: FrameTimingInfo,
    pub camera: CameraDirectives,
    /// Receiving lock identity, never inferred from a coincident world position.
    pub(crate) camera_follow_object_id: Option<ObjectId>,
    pub look_toward: CameraLookToward,
    pub effects: FrameEffects,
    pub eva: EvaAnnouncements,
    pub fow_shell_bypass: bool,
    pub visibility: FrameVisibility,
    /// World/environment identity for lighting/shell/bounds/heightmap.
    /// Prefer this over live `GameLogic` during GPU collect/execute.
    pub world_env: PresentationWorldEnv,
    pub(crate) publication: std::sync::Arc<ScenePublication>,
}

include!("frame_archive.rs");

impl PresentationFrame {
    /// A synchronous client may still be drawing an earlier shell tick, but it
    /// must never look up those IDs in another match or a replacement map.
    pub(crate) fn check_live_owner(&self, logic: &crate::game_logic::GameLogic) -> Result<(), String> {
        if std::sync::Arc::ptr_eq(&self.publication.radar_owner, &logic.radar().owner_identity()) {
            Ok(())
        } else {
            Err("Cannot resolve a presentation frame against a different map owner".into())
        }
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn has_airborne_effects(&self) -> bool {
        !self.effects.nuclear_bursts.is_empty()
            || self
                .effects.airborne
                .as_ref()
                .is_some_and(|air| air.parcels().iter().any(|p| p.visible_cloud()))
    }

    /// Project frozen HUD-facing values into the shared presentation contract.
    ///
    /// This borrows the already frozen values: UI application cannot re-read simulation state, and
    /// the aggregate's flat serde field order is unchanged.
    pub fn hud_read_model(&self) -> generals_presentation::PresentationHudFrame<'_> {
        generals_presentation::PresentationHudFrame {
            total_play_time_seconds: self.match_info.total_play_time_seconds,
            local_player_id: self.local.player_id,
            local_team: self.local.team,
            players: &self.players,
            selected: &self.selected,
            local_supplies: self.local.supplies,
            local_power: self.local.power,
            local_power_produced: self.local.power_produced,
            local_power_consumed: self.local.power_consumed,
            local_color_rgb: self.local.color_rgb,
            local_is_alive: self.local.is_alive,
            local_radar_count: self.local.radar_count,
            local_radar_disabled: self.local.radar_disabled,
            radar_ui_enabled: self.indicators.radar_ui_enabled,
            radar_forced: self.indicators.radar_forced,
            superweapon_timers: &self.indicators.superweapon_timers,
            objectives: &self.messages.objectives,
            pending_popup_messages: &self.messages.pending_popup_messages,
        }
    }
}

impl PresentationFrame {
    /// Lookup snapshot FOW for an object (local player). None if not on the frame.
    pub fn fow_for_object(&self, id: ObjectId) -> Option<ObjectVisibility> {
        self.objects.by_id(id)
            .map(|o| o.vision.fow_visibility)
    }

    /// Local-player cell-grid FOW frozen on this frame (terrain / minimap).
    #[inline]
    pub fn fow_grid(&self) -> &PresentationFowGrid {
        &self.visibility.fow_grid
    }

    /// Source-shaped W3D shroud projection input frozen for this presentation
    /// frame.  This is the only shroud texture source that renderer material
    /// passes may consume.
    #[inline]
    pub fn projected_shroud(&self) -> &ProjectedShroudSnapshot {
        &self.visibility.projected_shroud
    }

    /// Projection input eligible for terrain/object shroud material passes.
    /// Shell maps and inactive/corrupt snapshots fail open exactly like the
    /// existing terrain overlay path; callers must not retain a prior texture.
    #[inline]
    pub fn terrain_projected_shroud(&self) -> Option<&ProjectedShroudSnapshot> {
        (self.terrain_fow_overlay_active() && self.visibility.projected_shroud.is_uploadable())
            .then_some(&self.visibility.projected_shroud)
    }

    /// R8 terrain FOW texture from the snapshot only (no live shroud lock).
    ///
    /// Returns `None` when the grid is inactive (fail-open: skip overlay upload)
    /// or when shell bypass already forces fully visible cells that need no darkening.
    /// Callers that always want bytes can use `fow_grid().to_r8_texture()` directly.
    pub fn terrain_fow_r8(&self) -> Option<Vec<u8>> {
        if !self.visibility.fow_grid.active {
            return None;
        }
        let r8 = self.visibility.fow_grid.to_r8_texture();
        if r8.is_empty() { None } else { Some(r8) }
    }

    /// True when terrain FOW overlay should darken from the presentation grid.
    ///
    /// Shell bypass and inactive grids are fail-open (no overlay).
    pub fn terrain_fow_overlay_active(&self) -> bool {
        self.visibility.fow_grid.active && !self.fow_shell_bypass
    }

    /// Active combat particle systems on this frame (host registry snapshot).
    pub fn active_particle_systems(&self) -> impl Iterator<Item = &PresentationParticleSystem> {
        self.effects.particle_systems.iter().filter(|p| p.active)
    }

    /// True when at least one combat particle system is registered and active.
    pub fn has_active_particles(&self) -> bool {
        self.effects.particle_systems.iter().any(|p| p.active)
    }

    /// Laser beams frozen on this frame.
    pub fn laser_beams(&self) -> &[PresentationLaserBeam] {
        &self.effects.laser_beams
    }

    /// Floating texts frozen on this frame.
    pub fn floating_texts(&self) -> &[PresentationFloatingText] {
        &self.effects.floating_texts
    }

    /// Floating texts still visible at the requested logic frame.
    pub fn active_floating_texts_at(&self, logic_frame: u32) -> Vec<&PresentationFloatingText> {
        self.effects.floating_texts
            .iter()
            .filter(|t| t.is_active_at(logic_frame))
            .collect()
    }

    /// True when at least one floating text is frozen on this frame.
    pub fn has_floating_texts(&self) -> bool {
        !self.effects.floating_texts.is_empty()
    }

    /// World animations frozen on this frame.
    pub fn world_anims(&self) -> &[PresentationWorldAnim] {
        &self.effects.world_anims
    }

    /// True when at least one world anim is frozen on this frame.
    pub fn has_world_anims(&self) -> bool {
        !self.effects.world_anims.is_empty()
    }

}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum HealthBars {
    #[default]
    Selected,
    Damaged,
    Always,
    Hover,
}

impl PresentationFrame {
    /// Mirror a click before the next command phase. Selection changes neither
    /// identity, template nor owner, so all three row indexes remain valid.
    /// Imported snapshots can have extra selected flags or repeated IDs.
    pub(crate) fn mirror_selection(
        frame: &mut std::sync::Arc<Self>,
        ids: Vec<ObjectId>,
    ) {
        use game_engine::common::fast_hash::FxHashSet;
        use std::sync::Arc;

        let many = (ids.len() > 1).then(|| ids.iter().copied().collect::<FxHashSet<_>>());
        let selected = |id| match &many {
            Some(set) => set.contains(&id),
            None => ids.first() == Some(&id),
        };
        let first_change = frame.objects.iter().position(|row| row.selected != selected(row.id));
        if let Some(first) = first_change {
            let frame = Arc::make_mut(frame);
            let rows = &mut Arc::make_mut(&mut frame.objects.0).rows;
            for row in &mut rows[first..] {
                let next = selected(row.id);
                // DerefMut detaches the full render payload from the drawable
                // and previous snapshots. Only pay for a real transition.
                if row.selected != next {
                    row.selected = next;
                }
            }
        }
        if frame.selected != ids {
            Arc::make_mut(frame).selected = ids;
        }
    }

    /// Only change the display snapshot. Never identify disguised units or
    /// concealed garrisons by their true relationship to the local player.
    pub(crate) fn apply_display_preferences(
        &mut self,
        bars: i32,
        high_contrast: bool,
        reduce_motion: bool,
    ) {
        self.scene.health_bars = match bars {
            1 => HealthBars::Damaged,
            2 => HealthBars::Always,
            3 => HealthBars::Hover,
            _ => HealthBars::Selected,
        };
        self.scene.high_contrast = high_contrast;
        if !high_contrast && !reduce_motion {
            return;
        }
        let local_player_id = self.local.player_id;
        let players = self.players.as_slice();
        let local_active_alliance = high_contrast
            .then(|| {
                players
                    .iter()
                    .find(|player| player.id == local_player_id)
                    .filter(|player| player.is_alive)
                    .map(|player| player.alliance_team)
            })
            .flatten();
        let mut last_owner: Option<(u32, Option<[f32; 4]>)> = None;
        let mut apply_to = |object: &mut RenderableObject| {
            if high_contrast
                && object.team != crate::game_logic::Team::Neutral
                && !object.stealth.disguised
                && object.occupants.stealth_garrison_occupant_count == 0
                && let Some(owner_player_id) = object.owner_player_id
            {
                let tint = if owner_player_id == local_player_id {
                    Some([0.10, 0.56, 1.0, 1.])
                } else if let Some(local_alliance) = local_active_alliance {
                    match last_owner {
                        Some((cached_id, cached_tint)) if cached_id == owner_player_id => {
                            cached_tint
                        }
                        _ => {
                            let resolved = players
                                .iter()
                                .find(|player| player.id == owner_player_id)
                                .filter(|player| player.is_alive)
                                .map(|owner| {
                                    if local_alliance >= 0
                                        && local_alliance == owner.alliance_team
                                    {
                                        [0.20, 0.90, 0.92, 1.]
                                    } else {
                                        [1., 0.48, 0.05, 1.]
                                    }
                                });
                            last_owner = Some((owner_player_id, resolved));
                            resolved
                        }
                    }
                } else {
                    None
                };
                if let Some(color) = tint && object.visual.team_color != color {
                    object.visual.team_color = color;
                }
            }
            if reduce_motion && (object.selection.flash_remaining != 0 || object.selection.flash_color.is_some()) {
                object.selection.flash_remaining = 0;
                object.selection.flash_color = None;
            }
        };
        for object in &mut self.objects {
            apply_to(object);
        }
        // A retained Drawable may outlive its gameplay row. Its own disguise
        // state must govern its tint even when an ordinary row still exists.
        for drawable in &mut self.poses.direct_host_drawables {
            apply_to(&mut drawable.object);
        }
    }
}
