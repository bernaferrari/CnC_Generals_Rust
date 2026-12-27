// Multi-tile terrain renderer using WebGL2 `sampler2DArray`, directional +
// dynamic lights, distance fog, projected FOW shroud, live shader debug modes,
// and CPU triangle height sampling for camera/picking/overlays.
//
// Ported from `terrain.wgsl` and `terrain_visual/` semantics in `GeneralsRust`.

import * as THREE from 'three';
import { StandardShroud, bakeGroundMap } from './StandardGround.ts';
import { Meadow } from './Meadow.ts';
import { GroundWear } from './GroundWear.ts';
import type { CombatScene } from '../vfx/CombatScene.ts';
import type { WireDynamicLight, WireFrame, WireWorld } from '../../protocol/types.ts';
import { buildTerrainCorners, encodeGrain, MAX_TERRAIN_LAYERS, worldHeights } from './TerrainData.ts';
import { terrainDiagonals, triangleHeight } from './TerrainDiagonals.ts';
import { terrainChunks } from './TerrainChunks.ts';
import { roadPoints } from './RoadSurface.ts';
import groundShader from './ground.glsl?raw';
import type { TextureCache } from '../../assets/TextureCache.ts';
import type { FowSystem } from '../fow/FowSystem.ts';
import { projectedShroud } from '../fow/ProjectedShroud.ts';

export type TerrainDebugMode = 0 | 1 | 2 | 3 | 4 | 5;
// 0 = Lit, 1 = Wireframe, 2 = Normals, 3 = Tile IDs, 4 = Height Heatmap, 5 = Shroud

const TILE_TEX_SIZE = 256;
const MAX_DYNAMIC_LIGHTS = 12;

export class TerrainRenderer {
  readonly group = new THREE.Group();
  private readonly meshes: THREE.Mesh[] = [];
  material: THREE.ShaderMaterial | null = null;
  private standardShroud?: StandardShroud;
  private stdMaterial: THREE.MeshStandardMaterial | null = null;
  useStandardMaterials = false;
  native?: typeof import('./NativeGround.ts').nativeGround;
  wind?: typeof import('./NativeWind.ts').nativeWind;
  detail = 2;
  private surface?: ReturnType<NonNullable<TerrainRenderer['native']>>;

  private wear?: GroundWear;
  private meadow?: Meadow;
  private width = 0;
  private height = 0;
  private scale = 10;
  private borderSize = 0;
  private heights: Float32Array = new Float32Array(0);
  private flips: Uint8Array = new Uint8Array(0);
  private tileMapBytes: Uint8Array = new Uint8Array(0);
  private heightTex: THREE.DataTexture | null = null;
  private tileMapTex: THREE.DataTexture | null = null;
  private tileArrayTex: THREE.DataArrayTexture | null = null;
  private minHeight = 0;
  private maxHeight = 100;
  private tileCount = 4;

  // Baked RGB minimap buffer (updated when heightmap or tile textures load).
  minimapCanvas: HTMLCanvasElement | null = null;
  private readonly raycaster = new THREE.Raycaster();

  constructor(private readonly textures: TextureCache, private readonly fow: FowSystem) {
    this.group.name = 'terrain-root';
  }

  get worldBounds(): { minX: number; maxX: number; minZ: number; maxZ: number } {
    const minX = -this.borderSize * this.scale;
    const minZ = -this.borderSize * this.scale;
    const maxX = (this.width - 1 - this.borderSize) * this.scale;
    const maxZ = (this.height - 1 - this.borderSize) * this.scale;
    return { minX, maxX, minZ, maxZ };
  }

  getHeightTexture(): { texture: THREE.DataTexture | null; minX: number; minZ: number; sizeX: number; sizeZ: number } {
    const b = this.worldBounds;
    return {
      texture: this.heightTex,
      minX: b.minX,
      minZ: b.minZ,
      sizeX: Math.max(1, b.maxX - b.minX),
      sizeZ: Math.max(1, b.maxZ - b.minZ),
    };
  }

  sampleHeight(x: number, z: number): number {
    if (this.width < 2 || this.height < 2 || this.heights.length === 0) return 0;
    const gx = Math.max(0, Math.min(this.width - 1, x / this.scale + this.borderSize));
    const gz = Math.max(0, Math.min(this.height - 1, z / this.scale + this.borderSize));
    const ix = Math.min(this.width - 2, Math.floor(gx));
    const iz = Math.min(this.height - 2, Math.floor(gz));
    const fx = gx - ix;
    const fz = gz - iz;
    const h00 = this.heights[iz * this.width + ix];
    const h10 = this.heights[iz * this.width + ix + 1];
    const h01 = this.heights[(iz + 1) * this.width + ix];
    const h11 = this.heights[(iz + 1) * this.width + ix + 1];
    return triangleHeight(h00, h10, h01, h11, fx, fz, !!this.flips[iz * this.width + ix]);
  }

  readonly flippedAt = (x: number, z: number): boolean => {
    const col = Math.floor(x / this.scale) + this.borderSize;
    const row = Math.floor(z / this.scale) + this.borderSize;
    return !!this.flips[row * this.width + col];
  };

  pick(ndcX: number, ndcY: number, camera: THREE.Camera): THREE.Vector3 | null {
    if (!this.meshes.length) return null;
    this.raycaster.setFromCamera(new THREE.Vector2(ndcX, ndcY), camera);
    const hits = this.raycaster.intersectObjects(this.meshes, false);
    if (hits.length > 0) {
      return hits[0].point.clone();
    }
    return null;
  }

  build(world: WireWorld, isLiveBridge = true): void {
    this.clear();
    const hm = world.heightmap;
    if (!hm || hm.width < 2 || hm.height < 2) {
      return;
    }

    this.width = hm.width;
    this.height = hm.height;
    this.scale = Math.max(1, hm.scale);
    this.borderSize = hm.borderSize;
    const synthetic = world.mapPath.startsWith('demo://') || world.mapPath.startsWith('trace://');
    this.heights = worldHeights(hm, synthetic);
    this.minHeight = hm.minHeight;
    this.maxHeight = Math.max(hm.minHeight + 1, hm.maxHeight);

    const classes = world.textureClasses;
    const numLayers = Math.max(4, Math.min(MAX_TERRAIN_LAYERS, classes.length));
    this.tileCount = numLayers;
    const tileMapBytes = buildTerrainCorners(hm, classes, synthetic, world.use3wayTerrainBlends);
    this.tileMapBytes = tileMapBytes;

    const w = this.width;
    const h = this.height;
    const vertCount = w * h;
    const positions = new Float32Array(vertCount * 3);
    for (let gy = 0; gy < h; gy++) {
      for (let gx = 0; gx < w; gx++) {
        const idx = gy * w + gx;
        positions[idx * 3] = (gx - this.borderSize) * this.scale;
        positions[idx * 3 + 1] = this.heights[idx] ?? 0;
        positions[idx * 3 + 2] = (gy - this.borderSize) * this.scale;
      }
    }

    this.flips = terrainDiagonals(hm, this.heights, synthetic);
    const chunks = terrainChunks(positions, w, h, this.flips);
    const attach = (material: THREE.Material): void => {
      for (const chunk of chunks) {
        const mesh = new THREE.Mesh(chunk, material);
        mesh.name = 'terrain-heightmap';
        mesh.receiveShadow = true;
        this.meshes.push(mesh);
        this.group.add(mesh);
      }
    };

    // Build GPU bed-height DataTexture for water depth optics.
    const bed = new Float32Array(vertCount * 2);
    for (let i = 0; i < vertCount; ++i) {
      bed[2 * i] = this.heights[i];
      bed[2 * i + 1] = this.flips[i];
      // Alpha stores both the natural material flag and the diagonal.
      tileMapBytes[i * 4 + 3] = (tileMapBytes[i * 4 + 3] ? 2 : 0) + this.flips[i];
    }
    this.heightTex = new THREE.DataTexture(bed, w, h, THREE.RGFormat, THREE.FloatType);
    this.heightTex.minFilter = THREE.NearestFilter;
    this.heightTex.magFilter = THREE.NearestFilter;
    this.heightTex.wrapS = THREE.ClampToEdgeWrapping;
    this.heightTex.wrapT = THREE.ClampToEdgeWrapping;
    this.heightTex.flipY = false;
    this.heightTex.needsUpdate = true;

    this.tileMapTex = new THREE.DataTexture(tileMapBytes, w, h, THREE.RGBAFormat, THREE.UnsignedByteType);
    this.tileMapTex.minFilter = THREE.NearestFilter;
    this.tileMapTex.magFilter = THREE.NearestFilter;
    this.tileMapTex.wrapS = THREE.ClampToEdgeWrapping;
    this.tileMapTex.wrapT = THREE.ClampToEdgeWrapping;
    this.tileMapTex.flipY = false;
    this.tileMapTex.needsUpdate = true;

    // Seed procedural DataArrayTexture immediately so terrain renders crisp on frame 0
    // before retail class PNGs finish streaming.
    const arrayData = new Uint8Array(TILE_TEX_SIZE * TILE_TEX_SIZE * 4 * numLayers);
    for (let layer = 0; layer < numLayers; layer++) {
      const className = classes[layer]?.name ?? '';
      this.fillProceduralTile(arrayData, layer, className);
      const size = TILE_TEX_SIZE * TILE_TEX_SIZE * 4;
      encodeGrain(arrayData.subarray(layer * size, (layer + 1) * size), TILE_TEX_SIZE);
    }
    this.tileArrayTex = new THREE.DataArrayTexture(arrayData, TILE_TEX_SIZE, TILE_TEX_SIZE, numLayers);
    this.tileArrayTex.format = THREE.RGBAFormat;
    this.tileArrayTex.type = THREE.UnsignedByteType;
    this.tileArrayTex.colorSpace = THREE.SRGBColorSpace;
    this.tileArrayTex.anisotropy = 4;
    this.tileArrayTex.minFilter = THREE.LinearMipmapLinearFilter;
    this.tileArrayTex.magFilter = THREE.LinearFilter;
    this.tileArrayTex.wrapS = THREE.RepeatWrapping;
    this.tileArrayTex.wrapT = THREE.RepeatWrapping;
    this.tileArrayTex.generateMipmaps = true;
    this.tileArrayTex.needsUpdate = true;

    const dynPos = Array.from({ length: MAX_DYNAMIC_LIGHTS }, () => new THREE.Vector4(0, 0, 0, 0));
    const dynCol = Array.from({ length: MAX_DYNAMIC_LIGHTS }, () => new THREE.Vector4(0, 0, 0, 0));

    const sunDir = new THREE.Vector3(...world.lighting.sunDirection).normalize();

    if (this.useStandardMaterials) {
      this.standardShroud = new StandardShroud(chunks, positions, w, h);
      this.stdMaterial = new THREE.MeshStandardMaterial({
        map: bakeGroundMap(world, this.tileArrayTex, tileMapBytes),
        vertexColors: true, roughness: 0.92, metalness: 0.04,
      });
      attach(this.stdMaterial);
      this.bakeMinimapCanvas(world);
      if (isLiveBridge && !synthetic) void this.streamRetailTiles(world);
      return;
    }

    const bounds = this.worldBounds;
    this.wear = new GroundWear(bounds.minX, bounds.minZ, Math.max(bounds.maxX - bounds.minX, bounds.maxZ - bounds.minZ));
    this.meadow = new Meadow(world, tileMapBytes, this.wear, this.fow, (x, z) => this.sampleHeight(x, z), this.wind);
    this.group.add(this.meadow.group);
    const layerInfo = Array.from({ length: MAX_TERRAIN_LAYERS }, (_, i) => {
      const c = classes[i];
      const repeat = synthetic ? 4 : 2 * Math.max(1, c?.width ?? 1);
      return new THREE.Vector2(1 / (this.scale * repeat), /concrete|pavement|asphalt|urban|tile|brick/i.test(c?.name ?? '') ? 1 : 0);
    });
    if (this.native) {
      const origin = new THREE.Vector2(bounds.minX, bounds.minZ);
      this.surface = this.native(this.tileArrayTex, this.tileMapTex, layerInfo, origin, this.scale,
        new THREE.Vector2(this.minHeight, this.maxHeight), this.wear, this.fow.uniforms, () => this.detail);
      attach(this.surface.material);
      this.bakeMinimapCanvas(world);
      if (isLiveBridge && !synthetic) void this.streamRetailTiles(world);
      return;
    }
    const fill = world.lighting.terrainLights.slice(1, 3);
    const fillDirs = [new THREE.Vector3(), new THREE.Vector3()];
    const fillColors = [new THREE.Vector3(), new THREE.Vector3()];
    fill.forEach((light, i) => {
      if (light.active) {
        fillDirs[i].set(...light.direction).normalize().negate();
        fillColors[i].set(...light.diffuse);
      }
    });
    this.material = new THREE.ShaderMaterial({
      lights: true,
      uniforms: {
        ...THREE.UniformsUtils.clone(THREE.UniformsLib.lights),
        uWear: { value: this.wear.texture },
        uWearUv: { value: this.wear.uv },
        uFillIntensity: { value: 1 },
        uTileArray: { value: this.tileArrayTex },
        uLayerInfo: { value: layerInfo },
        uFillDir: { value: fillDirs },
        uFillColor: { value: fillColors },
        uTileMap: { value: this.tileMapTex },
        uMapDims: { value: new THREE.Vector2(w, h) },
        uTerrainOrigin: { value: new THREE.Vector2(-this.borderSize * this.scale, -this.borderSize * this.scale) },
        uTerrainScale: { value: this.scale },
        uTileCount: { value: numLayers },
        uSunDir: { value: sunDir },
        uSunColor: { value: new THREE.Vector3(...world.lighting.sunColor) },
        uAmbientColor: { value: new THREE.Vector3(...world.lighting.ambientColor) },
        uFogColor: { value: new THREE.Vector3(...world.fog.color) },
        uFogStart: { value: world.fog.enabled ? world.fog.start : 0 },
        uFogEnd: { value: world.fog.enabled ? world.fog.end : 0 },
        uDebugMode: { value: 0 },
        uMinHeight: { value: this.minHeight },
        uMaxHeight: { value: this.maxHeight },
        uDynLightPos: { value: dynPos },
        uDynLightCol: { value: dynCol },
        uDynLightCount: { value: 0 },
        uExposure: { value: 1.0 },
        ...this.fow.uniforms,
      },
      vertexShader: /* glsl */ `
        #include <common>
        #include <shadowmap_pars_vertex>
        out vec3 vWorldPos;
        out vec3 vNormal;
        void main() {
          vec4 worldPosition = modelMatrix * vec4(position, 1.0);
          vec3 transformedNormal = normalMatrix * normal;
          vWorldPos = worldPosition.xyz;
          vNormal = normalize(mat3(modelMatrix) * normal);
          gl_Position = projectionMatrix * viewMatrix * worldPosition;
          #include <shadowmap_vertex>
        }
      `,
      fragmentShader: /* glsl */ `
        precision highp float;
        precision highp sampler2DArray;

        uniform sampler2DArray uTileArray;
        uniform sampler2D uTileMap;
        uniform sampler2D uWear;
        uniform vec4 uWearUv;
        uniform vec2 uMapDims;
        uniform vec2 uTerrainOrigin;
        uniform float uTerrainScale;
        uniform float uTileCount;
        uniform vec3 uSunDir;
        uniform vec3 uSunColor;
        uniform vec3 uAmbientColor;
        uniform vec3 uFogColor;
        uniform float uFogStart;
        uniform float uFogEnd;
        uniform int uDebugMode;
        uniform float uMinHeight;
        uniform float uMaxHeight;
        uniform vec4 uDynLightPos[${MAX_DYNAMIC_LIGHTS}];
        uniform vec4 uDynLightCol[${MAX_DYNAMIC_LIGHTS}];
        uniform int uDynLightCount;
        uniform float uExposure;
        uniform float uFillIntensity;
        #include <common>
        #include <packing>
        #include <shadowmap_pars_fragment>
        uniform bool receiveShadow;
        #include <shadowmask_pars_fragment>

        ${projectedShroud}

        in vec3 vWorldPos;
        in vec3 vNormal;
        uniform vec3 uFillDir[2];
        uniform vec3 uFillColor[2];
        out vec4 fragColor;

        ${groundShader}

        vec3 heatColor(float t) {
          t = clamp(t, 0.0, 1.0);
          return mix(
            mix(vec3(0.08, 0.22, 0.55), vec3(0.18, 0.72, 0.36), smoothstep(0.0, 0.45, t)),
            mix(vec3(0.88, 0.72, 0.20), vec3(0.95, 0.26, 0.18), smoothstep(0.65, 1.0, t)),
            smoothstep(0.4, 0.85, t)
          );
        }

        void main() {
          vec3 N = normalize(vNormal);
          vec3 L = normalize(uSunDir);
          vec3 V = normalize(cameraPosition - vWorldPos);

          float shroud = visibilityAt(vWorldPos.xz);
          vec2 cellPos = (vWorldPos.xz - uTerrainOrigin) / uTerrainScale;
          if (uDebugMode == 2) {
            fragColor = vec4(N * 0.5 + 0.5, 1.0);
            return;
          }
          if (uDebugMode == 3) {
            float id = groundCorner(ivec2(round(cellPos))).r / max(1.0, uTileCount);
            vec3 c = 0.5 + 0.5 * cos(6.28318 * (id + vec3(0.0, 0.33, 0.67)));
            fragColor = vec4(c * (0.4 + 0.6 * max(dot(N, L), 0.0)), 1.0);
            return;
          }
          if (uDebugMode == 4) {
            float hNorm = (vWorldPos.y - uMinHeight) / max(1.0, uMaxHeight - uMinHeight);
            vec3 hc = heatColor(hNorm);
            float contour = smoothstep(0.08, 0.0, abs(fract(vWorldPos.y * 0.1) - 0.5));
            fragColor = vec4(mix(hc, vec3(0.05), contour * 0.45), 1.0);
            return;
          }
          if (uDebugMode == 5) {
            fragColor = vec4(vec3(shroud), 1.0);
            return;
          }

          vec3 dx = dFdx(vWorldPos);
          vec3 dy = dFdy(vWorldPos);
          vec4 ground = groundMaterial(N, cellPos, dx, dy);
          float shadow = getShadowMask();
          vec3 wear = texture(uWear, (vWorldPos.xz - uWearUv.xy) * uWearUv.zw).rgb;
          float relief = dot(wear, vec3(-4.5, 1.8, -0.5));
          vec3 u = cross(dy, N), v = cross(N, dx);
          float det = dot(dx, u);
          vec3 slope = (u * dFdx(relief) + v * dFdy(relief)) * sign(det) / max(0.00001, abs(det));
          N = normalize(grainNormal(N, dx, dy, ground.a) - slope);
          vec3 soil = mix(ground.rgb, vec3(.073, .049, .036), .42);
          ground.rgb = mix(ground.rgb, soil, wear.g * .72);
          ground.rgb *= (1. - wear.r * .72) * (1. - wear.b * .46);
          float ndotl = max(dot(N, L), 0.0);
          float spec = pow(max(dot(N, normalize(L + V)), 0.0), 32.0) * 0.025;
          vec3 light = uAmbientColor + uSunColor * ndotl * mix(0.12, 1.0, shadow);
          for (int i = 0; i < 2; ++i) {
            light += uFillIntensity * uFillColor[i] * max(0.0, dot(N, uFillDir[i]));
          }

          // Dynamic point lights (explosions, muzzle flashes, burning wrecks).
          for (int i = 0; i < ${MAX_DYNAMIC_LIGHTS}; i++) {
            if (i >= uDynLightCount) break;
            vec3 toL = uDynLightPos[i].xyz - vWorldPos;
            float dist = length(toL);
            float rad = max(1.0, uDynLightPos[i].w);
            if (dist < rad) {
              float att = 1.0 - dist / rad;
              att = att * att * uDynLightCol[i].w;
              float dl = max(dot(N, toL / max(dist, 0.001)), 0.0);
              light += uDynLightCol[i].rgb * att * (0.35 + 0.65 * dl);
            }
          }

          vec3 color = (ground.rgb * light + spec * uSunColor * shadow) * uExposure;
          color *= shroudLight(shroud);

          if (uFogEnd > uFogStart) {
            float d = length(cameraPosition - vWorldPos);
            float f = clamp((d - uFogStart) / (uFogEnd - uFogStart), 0.0, 1.0);
            color = mix(color, uFogColor, f);
          }

          #ifdef TONE_MAPPING
            color = toneMapping(color);
          #endif
          fragColor = linearToOutputTexel(vec4(color, 1.0));
        }
      `,
      glslVersion: THREE.GLSL3,
    });

    attach(this.material);
    this.bakeMinimapCanvas(world);

    // Stream real retail terrain class textures into the DataArrayTexture asynchronously
    // only for real retail maps (skip synthetic `demo://` and `trace://` arenas to avoid 404s).
    if (isLiveBridge && !synthetic) {
      void this.streamRetailTiles(world);
    }
  }

  private fillProceduralTile(buf: Uint8Array, layer: number, className: string): void {
    const lower = className.toLowerCase();
    let base: [number, number, number] = [96, 114, 72];
    if (lower.includes('sand') || lower.includes('desert') || lower.includes('beach')) {
      base = [178, 152, 110];
    } else if (lower.includes('rock') || lower.includes('cliff') || lower.includes('mountain')) {
      base = [118, 112, 106];
    } else if (lower.includes('dirt') || lower.includes('mud') || lower.includes('road')) {
      base = [132, 108, 82];
    } else if (lower.includes('snow') || lower.includes('ice')) {
      base = [212, 222, 232];
    } else if (lower.includes('urban') || lower.includes('concrete') || lower.includes('pave')) {
      base = [134, 138, 142];
    } else if (lower.includes('grass') || lower.includes('meadow')) {
      base = [84, 118, 66];
    } else {
      const palette: [number, number, number][] = [
        [88, 118, 68],
        [136, 112, 82],
        [176, 150, 108],
        [114, 110, 104],
        [98, 124, 78],
        [152, 130, 96],
      ];
      base = palette[layer % palette.length];
    }

    const offset = layer * TILE_TEX_SIZE * TILE_TEX_SIZE * 4;
    const hash = (a: number, b: number): number => {
      const s = Math.sin(a * 127.1 + b * 311.7 + layer * 74.7) * 43758.5453;
      return s - Math.floor(s);
    };
    const vnoise = (u: number, v: number, freq: number): number => {
      const x = u * freq;
      const y = v * freq;
      const ix = Math.floor(x);
      const iy = Math.floor(y);
      const fx = x - ix;
      const fy = y - iy;
      const sx = fx * fx * (3 - 2 * fx);
      const sy = fy * fy * (3 - 2 * fy);
      const a = hash(ix % freq, iy % freq);
      const b = hash((ix + 1) % freq, iy % freq);
      const c = hash(ix % freq, (iy + 1) % freq);
      const d = hash((ix + 1) % freq, (iy + 1) % freq);
      return (a * (1 - sx) + b * sx) * (1 - sy) + (c * (1 - sx) + d * sx) * sy;
    };
    for (let y = 0; y < TILE_TEX_SIZE; y++) {
      for (let x = 0; x < TILE_TEX_SIZE; x++) {
        const u = x / TILE_TEX_SIZE;
        const v = y / TILE_TEX_SIZE;
        const n =
          (vnoise(u, v, 6) - 0.5) * 28 +
          (vnoise(u, v, 16) - 0.5) * 18 +
          (vnoise(u, v, 40) - 0.5) * 12;
        const i = offset + (y * TILE_TEX_SIZE + x) * 4;
        buf[i] = Math.max(0, Math.min(255, Math.round(base[0] + n)));
        buf[i + 1] = Math.max(0, Math.min(255, Math.round(base[1] + n * 0.96)));
        buf[i + 2] = Math.max(0, Math.min(255, Math.round(base[2] + n * 0.85)));
        buf[i + 3] = 255;
      }
    }
  }

  private async streamRetailTiles(world: WireWorld): Promise<void> {
    if (!this.tileArrayTex) return;
    const classes = world.textureClasses;
    const target = this.tileArrayTex;
    const img = target.image as { data: Uint8Array; width: number; height: number; depth: number };
    const sliceBytes = TILE_TEX_SIZE * TILE_TEX_SIZE * 4;
    let updated = 0;

    await Promise.all(
      classes.slice(0, this.tileCount).map(async (tc, layer) => {
        const candidate = tc.resolvedTexture ?? tc.name;
        if (!candidate) return;
        const pixels = await this.textures.loadImageData(candidate, TILE_TEX_SIZE);
        if (!pixels || pixels.length !== sliceBytes || target !== this.tileArrayTex) return;
        encodeGrain(pixels, TILE_TEX_SIZE);
        img.data.set(pixels, layer * sliceBytes);
        updated++;
      }),
    );

    if (updated > 0 && target === this.tileArrayTex) {
      this.tileArrayTex.needsUpdate = true;
      if (this.stdMaterial) {
        this.stdMaterial.map?.dispose();
        this.stdMaterial.map = bakeGroundMap(world, target, this.tileMapBytes);
      }
      this.bakeMinimapCanvas(world);
    }
  }

  private bakeMinimapCanvas(world: WireWorld): void {
    const size = 198;
    const canvas = document.createElement('canvas');
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const img = ctx.createImageData(size, size);
    const d = img.data;
    const b = this.worldBounds;
    const spanX = Math.max(1, b.maxX - b.minX);
    const spanZ = Math.max(1, b.maxZ - b.minZ);
    const waterY = world.waterRules.waterHeight;
    const hSpan = Math.max(1, this.maxHeight - this.minHeight);

    // Sample average RGB color per terrain texture array layer (real retail PNGs once streamed).
    const layerColors: [number, number, number][] = [];
    if (this.tileArrayTex) {
      const arr = this.tileArrayTex.image.data as Uint8Array;
      const sliceBytes = TILE_TEX_SIZE * TILE_TEX_SIZE * 4;
      const step = 16; // 16×16 = 256 samples per tile layer
      for (let layer = 0; layer < this.tileCount; layer++) {
        let sr = 0;
        let sg = 0;
        let sb = 0;
        let cnt = 0;
        const baseOff = layer * sliceBytes;
        for (let ty = 0; ty < TILE_TEX_SIZE; ty += step) {
          for (let tx = 0; tx < TILE_TEX_SIZE; tx += step) {
            const p = baseOff + (ty * TILE_TEX_SIZE + tx) * 4;
            sr += arr[p];
            sg += arr[p + 1];
            sb += arr[p + 2];
            cnt++;
          }
        }
        layerColors.push(cnt > 0 ? [sr / cnt, sg / cnt, sb / cnt] : [120, 128, 120]);
      }
    }

    for (let py = 0; py < size; py++) {
      const wz = b.minZ + (py / (size - 1)) * spanZ;
      for (let px = 0; px < size; px++) {
        const wx = b.minX + (px / (size - 1)) * spanX;
        const h = this.sampleHeight(wx, wz);
        const hRight = this.sampleHeight(wx + this.scale, wz);
        const hDown = this.sampleHeight(wx, wz + this.scale);
        const shade = Math.max(0.55, Math.min(1.22, 0.94 + (h - hRight) * 0.028 + (h - hDown) * 0.028));
        const t = Math.max(0, Math.min(1, (h - this.minHeight) / hSpan));

        let r: number;
        let g: number;
        let bl: number;
        if (layerColors.length > 0 && this.tileMapBytes.length >= this.width * this.height * 4) {
          const gx = Math.max(0, Math.min(this.width - 1, Math.round(wx / this.scale + this.borderSize)));
          const gz = Math.max(0, Math.min(this.height - 1, Math.round(wz / this.scale + this.borderSize)));
          const ti = (gz * this.width + gx) * 4;
          const baseL = Math.min(layerColors.length - 1, this.tileMapBytes[ti]);
          const blendL = Math.min(layerColors.length - 1, this.tileMapBytes[ti + 1]);
          const bw = this.tileMapBytes[ti + 2] / 255;
          const c0 = layerColors[baseL];
          const c1 = layerColors[blendL];
          r = (c0[0] * (1 - bw) + c1[0] * bw) * shade;
          g = (c0[1] * (1 - bw) + c1[1] * bw) * shade;
          bl = (c0[2] * (1 - bw) + c1[2] * bw) * shade;
        } else if (world.isSnow) {
          r = (165 + t * 55) * shade;
          g = (175 + t * 50) * shade;
          bl = (190 + t * 45) * shade;
        } else {
          r = (76 + t * 92) * shade;
          g = (98 + t * 62) * shade;
          bl = (62 + t * 54) * shade;
        }

        if (world.waterAreas.length > 0 && h < waterY - 1) {
          r = r * 0.35 + 24;
          g = g * 0.35 + 78;
          bl = bl * 0.35 + 126;
        }

        const i = (py * size + px) * 4;
        d[i] = Math.max(0, Math.min(255, Math.round(r)));
        d[i + 1] = Math.max(0, Math.min(255, Math.round(g)));
        d[i + 2] = Math.max(0, Math.min(255, Math.round(bl)));
        d[i + 3] = 255;
      }
    }
    ctx.putImageData(img, 0, 0);

    // Draw real water area polygons on top for crisp river/lake silhouettes.
    const toPx = (wx: number, wz: number): [number, number] => [
      ((wx - b.minX) / spanX) * size,
      ((wz - b.minZ) / spanZ) * size,
    ];
    if (world.waterAreas.length > 0) {
      ctx.save();
      ctx.fillStyle = 'rgba(42, 118, 172, 0.85)';
      for (const wa of world.waterAreas) {
        if (wa.points.length < 3) continue;
        ctx.beginPath();
        wa.points.forEach((pt, idx) => {
          const [px, py] = toPx(pt[0], pt[2]);
          if (idx === 0) ctx.moveTo(px, py);
          else ctx.lineTo(px, py);
        });
        ctx.closePath();
        ctx.fill();
      }
      ctx.restore();
    }

    // Draw subtle road network lines.
    if (world.roadSegments.length > 0) {
      ctx.save();
      ctx.strokeStyle = 'rgba(105, 96, 82, 0.78)';
      ctx.lineWidth = 1.6;
      ctx.lineCap = 'round';
      for (const seg of world.roadSegments) {
        const [from, to] = roadPoints(seg);
        const [x0, y0] = toPx(from.x, from.z);
        const [x1, y1] = toPx(to.x, to.z);
        ctx.beginPath();
        ctx.moveTo(x0, y0);
        ctx.lineTo(x1, y1);
        ctx.stroke();
      }
      ctx.restore();
    }

    this.minimapCanvas = canvas;
  }

  updateLighting(sunDir: THREE.Vector3, sunColor: THREE.Color, ambientColor: THREE.Color, exposure: number, fillIntensity = 1): void {
    if (!this.material) return;
    this.material.uniforms.uSunDir.value.copy(sunDir).normalize();
    this.material.uniforms.uSunColor.value.set(sunColor.r, sunColor.g, sunColor.b);
    this.material.uniforms.uAmbientColor.value.set(ambientColor.r, ambientColor.g, ambientColor.b);
    this.material.uniforms.uExposure.value = exposure;
    this.material.uniforms.uFillIntensity.value = fillIntensity;
  }

  updateFog(enabled: boolean, color: THREE.Color, start: number, end: number): void {
    if (!this.material) return;
    this.material.uniforms.uFogColor.value.set(color.r, color.g, color.b);
    this.material.uniforms.uFogStart.value = enabled ? start : 0;
    this.material.uniforms.uFogEnd.value = enabled ? end : 0;
  }

  updateGround(frame: WireFrame, combat: CombatScene, camera: THREE.PerspectiveCamera): void {
    this.surface?.update();
    this.standardShroud?.update(this.fow.uniforms);
    this.wear?.update(frame, combat, this.fow, (x, z) => this.sampleHeight(x, z));
    this.meadow?.update(frame, combat, camera, this.detail);
  }

  updateDynamicLights(lights: WireDynamicLight[]): void {
    if (!this.material) return;
    const posArr = this.material.uniforms.uDynLightPos.value as THREE.Vector4[];
    const colArr = this.material.uniforms.uDynLightCol.value as THREE.Vector4[];
    const count = Math.min(MAX_DYNAMIC_LIGHTS, lights.length);
    for (let i = 0; i < count; i++) {
      const l = lights[i];
      posArr[i].set(l.position[0], l.position[1], l.position[2], l.radius);
      colArr[i].set(l.color[0], l.color[1], l.color[2], l.intensity);
    }
    this.material.uniforms.uDynLightCount.value = count;
  }

  setDebugMode(mode: TerrainDebugMode): void {
    this.surface?.setDebugMode(mode);
    if (this.meadow) this.meadow.group.visible = mode === 0;
    if (this.stdMaterial) {
      this.stdMaterial.wireframe = mode === 1;
      return;
    }
    if (!this.material) return;
    this.material.uniforms.uDebugMode.value = mode;
    this.material.wireframe = mode === 1;
  }

  clear(): void {
    this.surface?.material.dispose();
    this.surface = undefined;
    this.meadow?.dispose();
    this.meadow = undefined;
    this.wear?.dispose();
    this.wear = undefined;
    this.width = this.height = 0;
    this.heights = new Float32Array(0);
    this.flips = new Uint8Array(0);
    this.tileMapBytes = new Uint8Array(0);
    this.minimapCanvas = null;
    for (const mesh of this.meshes) {
      this.group.remove(mesh);
      mesh.geometry.dispose();
    }
    this.meshes.length = 0;
    if (this.stdMaterial) {
      this.standardShroud = undefined;
      this.stdMaterial.map?.dispose();
      this.stdMaterial.dispose();
      this.stdMaterial = null;
    }
    if (this.material) {
      this.material.dispose();
      this.material = null;
    }
    if (this.tileArrayTex) {
      this.tileArrayTex.dispose();
      this.tileArrayTex = null;
    }
    if (this.tileMapTex) {
      this.tileMapTex.dispose();
      this.tileMapTex = null;
    }
    if (this.heightTex) {
      this.heightTex.dispose();
      this.heightTex = null;
    }
  }

  dispose(): void {
    this.clear();
  }
}
