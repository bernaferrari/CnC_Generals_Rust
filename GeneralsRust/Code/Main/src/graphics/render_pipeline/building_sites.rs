//! Every building site on the field, from the first plan to the last plank.
//! Takes in what the simulation says, once per collected scene, and hands out
//! what to draw. A site outlives its building: a fence is still folded up, and
//! wreckage still lies about, when the simulation has long forgotten it.
use super::field_model::crane::Plot;
use super::field_model::site::{Neighbour, Prop, Site};
use super::field_model::worksite::Style;
use crate::fow_rendering::{ObjectVisibility, PresentationFowGrid};
use crate::game_logic::ObjectId;
use crate::graphics::render_item::{PoseSource, RenderItem};
use crate::presentation_frame::building_life::{ease, Facts, Look, Stage};
use crate::presentation_frame::PresentationFrame;
use game_engine::common::fast_hash::FxHashMap;
use glam::{Mat4, Vec2, Vec3};

struct Standing {
    site: Site,
    /// Any mesh of the building, to take light and visibility from.
    model: Option<RenderItem>,
    /// Its walls as they were last drawn. When it is called off they are taken
    /// down although the building is gone.
    shell: Vec<RenderItem>,
    at: Vec3,
    height: f32,
    wide: f32,
}

#[derive(Default)]
pub(super) struct Sites {
    sites: FxHashMap<ObjectId, Standing>,
    /// Until when everything has moved on.
    shown: f64,
    killed: Vec<ObjectId>,
    props: Vec<Prop>,
    around: Vec<(ObjectId, Neighbour)>,
}

/// Height that the walls have reached. They follow once the scaffolding
/// stands, and are painted by the time it comes down.
pub(super) fn cladding(at: f32, height: f32, look: &Look) -> f32 { at + look.walls * (height + 37.) - 9. }

/// What a site shows of its own building.
pub(super) fn front(at: f32, height: f32, look: &Look, id: ObjectId) -> (f32, u32) {
    // The upper bits tell sites apart: build order, panels, steel.
    let steel = look.steel * (height + 6.);
    (cladding(at, height, look), 1 | (steel.clamp(0., 255.) as u32) << 8 | (id.0.wrapping_mul(0x9E37_79B9) >> 16) << 16)
}

impl Sites {
    /// Buildings that were killed since the last scene.
    pub(super) fn killed(&mut self, ids: impl Iterator<Item = ObjectId>) { self.killed.extend(ids); }

    pub(super) fn look(&self, id: ObjectId) -> Option<(Stage, Look)> { self.sites.get(&id).map(|s| (s.site.life.stage, s.site.look)) }

    /// Its model has to be traced for the scaffolding.
    pub(super) fn wants(&self, id: ObjectId) -> bool { self.sites.get(&id).is_some_and(|s| !s.site.traced()) }

    pub(super) fn trace(&mut self, id: ObjectId, item: &RenderItem, trace: impl FnOnce(&Plot) -> Vec<Plot>) {
        let Some(s) = self.sites.get_mut(&id) else { return };
        s.site.trace(trace(&s.site.plot()));
        let mut item = item.clone();
        item.material = Default::default();
        item.field_skin = true;
        item.construction_front = None;
        item.set_mesh_local_transform(Mat4::IDENTITY);
        s.model = Some(item);
    }

    /// Keep what the building at `id` just drew.
    pub(super) fn keep(&mut self, id: ObjectId, items: &[RenderItem]) {
        let Some(s) = self.sites.get_mut(&id) else { return };
        s.shell.clear();
        s.shell.extend(items.iter().filter(|i| i.construction_front.is_some_and(|f| f.1 & 255 == 1)).cloned());
    }

    pub(super) fn hear(&mut self, frame: &PresentationFrame, tick: f64, ground: &dyn Fn(Vec3) -> Option<f32>) {
        if tick + 30. < self.shown { self.sites.clear(); }
        let secret = |o: &crate::presentation_frame::RenderableObject| !frame.fow_shell_bypass && o.construction.under_construction && o.construction.construction_percent <= 0. && !frame.is_owned_by_local(o);
        for o in &frame.objects {
            if !(o.construction.under_construction || o.construction.sold) || !o.is_structure || o.destroyed || !o.motion.stride_from_speed || self.sites.contains_key(&o.id) { continue; }
            let half = o.bounds.pick_box_half_extents.map_or(Vec2::splat(o.bounds.selection_radius * 0.8), Into::into);
            let plot = Plot { at: o.position, yaw: o.orientation, half, height: o.bounds.max_height_above_position };
            let facts = Facts { under_construction: o.construction.under_construction, sold: o.construction.sold, killed: false, gone: false, secret: secret(o), percent: o.construction.construction_percent.clamp(0., 1.) };
            self.sites.insert(o.id, Standing {
                site: Site::new(plot, Style::of(&o.template_name), o.id.0.wrapping_mul(0x9E37_79B9), facts),
                model: None, shell: Vec::new(), at: o.position, height: o.bounds.max_height_above_position, wide: half.length(),
            });
        }
        if self.sites.is_empty() { self.shown = tick; self.killed.clear(); return; }
        self.around.clear();
        self.around.extend(frame.objects.iter().filter(|o| (o.is_structure || o.is_mobile) && !o.destroyed).map(|o| {
            let half = o.bounds.pick_box_half_extents.map_or(Vec2::splat(o.bounds.selection_radius * 0.8), Into::into);
            let name = &o.template_name;
            (o.id, Neighbour {
                plot: Plot { at: o.position, yaw: o.orientation, half, height: o.bounds.max_height_above_position },
                building: o.is_structure, builder: !o.is_structure && (name.contains("Dozer") || name.contains("dozer")),
            })
        }));
        for (id, s) in &mut self.sites {
            let row = frame.objects.by_id(*id);
            let killed = self.killed.contains(id) || row.is_some_and(|o| o.destroyed && o.health_current <= 0.01);
            let facts = row.map_or(Facts { gone: true, killed, ..Facts::default() }, |o| Facts {
                under_construction: o.construction.under_construction, sold: o.construction.sold, killed, gone: o.destroyed, secret: secret(o), percent: o.construction.construction_percent.clamp(0., 1.),
            });
            let (at, wide) = (s.at, s.wide + 260.);
            s.site.hear(facts, self.around.iter().filter(|n| n.0 != *id && n.1.plot.at.distance_squared(at) < wide * wide).map(|n| n.1));
        }
        self.killed.clear();
        self.pass(tick, ground);
        // Whatever is done and tidied up is an ordinary building again.
        let sold = |id| frame.objects.by_id(id).is_some_and(|o| o.construction.sold);
        self.sites.retain(|id, s| !(s.site.over() || s.site.life.stage == Stage::Quiet && sold(*id)));
    }

    fn pass(&mut self, tick: f64, ground: &dyn Fn(Vec3) -> Option<f32>) {
        let mut dt = ((tick - self.shown) / f64::from(generals_sim::time::LOGIC_HZ)).clamp(0., 1.) as f32;
        self.shown = self.shown.max(tick);
        while dt > 1e-4 {
            let step = dt.min(1. / 30.);
            dt -= step;
            for s in self.sites.values_mut() { s.site.pass(step, ground); }
        }
    }

    pub(super) fn draw(&mut self, fog: Option<&PresentationFowGrid>, in_view: impl Fn(Vec3, f32) -> bool, mut show: impl FnMut(RenderItem)) {
        for (id, s) in &self.sites {
            let Some(model) = &s.model else { continue };
            let state = fog.map_or(PresentationFowGrid::CELL_VISIBLE, |f| f.state_at_world_xy(s.at.x, s.at.z));
            if state == PresentationFowGrid::CELL_HIDDEN || !in_view(s.at, s.wide + 70.) { continue; }
            let sight = if state == PresentationFowGrid::CELL_VISIBLE { ObjectVisibility::VISIBLE } else { ObjectVisibility::FOGGED };
            self.props.clear();
            s.site.props(&mut self.props);
            for (index, prop) in self.props.iter().enumerate() {
                let mut item = model.clone();
                item.model_name = prop.model.into();
                item.mesh_index = prop.part;
                item.material_key = prop.model.into();
                item.world_matrix = prop.at;
                item.world_position = prop.at.w_axis.truncate();
                item.fow_visibility = sight;
                item.set_presentation_opacity(prop.solid);
                item.pose_source = PoseSource::Site { id: id.0, prop: index as u32 };
                show(item);
            }
            if s.site.life.stage == Stage::Dropped && s.site.life.since < 1.5 {
                for item in &s.shell {
                    let mut item = item.clone();
                    item.construction_front = Some(front(s.at.y, s.height, &s.site.look, *id));
                    item.fow_visibility = sight;
                    show(item);
                }
            }
        }
    }

    /// Between two scenes only what moves is placed anew.
    pub(super) fn refresh(&mut self, tick: f64, items: &mut [RenderItem], ground: &dyn Fn(Vec3) -> Option<f32>) {
        if self.sites.is_empty() || tick <= self.shown { return; }
        self.pass(tick, ground);
        let mut now = None;
        for item in items {
            let PoseSource::Site { id, prop } = item.pose_source else { continue };
            if now != Some(id) {
                self.props.clear();
                let Some(s) = self.sites.get(&ObjectId(id)) else { continue };
                s.site.props(&mut self.props);
                now = Some(id);
            }
            // Whatever has been added or taken away waits for the next scene.
            let Some(prop) = self.props.get(prop as usize).filter(|p| p.part == item.mesh_index && *p.model == *item.model_name) else { continue };
            item.world_matrix = prop.at;
            item.world_position = prop.at.w_axis.truncate();
        }
    }
}

/// How far a gleam has run up a building that has just been finished.
pub(super) fn gleam(at: f32, height: f32, share: f32) -> (f32, u32) {
    (at - 6. + (height + 16.) * share, 6 | ((ease(0., 0.12, share) * (1. - ease(0.75, 1., share)) * 255.) as u32) << 8)
}

impl super::RenderPipeline {
    pub(super) fn hear_sites(&mut self, frame: Option<&PresentationFrame>) {
        let Some(frame) = frame.filter(|f| f.poses.enhanced_physics()) else {
            return;
        };
        let tick = self.interpolation.shown_tick(frame.frame.0);
        #[cfg(feature = "game_client")]
        let terrain = self.native_terrain.as_ref();
        let ground = |at: Vec3| -> Option<f32> {
            #[cfg(feature = "game_client")]
            if let Some(h) = terrain.and_then(|t| t.rendered_ground_height(at.x, at.z, None)) { return Some(h); }
            frame.world_env.sample_gameplay_terrain_height(at.x, at.z)
        };
        self.sites.hear(frame, tick, &ground);
    }

    pub(super) fn collect_sites(&mut self, frame: Option<&PresentationFrame>, frustum: &[super::CullingPlane; 6], camera: Vec3, bypass: bool) {
        let Some(frame) = frame else { return };
        let in_view = |at: Vec3, wide: f32| !frustum.iter().any(|p| p.normal.dot(at) + p.distance < -wide);
        let items = &mut self.render_items;
        self.sites.draw((!bypass).then_some(&frame.visibility.fow_grid), in_view, |mut item| {
            item.distance = item.world_position.distance(camera);
            items.push(item);
        });
    }

    #[cfg(feature = "game_client")]
    pub(super) fn refresh_sites(&mut self) {
        let Some(frame) = self.presentation_frame.as_deref() else { return };
        let tick = self.interpolation.shown_tick(frame.frame.0);
        let terrain = self.native_terrain.as_ref();
        let ground = |at: Vec3| terrain.and_then(|t| t.rendered_ground_height(at.x, at.z, None));
        self.sites.refresh(tick, &mut self.render_items, &ground);
    }
}
