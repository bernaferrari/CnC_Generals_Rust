// Multi-tile terrain renderer using WebGL2 `sampler2DArray`, directional +
// dynamic lights, distance fog, projected FOW shroud, live shader debug modes,
// and CPU bilinear height sampling for camera/picking/overlays.
//
// Ported from `terrain.wgsl` and `terrain_visual/` semantics in `GeneralsRust`.

import * as THREE from 'three';
import {
  decodeFloat32,
  decodeInt16,
  type WireDynamicLight,
  type WireWorld,
} from '../../protocol/types.ts';
import type { TextureCache } from '../../assets/TextureCache.ts';
import type { FowSystem } from '../fow/FowSystem.ts';

export type TerrainDebugMode = 0 | 1 | 2 | 3 | 4 | 5;
// 0 = Lit, 1 = Wireframe, 2 = Normals, 3 = Tile IDs, 4 = Height Heatmap, 5 = Shroud

const TILE_TEX_SIZE = 256;
const MAX_DYNAMIC_LIGHTS = 12;

export class TerrainRenderer {
  readonly group = new THREE.Group();
  mesh: THREE.Mesh | null = null;
  material: THREE.ShaderMaterial | null = null;
  private stdMaterial: THREE.MeshStandardMaterial | null = null;
  useStandardMaterials = false;

  private width = 0;
  private height = 0;
  private scale = 10;
  private borderSize = 0;
  private heights: Float32Array = new Float32Array(0);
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
    const gx = Math.max(0, Math.min(this.width - 1.001, x / this.scale + this.borderSize));
    const gz = Math.max(0, Math.min(this.height - 1.001, z / this.scale + this.borderSize));
    const ix = Math.floor(gx);
    const iz = Math.floor(gz);
    const fx = gx - ix;
    const fz = gz - iz;
    const h00 = this.heights[iz * this.width + ix];
    const h10 = this.heights[iz * this.width + ix + 1];
    const h01 = this.heights[(iz + 1) * this.width + ix];
    const h11 = this.heights[(iz + 1) * this.width + ix + 1];
    return (h00 * (1 - fx) + h10 * fx) * (1 - fz) + (h01 * (1 - fx) + h11 * fx) * fz;
  }

  pick(ndcX: number, ndcY: number, camera: THREE.Camera): THREE.Vector3 | null {
    if (!this.mesh) return null;
    this.raycaster.setFromCamera(new THREE.Vector2(ndcX, ndcY), camera);
    const hits = this.raycaster.intersectObject(this.mesh, false);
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
    this.heights = decodeFloat32(hm.heightsB64);
    this.minHeight = hm.minHeight;
    this.maxHeight = Math.max(hm.minHeight + 1, hm.maxHeight);

    const tileNdx = decodeInt16(hm.tileNdxesB64);
    const blendNdx = decodeInt16(hm.blendTileNdxesB64);
    const extraNdx = decodeInt16(hm.extraBlendTileNdxesB64);

    // Map raw tile indices -> texture class index.
    const classes = world.textureClasses;
    const numLayers = Math.max(4, Math.min(32, classes.length || 4));
    this.tileCount = numLayers;

    const mapTileToLayer = (rawTile: number): number => {
      if (classes.length === 0) {
        return Math.max(0, Math.min(numLayers - 1, rawTile));
      }
      // In C&C Generals maps, `c.numTiles` is already the total sub-tile count (`width * width`),
      // and `rawTile` encodes `(tileId << 2) | subTile` (except synthetic/demo 0..N maps).
      const lookup = (t: number): number => {
        for (let i = 0; i < classes.length; i++) {
          const c = classes[i];
          if (t >= c.firstTile && t < c.firstTile + Math.max(1, c.numTiles)) {
            return Math.min(i, numLayers - 1);
          }
        }
        return -1;
      };
      // Check `rawTile >> 2` first when classes have multi-tile ranges (`numTiles > 1`).
      const hasMultiTile = classes.some((c) => c.numTiles > 1);
      let found = hasMultiTile ? lookup(rawTile >> 2) : lookup(rawTile);
      if (found < 0) found = hasMultiTile ? lookup(rawTile) : lookup(rawTile >> 2);
      if (found < 0) found = Math.abs(rawTile) % numLayers;
      return found;
    };

    const w = this.width;
    const h = this.height;
    const vertCount = w * h;
    const positions = new Float32Array(vertCount * 3);
    const uvs = new Float32Array(vertCount * 2);
    const tileLayers = new Float32Array(vertCount * 4); // [baseLayer, blendLayer, blendWeight, extraWeight]
    const blendMeta = new Float32Array(vertCount * 4); // [extraLayer, horiz, vert, diagFlags]

    for (let gy = 0; gy < h; gy++) {
      for (let gx = 0; gx < w; gx++) {
        const idx = gy * w + gx;
        const wx = (gx - this.borderSize) * this.scale;
        const wz = (gy - this.borderSize) * this.scale;
        const wy = this.heights[idx] ?? 0;

        positions[idx * 3] = wx;
        positions[idx * 3 + 1] = wy;
        positions[idx * 3 + 2] = wz;

        uvs[idx * 2] = gx * 0.25;
        uvs[idx * 2 + 1] = gy * 0.25;

        const baseRaw = tileNdx[idx] ?? 0;
        const baseLayer = mapTileToLayer(baseRaw);

        const bRef = blendNdx[idx] ?? 0;
        let bLayer = baseLayer;
        let bWeight = 0;
        let horiz = 0;
        let vert = 0;
        let diag = 0;
        if (bRef > 0 && bRef <= hm.blendedTiles.length) {
          const info = hm.blendedTiles[bRef - 1];
          bLayer = mapTileToLayer(info.blendNdx);
          bWeight = 0.55;
          horiz = info.horiz ? 1 : 0;
          vert = info.vert ? 1 : 0;
          diag = (info.rightDiagonal ? 1 : 0) + (info.leftDiagonal ? 2 : 0) + (info.inverted ? 4 : 0);
        }

        const eRef = extraNdx[idx] ?? 0;
        let eLayer = baseLayer;
        let eWeight = 0;
        if (eRef > 0 && eRef <= hm.extraBlendedTiles.length) {
          const info = hm.extraBlendedTiles[eRef - 1];
          eLayer = mapTileToLayer(info.blendNdx);
          eWeight = 0.45;
        }

        tileLayers[idx * 4] = baseLayer;
        tileLayers[idx * 4 + 1] = bLayer;
        tileLayers[idx * 4 + 2] = bWeight;
        tileLayers[idx * 4 + 3] = eWeight;

        blendMeta[idx * 4] = eLayer;
        blendMeta[idx * 4 + 1] = horiz;
        blendMeta[idx * 4 + 2] = vert;
        blendMeta[idx * 4 + 3] = diag;
      }
    }

    const indices = new Uint32Array((w - 1) * (h - 1) * 6);
    let ptr = 0;
    for (let gy = 0; gy < h - 1; gy++) {
      for (let gx = 0; gx < w - 1; gx++) {
        const a = gy * w + gx;
        const b = a + 1;
        const c = a + w;
        const d = c + 1;
        // Counter-clockwise upward-facing triangles (+Y normal)
        indices[ptr++] = a;
        indices[ptr++] = c;
        indices[ptr++] = b;
        indices[ptr++] = b;
        indices[ptr++] = c;
        indices[ptr++] = d;
      }
    }

    const geo = new THREE.BufferGeometry();
    geo.setAttribute('position', new THREE.BufferAttribute(positions, 3));
    geo.setAttribute('uv', new THREE.BufferAttribute(uvs, 2));
    geo.setAttribute('aTileLayers', new THREE.BufferAttribute(tileLayers, 4));
    geo.setAttribute('aBlendMeta', new THREE.BufferAttribute(blendMeta, 4));
    geo.setIndex(new THREE.BufferAttribute(indices, 1));
    geo.computeVertexNormals();
    geo.computeBoundingSphere();

    // Build GPU bed-height DataTexture for water depth optics.
    const hRgba = new Float32Array(w * h * 4);
    for (let i = 0; i < w * h; i++) {
      hRgba[i * 4] = this.heights[i] ?? 0;
      hRgba[i * 4 + 3] = 1;
    }
    this.heightTex = new THREE.DataTexture(hRgba, w, h, THREE.RGBAFormat, THREE.FloatType);
    this.heightTex.minFilter = THREE.LinearFilter;
    this.heightTex.magFilter = THREE.LinearFilter;
    this.heightTex.wrapS = THREE.ClampToEdgeWrapping;
    this.heightTex.wrapT = THREE.ClampToEdgeWrapping;
    this.heightTex.flipY = false;
    this.heightTex.needsUpdate = true;

    // Build GPU integer tile-map DataTexture for smooth 4-corner bilinear splatting
    // (eliminates both interpolated layer-ID striping and sawtooth flat-triangle seams).
    const tileMapBytes = new Uint8Array(w * h * 4);
    for (let i = 0; i < w * h; i++) {
      tileMapBytes[i * 4] = Math.max(0, Math.min(255, Math.round(tileLayers[i * 4])));
      tileMapBytes[i * 4 + 1] = Math.max(0, Math.min(255, Math.round(tileLayers[i * 4 + 1])));
      tileMapBytes[i * 4 + 2] = Math.max(0, Math.min(255, Math.round(tileLayers[i * 4 + 2] * 255)));
      tileMapBytes[i * 4 + 3] = Math.max(0, Math.min(255, Math.round(blendMeta[i * 4])));
    }
    this.tileMapBytes = tileMapBytes;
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
    }
    this.tileArrayTex = new THREE.DataArrayTexture(arrayData, TILE_TEX_SIZE, TILE_TEX_SIZE, numLayers);
    this.tileArrayTex.format = THREE.RGBAFormat;
    this.tileArrayTex.type = THREE.UnsignedByteType;
    this.tileArrayTex.minFilter = THREE.LinearMipmapLinearFilter;
    this.tileArrayTex.magFilter = THREE.LinearFilter;
    this.tileArrayTex.wrapS = THREE.RepeatWrapping;
    this.tileArrayTex.wrapT = THREE.RepeatWrapping;
    this.tileArrayTex.generateMipmaps = true;
    this.tileArrayTex.needsUpdate = true;

    const dynPos = Array.from({ length: MAX_DYNAMIC_LIGHTS }, () => new THREE.Vector4(0, 0, 0, 0));
    const dynCol = Array.from({ length: MAX_DYNAMIC_LIGHTS }, () => new THREE.Vector4(0, 0, 0, 0));

    const sunDir = new THREE.Vector3(...world.lighting.sunDirection).normalize();

    // WebGPU backend path: vertex-colored MeshStandardMaterial (no raw GLSL3).
    if (this.useStandardMaterials) {
      const colors = new Float32Array(vertCount * 3);
      for (let i = 0; i < vertCount; i++) {
        const layer = Math.round(tileLayers[i * 4]);
        const name = (classes[layer]?.name ?? '').toLowerCase();
        const wy = this.heights[i] ?? 0;
        const hT = Math.max(0, Math.min(1, (wy - this.minHeight) / Math.max(1, this.maxHeight - this.minHeight)));
        let r = 0.36;
        let g = 0.45;
        let b = 0.28;
        if (name.includes('snow') || name.includes('ice')) {
          r = 0.78; g = 0.82; b = 0.86;
        } else if (name.includes('sand') || name.includes('desert')) {
          r = 0.68; g = 0.58; b = 0.42;
        } else if (name.includes('rock') || name.includes('cliff')) {
          r = 0.42; g = 0.40; b = 0.38;
        } else if (name.includes('dirt') || name.includes('mud')) {
          r = 0.48; g = 0.40; b = 0.31;
        } else if (name.includes('concrete') || name.includes('urban')) {
          r = layer % 2 === 0 ? 0.52 : 0.46;
          g = layer % 2 === 0 ? 0.54 : 0.48;
          b = layer % 2 === 0 ? 0.56 : 0.50;
        }
        const shade = 0.86 + hT * 0.18;
        colors[i * 3] = Math.min(1, r * shade);
        colors[i * 3 + 1] = Math.min(1, g * shade);
        colors[i * 3 + 2] = Math.min(1, b * shade);
      }
      geo.setAttribute('color', new THREE.BufferAttribute(colors, 3));
      this.stdMaterial = new THREE.MeshStandardMaterial({
        vertexColors: true,
        roughness: 0.92,
        metalness: 0.04,
      });
      this.mesh = new THREE.Mesh(geo, this.stdMaterial);
      this.mesh.name = 'terrain-heightmap-webgpu';
      this.mesh.receiveShadow = true;
      this.group.add(this.mesh);
      this.bakeMinimapCanvas(world);
      return;
    }

    this.material = new THREE.ShaderMaterial({
      uniforms: {
        uTileArray: { value: this.tileArrayTex },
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
        uShadowMap: { value: null },
        uShadowMatrix: { value: new THREE.Matrix4() },
        uShadowsEnabled: { value: 0 },
        uShadowMapSize: { value: 2048.0 },
        ...this.fow.uniforms,
      },
      vertexShader: /* glsl */ `
        in vec4 aTileLayers;
        in vec4 aBlendMeta;

        out vec3 vWorldPos;
        out vec3 vNormal;
        out vec2 vUv;
        flat out vec4 vTileLayers;
        flat out vec4 vBlendMeta;

        void main() {
          vec4 wp = modelMatrix * vec4(position, 1.0);
          vWorldPos = wp.xyz;
          vNormal = normalize(mat3(modelMatrix) * normal);
          vUv = uv;
          vTileLayers = aTileLayers;
          vBlendMeta = aBlendMeta;
          gl_Position = projectionMatrix * viewMatrix * wp;
        }
      `,
      fragmentShader: /* glsl */ `
        precision highp float;
        precision highp sampler2DArray;

        uniform sampler2DArray uTileArray;
        uniform sampler2D uTileMap;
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
        uniform sampler2D uShadowMap;
        uniform mat4 uShadowMatrix;
        uniform float uShadowsEnabled;
        uniform float uShadowMapSize;

        uniform sampler2D uShroudTex;
        uniform vec2 uShroudOrigin;
        uniform vec2 uShroudSize;
        uniform float uShroudActive;

        in vec3 vWorldPos;
        in vec3 vNormal;
        in vec2 vUv;
        flat in vec4 vTileLayers;
        flat in vec4 vBlendMeta;

        out vec4 fragColor;

        vec3 sampleLayer(float layer, vec2 uv) {
          float idx = clamp(floor(layer + 0.5), 0.0, max(0.0, uTileCount - 1.0));
          return texture(uTileArray, vec3(uv, idx)).rgb;
        }

        vec3 sampleCellAlbedo(ivec2 cell, ivec2 maxCell, vec2 uv) {
          ivec2 c = clamp(cell, ivec2(0), maxCell);
          vec4 td = texelFetch(uTileMap, c, 0);
          float baseL = td.r * 255.0;
          float blendL = td.g * 255.0;
          float blendW = td.b;
          vec3 col = sampleLayer(baseL, uv);
          if (blendW > 0.005) {
            col = mix(col, sampleLayer(blendL, uv), blendW);
          }
          return col;
        }

        vec3 heatColor(float t) {
          t = clamp(t, 0.0, 1.0);
          return mix(
            mix(vec3(0.08, 0.22, 0.55), vec3(0.18, 0.72, 0.36), smoothstep(0.0, 0.45, t)),
            mix(vec3(0.88, 0.72, 0.20), vec3(0.95, 0.26, 0.18), smoothstep(0.65, 1.0, t)),
            smoothstep(0.4, 0.85, t)
          );
        }

        const float UnpackDownscale = 255.0 / 256.0;
        const vec4 PackFactors = vec4(1.0, 256.0, 256.0 * 256.0, 256.0 * 256.0 * 256.0);
        const vec4 UnpackFactors4 = vec4(UnpackDownscale / PackFactors.rgb, 1.0 / PackFactors.a);
        float unpackRGBAToDepth(vec4 v) {
          return dot(v, UnpackFactors4);
        }

        float sampleShadowPCF(vec3 worldPos, vec3 N, vec3 L) {
          if (uShadowsEnabled < 0.5) return 1.0;
          // Offset along surface normal to eliminate terrain self-shadow acne on slopes.
          vec4 sc = uShadowMatrix * vec4(worldPos + N * 0.45, 1.0);
          if (sc.w <= 0.0) return 1.0;
          vec3 proj = sc.xyz / sc.w;
          if (proj.x < 0.0 || proj.x > 1.0 || proj.y < 0.0 || proj.y > 1.0 || proj.z < 0.0 || proj.z > 1.0) {
            return 1.0;
          }
          float bias = max(0.00035, 0.0012 * (1.0 - max(dot(N, L), 0.0)));
          float texel = 1.0 / max(256.0, uShadowMapSize);
          float lit = 0.0;
          for (int ox = -1; ox <= 1; ox++) {
            for (int oy = -1; oy <= 1; oy++) {
              float d = unpackRGBAToDepth(texture(uShadowMap, proj.xy + vec2(float(ox), float(oy)) * texel));
              lit += (proj.z - bias <= d) ? 1.0 : 0.0;
            }
          }
          return lit / 9.0;
        }

        void main() {
          vec3 N = normalize(vNormal);
          vec3 L = normalize(uSunDir);
          vec3 V = normalize(cameraPosition - vWorldPos);

          // Sample projected shroud once (soft floor avoids crushing fogged terrain to linear black).
          float shroud = 1.0;
          if (uShroudActive > 0.5) {
            vec2 suv = clamp((vWorldPos.xz - uShroudOrigin) / uShroudSize, 0.0, 1.0);
            shroud = mix(0.58, 1.0, texture(uShroudTex, suv).r);
          }

          if (uDebugMode == 2) {
            fragColor = vec4(N * 0.5 + 0.5, 1.0);
            return;
          }
          if (uDebugMode == 3) {
            float id = vTileLayers.x / max(1.0, uTileCount);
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

          // Smooth 4-corner bilinear cell splatting (eliminates sawtooth seams & striping).
          vec2 cellPos = (vWorldPos.xz - uTerrainOrigin) / max(1.0, uTerrainScale);
          ivec2 c0 = ivec2(floor(cellPos));
          vec2 f = smoothstep(0.0, 1.0, fract(cellPos));
          ivec2 maxCell = ivec2(uMapDims) - ivec2(1);

          vec3 a00 = sampleCellAlbedo(c0, maxCell, vUv);
          vec3 a10 = sampleCellAlbedo(c0 + ivec2(1, 0), maxCell, vUv);
          vec3 a01 = sampleCellAlbedo(c0 + ivec2(0, 1), maxCell, vUv);
          vec3 a11 = sampleCellAlbedo(c0 + ivec2(1, 1), maxCell, vUv);
          vec3 baseCol = mix(mix(a00, a10, f.x), mix(a01, a11, f.x), f.y);

          vec3 d00 = sampleCellAlbedo(c0, maxCell, vUv * 0.31);
          vec3 albedo = mix(baseCol, d00, 0.14);

          // Macro terrain variation breaks tiling cleanly over large desert/grass expanses.
          float macro = 0.90 + 0.18 * sin(vWorldPos.x * 0.014) * cos(vWorldPos.z * 0.013);
          float micro = 0.95 + 0.08 * sin(vWorldPos.x * 0.085 + vWorldPos.z * 0.073);
          float slopeShade = mix(0.68, 1.0, clamp(N.y, 0.0, 1.0));
          albedo *= macro * micro * slopeShade;

          float ndotl = max(dot(N, L), 0.0);
          vec3 H = normalize(L + V);
          float spec = pow(max(dot(N, H), 0.0), 28.0) * 0.07;
          float shadow = sampleShadowPCF(vWorldPos, N, L);

          vec3 light = uAmbientColor + uSunColor * (ndotl * 1.15 + spec) * mix(0.48, 1.0, shadow);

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

          vec3 color = albedo * light * uExposure;
          color *= shroud;

          if (uFogEnd > uFogStart) {
            float d = length(cameraPosition - vWorldPos);
            float f = clamp((d - uFogStart) / (uFogEnd - uFogStart), 0.0, 1.0);
            color = mix(color, uFogColor, f);
          }

          // Convert output back to linear space so PostProcessPipeline ACES+sRGB
          // renders terrain and MeshStandardMaterial entities identically.
          color = pow(max(color, vec3(0.0)), vec3(2.2));
          fragColor = vec4(color, 1.0);
        }
      `,
      extensions: {
        // GLSL3 / WebGL2 sampler2DArray support
      },
      glslVersion: THREE.GLSL3,
    });

    this.mesh = new THREE.Mesh(geo, this.material);
    this.mesh.name = 'terrain-heightmap';
    this.mesh.receiveShadow = true;
    this.group.add(this.mesh);

    this.bakeMinimapCanvas(world);

    // Stream real retail terrain class textures into the DataArrayTexture asynchronously
    // only for real retail maps (skip synthetic `demo://` and `trace://` arenas to avoid 404s).
    if (isLiveBridge && !world.mapPath.startsWith('demo://') && !world.mapPath.startsWith('trace://')) {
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
    const img = this.tileArrayTex.image as { data: Uint8Array; width: number; height: number; depth: number };
    const sliceBytes = TILE_TEX_SIZE * TILE_TEX_SIZE * 4;
    let updated = 0;

    await Promise.all(
      classes.slice(0, this.tileCount).map(async (tc, layer) => {
        const candidate = tc.resolvedTexture ?? tc.name;
        if (!candidate) return;
        const pixels = await this.textures.loadImageData(candidate, TILE_TEX_SIZE);
        if (!pixels || pixels.length !== sliceBytes) return;
        img.data.set(pixels, layer * sliceBytes);
        updated++;
      }),
    );

    if (updated > 0 && this.tileArrayTex) {
      this.tileArrayTex.needsUpdate = true;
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
          const bw = (this.tileMapBytes[ti + 2] / 255) * 0.6;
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
        const from =
          seg.from[2] === 0 && seg.to[2] === 0 && (Math.abs(seg.from[1]) > 50 || Math.abs(seg.to[1]) > 50)
            ? [seg.from[0], seg.from[1]]
            : [seg.from[0], seg.from[2]];
        const to =
          seg.from[2] === 0 && seg.to[2] === 0 && (Math.abs(seg.from[1]) > 50 || Math.abs(seg.to[1]) > 50)
            ? [seg.to[0], seg.to[1]]
            : [seg.to[0], seg.to[2]];
        const [x0, y0] = toPx(from[0], from[1]);
        const [x1, y1] = toPx(to[0], to[1]);
        ctx.beginPath();
        ctx.moveTo(x0, y0);
        ctx.lineTo(x1, y1);
        ctx.stroke();
      }
      ctx.restore();
    }

    this.minimapCanvas = canvas;
  }

  updateLighting(sunDir: THREE.Vector3, sunColor: THREE.Color, ambientColor: THREE.Color, exposure: number): void {
    if (!this.material) return;
    this.material.uniforms.uSunDir.value.copy(sunDir).normalize();
    this.material.uniforms.uSunColor.value.set(sunColor.r, sunColor.g, sunColor.b);
    this.material.uniforms.uAmbientColor.value.set(ambientColor.r, ambientColor.g, ambientColor.b);
    this.material.uniforms.uExposure.value = exposure;
  }

  updateFog(enabled: boolean, color: THREE.Color, start: number, end: number): void {
    if (!this.material) return;
    this.material.uniforms.uFogColor.value.set(color.r, color.g, color.b);
    this.material.uniforms.uFogStart.value = enabled ? start : 0;
    this.material.uniforms.uFogEnd.value = enabled ? end : 0;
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

  updateShadowMap(shadowTex: THREE.Texture | null, shadowMatrix: THREE.Matrix4, enabled: boolean, mapSize = 2048): void {
    if (!this.material) return;
    this.material.uniforms.uShadowMap.value = shadowTex;
    // Bind Three.js's shadow matrix by reference so updates made during the shadow pass
    // apply on the exact same frame with zero 1-frame drift.
    this.material.uniforms.uShadowMatrix.value = shadowMatrix;
    this.material.uniforms.uShadowsEnabled.value = enabled && shadowTex !== null ? 1.0 : 0.0;
    this.material.uniforms.uShadowMapSize.value = mapSize;
  }

  setDebugMode(mode: TerrainDebugMode): void {
    if (this.stdMaterial) {
      this.stdMaterial.wireframe = mode === 1;
      return;
    }
    if (!this.material) return;
    this.material.uniforms.uDebugMode.value = mode;
    this.material.wireframe = mode === 1;
  }

  clear(): void {
    if (this.mesh) {
      this.group.remove(this.mesh);
      this.mesh.geometry.dispose();
      this.mesh = null;
    }
    if (this.stdMaterial) {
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
