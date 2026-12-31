// Top-level Three.js renderer orchestrating terrain, roads/bridges, water,
// entities, VFX, FOW, lighting/shadows, post-processing, tactical overlays,
// and an isolated W3D Model Lab turntable sub-scene.

import * as THREE from 'three';
import { TextureCache } from '../assets/TextureCache.ts';
import { W3DModelCache, type InstancedW3DHandle } from '../assets/W3DModelCache.ts';
import { RtsCameraController } from '../camera/RtsCameraController.ts';
import type { EngineClient, FrameInterpolator } from '../protocol/EngineClient.ts';
import type { WireFrame, WireW3DModel, WireWorld } from '../protocol/types.ts';
import { createRenderBackend, type GpuBackendPreference, type RenderBackend } from './BackendFactory.ts';
import { EntityRenderer } from './entities/EntityRenderer.ts';
import { FowSystem } from './fow/FowSystem.ts';
import { TacticalOverlayCanvas } from './overlays/TacticalOverlayCanvas.ts';
import { Quality } from './Quality.ts';
import { PerfMonitor, type PerfSummary } from './PerfMonitor.ts';
import { PostProcessPipeline } from './post/PostProcessPipeline.ts';
import { PropAndTreeRenderer } from './props/PropAndTreeRenderer.ts';
import { RoadAndBridgeRenderer } from './terrain/RoadAndBridgeRenderer.ts';
import { TerrainRenderer, type TerrainDebugMode } from './terrain/TerrainRenderer.ts';
import { CombatScene } from './vfx/CombatScene.ts';
import { VfxRenderer } from './vfx/VfxRenderer.ts';
import { SunShadow } from './SunShadow.ts';
import { EffectLights } from './EffectLights.ts';
import { WaterRenderer } from './water/WaterRenderer.ts';

export interface RenderStats {
  fps: number;
  frameMs: number;
  drawCalls: number;
  triangles: number;
  entityCount: number;
  particleCount: number;
}

export interface LightingSettings {
  sunAzimuthDeg: number;
  sunElevationDeg: number;
  sunIntensity: number;
  ambientIntensity: number;
  fogEnabled: boolean;
  fogStart: number;
  fogEnd: number;
  shadowsEnabled: boolean;
}

export class GeneralsRenderer {
  readonly backend: RenderBackend;
  readonly webgl: THREE.WebGLRenderer;
  get backendLabel(): string { return this.backend.label; }
  readonly isWebGPU: boolean;
  readonly quality = new Quality(new URLSearchParams(window.location.search).get('quality'), navigator.hardwareConcurrency || 8);
  readonly perf = new PerfMonitor(180);
  lastPerf: PerfSummary | null = null;
  readonly scene = new THREE.Scene();
  readonly labScene = new THREE.Scene();
  readonly camera: THREE.PerspectiveCamera;
  readonly cameraCtrl: RtsCameraController;
  readonly textures: TextureCache;
  readonly modelCache: W3DModelCache;
  readonly fow: FowSystem;
  readonly terrain: TerrainRenderer;
  readonly roads: RoadAndBridgeRenderer;
  readonly props: PropAndTreeRenderer;
  readonly water: WaterRenderer;
  readonly entities: EntityRenderer;
  readonly vfx: VfxRenderer;
  readonly combat = new CombatScene();
  readonly post: PostProcessPipeline;
  readonly overlay: TacticalOverlayCanvas;

  private readonly placementGroup = new THREE.Group();
  private placementHandle: InstancedW3DHandle | null = null;
  private placementBox: THREE.Mesh<THREE.BoxGeometry, THREE.MeshStandardMaterial> | null = null;
  private placementRing: THREE.Mesh | null = null;
  private placementTemplate: string | null = null;
  private placementToken = 0;

  private readonly sunLight: THREE.DirectionalLight;
  private readonly sunShadow = new SunShadow();
  private readonly effectLights = new EffectLights();
  private readonly fillLights = [new THREE.DirectionalLight(), new THREE.DirectionalLight()];
  private lastSimulationFrame = -1;
  private readonly ambientLight: THREE.HemisphereLight;
  private readonly labSunLight: THREE.DirectionalLight;
  private readonly labGroup = new THREE.Group();
  private labModelHandle: InstancedW3DHandle | null = null;
  private labGrid: THREE.GridHelper;
  private fogColor = new THREE.Color(0x8aa2bb);
  private sunDir = new THREE.Vector3(-0.48, 0.78, -0.4).normalize();
  private sunColor = new THREE.Color(1.0, 0.94, 0.82);
  private ambientColor = new THREE.Color(0.42, 0.48, 0.58);
  private defaultCameraFocus: [number, number, number] | null = null;

  mode: 'battle' | 'lab' = 'battle';
  readonly lighting: LightingSettings = {
    sunAzimuthDeg: 40,
    sunElevationDeg: 52,
    sunIntensity: 1.45,
    ambientIntensity: 0.78,
    fogEnabled: true,
    fogStart: 560,
    fogEnd: 1500,
    shadowsEnabled: true,
  };

  readonly stats: RenderStats = {
    fps: 60,
    frameMs: 16.6,
    drawCalls: 0,
    triangles: 0,
    entityCount: 0,
    particleCount: 0,
  };

  private cssW = 1280;
  private cssH = 720;
  private fpsAccum = 0;
  private fpsFrames = 0;

  static async create(
    webglCanvas: HTMLCanvasElement,
    overlayCanvas: HTMLCanvasElement,
    client: EngineClient,
    preference: GpuBackendPreference = 'webgl2',
  ): Promise<GeneralsRenderer> {
    const backend = await createRenderBackend(webglCanvas, preference);
    return new GeneralsRenderer(backend, overlayCanvas, client);
  }

  constructor(backend: RenderBackend, overlayCanvas: HTMLCanvasElement, client: EngineClient) {
    this.backend = backend;
    this.webgl = backend.renderer;
    this.isWebGPU = backend.isWebGPU;
    // A frame includes mirror, shadows, scene, gas, glow and image resolve.
    // Three's automatic reset counts only the most recent render pass.
    this.webgl.info.autoReset = false;

    this.camera = new THREE.PerspectiveCamera(38, 16 / 9, 2, 4500);
    if (backend.gpu) {
      this.camera.coordinateSystem = backend.gpu.coordinateSystem;
      this.camera.updateProjectionMatrix();
    }
    this.cameraCtrl = new RtsCameraController(this.camera);

    this.textures = new TextureCache((name) => client.textureUrl(name), this.backend.capabilities.getMaxAnisotropy(),
      { url: name => client.compressedUrl(name), renderer: this.webgl });
    this.modelCache = new W3DModelCache(client, this.textures);
    this.fow = new FowSystem();
    this.fow.native = backend.shroud?.(this.fow.uniforms);
    this.terrain = new TerrainRenderer(this.textures, this.fow);
    this.terrain.native = backend.ground;
    this.terrain.wind = backend.wind;
    this.terrain.useStandardMaterials = this.isWebGPU && !backend.ground;
    this.roads = new RoadAndBridgeRenderer(this.textures, this.modelCache, this.fow);
    this.props = new PropAndTreeRenderer(this.modelCache, this.textures, this.fow);
    this.props.wind.native = backend.wind;
    this.water = new WaterRenderer(this.fow);
    this.water.useStandardMaterials = this.isWebGPU && !backend.water;
    if (backend.water) this.water.native = u => backend.water!(u, this.sunLight);
    this.entities = new EntityRenderer(this.modelCache);
    this.vfx = new VfxRenderer(this.modelCache);
    this.vfx.useStandardMaterials = this.isWebGPU;
    this.post = new PostProcessPipeline(1280, 720);
    this.post.resolve = backend.resolve;
    this.overlay = new TacticalOverlayCanvas(overlayCanvas, id => this.entities.visiblePosition(id));
    this.placementGroup.name = 'building-placement-ghost';
    this.placementGroup.visible = false;

    // Main battlefield lighting
    this.ambientLight = new THREE.HemisphereLight();
    this.sunLight = new THREE.DirectionalLight();
    this.sunLight.castShadow = true;
    this.sunLight.shadow.mapSize.set(2048, 2048);
    this.scene.add(this.ambientLight, this.sunLight, this.sunLight.target, ...this.fillLights, ...this.effectLights.lights);
    this.scene.add(
      this.terrain.group,
      this.roads.group,
      this.props.group,
      this.water.group,
      this.entities.group,
      this.placementGroup,
      this.vfx.group,
      this.combat.ground.group,
      this.combat.ruins.group,
    );
    this.scene.background = new THREE.Color(0x0b1524);

    // Isolated W3D Model Lab turntable scene
    this.labScene.background = new THREE.Color(0x0c1625);
    this.labSunLight = new THREE.DirectionalLight(0xfff3de, 1.8);
    this.labSunLight.position.set(60, 90, 70);
    this.labSunLight.castShadow = true;
    const labHemi = new THREE.HemisphereLight(0xb8d4f4, 0x263242, 0.95);
    this.labGrid = new THREE.GridHelper(160, 20, 0x3b6896, 0x1a2c42);
    this.labScene.add(labHemi, this.labSunLight, this.labGrid, this.labGroup);

    this.resize(window.innerWidth, window.innerHeight);
  }

  setQuality(mode: string): void {
    this.quality.select(mode);
    this.resize(this.cssW, this.cssH);
  }

  resize(width: number, height: number): void {
    this.cssW = Math.max(1, width);
    this.cssH = Math.max(1, height);
    const dpr = this.quality.pixelRatio(this.cssW, this.cssH, window.devicePixelRatio || 1);
    this.terrain.detail = this.quality.level;
    this.water.detail = this.quality.level;
    this.post.volumes.detail = this.quality.level;
    if (this.backend.gas) this.backend.gas.volumes.detail = this.quality.level;
    this.webgl.setPixelRatio(dpr);
    this.webgl.setSize(this.cssW, this.cssH, false);
    this.camera.aspect = this.cssW / this.cssH;
    this.camera.updateProjectionMatrix();
    this.post.resize(Math.round(this.cssW * dpr), Math.round(this.cssH * dpr));
    this.overlay.resize(this.cssW, this.cssH, Math.min(2, window.devicePixelRatio || 1));
  }

  loadWorld(world: WireWorld, isLiveBridge = true, focus = world.initialCameraPosition): void {
    this.lastSimulationFrame = -1;
    this.post.settings.bwMode = false;
    this.post.settings.fadeType = 0;
    this.fow.reset();
    this.entities.isNight = world.isNight;
    this.fogColor.setRGB(world.fog.color[0], world.fog.color[1], world.fog.color[2]);
    this.sunColor.setRGB(world.lighting.sunColor[0], world.lighting.sunColor[1], world.lighting.sunColor[2]);
    this.ambientColor.setRGB(world.lighting.ambientColor[0], world.lighting.ambientColor[1], world.lighting.ambientColor[2]);
    this.sunDir.set(...world.lighting.sunDirection).normalize();
    if (this.sunDir.y < 0) {
      this.sunDir.negate();
    }

    // Sync inspector sliders to map lighting.
    this.lighting.sunAzimuthDeg = Math.round((Math.atan2(this.sunDir.z, this.sunDir.x) * 180) / Math.PI);
    this.lighting.sunElevationDeg = Math.max(20, Math.round((Math.asin(Math.max(-1, Math.min(1, this.sunDir.y))) * 180) / Math.PI));
    this.lighting.fogEnabled = world.fog.enabled;
    this.lighting.fogStart = world.fog.enabled ? world.fog.start : 650;
    this.lighting.fogEnd = world.fog.enabled ? world.fog.end : 1650;

    // W3D directional lights point along the incoming rays. Three places a
    // light on the opposite side of its target. Keep both authored fills.
    this.fillLights.forEach((light, i) => {
      const fill = world.lighting.objectLights[i + 1];
      if (fill?.active) {
        light.color.setRGB(...fill.diffuse);
        light.position.set(...fill.direction).negate().normalize();
      } else if (i === 0 && !world.lighting.objectLights.length) {
        light.color.setRGB(0.13, 0.17, 0.24);
        light.position.set(-0.8, 0.45, 0.65).normalize();
      } else {
        light.color.setScalar(0);
      }
    });
    this.terrain.build(world, isLiveBridge);
    this.roads.build(world, (x, z) => this.terrain.sampleHeight(x, z), isLiveBridge, this.terrain.flippedAt);
    this.props.build(world.props, isLiveBridge, (x, z) => this.terrain.sampleHeight(x, z), world.heightmap);
    this.water.build(world, this.terrain.getHeightTexture());
    this.combat.ruins.reset(isLiveBridge ? this.modelCache : undefined);
    this.combat.build(world, (x, z) => this.terrain.sampleHeight(x, z), this.fow, this.isWebGPU);
    this.vfx.buildSky(world, this.sunDir);
    this.entities.clear();

    this.defaultCameraFocus = focus ?? [
      (this.terrain.worldBounds.minX + this.terrain.worldBounds.maxX) * 0.5,
      20,
      (this.terrain.worldBounds.minZ + this.terrain.worldBounds.maxZ) * 0.5,
    ];
    this.cameraCtrl.configureWorld(
      this.terrain.worldBounds,
      (x, z) => this.terrain.sampleHeight(x, z),
      this.defaultCameraFocus,
    );

    this.applyLightingSettings();
  }

  applyLightingSettings(): void {
    const az = THREE.MathUtils.degToRad(this.lighting.sunAzimuthDeg);
    const el = THREE.MathUtils.degToRad(Math.max(5, Math.min(89, this.lighting.sunElevationDeg)));
    this.sunDir.set(Math.cos(el) * Math.cos(az), Math.sin(el), Math.cos(el) * Math.sin(az)).normalize();

    this.sunLight.color.copy(this.sunColor);
    // StandardMaterial uses a Lambert diffuse term divided by pi. Match the
    // linear irradiance used by the terrain shader while keeping a softer
    // ground bounce on walls and the undersides of vehicles.
    this.sunLight.intensity = Math.PI * this.lighting.sunIntensity * 0.85;
    this.sunLight.castShadow = this.lighting.shadowsEnabled;
    this.ambientLight.color.copy(this.ambientColor);
    this.ambientLight.groundColor.copy(this.ambientColor).multiplyScalar(0.68);
    this.ambientLight.intensity = Math.PI * this.lighting.ambientIntensity * 1.15;
    for (const light of this.fillLights) light.intensity = Math.PI * this.lighting.ambientIntensity;
    this.scene.fog = this.lighting.fogEnabled
      ? new THREE.Fog(this.fogColor, this.lighting.fogStart, this.lighting.fogEnd)
      : null;
    this.webgl.shadowMap.enabled = this.lighting.shadowsEnabled;

    this.terrain.updateLighting(
      this.sunDir,
      this.sunColor.clone().multiplyScalar(this.lighting.sunIntensity * 0.85),
      this.ambientColor.clone().multiplyScalar(this.lighting.ambientIntensity * 1.15),
      1.0,
      this.lighting.ambientIntensity,
    );
    this.terrain.updateFog(this.lighting.fogEnabled, this.fogColor, this.lighting.fogStart, this.lighting.fogEnd);
    this.water.updateFog(this.lighting.fogEnabled, this.fogColor, this.lighting.fogStart, this.lighting.fogEnd);
  }

  setMode(mode: 'battle' | 'lab'): void {
    if (this.mode === mode) return;
    this.mode = mode;
    this.cameraCtrl.turntableMode = mode === 'lab';
    if (mode === 'lab') {
      this.cameraCtrl.target.set(0, 8, 0);
      this.cameraCtrl.distance = 68;
      this.cameraCtrl.pitch = 0.42;
      this.cameraCtrl.yaw = 0.7;
      this.cameraCtrl.syncCamera();
    } else {
      this.cameraCtrl.resetCamera(this.defaultCameraFocus);
    }
  }

  setTerrainDebugMode(mode: TerrainDebugMode): void {
    this.terrain.setDebugMode(mode);
  }

  /** Show or clear the interactive translucent green 3D building placement ghost. */
  setPlacementPreview(templateName: string | null, modelKey: string | null, yaw = 0): void {
    this.placementToken++;
    this.placementTemplate = templateName;
    if (this.placementBox) {
      this.placementBox.removeFromParent();
      this.placementBox.geometry.dispose();
      this.placementBox.material.dispose();
      this.placementBox = null;
    }
    if (this.placementHandle) {
      this.placementGroup.remove(this.placementHandle.root);
      this.placementHandle.dispose();
      this.placementHandle = null;
    }
    if (this.placementRing) {
      this.placementGroup.remove(this.placementRing);
      this.placementRing.geometry.dispose();
      (this.placementRing.material as THREE.Material).dispose();
      this.placementRing = null;
    }
    if (!templateName) {
      this.placementGroup.visible = false;
      return;
    }
    this.placementGroup.visible = true;

    const ringGeo = new THREE.RingGeometry(24, 28, 36);
    ringGeo.rotateX(-Math.PI / 2);
    const ringMat = new THREE.MeshBasicMaterial({
      color: 0x38e57b,
      transparent: true,
      opacity: 0.78,
      depthWrite: false,
      side: THREE.DoubleSide,
    });
    this.placementRing = new THREE.Mesh(ringGeo, ringMat);
    this.placementRing.position.y = 0.8;
    this.placementGroup.add(this.placementRing);

    const ghostMat = (): THREE.MeshStandardMaterial =>
      new THREE.MeshStandardMaterial({
        color: 0x34d975,
        emissive: 0x0d5c2b,
        emissiveIntensity: 0.65,
        transparent: true,
        opacity: 0.48,
        depthWrite: false,
        roughness: 0.4,
      });

    const token = this.placementToken;
    const key = modelKey || templateName;
    void this.modelCache.instantiate(key, [0.2, 0.85, 0.45, 1], false).then((handle) => {
      if (token !== this.placementToken) {
        handle?.dispose();
        return;
      }
      if (!handle) {
        // Fallback translucent box footprint when no W3D asset is available.
        const box = new THREE.Mesh(new THREE.BoxGeometry(34, 18, 34), ghostMat());
        this.placementBox = box;
        box.position.y = 9;
        this.placementGroup.add(box);
        return;
      }
      handle.root.rotation.y = yaw;
      const gMat = ghostMat();
      handle.root.traverse((node) => {
        if (node instanceof THREE.Mesh) {
          node.castShadow = false;
          node.receiveShadow = false;
          node.material = gMat;
        }
      });
      handle.materials.push(gMat);
      this.placementHandle = handle;
      this.placementGroup.add(handle.root);

      const bounds = new THREE.Box3().setFromObject(handle.root);
      const size = new THREE.Vector3();
      bounds.getSize(size);
      const radius = Math.max(16, Math.hypot(size.x, size.z) * 0.52);
      if (this.placementRing) {
        this.placementRing.geometry.dispose();
        const nextGeo = new THREE.RingGeometry(radius * 0.88, radius, 40);
        nextGeo.rotateX(-Math.PI / 2);
        this.placementRing.geometry = nextGeo;
      }
    });
  }

  updatePlacementCursor(pos: THREE.Vector3 | null): void {
    if (!this.placementTemplate) return;
    if (!pos) {
      this.placementGroup.visible = false;
      return;
    }
    this.placementGroup.visible = true;
    this.placementGroup.position.copy(pos);
  }

  async loadLabModel(name: string, teamColor: [number, number, number, number]): Promise<WireW3DModel | null> {
    if (this.labModelHandle) {
      this.labGroup.remove(this.labModelHandle.root);
      this.labModelHandle.dispose();
      this.labModelHandle = null;
    }
    const handle = await this.modelCache.instantiate(name, teamColor, true);
    if (!handle) return null;
    this.labModelHandle = handle;
    this.labGroup.add(handle.root);

    // Frame camera neatly around loaded model bounds.
    const box = new THREE.Box3().setFromObject(handle.root);
    const center = new THREE.Vector3();
    const size = new THREE.Vector3();
    box.getCenter(center);
    box.getSize(size);
    const maxDim = Math.max(size.x, size.y, size.z, 10);
    this.cameraCtrl.target.copy(center);
    this.cameraCtrl.distance = maxDim * 2.1;
    this.cameraCtrl.syncCamera();
    this.labGrid.scale.setScalar(Math.max(0.5, maxDim / 35));
    return handle.wireModel;
  }

  renderFrame(
    dt: number,
    timeSeconds: number,
    frame: WireFrame | null,
    interpolator: FrameInterpolator,
    isLiveBridge: boolean,
    overrideAlpha?: number,
    frameMs = dt * 1000,
    combatTick?: number,
  ): void {
    if (this.mode === 'battle' && frame && !document.hidden && !this.perf.isBenchmarking && this.quality.observe(frameMs)) {
      this.resize(this.cssW, this.cssH);
    }
    this.webgl.info.reset();
    this.cameraCtrl.update(dt);

    if (this.mode === 'lab') {
      if (this.labModelHandle) {
        if (this.labModelHandle.wireModel && this.labModelHandle.wireModel.animations.length > 0) {
          this.labModelHandle.applyAnimation(0, timeSeconds);
        }
        if (this.labModelHandle.radarPivot) {
          this.labModelHandle.radarPivot.rotation.y = timeSeconds;
        }
        for (const r of this.labModelHandle.rotorPivots) {
          r.rotation.y += dt * 16;
        }
        for (const uv of this.labModelHandle.uvAnimations) {
          uv.texture.offset.x += uv.uPerSec * dt;
          uv.texture.offset.y += uv.vPerSec * dt;
        }
      }
      if (!this.isWebGPU && this.backend.setRenderTarget) {
        this.backend.setRenderTarget(null);
      }
      this.webgl.render(this.labScene, this.camera);
      this.overlay.render(dt, this.camera, [], [], null, this.cssW, this.cssH, 0);
    } else {
      this.sunShadow.fit(this.sunLight, this.sunDir, this.cameraCtrl);
      if (frame) {
        this.fow.update(frame.fowGrid, frame.fowRevision, frame.fowShellBypass);

        this.post.settings.bwMode = frame.cameraCommands.bwMode?.[0] ?? this.post.settings.bwMode;
        this.post.settings.fadeType = frame.cameraCommands.fadeType;
        this.post.settings.fadeDiffuse = frame.cameraCommands.fadeDiffuse;
        const newTick = this.lastSimulationFrame !== frame.frame;
        if (frame.frame < this.lastSimulationFrame) this.vfx.resetEffects();
        if (newTick) this.cameraCtrl.applyCommands(frame.cameraCommands);
        this.lastSimulationFrame = frame.frame;

        const alpha = overrideAlpha ?? interpolator.alpha();
        // Pausing holds the live pose fraction. Dropping it here rewinds
        // impact flashes, wind and debris while the units stay in place.
        const tick = combatTick ?? frame.frame + alpha;
        const effectDt = combatTick === undefined ? (frame.simPaused ? 0 : dt * frame.simSpeed)
          : THREE.MathUtils.clamp(tick / 30 - this.combat.time, 0, 0.1);
        this.combat.update(frame, tick, this.camera);
        this.terrain.updateGround(frame, this.combat, this.camera);
        this.props.updateWind(frame, this.combat);
        this.roads.updateBridges(frame.bridgeDamage);
        this.props.updateDestruction(this.combat.history.destruction.propDamage);
        this.terrain.updateDynamicLights(this.combat.lights);
        this.effectLights.update(this.combat.lights, this.camera);
        this.entities.reconcile(
          frame.objects,
          interpolator,
          alpha,
          timeSeconds,
          effectDt,
          (x, z) => this.terrain.sampleHeight(x, z),
          isLiveBridge,
          this.fow.enabled && !frame.fowShellBypass,
          this.combat.history.destruction.collapsing,
          this.combat.history.destruction,
        );
        this.vfx.ingestEvents(newTick ? this.combat.residualEvents : [], this.combat.residualSystems, effectDt);
        this.vfx.update(effectDt, this.camera, frame.laserBeams, frame.sceneLines, frame.projectileStreams,
          this.combat.projectiles, this.combat, (this.isWebGPU && !this.backend.gas) || !this.post.settings.enabled, frame.objects);
        this.water.update(timeSeconds, this.sunDir, this.sunColor, this.lighting.sunIntensity, frame, this.combat.lights);

        if (this.backend.nativeBatches) {
          this.scene.background = this.fogColor.clone();
          this.backend.nativeBatches.render(this.scene, () => {
            if (this.backend.water) this.water.reflect(this.webgl, this.scene, this.camera);
            if (this.backend.gas && this.post.settings.enabled) {
              this.backend.gas.render(this.backend.gpu!,
                this.scene, this.camera, this.combat, this.sunDir, this.entities.isNight);
            } else this.webgl.render(this.scene, this.camera);
          });
        } else {
          this.water.reflect(this.webgl, this.scene, this.camera);
          this.post.render(this.webgl, this.scene, this.camera, this.combat, this.sunDir, this.entities.isNight);
        }
        this.overlay.render(
          dt,
          this.camera,
          frame.objects,
          frame.floatingTexts,
          this.cameraCtrl.rmbAnchorScreen,
          this.cssW,
          this.cssH,
          frame.frame,
        );
      } else {
        if (this.backend.nativeBatches) {
          this.backend.nativeBatches.render(this.scene, () => this.webgl.render(this.scene, this.camera));
        } else {
          this.post.render(this.webgl, this.scene, this.camera);
        }
      }
    }

    const resolve = this.mode === 'battle' && this.post.settings.enabled && this.post.settings.antialias;
    this.backend.resolve?.present(resolve);
    const extraDraw = Number(resolve && this.backend.resolve?.active === true);
    // Use the actual presentation interval, including GPU/compositor waits.
    // CPU command submission alone can report thousands of FPS on a 60 Hz display.
    this.fpsAccum += frameMs / 1000;
    this.fpsFrames++;
    if (this.fpsAccum >= 0.35) {
      this.stats.fps = Math.round(this.fpsFrames / this.fpsAccum);
      this.fpsAccum = 0;
      this.fpsFrames = 0;
    }
    this.stats.frameMs = frameMs;
    this.stats.drawCalls = (this.backend.info.render.drawCalls ?? this.backend.info.render.calls) + extraDraw;
    this.stats.triangles = this.backend.info.render.triangles + extraDraw;
    this.stats.entityCount = this.entities.entityCount;
    this.stats.particleCount = this.vfx.particleCount + this.combat.plumes.bodies.length;
    this.lastPerf = this.perf.record(frameMs, {
      backend: this.backendLabel,
      quality: this.quality.profile.name,
      width: this.webgl.domElement.width,
      height: this.webgl.domElement.height,
      mode: this.mode,
      tick: this.mode === 'battle' ? frame?.frame : undefined,
      drawCalls: this.stats.drawCalls,
      triangles: this.stats.triangles,
      entities: this.stats.entityCount,
      geometries: this.backend.info.memory.geometries,
      textures: this.backend.info.memory.textures,
    });
  }

  dispose(): void {
    if (this.labModelHandle) this.labModelHandle.dispose();
    this.terrain.dispose();
    this.roads.dispose();
    this.props.dispose();
    this.water.dispose();
    this.entities.dispose();
    this.vfx.dispose();
    this.combat.dispose();
    this.setPlacementPreview(null, null);
    this.sunLight.shadow.dispose();
    this.labSunLight.shadow.dispose();
    this.post.dispose();
    this.fow.dispose();
    this.modelCache.dispose();
    this.textures.dispose();
    this.backend.dispose();
  }
}
