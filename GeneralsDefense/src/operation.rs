use crate::{
    actors::{Actors, Role},
    assets::BridgeAssets,
    session,
    wire::WireWorld,
};
use anyhow::{Context, Result, anyhow, ensure};
use generals_main::parallel_harness::{HeadlessSkirmish, SharedSkirmishAssets};
use glam::Vec3;
use serde_json::{Value, json};
use switchback::{Battle, Phase};

pub const TOWER_MODELS: [&str; 6] = [
    "NBGattling",
    "ABFIREBASE",
    "ABPatriotSW",
    "ABLaserTrt",
    "UBStingerS",
    "ABPatriot",
];
pub const UNIT_MODELS: [&str; 8] = [
    "UVTechTrck",
    "UVComBike",
    "UVLiteTank",
    "UVBATTBUS",
    "AVAmbulance",
    "UVRockBug",
    "UVRadarVan",
    "NVOvrlrd",
];
const MAPS: [&str; 6] = [
    "Tournament Desert",
    "Lone Eagle",
    "Green Pastures",
    "Bitter Winter",
    "BarrenBadlands",
    "Dark Mountain",
];
const SCALE: f32 = 25.0;

pub struct Operation {
    pub sim: HeadlessSkirmish,
    pub battle: Battle,
    pub world: WireWorld,
    pub origin: [f32; 2],
    actors: Actors,
}

impl Operation {
    pub fn new(
        shared: &SharedSkirmishAssets,
        assets: &BridgeAssets,
        revision: u64,
        id: usize,
        mode: usize,
        save: &str,
    ) -> Result<Self> {
        ensure!(id < 36 && mode < 3, "Unknown operation");
        let mut battle = Battle::open(id, mode);
        if !save.is_empty() {
            ensure!(battle.restore(save), "Invalid checkpoint")
        }
        let map = MAPS[battle.map().biome];
        let path = format!("Maps/{map}/{map}.map");
        let mut sim = shared
            .start_map(&path, 700 + id as u32)
            .map_err(|e| anyhow!("{e}"))?;
        let pf = sim
            .build_presentation_frame(0)
            .map_err(|e| anyhow!("{e}"))?;
        let world = session::build_wire_world(&pf, &path, revision, vec![], assets);
        ensure!(world.heightmap.is_some(), "No retail terrain for {map}");
        let origin = choose_ground(&sim, &world, id);
        let actors = Actors::new(&mut sim, &battle, origin, SCALE)?;
        Ok(Self {
            sim,
            battle,
            actors,
            world,
            origin,
        })
    }
    pub fn sync(&mut self) -> Result<()> {
        self.actors.sync(&mut self.sim, &self.battle)
    }
    pub fn advance(&mut self, steps: u32) -> Result<()> {
        for _ in 0..steps {
            if self.battle.state().plan.phase != Phase::Active {
                break;
            }
            self.battle.advance(1);
            self.sim.advance();
            self.sync()?;
        }
        Ok(())
    }
    pub fn start_info(&self) -> Value {
        json!({"map":self.battle.map(),"origin":self.origin,"scale":SCALE,"world":self.world})
    }
    pub fn snapshot(&mut self) -> Result<Value> {
        let pf = self
            .sim
            .build_presentation_frame(0)
            .map_err(|e| anyhow!("{e}"))?;
        let state = self.battle.state();
        let p = &state.plan;
        let mut objects = Vec::new();
        let mut events = Vec::new();
        for (id, role) in self.actors.ids() {
            let row = pf.objects.iter().find(|o| o.id == id);
            let host = self
                .sim
                .logic()
                .host_object(id)
                .context("Lost a scripted actor")?;
            let pos = row.map_or_else(|| host.get_position(), |o| o.position);
            let angle = row.map_or_else(|| host.get_orientation(), |o| o.orientation);
            let (tag, index, key, owner, hp, turret, level) = match role {
                Role::Base => (
                    "base",
                    0,
                    "ABBtCmdHQ",
                    0,
                    p.life as f32 / [20., 10., 12.][p.mode],
                    0.,
                    1,
                ),
                Role::Gate(i) => ("gate", i, "UBUndTunn", 1, 1., 0., 1),
                Role::Tower(i) => {
                    let t = p.towers[i].as_ref().context("Empty tower pad")?;
                    (
                        "tower",
                        i,
                        TOWER_MODELS[t.kind],
                        0,
                        1.,
                        (t.facing + angle).to_degrees(),
                        t.level,
                    )
                }
                Role::Unit(i) => {
                    let u = state
                        .units
                        .iter()
                        .find(|u| u.id == i)
                        .context("Lost a convoy member")?;
                    ("unit", i, UNIT_MODELS[u.kind], 1, u.hp / u.max, 0., 1)
                }
            };
            let template = match role {
                Role::Base => "AmericaCommandCenter",
                Role::Gate(_) => "GLATunnelNetworkNoSpawn",
                Role::Tower(i) => crate::actors::TOWERS[p.towers[i].as_ref().unwrap().kind],
                Role::Unit(i) => {
                    crate::actors::ENEMIES[state.units.iter().find(|u| u.id == i).unwrap().kind]
                }
            };
            let moving = tag == "unit";
            let firing = tag == "tower"
                && state
                    .events
                    .iter()
                    .any(|e| e.0 < 6 && e.1 == self.battle.map().pads[index]);
            if firing {
                events.push(json!({
                    "kind":"weaponDischarged","objectId":id.0,"targetId":null,
                    "position":pos.to_array(),"amount":null,"templateName":template,"destroyed":null
                }));
            }
            // W3D adds status tint to emissive light. A neutral actor needs zero.
            let tint = match role {
                Role::Tower(i) if p.towers[i].as_ref().is_some_and(|t| t.jammed) => {
                    [0.23, 0.025, 0.]
                }
                Role::Tower(i) if p.towers[i].as_ref().is_some_and(|t| t.boost > 0) => {
                    [0., 0.17, 0.13]
                }
                _ => [0.; 3],
            };
            let color = if owner == 0 {
                [0.10, 0.53, 1.0, 1.0]
            } else {
                [1.0, 0.10, 0.055, 1.0]
            };
            objects.push(json!({
                "id":id.0,"tdRole":tag,"tdIndex":index,
                "templateName":row.map_or(template,|r|r.template_name.as_str()),"modelKey":key,"drawModels":[],
                "position":pos.to_array(),"orientation":angle,"velocity":[0,0,0],"meshScale":1.0,
                "team":if owner==0{"America"}else{"GLA"},"ownerPlayerId":owner,"teamColor":color,
                "healthCurrent":hp*100.,"healthMax":100,"healthFraction":hp,"selected":false,
                "selectionRadius":if moving{10}else{22},"selectionFlashRemaining":0,"selectionFlashColor":null,
                "veterancy":(["rookie","rookie","veteran","elite"][level as usize]),
                "objectType":if moving{"vehicle"}else{"structure"},"buildingType":null,
                "isUnit":moving,"isStructure":!moving,"underConstruction":false,"constructionPercent":100,
                "maxHeightAbovePosition":if moving{18}else{36},"destroyed":false,"moving":moving&&host.status.moving,"attacking":firing,
                "isFiringWeapon":firing,"bodyDamageState":if hp<0.25{2}else if hp<0.55{1}else{0},
                "fowAlpha":1,"isExplored":1,"presentationOpacity":1,"effectivelyStealthed":false,"disguised":false,
                "turretAngleDeg":turret,"turretPitchDeg":0,"altTurretAngleDeg":turret,"altTurretPitchDeg":0,
                "toppleLeanRadians":0,"toppleDir":[0,0],"localLean":[0,0],"floatYaw":0,"floatPitch":0,"floatEnabled":false,
                "shadowsEnabled":true,"shadowTypeBits":1,"radarActive":true,"productionDoorPhase":0,"statusTint":tint,
                "moveDestination":null,"rallyPoint":null,"productionQueue":[]
            }));
        }
        let tick = self.sim.frame();
        let mut blasts = Vec::new();
        for event in &state.events {
            if !matches!(event.0, 1 | 5 | 6 | 8) {
                continue;
            }
            let [x, z] = event.2;
            let mut point = Vec3::new(self.origin[0] + x * SCALE, 0., self.origin[1] + z * SCALE);
            point.y = self
                .sim
                .logic()
                .terrain_height_at(point)
                .unwrap_or_default();
            blasts.push(
                json!({"id":tick as u64*1024+blasts.len() as u64,"center":point.to_array(),
                "radius":if event.0==6{15.}else{event.3*SCALE},"spawnFrame":tick}),
            );
        }
        let frame = json!({
            "objects":objects,"worldRevision":self.world.world_revision,"frame":tick,
            "timeSeconds":tick as f32/30.,"simPaused":p.phase!=Phase::Active,"simSpeed":1,
            "localPlayerId":0,"fowShellBypass":true,"fowRevision":0,"fowGrid":null,"projectiles":[],"missileWakes":[],"nuclearBursts":[],"bridgeDamage":[],"contamination":[],"windXz":[0.32,0.09],"groundBlasts":blasts,
            "particleSystems":[],"laserBeams":[],"sceneLines":[],"projectileStreams":[],"floatingTexts":[],
            "damageFields":[],"destructions":[],"events":events,"dynamicLights":[],
            "cameraCommands":{"focus":null,"zoom":null,"pitch":null,"rotate":null,"shakers":[],"bwMode":null,"fadeType":0,"fadeIntensity":0,"fadeDiffuse":0},
            "hud":{"localSupplies":p.cash,"selected":[],"players":[],"matchOver":matches!(p.phase,Phase::Won|Phase::Lost)}
        });
        let shop: Vec<_> = (0..p.towers.len())
            .map(|i| {
                [
                    self.battle.price(i) as f32,
                    self.battle.refund(i) as f32,
                    self.battle.radius(i),
                ]
            })
            .collect();
        let state: Value = serde_json::from_str(&self.battle.frame())?;
        Ok(
            json!({"frame":frame,"state":state,"shop":shop,"rating":self.battle.rating(),"save":self.battle.checkpoint()}),
        )
    }
}

// Select a reasonably level patch within each map's authored playable area.
// Keep all roads at full scale and avoid large elevation changes under buildings.
fn choose_ground(sim: &HeadlessSkirmish, world: &WireWorld, id: usize) -> [f32; 2] {
    if id == 0 {
        return [1091. - 16. * SCALE, 634. - 9. * SCALE];
    }
    let width = 32. * SCALE;
    let height = 18. * SCALE;
    let mut best = (f32::MAX, [world.world_min[0], world.world_min[2]]);
    for i in 0..=12 {
        for j in 0..=12 {
            let ox = world.world_min[0]
                + 50.
                + (world.world_max[0] - world.world_min[0] - width - 100.) * i as f32 / 12.;
            let oz = world.world_min[2]
                + 50.
                + (world.world_max[2] - world.world_min[2] - height - 100.) * j as f32 / 12.;
            let mut low = f32::MAX;
            let mut high = f32::MIN;
            for x in 0..=12 {
                for z in 0..=8 {
                    let p = Vec3::new(ox + width * x as f32 / 12., 0., oz + height * z as f32 / 8.);
                    let y = sim.logic().terrain_height_at(p).unwrap_or_default();
                    low = low.min(y);
                    high = high.max(y);
                }
            }
            let penalty = if low <= 0. { 500. } else { 0. };
            let score =
                (high - low) + penalty + ((i * 57 + j * 311 + id * 173) % 257) as f32 * 0.025;
            if score < best.0 {
                best = (score, [ox, oz]);
            }
        }
    }
    best.1
}
