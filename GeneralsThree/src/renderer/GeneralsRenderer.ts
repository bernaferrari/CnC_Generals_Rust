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
import { PerfMonitor, type PerfSummary } from './PerfMonitor.ts';
import { PostProcessPipeline } from './post/PostProcessPipeline.ts';
import { PropAndTreeRenderer } from './props/PropAndTreeRenderer.ts';
import { RoadAndBridgeRenderer } from './terrain/RoadAndBridgeRenderer.ts';
import { TerrainRenderer, type TerrainDebugMode } from './terrain/TerrainRenderer.ts';
import { VfxRenderer } from './vfx/VfxRenderer.ts';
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
  readonly backendLabel: string;
  readonly isWebGPU: boolean;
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
  readonly post: PostProcessPipeline;
  readonly overlay: TacticalOverlayCanvas;

  private readonly placementGroup = new THREE.Group();
  private placementHandle: InstancedW3DHandle | null = null;
  private placementRing: THREE.Mesh | null = null;
  private placementTemplate: string | null = null;
  private placementToken = 0;

  private readonly sunLight: THREE.DirectionalLight;
  private readonly fillLight: THREE.DirectionalLight;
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
    this.backendLabel = backend.label;
    this.isWebGPU = backend.isWebGPU;

    this.camera = new THREE.PerspectiveCamera(38, 16 / 9, 2, 4500);
    this.cameraCtrl = new RtsCameraController(this.camera);

    this.textures = new TextureCache((name) => client.textureUrl(name), this.backend.capabilities.getMaxAnisotropy());
    this.modelCache = new W3DModelCache(client, this.textures);
    this.fow = new FowSystem();
    this.terrain = new TerrainRenderer(this.textures, this.fow);
    this.terrain.useStandardMaterials = this.isWebGPU;
    this.roads = new RoadAndBridgeRenderer(this.textures, this.modelCache);
    this.props = new PropAndTreeRenderer(this.modelCache, this.textures);
    this.water = new WaterRenderer(this.fow);
    this.water.useStandardMaterials = this.isWebGPU;
    this.entities = new EntityRenderer(this.modelCache);
    this.vfx = new VfxRenderer(this.modelCache);
    this.vfx.useStandardMaterials = this.isWebGPU;
    this.post = new PostProcessPipeline(1280, 720);
    this.overlay = new TacticalOverlayCanvas(overlayCanvas);
    this.placementGroup.name = 'building-placement-ghost';
    this.placementGroup.visible = false;

    // Main battlefield lighting
    this.ambientLight = new THREE.HemisphereLight(0xd4e6ff, 0x6b604a, Math.max(1.1, this.lighting.ambientIntensity));
    this.sunLight = new THREE.DirectionalLight(0xfff1d6, Math.max(1.9, this.lighting.sunIntensity));
    this.sunLight.castShadow = true;
    this.sunLight.shadow.mapSize.set(2048, 2048);
    this.sunLight.shadow.camera.near = 40;
    this.sunLight.shadow.camera.far = 1150;
    const s = 280;
    this.sunLight.shadow.camera.left = -s;
    this.sunLight.shadow.camera.right = s;
    this.sunLight.shadow.camera.top = s;
    this.sunLight.shadow.camera.bottom = -s;
    this.sunLight.shadow.bias = -0.0002;
    this.sunLight.shadow.normalBias = 0.65;
    this.fillLight = new THREE.DirectionalLight(0x9fc2f0, 0.85);
    this.fillLight.position.set(-280, 220, 260);
    this.scene.add(this.ambientLight, this.sunLight, this.sunLight.target, this.fillLight);
    this.scene.add(
      this.terrain.group,
      this.roads.group,
      this.props.group,
      this.water.group,
      this.entities.group,
      this.placementGroup,
      this.vfx.group,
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

  resize(width: number, height: number): void {
    this.cssW = Math.max(1, width);
    this.cssH = Math.max(1, height);
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    this.webgl.setPixelRatio(dpr);
    this.webgl.setSize(this.cssW, this.cssH, false);
    this.camera.aspect = this.cssW / this.cssH;
    this.camera.updateProjectionMatrix();
    this.post.resize(Math.round(this.cssW * dpr), Math.round(this.cssH * dpr));
    this.overlay.resize(this.cssW, this.cssH, dpr);
  }

  loadWorld(world: WireWorld, isLiveBridge = true): void {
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

    this.terrain.build(world, isLiveBridge);
    this.roads.build(world, (x, z) => this.terrain.sampleHeight(x, z), isLiveBridge);
    this.props.build(world.props, isLiveBridge);
    this.water.build(world, this.terrain.getHeightTexture());
    this.vfx.buildSky(world);
    this.entities.clear();

    this.defaultCameraFocus = world.initialCameraPosition ?? [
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
    this.sunLight.intensity = this.lighting.sunIntensity * 1.45;
    this.sunLight.castShadow = this.lighting.shadowsEnabled;
    this.ambientLight.intensity = this.lighting.ambientIntensity * 1.35;
    this.fillLight.intensity = 0.65 * this.lighting.ambientIntensity;
    this.webgl.shadowMap.enabled = this.lighting.shadowsEnabled;

    this.terrain.updateLighting(
      this.sunDir,
      this.sunColor.clone().multiplyScalar(this.lighting.sunIntensity * 0.85),
      this.ambientColor.clone().multiplyScalar(this.lighting.ambientIntensity * 1.15),
      1.0,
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
  ): void {
    const t0 = performance.now();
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
      // Standard Three.js directional shadow camera centered on the camera target.
      this.sunLight.target.position.copy(this.cameraCtrl.target);
      this.sunLight.position.copy(this.cameraCtrl.target).addScaledVector(this.sunDir, 480);
      this.sunLight.target.updateMatrixWorld();
      this.sunLight.updateMatrixWorld();
      if (!this.isWebGPU) {
        this.terrain.updateShadowMap(
          this.sunLight.shadow.map ? this.sunLight.shadow.map.texture : null,
          this.sunLight.shadow.matrix,
          this.lighting.shadowsEnabled,
          this.sunLight.shadow.mapSize.x,
        );
      }

      if (frame) {
        this.fow.update(frame.fowGrid, frame.fowRevision, frame.fowShellBypass);
        this.terrain.updateDynamicLights(frame.dynamicLights);
        this.post.settings.bwMode = frame.cameraCommands.bwMode?.[0] ?? this.post.settings.bwMode;
        this.post.settings.fadeType = frame.cameraCommands.fadeType;
        this.post.settings.fadeIntensity = frame.cameraCommands.fadeIntensity;
        this.cameraCtrl.applyCommands(frame.cameraCommands);

        const alpha = overrideAlpha ?? interpolator.alpha();
        this.entities.reconcile(
          frame.objects,
          interpolator,
          alpha,
          timeSeconds,
          dt,
          (x, z) => this.terrain.sampleHeight(x, z),
          isLiveBridge,
          this.fow.enabled,
        );
        this.vfx.ingestEvents(frame.events, frame.particleSystems, dt);
        this.vfx.update(dt, this.camera, frame.laserBeams, frame.sceneLines, frame.projectileStreams, frame.projectiles);
        this.water.update(timeSeconds, this.sunDir, this.sunColor);

        if (this.isWebGPU) {
          this.scene.background = this.fogColor.clone();
          this.webgl.render(this.scene, this.camera);
        } else {
          this.post.render(this.webgl, this.scene, this.camera);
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
        if (this.isWebGPU) {
          this.webgl.render(this.scene, this.camera);
        } else {
          this.post.render(this.webgl, this.scene, this.camera);
        }
      }
    }

    const elapsed = performance.now() - t0;
    this.fpsAccum += dt;
    this.fpsFrames++;
    if (this.fpsAccum >= 0.35) {
      this.stats.fps = Math.round(this.fpsFrames / this.fpsAccum);
      this.fpsAccum = 0;
      this.fpsFrames = 0;
    }
    this.stats.frameMs = elapsed;
    this.stats.drawCalls = this.mode === 'lab' || this.isWebGPU ? this.backend.info.render.calls : this.post.lastSceneDrawCalls;
    this.stats.triangles = this.mode === 'lab' || this.isWebGPU ? this.backend.info.render.triangles : this.post.lastSceneTriangles;
    this.stats.entityCount = this.entities.entityCount;
    this.stats.particleCount = this.vfx.particleCount;
    this.lastPerf = this.perf.record(elapsed, {
      backend: this.backendLabel,
      mode: this.mode,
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
    this.setPlacementPreview(null, null);
    this.post.dispose();
    this.fow.dispose();
    this.modelCache.dispose();
    this.textures.dispose();
    this.webgl.dispose();
  }
}
