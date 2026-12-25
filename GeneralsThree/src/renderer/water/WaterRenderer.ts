// Shallow-water & river shader renderer ported from
// `GeneralsRust/Code/GameEngine/GameClient/src/terrain/shaders/water_shore.wgsl`.
// Computes real water-column depth from the uploaded terrain heightmap texture
// for turquoise shallows, deep absorption, animated shoreline foam, caustics,
// Fresnel reflections, and sun sparkle.

import * as THREE from 'three';
import type { WireWorld } from '../../protocol/types.ts';
import type { FowSystem } from '../fow/FowSystem.ts';

export interface WaterSettings {
  caustics: number;
  foam: number;
  clarity: number;
  waveSpeed: number;
}

export class WaterRenderer {
  readonly group = new THREE.Group();
  private materials: THREE.ShaderMaterial[] = [];
  private stdMaterials: THREE.MeshStandardMaterial[] = [];
  private geometries: THREE.BufferGeometry[] = [];
  useStandardMaterials = false;
  readonly settings: WaterSettings = {
    caustics: 1.0,
    foam: 1.0,
    clarity: 1.0,
    waveSpeed: 1.0,
  };

  constructor(private readonly fow: FowSystem) {
    this.group.name = 'water-root';
  }

  build(
    world: WireWorld,
    heightTex: { texture: THREE.DataTexture | null; minX: number; minZ: number; sizeX: number; sizeZ: number },
  ): void {
    this.clear();
    if (world.waterAreas.length === 0) return;

    const rules = world.waterRules;
    const sunDir = new THREE.Vector3(...world.lighting.sunDirection).normalize();
    if (sunDir.y < 0) sunDir.negate();
    const rawCol = rules.surfaceColor;
    const waterRgb: [number, number, number] =
      rawCol[0] + rawCol[1] + rawCol[2] < 0.02
        ? [0.12, 0.34, 0.46]
        : [rawCol[0], rawCol[1], rawCol[2]];
    const waterAlpha = rawCol[0] + rawCol[1] + rawCol[2] < 0.02 ? 0.78 : Math.max(0.55, rawCol[3] || 0.82);

    for (const area of world.waterAreas) {
      if (area.points.length < 3) continue;

      // Triangulate polygon in X/Z plane using Three.js ShapeUtils (earcut).
      const contour = area.points.map(([x, , z]) => new THREE.Vector2(x, z));
      const tris = THREE.ShapeUtils.triangulateShape(contour, []);
      if (tris.length === 0) continue;

      const waterY =
        area.points.reduce((acc, p) => acc + p[1], 0) / area.points.length || rules.waterHeight;

      const pos: number[] = [];
      const uvs: number[] = [];
      const idx: number[] = [];
      for (const [x, , z] of area.points) {
        pos.push(x, waterY, z);
        uvs.push(x * 0.015, z * 0.015);
      }
      for (const [a, b, c] of tris) {
        idx.push(a, c, b);
      }

      const geo = new THREE.BufferGeometry();
      geo.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
      geo.setAttribute('uv', new THREE.Float32BufferAttribute(uvs, 2));
      geo.setIndex(idx);
      geo.computeVertexNormals();

      if (this.useStandardMaterials) {
        const stdMat = new THREE.MeshStandardMaterial({
          color: new THREE.Color(waterRgb[0], waterRgb[1], waterRgb[2]),
          transparent: true,
          opacity: Math.min(0.84, waterAlpha),
          roughness: 0.16,
          metalness: 0.35,
          side: THREE.DoubleSide,
          depthWrite: false,
        });
        const mesh = new THREE.Mesh(geo, stdMat);
        mesh.renderOrder = 1;
        this.group.add(mesh);
        this.geometries.push(geo);
        this.stdMaterials.push(stdMat);
        continue;
      }

      const fallbackH = new THREE.DataTexture(new Float32Array([waterY - 8, 0, 0, 1]), 1, 1, THREE.RGBAFormat, THREE.FloatType);
      fallbackH.needsUpdate = true;

      const mat = new THREE.ShaderMaterial({
        transparent: true,
        depthWrite: false,
        side: THREE.DoubleSide,
        uniforms: {
          uTime: { value: 0 },
          uHeightTex: { value: heightTex.texture ?? fallbackH },
          uHeightOrigin: { value: new THREE.Vector2(heightTex.minX, heightTex.minZ) },
          uHeightSize: { value: new THREE.Vector2(heightTex.sizeX, heightTex.sizeZ) },
          uWaterColor: { value: new THREE.Vector3(waterRgb[0], waterRgb[1], waterRgb[2]) },
          uSunDir: { value: sunDir.clone() },
          uSunColor: { value: new THREE.Vector3(...world.lighting.sunColor) },
          uSkyColor: { value: new THREE.Vector3(0.42, 0.62, 0.84) },
          uFogColor: { value: new THREE.Vector3(...world.fog.color) },
          uFogStart: { value: world.fog.enabled ? world.fog.start : 0 },
          uFogEnd: { value: world.fog.enabled ? world.fog.end : 0 },
          uIsRiver: { value: area.isRiver ? 1.0 : 0.0 },
          uCaustics: { value: this.settings.caustics },
          uFoam: { value: this.settings.foam },
          uClarity: { value: this.settings.clarity },
          uBaseOpacity: { value: waterAlpha },
          ...this.fow.uniforms,
        },
        vertexShader: /* glsl */ `
          varying vec3 vWorldPos;
          void main() {
            vec4 wp = modelMatrix * vec4(position, 1.0);
            vWorldPos = wp.xyz;
            gl_Position = projectionMatrix * viewMatrix * wp;
          }
        `,
        fragmentShader: /* glsl */ `
          precision highp float;

          uniform float uTime;
          uniform sampler2D uHeightTex;
          uniform vec2 uHeightOrigin;
          uniform vec2 uHeightSize;
          uniform vec3 uWaterColor;
          uniform vec3 uSunDir;
          uniform vec3 uSunColor;
          uniform vec3 uSkyColor;
          uniform vec3 uFogColor;
          uniform float uFogStart;
          uniform float uFogEnd;
          uniform float uIsRiver;
          uniform float uCaustics;
          uniform float uFoam;
          uniform float uClarity;
          uniform float uBaseOpacity;

          uniform sampler2D uShroudTex;
          uniform vec2 uShroudOrigin;
          uniform vec2 uShroudSize;
          uniform float uShroudActive;

          varying vec3 vWorldPos;

          float wave(vec2 p, float t) {
            return sin(p.x * 0.14 + t * 1.4) * 0.35
                 + cos(p.y * 0.18 - t * 1.1) * 0.32
                 + sin((p.x + p.y) * 0.27 + t * 1.9) * 0.18;
          }

          vec3 waterNormal(vec2 p, float t) {
            float e = 0.6;
            float hL = wave(p - vec2(e, 0.0), t);
            float hR = wave(p + vec2(e, 0.0), t);
            float hD = wave(p - vec2(0.0, e), t);
            float hU = wave(p + vec2(0.0, e), t);
            return normalize(vec3((hL - hR) * 0.18, 1.0, (hD - hU) * 0.18));
          }

          float causticPattern(vec2 p, float t) {
            vec2 a = vec2(sin(p.x * 0.24 + t * 0.9), cos(p.y * 0.24 - t * 0.7));
            vec2 b = vec2(sin(p.y * 0.31 - t * 0.8 + a.x), cos(p.x * 0.29 + t * 0.6 + a.y));
            float ridge = 1.0 - abs(a.x + b.y) * 0.75;
            return pow(clamp(ridge, 0.0, 1.0), 4.0);
          }

          void main() {
            vec2 huv = clamp((vWorldPos.xz - uHeightOrigin) / uHeightSize, 0.0, 1.0);
            float bedY = texture2D(uHeightTex, huv).r;
            float depth = vWorldPos.y - bedY;

            // Clip water cleanly at the dry shoreline so rivers hug carved channels.
            if (depth <= 0.0) {
              discard;
            }

            vec2 flow = uIsRiver > 0.5 ? vec2(0.0, uTime * 7.5) : vec2(uTime * 1.4, -uTime * 0.9);
            vec2 wp = vWorldPos.xz + flow;
            vec3 N = waterNormal(wp, uTime);
            vec3 V = normalize(cameraPosition - vWorldPos);
            vec3 L = normalize(uSunDir);

            // Shallow turquoise lift + deep blue-green absorption (from water_shore.wgsl).
            float shoal = 1.0 - smoothstep(0.0, 6.0, depth);
            vec3 lifted = mix(uWaterColor, vec3(0.26, 0.64, 0.62), 0.42 * shoal * shoal);
            vec3 absorb = exp(-max(depth - 3.5, 0.0) * vec3(0.055, 0.022, 0.013));
            float deep = smoothstep(5.0, 24.0, depth);
            vec3 body = mix(lifted, lifted * mix(vec3(1.0), absorb, 0.88), deep);

            // Fresnel sky reflection + sharp sun sparkle.
            float fresnel = pow(1.0 - max(dot(N, V), 0.0), 4.0);
            vec3 R = reflect(-V, N);
            float spec = pow(max(dot(R, L), 0.0), 96.0);
            vec3 col = mix(body, uSkyColor, fresnel * 0.62) + uSunColor * spec * 1.15;

            // Shallow bed caustics.
            float caust = causticPattern(wp + N.xz * 4.0, uTime);
            float caustMask = smoothstep(0.15, 0.9, depth) * (1.0 - smoothstep(3.0, 10.0, depth));
            col += uSunColor * caust * caustMask * 0.24 * uCaustics;

            // Animated shoreline foam band.
            float surge = 0.5 + 0.5 * sin(uTime * 1.2 + vWorldPos.x * 0.04 + vWorldPos.z * 0.04);
            float reach = 0.85 + 1.15 * surge;
            float foamNoise = 0.5 + 0.5 * sin(wp.x * 0.55) * cos(wp.y * 0.62);
            float foamBand = (1.0 - smoothstep(0.0, reach, depth)) * smoothstep(0.25, 0.82, foamNoise + 0.25);
            float wetEdge = smoothstep(0.0, 0.28, depth);
            col = mix(col, vec3(0.92, 0.96, 1.0), clamp(foamBand * wetEdge * uFoam * 0.72, 0.0, 0.85));

            // Clear shallows opacity.
            float clearFactor = 1.0 - smoothstep(0.3, 5.2, depth);
            float alpha = uBaseOpacity * (1.0 - 0.42 * clearFactor * uClarity);
            alpha = mix(alpha, 0.94, foamBand * 0.5);
            alpha *= smoothstep(0.0, 0.35, depth);

            if (uShroudActive > 0.5) {
              vec2 suv = clamp((vWorldPos.xz - uShroudOrigin) / uShroudSize, 0.0, 1.0);
              float shroud = mix(0.22, 1.0, texture2D(uShroudTex, suv).r);
              col *= shroud;
            }

            if (uFogEnd > uFogStart) {
              float d = length(cameraPosition - vWorldPos);
              float f = clamp((d - uFogStart) / (uFogEnd - uFogStart), 0.0, 1.0);
              col = mix(col, uFogColor, f);
            }

            // Convert sRGB-authored water tint to linear so PostProcessPipeline
            // ACES+sRGB encode matches Terrain & MeshStandardMaterial entities.
            col = pow(max(col, vec3(0.0)), vec3(2.2));
            gl_FragColor = vec4(col, clamp(alpha, 0.12, 0.96));
          }
        `,
      });

      const mesh = new THREE.Mesh(geo, mat);
      mesh.renderOrder = 1;
      this.group.add(mesh);
      this.geometries.push(geo);
      this.materials.push(mat);
    }
  }

  update(time: number, sunDir: THREE.Vector3, sunColor: THREE.Color): void {
    const t = time * this.settings.waveSpeed;
    for (const mat of this.materials) {
      mat.uniforms.uTime.value = t;
      mat.uniforms.uSunDir.value.copy(sunDir).normalize();
      mat.uniforms.uSunColor.value.set(sunColor.r, sunColor.g, sunColor.b);
      mat.uniforms.uCaustics.value = this.settings.caustics;
      mat.uniforms.uFoam.value = this.settings.foam;
      mat.uniforms.uClarity.value = this.settings.clarity;
    }
  }

  updateFog(enabled: boolean, color: THREE.Color, start: number, end: number): void {
    for (const mat of this.materials) {
      mat.uniforms.uFogColor.value.set(color.r, color.g, color.b);
      mat.uniforms.uFogStart.value = enabled ? start : 0;
      mat.uniforms.uFogEnd.value = enabled ? end : 0;
    }
  }

  clear(): void {
    while (this.group.children.length > 0) {
      this.group.remove(this.group.children[0]);
    }
    for (const g of this.geometries) g.dispose();
    for (const m of this.materials) m.dispose();
    for (const m of this.stdMaterials) m.dispose();
    this.geometries = [];
    this.materials = [];
    this.stdMaterials = [];
  }

  dispose(): void {
    this.clear();
  }
}
