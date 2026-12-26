use crate::{
    actors::{Actors, Role},
    assets::BridgeAssets,
    field::{self, Field, Point, SCALE, SEPARATION},
    rangers::{self, Squad},
    session,
    wire::WireWorld,
};
use anyhow::{Context, Result, anyhow, ensure};
use generals_main::parallel_harness::{HeadlessSkirmish, SharedSkirmishAssets};
use glam::{Vec2, Vec3};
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
pub const UNIT_MODELS: [&str; 9] = [
    "UVTechTrck",
    "UVComBike",
    "UVLiteTank",
    "UVBATTBUS",
    "AVAmbulance",
    "UVRockBug",
    "UVRadarVan",
    "NVOvrlrd",
    "UIRGrd_SKN",
];
const MAPS: [&str; 6] = [
    "Tournament Desert",
    "Lone Eagle",
    "Green Pastures",
    "Bitter Winter",
    "BarrenBadlands",
    "Dark Mountain",
];

pub struct Operation {
    pub sim: HeadlessSkirmish,
    pub battle: Battle,
    pub world: WireWorld,
    pub origin: [f32; 2],
    actors: Actors,
    squads: Vec<Squad>,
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
        let mission = crate::routes::operations().swap_remove(id);
        let map = MAPS[if id == 0 { 4 } else { mission.biome }];
        let path = format!("Maps/{map}/{map}.map");
        let mut sim = shared
            .start_map(&path, 700 + id as u32)
            .map_err(|e| anyhow!("{e}"))?;
        let pf = sim
            .build_presentation_frame(0)
            .map_err(|e| anyhow!("{e}"))?;
        let world = session::build_wire_world(&pf, &path, revision, vec![], assets);
        ensure!(world.heightmap.is_some(), "No retail terrain for {map}");
        let field = Field::survey_map(&world, &mission)?;
        let origin = field.origin;
        let mut battle = field::battle(mission, mode);
        let saved: Value = serde_json::from_str(save).unwrap_or(Value::Null);
        let mut locations = if let Some(sites) = saved.get("sites") {
            serde_json::from_value::<Vec<Point>>(sites.clone())
                .map_err(|_| anyhow!("Invalid checkpoint"))?
        } else {
            let mut pts = vec![];
            for &pad in &battle.map().pads {
                pts.push(
                    field
                        .survey(pad, &pts)
                        .context("No space for a foundation")?,
                );
            }
            pts
        };
        ensure!(
            locations.len() >= battle.map().pads.len() && locations.len() <= 64,
            "Invalid checkpoint"
        );
        // The new compound can cover former foundations. Keep the slot,
        // upgrades and crew, moving only affected legacy sites to clear land.
        let legacy = saved.get("sites").is_some() && saved.get("layout").is_none();
        if legacy {
            let mut reserved: Vec<_> = locations
                .iter()
                .copied()
                .filter(|p| field.bonus(*p).is_some())
                .collect();
            for point in &mut locations {
                if field.bonus(*point).is_none() {
                    *point = field
                        .survey(*point, &reserved)
                        .context("Invalid checkpoint")?;
                    reserved.push(*point);
                }
            }
        }
        for (i, &point) in locations.iter().enumerate() {
            let bonus = field.bonus(point).context("Invalid checkpoint")?;
            ensure!(battle.set_site(i, point, bonus), "Invalid checkpoint");
        }
        if !save.is_empty() {
            let plan = saved.get("plan").and_then(|p| p.as_str()).unwrap_or(save);
            ensure!(battle.restore(plan), "Invalid checkpoint");
            for (i, t) in battle.state().plan.towers.iter().enumerate() {
                ensure!(
                    t.is_none() || clear(&battle, locations[i], Some(i)),
                    "Invalid checkpoint"
                );
            }
        }
        let mut squads = vec![];
        rangers::sync(&mut squads, &mut battle, &field.roads);
        for squad in &mut squads {
            if let Some(point) = saved["rallies"].get(squad.source.to_string()) {
                let p = serde_json::from_value::<Point>(point.clone())
                    .map_err(|_| anyhow!("Invalid checkpoint"))?;
                let distance = field::nearest(&field.roads, p).2;
                // Old checkpoints stored only the goal. The derrick was
                // the only legal order off the road and may have moved.
                // Copper Bend kept its derrick but rerouted the last bend.
                if p == field.landmarks[0] || (legacy && id != 0 && distance >= 2.14) {
                    squad.guard(field.landmarks[0], true);
                    continue;
                }
                ensure!(
                    distance < 0.01 || (legacy && id == 0 && distance <= 2.16),
                    "Invalid checkpoint"
                );
                squad.order(&field.roads, p, true);
            }
        }
        ensure!(
            squads.iter().filter(|s| s.guarding).count() <= 1,
            "Invalid checkpoint"
        );
        let actors = Actors::new(&mut sim, &battle, field, &squads)?;
        Ok(Self {
            sim,
            battle,
            actors,
            world,
            origin,
            squads,
        })
    }
    pub fn checkpoint(&self) -> String {
        let plan = self.battle.checkpoint();
        if plan.is_empty() {
            return plan;
        }
        let mut rallies = json!({});
        for team in &self.squads {
            rallies[team.source.to_string()] = json!(team.goal);
        }
        json!({"layout":2,"plan":plan,"rallies":rallies,"sites":self.battle.map().pads}).to_string()
    }
    pub fn sync(&mut self) -> Result<()> {
        rangers::sync(&mut self.squads, &mut self.battle, &self.actors.field.roads);

        self.actors.sync(&mut self.sim, &self.battle, &self.squads)
    }
    pub fn order(&mut self, cmd: &str, a: usize, b: usize, p: Point) -> bool {
        let plan = &self.battle.state().plan;
        if !matches!(plan.phase, Phase::Active | Phase::Plan) {
            return self.battle.act(cmd, a, b, p);
        }
        let field = &self.actors.field;
        let mut dest = b;
        if cmd == "guard" {
            if self.squads.iter().any(|s| s.guarding) {
                return false;
            }
            let Some(team) = self.squads.iter_mut().find(|s| s.source == a) else {
                return false;
            };
            team.guard(field.landmarks[0], plan.phase == Phase::Plan);
            return true;
        }
        if cmd == "rally" {
            let Some(team) = self.squads.iter_mut().find(|s| s.source == a) else {
                return false;
            };
            if field::nearest(&field.roads, p).2 > 2.2 {
                return false;
            }
            team.order(&field.roads, p, plan.phase == Phase::Plan);
            return true;
        }
        if matches!(cmd, "deploy" | "transfer") {
            let Some(bonus) = field.bonus(p) else {
                return false;
            };
            if !clear(&self.battle, p, None) {
                return false;
            }
            if cmd == "deploy" && switchback::COST.get(b).is_none_or(|cost| *cost > plan.cash) {
                return false;
            }
            if cmd == "transfer"
                && (plan.towers.get(a).is_none_or(|t| t.is_none())
                    || self.battle.state().swap_cd > 0)
            {
                return false;
            }
            dest = plan
                .towers
                .iter()
                .enumerate()
                .filter(|(_, t)| t.is_none())
                .min_by_key(|(i, _)| {
                    (Vec2::from(self.battle.map().pads[*i]).distance_squared(p.into()) * 100.)
                        as u32
                })
                .map_or(plan.towers.len(), |(i, _)| i);
            if dest >= 64 || !self.battle.set_site(dest, p, bonus) {
                return false;
            }
            if cmd == "deploy" {
                return self.battle.act("build", dest, b, p);
            }
        }
        if cmd == "build"
            && self
                .battle
                .map()
                .pads
                .get(a)
                .is_none_or(|&point| !clear(&self.battle, point, None))
        {
            return false;
        }
        if matches!(cmd, "transfer" | "swap") {
            if self
                .battle
                .map()
                .pads
                .get(dest)
                .is_none_or(|&point| !clear(&self.battle, point, Some(dest)))
            {
                return false;
            }
            if !self.battle.act("swap", a, dest, p) {
                return false;
            }
            rangers::transfer(&mut self.squads, a, dest);
            return true;
        }
        self.battle.act(cmd, a, b, p)
    }
    pub fn advance(&mut self, steps: u32) -> Result<()> {
        for _ in 0..steps {
            if self.battle.state().plan.phase != Phase::Active {
                break;
            }
            rangers::tick(&mut self.squads, &mut self.battle);
            self.battle.advance(1);
            self.sim.advance();
            self.sync()?;
        }
        Ok(())
    }
    pub fn start_info(&self) -> Value {
        let mut info = json!({"map":self.battle.map(),"origin":self.origin,"scale":SCALE,"world":self.world,"landmarks":self.actors.field.landmarks,"sites":self.actors.field.sites,"bonus":field::BONUS,"spacing":SEPARATION,"income":rangers::income(&self.battle)});
        info["map"]["roads"] = json!(self.actors.field.roads);
        info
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
                Role::Ranger(source, k) => ("ranger", source * 3 + k, "AIRngr_SKN", 0, 1., 0., 1),
                Role::Sentry(i) => ("sentry", i, "AIRngr_SKN", 0, 1., 0., 1),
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
                    let kind = self.battle.map().waves[p.wave].spawns[i].kind;
                    let hp = state
                        .units
                        .iter()
                        .find(|u| u.id == i)
                        .map_or(1., |u| u.hp / u.max);
                    ("unit", i, UNIT_MODELS[kind], 1, hp, 0., 1)
                }
            };
            let template = match role {
                Role::Base => "AmericaCommandCenter",
                Role::Ranger(_, _) => "AmericaInfantryRanger",
                Role::Sentry(_) => "AmericaInfantryRanger",
                Role::Tower(i) => crate::actors::TOWERS[p.towers[i].as_ref().unwrap().kind],
                Role::Unit(i) => {
                    crate::actors::ENEMIES[self.battle.map().waves[p.wave].spawns[i].kind]
                }
            };
            let infantry = matches!(tag, "ranger" | "sentry") || key == UNIT_MODELS[field::REBEL];
            let moving = tag == "unit" || infantry;
            let firing = (infantry && host.status.is_firing_weapon)
                || tag == "tower"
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
                "objectType":if infantry{"infantry"}else if moving{"vehicle"}else{"structure"},"buildingType":null,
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
            point.y = self.actors.field.at(Vec2::new(x, z));
            // The W3D smoke plume extends past the impact. Keep repeated
            // shells small enough to read the infantry on either shoulder.
            let radius = match event.0 {
                6 => 15.,
                8 => event.3 * SCALE,
                _ => (event.3 * SCALE * 0.6).min(30.),
            };
            blasts.push(
                json!({"id":tick as u64*1024+blasts.len() as u64,"center":point.to_array(),
                "radius":radius,"spawnFrame":tick}),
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
            json!({"frame":frame,"state":state,"shop":shop,"rating":self.battle.rating(),"save":self.checkpoint(),"pads":self.battle.map().pads,"squads":self.squads}),
        )
    }
}

fn clear(battle: &Battle, p: Point, except: Option<usize>) -> bool {
    battle.state().plan.towers.iter().enumerate().all(|(i, t)| {
        Some(i) == except
            || t.is_none()
            || Vec2::from(p).distance(battle.map().pads[i].into()) >= SEPARATION
    })
}
