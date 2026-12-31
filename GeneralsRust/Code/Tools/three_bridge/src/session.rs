//! Simulation session owned by the bridge thread: wraps `HeadlessSkirmish`
//! and `PresentationFrame` without touching any renderer or global state.

use crate::assets::{
    BridgeAssets, f32_slice_b64, i16_slice_b64, u8_slice_b64,
};
use crate::wire::{
    ClientCommand, WireBlendTileInfo, WireBridgeSegment, WireCameo, WireCameraCommands,
    WireCameraShaker, WireDrawModel, WireDrawSubObjectVis, WireDynamicLight, WireEvent,
    WireFloatingText, WireFog, WireFowGrid, WireFrame, WireGlobalLight, WireHeightmap, WireHud,
    WireLaserBeam, WireLaserSegment, WireLaserSoftEdge, WireLighting, WireObject,
    WireParticleSystem, WirePlayerInfo, WireProductionItem, WireProjectile, WireProjectileStream,
    WireRoadSegment, WireSceneLine, WireScorch, WireStatus, WireSuperweaponTimer,
    WireTerrainTextureClass, WireW3DModel, WireWaterArea, WireWaterRules, WireWorld,
    WireWorldProp,
};
use anyhow::{Result, anyhow};
use generals_main::command_system::{CommandType, GuardTarget};
use generals_sim::command::GuardMode;
use generals_main::game_logic::ObjectId;
use generals_main::parallel_harness::{HeadlessSkirmish, SharedSkirmishAssets};
use generals_main::presentation_frame::{
    CommandFrame, PresentationEvent, PresentationFrame, PresentationObjectType, PresentationPrimaryGlobalLight,
    PresentationVeterancy, UnitRenderInput,
};
use glam::Vec3;
use log::{info, warn};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

pub struct SharedBridgeState {
    pub assets: parking_lot::Mutex<BridgeAssets>,
    pub view: RwLock<PublishedView>,
    pub status: RwLock<WireStatus>,
    pub command_tx: tokio::sync::mpsc::UnboundedSender<ClientCommand>,
    pub event_tx: broadcast::Sender<crate::wire::ServerMessage>,
}

// Publish the map and its first frame together. A subscriber takes the same
// lock to join at the next delta, without replaying a stale queue after lag.
pub struct PublishedView {
    pub world: Arc<WireWorld>,
    pub frame: crate::wire::PublishedFrame,
}

impl PublishedView {
    pub fn map_change(&self) -> crate::wire::ServerMessage {
        crate::wire::ServerMessage::WorldChanged {
            world_revision: self.world.world_revision,
            map_path: self.world.map_path.clone(),
        }
    }

    pub(crate) fn publish(
        &mut self,
        world: Option<Arc<WireWorld>>,
        frame: Arc<WireFrame>,
        events: &broadcast::Sender<crate::wire::ServerMessage>,
    ) {
        let changed = world.is_some();
        if let Some(world) = world {
            self.world = world;
        }
        debug_assert_eq!(self.world.world_revision, frame.world_revision);
        let data = self.frame.publish(frame);
        if changed {
            let _ = events.send(self.map_change());
        }
        let _ = events.send(crate::wire::ServerMessage::Frame { data });
    }
}

pub struct BridgeConfig {
    pub retail_root: Option<String>,
    pub map_path: Option<String>,
    pub seed: u32,
    pub start_paused: bool,
    pub demo_orders: bool,
    pub local_player_id: u32,
}

pub struct SimSession {
    shared_assets: SharedSkirmishAssets,
    skirmish: HeadlessSkirmish,
    map_path: String,
    world_revision: u64,
    projector: FrameProjector,
    local_player_id: u32,
    sim_paused: bool,
    sim_speed: f32,
    selected_ids: Vec<u32>,
    next_command_id: u32,
    seed: u32,
}

/// All match observations for one client tick. The projector can run after
/// the match advances or is dropped.
struct CapturedFrame {
    commands: CommandFrame,
    combat: crate::combat::CombatFrame,
    unit_inputs: Vec<UnitRenderInput>,
    world_revision: u64,
    sim_paused: bool,
    sim_speed: f32,
}

/// Per-view history in delivery order. A map change invalidates the previous
/// shroud even when two maps happen to have identical texture bytes.
#[derive(Default)]
struct FrameProjector {
    world_revision: Option<u64>,
    fow_revision: u64,
    last_fow_texels_hash: Option<(u64, bool)>,
    missile_history: crate::combat::MissileHistory,
    destruction_history: crate::destruction::DestructionHistory,
}

/// Compare map X/Y with the presentation's horizontal X/Z. Ground vehicles
/// may have moved from the authored location to a pathfinding cell at spawn.
fn matches_map_placement(
    actor: &generals_main::presentation_frame::RenderableObject,
    x: f32,
    z: f32,
    heading: Option<f32>,
    world_min: [f32; 3],
) -> bool {
    use generals_main::game_logic::{KindOf, PathfindingGrid};
    use generals_sim::pathfinding::PATHFIND_CELL_SIZE_F as CELL;

    let pos = actor.position;
    if (pos.x - x).abs() < 2.5 && (pos.z - z).abs() < 2.5 {
        return true;
    }
    if !actor.kind_of.contains(&KindOf::Vehicle)
        || actor.kind_of.contains(&KindOf::Shrubbery)
        || heading.is_some_and(|angle| (angle - actor.orientation).cos() < 0.99999)
    {
        return false;
    }

    // PathfindingGrid::snap_position rounds even footprints to a corner
    // with a 5% inset. Odd footprints use the center of their current cell.
    let (_, centered) = PathfindingGrid::radius_and_center(actor.bounds.selection_radius, CELL);
    let snap = |coord: f32, origin: f32| {
        let adjusted = if centered { coord } else { coord + CELL * 0.5 };
        let cell = ((adjusted - origin) / CELL).trunc();
        origin + (cell + if centered { 0.5 } else { 0.05 }) * CELL
    };
    (pos.x - snap(x, world_min[0])).abs() < 0.01
        && (pos.z - snap(z, world_min[2])).abs() < 0.01
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub fn load_shared_retail_assets(retail_root: Option<&str>) -> Result<SharedSkirmishAssets> {
    if let Some(root) = retail_root {
        let install = Path::new(root).canonicalize()?;
        // Reuse SharedSkirmishAssets::load_retail() via explicit env only if unset?
        // Instead avoid process env mutation; check if it matches discovered retail.
        if install.exists() {
            info!("Using retail root candidate: {}", install.display());
        }
    }
    SharedSkirmishAssets::load_retail().map_err(|e| anyhow!("{e}"))
}

impl SimSession {
    pub fn start(
        shared_assets: SharedSkirmishAssets,
        config: &BridgeConfig,
        assets: &mut BridgeAssets,
    ) -> Result<(Self, Arc<WireWorld>, Arc<WireFrame>)> {
        let (mut session, world, capture) = Self::start_capture(shared_assets, config, assets)?;
        let frame = session.projector.project(capture);
        Ok((session, world, Arc::new(frame)))
    }

    fn start_capture(
        shared_assets: SharedSkirmishAssets,
        config: &BridgeConfig,
        assets: &mut BridgeAssets,
    ) -> Result<(Self, Arc<WireWorld>, CapturedFrame)> {
        let map_path = config
            .map_path
            .clone()
            .unwrap_or_else(|| shared_assets.map_path().to_string_lossy().into_owned());
        let mut skirmish = if config.map_path.is_some() {
            shared_assets
                .start_map(&map_path, config.seed)
                .map_err(|e| anyhow!("{e}"))?
        } else {
            HeadlessSkirmish::start(&shared_assets, config.seed).map_err(|e| anyhow!("{e}"))?
        };
        if config.demo_orders {
            if let Err(err) = skirmish.issue_human_orders() {
                warn!("Demo orders skipped: {err}");
            }
            for _ in 0..3 {
                skirmish.advance();
            }
        }

        // Auto-pick local player id (first non-neutral human player, else config default).
        let local_player_id = config.local_player_id;

        let mut session = Self {
            shared_assets,
            skirmish,
            map_path,
            world_revision: 1,
            projector: FrameProjector::new(),
            local_player_id,
            sim_paused: config.start_paused,
            sim_speed: 1.0,
            selected_ids: Vec::new(),
            next_command_id: 100,
            seed: config.seed,
        };

        let capture = session.capture_frame()?;
        let pf = capture.commands.frame();
        Self::register_template_models(&capture.unit_inputs, assets);
        let props = session.extract_world_props(pf, assets);
        let wire_world = Arc::new(build_wire_world(
            pf,
            &session.map_path,
            session.world_revision,
            props,
            assets,
        ));
        Ok((session, wire_world, capture))
    }

    pub fn install_root(&self) -> Option<&Path> {
        self.shared_assets.install_root()
    }

    /// Scene packs own their frames outright. The final pose alone needs the
    /// host armor and geometry data for interactive previews, even for a
    /// one-frame recording where that pose is the initial capture.
    pub(crate) fn record_scene(
        shared_assets: SharedSkirmishAssets,
        config: &BridgeConfig,
        assets: &mut BridgeAssets,
        frame_count: u32,
    ) -> Result<(Arc<WireWorld>, Vec<WireFrame>)> {
        let count = frame_count.clamp(1, 600);
        let (mut session, world, mut capture) = Self::start_capture(shared_assets, config, assets)?;
        let mut frames = Vec::with_capacity(count as usize);
        for _ in 1..count {
            frames.push(session.projector.project(capture));
            capture = session.next_capture(true, assets)?;
        }
        frames.push(session.finish_preview(capture));
        Ok((world, frames))
    }

    fn finish_preview(mut self, capture: CapturedFrame) -> WireFrame {
        use crate::wire::WirePreviewDefense;
        use generals_main::game_logic::{armor::adjust_damage, combat::DamageType};

        // Use the actual draw roster, including resident direct drawables.
        // Only a matching host object supplies ArmorTemplate and Thing facts.
        let mut defenses = HashMap::with_capacity(capture.unit_inputs.len());
        for unit in &capture.unit_inputs {
            if unit.conditions.destroyed {
                continue;
            }
            let Some(object) = self.skirmish.logic().host_object(unit.id) else {
                continue;
            };
            let shape = object.thing().geometry.shape.as_ref();
            let defense = WirePreviewDefense {
                explosion: adjust_damage(object, DamageType::Explosive, 1.0),
                flame: adjust_damage(object, DamageType::Flame, 1.0),
                radiation: adjust_damage(object, DamageType::Radiation, 1.0),
                toxin: adjust_damage(object, DamageType::Toxin, 1.0),
                airborne: object.is_significantly_above_terrain(),
                center_height: shape.map(|g| g.center_height()),
                sphere_radius: shape.map(|g| g.bounding_sphere_radius()),
            };
            defenses.insert(unit.id.0, defense);
        }
        drop(self.skirmish);
        let mut frame = self.projector.project(capture);
        for actor in &mut frame.objects {
            actor.preview_defense = defenses.get(&actor.id).cloned().map(Box::new);
        }
        frame
    }

    pub fn status(&self, assets: &BridgeAssets) -> WireStatus {
        WireStatus {
            ok: true,
            map_path: self.map_path.clone(),
            map_name: self.map_name_display(),
            retail_root: self.install_root().map(|p| p.display().to_string()),
            frame: self.skirmish.frame(),
            sim_paused: self.sim_paused,
            sim_speed: self.sim_speed,
            object_count: self.skirmish.object_count(),
            loaded_archives: assets.loaded_archives().to_vec(),
            model_count: assets.list_models().len(),
            texture_count: assets.texture_count(),
        }
    }

    fn map_name_display(&self) -> String {
        self.map_path
            .replace('\\', "/")
            .rsplit('/')
            .next()
            .unwrap_or(&self.map_path)
            .trim_end_matches(".map")
            .trim_end_matches(".MAP")
            .to_string()
    }

    fn build_command_frame(&mut self) -> Result<CommandFrame> {
        CommandFrame::capture(
            self.skirmish.logic_mut(),
            self.local_player_id,
            self.selected_ids.iter().copied().map(ObjectId).collect(),
        )
        .map_err(|e| anyhow!("{e}"))
    }

    fn register_template_models(inputs: &[UnitRenderInput], assets: &mut BridgeAssets) {
        for u in inputs {
            if !u.model_key.is_empty() {
                assets.register_template_model(&u.template_name, &u.model_key);
            }
            for dm in u.draw_models.iter() {
                if !dm.model_key.is_empty() {
                    assets.register_template_model(&u.template_name, &dm.model_key);
                }
            }
        }
    }

    fn extract_world_props(
        &self,
        pf: &PresentationFrame,
        assets: &mut BridgeAssets,
    ) -> Vec<WireWorldProp> {
        use game_engine::map_object::{FLAG_BRIDGE_FLAGS, FLAG_ROAD_FLAGS};
        use generals_main::game_logic::KindOf;

        // Avoid duplicating objects that are already live in `pf.objects` (buildings, windmills, pubs, etc.).
        let mut live_by_template: HashMap<String, Vec<_>> = HashMap::new();
        for actor in pf.objects.iter() {
            live_by_template
                .entry(actor.template_name.to_ascii_lowercase())
                .or_default()
                .push(actor);
        }

        let heightmap = pf.world_env.runtime_heightmap.as_ref();
        let sample_ground_y = |x: f32, z: f32| -> f32 {
            let Some(hm) = heightmap else {
                return 0.0;
            };
            let scale = hm.scale.max(1.0);
            let w = hm.width as i32;
            let h = hm.height as i32;
            if w <= 1 || h <= 1 || hm.heights.len() < (w * h) as usize {
                return 0.0;
            }
            let fx = (x / scale) + hm.border_size as f32;
            let fz = (z / scale) + hm.border_size as f32;
            let ix0 = (fx.floor() as i32).clamp(0, w - 2);
            let iz0 = (fz.floor() as i32).clamp(0, h - 2);
            let tx = (fx - ix0 as f32).clamp(0.0, 1.0);
            let tz = (fz - iz0 as f32).clamp(0.0, 1.0);
            let at = |cx: i32, cz: i32| -> f32 {
                hm.heights[(cz * w + cx) as usize]
            };
            let h00 = at(ix0, iz0);
            let h10 = at(ix0 + 1, iz0);
            let h01 = at(ix0, iz0 + 1);
            let h11 = at(ix0 + 1, iz0 + 1);
            let hx0 = h00 + (h10 - h00) * tx;
            let hx1 = h01 + (h11 - h01) * tx;
            hx0 + (hx1 - hx0) * tz
        };

        let logic = self.skirmish.logic();
        let templates_ci: HashMap<String, String> = logic
            .definitions.templates
            .keys()
            .map(|k| (k.to_ascii_lowercase(), k.clone()))
            .collect();

        let is_tree_like = |template: &str, model: &str| -> bool {
            let t = template.to_ascii_lowercase();
            let m = model.to_ascii_lowercase();
            for kw in [
                "tree", "pine", "palm", "oak", "birch", "shrub", "bush", "hedge",
                "cypress", "poplar", "willow", "fir", "spruce", "aspen", "evergreen",
                "ptpine", "ptpalm", "pttree", "ptoak", "ptbush", "ptshrub",
            ] {
                if t.contains(kw) || m.contains(kw) {
                    return true;
                }
            }
            false
        };

        let mut props = Vec::new();
        let mut skipped_no_model = 0usize;
        for obj in logic.map_placements() {
            if (obj.flags & (FLAG_BRIDGE_FLAGS | FLAG_ROAD_FLAGS)) != 0 {
                continue;
            }
            let t_lower = obj.template.to_ascii_lowercase();
            if t_lower.is_empty()
                || t_lower.starts_with('*')
                || t_lower.contains("scorch")
                || t_lower.contains("waypoint")
            {
                continue;
            }
            let wx = obj.position.x;
            let wz = obj.position.y;
            let already_live = live_by_template.get(&t_lower).is_some_and(|actors| {
                actors.iter().any(|actor| {
                    matches_map_placement(actor, wx, wz, obj.rotation, pf.world_env.world_min)
                })
            });
            if already_live {
                continue;
            }

            let tmpl = logic
                .definitions.templates
                .get(&obj.template)
                .or_else(|| templates_ci.get(&t_lower).and_then(|k| logic.definitions.templates.get(k)));

            let is_shrubbery = tmpl.is_some_and(|t| t.is_kind_of(KindOf::Shrubbery));
            let scale = tmpl.map_or(1.0, |t| if t.asset_scale > 0.05 { t.asset_scale } else { 1.0 });

            let model_key = assets
                .lookup_template_model(&obj.template)
                .filter(|m| assets.has_model_stem(m))
                .or_else(|| {
                    tmpl.map(|t| t.get_model_name().trim().to_string())
                        .filter(|m| !m.is_empty() && assets.has_model_stem(m))
                })
                .or_else(|| {
                    if assets.has_model_stem(&obj.template) {
                        Some(obj.template.clone())
                    } else {
                        None
                    }
                });

            let Some(model_key) = model_key else {
                skipped_no_model += 1;
                continue;
            };

            let is_tree = is_shrubbery || is_tree_like(&obj.template, &model_key);
            // Keep trees, shrubbery, rocks, and unspawned static scenery props.
            // Skip unit/faction templates that happen not to be spawned on map start.
            if !is_tree
                && (t_lower.starts_with("america")
                    || t_lower.starts_with("china")
                    || t_lower.starts_with("gla")
                    || t_lower.starts_with("sup"))
            {
                continue;
            }

            let wy = sample_ground_y(wx, wz) + obj.position.z;
            let texture_override = assets.lookup_template_texture(&obj.template);
            props.push(WireWorldProp {
                template_name: obj.template.clone(),
                model_key,
                texture_override,
                position: [wx, wy, wz],
                orientation: obj.rotation.unwrap_or(0.0),
                scale,
                is_tree,
            });
        }

        info!(
            "Extracted {} map props/trees from {} ({} skipped without matching W3D)",
            props.len(),
            self.map_path,
            skipped_no_model
        );
        props
    }

    pub fn apply_command(
        &mut self,
        cmd: ClientCommand,
        assets: &mut BridgeAssets,
    ) -> Result<(String, Option<Arc<WireWorld>>, Option<String>)> {
        match cmd {
            ClientCommand::Action { source_id, name, location, target_id } => {
                let pf = self.build_command_frame()?;
                let order = crate::actions::resolve(&pf, &self.skirmish, source_id, &name, location, target_id)?;
                let cid = self.alloc_cmd_id();
                let selection = if matches!(&order, CommandType::PurchaseScience { .. }) {
                    Vec::new()
                } else {
                    vec![ObjectId(source_id)]
                };
                self.skirmish.issue(self.local_player_id, cid, selection, order);
                Ok(("action".into(), None, None))
            }
            ClientCommand::Select { ids, additive } => {
                if additive {
                    for id in ids {
                        if !self.selected_ids.contains(&id) {
                            self.selected_ids.push(id);
                        }
                    }
                } else {
                    self.selected_ids = ids;
                }
                let oid_list: Vec<ObjectId> = self.selected_ids.iter().copied().map(ObjectId).collect();
                let cid = self.alloc_cmd_id();
                self.skirmish.issue(
                    self.local_player_id,
                    cid,
                    oid_list.clone(),
                    CommandType::CreateSelectedGroup {
                        create_new: true,
                        units: oid_list,
                    },
                );
                Ok(("select".into(), None, Some(format!("{} selected", self.selected_ids.len()))))
            }
            ClientCommand::Move { ids, destination } => {
                let target_ids = self.resolve_ids(ids);
                if target_ids.is_empty() {
                    return Ok(("move".into(), None, Some("no units".into())));
                }
                let dest = Vec3::from_array(destination);
                let cid = self.alloc_cmd_id();
                self.skirmish.issue(
                    self.local_player_id,
                    cid,
                    target_ids,
                    CommandType::Move { destination: dest },
                );
                Ok(("move".into(), None, None))
            }
            ClientCommand::AttackMove { ids, destination } => {
                let target_ids = self.resolve_ids(ids);
                if target_ids.is_empty() {
                    return Ok(("attackMove".into(), None, Some("no units".into())));
                }
                let cid = self.alloc_cmd_id();
                self.skirmish.issue(
                    self.local_player_id,
                    cid,
                    target_ids,
                    CommandType::AttackMoveTo {
                        destination: Vec3::from_array(destination),
                        max_shots: -1,
                    },
                );
                Ok(("attackMove".into(), None, None))
            }
            ClientCommand::AttackTarget { ids, target_id } => {
                let target_ids = self.resolve_ids(ids);
                if target_ids.is_empty() {
                    return Ok(("attackTarget".into(), None, Some("no units".into())));
                }
                let cid = self.alloc_cmd_id();
                self.skirmish.issue(
                    self.local_player_id,
                    cid,
                    target_ids,
                    CommandType::Attack {
                        target_id: ObjectId(target_id),
                    },
                );
                Ok(("attackTarget".into(), None, None))
            }
            ClientCommand::Stop { ids } => {
                let target_ids = self.resolve_ids(ids);
                if !target_ids.is_empty() {
                    let cid = self.alloc_cmd_id();
                    self.skirmish
                        .issue(self.local_player_id, cid, target_ids, CommandType::Stop);
                }
                Ok(("stop".into(), None, None))
            }
            ClientCommand::Guard { ids, position } => {
                let target_ids = self.resolve_ids(ids);
                if !target_ids.is_empty() {
                    let cid = self.alloc_cmd_id();
                    self.skirmish.issue(
                        self.local_player_id,
                        cid,
                        target_ids,
                        CommandType::Guard {
                            target: GuardTarget::Position(Vec3::from_array(position)),
                            mode: GuardMode::Normal,
                        },
                    );
                }
                Ok(("guard".into(), None, None))
            }
            ClientCommand::BuildStructure {
                builder_ids,
                template_name,
                location,
            } => {
                let builders = self.resolve_ids(builder_ids);
                if builders.is_empty() {
                    return Ok(("buildStructure".into(), None, Some("no builder selected".into())));
                }
                let orientation = self.skirmish.placement_orientation(&template_name);
                let cid = self.alloc_cmd_id();
                self.skirmish.issue(
                    self.local_player_id,
                    cid,
                    builders,
                    CommandType::DozerConstruct {
                        template_name,
                        location: Vec3::from_array(location),
                        orientation,
                    },
                );
                Ok(("buildStructure".into(), None, None))
            }
            ClientCommand::TrainUnit {
                producer_id,
                template_name,
                quantity,
            } => {
                let cid = self.alloc_cmd_id();
                self.skirmish.issue(
                    self.local_player_id,
                    cid,
                    vec![ObjectId(producer_id)],
                    CommandType::QueueUnitCreate {
                        template_name,
                        quantity: quantity.max(1),
                    },
                );
                Ok(("trainUnit".into(), None, None))
            }
            ClientCommand::Sell { object_id } => {
                let cid = self.alloc_cmd_id();
                self.skirmish.issue(
                    self.local_player_id,
                    cid,
                    vec![ObjectId(object_id)],
                    CommandType::Sell {
                        object_id: ObjectId(object_id),
                    },
                );
                Ok(("sell".into(), None, None))
            }
            ClientCommand::SimControl {
                paused,
                speed,
                step,
            } => {
                if let Some(p) = paused {
                    self.sim_paused = p;
                }
                if let Some(s) = speed {
                    self.sim_speed = s.clamp(0.25, 8.0);
                }
                if let Some(n) = step {
                    for _ in 0..n.min(60) {
                        self.skirmish.advance();
                    }
                }
                Ok(("simControl".into(), None, None))
            }
            ClientCommand::LoadMap { map_path, seed } => {
                let new_seed = seed.unwrap_or(self.seed);
                let mut skirmish = self
                    .shared_assets
                    .start_map(&map_path, new_seed)
                    .map_err(|e| anyhow!("{e}"))?;
                // A failed initial capture must leave the published map playable.
                let commands = CommandFrame::capture(skirmish.logic_mut(), self.local_player_id, Vec::new())
                    .map_err(|e| anyhow!("{e}"))?;
                self.skirmish = skirmish;
                self.map_path = map_path;
                self.seed = new_seed;
                self.world_revision = self.world_revision.wrapping_add(1);
                self.selected_ids.clear();
                let pf = commands.frame();
                Self::register_template_models(&pf.unit_render_inputs(), assets);
                let props = self.extract_world_props(pf, assets);
                let world = Arc::new(build_wire_world(
                    pf,
                    &self.map_path,
                    self.world_revision,
                    props,
                    assets,
                ));
                Ok(("loadMap".into(), Some(world), None))
            }
            ClientCommand::RequestWorld => Ok(("requestWorld".into(), None, None)),
        }
    }

    fn resolve_ids(&self, ids: Vec<u32>) -> Vec<ObjectId> {
        if ids.is_empty() {
            self.selected_ids.iter().copied().map(ObjectId).collect()
        } else {
            ids.into_iter().map(ObjectId).collect()
        }
    }

    fn alloc_cmd_id(&mut self) -> u32 {
        let id = self.next_command_id;
        self.next_command_id = self.next_command_id.wrapping_add(1);
        id
    }

    pub fn tick_and_snapshot(&mut self, advance: bool, assets: &mut BridgeAssets) -> Result<Arc<WireFrame>> {
        let capture = self.next_capture(advance, assets)?;
        Ok(Arc::new(self.projector.project(capture)))
    }

    fn next_capture(&mut self, advance: bool, assets: &mut BridgeAssets) -> Result<CapturedFrame> {
        if advance {
            self.skirmish.advance();
        }
        let capture = self.capture_frame()?;
        Self::register_template_models(&capture.unit_inputs, assets);
        Ok(capture)
    }

    fn capture_frame(&mut self) -> Result<CapturedFrame> {
        let commands = self.build_command_frame()?;
        let combat = crate::combat::CombatFrame::capture(commands.frame(), self.skirmish.logic());
        // Asset registration and wire projection must see the same draw rows.
        let unit_inputs = commands.frame().unit_render_inputs();
        Ok(CapturedFrame {
            unit_inputs,
            commands,
            combat,
            world_revision: self.world_revision,
            sim_paused: self.sim_paused,
            sim_speed: self.sim_speed,
        })
    }
}

impl FrameProjector {
    fn new() -> Self {
        Self { fow_revision: 1, ..Self::default() }
    }

    fn project(&mut self, capture: CapturedFrame) -> WireFrame {
        let CapturedFrame { commands, combat, unit_inputs, world_revision, sim_paused, sim_speed } = capture;
        if self.world_revision != Some(world_revision) {
            self.last_fow_texels_hash = None;
            self.world_revision = Some(world_revision);
        }
        let pf = commands.frame();
        let mut raw_by_id = HashMap::with_capacity(pf.objects.len());
        for obj in pf.objects.iter() {
            raw_by_id.insert(obj.id.0, obj);
        }

        let mut objects = Vec::with_capacity(unit_inputs.len());
        for u in unit_inputs {
            let conditions = &u.conditions;
            if conditions.destroyed {
                continue;
            }
            let raw = raw_by_id.get(&u.id.0).copied();
            let health_current = raw.map_or(100.0, |o| o.health_current);
            let health_max = raw.map_or(100.0, |o| o.health_max.max(1.0));
            let health_fraction = (health_current / health_max).clamp(0.0, 1.0);
            let owner_player_id = raw.and_then(|o| o.owner_player_id);
            let move_destination = raw.and_then(|o| o.orders.move_destination.map(|v| v.to_array()));
            let rally_point = raw.and_then(|o| o.production.rally_point.map(|v| v.to_array()));
            let production_queue = raw
                .map(|o| {
                    o.production.queue
                        .iter()
                        .map(|q| WireProductionItem {
                            template_name: q.template_name.clone(),
                            progress: q.progress,
                            total_time: q.total_time,
                            cost_supplies: q.cost_supplies,
                            is_upgrade: q.is_upgrade,
                            progress_ratio: q.progress_ratio,
                        })
                        .collect()
                })
                .unwrap_or_default();

            let draw_models: Vec<WireDrawModel> = u
                .draw_models
                .iter()
                .map(|dm| WireDrawModel {
                    module_index: dm.module_index,
                    model_key: dm.model_key.clone(),
                    animation_name: dm.animations.first().map(|a| a.name.clone()),
                    animation_mode: format!("{:?}", dm.animation_mode),
                    weapons: crate::assets::weapon_slots(dm),
                    recoil: crate::assets::recoil(dm),
                    turrets: crate::assets::turrets(dm),
                    sub_object_visibility: dm
                        .subobject_visibility
                        .iter()
                        .map(|s| WireDrawSubObjectVis {
                            name: s.name.clone(),
                            hidden: s.hidden,
                        })
                        .collect(),
                })
                .collect();

            let building_type = raw.and_then(|_| None::<String>);

            objects.push(WireObject {
                id: u.id.0,
                template_name: u.template_name.clone(),
                model_key: u.model_key.clone(),
                preview_defense: None,
                is_tree: raw.is_some_and(crate::destruction::is_tree),
                ash: (u.ash > 0.).then_some(u.ash),
                draw_models,
                position: u.position.to_array(),
                orientation: u.orientation,
                velocity: u.velocity.to_array(),
                mesh_scale: u.mesh_scale,
                team: format!("{:?}", u.team),
                owner_player_id,
                team_color: u.team_color,
                health_current,
                health_max,
                health_fraction,
                selected: u.selected,
                selection_radius: u.selection_radius,
                selection_flash_remaining: u.selection_flash_remaining,
                selection_flash_color: u.selection_flash_color,
                veterancy: veterancy_label(u.veterancy).to_string(),
                object_type: object_type_label(conditions.object_type).to_string(),
                building_type,
                is_unit: conditions.is_unit,
                is_structure: conditions.is_structure,
                under_construction: conditions.under_construction,
                construction_percent: conditions.construction_percent,
                max_height_above_position: u.max_height_above_position,
                destroyed: conditions.destroyed,
                moving: conditions.moving,
                attacking: conditions.attacking,
                is_firing_weapon: conditions.is_firing_weapon,
                body_damage_state: conditions.body_damage_state,
                fow_alpha: u.fow_visibility.visibility_alpha,
                is_explored: u.fow_visibility.is_explored,
                presentation_opacity: u.presentation_opacity,
                effectively_stealthed: u.effectively_stealthed,
                disguised: conditions.disguised,
                turret_angle_deg: u.turret_angle_deg,
                turret_pitch_deg: u.turret_pitch_deg,
                alt_turret_angle_deg: u.alt_turret_angle_deg,
                alt_turret_pitch_deg: u.alt_turret_pitch_deg,
                topple_lean_radians: conditions.topple_lean_radians,
                topple_dir: [u.topple_dir_x, u.topple_dir_y],
                local_lean: u.local_lean,
                float_yaw: u.float_yaw,
                float_pitch: u.float_pitch,
                float_enabled: u.float_enabled,
                shadows_enabled: u.shadows_enabled,
                shadow_type_bits: u.shadow_type_bits,
                radar_active: conditions.radar_active,
                production_door_phase: conditions.production_door_phase,
                status_tint: u.status_tint,
                move_destination,
                rally_point,
                production_queue,
            });
        }

        let seen = |p| crate::combat::visible(pf, p);
        let projectiles = pf
            .effects.projectiles
            .iter()
            .filter(|p| seen(p.position))
            .map(|p| WireProjectile {
                id: p.id.0,
                position: p.position.to_array(),
                velocity: p.velocity.to_array(),
                target_position: p.target_position.to_array(),
                model_key: p.model_key.clone(),
                projectile_object_name: p.projectile_object_name.clone(),
                model_hidden: p.model_hidden,
                exhaust_name: p.exhaust_name.clone(),
                is_homing: p.is_homing,
            })
            .collect();

        let exhaust = combat.exhaust;
        let particle_systems = pf
            .effects.particle_systems
            .iter()
            .filter(|p| p.active && seen(p.position) && !exhaust.contains(&p.id))
            .map(|p| WireParticleSystem {
                id: p.id,
                kind: format!("{:?}", p.kind),
                template_name: p.template_name.clone(),
                position: p.position.to_array(),
                spawned_frame: p.spawned_frame,
                active: p.active,
                fx_list_name: p.fx_list_name.clone(),
            })
            .collect();

        let laser_beams = pf
            .effects.laser_beams
            .iter()
            .map(|b| WireLaserBeam {
                beam_index: b.beam_index,
                from: [b.from.0, b.from.1, b.from.2],
                to: [b.to.0, b.to.1, b.to.2],
                inner_color: [b.inner_color.0, b.inner_color.1, b.inner_color.2, b.inner_color.3],
                texture_name: b.texture_name.clone(),
                scroll_offset: b.scroll_offset,
                segments: b
                    .segments
                    .iter()
                    .map(|s| WireLaserSegment {
                        start: [s.start.0, s.start.1, s.start.2],
                        end: [s.end.0, s.end.1, s.end.2],
                        width: s.width,
                        tile_factor: s.tile_factor,
                        scroll_offset: s.scroll_offset,
                    })
                    .collect(),
                soft_edge: b.soft_edge.map(|se| WireLaserSoftEdge {
                    num_beams: se.num_beams,
                    inner_width: se.inner_width,
                    outer_width: se.outer_width,
                    outer_color: [se.outer_color.0, se.outer_color.1, se.outer_color.2, se.outer_color.3],
                    tiling_scalar: se.tiling_scalar,
                    scroll_rate: se.scroll_rate,
                }),
            })
            .collect();

        let scene_lines = pf
            .effects.scene_lines
            .iter()
            .map(|l| WireSceneLine {
                start: [l.start.0, l.start.1, l.start.2],
                end: [l.end.0, l.end.1, l.end.2],
                width: l.width,
                color: [l.color.0, l.color.1, l.color.2, l.color.3],
                texture_name: l.texture_name.clone(),
                tile_factor: l.tile_factor,
                scroll_rate: l.scroll_rate,
            })
            .collect();

        let projectile_streams = pf
            .effects.projectile_streams
            .iter()
            .map(|s| WireProjectileStream {
                shooter_id: s.shooter_id.0,
                points: s.points.iter().map(|p| [p.0, p.1, p.2]).collect(),
                texture_name: s.texture_name.clone(),
                width: s.width.unwrap_or(1.0),
                tile_factor: s.tile_factor.unwrap_or(1.0),
                scroll_rate: s.scroll_rate.unwrap_or(0.0),
            })
            .collect();

        let floating_texts = pf
            .effects.floating_texts
            .iter()
            .filter(|t| t.is_active_at(pf.frame.0))
            .map(|t| WireFloatingText {
                kind: format!("{:?}", t.kind),
                text: t.text.clone(),
                position: t.position.to_array(),
                color: [t.color_rgba.0, t.color_rgba.1, t.color_rgba.2, t.color_rgba.3],
                spawn_frame: t.spawn_frame,
                timeout_frame: t.timeout_frame,
            })
            .collect();

        let events = pf.events.iter()
            .filter(|e| match e {
                PresentationEvent::ParticleSystemSpawned { id, position, .. } => {
                    seen(*position) && !exhaust.contains(id)
                }
                _ => true,
            })
            .filter_map(map_event)
            .collect();

        let dynamic_lights: Vec<WireDynamicLight> = Vec::new();

        let fow_grid = {
            let ps = &pf.visibility.projected_shroud;
            if ps.active && ps.texture_width > 0 && ps.texture_height > 0 && !ps.texels.is_empty() {
                let key = (hash_bytes(&ps.texels), pf.fow_shell_bypass);
                if Some(key) != self.last_fow_texels_hash {
                    self.last_fow_texels_hash = Some(key);
                    self.fow_revision = self.fow_revision.wrapping_add(1);
                    Some(Arc::new(WireFowGrid {
                        active: !pf.fow_shell_bypass,
                        grid_width: ps.grid_width,
                        grid_height: ps.grid_height,
                        texture_width: ps.texture_width,
                        texture_height: ps.texture_height,
                        origin_xz: [ps.draw_origin_xy[0], ps.draw_origin_xy[1]],
                        cell_size_xz: [ps.cell_size_xy[0], ps.cell_size_xy[1]],
                        clear_alpha: ps.metadata.clear_alpha,
                        fog_alpha: ps.metadata.fog_alpha,
                        shroud_alpha: ps.metadata.shroud_alpha,
                        shroud_color: ps.metadata.shroud_color_rgb,
                        texels_b64: u8_slice_b64(&ps.texels),
                    }))
                } else {
                    None
                }
            } else {
                if self.last_fow_texels_hash.take().is_some() {
                    self.fow_revision = self.fow_revision.wrapping_add(1);
                }
                None
            }
        };

        let camera_commands = WireCameraCommands {
            focus: pf.camera.focus,
            zoom: pf.camera.zoom.map(|(a, b)| [a, b]),
            pitch: pf.camera.pitch.map(|(a, b)| [a, b]),
            rotate: pf.camera.rotate.map(|(a, b)| [a, b]),
            shakers: pf
                .camera.shakers
                .iter()
                .map(|(epicenter, amplitude, duration, radius)| WireCameraShaker {
                    epicenter: *epicenter,
                    amplitude: *amplitude,
                    duration: *duration,
                    radius: *radius,
                })
                .collect(),
            bw_mode: pf.camera.bw_mode,
            fade_type: pf.camera.fade.fade,
            fade_intensity: pf.camera.fade.intensity,
            fade_diffuse: pf.camera.fade.diffuse,
        };

        let hud = WireHud {
            actions: crate::actions::actions(&commands),
            rank: pf.local.rank_level,
            rank_progress: pf.local.rank_progress_percent,
            promotion_points: pf.local.science_purchase_points,
            total_play_time_seconds: pf.match_info.total_play_time_seconds,
            local_player_id: pf.local.player_id,
            local_team: format!("{:?}", pf.local.team),
            local_team_base_position: pf.local.team_base_position.map(|v| v.to_array()),
            local_supplies: pf.local.supplies,
            local_power: pf.local.power,
            local_power_produced: pf.local.power_produced,
            local_power_consumed: pf.local.power_consumed,
            local_color_rgb: [pf.local.color_rgb.0, pf.local.color_rgb.1, pf.local.color_rgb.2],
            local_is_alive: pf.local.is_alive,
            radar_ui_enabled: pf.indicators.radar_ui_enabled,
            selected: pf.selected.iter().map(|id| id.0).collect(),
            players: pf
                .players
                .iter()
                .map(|p| WirePlayerInfo {
                    id: p.id,
                    name: p.name.clone(),
                    team: format!("{:?}", p.team),
                    alliance_team: p.alliance_team,
                    is_alive: p.is_alive,
                    is_local: p.is_local,
                    is_ai: p.is_ai,
                    color_rgb: [p.color_rgb.0, p.color_rgb.1, p.color_rgb.2],
                })
                .collect(),
            can_make_cameos: pf
                .commands.can_make_cameos
                .iter()
                .map(|c| WireCameo {
                    template_name: c.template_name.clone(),
                    can_make: c.can_make,
                    build_cost: c.build_cost,
                    available: c.available,
                    help_status: c.help_status.clone(),
                    buildable_hidden: c.buildable_hidden,
                })
                .collect(),
            can_make_producer_id: pf.commands.can_make_producer_id,
            superweapon_timers: pf
                .indicators.superweapon_timers
                .iter()
                .map(|s| WireSuperweaponTimer {
                    name: s.name.clone(),
                    template_name: s.template_name.clone(),
                    recharge_time: s.recharge_time,
                    remaining: s.remaining,
                    unlocked: s.unlocked,
                    ready: s.ready,
                })
                .collect(),
            match_over: pf.match_info.match_over,
            victory_label: pf.match_info.victory_label.clone(),
        };

        WireFrame {
            world_revision,
            frame: pf.frame.0,
            time_seconds: pf.match_info.total_play_time_seconds,
            sim_paused,
            sim_speed,
            local_player_id: pf.local.player_id,
            fow_shell_bypass: pf.fow_shell_bypass,
            objects,
            projectiles,
            nuclear_bursts: combat.nuclear_bursts,
            damage_fields: combat.damage_fields,
            destructions: self.destruction_history.observe(world_revision, pf, &seen),
            contamination: combat.contamination,
            bridge_damage: pf.world_env.bridge_damage.iter().enumerate()
                .map(|(index, damage)| crate::wire::WireBridgeDamage {
                    index,
                    state: ["normal", "damaged", "reallyDamaged", "rubble"][damage.ordinal() as usize],
                })
                .collect(),
            ground_blasts: combat.ground_blasts,
            missile_wakes: self.missile_history.observe(world_revision, pf, &seen),
            wind_xz: crate::combat::wind_xz(pf.world_env.terrain_motion),
            particle_systems,
            laser_beams,
            scene_lines,
            projectile_streams,
            floating_texts,
            events,
            dynamic_lights,
            fow_grid,
            fow_revision: self.fow_revision,
            camera_commands,
            hud,
        }
    }
}

#[test]
fn one_frame_export_retains_initial_actor_defenses_after_match_drop() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let shared = SharedSkirmishAssets::load_retail().unwrap();
            let mut assets = BridgeAssets::mount(shared.install_root()).unwrap();
            let config = BridgeConfig {
                retail_root: None,
                map_path: None,
                seed: 42,
                start_paused: true,
                demo_orders: false,
                local_player_id: 0,
            };
            // Compare against the unadvanced host. A building's initial ground
            // sample can differ from the one after the first physics tick.
            let (reference, _, initial) =
                SimSession::start(SharedSkirmishAssets::load_retail().unwrap(), &config, &mut assets).unwrap();
            let id = reference.skirmish.owned_ids(0, "AmericaCommandCenter")[0];
            let object = reference.skirmish.logic().host_object(id).unwrap();
            let airborne = object.is_significantly_above_terrain();
            let shape = object.thing().geometry.shape.as_ref().unwrap();
            let geometry = (shape.bounding_sphere_radius(), shape.center_height());
            drop(reference);

            // A zero-length request clamps to the initial pose without an advance.
            let (_, frames) = SimSession::record_scene(shared, &config, &mut assets, 0).unwrap();
            assert_eq!(frames.len(), 1);
            let first = &frames[0];
            assert_eq!(first.frame, initial.frame);
            assert!(first.fow_grid.is_some());
            let hq = first
                .objects
                .iter()
                .find(|actor| actor.id == id.0 && actor.template_name == "AmericaCommandCenter")
                .unwrap();
            let defense = hq.preview_defense.as_ref().unwrap();
            assert_eq!(defense.airborne, airborne);
            assert_eq!(defense.sphere_radius, Some(geometry.0));
            assert_eq!(defense.center_height, Some(geometry.1));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn projection_outlives_the_match_and_resends_shroud_on_map_change() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let shared = SharedSkirmishAssets::load_retail().unwrap();
            let mut assets = BridgeAssets::mount(shared.install_root()).unwrap();
            let config = BridgeConfig {
                retail_root: None,
                map_path: None,
                seed: 42,
                start_paused: true,
                demo_orders: false,
                local_player_id: 0,
            };
            let (mut session, _, initial) = SimSession::start(shared, &config, &mut assets).unwrap();
            let hq = session.skirmish.owned_ids(0, "AmericaCommandCenter")[0].0;
            session.selected_ids.push(hq);
            let selected = session.capture_frame().unwrap();
            // Simulate the receiving world admitting the first selection while
            // the client already displays the subsequent clear.
            session.skirmish.logic_mut().select_objects_no_sound(0, vec![ObjectId(hq)]);
            session.selected_ids.clear();
            session.sim_speed = 2.0;
            let cleared = session.capture_frame().unwrap();
            assert_eq!(session.skirmish.build_presentation_frame(0).unwrap().selected, [ObjectId(hq)]);
            // Same texels on a new world must still be sent to the receiver.
            session.world_revision += 1;
            let replacement = session.capture_frame().unwrap();
            session.skirmish.advance();
            drop(session);

            let mut projector = FrameProjector::new();
            let first = projector.project(selected);
            let second = projector.project(cleared);
            let third = projector.project(replacement);
            assert_eq!(first.frame, initial.frame);
            assert_eq!(first.hud.selected, [hq]);
            assert_eq!(first.hud.can_make_producer_id, Some(hq));
            assert!(first.objects.iter().any(|o| o.id == hq && o.selected));
            assert_eq!(first.sim_speed, 1.0);
            assert_eq!(second.sim_speed, 2.0);
            assert!(second.hud.selected.is_empty());
            assert!(second.hud.can_make_producer_id.is_none());
            assert!(!second.objects.iter().any(|o| o.selected));
            assert!(first.fow_grid.is_some());
            assert!(second.fow_grid.is_none());
            assert_eq!(second.fow_revision, first.fow_revision);
            assert_eq!(third.fow_revision, first.fow_revision + 1);
            assert_eq!(third.fow_grid.unwrap().texels_b64, first.fow_grid.unwrap().texels_b64);
        })
        .unwrap()
        .join()
        .unwrap();
}

fn veterancy_label(v: PresentationVeterancy) -> &'static str {
    match v {
        PresentationVeterancy::Rookie => "rookie",
        PresentationVeterancy::Veteran => "veteran",
        PresentationVeterancy::Elite => "elite",
        PresentationVeterancy::Heroic => "heroic",
    }
}

pub(crate) fn object_type_label(t: PresentationObjectType) -> &'static str {
    match t {
        PresentationObjectType::Infantry => "infantry",
        PresentationObjectType::Vehicle => "vehicle",
        PresentationObjectType::Aircraft => "aircraft",
        PresentationObjectType::Building => "building",
        PresentationObjectType::Supply => "supply",
        PresentationObjectType::Projectile => "projectile",
        PresentationObjectType::Neutral => "neutral",
    }
}

fn map_event(event: &PresentationEvent) -> Option<WireEvent> {
    match event {
        PresentationEvent::ObjectDestroyed { id, .. } => Some(WireEvent {
            kind: "objectDestroyed".into(),
            shot: None,
            object_id: Some(id.0),
            target_id: None,
            position: None,
            amount: None,
            template_name: None,
            destroyed: Some(true),
        }),
        PresentationEvent::DamageApplied {
            target,
            amount,
            source,
            destroyed,
        } => Some(WireEvent {
            kind: "damageApplied".into(),
            shot: None,
            object_id: source.map(|s| s.0),
            target_id: Some(target.0),
            position: None,
            amount: Some(*amount),
            template_name: None,
            destroyed: Some(*destroyed),
        }),
        PresentationEvent::ParticleSystemSpawned {
            id,
            template_name,
            position,
            ..
        } => Some(WireEvent {
            kind: "particleSpawned".into(),
            shot: None,
            object_id: Some(*id),
            target_id: None,
            position: Some(position.to_array()),
            amount: None,
            template_name: Some(template_name.clone()),
            destroyed: None,
        }),
        PresentationEvent::WeaponDischarged {
            source, weapon_slot, fired_barrel, sequence, logic_frame, visual_plan,
        } => Some(WireEvent {
            kind: "weaponDischarged".into(),
            shot: Some(crate::wire::WireShot {
                slot: *weapon_slot,
                barrel: *fired_barrel,
                sequence: *sequence,
                frame: *logic_frame,
                modules: visual_plan.as_ref().map(|plan| plan.targets.iter()
                    .filter(|target| target.starts_recoil_or_muzzle || target.stops_after_fire_fx)
                    .map(|target| target.state.draw_module_index)
                    .collect()),
            }),
            object_id: Some(source.0),
            target_id: None,
            position: None,
            amount: None,
            template_name: None,
            destroyed: None,
        }),
        PresentationEvent::MoveOrdered {
            unit, destination, ..
        } => Some(WireEvent {
            kind: "moveOrdered".into(),
            shot: None,
            object_id: Some(unit.0),
            target_id: None,
            position: Some(*destination),
            amount: None,
            template_name: None,
            destroyed: None,
        }),
        PresentationEvent::ConstructionComplete { id, template } => Some(WireEvent {
            kind: "constructionComplete".into(),
            shot: None,
            object_id: Some(id.0),
            target_id: None,
            position: None,
            amount: None,
            template_name: Some(template.clone()),
            destroyed: None,
        }),
        _ => None,
    }
}

fn convert_global_light(light: &PresentationPrimaryGlobalLight) -> WireGlobalLight {
    WireGlobalLight {
        ambient: light.ambient,
        diffuse: light.diffuse,
        direction: light.render_light_pos(),
        active: light.object_light_active,
    }
}

pub fn build_wire_world(
    pf: &PresentationFrame,
    map_path: &str,
    world_revision: u64,
    props: Vec<WireWorldProp>,
    assets: &BridgeAssets,
) -> WireWorld {
    let env = &pf.world_env;

    let heightmap = env.runtime_heightmap.as_ref().map(|hm| WireHeightmap {
        width: hm.width,
        height: hm.height,
        scale: hm.scale.max(1.0),
        border_size: hm.border_size,
        min_height: hm.min_height,
        max_height: hm.max_height,
        height_range: hm.height_range,
        draw_origin_x: hm.draw_origin_x,
        draw_origin_y: hm.draw_origin_y,
        draw_width: hm.draw_width,
        draw_height: hm.draw_height,
        heights_b64: f32_slice_b64(&hm.heights),
        tile_ndxes_b64: i16_slice_b64(&hm.tile_ndxes),
        blend_tile_ndxes_b64: i16_slice_b64(&hm.blend_tile_ndxes),
        extra_blend_tile_ndxes_b64: i16_slice_b64(&hm.extra_blend_tile_ndxes),
        blended_tiles: hm
            .blended_tiles
            .iter()
            .map(|b| WireBlendTileInfo {
                blend_ndx: b.blend_ndx,
                horiz: b.horiz,
                vert: b.vert,
                right_diagonal: b.right_diagonal,
                left_diagonal: b.left_diagonal,
                inverted: b.inverted,
                long_diagonal: b.long_diagonal,
                custom_blend_edge_class: b.custom_blend_edge_class,
            })
            .collect(),
        extra_blended_tiles: hm
            .extra_blended_tiles
            .iter()
            .map(|b| WireBlendTileInfo {
                blend_ndx: b.blend_ndx,
                horiz: b.horiz,
                vert: b.vert,
                right_diagonal: b.right_diagonal,
                left_diagonal: b.left_diagonal,
                inverted: b.inverted,
                long_diagonal: b.long_diagonal,
                custom_blend_edge_class: b.custom_blend_edge_class,
            })
            .collect(),
        cliff_info_ndxes_b64: i16_slice_b64(&hm.cliff_info_ndxes),
        adjust_cliff_textures: hm.adjust_cliff_textures,
    });

    let texture_classes: Vec<WireTerrainTextureClass> = env
        .terrain_texture_classes
        .iter()
        .map(|tc| WireTerrainTextureClass {
            first_tile: tc.first_tile,
            num_tiles: tc.num_tiles,
            width: tc.width,
            name: tc.name.clone(),
            resolved_texture: assets.resolve_terrain_texture_name(&tc.name),
        })
        .collect();

    let mut road_textures = HashMap::new();
    for entry in &env.terrain_roads.roads {
        road_textures.insert(entry.name.to_ascii_lowercase(), entry.texture.clone());
    }

    let road_segments = env
        .road_segments
        .iter()
        .map(|r| {
            let texture_name = road_textures
                .get(&r.template_name.to_ascii_lowercase())
                .cloned();
            // Convert C++ Z-up `[x, y, z]` to Three.js Y-up `[x, z, y]`.
            let from = [r.from[0], r.from[2], r.from[1]];
            let to = [r.to[0], r.to[2], r.to[1]];
            WireRoadSegment {
                template_name: r.template_name.clone(),
                texture_name,
                from,
                to,
                width: r.width,
                width_in_texture: r.width_in_texture,
                road_type_id: r.road_type_id,
                start_is_angled: r.start_is_angled,
                start_is_join: r.start_is_join,
                end_is_angled: r.end_is_angled,
                end_is_join: r.end_is_join,
                curve_radius: r.curve_radius,
            }
        })
        .collect();

    let bridge_segments = env
        .bridge_segments
        .iter()
        .map(|b| WireBridgeSegment {
            start: b.start,
            end: b.end,
            width: b.width,
            template_name: b.template_name.clone(),
        })
        .collect();

    // PresentationWaterArea stores C++ Z-up `[x, y, z]`; convert to Y-up `[x, z, y]`.
    let water_areas = env
        .water_areas
        .iter()
        .map(|wa| WireWaterArea {
            points: wa.points.iter().map(|&[x, y, z]| [x, z, y]).collect(),
            is_river: wa.is_river,
            river_start: wa.river_start,
        })
        .collect();

    let tod_index = env.terrain_water_rules.time_of_day.clamp(0, 5) as usize;
    let wsetting = env
        .terrain_water
        .settings
        .get(tod_index)
        .or_else(|| env.terrain_water.settings.first());
    let mut surface_color = wsetting.map_or([0.12, 0.34, 0.46, 0.80], |s| {
        [
            s.surface_color.0,
            s.surface_color.1,
            s.surface_color.2,
            s.surface_color.3,
        ]
    });
    if surface_color[0] + surface_color[1] + surface_color[2] < 0.02 {
        surface_color = [0.12, 0.34, 0.46, 0.80];
    }
    let water_rules = WireWaterRules {
        water_height: env.terrain_water_rules.position[2],
        surface_color,
        standing_water_color: [
            env.terrain_water.standing_water_color.0,
            env.terrain_water.standing_water_color.1,
            env.terrain_water.standing_water_color.2,
            1.0,
        ],
        transparent_water_depth: env.terrain_water.transparent_water_depth,
        min_water_opacity: env.terrain_water.min_water_opacity,
        additive_blending: env.terrain_water.additive_blending,
        standing_water_texture: env.terrain_water.standing_water_texture.clone(),
        water_texture: wsetting.map_or_else(String::new, |s| s.texture_name.clone()),
        water_repeat_count: wsetting.map_or(1, |s| s.water_repeat_count),
    };

    let authored_scorches = env
        .authored_scorches
        .iter()
        .map(|s| WireScorch {
            location: s.location,
            radius: s.radius,
            kind: s.kind,
        })
        .collect();

    let object_lights: Vec<WireGlobalLight> = env
        .object_global_lights
        .iter()
        .filter_map(|l| l.as_ref().map(convert_global_light))
        .collect();
    let terrain_lights: Vec<WireGlobalLight> = env
        .terrain_global_lights
        .iter()
        .filter_map(|l| l.as_ref().map(convert_global_light))
        .collect();

    let primary_obj = env.primary_object_lighting.as_ref();
    let mut sun_direction = primary_obj
        .map(|l| l.render_light_pos())
        .or(env.sun_direction)
        .unwrap_or([-0.45, 0.82, -0.35]);
    // Convert downward light-travel vector into vector pointing TO the sun.
    if sun_direction[1] < 0.0 {
        sun_direction = [-sun_direction[0], -sun_direction[1], -sun_direction[2]];
    }
    let sun_color = primary_obj
        .map(|l| l.diffuse)
        .or(env.sun_color)
        .unwrap_or([0.95, 0.90, 0.80]);
    let ambient_color = primary_obj
        .map(|l| l.ambient)
        .or(env.ambient_color)
        .unwrap_or([0.38, 0.42, 0.48]);

    let fog_start = env.fog_start.unwrap_or(0.0);
    let fog_end = env.fog_end.unwrap_or(0.0);
    let fog = WireFog {
        enabled: fog_end > fog_start && env.fog_color.is_some(),
        color: env.fog_color.unwrap_or([0.62, 0.70, 0.78]),
        start: fog_start,
        end: fog_end,
    };

    let display_name = if env.map_name.contains('/') || env.map_name.contains('\\') || env.map_name.is_empty() {
        map_path
            .replace('\\', "/")
            .rsplit('/')
            .next()
            .unwrap_or(map_path)
            .trim_end_matches(".map")
            .trim_end_matches(".MAP")
            .to_string()
    } else {
        env.map_name.clone()
    };

    WireWorld {
        world_revision,
        map_name: display_name,
        map_path: map_path.to_string(),
        world_min: env.world_min,
        world_max: env.world_max,
        initial_camera_position: env
            .initial_camera_position
            .or_else(|| pf.local.team_base_position.map(|v| v.to_array())),
        is_snow: env.is_snow,
        is_night: env.is_night,
        heightmap,
        texture_classes,
        road_segments,
        bridge_segments,
        water_areas,
        water_rules,
        authored_scorches,
        props,
        lighting: WireLighting {
            sun_direction,
            sun_color,
            ambient_color,
            object_lights,
            terrain_lights,
        },
        fog,
        skybox_enabled: env.skybox_enabled,
        skybox_textures: env.skybox_textures.clone(),
        clear_alpha: env.clear_alpha,
        fog_alpha: env.fog_alpha,
        infantry_light_scale: env.infantry_light_scale.unwrap_or(1.0),
        use_3way_terrain_blends: env.use_3way_terrain_blends.unwrap_or(0) != 0,
    }
}

/// Dedicated simulation driver loop running on a 64 MB stack thread (matching
/// `parallel_harness::HARNESS_THREAD_STACK`).
pub fn run_sim_thread(
    mut session: SimSession,
    state: Arc<SharedBridgeState>,
    mut command_rx: tokio::sync::mpsc::UnboundedReceiver<ClientCommand>,
) {
    let mut pending_world = None;
    let mut last_step = Instant::now();
    let mut accum = Duration::ZERO;
    let base_interval = Duration::from_nanos(33_333_333); // 30 Hz logic

    loop {
        // Drain pending client commands first for snappy feel.
        let mut stepped = false;
        while let Ok(cmd) = command_rx.try_recv() {
            let mut assets = state.assets.lock();
            match session.apply_command(cmd, &mut assets) {
                Ok((name, maybe_world, detail)) => {
                    if let Some(world) = maybe_world {
                        pending_world = Some(world);
                    }
                    let _ = state.event_tx.send(crate::wire::ServerMessage::Ack {
                        command: name,
                        ok: true,
                        detail,
                    });
                    stepped = true;
                }
                Err(err) => {
                    warn!("Bridge command error: {err}");
                    let _ = state.event_tx.send(crate::wire::ServerMessage::Error {
                        message: err.to_string(),
                    });
                }
            }
        }

        let now = Instant::now();
        let dt = now.saturating_duration_since(last_step).min(Duration::from_millis(200));
        last_step = now;

        let mut advance = false;
        if !session.sim_paused {
            let scaled = base_interval.div_f32(session.sim_speed.max(0.25));
            accum += dt;
            if accum >= scaled {
                accum = accum.saturating_sub(scaled).min(scaled * 2);
                advance = true;
            }
        }

        if advance || stepped || pending_world.is_some() {
            let mut assets = state.assets.lock();
            match session.tick_and_snapshot(advance, &mut assets) {
                Ok(frame) => {
                    let status = session.status(&assets);
                    drop(assets);
                    *state.status.write() = status;
                    state.view.write().publish(pending_world.take(), frame, &state.event_tx);
                }
                Err(err) => {
                    drop(assets);
                    warn!("Bridge snapshot error: {err}");
                    std::thread::sleep(Duration::from_millis(8));
                }
            }
        } else {
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}

/// Helper for direct synchronous tests of model serialization.
#[allow(dead_code)]
pub fn load_model_for_test(assets: &mut BridgeAssets, name: &str) -> Option<Arc<WireW3DModel>> {
    assets.load_model(name)
}
