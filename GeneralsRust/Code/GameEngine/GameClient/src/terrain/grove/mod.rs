//! Trees we grow ourselves. One mesh per habit is shared by every tree of it;
//! a tree on the map costs one small record. The tree stand (and the toppling
//! logic of palms) stays the only authority on how each one bends, breaks,
//! burns and falls. This module only shows it, and lets the leaves fly.
use glam::{Quat, Vec2, Vec3};
use std::collections::HashMap;

pub mod grow;
mod leaves;

pub use grow::Habit;

const KINDS: usize = Habit::ALL.len() * Habit::SIBLINGS;
/// Leaves per flurry. Every one is placed by the GPU from the record alone.
const FLURRY_LEAVES: u32 = 72;
const MAX_FLURRIES: usize = 128;
const FLURRY_SECONDS: f32 = 24.;

/// Everything a species adds to its habit. Colours are what the eye sees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Species {
    pub habit: Habit,
    pub tint: [f32; 3],
    pub bark: [f32; 3],
    pub snow: f32,
    /// Height the authored model reads at in the game world is kept; only
    /// the reach over height is ours, within what the map maker allowed for.
    pub burnt: bool,
}

const OAK: [f32; 3] = [0.35, 0.28, 0.21];
const PINE: [f32; 3] = [0.37, 0.26, 0.19];
const PALE: [f32; 3] = [0.84, 0.82, 0.76];

/// Know a tree by its authored model name. Anything else keeps its own mesh.
pub fn species(model: &str) -> Option<Species> {
    let name = model.trim().to_ascii_lowercase();
    let stem = name.strip_prefix("pt")?;
    let stem = stem.strip_prefix('x').unwrap_or(stem);
    if stem.starts_with("stump") {
        return None;
    }
    let burnt = stem.ends_with("_b");
    let stem = stem.trim_end_matches("_b");
    let digits: String = stem.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    let n: usize = digits.parse().unwrap_or(1);
    let numbered = |list: &[usize]| list.contains(&n);
    let extra = name.starts_with("ptx");
    use Habit::*;
    let (habit, tint, bark, snow) = if stem.starts_with("palm") {
        (Palm, [0.36, 0.47, 0.17], [0.47, 0.37, 0.27], false)
    } else if stem.starts_with("dogwod") {
        let tint = match n {
            3 => [0.62, 0.42, 0.14],
            4 => [0.64, 0.50, 0.22],
            5 => [0.32, 0.42, 0.20],
            6 => [0.30, 0.44, 0.13],
            _ => [0.37, 0.48, 0.14],
        };
        (Broad, tint, OAK, name.ends_with("_s"))
    } else if (stem.starts_with("oakfall") && n == 5)
        || (stem.starts_with("birch") && (4..=6).contains(&n))
        || (extra && (stem.starts_with("oak") || stem.starts_with("maple")) && numbered(&[3, 4]))
        || (stem.starts_with("pine") && !extra && n == 3)
    {
        let pale = stem.starts_with("birch");
        (Bare, if pale { [0.70, 0.68, 0.64] } else { [0.40, 0.33, 0.27] }, if pale { PALE } else { OAK }, stem.contains("_s") || !stem.starts_with("oakfall") && !stem.starts_with("pine"))
    } else if stem.starts_with("oakfall") {
        let tint = [
            [0.58, 0.34, 0.14], [0.62, 0.20, 0.10], [0.40, 0.52, 0.12], [0.72, 0.52, 0.10],
            [0.50, 0.36, 0.17], [0.66, 0.34, 0.11], [0.50, 0.46, 0.18], [0.60, 0.48, 0.14],
        ][(n.max(1) - 1) % 8];
        (Broad, tint, OAK, false)
    } else if stem.starts_with("oak") {
        (Broad, if numbered(&[6]) { [0.28, 0.50, 0.10] } else { [0.37, 0.50, 0.16] }, OAK, extra && numbered(&[3, 4]))
    } else if stem.starts_with("maple") {
        (Broad, if numbered(&[2, 6]) { [0.50, 0.56, 0.15] } else { [0.36, 0.50, 0.19] }, OAK, extra && numbered(&[3, 4]))
    } else if stem.starts_with("blossom") {
        (Broad, [0.84, 0.58, 0.62], [0.30, 0.22, 0.20], false)
    } else if stem.starts_with("orangetr") {
        (Broad, [0.26, 0.42, 0.10], OAK, false)
    } else if stem.starts_with("bon") {
        (Broad, [0.36, 0.46, 0.20], OAK, numbered(&[3, 4]))
    } else if stem.starts_with("birch") {
        (Airy, if n == 3 { [0.62, 0.60, 0.18] } else { [0.45, 0.55, 0.20] }, PALE, n >= 4)
    } else if stem.starts_with("wilow") {
        (Weeping, if n == 2 { [0.50, 0.58, 0.28] } else { [0.42, 0.52, 0.22] }, OAK, false)
    } else if stem.starts_with("cypress") || stem.starts_with("arb") {
        (Column, [0.25, 0.38, 0.14], PINE, false)
    } else if stem.starts_with("bamb") {
        (Bamboo, [0.46, 0.56, 0.20], [0.52, 0.58, 0.24], numbered(&[3, 4]))
    } else if stem.starts_with("bush") {
        let tint = match n {
            2 | 4 | 9 => [0.50, 0.44, 0.26],
            7 | 8 | 10 => [0.50, 0.48, 0.16],
            _ => [0.36, 0.45, 0.18],
        };
        (Bush, tint, OAK, (12..=14).contains(&n))
    } else if stem.starts_with("reed") {
        (Reed, [0.42, 0.52, 0.18], OAK, false)
    } else if stem.starts_with("fir") || stem.starts_with("pine") || stem.starts_with("spruce") {
        let snowy = stem.contains("_s") || extra && (n >= 6);
        (Fir, if n % 2 == 0 { [0.27, 0.37, 0.14] } else { [0.31, 0.41, 0.15] }, PINE, snowy)
    } else {
        return None;
    };
    Some(Species { habit, tint, bark, snow: f32::from(snow), burnt })
}

/// One tree, as the GPU reads it. World axes, Z up.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Stem {
    pub root: [f32; 3],
    pub height: f32,
    /// The trunk's turn away from upright.
    pub lean: [f32; 4],
    pub reach: f32,
    pub yaw: f32,
    /// Tip travel of the living wood over its height.
    pub bend: [f32; 2],
    /// Side the leaves were torn from, and how much.
    pub torn: [f32; 2],
    pub scorch_from: [f32; 2],
    pub tint: [f32; 3],
    pub charred: f32,
    pub bark: [f32; 3],
    /// Share of the leaves already burnt away.
    pub lost: f32,
    pub snow: f32,
    pub burning: f32,
    pub sway: f32,
    pub down: f32,
    /// Way the ash goes, how much of it has gone, and a spare.
    pub ash: [f32; 4],
}

impl Stem {
    /// Upright and unhurt.
    pub fn new(species: &Species, root: Vec3, yaw: f32, height: f32, reach: f32) -> Self {
        let aspect = species.habit.aspect();
        // No two alike, and never from the simulation's dice.
        let grain = (root.x * 1.731 - root.y * 2.173).sin();
        let warm = (root.x * 0.071 + root.y * 0.053).sin() * 0.06 + grain * 0.05;
        let [r, g, b] = species.tint;
        let light = 1. + 0.07 * (root.x * 0.917 + root.y * 1.373).sin();
        Self {
            root: root.to_array(),
            height: height * (1. + 0.09 * grain),
            lean: [0., 0., 0., 1.],
            reach: reach.clamp(height * aspect * 0.72, height * aspect * 1.3),
            yaw,
            bend: [0.; 2],
            torn: [0.; 2],
            scorch_from: [0.; 2],
            tint: [r * light * (1. + warm), g * light, b * light * (1. - warm)],
            charred: if species.burnt { 1. } else { 0. },
            bark: species.bark,
            lost: if species.burnt { 0.86 } else { 0. },
            snow: species.snow,
            burning: 0.,
            sway: 1. + (grain.abs() * 97.).floor() % 10.,
            down: 0.,
            ash: [0.; 4],
        }
    }

    /// Ash keeps every leaf where it was, until it blows away.
    pub fn turn_to_ash(&mut self, away: Vec2, amount: f32) {
        if amount > 0. {
            self.ash = [away.x, away.y, amount, 0.];
            self.charred = 1.;
            self.lost = 0.;
            self.torn = [0.; 2];
            self.burning = 0.;
            self.snow = 0.;
        }
    }

    pub fn tip(&self) -> Vec3 {
        Vec3::from_array(self.root) + Quat::from_array(self.lean) * Vec3::Z * self.height
    }
}

/// A burst of loose leaves. Drag, flutter and rest follow from its age.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Flurry {
    at: [f32; 3],
    born: f32,
    speed: [f32; 3],
    spread: f32,
    tint: [f32; 3],
    count: f32,
    ground: f32,
    tall: f32,
    size: f32,
    seed: f32,
}

#[derive(Debug, Clone, Copy)]
struct Seen {
    bend: Vec2,
    torn: f32,
    down: f32,
    up: f32,
    ash: f32,
    next: f32,
    visit: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Air {
    sun: [f32; 4],
    ambient: [f32; 4],
    diffuse: [f32; 4],
    sway: [[f32; 4]; crate::terrain::tree_buffer::MAX_SWAY_TYPES],
}

struct Gpu {
    trees: wgpu::RenderPipeline,
    loose: wgpu::RenderPipeline,
    leaves: wgpu::BindGroup,
    air: wgpu::Buffer,
    air_group: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// (first index, index count, first vertex) by habit and sibling.
    parts: Vec<(u32, u32, i32)>,
    stems: wgpu::Buffer,
    flurries: wgpu::Buffer,
}

#[derive(Default)]
pub struct Grove {
    /// Trees the unit renderer owns, such as palms. Refilled every collection.
    guests: Vec<(u32, Species, Stem)>,
    stand: Vec<(u32, Species, Stem)>,
    batches: [(u32, u32); KINDS],
    seen: HashMap<u32, Seen>,
    /// How snowy the ground round each tree is, read once where it stands.
    winter: HashMap<u32, ([f32; 2], f32)>,
    /// How far fallout or poison has killed each plant, and its healthy colour.
    blight: HashMap<u32, (f32, [f32; 3])>,
    looked: f32,
    visit: u32,
    flurries: Vec<Flurry>,
    /// Ash figures that came apart since the last frame: where, which way, how tall.
    ashes: Vec<(Vec3, Vec2, f32)>,
    gpu: Option<Gpu>,
}

fn kind(habit: Habit, root: [f32; 3]) -> usize {
    let sibling = ((root[0] * 0.37).floor() + (root[1] * 0.61).floor() * 3.).rem_euclid(Habit::SIBLINGS as f32);
    habit as usize * Habit::SIBLINGS + sibling as usize
}

impl Grove {
    pub fn clear_guests(&mut self) {
        self.guests.clear();
    }

    pub fn scatter_ash(&mut self, at: Vec3, away: Vec2, tall: f32) {
        self.ashes.push((at, away, tall));
    }

    pub fn plant(&mut self, id: u32, species: Species, stem: Stem) {
        self.guests.push((id | 1 << 31, species, stem));
    }

    pub fn is_empty(&self) -> bool {
        self.batches.iter().all(|b| b.1 == 0) && self.flurries.is_empty() && self.ashes.is_empty()
    }

    pub(super) fn set_stand(&mut self, trees: impl Iterator<Item = (u32, Species, Stem)>) {
        self.stand.clear();
        self.stand.extend(trees);
    }

    /// A tree belongs to the ground it grows in, whatever its model is called:
    /// deep in snow it carries snow, at the edge of it a dusting.
    fn winter(&mut self, snowy: impl Fn(f32, f32) -> bool) {
        for (id, _, stem) in self.stand.iter_mut().chain(&mut self.guests) {
            let at = [stem.root[0], stem.root[1]];
            let known = self.winter.entry(*id).or_insert(([f32::NAN; 2], 0.));
            if known.0 != at {
                let around = (0..12).filter(|&i| {
                    let p = Vec2::from(at) + Vec2::from_angle(i as f32 * 2.4) * (10. + 9. * i as f32);
                    snowy(p.x, p.y)
                }).count();
                *known = (at, (around as f32 / 8.).min(1.));
            }
            // Fire melts it, and ash never held any.
            if stem.ash[2] <= 0. { stem.snow = stem.snow.max(known.1) * (1. - stem.charred.min(1.)); }
        }
        if self.winter.len() > 8192 { self.winter.clear(); }
    }

    /// Plants in poisoned ground yellow, dry out and drop leaves within a few
    /// seconds. They do not come back when the poison goes.
    pub(super) fn wither(&mut self, now: f32, harm: impl Fn(Vec2) -> f32) {
        let dt = (now - self.looked).clamp(0., 0.5);
        self.looked = now;
        for (id, _, stem) in self.stand.iter_mut().chain(&mut self.guests) {
            let dose = harm(Vec2::new(stem.root[0], stem.root[1]));
            if dose < 0.06 && !self.blight.contains_key(id) { continue; }
            let (dead, _) = self.blight.entry(*id).or_insert((0., stem.tint));
            *dead = (*dead + dt * (0.5 * dose).min(0.3)).min(1.);
        }
        if self.blight.len() > 8192 { self.blight.clear(); }
    }

    /// The stand is read afresh each frame, healthy. Put the blight back on.
    fn sicken(&mut self) {
        if self.blight.is_empty() { return; }
        for (id, _, stem) in self.stand.iter_mut().chain(&mut self.guests) {
            let Some((dead, healthy)) = self.blight.get(id) else { continue };
            let straw = Vec3::new(0.62, 0.47, 0.27) * (0.45 + 0.55 * Vec3::from(*healthy).element_sum() / 3.);
            stem.tint = Vec3::from(*healthy).lerp(straw, 0.92 * *dead).to_array();
            stem.lost = stem.lost.max(0.42 * *dead * *dead);
        }
    }

    /// Compare every visible tree with how it stood last time. What moved it
    /// hard enough also shook leaves off.
    fn shed(&mut self, now: f32) {
        self.visit = self.visit.wrapping_add(1);
        self.flurries.retain(|f| (0. ..FLURRY_SECONDS).contains(&(now - f.born)));
        for (at, away, tall) in self.ashes.drain(..) {
            if self.flurries.len() == MAX_FLURRIES { self.flurries.remove(0); }
            self.flurries.push(Flurry {
                at: (at + Vec3::Z * 0.5 * tall).to_array(),
                born: now,
                speed: (away * 46.).extend(10.).to_array(),
                spread: 0.35 * tall,
                tint: [0.20, 0.185, 0.17],
                count: 40.,
                ground: at.z,
                tall: 0.4 * tall,
                size: 0.34,
                seed: (at.x * 0.13 + at.y * 0.29 + now).fract(),
            });
        }
        for (id, species, stem) in self.stand.iter().chain(&self.guests) {
            let bend = Vec2::from_array(stem.bend);
            let torn = Vec2::from_array(stem.torn).length();
            let up = (Quat::from_array(stem.lean) * Vec3::Z).z;
            let was = self.seen.insert(*id, Seen { bend, torn, down: stem.down, up, ash: stem.ash[2], next: 0., visit: self.visit });
            let Some(was) = was else { continue };
            let entry = self.seen.get_mut(id).expect("just inserted");
            entry.next = was.next;
            let jolt = bend - was.bend;
            let landed = stem.down > 0.5 && was.down < 0.5;
            let snapped = up < 0.999 && was.up >= 0.999;
            let mut share = ((jolt.length() - 0.018) * 7.).max(0.) + (torn - was.torn).max(0.) * 1.6;
            if landed {
                share = share.max(0.9);
            } else if snapped {
                share = share.max(0.45);
            }
            share *= 1. - stem.lost;
            // Flakes of an ash tree fly on long after its shape has gone.
            let ashen = stem.ash[2] > 0.;
            if ashen {
                let scattered = generals_sim::environment::landscape::ASH_STANDS;
                share = f32::from(was.ash < scattered && stem.ash[2] >= scattered);
            }
            if species.habit == Habit::Bare {
                share *= stem.snow * 0.6;
            }
            if share < 0.05 || (now < was.next && !landed) {
                continue;
            }
            entry.next = now + 0.3;
            let lift = if landed { 9. } else { 5. + 16. * share.min(1.) };
            let push = if ashen { Vec2::new(stem.ash[0], stem.ash[1]) * 60. } else { jolt * stem.height * 22. };
            let root = Vec3::from_array(stem.root);
            // Falling trees shed along the crown, wherever it is by now.
            let at = root.lerp(stem.tip(), 0.62);
            if self.flurries.len() == MAX_FLURRIES {
                self.flurries.remove(0);
            }
            let snow = stem.snow * 0.8;
            let burnt = stem.charred.min(1.) * 0.8;
            let needle = matches!(species.habit, Habit::Fir | Habit::Column);
            self.flurries.push(Flurry {
                at: at.to_array(),
                born: now,
                speed: (push.clamp_length_max(70.)).extend(lift).to_array(),
                spread: stem.reach * 0.8,
                tint: std::array::from_fn(|c| {
                    let green = if ashen { [0.30, 0.285, 0.27][c] } else { stem.tint[c] * (1. - burnt) + 0.10 * burnt };
                    green * (1. - snow) + 0.92 * snow
                }),
                count: (share.min(1.) * FLURRY_LEAVES as f32).ceil(),
                ground: root.z,
                tall: stem.height * 0.24 * up.max(0.2),
                size: if species.habit == Habit::Palm { 1.5 } else if needle { 0.55 } else { 0.95 },
                seed: (root.x * 0.13 + root.y * 0.29 + now).fract(),
            });
        }
        if self.seen.len() > 4096 {
            let visit = self.visit;
            self.seen.retain(|_, s| s.visit == visit);
        }
    }

    fn sort(&mut self) -> Vec<Stem> {
        let mut sorted: Vec<_> = self.stand.iter().chain(&self.guests).map(|(_, species, stem)| (kind(species.habit, stem.root), *stem)).collect();
        sorted.sort_by_key(|s| s.0);
        self.batches = [(0, 0); KINDS];
        for (i, &(kind, _)) in sorted.iter().enumerate() {
            let batch = &mut self.batches[kind];
            if batch.1 == 0 {
                batch.0 = i as u32;
            }
            batch.1 += 1;
        }
        sorted.into_iter().map(|s| s.1).collect()
    }
}

/// Rewrite a growing instance buffer.
fn refill(device: &wgpu::Device, queue: &wgpu::Queue, buffer: &mut wgpu::Buffer, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    if buffer.size() < bytes.len() as u64 {
        *buffer = instances(device, (bytes.len() as u64).next_power_of_two());
    }
    queue.write_buffer(buffer, 0, bytes);
}

fn instances(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Grove Instances"),
        size,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl super::TerrainVisualImpl {
    /// Trees of ours stand wherever the painted ground does.
    pub fn grove(&mut self) -> Option<&mut Grove> {
        Some(&mut self.vegetation.grove)
    }

    pub fn draws_species(&self, model: &str) -> Option<Species> {
        species(model)
    }

    /// Bring the trees to this frame's pose. A camera-only frame may arrive
    /// while a worker holds the stand; the last poses then stay as they are.
    pub fn sync_grove(&mut self) {
        let (Some(device), Some(queue)) = (self.gpu.device.clone(), self.gpu.queue.clone()) else {
            return;
        };
        if self.vegetation.grove.gpu.is_none() {
            self.vegetation.grove.gpu = self.build_grove(&device, &queue);
        }
        if self.vegetation.tree_buffer.stand.available() {
            self.vegetation.tree_buffer.set_grown(true);
            self.vegetation.grove.set_stand(self.vegetation.tree_buffer.grown_trees());
        }
        let mut grove = std::mem::take(&mut self.vegetation.grove);
        grove.winter(|x, y| self.impact_surface_at(x, y) == super::scorch_mesh::ImpactSurface::Snow);
        grove.sicken();
        self.vegetation.grove = grove;
        if self.vegetation.tree_buffer.stand.available() { self.vegetation.grove.shed(self.clock.time); }
        let stems = self.vegetation.grove.sort();
        let [light, ..] = self.current_tree_object_lights();
        let sun = Vec3::from_array(light.light_pos).normalize_or(Vec3::Z);
        let air = Air {
            sun: (-sun).extend(0.).to_array(),
            ambient: [light.ambient[0], light.ambient[1], light.ambient[2], 0.],
            diffuse: [light.diffuse[0], light.diffuse[1], light.diffuse[2], 0.],
            sway: self.vegetation.tree_buffer.sway_uniform().factors,
        };
        let grove = &mut self.vegetation.grove;
        let Some(gpu) = grove.gpu.as_mut() else { return };
        queue.write_buffer(&gpu.air, 0, bytemuck::bytes_of(&air));
        refill(&device, &queue, &mut gpu.stems, bytemuck::cast_slice(&stems));
        refill(&device, &queue, &mut gpu.flurries, bytemuck::cast_slice(&grove.flurries));
    }

    pub(super) fn record_grove(&self, pass: &mut wgpu::RenderPass<'_>, camera: &wgpu::BindGroup, shroud: &wgpu::BindGroup) {
        let Some(gpu) = self.vegetation.grove.gpu.as_ref().filter(|_| !self.vegetation.grove.is_empty()) else { return };
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, &gpu.leaves, &[]);
        pass.set_bind_group(2, shroud, &[]);
        pass.set_bind_group(3, &gpu.air_group, &[]);
        pass.set_pipeline(&gpu.trees);
        pass.set_vertex_buffer(0, gpu.vertices.slice(..));
        pass.set_vertex_buffer(1, gpu.stems.slice(..));
        pass.set_index_buffer(gpu.indices.slice(..), wgpu::IndexFormat::Uint16);
        for (&(first, count), &(start, indices, base)) in self.vegetation.grove.batches.iter().zip(&gpu.parts) {
            if count > 0 {
                pass.draw_indexed(start..start + indices, base, first..first + count);
            }
        }
        if !self.vegetation.grove.flurries.is_empty() {
            pass.set_pipeline(&gpu.loose);
            pass.set_vertex_buffer(0, gpu.flurries.slice(..));
            pass.draw(0..6 * FLURRY_LEAVES, 0..self.vegetation.grove.flurries.len() as u32);
        }
    }

    fn build_grove(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Gpu> {
        use wgpu::util::DeviceExt;
        let camera = self.gpu.terrain_camera_bind_group_layout.as_deref()?;
        let shroud = self.overlays.shroud_gpu.bind_layout.as_deref()?;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Grove"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../shaders/projected_shroud_sample.wgsl"),
                    include_str!("../../shaders/surface_lights.wgsl"),
                    include_str!("../shaders/terrain_camera.wgsl"),
                    include_str!("../shaders/surface_flow.wgsl"),
                    include_str!("../shaders/grove.wgsl"),
                )
                .into(),
            ),
        });
        let extent = |mip: usize, layers: u32| wgpu::Extent3d {
            width: (leaves::SIDE >> mip) as u32,
            height: (leaves::SIDE >> mip) as u32,
            depth_or_array_layers: layers,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Grove Leaves"),
            size: extent(0, leaves::LAYERS as u32),
            mip_level_count: leaves::MIPS as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (layer, mips) in leaves::paint().iter().enumerate() {
            for (mip, bytes) in mips.iter().enumerate() {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: mip as u32,
                        origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytes,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some((leaves::SIDE >> mip) as u32 * 4),
                        rows_per_image: None,
                    },
                    extent(mip, 1),
                );
            }
        }
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let leaf_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Grove Leaves"),
            entries: &[
                entry(0, wgpu::ShaderStages::FRAGMENT, wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                }),
                entry(1, wgpu::ShaderStages::FRAGMENT, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let leaf_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Grove Leaves"),
            layout: &leaf_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let air_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Grove Air"),
            entries: &[entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            })],
        });
        let air = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Grove Air"),
            size: size_of::<Air>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let air_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Grove Air"),
            layout: &air_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: air.as_entire_binding() }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Grove"),
            bind_group_layouts: &[Some(camera), Some(&leaf_layout), Some(shroud), Some(&air_layout)],
            immediate_size: 0,
        });
        use wgpu::VertexStepMode::{Instance, Vertex};
        let leaf = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32, 2 => Float32x3, 3 => Float32, 4 => Float32x4, 5 => Float32x4
        ];
        let stem = wgpu::vertex_attr_array![
            6 => Float32x4, 7 => Float32x4, 8 => Float32x4, 9 => Float32x4, 10 => Float32x4,
            11 => Float32x4, 12 => Float32x4, 13 => Float32x4
        ];
        let flurry = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4];
        let pipeline = |label, vs, fs, buffers: &[Option<wgpu::VertexBufferLayout>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    buffers,
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::TextureFormat::Bgra8Unorm.into())],
                }),
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: super::TERRAIN_PIPELINES_DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let trees = pipeline("Grove Trees", "vs_tree", "fs_tree", &[
            Some(wgpu::VertexBufferLayout { array_stride: size_of::<grow::Leaf>() as u64, step_mode: Vertex, attributes: &leaf }),
            Some(wgpu::VertexBufferLayout { array_stride: size_of::<Stem>() as u64, step_mode: Instance, attributes: &stem }),
        ]);
        let loose = pipeline("Grove Loose Leaves", "vs_loose", "fs_loose", &[
            Some(wgpu::VertexBufferLayout { array_stride: size_of::<Flurry>() as u64, step_mode: Instance, attributes: &flurry }),
        ]);
        let (mut vertices, mut indices, mut parts) = (Vec::new(), Vec::new(), Vec::new());
        for habit in Habit::ALL {
            for sibling in 0..Habit::SIBLINGS {
                let growth = grow::grow(habit, sibling);
                parts.push((indices.len() as u32, growth.indices.len() as u32, vertices.len() as i32));
                vertices.extend(growth.leaves);
                indices.extend(growth.indices);
            }
        }
        if indices.len() % 2 == 1 {
            indices.push(0);
        }
        let fixed = |label, contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage })
        };
        Some(Gpu {
            trees,
            loose,
            leaves: leaf_group,
            air,
            air_group,
            vertices: fixed("Grove Growth", bytemuck::cast_slice(&vertices), wgpu::BufferUsages::VERTEX),
            indices: fixed("Grove Growth", bytemuck::cast_slice(&indices), wgpu::BufferUsages::INDEX),
            parts,
            stems: instances(device, 1 << 15),
            flurries: instances(device, 1 << 13),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_name_their_species() {
        assert_eq!(species("PTPalm01").unwrap().habit, Habit::Palm);
        assert!(species("PTPalm03_B").unwrap().burnt);
        assert_eq!(species("PTXFIR07").unwrap().snow, 1.);
        assert_eq!(species("PTPine01").unwrap().snow, 0.);
        assert_eq!(species("PTXWILOW02").unwrap().habit, Habit::Weeping);
        assert!(species("PTStumpOak").is_none() && species("ABPwrPlant").is_none());
    }

    #[test]
    fn a_tree_takes_its_snow_from_the_ground_it_stands_in() {
        let pine = species("PTPine01").unwrap();
        let mut grove = Grove::default();
        let mut snow = |x: f32, charred: f32| {
            let stem = Stem { charred, ..Stem::new(&pine, Vec3::new(x, 0., 0.), 0., 30., 10.) };
            grove.set_stand(std::iter::once((1, pine, stem)));
            grove.winter(|x, _| x > 0.);
            grove.stand[0].2.snow
        };
        assert_eq!(snow(500., 0.), 1.);
        assert_eq!(snow(-500., 0.), 0.);
        assert!((0.2..1.).contains(&snow(0., 0.)), "a dusting where the snow ends");
        assert_eq!(snow(500., 1.), 0., "fire melts it");
    }

    #[test]
    fn plants_wither_in_poison_and_do_not_recover() {
        let oak = species("PTOak01").unwrap();
        let mut grove = Grove::default();
        let stem = Stem::new(&oak, Vec3::ZERO, 0., 30., 10.);
        grove.set_stand(std::iter::once((1, oak, stem)));
        for i in 0..100 { grove.wither(i as f32 * 0.1, |_| 0.8); }
        grove.sicken();
        let sick = grove.stand[0].2;
        assert!(sick.lost > 0.2 && sick.tint != stem.tint);
        grove.set_stand(std::iter::once((1, species("PTOak01").unwrap(), stem)));
        grove.wither(10.1, |_| 0.);
        grove.sicken();
        assert_eq!(grove.stand[0].2.tint, sick.tint);
    }

    #[test]
    fn a_gust_shakes_leaves_loose_but_a_breeze_does_not() {
        let oak = species("PTOak01").unwrap();
        let still = Stem::new(&oak, Vec3::new(40., 20., 10.), 0., 30., 14.);
        let mut grove = Grove::default();
        let mut step = |bend: f32, now: f32| {
            grove.set_stand(std::iter::once((1, oak, Stem { bend: [bend, 0.], ..still })));
            grove.shed(now);
            grove.flurries.len()
        };
        assert_eq!(step(0., 0.), 0);
        assert_eq!(step(0.01, 0.1), 0);
        assert_eq!(step(0.2, 0.2), 1);
        assert_eq!(step(0., 0.3), 1, "one flurry per blow");
        assert_eq!(step(0., 40.), 0, "leaves are gone in the end");
    }
}
