// Wire protocol matching `GeneralsRust/Code/Tools/three_transport/src/wire.rs`.
// Every world position, direction, polygon, and matrix is Y-up, X/Z ground.

export interface WireStatus {
  ok: boolean;
  mapPath: string;
  mapName: string;
  retailRoot: string | null;
  frame: number;
  simPaused: boolean;
  simSpeed: number;
  objectCount: number;
  loadedArchives: string[];
  modelCount: number;
  textureCount: number;
}

export interface WireWorld {
  worldRevision: number;
  mapName: string;
  mapPath: string;
  worldMin: [number, number, number];
  worldMax: [number, number, number];
  initialCameraPosition: [number, number, number] | null;
  isSnow: boolean;
  isNight: boolean;
  heightmap: WireHeightmap | null;
  textureClasses: WireTerrainTextureClass[];
  roadSegments: WireRoadSegment[];
  bridgeSegments: WireBridgeSegment[];
  waterAreas: WireWaterArea[];
  waterRules: WireWaterRules;
  authoredScorches: WireScorch[];
  props?: WireWorldProp[];
  lighting: WireLighting;
  fog: WireFog;
  skyboxEnabled: boolean;
  skyboxTextures: [string, string, string, string, string] | null;
  clearAlpha: number;
  fogAlpha: number;
  infantryLightScale: number;
  use3wayTerrainBlends: boolean;
}

export interface WireHeightmap {
  width: number;
  height: number;
  scale: number;
  borderSize: number;
  minHeight: number;
  maxHeight: number;
  heightRange: number;
  drawOriginX: number;
  drawOriginY: number;
  drawWidth: number;
  drawHeight: number;
  heightsB64: string;
  tileNdxesB64: string;
  blendTileNdxesB64: string;
  extraBlendTileNdxesB64: string;
  blendedTiles: WireBlendTileInfo[];
  extraBlendedTiles: WireBlendTileInfo[];
  cliffInfoNdxesB64: string;
  adjustCliffTextures: boolean;
}

export interface WireBlendTileInfo {
  blendNdx: number;
  horiz: number;
  vert: number;
  rightDiagonal: number;
  leftDiagonal: number;
  inverted: number;
  longDiagonal: number;
  customBlendEdgeClass: number;
}

export interface WireTerrainTextureClass {
  firstTile: number;
  numTiles: number;
  width: number;
  name: string;
  resolvedTexture: string | null;
}

export interface WireRoadSegment {
  templateName: string;
  textureName: string | null;
  from: [number, number, number];
  to: [number, number, number];
  width: number;
  widthInTexture: number;
  roadTypeId: number;
  startIsAngled: boolean;
  startIsJoin: boolean;
  endIsAngled: boolean;
  endIsJoin: boolean;
  curveRadius: number;
}

export interface WireBridgeSegment {
  start: [number, number, number];
  end: [number, number, number];
  width: number;
  templateName: string;
}

export interface WireWaterArea {
  points: [number, number, number][];
  isRiver: boolean;
  riverStart: number;
}

export interface WireWaterRules {
  waterHeight: number;
  surfaceColor: [number, number, number, number];
  standingWaterColor: [number, number, number, number];
  transparentWaterDepth: number;
  minWaterOpacity: number;
  additiveBlending: boolean;
  standingWaterTexture: string;
  waterTexture: string;
  waterRepeatCount: number;
}

export interface WireScorch {
  location: [number, number, number];
  radius: number;
  kind: number;
}

export interface WireWorldProp {
  templateName: string;
  modelKey: string;
  textureOverride?: string;
  position: [number, number, number];
  orientation: number;
  scale: number;
  isTree: boolean;
}

export interface WireGlobalLight {
  ambient: [number, number, number];
  diffuse: [number, number, number];
  direction: [number, number, number];
  active: boolean;
}

export interface WireLighting {
  sunDirection: [number, number, number];
  sunColor: [number, number, number];
  ambientColor: [number, number, number];
  objectLights: WireGlobalLight[];
  terrainLights: WireGlobalLight[];
}

export interface WireFog {
  enabled: boolean;
  color: [number, number, number];
  start: number;
  end: number;
}

/** World-space coordinates are Y-up. All combat clocks count 30 Hz logic ticks. */
export interface WireNuclearBurst {
  id: number;
  center: [number, number, number];
  elapsedTicks: number;
  lifetimeTicks: number;
  frontRadius: number;
  frontStrength: number;
}

export interface WireDamageField {
  /** IDs are unique within a kind. */
  id: number;
  kind: 'radiation' | 'toxin';
  toxinTier?: 'anthrax' | 'gamma';
  center: [number, number, number];
  radius: number;
  spawnFrame: number;
  expiresFrame: number;
  /** Source dose before armor or terrain absorption. */
  damagePerTick?: number;
  tickIntervalFrames?: number;
  nextTickFrame?: number;
}

/** Last visible pose of a confirmed structure or tree loss. */
export interface WireDestruction {
  id: number;
  frame: number;
  position: [number, number, number];
  orientation?: number;
  meshScale?: number;
  templateName: string;
  modelKey: string;
  isStructure: boolean;
  isTree?: boolean;
  objectType?: string;
  teamColor?: [number, number, number, number];
  radius: number;
  height: number;
  direction?: [number, number];
  deathType?: string;
}

export interface WireMissileWake {
  id: number;
  /** Visual width for a missile actor, retained after its flight ends. */
  scale?: number;
  /** Visible nozzle positions, oldest first, with absolute frame numbers. */
  points: [x: number, y: number, z: number, frame: number][];
}

export interface WireGroundBlast {
  id: number;
  center: [number, number, number];
  radius: number;
  spawnFrame: number;
}

export type WireContaminationCell = [x: number, z: number, fallout: number, gas: number,
  dissolved: number, water: number, saturation: number];

export interface WireFrame {
  /** Omitted by legacy packs. An empty grid means this view is clean. */
  contamination?: WireContaminationCell[];
  bridgeDamage?: { index: number; state: 'normal' | 'damaged' | 'reallyDamaged' | 'rubble'; modelKey?: string }[];
  worldRevision: number;
  frame: number;
  timeSeconds: number;
  simPaused: boolean;
  simSpeed: number;
  localPlayerId: number;
  fowShellBypass: boolean;
  objects: WireObject[];
  projectiles: WireProjectile[];
  nuclearBursts?: WireNuclearBurst[];
  damageFields?: WireDamageField[];
  /** An empty history is authoritative. Only legacy packs omit this property. */
  destructions?: WireDestruction[];
  missileWakes?: WireMissileWake[];
  groundBlasts?: WireGroundBlast[];
  /** Air velocity along X and Z in world units per second. */
  windXz?: [number, number];
  particleSystems: WireParticleSystem[];
  laserBeams: WireLaserBeam[];
  sceneLines: WireSceneLine[];
  projectileStreams: WireProjectileStream[];
  floatingTexts: WireFloatingText[];
  events: WireEvent[];
  dynamicLights: WireDynamicLight[];
  fowGrid?: WireFowGrid;
  fowRevision: number;
  cameraCommands: WireCameraCommands;
  hud: WireHud;
}

export interface WireDrawSubObjectVis {
  name: string;
  hidden: boolean;
}

export interface WireDrawModel {
  moduleIndex: number;
  modelKey: string;
  animationName: string | null;
  animationMode: string;
  /** Exact selected INI state. Each slot holds the bases of its numbered pivots. */
  weapons?: WireWeaponSlot[];
  /** Kick per tick, travel limit, velocity damping, return per tick. */
  recoil?: [number, number, number, number];
  turrets?: WireTurret[];
  subObjectVisibility: WireDrawSubObjectVis[];
}

export interface WireWeaponSlot {
  slot: number;
  fire?: string;
  recoil?: string;
  muzzle?: string;
  launch?: string;
}

export interface WireTurret {
  alternate: boolean;
  yaw?: string;
  pitch?: string;
  yawOffset: number;
  pitchOffset: number;
}

export interface WireProductionItem {
  templateName: string;
  progress: number;
  totalTime: number;
  costSupplies: number;
  isUpgrade: boolean;
  progressRatio: number;
}

/** Armor multipliers and collision geometry from the last exported pack tick. */
export interface WirePreviewDefense {
  explosion: number;
  flame: number;
  radiation: number;
  toxin: number;
  airborne: boolean;
  centerHeight?: number;
  sphereRadius?: number;
}

export interface WireObject {
  id: number;
  templateName: string;
  modelKey: string;
  previewDefense?: WirePreviewDefense;
  isTree?: boolean;
  /** Fraction of an ashen crown that has blown away. */
  ash?: number;
  drawModels: WireDrawModel[];
  position: [number, number, number];
  orientation: number;
  velocity: [number, number, number];
  meshScale: number;
  team: string;
  ownerPlayerId: number | null;
  teamColor: [number, number, number, number];
  healthCurrent: number;
  healthMax: number;
  healthFraction: number;
  selected: boolean;
  selectionRadius: number;
  selectionFlashRemaining: number;
  selectionFlashColor: [number, number, number] | null;
  veterancy: string;
  objectType: string;
  buildingType: string | null;
  isUnit: boolean;
  isStructure: boolean;
  underConstruction: boolean;
  constructionPercent: number;
  maxHeightAbovePosition: number;
  destroyed: boolean;
  moving: boolean;
  attacking: boolean;
  isFiringWeapon: boolean;
  bodyDamageState: number;
  fowAlpha: number;
  isExplored: number;
  presentationOpacity: number;
  effectivelyStealthed: boolean;
  disguised: boolean;
  turretAngleDeg: number;
  turretPitchDeg: number;
  altTurretAngleDeg: number;
  altTurretPitchDeg: number;
  toppleLeanRadians: number;
  toppleDir: [number, number];
  localLean: [number, number];
  floatYaw: number;
  floatPitch: number;
  floatEnabled: boolean;
  shadowsEnabled: boolean;
  shadowTypeBits: number;
  radarActive: boolean;
  productionDoorPhase: number;
  statusTint: [number, number, number];
  moveDestination: [number, number, number] | null;
  rallyPoint: [number, number, number] | null;
  productionQueue: WireProductionItem[];
}

export interface WireProjectile {
  id: number;
  meshScale?: number;
  position: [number, number, number];
  velocity: [number, number, number];
  targetPosition: [number, number, number];
  modelKey: string;
  projectileObjectName: string;
  modelHidden: boolean;
  exhaustName: string;
  isHoming: boolean;
}

export interface WireParticleSystem {
  id: number;
  kind: string;
  templateName: string;
  position: [number, number, number];
  spawnedFrame: number;
  active: boolean;
  fxListName: string;
}

export interface WireLaserBeam {
  beamIndex: number;
  from: [number, number, number];
  to: [number, number, number];
  innerColor: [number, number, number, number];
  textureName: string;
  scrollOffset: number;
  segments: WireLaserSegment[];
  softEdge: WireLaserSoftEdge | null;
}

export interface WireLaserSegment {
  start: [number, number, number];
  end: [number, number, number];
  width: number;
  tileFactor: number;
  scrollOffset: number;
}

export interface WireLaserSoftEdge {
  numBeams: number;
  innerWidth: number;
  outerWidth: number;
  outerColor: [number, number, number, number];
  tilingScalar: number;
  scrollRate: number;
}

export interface WireSceneLine {
  start: [number, number, number];
  end: [number, number, number];
  width: number;
  color: [number, number, number, number];
  textureName: string;
  tileFactor: number;
  scrollRate: number;
}

export interface WireProjectileStream {
  shooterId: number;
  points: [number, number, number][];
  textureName: string;
  width: number;
  tileFactor: number;
  scrollRate: number;
}

export interface WireFloatingText {
  kind: string;
  text: string;
  position: [number, number, number];
  color: [number, number, number, number];
  spawnFrame: number;
  timeoutFrame: number;
}

export interface WireEvent {
  shot?: { slot: number; barrel: number; sequence: number; frame: number; modules?: number[] };
  kind: string;
  objectId: number | null;
  targetId: number | null;
  position: [number, number, number] | null;
  amount: number | null;
  templateName: string | null;
  destroyed: boolean | null;
}

export interface WireDynamicLight {
  position: [number, number, number];
  color: [number, number, number];
  radius: number;
  intensity: number;
}

export interface WireFowGrid {
  active: boolean;
  gridWidth: number;
  gridHeight: number;
  textureWidth: number;
  textureHeight: number;
  originXz: [number, number];
  cellSizeXz: [number, number];
  clearAlpha: number;
  fogAlpha: number;
  shroudAlpha: number;
  shroudColor: [number, number, number];
  texelsB64: string;
}

export interface WireCameraShaker {
  epicenter: [number, number, number];
  amplitude: number;
  duration: number;
  radius: number;
}

export interface WireCameraCommands {
  focus: [number, number, number] | null;
  zoom: [number, number] | null;
  pitch: [number, number] | null;
  rotate: [number, number] | null;
  shakers: WireCameraShaker[];
  bwMode: [boolean, number] | null;
  fadeType: number;
  fadeIntensity: number;
  fadeDiffuse: number;
}

export interface WirePlayerInfo {
  id: number;
  name: string;
  team: string;
  allianceTeam: number;
  isAlive: boolean;
  isLocal: boolean;
  isAi: boolean;
  colorRgb: [number, number, number];
}

export interface WireCameo {
  templateName: string;
  canMake: number;
  buildCost: number | null;
  available: boolean;
  helpStatus: string | null;
  buildableHidden: boolean;
}

export interface WireSuperweaponTimer {
  name: string;
  templateName: string;
  rechargeTime: number;
  remaining: number;
  unlocked: boolean;
  ready: boolean;
}

export interface WireAction {
  sourceId: number;
  name: string;
  label: string;
  kind: 'promotion' | 'order' | 'weapon' | 'upgrade' | 'power' | 'superweapon' | 'cancel' | 'build' | 'train' | 'legacy';
  target: 'none' | 'ground' | 'object' | 'either';
  enabled: boolean;
  status: string;
  progress: number | null;
  cost: number | null;
}

export interface WireHud {
  actions?: WireAction[];
  rank?: number;
  rankProgress?: number;
  promotionPoints?: number;
  totalPlayTimeSeconds: number;
  localPlayerId: number;
  localTeam: string;
  localTeamBasePosition: [number, number, number] | null;
  localSupplies: number;
  localPower: number;
  localPowerProduced: number;
  localPowerConsumed: number;
  localColorRgb: [number, number, number];
  localIsAlive: boolean;
  radarUiEnabled: boolean;
  selected: number[];
  players: WirePlayerInfo[];
  canMakeCameos: WireCameo[];
  canMakeProducerId: number | null;
  superweaponTimers: WireSuperweaponTimer[];
  matchOver: boolean;
  victoryLabel: string | null;
}

export interface WireW3DModel {
  name: string;
  resolvedFrom: string;
  boundsMin: [number, number, number];
  boundsMax: [number, number, number];
  meshes: WireW3DMesh[];
  hierarchy: WireW3DHierarchy | null;
  hlodSubObjects: WireW3DHlodSubObject[];
  animations: WireW3DAnimation[];
}

export interface WireW3DMesh {
  name: string;
  containerName: string;
  vertexCount: number;
  indexCount: number;
  positionsB64: string;
  normalsB64: string;
  uvsB64: string;
  colorsB64: string;
  indicesB64: string;
  boneIndicesB64?: string;
  isSkin: boolean;
  isCameraAligned: boolean;
  isCameraOriented: boolean;
  isTwoSided: boolean;
  isHouseColorMesh: boolean;
  hasExplicitVertexColors: boolean;
  localTransform: number[];
  material: WireW3DMaterial;
}

export interface WireW3DMaterial {
  name: string;
  diffuse: [number, number, number];
  specular: [number, number, number];
  emissive: [number, number, number];
  shininess: number;
  opacity: number;
  blendMode: string;
  alphaTest: boolean;
  alphaRef: number;
  textureName: string | null;
  usesZhcTexture: boolean;
  uPerSec: number;
  vPerSec: number;
  uScale: number;
  vScale: number;
}

export interface WireW3DHierarchy {
  name: string;
  pivots: WireW3DPivot[];
}

export interface WireW3DPivot {
  name: string;
  parentIndex: number;
  localMatrix: number[];
  bindGlobalMatrix: number[];
}

export interface WireW3DHlodSubObject {
  meshName: string;
  boneIndex: number;
  isAggregate: boolean;
  isEmitter: boolean;
  isDazzle: boolean;
}

export interface WireW3DAnimation {
  name: string;
  frameRate: number;
  numFrames: number;
  pivotCount: number;
  sampleFrames: number[];
  globalMatricesB64: string;
}

export type ClientCommand =
  | { type: 'action'; sourceId: number; name: string; location?: [number, number, number]; targetId?: number }
  | { type: 'select'; ids: number[]; additive?: boolean }
  | { type: 'move'; ids: number[]; destination: [number, number, number] }
  | { type: 'attackMove'; ids: number[]; destination: [number, number, number] }
  | { type: 'attackTarget'; ids: number[]; targetId: number }
  | { type: 'stop'; ids: number[] }
  | { type: 'guard'; ids: number[]; position: [number, number, number] }
  | { type: 'buildStructure'; builderIds: number[]; templateName: string; location: [number, number, number] }
  | { type: 'trainUnit'; producerId: number; templateName: string; quantity?: number }
  | { type: 'sell'; objectId: number }
  | { type: 'simControl'; paused?: boolean; speed?: number; step?: number }
  | { type: 'loadMap'; mapPath: string; seed?: number }
  | { type: 'requestWorld' };

export type ServerMessage =
  | { kind: 'frame'; data: WireFrame }
  | { kind: 'worldChanged'; worldRevision: number; mapPath: string }
  | { kind: 'ack'; command: string; ok: boolean; detail: string | null }
  | { kind: 'error'; message: string };

// ---------------------------------------------------------------------------
// Fast base64 -> TypedArray decoders (little-endian wire format)
// ---------------------------------------------------------------------------

function decodeBytes(b64: string): Uint8Array {
  if (!b64) return new Uint8Array(0);
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    bytes[i] = bin.charCodeAt(i);
  }
  return bytes;
}

export function decodeUint8(b64: string): Uint8Array {
  return decodeBytes(b64);
}

export function decodeFloat32(b64: string): Float32Array {
  const bytes = decodeBytes(b64);
  return new Float32Array(bytes.buffer, bytes.byteOffset, Math.floor(bytes.byteLength / 4));
}

export function decodeInt16(b64: string): Int16Array {
  const bytes = decodeBytes(b64);
  return new Int16Array(bytes.buffer, bytes.byteOffset, Math.floor(bytes.byteLength / 2));
}

export function decodeUint16(b64: string): Uint16Array {
  const bytes = decodeBytes(b64);
  return new Uint16Array(bytes.buffer, bytes.byteOffset, Math.floor(bytes.byteLength / 2));
}

export function decodeUint32(b64: string): Uint32Array {
  const bytes = decodeBytes(b64);
  return new Uint32Array(bytes.buffer, bytes.byteOffset, Math.floor(bytes.byteLength / 4));
}

export function encodeFloat32(arr: Float32Array): string {
  const bytes = new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength);
  let bin = '';
  for (let i = 0; i < bytes.length; i++) {
    bin += String.fromCharCode(bytes[i]);
  }
  return btoa(bin);
}

export function encodeInt16(arr: Int16Array): string {
  const bytes = new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength);
  let bin = '';
  for (let i = 0; i < bytes.length; i++) {
    bin += String.fromCharCode(bytes[i]);
  }
  return btoa(bin);
}

export function encodeUint8(arr: Uint8Array): string {
  let bin = '';
  for (let i = 0; i < arr.length; i++) {
    bin += String.fromCharCode(arr[i]);
  }
  return btoa(bin);
}
