// Procedural offline battlefield used automatically when `generals-three-bridge`
// is not running (or with `?demo=1`), so shaders, lighting, water, and UI can be
// prototyped instantly without starting the Rust engine.

import { resolveTraceModelKey } from './TracePlayer.ts';
import {
  encodeFloat32,
  encodeInt16,
  encodeUint8,
  type ClientCommand,
  type WireEvent,
  type WireFrame,
  type WireObject,
  type WireWorld,
  type WireWorldProp,
} from './types.ts';

interface DemoUnit {
  id: number;
  templateName: string;
  objectType: string;
  isUnit: boolean;
  isStructure: boolean;
  team: string;
  ownerPlayerId: number;
  teamColor: [number, number, number, number];
  x: number;
  z: number;
  orientation: number;
  turretAngleDeg: number;
  radius: number;
  health: number;
  maxHealth: number;
  selected: boolean;
  moveDest: [number, number, number] | null;
  veterancy: string;
}

function smoothRamp(x: number, start: number, end: number): number {
  const t = Math.max(0, Math.min(1, (x - start) / (end - start)));
  return t * t * (3 - 2 * t);
}

function riverCenter(z: number): number {
  return 485 + 64 * Math.sin((z - 480) * 0.0085) + 5 * Math.sin((z - 480) * 0.023);
}

export class OfflineDemoProvider {
  readonly world: WireWorld;
  private readonly hmSize = 96;
  private readonly scale = 10;
  private readonly heights: Float32Array;
  private units: DemoUnit[] = [];
  private frame = 1;
  private time = 0;
  private paused = false;
  private speed = 1;
  private fowRev = 1;
  private lastLaserToggle = 0;

  constructor() {
    const n = this.hmSize;
    this.heights = new Float32Array(n * n);
    const tileNdx = new Int16Array(n * n);
    const blendNdx = new Int16Array(n * n);
    const extraNdx = new Int16Array(n * n);
    const cliffNdx = new Int16Array(n * n);

    for (let gy = 0; gy < n; gy++) {
      const wz = gy * this.scale;
      const center = riverCenter(wz);
      const width = 45 + 4 * Math.cos(wz * 0.035) + 3 * Math.sin(wz * 0.057);
      for (let gx = 0; gx < n; gx++) {
        const wx = gx * this.scale;

        // Rolling hills + central river valley + terraced plateaus
        const distRiver = Math.abs(wx - center);
        let h = 32
          + Math.sin(wx * 0.011) * Math.cos(wz * 0.012) * 9
          + Math.sin(wx * 0.025 + 1.1) * 3;

        // Two flat-ish base plateaus
        const dWest = Math.hypot(wx - 220, wz - 480);
        const dEast = Math.hypot(wx - 740, wz - 480);
        if (dWest < 170) {
          const t = Math.max(0, 1 - dWest / 170);
          h = h * (1 - t * t) + 28 * (t * t);
        }
        if (dEast < 170) {
          const t = Math.max(0, 1 - dEast / 170);
          h = h * (1 - t * t) + 28 * (t * t);
        }

        // Ridge peaks near north/south edges
        const edgeDist = Math.min(wz, n * this.scale - wz);
        if (edgeDist < 140) {
          h += (1 - edgeDist / 140) * (1 - edgeDist / 140) * 62;
        }

        // Grade the road to both bridge abutments, then carve a continuous
        // channel. Dry shoulders hide the water mesh even at the sharp bends.
        const approach = smoothRamp(Math.abs(wz - 480), 20, 62)
          + smoothRamp(Math.abs(wx - 485), 115, 205);
        h = 26 + (h - 26) * Math.min(1, approach);
        const floor = 4.5 + Math.sin(wz * 0.06) * 1.6;
        const bank = floor + (26 - floor) * smoothRamp(distRiver, 6, width + 20);
        h = bank + (h - bank) * smoothRamp(distRiver, width + 20, width + 65);

        this.heights[gy * n + gx] = h;
        if (h < 21.5) {
          tileNdx[gy * n + gx] = 2; // sand/bed
        } else if (h > 48) {
          tileNdx[gy * n + gx] = 3; // rock
        } else if (Math.abs(wx - 480) < 220 && Math.abs(wz - 480) < 120) {
          tileNdx[gy * n + gx] = 0; // grass
        } else {
          tileNdx[gy * n + gx] = (Math.sin(wx * 0.03) + Math.cos(wz * 0.028)) > 0.2 ? 1 : 0;
        }
      }
    }

    // The paired banks also carry the direction of flow into the shader.
    const west: [number, number, number][] = [];
    const east: [number, number, number][] = [];
    for (let z = 0; z <= (n - 1) * this.scale; z += 5 * this.scale) {
      west.push([riverCenter(z) - 74, 18, z]);
      east.push([riverCenter(z) + 74, 18, z]);
    }
    this.world = {
      worldRevision: 1,
      mapName: 'Twilight River (Offline Prototype)',
      mapPath: 'demo://twilight-river',
      worldMin: [0, -10, 0],
      worldMax: [n * this.scale, 140, n * this.scale],
      initialCameraPosition: [300, 28, 520],
      isSnow: false,
      isNight: false,
      heightmap: {
        width: n,
        height: n,
        scale: this.scale,
        borderSize: 0,
        minHeight: -5,
        maxHeight: 110,
        heightRange: 115,
        drawOriginX: 0,
        drawOriginY: 0,
        drawWidth: n,
        drawHeight: n,
        heightsB64: encodeFloat32(this.heights),
        tileNdxesB64: encodeInt16(tileNdx),
        blendTileNdxesB64: encodeInt16(blendNdx),
        extraBlendTileNdxesB64: encodeInt16(extraNdx),
        blendedTiles: [],
        extraBlendedTiles: [],
        cliffInfoNdxesB64: encodeInt16(cliffNdx),
        adjustCliffTextures: false,
      },
      textureClasses: [
        { firstTile: 0, numTiles: 1, width: 1, name: 'Grass', resolvedTexture: null },
        { firstTile: 1, numTiles: 1, width: 1, name: 'Dirt', resolvedTexture: null },
        { firstTile: 2, numTiles: 1, width: 1, name: 'Sand', resolvedTexture: null },
        { firstTile: 3, numTiles: 1, width: 1, name: 'Rock', resolvedTexture: null },
      ],
      roadSegments: [
        {
          templateName: 'AsphaltRoad',
          textureName: null,
          from: [180, 28, 480],
          to: [410, 26, 480],
          width: 24,
          widthInTexture: 1,
          roadTypeId: 1,
          startIsAngled: false,
          startIsJoin: false,
          endIsAngled: false,
          endIsJoin: false,
          curveRadius: 0,
        },
        {
          templateName: 'AsphaltRoad',
          textureName: null,
          from: [560, 26, 480],
          to: [780, 28, 480],
          width: 24,
          widthInTexture: 1,
          roadTypeId: 1,
          startIsAngled: false,
          startIsJoin: false,
          endIsAngled: false,
          endIsJoin: false,
          curveRadius: 0,
        },
      ],
      bridgeSegments: [
        {
          start: [400, 26, 480],
          end: [570, 26, 480],
          width: 28,
          templateName: 'SteelBridge',
        },
      ],
      waterAreas: [
        {
          points: [west[0], ...east, ...west.slice(1).reverse()],
          isRiver: true,
          riverStart: 0,
        },
      ],
      waterRules: {
        waterHeight: 18,
        surfaceColor: [0.16, 0.44, 0.56, 0.82],
        standingWaterColor: [0.12, 0.36, 0.48, 0.85],
        transparentWaterDepth: 14,
        minWaterOpacity: 0.25,
        additiveBlending: false,
        standingWaterTexture: '',
        waterTexture: '',
        waterRepeatCount: 1,
      },
      authoredScorches: [
        { location: [350, 25, 430], radius: 18, kind: 1 },
        { location: [610, 25, 520], radius: 22, kind: 2 },
      ],
      lighting: {
        sunDirection: [-0.48, 0.78, -0.4],
        sunColor: [1.0, 0.94, 0.82],
        ambientColor: [0.42, 0.48, 0.58],
        objectLights: [],
        terrainLights: [],
      },
      fog: {
        enabled: true,
        color: [0.58, 0.69, 0.80],
        start: 560,
        end: 1350,
      },
      skyboxEnabled: false,
      skyboxTextures: null,
      clearAlpha: 255,
      fogAlpha: 132,
      infantryLightScale: 1.25,
      use3wayTerrainBlends: false,
    };

    this.spawnInitialArmy();
    this.world.props = this.bankVegetation();
  }

  private bankVegetation(): WireWorldProp[] {
    const props: WireWorldProp[] = [];
    const hm = this.world.heightmap!;
    // The same groves and openings remain in place on each reload.
    let seed = 1729;
    const rand = () => (seed = (Math.imul(1664525, seed) + 1013904223) >>> 0) / 4294967296;
    for (const side of [-1, 1]) {
      for (let i = 0; i < 32; i++) {
        const centerZ = 45 + rand() * 860;
        const centerX = riverCenter(centerZ) + side * (62 + rand() ** 2 * 270);
        const count = 3 + Math.floor(rand() * 7);
        for (let j = 0; j < count; j++) {
          const x = centerX + (rand() - 0.5) * 56;
          const z = centerZ + (rand() - 0.5) * 58;
          if (Math.abs(z - 480) < 32 || this.units.some(u => Math.hypot(u.x - x, u.z - z) < u.radius + 18)) continue;
          const y = this.sampleHeight(x, z);
          if (y < 20) continue;
          const bush = y < 24 || rand() < 0.42;
          const key = bush ? 'PTBush12' : rand() < 0.5 ? 'PTPine01' : 'PTPine04';
          props.push({
            templateName: key,
            modelKey: key,
            // Prop elevations use the bridge's normalized bed sample.
            position: [x, (y - hm.minHeight) / hm.heightRange, z],
            orientation: rand() * Math.PI * 2,
            scale: bush ? 0.85 + rand() * 0.85 : 0.48 + rand() * 0.53,
            isTree: true,
          });
        }
      }
    }
    return props;
  }

  sampleHeight(x: number, z: number): number {
    const n = this.hmSize;
    const gx = Math.max(0, Math.min(n - 1.001, x / this.scale));
    const gz = Math.max(0, Math.min(n - 1.001, z / this.scale));
    const ix = Math.floor(gx);
    const iz = Math.floor(gz);
    const fx = gx - ix;
    const fz = gz - iz;
    const h00 = this.heights[iz * n + ix];
    const h10 = this.heights[iz * n + ix + 1];
    const h01 = this.heights[(iz + 1) * n + ix];
    const h11 = this.heights[(iz + 1) * n + ix + 1];
    return fx + fz <= 1
      ? h00 + (h10 - h00) * fx + (h01 - h00) * fz
      : h11 + (h01 - h11) * (1 - fx) + (h10 - h11) * (1 - fz);
  }

  private spawnInitialArmy(): void {
    const usa: [number, number, number, number] = [0.22, 0.52, 0.96, 1];
    const china: [number, number, number, number] = [0.88, 0.26, 0.22, 1];
    this.units = [
      // USA base
      { id: 1, templateName: 'AmericaCommandCenter', objectType: 'building', isUnit: false, isStructure: true, team: 'USA', ownerPlayerId: 2, teamColor: usa, x: 205, z: 480, orientation: 0, turretAngleDeg: 0, radius: 42, health: 2000, maxHealth: 2000, selected: false, moveDest: null, veterancy: 'rookie' },
      { id: 2, templateName: 'AmericaPowerPlant', objectType: 'building', isUnit: false, isStructure: true, team: 'USA', ownerPlayerId: 2, teamColor: usa, x: 165, z: 390, orientation: 0.4, turretAngleDeg: 0, radius: 24, health: 1000, maxHealth: 1000, selected: false, moveDest: null, veterancy: 'rookie' },
      { id: 3, templateName: 'AmericaWarFactory', objectType: 'building', isUnit: false, isStructure: true, team: 'USA', ownerPlayerId: 2, teamColor: usa, x: 260, z: 380, orientation: Math.PI / 2, turretAngleDeg: 0, radius: 34, health: 1600, maxHealth: 1600, selected: false, moveDest: null, veterancy: 'rookie' },
      { id: 4, templateName: 'AmericaBarracks', objectType: 'building', isUnit: false, isStructure: true, team: 'USA', ownerPlayerId: 2, teamColor: usa, x: 245, z: 575, orientation: -0.2, turretAngleDeg: 0, radius: 26, health: 1200, maxHealth: 1200, selected: false, moveDest: null, veterancy: 'rookie' },
      // USA units
      { id: 10, templateName: 'AmericaTankCrusader', objectType: 'vehicle', isUnit: true, isStructure: false, team: 'USA', ownerPlayerId: 2, teamColor: usa, x: 330, z: 445, orientation: 0.08, turretAngleDeg: -10, radius: 13, health: 420, maxHealth: 480, selected: true, moveDest: null, veterancy: 'veteran' },
      { id: 11, templateName: 'AmericaTankCrusader', objectType: 'vehicle', isUnit: true, isStructure: false, team: 'USA', ownerPlayerId: 2, teamColor: usa, x: 342, z: 492, orientation: -0.04, turretAngleDeg: 8, radius: 13, health: 480, maxHealth: 480, selected: true, moveDest: null, veterancy: 'rookie' },
      { id: 12, templateName: 'AmericaTankPaladin', objectType: 'vehicle', isUnit: true, isStructure: false, team: 'USA', ownerPlayerId: 2, teamColor: usa, x: 325, z: 535, orientation: 0.12, turretAngleDeg: 14, radius: 14, health: 520, maxHealth: 520, selected: false, moveDest: null, veterancy: 'elite' },
      { id: 13, templateName: 'AmericaVehicleDozer', objectType: 'vehicle', isUnit: true, isStructure: false, team: 'USA', ownerPlayerId: 2, teamColor: usa, x: 270, z: 490, orientation: 0.4, turretAngleDeg: 0, radius: 12, health: 300, maxHealth: 300, selected: false, moveDest: null, veterancy: 'rookie' },
      { id: 14, templateName: 'AmericaVehicleHumvee', objectType: 'vehicle', isUnit: true, isStructure: false, team: 'USA', ownerPlayerId: 2, teamColor: usa, x: 365, z: 412, orientation: -0.25, turretAngleDeg: 22, radius: 11, health: 220, maxHealth: 240, selected: false, moveDest: null, veterancy: 'rookie' },
      { id: 15, templateName: 'AmericaJetComanche', objectType: 'aircraft', isUnit: true, isStructure: false, team: 'USA', ownerPlayerId: 2, teamColor: usa, x: 350, z: 580, orientation: 0.3, turretAngleDeg: 0, radius: 14, health: 280, maxHealth: 280, selected: false, moveDest: null, veterancy: 'heroic' },
      // China opposing force across the river
      { id: 20, templateName: 'ChinaCommandCenter', objectType: 'building', isUnit: false, isStructure: true, team: 'China', ownerPlayerId: 3, teamColor: china, x: 760, z: 480, orientation: Math.PI, turretAngleDeg: 0, radius: 42, health: 2000, maxHealth: 2000, selected: false, moveDest: null, veterancy: 'rookie' },
      { id: 21, templateName: 'ChinaWarFactory', objectType: 'building', isUnit: false, isStructure: true, team: 'China', ownerPlayerId: 3, teamColor: china, x: 700, z: 565, orientation: Math.PI, turretAngleDeg: 0, radius: 34, health: 1600, maxHealth: 1600, selected: false, moveDest: null, veterancy: 'rookie' },
      { id: 22, templateName: 'ChinaTankOverlord', objectType: 'vehicle', isUnit: true, isStructure: false, team: 'China', ownerPlayerId: 3, teamColor: china, x: 645, z: 460, orientation: Math.PI, turretAngleDeg: 4, radius: 17, health: 860, maxHealth: 1100, selected: false, moveDest: null, veterancy: 'veteran' },
      { id: 23, templateName: 'ChinaTankBattleMaster', objectType: 'vehicle', isUnit: true, isStructure: false, team: 'China', ownerPlayerId: 3, teamColor: china, x: 635, z: 505, orientation: Math.PI - 0.1, turretAngleDeg: -6, radius: 13, health: 400, maxHealth: 400, selected: false, moveDest: null, veterancy: 'rookie' },
      { id: 24, templateName: 'ChinaTankBattleMaster', objectType: 'vehicle', isUnit: true, isStructure: false, team: 'China', ownerPlayerId: 3, teamColor: china, x: 660, z: 412, orientation: Math.PI + 0.15, turretAngleDeg: 10, radius: 13, health: 400, maxHealth: 400, selected: false, moveDest: null, veterancy: 'rookie' },
    ];
  }

  applyCommand(cmd: ClientCommand): void {
    switch (cmd.type) {
      case 'select': {
        const set = new Set(cmd.ids);
        for (const u of this.units) {
          u.selected = cmd.additive ? u.selected || set.has(u.id) : set.has(u.id);
        }
        break;
      }
      case 'move':
      case 'attackMove': {
        const set = new Set(cmd.ids);
        const selected = this.units.filter((u) => set.has(u.id) && u.isUnit);
        selected.forEach((u, idx) => {
          const ring = Math.floor(idx / 4);
          const angle = (idx % 4) * (Math.PI / 2);
          const ox = selected.length > 1 ? Math.cos(angle) * (18 + ring * 18) : 0;
          const oz = selected.length > 1 ? Math.sin(angle) * (18 + ring * 18) : 0;
          u.moveDest = [cmd.destination[0] + ox, cmd.destination[1], cmd.destination[2] + oz];
        });
        break;
      }
      case 'stop': {
        const set = new Set(cmd.ids);
        for (const u of this.units) {
          if (set.has(u.id)) u.moveDest = null;
        }
        break;
      }
      case 'simControl': {
        if (cmd.paused !== undefined) this.paused = cmd.paused;
        if (cmd.speed !== undefined) this.speed = Math.max(0.25, Math.min(8, cmd.speed));
        if (cmd.step) {
          for (let i = 0; i < cmd.step; i++) this.stepSim(1 / 30);
        }
        break;
      }
      default:
        break;
    }
  }

  private stepSim(dt: number): void {
    this.frame++;
    this.time += dt;

    for (const u of this.units) {
      if (u.objectType === 'aircraft') {
        const angle = this.time * 0.45;
        u.x = 390 + Math.cos(angle) * 110;
        u.z = 520 + Math.sin(angle) * 85;
        u.orientation = -angle - Math.PI / 2;
        continue;
      }
      if (u.moveDest) {
        const dx = u.moveDest[0] - u.x;
        const dz = u.moveDest[2] - u.z;
        const dist = Math.hypot(dx, dz);
        const speed = 38;
        if (dist < 4) {
          u.moveDest = null;
        } else {
          u.x += (dx / dist) * Math.min(dist, speed * dt);
          u.z += (dz / dist) * Math.min(dist, speed * dt);
          u.orientation = Math.atan2(-dz, dx);
        }
      }
      if (u.isUnit && u.objectType === 'vehicle') {
        u.turretAngleDeg = Math.sin(this.time * 0.9 + u.id) * 18;
      }
    }
  }

  nextFrame(): WireFrame {
    if (!this.paused) {
      this.stepSim((1 / 30) * this.speed);
    }

    const objects: WireObject[] = this.units.map((u) => {
      const groundY = this.sampleHeight(u.x, u.z);
      const onBridge = u.x >= 400 && u.x <= 570 && Math.abs(u.z - 480) <= 14;
      const y = u.objectType === 'aircraft'
        ? Math.max(groundY, 26) + 46 + Math.sin(this.time * 2) * 3
        : onBridge ? 26.2 : groundY;
      return {
        id: u.id,
        templateName: u.templateName,
        modelKey: resolveTraceModelKey(u.templateName) || u.templateName,
        drawModels: [],
        position: [u.x, y, u.z],
        orientation: u.orientation,
        velocity: u.moveDest ? [10, 0, 0] : [0, 0, 0],
        meshScale: 1,
        team: u.team,
        ownerPlayerId: u.ownerPlayerId,
        teamColor: u.teamColor,
        healthCurrent: u.health,
        healthMax: u.maxHealth,
        healthFraction: u.health / u.maxHealth,
        selected: u.selected,
        selectionRadius: u.radius,
        selectionFlashRemaining: 0,
        selectionFlashColor: null,
        veterancy: u.veterancy,
        objectType: u.objectType,
        buildingType: u.isStructure ? u.templateName : null,
        isUnit: u.isUnit,
        isStructure: u.isStructure,
        underConstruction: false,
        constructionPercent: 100,
        maxHeightAbovePosition: u.isStructure ? 32 : 14,
        destroyed: false,
        moving: u.moveDest !== null || u.objectType === 'aircraft',
        attacking: u.id === 10 || u.id === 12,
        isFiringWeapon: Math.sin(this.time * 3 + u.id) > 0.65 && (u.id === 10 || u.id === 12),
        bodyDamageState: 0,
        fowAlpha: 1,
        isExplored: 1,
        presentationOpacity: 1,
        effectivelyStealthed: false,
        disguised: false,
        turretAngleDeg: u.turretAngleDeg,
        turretPitchDeg: 0,
        altTurretAngleDeg: 0,
        altTurretPitchDeg: 0,
        toppleLeanRadians: 0,
        toppleDir: [1, 0],
        localLean: [0, 0],
        floatYaw: 0,
        floatPitch: 0,
        floatEnabled: false,
        shadowsEnabled: true,
        shadowTypeBits: 1,
        radarActive: true,
        productionDoorPhase: 0,
        statusTint: [0, 0, 0],
        moveDestination: u.moveDest,
        rallyPoint: null,
        productionQueue: [],
      };
    });

    const firing = Math.sin(this.time * 2.4) > 0.25;
    const events: WireEvent[] = [];
    if (firing && this.frame - this.lastLaserToggle > 14) {
      this.lastLaserToggle = this.frame;
      events.push({
        kind: 'particleSpawned',
        objectId: this.frame,
        targetId: null,
        position: [645, this.sampleHeight(645, 460) + 12, 460],
        amount: null,
        templateName: 'ExplosionSmall',
        destroyed: null,
      });
    }

    const fowSize = 32;
    const includeFow = this.frame === 2;
    let fowGrid = undefined;
    if (includeFow) {
      const texels = new Uint8Array(fowSize * fowSize);
      for (let z = 0; z < fowSize; z++) {
        for (let x = 0; x < fowSize; x++) {
          const wx = (x / (fowSize - 1)) * this.hmSize * this.scale;
          const wz = (z / (fowSize - 1)) * this.hmSize * this.scale;
          const d = Math.min(Math.hypot(wx - 280, wz - 480), Math.hypot(wx - 640, wz - 480));
          texels[z * fowSize + x] = d < 320 ? 255 : d < 460 ? 145 : 72;
        }
      }
      fowGrid = {
        active: true,
        gridWidth: fowSize - 2,
        gridHeight: fowSize - 2,
        textureWidth: fowSize,
        textureHeight: fowSize,
        originXz: [0, 0] as [number, number],
        cellSizeXz: [(this.hmSize * this.scale) / (fowSize - 2), (this.hmSize * this.scale) / (fowSize - 2)] as [number, number],
        clearAlpha: 255,
        fogAlpha: 140,
        shroudAlpha: 64,
        shroudColor: [0, 0, 0] as [number, number, number],
        texelsB64: encodeUint8(texels),
      };
    }

    const tank = this.units.find((u) => u.id === 10)!;
    const overlord = this.units.find((u) => u.id === 22)!;
    const tankY = this.sampleHeight(tank.x, tank.z) + 10;
    const overlordY = this.sampleHeight(overlord.x, overlord.z) + 11;

    return {
      worldRevision: 1,
      frame: this.frame,
      timeSeconds: this.time,
      simPaused: this.paused,
      simSpeed: this.speed,
      localPlayerId: 2,
      fowShellBypass: false,
      objects,
      projectiles: firing
        ? [
            {
              id: 901,
              position: [
                tank.x + (overlord.x - tank.x) * ((this.time * 1.4) % 1),
                tankY + 6 * Math.sin(((this.time * 1.4) % 1) * Math.PI),
                tank.z + (overlord.z - tank.z) * ((this.time * 1.4) % 1),
              ],
              velocity: [overlord.x - tank.x, 0, overlord.z - tank.z],
              targetPosition: [overlord.x, overlordY, overlord.z],
              modelKey: '',
              projectileObjectName: 'TankShell',
              modelHidden: false,
              exhaustName: 'SmokeTrail',
              isHoming: false,
            },
          ]
        : [],
      particleSystems: [
        {
          id: 500,
          kind: 'Fire',
          templateName: 'BurningWreck',
          position: [610, this.sampleHeight(610, 520) + 2, 520],
          spawnedFrame: 1,
          active: true,
          fxListName: 'FX_Burn',
        },
      ],
      laserBeams: firing
        ? [
            {
              beamIndex: 0,
              from: [tank.x + 8, tankY, tank.z],
              to: [overlord.x, overlordY, overlord.z],
              innerColor: [0.35, 0.85, 1.0, 0.95],
              textureName: '',
              scrollOffset: this.time * 3,
              segments: [
                {
                  start: [tank.x + 8, tankY, tank.z],
                  end: [overlord.x, overlordY, overlord.z],
                  width: 1.9,
                  tileFactor: 1,
                  scrollOffset: this.time * 2,
                },
              ],
              softEdge: {
                numBeams: 2,
                innerWidth: 1.6,
                outerWidth: 5.5,
                outerColor: [0.1, 0.55, 1.0, 0.35],
                tilingScalar: 1,
                scrollRate: 2,
              },
            },
          ]
        : [],
      sceneLines: [],
      projectileStreams: [],
      floatingTexts: [],
      events,
      dynamicLights: firing
        ? [
            {
              position: [overlord.x, overlordY + 6, overlord.z],
              color: [1.0, 0.62, 0.25],
              radius: 90,
              intensity: 2.2,
            },
          ]
        : [],
      fowGrid,
      fowRevision: this.fowRev,
      cameraCommands: {
        focus: null,
        zoom: null,
        pitch: null,
        rotate: null,
        shakers: [],
        bwMode: null,
        fadeType: 0,
        fadeIntensity: 0,
        fadeDiffuse: 0,
      },
      hud: {
        totalPlayTimeSeconds: this.time,
        localPlayerId: 2,
        localTeam: 'USA',
        localTeamBasePosition: [205, 28, 480],
        localSupplies: 9400,
        localPower: 14,
        localPowerProduced: 24,
        localPowerConsumed: 10,
        localColorRgb: [56, 132, 246],
        localIsAlive: true,
        radarUiEnabled: true,
        selected: this.units.filter((u) => u.selected).map((u) => u.id),
        players: [
          { id: 2, name: 'Commander (USA)', team: 'USA', allianceTeam: 1, isAlive: true, isLocal: true, isAi: false, colorRgb: [56, 132, 246] },
          { id: 3, name: 'AI General (China)', team: 'China', allianceTeam: 2, isAlive: true, isLocal: false, isAi: true, colorRgb: [224, 66, 56] },
        ],
        canMakeCameos: [
          { templateName: 'AmericaTankCrusader', canMake: 1, buildCost: 900, available: true, helpStatus: null, buildableHidden: false },
          { templateName: 'AmericaTankPaladin', canMake: 1, buildCost: 1100, available: true, helpStatus: null, buildableHidden: false },
          { templateName: 'AmericaVehicleHumvee', canMake: 1, buildCost: 700, available: true, helpStatus: null, buildableHidden: false },
          { templateName: 'AmericaVehicleDozer', canMake: 1, buildCost: 1000, available: true, helpStatus: null, buildableHidden: false },
        ],
        canMakeProducerId: 3,
        superweaponTimers: [
          { name: 'Particle Cannon', templateName: 'SuperweaponParticleCannon', rechargeTime: 240, remaining: Math.max(0, 148 - this.time), unlocked: true, ready: false },
        ],
        matchOver: false,
        victoryLabel: null,
      },
    };
  }
}
