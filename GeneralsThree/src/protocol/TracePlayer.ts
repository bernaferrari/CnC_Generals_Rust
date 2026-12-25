// `generals.frame_trace.v2` parser, built-in formation fixture, coordinate
// conversion, shortest-angle sub-frame interpolation, and unified timeline
// controller for both trace JSON files and offline scene packs.

import {
  encodeFloat32,
  encodeInt16,
  type WireFrame,
  type WireObject,
  type WireWorld,
} from './types.ts';

export type TracePoint = [number, number, number];

export interface TraceActor {
  id: number;
  template: string;
  team: string;
  position: TracePoint;
  orientation: number;
  health?: number;
  maxHealth?: number;
}

export interface TraceFrame {
  frame: number;
  objects: TraceActor[];
}

export interface ParsedTrace {
  scenario: string;
  firstFrame: number;
  finalFrame: number;
  frames: TraceFrame[];
  /** True for generated fixtures; false for captured Rust trace files. */
  isGenerated: boolean;
}

export const TRACE_MAX_ACTORS = 4096;
export const TRACE_MAX_FRAMES = 7200;

const TEAM_COLORS: Record<string, [number, number, number, number]> = {
  usa: [0.22, 0.52, 0.96, 1],
  blue: [0.22, 0.52, 0.96, 1],
  china: [0.88, 0.24, 0.20, 1],
  red: [0.88, 0.24, 0.20, 1],
  gla: [0.20, 0.72, 0.34, 1],
  green: [0.20, 0.72, 0.34, 1],
  neutral: [0.74, 0.77, 0.80, 1],
};

const EXTRA_PALETTE: [number, number, number, number][] = [
  [0.22, 0.52, 0.96, 1],
  [0.88, 0.24, 0.20, 1],
  [0.20, 0.72, 0.34, 1],
  [0.92, 0.74, 0.28, 1],
  [0.64, 0.36, 0.84, 1],
];

const TEMPLATE_MODEL_MAP: Record<string, string> = {
  tracehumvee: 'avhummer',
  americavehiclehumvee: 'avhummer',
  americavehicledozer: 'AVCONSTDOZ_A',
  americatankcrusader: 'AVCrusader',
  americatankpaladin: 'AVPaladin',
  americacommandcenter: 'ABBtCmdHQ',
  americapowerplant: 'ABPWRPLANT_E',
  americabarracks: 'ABBarracks',
  chinatankoverlord: 'nvovrlrd',
  chinatankbattlemaster: 'nvbtmstr',
  chinavehicledozer: 'nvconstdoz',
  chinacommandcenter: 'nbconyard',
  glavehicletechnical: 'uvtechjeep',
  glainfantryworker: 'UIWRKR_SKN',
  glacommandcenter: 'UBCmdHQ',
};

export function resolveTraceModelKey(template: string): string {
  const key = template.trim().toLowerCase();
  return TEMPLATE_MODEL_MAP[key] ?? '';
}

function asRecord(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) {
    throw new Error('Expected a JSON object.');
  }
  return value as Record<string, unknown>;
}

function asLabel(value: unknown): string {
  if (typeof value !== 'string' || !value.trim() || value.length > 256) {
    throw new Error('Invalid trace label.');
  }
  return value.trim();
}

function asUint(value: unknown): number {
  if (typeof value !== 'number' || !Number.isInteger(value) || value < 0 || value > 0xffffffff) {
    throw new Error('Invalid tick or object ID.');
  }
  return value;
}

function asFinite(value: unknown): number {
  if (typeof value !== 'number' || !Number.isFinite(value) || Math.abs(value) > 1e7) {
    throw new Error('Invalid coordinate or orientation.');
  }
  return value;
}

/**
 * Validate and parse a `generals.frame_trace.v2` JSON document into a
 * strictly-typed `ParsedTrace`. Rejects malformed schemas, duplicate actor IDs,
 * and non-increasing frame ticks.
 */
export function parseFrameTrace(input: unknown): ParsedTrace {
  const root = asRecord(input);
  if (root.schema !== 'generals.frame_trace.v2') {
    throw new Error('Expected schema "generals.frame_trace.v2".');
  }
  if (!Array.isArray(root.frames) || root.frames.length === 0 || root.frames.length > TRACE_MAX_FRAMES) {
    throw new Error(`Expected 1 to ${TRACE_MAX_FRAMES} trace frames.`);
  }
  let previous = -1;
  const frames: TraceFrame[] = root.frames.map((raw) => {
    const row = asRecord(raw);
    const frame = asUint(row.frame);
    if (frame <= previous) {
      throw new Error(`Trace frame ticks must strictly increase (got ${frame} after ${previous}).`);
    }
    previous = frame;
    if (!Array.isArray(row.objects) || row.objects.length > TRACE_MAX_ACTORS) {
      throw new Error(`Invalid or oversized object list at frame ${frame}.`);
    }
    const seen = new Set<number>();
    const objects: TraceActor[] = row.objects.map((entry) => {
      const o = asRecord(entry);
      const id = asUint(o.id);
      if (seen.has(id)) {
        throw new Error(`Duplicate object ID ${id} at frame ${frame}.`);
      }
      seen.add(id);
      if (!Array.isArray(o.position) || o.position.length !== 3) {
        throw new Error(`Expected XYZ position array for object ${id} at frame ${frame}.`);
      }
      const actor: TraceActor = {
        id,
        template: asLabel(o.template),
        team: asLabel(o.team),
        position: [asFinite(o.position[0]), asFinite(o.position[1]), asFinite(o.position[2])],
        orientation: asFinite(o.orientation),
      };
      if (typeof o.health === 'number' && Number.isFinite(o.health)) actor.health = o.health;
      if (typeof o.max_health === 'number' && Number.isFinite(o.max_health) && o.max_health > 0) {
        actor.maxHealth = o.max_health;
      }
      return actor;
    });
    return { frame, objects };
  });
  const finalFrame = asUint(root.final_frame);
  if (finalFrame !== previous) {
    throw new Error(`Incomplete trace: final_frame (${finalFrame}) !== last frame (${previous}).`);
  }
  return {
    scenario: asLabel(root.scenario),
    firstFrame: frames[0].frame,
    finalFrame,
    frames,
    isGenerated: false,
  };
}

/**
 * Built-in 300-frame, 18-unit formation study matching the Codex prototype so
 * timeline scrubbing and interpolation can be exercised with zero external files.
 */
export function createSampleFormationTrace(): ParsedTrace {
  const frames: TraceFrame[] = Array.from({ length: 300 }, (_, i) => {
    const objects: TraceActor[] = Array.from({ length: 18 }, (_, id) => {
      const sign = id < 9 ? 1 : -1;
      const row = (id % 3) - 1;
      const column = Math.floor((id % 9) / 3);
      const angle = (i / 299) * Math.PI * 2 + column * 0.35;
      return {
        id: id + 1,
        template: sign > 0 ? 'AmericaTankCrusader' : 'ChinaTankBattlemaster',
        team: sign > 0 ? 'USA' : 'China',
        position: [
          sign * (-45 - 32 * column + 22 * Math.sin(angle)),
          row * 34 + sign * 16 * Math.cos(angle),
          0,
        ],
        orientation: (sign > 0 ? 0 : Math.PI) - 0.32 * Math.sin(angle),
        health: 400,
        maxHealth: 400,
      };
    });
    return { frame: i + 1, objects };
  });
  return {
    scenario: 'Formation study (300f)',
    firstFrame: 1,
    finalFrame: 300,
    frames,
    isGenerated: true,
  };
}

/** Convert C++ Z-up `[x, y, z]` coordinates into Three.js Y-up `[x, z, -y]`. */
export function tracePosToScene([x, y, z]: TracePoint): TracePoint {
  return [x, z, -y];
}

function teamColorFor(team: string, seenTeams: Map<string, [number, number, number, number]>): [number, number, number, number] {
  const key = team.trim().toLowerCase();
  const cached = seenTeams.get(key);
  if (cached) return cached;
  const known = TEAM_COLORS[key];
  const color = known ?? EXTRA_PALETTE[seenTeams.size % EXTRA_PALETTE.length];
  seenTeams.set(key, color);
  return color;
}

function inferObjectType(template: string): { type: string; isStructure: boolean; radius: number } {
  const lower = template.toLowerCase();
  if (lower.includes('commandcenter') || lower.includes('power') || lower.includes('barracks') || lower.includes('factory')) {
    return { type: 'building', isStructure: true, radius: 28 };
  }
  if (lower.includes('jet') || lower.includes('heli') || lower.includes('comanche')) {
    return { type: 'aircraft', isStructure: false, radius: 12 };
  }
  if (lower.includes('worker') || lower.includes('ranger') || lower.includes('infantry')) {
    return { type: 'infantry', isStructure: false, radius: 5 };
  }
  return { type: 'vehicle', isStructure: false, radius: 11 };
}

/**
 * Generate a clean, flat tactical terrain arena covering the trace bounding box.
 */
export function buildTraceWorld(trace: ParsedTrace): WireWorld {
  let minX = Infinity;
  let maxX = -Infinity;
  let minZ = Infinity;
  let maxZ = -Infinity;
  for (const frame of trace.frames) {
    for (const o of frame.objects) {
      const [sx, , sz] = tracePosToScene(o.position);
      if (sx < minX) minX = sx;
      if (sx > maxX) maxX = sx;
      if (sz < minZ) minZ = sz;
      if (sz > maxZ) maxZ = sz;
    }
  }
  if (!Number.isFinite(minX)) {
    minX = -200;
    maxX = 200;
    minZ = -200;
    maxZ = 200;
  }
  const cx = (minX + maxX) * 0.5;
  const cz = (minZ + maxZ) * 0.5;
  const halfSpan = Math.max(260, Math.max(maxX - minX, maxZ - minZ) * 0.85 + 140);
  const gridN = 64;
  const scale = (halfSpan * 2) / (gridN - 1);
  const originX = cx - halfSpan;
  const originZ = cz - halfSpan;

  const heights = new Float32Array(gridN * gridN);
  const tileNdx = new Int16Array(gridN * gridN);
  const zeroI16 = new Int16Array(gridN * gridN);
  for (let gz = 0; gz < gridN; gz++) {
    for (let gx = 0; gx < gridN; gx++) {
      const wx = originX + gx * scale;
      const wz = originZ + gz * scale;
      const checker = (Math.floor(wx / 60) + Math.floor(wz / 60)) & 1;
      heights[gz * gridN + gx] = 0;
      tileNdx[gz * gridN + gx] = checker === 0 ? 0 : 1;
    }
  }

  return {
    worldRevision: 1,
    mapName: trace.scenario,
    mapPath: `trace://${trace.scenario}`,
    worldMin: [originX, -10, originZ],
    worldMax: [originX + halfSpan * 2, 80, originZ + halfSpan * 2],
    initialCameraPosition: [cx, 0, cz],
    isSnow: false,
    isNight: false,
    heightmap: {
      width: gridN,
      height: gridN,
      scale,
      borderSize: -originX / scale,
      minHeight: 0,
      maxHeight: 20,
      heightRange: 20,
      drawOriginX: 0,
      drawOriginY: 0,
      drawWidth: gridN,
      drawHeight: gridN,
      heightsB64: encodeFloat32(heights),
      tileNdxesB64: encodeInt16(tileNdx),
      blendTileNdxesB64: encodeInt16(zeroI16),
      extraBlendTileNdxesB64: encodeInt16(zeroI16),
      blendedTiles: [],
      extraBlendedTiles: [],
      cliffInfoNdxesB64: encodeInt16(zeroI16),
      adjustCliffTextures: false,
    },
    textureClasses: [
      { firstTile: 0, numTiles: 1, width: 1, name: 'Grass', resolvedTexture: null },
      { firstTile: 1, numTiles: 1, width: 1, name: 'Dirt', resolvedTexture: null },
    ],
    roadSegments: [],
    bridgeSegments: [],
    waterAreas: [],
    waterRules: {
      waterHeight: -50,
      surfaceColor: [0.16, 0.44, 0.56, 0.8],
      standingWaterColor: [0.12, 0.36, 0.48, 0.85],
      transparentWaterDepth: 10,
      minWaterOpacity: 0.25,
      additiveBlending: false,
      standingWaterTexture: '',
      waterTexture: '',
      waterRepeatCount: 1,
    },
    authoredScorches: [],
    lighting: {
      sunDirection: [-0.45, 0.78, -0.42],
      sunColor: [1.0, 0.96, 0.88],
      ambientColor: [0.46, 0.50, 0.56],
      objectLights: [],
      terrainLights: [],
    },
    fog: {
      enabled: false,
      color: [0.62, 0.68, 0.76],
      start: 900,
      end: 2000,
    },
    skyboxEnabled: false,
    skyboxTextures: null,
    clearAlpha: 255,
    fogAlpha: 140,
    infantryLightScale: 1.15,
    use3wayTerrainBlends: false,
  };
}

/**
 * Sample a `ParsedTrace` at a fractional logic tick with binary search and
 * shortest-angle yaw interpolation, producing a renderer-ready `WireFrame`.
 */
export function sampleTraceFrame(trace: ParsedTrace, tick: number): WireFrame {
  const frames = trace.frames;
  let lo = 0;
  let hi = frames.length;
  while (lo + 1 < hi) {
    const mid = (lo + hi) >>> 1;
    if (frames[mid].frame <= tick) lo = mid;
    else hi = mid;
  }
  const current = frames[lo];
  const next = frames[lo + 1];
  const canLerp = !!next && tick > current.frame && next.frame === current.frame + 1;
  const t = canLerp ? Math.max(0, Math.min(1, tick - current.frame)) : 0;
  const nextMap = canLerp ? new Map(next.objects.map((o) => [o.id, o])) : null;
  const seenTeams = new Map<string, [number, number, number, number]>();

  const objects: WireObject[] = current.objects.map((a) => {
    let pos = a.position;
    let yaw = a.orientation;
    let moving = false;
    if (nextMap) {
      const b = nextMap.get(a.id);
      if (b && a.template === b.template && a.team === b.team) {
        const dx = b.position[0] - a.position[0];
        const dy = b.position[1] - a.position[1];
        const dz = b.position[2] - a.position[2];
        pos = [a.position[0] + dx * t, a.position[1] + dy * t, a.position[2] + dz * t];
        const delta = b.orientation - a.orientation;
        yaw = a.orientation + Math.atan2(Math.sin(delta), Math.cos(delta)) * t;
        moving = dx * dx + dy * dy + dz * dz > 1e-4;
      }
    }

    const scenePos = tracePosToScene(pos);
    const meta = inferObjectType(a.template);
    const maxHp = a.maxHealth ?? 400;
    const hp = a.health ?? maxHp;
    const color = teamColorFor(a.team, seenTeams);

    return {
      id: a.id,
      templateName: a.template,
      modelKey: resolveTraceModelKey(a.template),
      drawModels: [],
      position: scenePos,
      orientation: yaw,
      velocity: [0, 0, 0],
      meshScale: 1,
      team: a.team,
      ownerPlayerId: a.team.toLowerCase() === 'usa' || a.team.toLowerCase() === 'blue' ? 0 : 1,
      teamColor: color,
      healthCurrent: hp,
      healthMax: maxHp,
      healthFraction: Math.max(0, Math.min(1, hp / Math.max(1, maxHp))),
      selected: false,
      selectionRadius: meta.radius,
      selectionFlashRemaining: 0,
      selectionFlashColor: null,
      veterancy: 'rookie',
      objectType: meta.type,
      buildingType: null,
      isUnit: !meta.isStructure,
      isStructure: meta.isStructure,
      underConstruction: false,
      constructionPercent: 100,
      maxHeightAbovePosition: 14,
      destroyed: false,
      moving,
      attacking: false,
      isFiringWeapon: false,
      bodyDamageState: 0,
      fowAlpha: 1,
      isExplored: 1,
      presentationOpacity: 1,
      effectivelyStealthed: false,
      disguised: false,
      turretAngleDeg: 0,
      turretPitchDeg: 0,
      altTurretAngleDeg: 0,
      altTurretPitchDeg: 0,
      toppleLeanRadians: 0,
      toppleDir: [0, 0],
      localLean: [0, 0],
      floatYaw: 0,
      floatPitch: 0,
      floatEnabled: false,
      shadowsEnabled: true,
      shadowTypeBits: 1,
      radarActive: meta.isStructure,
      productionDoorPhase: 0,
      statusTint: [0, 0, 0],
      moveDestination: null,
      rallyPoint: null,
      productionQueue: [],
    };
  });

  const displayTick = Math.round(tick);
  return {
    worldRevision: 1,
    frame: displayTick,
    timeSeconds: Math.max(0, (tick - trace.firstFrame) / 30),
    simPaused: false,
    simSpeed: 1,
    localPlayerId: 0,
    fowShellBypass: true,
    objects,
    projectiles: [],
    particleSystems: [],
    laserBeams: [],
    sceneLines: [],
    projectileStreams: [],
    floatingTexts: [],
    events: [],
    dynamicLights: [],
    fowRevision: 0,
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
      totalPlayTimeSeconds: Math.max(0, (tick - trace.firstFrame) / 30),
      localPlayerId: 0,
      localTeam: 'Trace',
      localTeamBasePosition: null,
      localSupplies: 0,
      localPower: 0,
      localPowerProduced: 0,
      localPowerConsumed: 0,
      localColorRgb: [56, 132, 246],
      localIsAlive: true,
      radarUiEnabled: true,
      selected: [],
      players: [],
      canMakeCameos: [],
      canMakeProducerId: null,
      superweaponTimers: [],
      matchOver: false,
      victoryLabel: null,
    },
  };
}

export type ReplaySource =
  | { kind: 'trace'; label: string; trace: ParsedTrace }
  | { kind: 'pack'; label: string; frames: WireFrame[] };

/**
 * Deterministic 30 Hz timeline controller shared by Trace Replay and Offline
 * Scene Pack Replay modes.
 */
export class TimelineController {
  playing = true;
  speed = 1.0;
  loop = true;
  tick: number;
  readonly firstFrame: number;
  readonly finalFrame: number;
  private readonly shroudByRevision = new Map<number, WireFrame['fowGrid']>();

  constructor(readonly source: ReplaySource) {
    if (source.kind === 'trace') {
      this.firstFrame = source.trace.firstFrame;
      this.finalFrame = source.trace.finalFrame;
    } else {
      // Short captures often start mid-fade. Hold the last image instead of
      // pulsing back to black each second, unless the user enables Loop.
      if (source.frames[0]?.cameraCommands.fadeType === 4) this.loop = false;
      // Pack frames only include the grid when it changes. Seeking or skipping
      // frames must show the mask belonging to that tick, in either direction.
      for (const frame of source.frames) {
        if (frame.fowGrid) this.shroudByRevision.set(frame.fowRevision, frame.fowGrid);
      }
      this.firstFrame = source.frames[0]?.frame ?? 0;
      this.finalFrame = source.frames[source.frames.length - 1]?.frame ?? this.firstFrame;
    }
    this.tick = this.firstFrame;
  }

  seek(tick: number): void {
    this.tick = Math.max(this.firstFrame, Math.min(this.finalFrame, tick));
  }

  step(deltaFrames: number): void {
    this.playing = false;
    this.seek(Math.round(this.tick) + deltaFrames);
  }

  setPlaying(playing: boolean): void {
    if (playing && this.tick >= this.finalFrame) this.seek(this.firstFrame);
    this.playing = playing;
  }

  advance(dtSeconds: number): void {
    if (!this.playing || this.finalFrame <= this.firstFrame) return;
    this.tick += dtSeconds * 30 * this.speed;
    if (this.tick >= this.finalFrame) {
      if (this.loop) {
        this.tick = this.firstFrame + ((this.tick - this.firstFrame) % (this.finalFrame - this.firstFrame));
      } else {
        this.tick = this.finalFrame;
        this.playing = false;
      }
    }
  }

  sample(): { frame: WireFrame; nextFrame?: WireFrame; alpha: number } {
    if (this.source.kind === 'trace') {
      const sampled = sampleTraceFrame(this.source.trace, this.tick);
      sampled.simPaused = !this.playing;
      sampled.simSpeed = this.speed;
      return { frame: sampled, alpha: 1 };
    }
    const frames = this.source.frames;
    if (frames.length === 0) {
      throw new Error('Scene pack contains no frames.');
    }
    let lo = 0;
    let hi = frames.length;
    while (lo + 1 < hi) {
      const mid = (lo + hi) >>> 1;
      if (frames[mid].frame <= this.tick) lo = mid;
      else hi = mid;
    }
    const current = frames[lo];
    const next = frames[lo + 1];
    const alpha =
      next && next.frame > current.frame
        ? Math.max(0, Math.min(1, (this.tick - current.frame) / (next.frame - current.frame)))
        : 1;
    return {
      frame: {
        ...current, simPaused: !this.playing, simSpeed: this.speed,
        fowGrid: this.shroudByRevision.get(current.fowRevision),
      },
      nextFrame: next,
      alpha,
    };
  }
}
